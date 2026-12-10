[CmdletBinding()]
param(
    [string] $LlvmBin = $env:LLVM_MINGW_BIN,
    [switch] $VerifyResources,
    [switch] $VerifyInput,
    [switch] $Store,
    [switch] $SkipUiSmoke
)
$ErrorActionPreference = 'Stop'
function Invoke-Checked {
    param([string] $Program, [string[]] $Arguments)
    if ($Store -and $Program -eq 'cargo') {
        $separator = [Array]::IndexOf($Arguments, '--')
        if ($separator -ge 0) { $Arguments = @($Arguments[0..($separator-1)]) + @('--features','store') + @($Arguments[$separator..($Arguments.Length-1)]) }
        else { $Arguments = @($Arguments) + @('--features','store') }
    }
    & $Program @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$Program exited with code $LASTEXITCODE" }
}
if (-not $LlvmBin) {
    $windres = Get-Command x86_64-w64-mingw32-windres.exe -ErrorAction SilentlyContinue
    if ($windres) { $LlvmBin = Split-Path $windres.Source }
    else {
        $bundled = Get-ChildItem -LiteralPath (Split-Path $PSScriptRoot) -Directory -Filter 'llvm-mingw-*' |
            Where-Object { Test-Path -LiteralPath (Join-Path $_.FullName 'bin/x86_64-w64-mingw32-windres.exe') } |
            Select-Object -First 1
        if ($bundled) { $LlvmBin = Join-Path $bundled.FullName 'bin' }
    }
}
if (-not $LlvmBin) { throw 'Specify -LlvmBin <LLVM-MinGW bin directory>, set LLVM_MINGW_BIN, or add it to PATH.' }
$LlvmBin = (Resolve-Path -LiteralPath $LlvmBin).Path
foreach ($tool in 'x86_64-w64-mingw32-windres.exe', 'x86_64-w64-mingw32-clang.exe') {
    if (-not (Test-Path -LiteralPath (Join-Path $LlvmBin $tool))) { throw "Missing tool: $tool" }
}
$rustToolchain = 'stable-x86_64-pc-windows-gnu'
$sysroot = (& rustc "+$rustToolchain" --print sysroot).Trim()
if ($LASTEXITCODE -ne 0) { throw "Install with: rustup toolchain install $rustToolchain" }
$rustLinker = Join-Path $sysroot 'lib/rustlib/x86_64-pc-windows-gnu/bin/self-contained/x86_64-w64-mingw32-gcc.exe'
if (-not (Test-Path -LiteralPath $rustLinker)) { throw 'The Rust GNU toolchain is incomplete.' }
$desktopLinker = Join-Path $LlvmBin 'x86_64-w64-mingw32-clang.exe'
$gnuRuntime = Join-Path $sysroot 'lib/rustlib/x86_64-pc-windows-gnu/lib/self-contained'
$env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = $rustLinker
$oldRustFlags = $env:CARGO_ENCODED_RUSTFLAGS
$env:CARGO_ENCODED_RUSTFLAGS = @('-C', "linker=$desktopLinker", '-L', "native=$gnuRuntime", '-C', 'link-self-contained=yes') -join [char]31
$env:JKEYBOARD_WINDRES = Join-Path $LlvmBin 'x86_64-w64-mingw32-windres.exe'
$env:Path = "$LlvmBin;$env:Path"
$previousTarget = $env:CARGO_TARGET_DIR
if ($Store) { $env:CARGO_TARGET_DIR = Join-Path $PSScriptRoot 'target/store' }
$outputDirectory = if ($Store) { Join-Path $PSScriptRoot 'dist/store' } else { $PSScriptRoot }
New-Item -ItemType Directory -Path $outputDirectory -Force | Out-Null
Push-Location $PSScriptRoot
try {
    $target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $PSScriptRoot 'target' }
    Invoke-Checked cargo @("+$rustToolchain", 'test', '--locked', '--target', 'x86_64-pc-windows-gnu')
    if ($VerifyInput) {
        $env:JKEYBOARD_RUN_NATIVE = '1'
        try { Invoke-Checked cargo @("+$rustToolchain", 'test', '--locked', '--target', 'x86_64-pc-windows-gnu',
            '--bin', 'Jkeyboard', 'native_hook', '--', '--ignored', '--nocapture') }
        finally { Remove-Item Env:JKEYBOARD_RUN_NATIVE -ErrorAction SilentlyContinue }
    }
    Invoke-Checked cargo @("+$rustToolchain", 'build', '--locked', '--release', '--target', 'x86_64-pc-windows-gnu', '--bin', 'jkeyboard-kiem-thu')
    $desktopLinker = Join-Path $LlvmBin 'x86_64-w64-mingw32-clang.exe'
    $gnuRuntime = Join-Path $sysroot 'lib/rustlib/x86_64-pc-windows-gnu/lib/self-contained'
    Invoke-Checked cargo @("+$rustToolchain", 'rustc', '--locked', '--release', '--target', 'x86_64-pc-windows-gnu',
        '--bin', 'Jkeyboard', '--', '-C', "linker=$desktopLinker", '-L', "native=$gnuRuntime", '-C', 'link-self-contained=yes')
    $release = Join-Path $target 'x86_64-pc-windows-gnu/release'
    $executable = Join-Path $release 'Jkeyboard.exe'
    if (!$SkipUiSmoke) {
        $desktop = Start-Process -FilePath $executable -ArgumentList '--self-test' -PassThru -WindowStyle Hidden
        if (-not $desktop.WaitForExit(15000)) {
            Stop-Process -Id $desktop.Id -ErrorAction SilentlyContinue
            throw 'Jkeyboard UI self-test timed out.'
        }
        if ($desktop.ExitCode -ne 0) { throw "Jkeyboard UI self-test failed ($($desktop.ExitCode))." }
    } else {
        Write-Host 'Skipping GUI smoke test for CI. Rust tests and requested resource checks still run.'
    }
    if ($VerifyResources) {
        Invoke-Checked python @('tools/check_main_resources.py', $executable)
        Invoke-Checked python @('tools/check_reference_layout.py', $executable)
    }
    $manifestText = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'Cargo.toml') -Raw
    $appVersion = [regex]::Match($manifestText, '(?m)^version\s*=\s*"([^"]+)"').Groups[1].Value
    $versioned = Join-Path $outputDirectory "Jkeyboard-$appVersion.exe"
    Copy-Item -LiteralPath $executable -Destination $versioned
    try { Copy-Item -LiteralPath $executable -Destination (Join-Path $outputDirectory 'Jkeyboard.exe') }
    catch { Write-Warning "Jkeyboard.exe is running; the new build is $versioned" }
    if (!$Store) { Copy-Item -LiteralPath (Join-Path $release 'jkeyboard-kiem-thu.exe') -Destination (Join-Path $outputDirectory 'Jkeyboard-kiem-thu.exe') }
    [ordered]@{ Flavor = $(if ($Store) { 'Store' } else { 'Desktop' }); Version = $appVersion; SHA256 = (Get-FileHash -LiteralPath $versioned).Hash } | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $outputDirectory 'Jkeyboard.exe.build.json') -Encoding utf8
} finally {
    $env:CARGO_TARGET_DIR = $previousTarget
    $env:CARGO_ENCODED_RUSTFLAGS = $oldRustFlags
    Pop-Location
}
