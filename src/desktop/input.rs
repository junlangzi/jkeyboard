use super::{config, State, APP_STATE, APP_TOGGLE};
use jkeyboard::{
    remap::{self, PhysicalEvent},
    shortcuts::{Action, Chord},
    typing::{self, Output},
};
use std::{mem::size_of, ptr, sync::OnceLock};
use windows_sys::Win32::{
    Foundation::*,
    System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    },
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

const INJECTED_BY_JKEYBOARD: usize = 0x4F4B4355;

pub(super) fn restricted_process() -> bool {
    use windows_sys::Win32::{
        Security::*,
        System::Threading::{GetCurrentProcess, OpenProcessToken},
    };
    unsafe {
        let mut token = ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut restricted = 0u32;
        let mut bytes = 0;
        let ok = GetTokenInformation(
            token,
            TokenIsAppContainer,
            (&mut restricted as *mut u32).cast(),
            size_of::<u32>() as u32,
            &mut bytes,
        ) != 0;
        CloseHandle(token);
        ok && restricted != 0
    }
}

fn down(key: u16) -> bool {
    unsafe { GetAsyncKeyState(i32::from(key)) < 0 }
}

pub(super) fn modifier_status() -> u8 {
    u8::from(down(VK_CONTROL))
        | (u8::from(down(VK_MENU)) << 1)
        | (u8::from(down(VK_SHIFT)) << 2)
        | (u8::from(down(VK_LWIN) || down(VK_RWIN)) << 3)
}

fn modifier_bit(key: u16) -> u8 {
    match key {
        VK_CONTROL | VK_LCONTROL | VK_RCONTROL => 1,
        VK_MENU | VK_LMENU | VK_RMENU => 2,
        VK_SHIFT | VK_LSHIFT | VK_RSHIFT => 4,
        VK_LWIN | VK_RWIN => 8,
        _ => 0,
    }
}

fn extended(key: u16) -> bool {
    matches!(
        key,
        VK_RCONTROL | VK_RMENU | VK_LWIN | VK_RWIN | VK_APPS | VK_DIVIDE | VK_NUMLOCK | VK_PRIOR
            ..=VK_DOWN | VK_INSERT | VK_DELETE
    )
}

fn event(vk: u16, scan: u16, flags: u32) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: INJECTED_BY_JKEYBOARD,
            },
        },
    }
}

fn pair(events: &mut Vec<INPUT>, vk: u16, scan: u16, flags: u32) {
    events.push(event(vk, scan, flags));
    events.push(event(vk, scan, flags | KEYEVENTF_KEYUP));
}

fn send(events: &[INPUT]) -> usize {
    if events.is_empty() {
        return 0;
    }
    unsafe {
        SendInput(
            events.len() as u32,
            events.as_ptr(),
            size_of::<INPUT>() as i32,
        ) as usize
    }
}

#[derive(Clone, Copy)]
enum Fix {
    None,
    Browser,
    Chromium,
}

fn replace(erase: usize, insert: &[u16], shift: bool) -> bool {
    replace_preferences(erase, insert, shift, Fix::None, None)
}

