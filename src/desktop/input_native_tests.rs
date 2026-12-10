// End-to-end Windows test: real WH_KEYBOARD_LL -> SendInput -> another process.
// Run explicitly with cargo test --bin Jkeyboard native_hook -- --ignored --nocapture.
use super::*;
use std::{
    process::{Child, Command},
    sync::atomic::{AtomicU32, AtomicUsize, Ordering},
    time::{Duration, Instant},
};
use windows_sys::Win32::System::Threading::AttachThreadInput;
static PROBE: AtomicUsize = AtomicUsize::new(0);
static COUNTS: [AtomicU32; 256] = [const { AtomicU32::new(0) }; 256];
unsafe extern "system" fn probe_proc(window: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN) && w < 256 {
        COUNTS[w].fetch_add(1, Ordering::Relaxed);
        return 0;
    }
    if msg == WM_APP + 100 && w < 256 {
        return COUNTS[w].load(Ordering::Relaxed) as LRESULT;
    }
    unsafe { DefWindowProcW(window, msg, w, l) }
}
#[test]
#[ignore]
fn probe_child() {
    let Ok(name) = std::env::var("JKEYBOARD_TEST_PROBE") else {
        return;
    };
    let name = super::super::wide(&name);
    let module =
        unsafe { windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(ptr::null()) };
    let wc = WNDCLASSW {
        lpfnWndProc: Some(probe_proc),
        hInstance: module,
        lpszClassName: name.as_ptr(),
        ..unsafe { std::mem::zeroed() }
    };
    unsafe {
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            0,
            name.as_ptr(),
            super::super::wide("Jkeyboard native input test").as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            100,
            100,
            360,
            140,
            ptr::null_mut(),
            ptr::null_mut(),
            module,
            ptr::null(),
        );
        assert!(!hwnd.is_null());
        SetForegroundWindow(hwnd);
        windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus(hwnd);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
struct Cleanup(Child);
impl Drop for Cleanup {
    fn drop(&mut self) {
        APP_STATE.with(|slot| {
            if let Some(mut state) = slot.borrow_mut().take() {
                state.close();
            }
        });
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn pump(ms: u64) {
    let until = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < until {
        let mut msg = MSG::default();
        unsafe {
            while PeekMessageW(&mut msg, ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}
fn input(vk: u16, flags: u32) {
    assert_eq!(
        unsafe { GetForegroundWindow() } as usize,
        PROBE.load(Ordering::Relaxed),
        "Test receiver lost focus"
    );
    let mut input = event(
        vk,
        unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) } as u16,
        flags,
    );
    input.Anonymous.ki.dwExtraInfo = 0x4a4b5453;
    unsafe {
        SetLastError(0);
    }
    let sent = send(&[input]);
    let error = unsafe { GetLastError() };
    assert_eq!(sent, 1, "SendInput failed, Windows error {}", error);
    pump(50);
}
#[test]
#[ignore = "requires an interactive Windows desktop with SendInput permission"]
fn native_hook_sends_replacement_to_another_process() {
    let executable = std::env::current_exe().unwrap();
    let result = std::panic::catch_unwind(native_scenario);
    let report = match &result {
        Ok(()) => "PASS: real WH_KEYBOARD_LL and SendInput delivered F5, PageDown and A; Ctrl+Alt+V toggled clipboard on/off through the real hook and dispatcher; source keys consumed.".to_owned(),
        Err(error) => format!("FAIL: {}", error.downcast_ref::<String>().map(String::as_str).or_else(|| error.downcast_ref::<&str>().copied()).unwrap_or("native test panic")),
    };
    let _ = std::fs::write(executable.with_extension("report.txt"), report);
    if let Err(error) = result {
        std::panic::resume_unwind(error);
    }
}
fn native_scenario() {
    let name = format!("Jkeyboard.NativeProbe.{}", std::process::id());
    let child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            "desktop::input::native_tests::probe_child",
            "--nocapture",
        ])
        .env("JKEYBOARD_TEST_PROBE", &name)
        .spawn()
        .unwrap();
    let _cleanup = Cleanup(child);
    let name = super::super::wide(&name);
    let until = Instant::now() + Duration::from_secs(5);
    let probe = loop {
        let hwnd = unsafe { FindWindowW(name.as_ptr(), ptr::null()) };
        if !hwnd.is_null() {
            break hwnd;
        }
        assert!(Instant::now() < until, "Probe did not start");
        pump(10);
    };
    unsafe {
        let current = windows_sys::Win32::System::Threading::GetCurrentThreadId();
        let foreground_thread = GetWindowThreadProcessId(GetForegroundWindow(), ptr::null_mut());
        let receiver_thread = GetWindowThreadProcessId(probe, ptr::null_mut());
        let attached_foreground = AttachThreadInput(current, foreground_thread, 1);
        let attached_receiver = AttachThreadInput(current, receiver_thread, 1);
        ShowWindow(probe, SW_RESTORE);
        BringWindowToTop(probe);
        SetForegroundWindow(probe);
        SetFocus(probe);
        if attached_receiver != 0 {
            AttachThreadInput(current, receiver_thread, 0);
        }
        if attached_foreground != 0 {
            AttachThreadInput(current, foreground_thread, 0);
        }
    }
    pump(100);
    let focus_deadline = Instant::now() + Duration::from_secs(60);
    while unsafe { GetForegroundWindow() } != probe && Instant::now() < focus_deadline {
        pump(10);
    }
    assert_eq!(
        unsafe { GetForegroundWindow() },
        probe,
        "Cannot focus the test receiver"
    );
    PROBE.store(probe as usize, Ordering::Relaxed);
    let mut state = State::new(
        unsafe { windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(ptr::null()) },
        true,
    );
    let controller = unsafe {
        let hwnd = CreateWindowExW(
            0,
            super::super::wide("STATIC").as_ptr(),
            super::super::wide("Jkeyboard action test controller").as_ptr(),
            WS_OVERLAPPEDWINDOW,
            0,
            0,
            200,
            120,
            ptr::null_mut(),
            ptr::null_mut(),
            state.instance,
            ptr::null(),
        );
        assert!(!hwnd.is_null());
        SetWindowLongPtrW(
            hwnd,
            GWLP_WNDPROC,
            super::super::wndproc as *const () as isize,
        );
        hwnd
    };
    state.main = controller;
    state.config.put_number(0, "vSendKeyStepByStep", 1);
    state.config.rules = jkeyboard::shortcuts::parse_rules(
        "Alt+5=F5\tall\nCtrl+PageUp=PageDown\tall\nF8=A\tall\nCtrl+Alt+V=ToggleClipboard\tall\n",
    );
    state.config.key_rules_on = true;
    state.config.put_number(0, "vPasswordCompatibility", 0);
    state.config.profiles.clear();
    state.config.vietnamese = false;
    state.config.hotkey = 0xfe0000fe;
    state.hooks();
    assert!(!state.keyboard.is_null());
    APP_STATE.with(|slot| *slot.borrow_mut() = Some(state));
    // Reproduce a settings callback holding the UI state: the independent hook must still remap.
    APP_STATE.with(|slot| {
        let _settings_callback = slot.borrow_mut();
        input(VK_LMENU, 0);
        input(0x35, 0);
        input(0x35, KEYEVENTF_KEYUP);
        input(VK_LMENU, KEYEVENTF_KEYUP);
    });
    input(VK_LCONTROL, 0);
    input(VK_PRIOR, KEYEVENTF_EXTENDEDKEY);
    input(VK_PRIOR, KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP);
    input(VK_LCONTROL, KEYEVENTF_KEYUP);
    input(VK_F8, 0);
    input(VK_F8, KEYEVENTF_KEYUP);
    pump(200);
    for expected in [true, false] {
        input(VK_LCONTROL, 0);
        input(VK_LMENU, 0);
        input(0x56, 0);
        input(0x56, KEYEVENTF_KEYUP);
        input(VK_LMENU, KEYEVENTF_KEYUP);
        input(VK_LCONTROL, KEYEVENTF_KEYUP);
        pump(100);
        APP_STATE.with(|slot| {
            assert_eq!(
                slot.borrow().as_ref().unwrap().config.flag("UseClipboard"),
                expected,
                "Real Ctrl+Alt+V did not toggle clipboard"
            )
        });
    }
    let count = |vk| unsafe { SendMessageW(probe, WM_APP + 100, vk, 0) };
    assert_eq!(
        count(0x56),
        0,
        "Ctrl+Alt+V leaked into the receiver instead of toggling"
    );
    let received = [
        count(VK_F5 as usize),
        count(VK_NEXT as usize),
        count(0x41),
        count(0x35),
        count(VK_F8 as usize),
    ];
    assert_eq!(
        received,
        [1, 1, 1, 0, 0],
        "Native replacement/consumption mismatch"
    );
}
