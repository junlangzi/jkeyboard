mod advanced;
mod appearance;
mod apps;
mod brightness;
mod canvas;
mod config;
mod context;
mod input;
#[cfg_attr(feature = "store", allow(dead_code))]
mod msix;
mod notice;
mod picker;
mod reference;
mod remap_hook;
mod setting_actions;
mod shadow;
#[cfg_attr(feature = "store", allow(dead_code))]
mod startup;
mod store;
pub const STORE_BUILD: bool = cfg!(feature = "store");
mod toast;
mod tray;
mod ui;
mod utility;
mod visual_test;
mod widgets;

use config::Config;
use jkeyboard::{remap::Remapper, typing::Composition};
use std::{
    cell::RefCell,
    mem::{size_of, zeroed},
    ptr::null_mut,
    sync::OnceLock,
    time::Instant,
};
use windows_sys::Win32::{
    Foundation::*,
    System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
    UI::{HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
};

const APP_TRAY: u32 = WM_APP + 1;
const APP_TOGGLE: u32 = WM_APP + 2;
const APP_SAVE: u32 = WM_APP + 3;
const APP_SMOKE: u32 = WM_APP + 4;
const APP_SOUND: u32 = WM_APP + 5;
const APP_VISIBILITY: u32 = WM_APP + 6;
const TRAY_ID: u32 = 10;
const TRAY_RETRY_TIMER: usize = 3;
const TRAY_RETRY_MS: u32 = 1000;
const HOTKEY_ID: i32 = 20;
const CONVERT_HOTKEY_ID: i32 = 29;

thread_local! {
    static APP_STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

struct State {
    instance: HINSTANCE,
    main: HWND,
    tool_window: HWND,
    advanced: advanced::Advanced,
    tool_font: windows_sys::Win32::Graphics::Gdi::HFONT,
    reference_panel: HWND,
    reference_pages: [HWND; 3],
    reference_heading: windows_sys::Win32::Graphics::Gdi::HFONT,
    reference_tab: usize,
    keyboard: HHOOK,
    mouse: HHOOK,
    icon: HICON,
    tray_icons: [HICON; 2],
    font: windows_sys::Win32::Graphics::Gdi::HFONT,
    dpi: u32,
    background: windows_sys::Win32::Graphics::Gdi::HBRUSH,
    sound_until: Option<Instant>,
    taskbar_created: u32,
    config: Config,
    page: ui::Page,
    composition: Composition,
    remapper: Remapper,
    input_epoch: usize,
    context_window: HWND,
    context_app: String,
    context_pid: u32,
    context_thread: u32,
    pressed_modifiers: u8,
    temp_literal: bool,
    temp_spelling: bool,
    pause_mode: u8,
    pause_until: Option<Instant>,
    recovered: u32,
    tray_added: bool,
    smoke: bool,
    hotkey_registered: bool,
    convert_hotkey_registered: bool,
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}

fn taskbar_created_message() -> u32 {
    static MESSAGE: OnceLock<u32> = OnceLock::new();
    *MESSAGE.get_or_init(|| unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) })
}

impl State {
    fn ui_font(&self) -> windows_sys::Win32::Graphics::Gdi::HFONT {
        if self.tool_window.is_null() || self.tool_font.is_null() {
            self.font
        } else {
            self.tool_font
        }
    }
    fn ui_window(&self) -> HWND {
        if self.tool_window.is_null() {
            self.main
        } else {
            self.tool_window
        }
    }

    fn new(instance: HINSTANCE, smoke: bool) -> Self {
        let id = taskbar_created_message();
        let icon = unsafe { LoadIconW(instance, 1_usize as *const u16) };
        let icon = if icon.is_null() {
            unsafe { LoadIconW(null_mut(), IDI_APPLICATION) }
        } else {
            icon
        };
        Self {
            instance,
            main: null_mut(),
            tool_window: null_mut(),
            advanced: advanced::Advanced::default(),
            tool_font: null_mut(),
            reference_panel: null_mut(),
            reference_pages: [null_mut(); 3],
            reference_heading: null_mut(),
            reference_tab: 0,
            keyboard: null_mut(),
            mouse: null_mut(),
            icon,
            tray_icons: [null_mut(); 2],
            font: null_mut(),
            dpi: 96,
            background: null_mut(),
            sound_until: None,
            taskbar_created: id,
            config: Config::load(),
            page: ui::Page::Input,
            composition: Composition::default(),
            remapper: Remapper::default(),
            input_epoch: 0,
            context_window: null_mut(),
            context_app: String::new(),
            context_pid: 0,
            context_thread: 0,
            pressed_modifiers: 0,
            temp_literal: false,
            temp_spelling: false,
            pause_mode: 0,
            pause_until: None,
            recovered: 0,
            tray_added: false,
            smoke,
            hotkey_registered: false,
            convert_hotkey_registered: false,
        }
    }

