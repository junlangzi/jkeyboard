use std::sync::atomic::{AtomicBool, Ordering};
static CAPTURING: AtomicBool = AtomicBool::new(false);
pub(super) fn capturing() -> bool {
    CAPTURING.load(Ordering::Acquire)
}
use super::{appearance, wide, State};
use jkeyboard::shortcuts::{Chord, SETTING_ACTIONS};
use std::{
    cell::RefCell,
    mem::{size_of, zeroed},
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::{
        CreateFontW, DeleteObject, GetMonitorInfoW, MonitorFromWindow, CLEARTYPE_QUALITY,
        DEFAULT_CHARSET, FW_SEMIBOLD, HFONT, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    },
    System::SystemServices::SS_CENTER,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

include!("keys.rs");

const FIRST_KEY: usize = 100;
const USE_KEY: usize = 10;
const CANCEL: usize = 11;
const DISPLAY: i32 = 12;
const FEATURE: usize = 20;

struct Picker {
    values: Vec<String>,
    allow_brightness: bool,
    result: Option<String>,
    unit: i32,
    font: HFONT,
    instance: HINSTANCE,
}

thread_local! {
    static PICKER:RefCell<Option<Picker>>=const {RefCell::new(None)};
}

impl Picker {
    fn scale(&self, px: i32) -> i32 {
        (px * self.unit + 17) / 34
    }

    fn visible_key(&self, key: &str, y: i32) -> bool {
        y < 238 || (self.allow_brightness && matches!(key, "BrightnessDown" | "BrightnessUp"))
    }

    fn control(
        &self,
        window: HWND,
        class: &str,
        caption: &str,
        id: usize,
        rect: (i32, i32, i32, i32),
        style: u32,
    ) {
        let (x, y, w, h) = rect;
        unsafe {
            let control = CreateWindowExW(
                0,
                wide(class).as_ptr(),
                wide(caption).as_ptr(),
                WS_VISIBLE | WS_CHILD | style,
                self.scale(x),
                self.scale(y),
                self.scale(w),
                self.scale(h),
                window,
                id as _,
                self.instance,
                null_mut(),
            );
            SendMessageW(control, WM_SETFONT, self.font as usize, 1);
        }
    }

    fn label(&self) -> String {
        let raw = self.values.join("+");
        Chord::parse(&raw).map_or(raw, |chord| chord.label())
    }

    fn update(&self, window: HWND) {
        unsafe {
            let label = Chord::parse(&self.label())
                .map(|c| c.display_label())
                .unwrap_or_else(|| self.label());
            let preview = if label.is_empty() {
                "Chưa chọn phím."
            } else {
                &label
            };
            SetDlgItemTextW(window, DISPLAY, wide(preview).as_ptr());
            EnableWindow(
                GetDlgItem(window, USE_KEY as i32),
                i32::from(Chord::parse(&self.label()).is_some()),
            );
            let feature = SETTING_ACTIONS
                .iter()
                .position(|item| self.values.iter().any(|value| value == item.1))
                .map_or(0, |i| i + 1);
            SendDlgItemMessageW(window, FEATURE as i32, CB_SETCURSEL, feature, 0);
            for (i, (_, key, ..)) in KEYS.iter().enumerate() {
                SendDlgItemMessageW(
                    window,
                    (FIRST_KEY + i) as i32,
                    BM_SETCHECK,
                    usize::from(self.values.iter().any(|value| value == key)),
                    0,
                );
            }
        }
    }
}

unsafe extern "system" fn window_proc(window: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_CREATE => {
            PICKER.with(|slot| {
                let slot = slot.borrow();
                if let Some(picker) = slot.as_ref() {
                    picker.control(
                        window,
                        "STATIC",
                        "Bấm từng phím ảo để thêm hoặc bỏ. Với bàn phím thật, giữ các phím trước rồi bấm phím tiếp theo.",
                        0,
                        (11, 11, 782, 31),
                        0,
                    );
                    picker.control(window, "STATIC", "", DISPLAY as usize, (11, 34, 782, 26), SS_CENTER as u32 | WS_BORDER);
                    for (i, (caption, key, x, y, width, height)) in KEYS.iter().enumerate() {
                        if !picker.visible_key(key, *y) {
                            continue;
                        }
                        let area = match *key {
                            "BrightnessDown" => (22, 300, 136, 34),
                            "BrightnessUp" => (169, 300, 136, 34),
                            _ => (11 + x, 68 + y, width - 3, height - 3),
                        };
                        picker.control(
                            window,
                            "BUTTON",
                            caption,
                            FIRST_KEY + i,
                            area,
                            WS_TABSTOP | BS_PUSHLIKE as u32 | BS_AUTOCHECKBOX as u32,
                        );
                    }
                    picker.control(
                        window,
                        "BUTTON",
                        "Hủy",
                        CANCEL,
                        (577, 300, 68, 34),
                        WS_TABSTOP,
                    );
                    picker.control(
                        window,
                        "BUTTON",
                        "Dùng phím này",
                        USE_KEY,
                        (656, 300, 102, 34),
                        WS_TABSTOP,
                    );
                    if picker.allow_brightness {
                        picker.control(window, "STATIC", "Bật/tắt tính năng:", 0, (22, 346, 145, 28), 0);
                        picker.control(window, "COMBOBOX", "", FEATURE, (170, 342, 340, 240), WS_TABSTOP | CBS_DROPDOWNLIST as u32 | WS_VSCROLL);
                        for label in std::iter::once("Chọn tính năng của Jkeyboard…").chain(SETTING_ACTIONS.iter().map(|item| item.3)) {
                            SendDlgItemMessageW(window, FEATURE as i32, CB_ADDSTRING, 0, wide(label).as_ptr() as isize);
                        }
                    }
                    picker.update(window);
                }
            });
            0
        }
        WM_COMMAND => {
            let id = w & 0xffff;
            if id == FEATURE && (w >> 16) as u32 == CBN_SELCHANGE {
                let index =
                    unsafe { SendDlgItemMessageW(window, FEATURE as i32, CB_GETCURSEL, 0, 0) };
                if index > 0 {
                    PICKER.with(|slot| {
                        if let Some(picker) = slot.borrow_mut().as_mut() {
                            if let Some(item) = SETTING_ACTIONS.get(index as usize - 1) {
                                picker.values = vec![item.1.into()];
                                picker.update(window);
                            }
                        }
                    });
                }
            } else if id == CANCEL || id == USE_KEY {
                if id == USE_KEY {
                    PICKER.with(|slot| {
                        if let Some(picker) = slot.borrow_mut().as_mut() {
                            picker.result = Chord::parse(&picker.label()).map(|key| key.label());
                        }
                    });
                }
                unsafe {
                    DestroyWindow(window);
                }
            } else if let Some((_, key, _, y, ..)) =
                id.checked_sub(FIRST_KEY).and_then(|i| KEYS.get(i))
            {
                PICKER.with(|slot| {
                    if let Some(picker) = slot
                        .borrow_mut()
                        .as_mut()
                        .filter(|p| p.visible_key(key, *y))
                    {
                        if let Some(i) = picker.values.iter().position(|value| value == key) {
                            picker.values.remove(i);
                        } else {
                            if matches!(*key, "BrightnessDown" | "BrightnessUp")
                                || Chord::parse(&picker.label())
                                    .is_some_and(|chord| chord.action().is_some())
                            {
                                picker.values.clear();
                            }
                            picker.values.push((*key).into());
                        }
                        picker.update(window);
                    }
                });
            }
            0
        }
        WM_CLOSE => {
            unsafe { DestroyWindow(window) };
            0
        }
        _ => unsafe { DefWindowProcW(window, msg, w, l) },
    }
}