fn replace_preferences(
    mut erase: usize,
    insert: &[u16],
    shift: bool,
    fix: Fix,
    paste: Option<HWND>,
) -> bool {
    let mut events = Vec::with_capacity(2 + (erase + insert.len()) * 2);
    let left = shift && down(VK_LSHIFT);
    let right = shift && down(VK_RSHIFT);
    if left {
        events.push(event(VK_LSHIFT, 0, KEYEVENTF_KEYUP));
    }
    if right {
        events.push(event(VK_RSHIFT, 0, KEYEVENTF_KEYUP));
    }
    match fix {
        Fix::Browser if erase > 0 => {
            pair(&mut events, 0, 0x202f, KEYEVENTF_UNICODE);
            erase += 1;
        }
        Fix::Chromium if erase == 1 => {
            events.push(event(VK_LSHIFT, 0, 0));
            pair(&mut events, VK_LEFT, 0, KEYEVENTF_EXTENDEDKEY);
            events.push(event(VK_LSHIFT, 0, KEYEVENTF_KEYUP));
            erase = 0;
        }
        _ => {}
    }
    for _ in 0..erase {
        pair(&mut events, VK_BACK, 0, 0);
    }
    let pasted = !insert.is_empty()
        && paste.is_some_and(|owner| {
            String::from_utf16(insert)
                .ok()
                .is_some_and(|text| super::ui::set_clipboard(owner, &text))
        });
    if pasted {
        events.push(event(VK_LSHIFT, 0, 0));
        pair(&mut events, VK_INSERT, 0, KEYEVENTF_EXTENDEDKEY);
        events.push(event(VK_LSHIFT, 0, KEYEVENTF_KEYUP));
    } else {
        for &unit in insert {
            pair(&mut events, 0, unit, KEYEVENTF_UNICODE);
        }
    }
    if right {
        events.push(event(VK_RSHIFT, 0, 0));
    }
    if left {
        events.push(event(VK_LSHIFT, 0, 0));
    }
    send(&events) == events.len()
}

fn adjust_external(monitor: usize, step: i32) -> bool {
    use windows_sys::Win32::Devices::Display::*;
    if monitor == 0 {
        return false;
    }
    unsafe {
        let monitor = monitor as windows_sys::Win32::Graphics::Gdi::HMONITOR;
        let mut count = 0;
        if GetNumberOfPhysicalMonitorsFromHMONITOR(monitor, &mut count) == 0
            || count == 0
            || count > 64
        {
            return false;
        }
        let mut physical = vec![PHYSICAL_MONITOR::default(); count as usize];
        if GetPhysicalMonitorsFromHMONITOR(monitor, count, physical.as_mut_ptr()) == 0 {
            return false;
        }
        let mut adjusted = false;
        for item in &physical {
            let handle = item.hPhysicalMonitor;
            let (mut low, mut current, mut high) = (0, 0, 0);
            if GetMonitorBrightness(handle, &mut low, &mut current, &mut high) != 0 && low < high {
                let delta = ((i64::from(high) - i64::from(low)) * i64::from(step) / 100)
                    .unsigned_abs()
                    .max(1) as u32;
                let target = if step > 0 {
                    current.saturating_add(delta)
                } else {
                    current.saturating_sub(delta)
                }
                .clamp(low, high);
                adjusted |= target == current || SetMonitorBrightness(handle, target) != 0;
            }
        }
        DestroyPhysicalMonitors(count, physical.as_mut_ptr());
        adjusted
    }
}

fn brightness(action: Action) -> bool {
    static QUEUE: OnceLock<Option<std::sync::mpsc::SyncSender<(Action, usize)>>> = OnceLock::new();
    let sender = QUEUE.get_or_init(|| {
        let (sender, receiver) = std::sync::mpsc::sync_channel(16);
        std::thread::Builder::new()
            .name("brightness".into())
            .spawn(move || {
                while let Ok((action, monitor)) = receiver.recv() {
                    let step = match action {
                        Action::BrightnessDown => -10,
                        Action::BrightnessUp => 10,
                        Action::ToggleSetting(_) => continue,
                    };
                    if adjust_external(monitor, step) {
                        continue;
                    }
                    let _ = super::brightness::adjust(step);
                }
            })
            .ok()
            .map(|_| sender)
    });
    sender.as_ref().is_some_and(|sender| {
        use windows_sys::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTOPRIMARY};
        let monitor = unsafe { MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY) };
        sender.try_send((action, monitor as usize)).is_ok()
    })
}

use std::sync::atomic::{AtomicUsize, Ordering};
static REMAP_OK: AtomicUsize = AtomicUsize::new(0);
static REMAP_FAILED: AtomicUsize = AtomicUsize::new(0);
static REMAP_ERROR: AtomicUsize = AtomicUsize::new(0);
pub(super) fn remap_status() -> (String, bool) {
    let ok = REMAP_OK.load(Ordering::Relaxed);
    let failed = REMAP_FAILED.load(Ordering::Relaxed);
    let error = REMAP_ERROR.load(Ordering::Relaxed);
    (
        format!("Gửi {ok}; lỗi {failed} (Windows {error})"),
        failed == 0,
    )
}
fn record_remap(ok: bool, error: u32) -> bool {
    if ok {
        REMAP_OK.fetch_add(1, Ordering::Relaxed);
    } else {
        REMAP_FAILED.fetch_add(1, Ordering::Relaxed);
        REMAP_ERROR.store(error as usize, Ordering::Relaxed);
    }
    ok
}
pub(super) struct Injector;