    fn paused(&self, category: u8) -> bool {
        (self.pause_mode & category) != 0
            && self.pause_until.is_none_or(|when| when > Instant::now())
    }

    fn hooks(&mut self) {
        setting_actions::bind(self.main);
        remap_hook::stop();
        unsafe {
            if !self.keyboard.is_null() {
                UnhookWindowsHookEx(self.keyboard);
            }
            if !self.mouse.is_null() {
                UnhookWindowsHookEx(self.mouse);
            }
            self.keyboard =
                SetWindowsHookExW(WH_KEYBOARD_LL, Some(input::keyboard), self.instance, 0);
            self.mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(input::mouse), self.instance, 0);
        }
        self.composition.clear();
        self.remapper.reset();
        remap_hook::start(self);
    }

    fn hotkey(&mut self) {
        if self.convert_hotkey_registered {
            unsafe {
                UnregisterHotKey(self.main, CONVERT_HOTKEY_ID);
            }
            self.convert_hotkey_registered = false;
        }
        if self.hotkey_registered {
            unsafe {
                UnregisterHotKey(self.main, HOTKEY_ID);
            }
            self.hotkey_registered = false;
        }
        let vk = config::hotkey_vk(self.config.hotkey);
        let bits = u32::from(config::hotkey_modifiers(self.config.hotkey));
        if config::has_primary(vk) && bits != 0 {
            let windows_mods = ((bits & 1) << 1) | ((bits & 2) >> 1) | (bits & 0xc);
            self.hotkey_registered =
                unsafe { RegisterHotKey(self.main, HOTKEY_ID, MOD_NOREPEAT | windows_mods, vk) }
                    != 0;
        }
        let convert = self.config.number(0, "convertToolHotKey", 0xfe0000fe);
        let key = config::hotkey_vk(convert);
        let bits = u32::from(config::hotkey_modifiers(convert));
        if config::has_primary(key) && bits != 0 {
            let mods = ((bits & 1) << 1) | ((bits & 2) >> 1) | (bits & 0xc);
            self.convert_hotkey_registered =
                unsafe { RegisterHotKey(self.main, CONVERT_HOTKEY_ID, MOD_NOREPEAT | mods, key) }
                    != 0;
        }
    }

    fn toggle(&mut self) {
        let mode = !self.config.vietnamese;
        self.config.put_number(0, "vLanguage", u32::from(mode));
        self.config.vietnamese = mode;
        if !self.context_app.is_empty() {
            let bits = (u8::from(mode) | ((self.config.opts.encoding as u8) << 1)) as i8;
            self.config
                .remembered
                .set(self.context_app.as_bytes(), bits);
        }
        self.composition.clear();
        appearance::sound(self, if mode { 2 } else { 3 });
        self.tray(NIM_MODIFY);
        ui::sync_input(self);
        self.queue_save();
    }

    fn queue_save(&self) {
        remap_hook::publish(self);
        unsafe {
            SetTimer(self.main, 1, 250, None);
        }
    }

    fn tray(&mut self, command: NOTIFY_ICON_MESSAGE) {
        if self.smoke {
            return;
        }
        let tip = format!(
            "Jkeyboard • {}",
            if self.config.vietnamese {
                "Tiếng Việt"
            } else {
                "Tiếng Anh"
            }
        );
        let slot = usize::from(self.config.vietnamese);
        if self.tray_icons[slot].is_null() && command != NIM_DELETE {
            use windows_sys::Win32::UI::Controls::{LoadIconMetric, LIM_SMALL};
            let resource = if self.config.vietnamese { 2 } else { 3 };
            let mut icon = null_mut();
            if unsafe {
                LoadIconMetric(
                    self.instance,
                    resource as *const u16,
                    LIM_SMALL as i32,
                    &mut icon,
                )
            } >= 0
            {
                self.tray_icons[slot] = icon;
            }
        }
        let tray_icon = self.tray_icons[slot];
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.main,
            uID: TRAY_ID,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: APP_TRAY,
            hIcon: if tray_icon.is_null() {
                self.icon
            } else {
                tray_icon
            },
            ..unsafe { zeroed() }
        };
        for (cell, value) in data.szTip.iter_mut().zip(tip.encode_utf16()) {
            *cell = value;
        }
        if command == NIM_DELETE {
            unsafe {
                KillTimer(self.main, TRAY_RETRY_TIMER);
                Shell_NotifyIconW(command, &data);
            }
            self.tray_added = false;
            return;
        }
        // ADD can fail if an icon already exists (e.g. a DPI taskbar notification);
        // MODIFY can fail when Explorer has just restarted. Try the other operation.
        let success = register_tray_icon(command, |operation| unsafe {
            Shell_NotifyIconW(operation, &data) != 0
        });
        self.tray_added = success;
        unsafe {
            if success {
                KillTimer(self.main, TRAY_RETRY_TIMER);
                // Registration recovery never changes the user's current window
                // visibility (they may have reopened settings while Explorer loaded).
            } else {
                SetTimer(self.main, TRAY_RETRY_TIMER, TRAY_RETRY_MS, None);
            }
        }
    }

    fn close(&mut self) {
        setting_actions::bind(null_mut());
        remap_hook::stop();
        if !self.smoke {
            context::stop();
            let _ = self.config.save();
        }
        self.tray(NIM_DELETE);
        unsafe {
            for icon in self.tray_icons {
                if !icon.is_null() {
                    DestroyIcon(icon);
                }
            }
            if !self.keyboard.is_null() {
                UnhookWindowsHookEx(self.keyboard);
            }
            if !self.mouse.is_null() {
                UnhookWindowsHookEx(self.mouse);
            }
            if self.hotkey_registered {
                UnregisterHotKey(self.main, HOTKEY_ID);
            }
        }
    }
}