pub fn choose(state: &State, initial: &str, allow_brightness: bool) -> Option<String> {
    let class = wide("Jkeyboard.KeyPicker");
    let window_class = WNDCLASSW {
        hInstance: state.instance,
        lpfnWndProc: Some(window_proc),
        hCursor: unsafe { LoadCursorW(null_mut(), IDC_ARROW) },
        lpszClassName: class.as_ptr(),
        ..unsafe { zeroed() }
    };
    unsafe {
        RegisterClassW(&window_class);
    }
    let values = Chord::parse(initial)
        .map(|c| c.label().split('+').map(str::to_owned).collect())
        .unwrap_or_default();
    let owner = state.ui_window();
    let mut monitor = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..unsafe { zeroed() }
    };
    unsafe {
        GetMonitorInfoW(
            MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST),
            &mut monitor,
        );
    }
    let work = monitor.rcWork;
    let unit = ((38 * state.dpi as i32 + 48) / 96)
        .min((work.right - work.left - 64) / 23)
        .min((work.bottom - work.top - 80) / if allow_brightness { 13 } else { 11 })
        .max(18);
    let font = unsafe {
        CreateFontW(
            -((9 * state.dpi as i32 + 36) / 72),
            0,
            0,
            0,
            FW_SEMIBOLD as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            0,
            0,
            CLEARTYPE_QUALITY as u32,
            0,
            wide("Segoe UI Semibold").as_ptr(),
        )
    };
    let mut reference_combo = RECT::default();
    unsafe {
        GetWindowRect(
            GetDlgItem(state.reference_panel, 1000),
            &mut reference_combo,
        );
    }
    let feature_height =
        (reference_combo.bottom - reference_combo.top).max((28 * state.dpi as i32 + 48) / 96);
    PICKER.with(|slot| {
        *slot.borrow_mut() = Some(Picker {
            values,
            result: None,
            allow_brightness,
            unit,
            font: if font.is_null() {
                state.ui_font()
            } else {
                font
            },
            instance: state.instance,
        })
    });
    let style = WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
    let ex_style = WS_EX_DLGMODALFRAME;
    let pad = unit / 3;
    let mut outer = RECT {
        right: 23 * unit + 2 * pad,
        bottom: if allow_brightness {
            11 * unit + 3 * pad
        } else {
            19 * unit / 2 + 3 * pad
        },
        ..RECT::default()
    };
    unsafe {
        AdjustWindowRectEx(&mut outer, style, 0, ex_style);
    }
    let width = outer.right - outer.left;
    let height = outer.bottom - outer.top;
    let window = unsafe {
        CreateWindowExW(
            ex_style,
            class.as_ptr(),
            wide("Jkeyboard v0.3.5 - Chọn phím nhanh").as_ptr(),
            style,
            (work.left + work.right - width) / 2,
            (work.top + work.bottom - height) / 2,
            width,
            height,
            state.ui_window(),
            null_mut(),
            state.instance,
            null_mut(),
        )
    };
    if window.is_null() {
        PICKER.with(|slot| slot.borrow_mut().take());
        if !font.is_null() {
            unsafe {
                DeleteObject(font);
            }
        }
        return None;
    }
    CAPTURING.store(true, Ordering::Release);
    appearance::style_controls(state, window);
    // Apply after SetWindowTheme: native theme changes reset combo selection height.
    if allow_brightness {
        let border = (6 * state.dpi as i32 + 48) / 96;
        unsafe {
            SendDlgItemMessageW(
                window,
                FEATURE as i32,
                CB_SETITEMHEIGHT,
                usize::MAX,
                (feature_height - border).max(16) as isize,
            );
            SendDlgItemMessageW(
                window,
                FEATURE as i32,
                CB_SETITEMHEIGHT,
                0,
                feature_height as isize,
            );
        }
    }
    unsafe {
        EnableWindow(state.ui_window(), 0);
        if state.smoke {
            let valid = super::widgets::validate_auxiliary_chrome(window)
                && windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(GetDlgItem(
                    window,
                    USE_KEY as i32,
                )) != 0
                && (!allow_brightness
                    || SendDlgItemMessageW(window, FEATURE as i32, CB_GETCOUNT, 0, 0)
                        == SETTING_ACTIONS.len() as isize + 1);
            PostMessageW(window, WM_COMMAND, if valid { USE_KEY } else { CANCEL }, 0);
        } else {
            ShowWindow(window, SW_SHOWNORMAL);
        }
    }
    super::visual_test::modal(
        state,
        window,
        if allow_brightness {
            "key-picker-features"
        } else {
            "key-picker"
        },
    );
    let mut msg = MSG::default();
    while unsafe { IsWindow(window) } != 0 {
        match unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) } {
            -1 => break,
            0 => {
                unsafe {
                    PostQuitMessage(msg.wParam as i32);
                }
                break;
            }
            _ => {
                if capture_key(window, &msg) {
                    continue;
                }
                if msg.message == WM_KEYDOWN && msg.wParam == usize::from(VK_ESCAPE) {
                    unsafe {
                        DestroyWindow(window);
                    }
                } else if unsafe { IsDialogMessageW(window, &msg) } == 0 {
                    unsafe {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
            }
        }
    }
    unsafe {
        EnableWindow(state.ui_window(), 1);
        if IsWindow(window) != 0 {
            DestroyWindow(window);
        }
        if !state.smoke {
            SetActiveWindow(state.ui_window());
            SetForegroundWindow(state.ui_window());
        }
    }
    if !font.is_null() {
        unsafe {
            DeleteObject(font);
        }
    }
    CAPTURING.store(false, Ordering::Release);
    PICKER.with(|slot| slot.borrow_mut().take().and_then(|picker| picker.result))
}

