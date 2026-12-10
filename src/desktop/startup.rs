//! Per-account startup: HKCU Run for user mode, an interactive highest-level
//! logon task for administrator mode. Never store a password or run as SYSTEM.
use super::{config, wide};
use std::{
    io,
    mem::size_of,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::Path,
    ptr::null_mut,
};
use windows::{
    core::{Interface, BSTR},
    Win32::{
        Foundation::{RPC_E_CHANGED_MODE, VARIANT_FALSE, VARIANT_TRUE},
        System::{Com::*, TaskScheduler::*, Variant::VARIANT},
    },
};
use windows_sys::Win32::{
    Foundation::*,
    Security::{Authorization::ConvertSidToStringSidW, *},
    System::{
        Registry::*,
        Threading::{GetCurrentProcess, OpenProcessToken},
    },
};
pub const STARTUP_DELAY_SECONDS: u64 = 30;
pub const USER_STARTUP_ARGUMENTS: &str = "--tray --startup-delay";

// Only the HKCU Run command passes --startup-delay. Scheduled administrator
// starts are delayed by the logon trigger, so neither path waits twice.
fn wait_for_start(
    mut already_running: impl FnMut() -> bool,
    mut pause: impl FnMut(std::time::Duration),
) -> bool {
    for _ in 0..STARTUP_DELAY_SECONDS {
        if already_running() {
            return false;
        }
        pause(std::time::Duration::from_secs(1));
    }
    !already_running()
}
pub fn delay_autostart() -> bool {
    wait_for_start(
        || unsafe {
            !windows_sys::Win32::UI::WindowsAndMessaging::FindWindowW(
                wide(if super::STORE_BUILD {
                    "Jkeyboard.Store.Main"
                } else {
                    "Jkeyboard.Main"
                })
                .as_ptr(),
                std::ptr::null(),
            )
            .is_null()
        },
        std::thread::sleep,
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Disabled,
    User,
    Administrator,
}
impl Mode {
    pub fn from_options(enabled: bool, admin: bool) -> Self {
        match (enabled, admin) {
            (false, _) => Self::Disabled,
            (true, false) => Self::User,
            (true, true) => Self::Administrator,
        }
    }
}
fn win_error(error: windows::core::Error) -> io::Error {
    io::Error::other(format!("Task Scheduler: {error}"))
}
fn missing(error: &windows::core::Error) -> bool {
    matches!(error.code().0 as u32, 0x80070002 | 0x80070003)
}
struct Apartment(bool);
impl Apartment {
    fn new() -> windows::core::Result<Self> {
        let result = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if result.is_ok() {
            Ok(Self(true))
        } else if result == RPC_E_CHANGED_MODE {
            Ok(Self(false))
        } else {
            Err(result.into())
        }
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            unsafe {
                CoUninitialize();
            }
        }
    }
}
struct Scheduler {
    folder: ITaskFolder,
    service: ITaskService,
    _apartment: Apartment,
}
impl Scheduler {
    fn connect() -> windows::core::Result<Self> {
        let apartment = Apartment::new()?;
        unsafe {
            let service: ITaskService =
                CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
            let empty = VARIANT::default();
            service.Connect(&empty, &empty, &empty, &empty)?;
            let folder = service.GetFolder(&BSTR::from("\\"))?;
            Ok(Self {
                folder,
                service,
                _apartment: apartment,
            })
        }
    }
    fn task(&self, name: &str) -> windows::core::Result<Option<IRegisteredTask>> {
        match unsafe { self.folder.GetTask(&BSTR::from(name)) } {
            Ok(task) => Ok(Some(task)),
            Err(e) if missing(&e) => Ok(None),
            Err(e) => Err(e),
        }
    }
    fn remove(&self, name: &str) -> windows::core::Result<()> {
        if self.task(name)?.is_some() {
            unsafe {
                self.folder.DeleteTask(&BSTR::from(name), 0)?;
            }
        }
        Ok(())
    }
    fn register(&self, name: &str, sid: &str, exe: &Path) -> windows::core::Result<()> {
        let definition = unsafe { self.service.NewTask(0)? };
        build_definition(&definition, sid, exe)?;
        let empty = VARIANT::default();
        unsafe {
            self.folder.RegisterTaskDefinition(
                &BSTR::from(name),
                &definition,
                TASK_CREATE_OR_UPDATE.0,
                &VARIANT::from(sid),
                &empty,
                TASK_LOGON_INTERACTIVE_TOKEN,
                &empty,
            )?;
        }
        Ok(())
    }
}
fn task_name(sid: &str) -> String {
    format!("Jkeyboard-{sid}")
}
fn current_sid() -> io::Result<String> {
    unsafe {
        let mut token = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut size = 0;
        GetTokenInformation(token, TokenUser, null_mut(), 0, &mut size);
        let mut buffer = vec![0usize; (size as usize).div_ceil(size_of::<usize>())];
        if GetTokenInformation(
            token,
            TokenUser,
            buffer.as_mut_ptr().cast(),
            size,
            &mut size,
        ) == 0
        {
            let error = io::Error::last_os_error();
            CloseHandle(token);
            return Err(error);
        }
        let user = &*(buffer.as_ptr() as *const TOKEN_USER);
        let mut text = null_mut();
        if ConvertSidToStringSidW(user.User.Sid, &mut text) == 0 {
            let error = io::Error::last_os_error();
            CloseHandle(token);
            return Err(error);
        }
        let mut length = 0;
        while *text.add(length) != 0 {
            length += 1;
        }
        let sid = String::from_utf16_lossy(std::slice::from_raw_parts(text, length));
        LocalFree(text.cast());
        CloseHandle(token);
        Ok(sid)
    }
}
// Task Scheduler canonicalizes a SID to a local/domain account name. Compare
// resolved SIDs, so a correctly registered task is not recreated on every launch.
fn identity_matches(identity: &str, expected_sid: &str) -> bool {
    if identity.eq_ignore_ascii_case(expected_sid) {
        return true;
    }
    unsafe {
        let name = wide(identity);
        let mut sid_bytes = 0;
        let mut domain_chars = 0;
        let mut kind = 0;
        LookupAccountNameW(
            std::ptr::null(),
            name.as_ptr(),
            null_mut(),
            &mut sid_bytes,
            null_mut(),
            &mut domain_chars,
            &mut kind,
        );
        if sid_bytes == 0 {
            return false;
        }
        let mut sid = vec![0usize; (sid_bytes as usize).div_ceil(size_of::<usize>())];
        let mut domain = vec![0u16; domain_chars.max(1) as usize];
        if LookupAccountNameW(
            std::ptr::null(),
            name.as_ptr(),
            sid.as_mut_ptr().cast(),
            &mut sid_bytes,
            domain.as_mut_ptr(),
            &mut domain_chars,
            &mut kind,
        ) == 0
        {
            return false;
        }
        let mut text = null_mut();
        if ConvertSidToStringSidW(sid.as_mut_ptr().cast(), &mut text) == 0 {
            return false;
        }
        let mut length = 0;
        while *text.add(length) != 0 {
            length += 1;
        }
        let resolved = String::from_utf16_lossy(std::slice::from_raw_parts(text, length));
        LocalFree(text.cast());
        resolved.eq_ignore_ascii_case(expected_sid)
    }
}