fn register_tray_icon(
    command: NOTIFY_ICON_MESSAGE,
    mut notify: impl FnMut(NOTIFY_ICON_MESSAGE) -> bool,
) -> bool {
    if notify(command) {
        return true;
    }
    let fallback = if command == NIM_ADD {
        NIM_MODIFY
    } else {
        NIM_ADD
    };
    notify(fallback)
}

unsafe extern "system" fn wndproc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if message != 0 && message == taskbar_created_message() {
        // Arm recovery even if a modal callback currently borrows APP_STATE.
        // A missed immediate refresh must not lose the shell-restart notification.
        unsafe {
            SetTimer(window, TRAY_RETRY_TIMER, TRAY_RETRY_MS, None);
        }
        APP_STATE.with(|slot| {
            if let Ok(mut slot) = slot.try_borrow_mut() {
                if let Some(state) = slot.as_mut() {
                    state.tray_added = false;
                    state.tray(NIM_ADD);
                }
            }
        });
        return 0;
    }
    match message {
        setting_actions::MESSAGE => {
            setting_actions::dispatch(window);
            return 0;
        }
        WM_TIMER if w == setting_actions::RETRY_TIMER => {
            setting_actions::dispatch(window);
            return 0;
        }
        notice::MESSAGE => {
            unsafe {
                notice::display(l);
            }
            return 0;
        }
        visual_test::MESSAGE => {
            visual_test::step(w);
            return 0;
        }
        APP_VISIBILITY => {
            let view = APP_STATE.with(|slot| {
                let mut slot = slot.try_borrow_mut().ok()?;
                let state = slot.as_mut()?;
                if w == 0 && !state.tray_added {
                    state.tray(NIM_ADD);
                }
                Some((
                    state.main,
                    state.tool_window,
                    state.config.ui_flag("UIAnimation", true),
                ))
            });
            if let Some((main, tool, animate)) = view {
                // Hide the owner AND owned settings windows outside the RefCell borrow.
                ui::set_visibility(main, tool, w != 0, animate);
            }
            return 0;
        }
        WM_SYSCOMMAND if w & 0xfff0 == SC_MINIMIZE as usize => {
            unsafe {
                PostMessageW(window, APP_VISIBILITY, 0, 0);
            }
            return 0;
        }
        WM_CREATE => {
            APP_STATE.with(|slot| {
                if let Some(state) = slot.borrow_mut().as_mut() {
                    state.main = window;
                    // Explorer is not elevated; allow its registered shell-restart
                    // notification even when Jkeyboard runs as administrator.
                    if state.taskbar_created != 0 {
                        unsafe {
                            ChangeWindowMessageFilterEx(
                                window,
                                state.taskbar_created,
                                MSGFLT_ALLOW,
                                null_mut(),
                            );
                        }
                    }
                    state.dpi = unsafe { GetDpiForWindow(window) }.max(96);
                    if !reference::layout(state) {
                        ui::layout(state);
                    }
                    appearance::refresh(state);
                }
            });
            return 0;
        }
        WM_DESTROY => {
            unsafe {
                KillTimer(window, TRAY_RETRY_TIMER);
                PostQuitMessage(0);
            };
            return 0;
        }
        WM_CLOSE => {
            APP_STATE.with(|slot| {
                if let Ok(slot) = slot.try_borrow() {
                    if let Some(state) = slot.as_ref() {
                        ui::hide(state);
                    }
                }
            });
            return 0;
        }
        WM_MEASUREITEM if l != 0 => {
            if unsafe { tray::measure(&mut *(l as *mut _)) } {
                return 1;
            }
            return unsafe { DefWindowProcW(window, message, w, l) };
        }
        WM_DRAWITEM if l != 0 => {
            if unsafe { tray::draw(&*(l as *const _)) } {
                return 1;
            }

            let handled = APP_STATE.with(|slot| {
                slot.try_borrow()
                    .ok()
                    .and_then(|slot| {
                        slot.as_ref()
                            .map(|state| ui::draw(state, unsafe { &*(l as *const _) }))
                    })
                    .unwrap_or(false)
            });
            return if handled {
                1
            } else {
                unsafe { DefWindowProcW(window, message, w, l) }
            };
        }
        WM_ERASEBKGND | WM_CTLCOLORSTATIC | WM_CTLCOLORBTN | WM_CTLCOLOREDIT
        | WM_CTLCOLORLISTBOX => {
            let paint = APP_STATE.with(|slot| {
                let slot = slot.try_borrow().ok()?;
                let state = slot.as_ref()?;
                let value = if message == WM_ERASEBKGND {
                    appearance::paint_background(state, w as _)
                } else {
                    appearance::control_color(state, message, w as _, l as _)
                };
                (value != 0).then_some(value)
            });
            return paint.unwrap_or_else(|| unsafe { DefWindowProcW(window, message, w, l) });
        }
        WM_COMMAND | WM_HSCROLL | WM_EXITSIZEMOVE | APP_SOUND | WM_TIMER | WM_HOTKEY | APP_TRAY
        | APP_TOGGLE | APP_SAVE | APP_SMOKE | WM_DPICHANGED => (),
        _ => return unsafe { DefWindowProcW(window, message, w, l) },
    }
    let result = APP_STATE.with(|slot| {
        let Ok(mut slot) = slot.try_borrow_mut() else {
            return None;
        };
        let state = slot.as_mut()?;
        match message {
            WM_COMMAND => ui::command(state, w, l),
            WM_HSCROLL => ui::scroll(state, l),
            APP_SOUND => appearance::sound(state, w),
            WM_EXITSIZEMOVE => position(state, true),
            WM_TIMER if w == 1 => {
                unsafe {
                    KillTimer(window, 1);
                }
                if !state.smoke {
                    let _ = state.config.save();
                }
            }
            WM_TIMER if w == 2 => advanced::sync_diagnostics(state),
            WM_TIMER if w == TRAY_RETRY_TIMER => state.tray(NIM_ADD),
            WM_HOTKEY if w == HOTKEY_ID as usize => state.toggle(),
            WM_HOTKEY if w == CONVERT_HOTKEY_ID as usize => utility::convert_clipboard(state),
            APP_TOGGLE => state.toggle(),
            APP_SAVE => {
                if let Err(error) = state.config.save() {
                    ui::error(state, &error.to_string());
                }
            }
            APP_SMOKE => ui::smoke(state),
            APP_TRAY => match l as u32 {
                WM_LBUTTONUP => state.toggle(),
                WM_LBUTTONDBLCLK => ui::show(state),
                WM_RBUTTONUP | WM_CONTEXTMENU => ui::tray_menu(state),
                _ => (),
            },
            WM_DPICHANGED => {
                let rect = unsafe { &*(l as *const RECT) };
                state.dpi = (w & 0xffff) as u32;
                unsafe {
                    SetWindowPos(
                        window,
                        null_mut(),
                        rect.left,
                        rect.top,
                        rect.right - rect.left,
                        rect.bottom - rect.top,
                        SWP_NOACTIVATE | SWP_NOZORDER,
                    );
                }
                if state.reference_panel.is_null() || !reference::layout(state) {
                    ui::layout(state);
                }
                appearance::refresh(state);
            }
            _ => return None,
        }
        Some(0)
    });
    result.unwrap_or_else(|| unsafe { DefWindowProcW(window, message, w, l) })
}