fn capture_key(window: HWND, msg: &MSG) -> bool {
    if !matches!(msg.message, WM_KEYDOWN | WM_SYSKEYDOWN)
        || (msg.hwnd != window && unsafe { IsChild(window, msg.hwnd) } == 0)
    {
        return false;
    }
    PICKER.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(picker) = slot.as_mut() else {
            return false;
        };
        let vk = msg.wParam as u16;
        if vk == VK_ESCAPE {
            return false;
        }
        if msg.lParam & (1 << 30) != 0 {
            return true;
        }
        let key = match vk {
            VK_CONTROL | VK_LCONTROL | VK_RCONTROL => "Ctrl".to_owned(),
            VK_MENU | VK_LMENU | VK_RMENU => "Alt".to_owned(),
            VK_SHIFT | VK_LSHIFT | VK_RSHIFT => "Shift".to_owned(),
            VK_LWIN | VK_RWIN => "Win".to_owned(),
            _ => Chord {
                modifiers: 0,
                keys: vec![jkeyboard::shortcuts::Key {
                    vk,
                    numpad_enter: vk == VK_RETURN && msg.lParam & (1 << 24) != 0,
                }],
            }
            .label(),
        };
        if Chord::parse(&key).is_none() && !matches!(key.as_str(), "Ctrl" | "Alt" | "Shift" | "Win")
        {
            return true;
        }
        if Chord::parse(&picker.label()).is_some_and(|chord| chord.action().is_some()) {
            picker.values.clear();
        }
        if !picker.values.contains(&key) {
            picker.values.push(key);
        }
        picker.update(window);
        true
    })
}