fn build_definition(task: &ITaskDefinition, sid: &str, exe: &Path) -> windows::core::Result<()> {
    unsafe {
        let info = task.RegistrationInfo()?;
        info.SetAuthor(&BSTR::from("Jkeyboard"))?;
        info.SetDescription(&BSTR::from(
            "Khởi động Jkeyboard với quyền quản trị cho tài khoản đang đăng nhập.",
        ))?;
        let principal = task.Principal()?;
        principal.SetUserId(&BSTR::from(sid))?;
        principal.SetLogonType(TASK_LOGON_INTERACTIVE_TOKEN)?;
        principal.SetRunLevel(TASK_RUNLEVEL_HIGHEST)?;
        let trigger: ILogonTrigger = task.Triggers()?.Create(TASK_TRIGGER_LOGON)?.cast()?;
        trigger.SetUserId(&BSTR::from(sid))?;
        trigger.SetEnabled(VARIANT_TRUE)?;
        trigger.SetDelay(&BSTR::from(format!("PT{STARTUP_DELAY_SECONDS}S")))?;
        let action: IExecAction = task.Actions()?.Create(TASK_ACTION_EXEC)?.cast()?;
        let launch = super::msix::startup_command(exe, "--tray");
        action.SetPath(&BSTR::from_wide(
            &launch
                .executable
                .as_os_str()
                .encode_wide()
                .collect::<Vec<_>>(),
        ))?;
        action.SetArguments(&BSTR::from(launch.arguments.as_str()))?;
        action.SetWorkingDirectory(&BSTR::from_wide(
            &launch
                .working_directory
                .as_os_str()
                .encode_wide()
                .collect::<Vec<_>>(),
        ))?;
        let settings = task.Settings()?;
        settings.SetEnabled(VARIANT_TRUE)?;
        settings.SetStartWhenAvailable(VARIANT_TRUE)?;
        settings.SetDisallowStartIfOnBatteries(VARIANT_FALSE)?;
        settings.SetStopIfGoingOnBatteries(VARIANT_FALSE)?;
        settings.SetExecutionTimeLimit(&BSTR::from("PT0S"))?;
        settings.SetMultipleInstances(TASK_INSTANCES_IGNORE_NEW)?;
    }
    Ok(())
}
fn matches_definition(
    definition: &ITaskDefinition,
    sid: &str,
    exe: &Path,
) -> windows::core::Result<bool> {
    unsafe {
        let principal = definition.Principal()?;
        let mut level = TASK_RUNLEVEL_LUA;
        principal.RunLevel(&mut level)?;
        let mut user = BSTR::new();
        principal.UserId(&mut user)?;
        let mut logon = TASK_LOGON_NONE;
        principal.LogonType(&mut logon)?;
        let actions = definition.Actions()?;
        let mut count = 0;
        actions.Count(&mut count)?;
        if level != TASK_RUNLEVEL_HIGHEST
            || !identity_matches(&user.to_string(), sid)
            || logon != TASK_LOGON_INTERACTIVE_TOKEN
            || count != 1
        {
            return Ok(false);
        }
        let action: IExecAction = actions.get_Item(1)?.cast()?;
        let mut path = BSTR::new();
        action.Path(&mut path)?;
        let mut args = BSTR::new();
        action.Arguments(&mut args)?;
        let triggers = definition.Triggers()?;
        let mut count = 0;
        triggers.Count(&mut count)?;
        if count != 1 {
            return Ok(false);
        }
        let trigger: ILogonTrigger = triggers.get_Item(1)?.cast()?;
        let mut trigger_enabled = VARIANT_FALSE;
        trigger.Enabled(&mut trigger_enabled)?;
        let mut delay = BSTR::new();
        trigger.Delay(&mut delay)?;
        let mut trigger_user = BSTR::new();
        trigger.UserId(&mut trigger_user)?;
        let launch = super::msix::startup_command(exe, "--tray");
        Ok(
            Path::new(&std::ffi::OsString::from_wide(&path)) == launch.executable
                && args.to_string() == launch.arguments
                && trigger_enabled.0 != 0
                && delay.to_string() == format!("PT{STARTUP_DELAY_SECONDS}S")
                && identity_matches(&trigger_user.to_string(), sid),
        )
    }
}
fn matches(task: &IRegisteredTask, sid: &str, exe: &Path) -> windows::core::Result<bool> {
    unsafe { Ok(task.Enabled()?.0 != 0 && matches_definition(&task.Definition()?, sid, exe)?) }
}
pub fn configure(enabled: bool, admin: bool) -> io::Result<()> {
    let mode = Mode::from_options(enabled, admin);
    let sid = current_sid()?;
    let name = task_name(&sid);
    let exe = std::env::current_exe()?;
    let scheduler = Scheduler::connect().map_err(win_error)?;
    match mode {
        Mode::Administrator => {
            let correct = match scheduler.task(&name).map_err(win_error)? {
                Some(task) => matches(&task, &sid, &exe).map_err(win_error)?,
                None => false,
            };
            if !correct {
                scheduler.register(&name, &sid, &exe).map_err(win_error)?;
            }
            // Only remove the old Run value after highest-privilege registration succeeds.
            config::startup_registry(false)?;
        }
        Mode::User => {
            config::startup_registry(true)?;
            scheduler.remove(&name).map_err(win_error)?;
        }
        Mode::Disabled => {
            scheduler.remove(&name).map_err(win_error)?;
            config::startup_registry(false)?;
        }
    }
    Ok(())
}
pub fn registered(admin: bool) -> io::Result<bool> {
    if admin {
        let sid = current_sid()?;
        let scheduler = Scheduler::connect().map_err(win_error)?;
        return match scheduler.task(&task_name(&sid)).map_err(win_error)? {
            Some(task) => matches(&task, &sid, &std::env::current_exe()?).map_err(win_error),
            None => Ok(false),
        };
    }
    unsafe {
        let path = wide(r"Software\Microsoft\Windows\CurrentVersion\Run");
        let name = wide("Jkeyboard");
        let mut key = null_mut();
        let status = RegOpenKeyExW(
            HKEY_CURRENT_USER,
            path.as_ptr(),
            0,
            KEY_QUERY_VALUE,
            &mut key,
        );
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(false);
        }
        if status != ERROR_SUCCESS {
            return Err(io::Error::from_raw_os_error(status as i32));
        }
        let mut kind = 0;
        let mut bytes = 0;
        let result = RegQueryValueExW(
            key,
            name.as_ptr(),
            null_mut(),
            &mut kind,
            null_mut(),
            &mut bytes,
        );
        if result == ERROR_FILE_NOT_FOUND {
            RegCloseKey(key);
            return Ok(false);
        }
        if result != ERROR_SUCCESS {
            RegCloseKey(key);
            return Err(io::Error::from_raw_os_error(result as i32));
        }
        let mut data = vec![0u16; (bytes as usize).div_ceil(2)];
        let result = RegQueryValueExW(
            key,
            name.as_ptr(),
            null_mut(),
            &mut kind,
            data.as_mut_ptr().cast(),
            &mut bytes,
        );
        RegCloseKey(key);
        if result != ERROR_SUCCESS {
            return Err(io::Error::from_raw_os_error(result as i32));
        }
        let len = data.iter().position(|&c| c == 0).unwrap_or(data.len());
        let launch =
            super::msix::startup_command(&std::env::current_exe()?, USER_STARTUP_ARGUMENTS);
        let expected = format!("\"{}\" {}", launch.executable.display(), launch.arguments);
        Ok(
            kind == REG_SZ
                && String::from_utf16_lossy(&data[..len]).eq_ignore_ascii_case(&expected),
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn delayed_user_start_waits_without_initializing_and_cancels_for_manual_launch() {
        let elapsed = std::cell::Cell::new(0u64);
        assert!(wait_for_start(
            || false,
            |duration| elapsed.set(elapsed.get() + duration.as_secs())
        ));
        assert_eq!(elapsed.get(), 30);
        elapsed.set(0);
        assert!(!wait_for_start(
            || elapsed.get() >= 3,
            |duration| elapsed.set(elapsed.get() + duration.as_secs())
        ));
        assert_eq!(elapsed.get(), 3);
    }
    #[test]
    fn startup_options_select_exactly_one_registration_mode() {
        assert_eq!(Mode::from_options(false, false), Mode::Disabled);
        assert_eq!(Mode::from_options(false, true), Mode::Disabled);
        assert_eq!(Mode::from_options(true, false), Mode::User);
        assert_eq!(Mode::from_options(true, true), Mode::Administrator);
    }
    #[test]
    fn task_definition_has_highest_interactive_logon_and_exact_executable() {
        let scheduler = Scheduler::connect().unwrap();
        let sid = current_sid().unwrap();
        let exe = Path::new(r"C:\Jkeyboard thử nghiệm\Jkeyboard.exe");
        let task = unsafe { scheduler.service.NewTask(0).unwrap() };
        build_definition(&task, &sid, exe).unwrap();
        assert!(matches_definition(&task, &sid, exe).unwrap());
        unsafe {
            let trigger: ILogonTrigger = task
                .Triggers()
                .unwrap()
                .get_Item(1)
                .unwrap()
                .cast()
                .unwrap();
            let mut delay = BSTR::new();
            trigger.Delay(&mut delay).unwrap();
            assert_eq!(delay.to_string(), "PT30S");
            trigger.SetDelay(&BSTR::from("PT0S")).unwrap();
            assert!(!matches_definition(&task, &sid, exe).unwrap());
            trigger.SetDelay(&BSTR::from("PT30S")).unwrap();
            let settings = task.Settings().unwrap();
            let mut battery = VARIANT_TRUE;
            settings.DisallowStartIfOnBatteries(&mut battery).unwrap();
            assert_eq!(battery.0, 0);
            settings.StopIfGoingOnBatteries(&mut battery).unwrap();
            assert_eq!(battery.0, 0);
            let mut limit = BSTR::new();
            settings.ExecutionTimeLimit(&mut limit).unwrap();
            assert_eq!(limit.to_string(), "PT0S");
            let trigger: ILogonTrigger = task
                .Triggers()
                .unwrap()
                .get_Item(1)
                .unwrap()
                .cast()
                .unwrap();
            trigger.SetEnabled(VARIANT_FALSE).unwrap();
            assert!(!matches_definition(&task, &sid, exe).unwrap());
            trigger.SetEnabled(VARIANT_TRUE).unwrap();
        }
        assert!(!matches_definition(&task, &sid, Path::new(r"C:\old\Jkeyboard.exe")).unwrap());
        assert!(!matches_definition(&task, "S-1-5-21-0", exe).unwrap());
        unsafe {
            task.Principal()
                .unwrap()
                .SetRunLevel(TASK_RUNLEVEL_LUA)
                .unwrap();
        }
        assert!(!matches_definition(&task, &sid, exe).unwrap());
    }
}