impl remap::Output for Injector {
    fn send(&mut self, target: &Chord) -> bool {
        if let Some(action) = target.action() {
            let ok = match action {
                Action::ToggleSetting(vk) => super::setting_actions::post(vk),
                _ => brightness(action),
            };
            return record_remap(ok, 0);
        }
        let Some(target) = target.events() else {
            return false;
        };
        let mut events = Vec::with_capacity(target.len() + 16);
        let keys = [
            VK_LCONTROL,
            VK_RCONTROL,
            VK_LMENU,
            VK_RMENU,
            VK_LSHIFT,
            VK_RSHIFT,
            VK_LWIN,
            VK_RWIN,
        ];
        let held = keys.map(down);
        for (&key, &pressed) in keys.iter().zip(&held) {
            if pressed {
                events.push(event(key, 0, KEYEVENTF_KEYUP | u32::from(extended(key))));
            }
        }
        for input in target {
            let flags = u32::from(input.key.numpad_enter || extended(input.key.vk))
                | if input.release { KEYEVENTF_KEYUP } else { 0 };
            events.push(event(input.key.vk, 0, flags));
        }
        for (&key, &pressed) in keys.iter().zip(&held) {
            if pressed {
                events.push(event(key, 0, u32::from(extended(key))));
            }
        }
        unsafe {
            SetLastError(0);
        }
        let sent = send(&events);
        record_remap(sent == events.len(), unsafe { GetLastError() })
    }

    fn replay(&mut self, physical: &[PhysicalEvent]) -> usize {
        let events: Vec<_> = physical
            .iter()
            .map(|key| {
                let flags = u32::from(key.extended) | if key.release { KEYEVENTF_KEYUP } else { 0 };
                event(key.vk, key.scan_code, flags)
            })
            .collect();
        send(&events)
    }
}

pub fn foreground_name(window: HWND) -> (String, u32, u32) {
    let mut pid = 0;
    let thread = unsafe { GetWindowThreadProcessId(window, &mut pid) };
    if pid == 0 || pid == std::process::id() {
        return (String::new(), pid, thread);
    }
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process.is_null() {
        return (String::new(), pid, thread);
    }
    let mut name = vec![0; 32768];
    let mut count = name.len() as u32;
    let valid =
        unsafe { QueryFullProcessImageNameW(process, 0, name.as_mut_ptr(), &mut count) } != 0;
    unsafe { CloseHandle(process) };
    if !valid {
        return (String::new(), pid, thread);
    }
    let path = String::from_utf16_lossy(&name[..count as usize]);
    (
        path.rsplit('\\').next().unwrap_or("").to_lowercase(),
        pid,
        thread,
    )
}

fn printable(key: u16, scan: u16, thread: u32, shifts: bool) -> Option<u8> {
    let mut state = [0u8; 256];
    if shifts {
        state[usize::from(VK_SHIFT)] = 0x80;
    }
    state[usize::from(VK_CAPITAL)] = (unsafe { GetKeyState(i32::from(VK_CAPITAL)) } & 1) as u8;
    let mut text = [0u16; 4];
    let layout = unsafe { GetKeyboardLayout(thread) };
    let size = unsafe {
        ToUnicodeEx(
            u32::from(key),
            u32::from(scan),
            state.as_ptr(),
            text.as_mut_ptr(),
            4,
            4,
            layout,
        )
    };
    if size == 1 && (32..=126).contains(&text[0]) {
        Some(text[0] as u8)
    } else {
        None
    }
}

fn handle(state: &mut State, info: &KBDLLHOOKSTRUCT) -> bool {
    handle_in_context(
        state,
        info,
        modifier_status(),
        unsafe { GetForegroundWindow() },
        &mut Injector,
    )
}

