//! Package-aware startup commands survive MSIX's versioned installation paths.
use std::{
    path::{Path, PathBuf},
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::ERROR_INSUFFICIENT_BUFFER, Storage::Packaging::Appx::GetCurrentPackageFamilyName,
};
pub struct Launch {
    pub executable: PathBuf,
    pub arguments: String,
    pub working_directory: PathBuf,
}
pub fn family_name() -> Option<String> {
    unsafe {
        let mut length = 0;
        if GetCurrentPackageFamilyName(&mut length, null_mut()) != ERROR_INSUFFICIENT_BUFFER {
            return None;
        }
        let mut text = vec![0u16; length as usize];
        if GetCurrentPackageFamilyName(&mut length, text.as_mut_ptr()) != 0 {
            return None;
        }
        Some(String::from_utf16_lossy(
            &text[..text.iter().position(|&c| c == 0)?],
        ))
    }
}
fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut result = String::new();
    for block in bytes.chunks(3) {
        let a = block[0] as usize;
        let b = block.get(1).copied().unwrap_or(0) as usize;
        let c = block.get(2).copied().unwrap_or(0) as usize;
        result.push(ABC[a >> 2] as char);
        result.push(ABC[((a & 3) << 4) | (b >> 4)] as char);
        result.push(if block.len() > 1 {
            ABC[((b & 15) << 2) | (c >> 6)] as char
        } else {
            '='
        });
        result.push(if block.len() > 2 {
            ABC[c & 63] as char
        } else {
            '='
        });
    }
    result
}
fn command_for(exe: &Path, args: &str, family: Option<&str>, windows: &Path) -> Launch {
    if let Some(family) = family {
        let family = family.replace('\'', "''");
        // Resolve the current install location at logon, never store WindowsApps\Name_VERSION\...
        // No passwords, ExecutionPolicy override, network access or downloaded code.
        let script=format!("$ErrorActionPreference='Stop';$p=Get-AppxPackage | Where-Object {{$_.PackageFamilyName -eq '{family}'}} | Select-Object -First 1;if($null -ne $p){{$e=Join-Path $p.InstallLocation 'Jkeyboard.exe';if(Test-Path -LiteralPath $e){{Start-Process -FilePath $e -ArgumentList '{args}' -WorkingDirectory $p.InstallLocation -WindowStyle Hidden}}}}");
        let encoded = base64(
            &script
                .encode_utf16()
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<_>>(),
        );
        Launch {
            executable: windows.join("System32/WindowsPowerShell/v1.0/powershell.exe"),
            arguments: format!(
                "-NoLogo -NoProfile -NonInteractive -WindowStyle Hidden -EncodedCommand {encoded}"
            ),
            working_directory: windows.to_owned(),
        }
    } else {
        Launch {
            executable: exe.to_owned(),
            arguments: args.into(),
            working_directory: exe.parent().unwrap_or(Path::new(".")).to_owned(),
        }
    }
}
pub fn startup_command(exe: &Path, args: &str) -> Launch {
    let windows = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let family = family_name();
    let mut launch = command_for(exe, args, family.as_deref(), &windows);
    if family.is_some() && args == super::startup::USER_STARTUP_ARGUMENTS {
        // HKCU Run commands have a 260-character limit. Keep this resolver short;
        // the package name is fixed by our manifest and never includes a version.
        launch.arguments = format!("-NoProfile -WindowStyle Hidden -Command \"& (Join-Path (Get-AppxPackage -Name Junlangzi.Jkeyboard).InstallLocation Jkeyboard.exe) {args}\"");
    }
    launch
}
pub fn shortcut_command(exe: &Path) -> Launch {
    if let Some(family) = family_name() {
        let windows = std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        Launch {
            executable: windows.join("explorer.exe"),
            arguments: format!("shell:AppsFolder\\{family}!Jkeyboard"),
            working_directory: windows,
        }
    } else {
        Launch {
            executable: exe.to_owned(),
            arguments: String::new(),
            working_directory: exe.parent().unwrap_or(Path::new(".")).to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn base64_matches_standard_vectors() {
        for (plain, want) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(plain.as_bytes()), want);
        }
    }
    #[test]
    fn portable_launch_keeps_exe_and_package_launch_uses_a_stable_resolver() {
        let exe = Path::new(r"C:\Program Files\WindowsApps\Jkeyboard_0.3.4.0_x64\Jkeyboard.exe");
        let windows = Path::new(r"C:\Windows");
        let portable = command_for(exe, "--tray", None, windows);
        assert_eq!(portable.executable, exe);
        assert_eq!(portable.arguments, "--tray");
        let packaged = command_for(
            exe,
            "--tray",
            Some("Junlangzi.Jkeyboard_testpublisher"),
            windows,
        );
        assert!(packaged.executable.ends_with("powershell.exe"));
        assert!(packaged.arguments.starts_with(
            "-NoLogo -NoProfile -NonInteractive -WindowStyle Hidden -EncodedCommand "
        ));
        assert!(!packaged.arguments.contains("0.3.4.0"));
        assert!(!packaged.arguments.contains("Bypass"));
        assert_eq!(packaged.working_directory, windows);
    }
}
