[CmdletBinding()]
param(
    [ValidateSet('Store','TestUnsigned','ForSigning')][string]$Mode = 'Store',
    [string]$Publisher = 'CN=Junlangzi',
    [string]$MakeAppxPath,
    [string]$OutputDirectory = "$PSScriptRoot\dist",
    [switch]$Rebuild
)
$ErrorActionPreference = 'Stop'
if ($Rebuild) { & "$PSScriptRoot\build.ps1" -VerifyResources -Store:($Mode -eq 'Store') }
$exe = if ($Mode -eq 'Store') { Join-Path $PSScriptRoot 'dist/store/Jkeyboard.exe' } else { Join-Path $PSScriptRoot 'Jkeyboard.exe' }
if ($Mode -eq 'Store') {
    $proof = Get-Content -LiteralPath "$exe.build.json" -Raw | ConvertFrom-Json
    if ($proof.Flavor -ne 'Store' -or $proof.SHA256 -ne (Get-FileHash -LiteralPath $exe).Hash) { throw 'Build the Store flavor first: ./build.ps1 -Store -VerifyResources' }
}
if (!(Test-Path -LiteralPath $exe)) { throw 'Build Jkeyboard.exe first with build.ps1.' }
if (!$MakeAppxPath) {
    $command = Get-Command makeappx.exe -ErrorAction SilentlyContinue
    if ($command) { $MakeAppxPath = $command.Source }
    else { $MakeAppxPath = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\makeappx.exe" -ErrorAction SilentlyContinue | Sort-Object FullName -Descending | Select-Object -First 1 -ExpandProperty FullName }
}
if (!$MakeAppxPath -or !(Test-Path -LiteralPath $MakeAppxPath)) { throw 'Provide -MakeAppxPath pointing to Microsoft Windows SDK makeappx.exe.' }
$signature = Get-AuthenticodeSignature -LiteralPath $MakeAppxPath
if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch 'O=Microsoft Corporation') { throw 'MakeAppx must have a valid Microsoft signature.' }
$cargo = Get-Content -LiteralPath "$PSScriptRoot\Cargo.toml" -Raw
$version = [regex]::Match($cargo, '(?m)^version\s*=\s*"(\d+\.\d+\.\d+)"').Groups[1].Value + '.0'
if ($Mode -eq 'Store' -and "$($proof.Version).0" -ne $version) { throw 'Store EXE version is stale. Build again with -Store.' }
$oid = 'OID.2.25.311729368913984317654407730594956997722=1'
$identityName = 'Junlangzi.Jkeyboard'
if ($Mode -eq 'Store') {
    $identityName = 'junlangzi.jkeyboard'
    $Publisher = 'CN=72A4C20E-03DC-4750-89DD-560C251B7A33'
}
if ($Mode -eq 'TestUnsigned') { $Publisher = "$Publisher, $oid"; $minimum = '10.0.22000.0'; $suffix = 'unsigned' }
else {
    if ($Publisher.Contains('2.25.311729368913984317654407730594956997722')) { throw 'Production Publisher must not contain the unsigned-test OID.' }
    $minimum = '10.0.19041.0'; $suffix = if ($Mode -eq 'Store') { 'store' } else { 'for-signing' }
}
$stage = Join-Path $PSScriptRoot ('target\msix\staging-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path "$stage\Assets",$OutputDirectory -Force | Out-Null
Copy-Item -LiteralPath $exe -Destination $stage
Copy-Item -Path "$PSScriptRoot\packaging\Assets\*.png" -Destination "$stage\Assets"
if (Test-Path -LiteralPath "$PSScriptRoot\LICENSE") { Copy-Item -LiteralPath "$PSScriptRoot\LICENSE" -Destination $stage }
$template = if ($Mode -eq 'Store') { 'AppxManifest.store.xml' } else { 'AppxManifest.template.xml' }
$manifest = (Get-Content -LiteralPath (Join-Path $PSScriptRoot "packaging/$template") -Raw).Replace('@NAME@',$identityName).Replace('@PUBLISHER@',[System.Security.SecurityElement]::Escape($Publisher)).Replace('@VERSION@',$version).Replace('@MIN_VERSION@',$minimum)
[IO.File]::WriteAllText("$stage\AppxManifest.xml",$manifest,[Text.UTF8Encoding]::new($false))
$smoke = Start-Process -FilePath $exe -ArgumentList '--self-test' -WindowStyle Hidden -PassThru
if (!$smoke.WaitForExit(20000)) { $smoke.Kill(); throw 'Self-test timed out.' }
if ($smoke.ExitCode -ne 0) { throw "Self-test failed: $($smoke.ExitCode)" }
$output = Join-Path $OutputDirectory "Jkeyboard_${version}_x64_${suffix}.msix"
& $MakeAppxPath pack /o /d $stage /p $output
if ($LASTEXITCODE -ne 0) { throw "MakeAppx failed: $LASTEXITCODE" }
[ordered]@{Version=$version; Mode=$Mode; Publisher=$Publisher; SHA256=(Get-FileHash -LiteralPath $output -Algorithm SHA256).Hash; Signed=$false} | ConvertTo-Json | Set-Content -LiteralPath "$output.json" -Encoding utf8
Write-Host "Created: $output"
if ($Mode -eq 'TestUnsigned') { Write-Host "Windows 11, elevated PowerShell: Add-AppxPackage -Path '$output' -AllowUnsigned" }
elseif ($Mode -eq 'Store') { Write-Host 'Upload this Store-identity package to Partner Center. Microsoft Store signs accepted submissions.' }
else { Write-Host 'Sign this package with a trusted certificate matching Publisher before installation.' }