fn handle_in_context(
    state: &mut State,
    info: &KBDLLHOOKSTRUCT,
    modifiers: u8,
    foreground: HWND,
    output: &mut impl remap::Output,
) -> bool {
    let epoch = super::remap_hook::composition_epoch();
    if epoch != state.input_epoch {
        state.input_epoch = epoch;
        state.composition.clear();
    }
    let key = info.vkCode as u16;
    let release = info.flags & LLKHF_UP != 0;
    let modifier = modifier_bit(key);
    if state.context_window != foreground {
        state.remapper.reset();
        state.pressed_modifiers = 0;
        state.context_window = foreground;
        (state.context_app, state.context_pid, state.context_thread) = foreground_name(foreground);
        state.composition.clear();
        state.temp_literal = false;
        state.temp_spelling = false;
    }
    let password_mode = state.config.flag("vPasswordCompatibility");
    if !release && (key == VK_TAB || key == VK_ESCAPE) {
        super::context::invalidate();
    }
    let own_window = state.context_pid == std::process::id();
    if state.paused(1) {
        state.composition.clear();
        state.remapper.reset();
        state.pressed_modifiers = 0;
        return false;
    }
    if modifier != 0 {
        if !release {
            state.pressed_modifiers |= modifiers | modifier;
        } else if state.pressed_modifiers == config::hotkey_modifiers(state.config.hotkey)
            && config::hotkey_vk(state.config.hotkey) == 0xfe
            && modifiers & !modifier == 0
        {
            unsafe { PostMessageW(state.main, APP_TOGGLE, 0, 0) };
            state.pressed_modifiers = 0;
        } else if modifiers & !modifier == 0 {
            if state.pressed_modifiers == 1 && state.config.flag("vTempOffSpelling") {
                state.temp_spelling = true;
            }
            if state.pressed_modifiers == 2 && state.config.flag("vTempOffOpenKey") {
                state.temp_literal = true;
                state.composition.clear();
            }
            state.pressed_modifiers = 0;
        }
    } else {
        state.pressed_modifiers = 0;
    }
    // Keep language switching active in settings, but leave settings input untouched.
    if own_window {
        return false;
    }
    let password = super::context::password_state(foreground, state.context_thread, password_mode);
    if password == Some(true) {
        state.composition.clear();
        state.remapper.reset();
        return false;
    }
    let profile = state.config.profiles.get(&state.context_app).copied();
    let active = !state.paused(1);
    let remap_context = remap::Context {
        window: foreground as usize,
        app: &state.context_app,
        modifiers,
        enabled: active
            && !state.paused(2)
            && state.config.key_rules_on
            && profile.is_none_or(|profile| profile.keys),
    };
    if !super::remap_hook::running()
        && state.remapper.handle(
            PhysicalEvent {
                vk: key,
                scan_code: info.scanCode as u16,
                extended: info.flags & LLKHF_EXTENDED != 0,
                release,
                injected: false,
                extra_info: info.dwExtraInfo,
            },
            remap_context,
            &state.config.rules,
            output,
        )
    {
        state.composition.clear();
        return true;
    }
    // Remapping is independent of a delayed/unsupported UIA query. Never compose
    // text until the field is known to be non-password when compatibility is on.
    if password.is_none() {
        state.composition.clear();
        return false;
    }
    if release || modifier != 0 || !active {
        return false;
    }
    if modifiers & 0xb != 0 {
        state.composition.clear();
        return false;
    }
    if key == VK_BACK {
        if matches!(
            state.config.opts.encoding,
            jkeyboard::codec::Encoding::Vni | jkeyboard::codec::Encoding::Compound
        ) {
            let before = state.composition.erase_word(state.config.opts.encoding);
            state.composition.backspace();
            let after = state.composition.erase_word(state.config.opts.encoding);
            if state.composition.word().is_empty() {
                state.temp_literal = false;
            }
            if before >= after + 2 {
                return replace(before - after, &[], modifiers & 4 != 0);
            }
        } else {
            state.composition.backspace();
            if state.composition.word().is_empty() {
                state.temp_literal = false;
            }
        }
        return false;
    }
    if super::context::ime_open(foreground) {
        state.composition.clear();
        return false;
    }
    let mut options = state.config.opts;
    let remembered = if state.context_app.is_empty() {
        None
    } else {
        let default = (u8::from(state.config.vietnamese) | ((options.encoding as u8) << 1)) as i8;
        state
            .config
            .remembered
            .get_or_remember(state.context_app.as_bytes(), default)
    };
    if let Some(mode) = remembered.filter(|_| state.config.flag("vRememberCode")) {
        options.encoding = jkeyboard::codec::Encoding::try_from((mode as usize >> 1) & 7)
            .unwrap_or(options.encoding);
    }
    options.method = profile.and_then(|p| p.method).unwrap_or(options.method);
    if state.temp_spelling {
        options.spelling = false;
    }
    let language = profile
        .and_then(|p| p.language)
        .or(remembered
            .filter(|_| state.config.flag("vUseSmartSwitchKey"))
            .map(|flag| flag & 1 != 0))
        .unwrap_or(state.config.vietnamese);
    if !language && !state.config.flag("vUseMacroInEnglishMode") {
        state.composition.clear();
        return false;
    }
    state
        .config
        .entries_for_macros
        .change_encoding(options.encoding);
    let byte = match key {
        VK_RETURN => Some(b'\n'),
        _ => printable(
            key,
            info.scanCode as u16,
            state.context_thread,
            modifiers & 4 != 0,
        ),
    };
    let Some(byte) = byte else {
        if !matches!(key, VK_CAPITAL | VK_NUMLOCK | VK_SCROLL) {
            state.composition.clear();
        }
        return false;
    };
    let bracket =
        matches!(byte, b'[' | b']') && language && options.method == typing::Method::Telex;
    let delimiter = !byte.is_ascii_alphanumeric() && !bracket;
    let result = if delimiter {
        let word = state.composition.word();
        let replacement = if state.config.flag("vUseMacro")
            && !word.is_empty()
            && b" \n,./;'\\-=".contains(&byte)
        {
            if let Some(codes) = state
                .config
                .entries_for_macros
                .find(&word, state.config.flag("vAutoCapsMacro"))
            {
                let erase = state.composition.erase_word(options.encoding);
                let insert = typing::macro_units(&codes, options.encoding);
                Some(Output::Replace {
                    erase,
                    insert,
                    pass_key: true,
                })
            } else {
                None
            }
        } else {
            None
        };
        let result = state.composition.finish(byte, options);
        state.temp_literal = false;
        state.temp_spelling = false;
        if replacement.is_some() {
            state.composition.clear();
        }
        replacement.unwrap_or(result)
    } else if language && !state.temp_literal {
        state.composition.input(byte, options)
    } else {
        let mut passive = typing::Options {
            encoding: options.encoding,
            ..typing::Options::default()
        };
        passive.spelling = false;
        state.composition.literal_input(byte, passive)
    };
    match result {
        Output::Pass => false,
        Output::Replace {
            erase,
            insert,
            pass_key,
        } => {
            let fix = if !state.config.flag("vFixRecommendBrowser") {
                Fix::None
            } else if state.config.flag("vFixChromiumBrowser")
                && matches!(
                    state.context_app.as_str(),
                    "chrome.exe" | "brave.exe" | "msedge.exe"
                )
            {
                Fix::Chromium
            } else {
                Fix::Browser
            };
            let paste = state.config.flag("UseClipboard").then_some(state.main);
            let ok = replace_preferences(erase, &insert, modifiers & 4 != 0, fix, paste);
            if ok
                && state.config.flag("vSupportMetroApp")
                && state
                    .context_app
                    .eq_ignore_ascii_case("applicationframehost.exe")
            {
                unsafe {
                    PostMessageW(foreground, WM_NULL, 0, 0);
                    PostMessageW(foreground, WM_NULL, 0, 0);
                }
            }
            if !ok {
                state.composition.clear();
            }
            ok && !pass_key
        }
    }
}