fn previous_version(title: &str) -> bool {
    title
        .strip_prefix("Jkeyboard v")
        .and_then(|rest| rest.split_whitespace().next())
        .is_some_and(|version| version != env!("CARGO_PKG_VERSION"))
}

#[cfg(test)]
mod version_tests {
    use super::*;
    #[test]
    fn tray_registration_recovers_when_explorer_is_late_or_icon_already_exists() {
        let mut replies = [false, false, false, false, true].into_iter();
        let mut operations = Vec::new();
        let mut notify = |operation| {
            operations.push(operation);
            replies.next().unwrap()
        };
        assert!(!register_tray_icon(NIM_ADD, &mut notify));
        assert!(!register_tray_icon(NIM_ADD, &mut notify));
        assert!(register_tray_icon(NIM_ADD, &mut notify));
        assert_eq!(
            operations,
            [NIM_ADD, NIM_MODIFY, NIM_ADD, NIM_MODIFY, NIM_ADD]
        );

        let mut operations = Vec::new();
        assert!(register_tray_icon(NIM_ADD, |op| {
            operations.push(op);
            op == NIM_MODIFY
        }));
        assert_eq!(operations, [NIM_ADD, NIM_MODIFY]);
        let mut operations = Vec::new();
        assert!(register_tray_icon(NIM_MODIFY, |op| {
            operations.push(op);
            op == NIM_ADD
        }));
        assert_eq!(operations, [NIM_MODIFY, NIM_ADD]);
    }
    #[test]
    fn a_new_launch_does_not_reuse_an_older_version() {
        assert!(super::previous_version("Jkeyboard v0.3.0"));
        assert!(super::previous_version("Jkeyboard v0.3.1"));
        assert!(!super::previous_version(concat!(
            "Jkeyboard v",
            env!("CARGO_PKG_VERSION")
        )));
        assert!(super::previous_version("Jkeyboard v0.3.50"));
        assert!(!super::previous_version("Other application"));
    }
}

