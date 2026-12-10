//! Store-only lifecycle. No Run key, scheduled elevation, or shared AppData writes.
#[cfg(feature = "store")]
use std::{io, path::PathBuf};

#[cfg(feature = "store")]
fn runtime<T: Send + 'static>(
    f: impl FnOnce() -> windows::core::Result<T> + Send + 'static,
) -> io::Result<T> {
    std::thread::spawn(move || {
        use windows::Win32::System::WinRT::*;
        let initialized = unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_ok();
        let result = f().map_err(|error| io::Error::other(error.to_string()));
        if initialized {
            unsafe {
                RoUninitialize();
            }
        }
        result
    })
    .join()
    .map_err(|_| io::Error::other("Không truy cập được API vòng đời MSIX."))?
}
#[cfg(feature = "store")]
pub fn config_directory() -> PathBuf {
    if super::msix::family_name().is_some() {
        if let Ok(path) = runtime(|| {
            Ok(windows::Storage::ApplicationData::Current()?
                .LocalFolder()?
                .Path()?
                .to_string())
        }) {
            return PathBuf::from(path);
        }
    }
    // Separate profile for unpackaged Store previews; never import portable admin settings.
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_else(|| ".".into()))
        .join("Jkeyboard-Store")
}
#[cfg(feature = "store")]
pub fn startup_enabled() -> io::Result<bool> {
    if super::msix::family_name().is_none() {
        return Ok(false);
    }
    runtime(|| {
        use windows::ApplicationModel::{StartupTask, StartupTaskState};
        let task =
            StartupTask::GetAsync(&windows::core::HSTRING::from("JkeyboardStartup"))?.get()?;
        Ok(task.State()? == StartupTaskState::Enabled)
    })
}
#[cfg(feature = "store")]
pub fn startup(enabled: bool) -> io::Result<()> {
    if super::msix::family_name().is_none() {
        return Err(io::Error::other(
            "Cài bản MSIX để dùng Khởi động cùng Windows.",
        ));
    }
    let allowed = runtime(move || {
        use windows::ApplicationModel::{StartupTask, StartupTaskState};
        let task =
            StartupTask::GetAsync(&windows::core::HSTRING::from("JkeyboardStartup"))?.get()?;
        if !enabled {
            task.Disable()?;
            return Ok(true);
        }
        Ok(task.RequestEnableAsync()?.get()? == StartupTaskState::Enabled)
    })?;
    if allowed {
        Ok(())
    } else {
        Err(io::Error::other(
            "Windows đã tắt mục khởi động này. Hãy bật Jkeyboard trong Settings > Apps > Startup.",
        ))
    }
}

#[cfg(all(test, feature = "store"))]
mod tests {
    #[test]
    fn store_never_honors_imported_admin_preferences() {
        let mut state = super::super::State::new(std::ptr::null_mut(), true);
        state.config.put_number(0, "vRunAsAdmin", 1);
        assert!(!state.config.flag("vRunAsAdmin"));
        assert!(!super::super::ui::launch_elevated(
            std::ptr::null_mut(),
            false
        ));
        assert!(!super::super::ui::change_startup_options(
            &mut state, true, true
        ));
    }
    #[test]
    fn unpackaged_store_preview_does_not_register_os_startup() {
        if super::super::msix::family_name().is_none() {
            assert!(!super::startup_enabled().unwrap());
            assert!(super::startup(true).is_err());
            assert!(super::config_directory().ends_with("Jkeyboard-Store"));
        }
    }
}