pub unsafe extern "system" fn keyboard(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let info = unsafe { &*(l as *const KBDLLHOOKSTRUCT) };
        #[cfg(test)]
        let test_event = KBDLLHOOKSTRUCT {
            flags: info.flags & !LLKHF_INJECTED,
            dwExtraInfo: 0,
            ..*info
        };
        #[cfg(test)]
        let info = if info.dwExtraInfo == 0x4a4b5453 {
            &test_event
        } else {
            info
        };

        if info.flags & LLKHF_INJECTED == 0 && info.dwExtraInfo == 0 && info.vkCode < 256 {
            let swallow = APP_STATE.with(|slot| {
                slot.try_borrow_mut()
                    .ok()
                    .and_then(|mut item| {
                        item.as_mut().map(|state| {
                            if state.smoke && !cfg!(test) {
                                false
                            } else {
                                handle(state, info)
                            }
                        })
                    })
                    .unwrap_or(false)
            });
            if swallow {
                return 1;
            }
        }
    }
    unsafe { CallNextHookEx(ptr::null_mut(), code, w, l) }
}

pub unsafe extern "system" fn mouse(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32
        && matches!(w as u32, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN)
    {
        APP_STATE.with(|slot| {
            if let Ok(mut slot) = slot.try_borrow_mut() {
                if let Some(state) = slot.as_mut() {
                    super::context::invalidate();
                    state.composition.clear();
                }
            }
        });
    }
    unsafe { CallNextHookEx(ptr::null_mut(), code, w, l) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jkeyboard::shortcuts::parse_rules;
    #[derive(Default)]
    struct Capture(Vec<String>);
    impl remap::Output for Capture {
        fn send(&mut self, target: &Chord) -> bool {
            self.0.push(target.label());
            true
        }
        fn replay(&mut self, events: &[PhysicalEvent]) -> usize {
            events.len()
        }
    }
    #[test]
    fn shortcuts_work_when_password_automation_has_no_snapshot() {
        let mut state = State::new(ptr::null_mut(), true);
        state.config.rules = parse_rules("Alt+5=F5\tall\nCtrl+PageUp=PageDown\tall\nAlt+Left=VolumeDown\tall\nAlt+Right=VolumeUp\tall\nAlt+Up=BrightnessUp\tall\nAlt+Down=BrightnessDown\tall\n");
        state.config.key_rules_on = true;
        state.config.put_number(0, "vPasswordCompatibility", 1);
        state.config.profiles.clear();
        state.context_window = 1usize as HWND;
        state.context_pid = 0;
        state.context_thread = u32::MAX; // No native edit / no asynchronous UIA snapshot.
        state.context_app = "editor.exe".into();
        let mut capture = Capture::default();
        for (vk, modifiers) in [
            (0x35, 2),
            (0x21, 1),
            (0x25, 2),
            (0x27, 2),
            (0x26, 2),
            (0x28, 2),
        ] {
            let info = KBDLLHOOKSTRUCT {
                vkCode: vk,
                ..unsafe { std::mem::zeroed() }
            };
            assert!(handle_in_context(
                &mut state,
                &info,
                modifiers,
                1usize as HWND,
                &mut capture
            ));
            let release = KBDLLHOOKSTRUCT {
                flags: LLKHF_UP,
                ..info
            };
            assert!(handle_in_context(
                &mut state,
                &release,
                modifiers,
                1usize as HWND,
                &mut capture
            ));
        }
        assert_eq!(
            capture.0,
            [
                "F5",
                "PageDown",
                "VolumeDown",
                "VolumeUp",
                "BrightnessUp",
                "BrightnessDown"
            ]
        );
        // Unknown password state still bypasses text composition.
        let info = KBDLLHOOKSTRUCT {
            vkCode: 0x41,
            ..unsafe { std::mem::zeroed() }
        };
        assert!(!handle_in_context(
            &mut state,
            &info,
            0,
            1usize as HWND,
            &mut capture
        ));
    }
}

#[cfg(test)]
#[path = "input_native_tests.rs"]
mod native_tests;