pub fn run() {
    // Set before creating any HWND; do not rely solely on the embedded manifest.
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let smoke = args.iter().any(|arg| arg == "--self-test");
    let tray = args.iter().any(|arg| arg == "--tray");
    let mut wait = args.iter().any(|arg| arg == "--wait-for-previous");
    if !smoke && args.iter().any(|arg| arg == "--startup-delay") && !startup::delay_autostart() {
        return;
    }
    if !smoke && input::restricted_process() {
        unsafe {
            MessageBoxW(null_mut(),
            wide("Windows đang chạy Jkeyboard trong AppContainer và chặn chức năng gửi phím.\nHãy đóng phiên này rồi mở Jkeyboard.exe trực tiếp từ File Explorer trên Windows.").as_ptr(),
            wide("Jkeyboard - Môi trường chạy bị giới hạn").as_ptr(), MB_OK | MB_ICONWARNING);
        }
        return;
    }
    if !smoke && !STORE_BUILD {
        let preferences = Config::load();
        if preferences.flag("vRunAsAdmin") && !ui::elevated() {
            // Honor the saved mode before creating the singleton or installing hooks.
            // A cancelled UAC request must not silently leave a user-level session.
            ui::launch_elevated(null_mut(), tray);
            return;
        }
        if preferences.flag("vRunWithWindows") || args.iter().any(|arg| arg == "--sync-startup") {
            if let Err(problem) = config::startup(
                preferences.flag("vRunWithWindows"),
                preferences.flag("vRunAsAdmin"),
            ) {
                unsafe {
                    MessageBoxW(null_mut(),
                        wide(&format!("Không cập nhật được khởi động cùng Windows:\n{problem}\n\nKiểm tra lại tùy chọn trong phần Hệ thống.")).as_ptr(),
                        wide("Jkeyboard - Khởi động cùng Windows").as_ptr(), MB_OK | MB_ICONWARNING);
                }
            }
        }
    }
    let class = wide(if smoke {
        "Jkeyboard.Smoke"
    } else {
        if STORE_BUILD {
            "Jkeyboard.Store.Main"
        } else {
            "Jkeyboard.Main"
        }
    });
    let name = wide(if smoke {
        r"Local\Jkeyboard.Smoke"
    } else {
        if STORE_BUILD {
            r"Local\Jkeyboard.Store"
        } else {
            r"Local\Jkeyboard.Desktop"
        }
    });
    let mut mutex = null_mut();
    let mut already_running = false;
    for attempt in 0..40 {
        mutex = unsafe { CreateMutexW(null_mut(), 0, name.as_ptr()) };
        if mutex.is_null() {
            return;
        }
        already_running = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        if !already_running {
            break;
        }
        let running = unsafe { FindWindowW(class.as_ptr(), std::ptr::null()) };
        if !wait && !smoke && !running.is_null() {
            let mut title = [0u16; 128];
            let count = unsafe { GetWindowTextW(running, title.as_mut_ptr(), 128) }.max(0) as usize;
            let title = String::from_utf16_lossy(&title[..count]);
            if previous_version(&title) {
                // Ask the previous version to save and exit through its existing Exit command.
                // Never terminate it or leave a new launch silently displaying an old version.
                wait = true;
                unsafe {
                    PostMessageW(running, WM_COMMAND, 142, 0);
                }
            }
        }
        if !wait || attempt == 39 {
            break;
        }
        unsafe {
            CloseHandle(mutex);
        }
        mutex = null_mut();
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    if mutex.is_null() {
        return;
    }
    if already_running {
        let running = unsafe { FindWindowW(class.as_ptr(), std::ptr::null()) };
        if !running.is_null() && !tray {
            unsafe {
                ShowWindow(running, SW_RESTORE);
                SetForegroundWindow(running);
            }
        }
        unsafe {
            CloseHandle(mutex);
        }
        return;
    }
    let module = unsafe { GetModuleHandleW(std::ptr::null()) };
    let initial = State::new(module, smoke);
    use windows_sys::Win32::UI::Controls::{
        InitCommonControlsEx, ICC_BAR_CLASSES, ICC_LISTVIEW_CLASSES, INITCOMMONCONTROLSEX,
    };
    unsafe {
        InitCommonControlsEx(&INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_BAR_CLASSES | ICC_LISTVIEW_CLASSES,
        });
    }
    let class_parameters = WNDCLASSW {
        lpfnWndProc: Some(wndproc),
        hInstance: module,
        hIcon: initial.icon,
        hCursor: unsafe { LoadCursorW(null_mut(), IDC_ARROW) },
        hbrBackground: (windows_sys::Win32::Graphics::Gdi::COLOR_WINDOW + 1) as _,
        lpszClassName: class.as_ptr(),
        ..unsafe { zeroed() }
    };
    if unsafe { RegisterClassW(&class_parameters) } == 0 {
        unsafe {
            CloseHandle(mutex);
        }
        std::process::exit(2);
    }
    APP_STATE.with(|state| *state.borrow_mut() = Some(initial));
    let dpi = unsafe { GetDpiForSystem() };
    let title = wide("Jkeyboard — Cài đặt");
    let size = |v| v * dpi as i32 / 96;
    let win = unsafe {
        CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            size(700),
            size(586),
            null_mut(),
            null_mut(),
            module,
            null_mut(),
        )
    };
    if win.is_null() {
        unsafe {
            CloseHandle(mutex);
        }
        std::process::exit(3);
    }
    APP_STATE.with(|slot| {
        let mut slot=slot.borrow_mut();
        let state=slot.as_mut().unwrap();
        position(state,false);
        state.hooks();
        state.tray(NIM_ADD);
        if smoke {
            unsafe { PostMessageW(win, if std::env::var_os("JKEYBOARD_UI_CAPTURE_DIR").is_some() { visual_test::MESSAGE } else { APP_SMOKE },0,0); }
        } else {
            context::start(state.config.flag("vPasswordCompatibility"));
            state.hotkey();
            let show_settings = (!tray && state.config.flag("vShowOnStartUp")) || state.keyboard.is_null();
            // An unavailable notification area is temporary, not a reason to show
            // or minimize the settings at logon. The retry timer restores the icon.
            unsafe { PostMessageW(win, APP_VISIBILITY, usize::from(show_settings), 0); }
            if state.keyboard.is_null() {
                ui::error(state,"Không cài được hook bàn phím. Kiểm tra quyền hoặc dùng Khởi tạo lại trong mục Hệ thống.");
            }
        }
    });
    let mut message = MSG::default();
    let exit = loop {
        let next = unsafe { GetMessageW(&mut message, null_mut(), 0, 0) };
        if next <= 0 {
            break if next == -1 { 5 } else { message.wParam as i32 };
        }
        let handled = APP_STATE.with(|slot| {
            slot.try_borrow_mut()
                .ok()
                .and_then(|mut slot| {
                    slot.as_mut().map(|state| {
                        utility::key_message(state, &message)
                            || reference::key_message(state, &message)
                    })
                })
                .unwrap_or(false)
        });
        if handled {
            continue;
        }
        let focus_dialog = APP_STATE.with(|slot| {
            slot.borrow().as_ref().map_or(win, |state| {
                if !state.tool_window.is_null() {
                    state.tool_window
                } else if state.reference_panel.is_null() {
                    win
                } else {
                    state.reference_panel
                }
            })
        });
        if unsafe { IsDialogMessageW(focus_dialog, &message) } == 0 {
            unsafe {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    };
    APP_STATE.with(|slot| {
        if let Some(mut state) = slot.borrow_mut().take() {
            state.close();
            if !state.background.is_null() {
                unsafe {
                    windows_sys::Win32::Graphics::Gdi::DeleteObject(state.background);
                }
            }
            if !state.tool_font.is_null() {
                unsafe {
                    windows_sys::Win32::Graphics::Gdi::DeleteObject(state.tool_font);
                }
            }
            if !state.reference_heading.is_null() {
                unsafe {
                    windows_sys::Win32::Graphics::Gdi::DeleteObject(state.reference_heading);
                }
            }
            if !state.font.is_null() {
                unsafe {
                    windows_sys::Win32::Graphics::Gdi::DeleteObject(state.font);
                }
            }
        }
    });
    unsafe {
        CloseHandle(mutex);
    }
    if exit != 0 {
        std::process::exit(exit);
    }
}

fn position(state: &mut State, save: bool) {
    use windows_sys::Win32::Graphics::Gdi::{MonitorFromRect, MONITOR_DEFAULTTONULL};
    if state.smoke {
        return;
    }
    let mut rect = RECT::default();
    if unsafe { GetWindowRect(state.main, &mut rect) } == 0 {
        return;
    }
    if save {
        if unsafe { IsIconic(state.main) } == 0 {
            state.config.put_number(2, "WindowX", rect.left as u32);
            state.config.put_number(2, "WindowY", rect.top as u32);
            state.queue_save();
        }
    } else {
        let x = state.config.number(2, "WindowX", i32::MIN as u32) as i32;
        let y = state.config.number(2, "WindowY", i32::MIN as u32) as i32;
        if x == i32::MIN || y == i32::MIN {
            return;
        }
        let area = RECT {
            left: x,
            top: y,
            right: x.saturating_add(rect.right - rect.left),
            bottom: y.saturating_add(rect.bottom - rect.top),
        };
        if !unsafe { MonitorFromRect(&area, MONITOR_DEFAULTTONULL) }.is_null() {
            unsafe {
                SetWindowPos(
                    state.main,
                    null_mut(),
                    x,
                    y,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
    }
}
