use super::{
    advanced, appearance, apps,
    config::{self, FLAGS},
    picker, reference, utility, wide, widgets, State, APP_STATE,
};
use jkeyboard::{
    codec::{self, Encoding},
    macros::Macros,
    shortcuts,
};
use std::{
    mem::{size_of, zeroed},
    os::windows::ffi::OsStrExt,
    path::PathBuf,
    ptr::null_mut,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{DataExchange::*, Memory::*, Threading::*},
    UI::{
        Controls::{Dialogs::*, DRAWITEMSTRUCT, EM_SETLIMITTEXT, TBM_SETPOS, TBM_SETRANGE},
        Shell::*,
        WindowsAndMessaging::*,
    },
};

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Page {
    Input,
    Macros,
    Shortcuts,
    Applications,
    Convert,
    System,
    Appearance,
    About,
}
const PAGES: &[(Page, &str)] = &[
    (Page::Input, "Bộ gõ"),
    (Page::Macros, "Gõ tắt"),
    (Page::Shortcuts, "Tổ hợp phím"),
    (Page::Applications, "Ứng dụng"),
    (Page::Convert, "Chuyển mã"),
    (Page::System, "Hệ thống"),
    (Page::Appearance, "Giao diện"),
    (Page::About, "Giới thiệu"),
];
pub const INPUTS: &[&str] = &["Telex", "VNI", "Simple Telex 1", "Simple Telex 2"];
pub const CODES: &[&str] = &[
    "Unicode",
    "TCVN3 (ABC)",
    "VNI Windows",
    "Unicode tổ hợp",
    "CP1258",
];
const ID_LANGUAGE: i32 = 110;
const ID_METHOD: i32 = 111;
const ID_ENCODING: i32 = 112;
const ID_STATUS: i32 = 113;
const ID_MACRO_TEXT: i32 = 121;
const ID_RULE_TEXT: i32 = 122;
const ID_RULES_ON: i32 = 123;
const ID_PROFILE_TEXT: i32 = 124;
const ID_CONVERT_FROM: i32 = 126;
const ID_CONVERT_TO: i32 = 127;
const ID_CONVERT_TEXT: i32 = 128;
const ID_HOTKEY: i32 = 129;
const ID_APPLY: i32 = 140;
const ID_HIDE: i32 = 141;
const ID_EXIT: i32 = 142;
const ID_IMPORT: i32 = 143;
const ID_EXPORT: i32 = 144;
const ID_CONVERT: i32 = 145;
const ID_CLIPBOARD: i32 = 146;
const ID_RECOVER: i32 = 147;
const ID_PAUSE: i32 = 148;
const ID_ADMIN: i32 = 149;
const ID_RESUME: i32 = 150;
const ID_PAUSE_KEYS: i32 = 151;
const ID_SHOW: i32 = 152;
const ID_TOGGLE: i32 = 153;
const ID_RESET: i32 = 154;
const ID_THEME: i32 = 155;
const ID_OPACITY: i32 = 156;
const TBM_GETPOS: u32 = WM_USER;
const ID_SOURCE: i32 = 157;
const ID_TARGET: i32 = 158;
const ID_SCOPE: i32 = 159;
const ID_PICK_SOURCE: i32 = 160;
const ID_PICK_TARGET: i32 = 161;
const ID_ADD_RULE: i32 = 162;
const ID_BROWSE_APP: i32 = 163;
const ID_LEGACY: i32 = 164;
const ID_SCOPE_MODE: i32 = 165;
const ID_SCOPE_APPS: i32 = 166;
const ID_BACK_MAIN: i32 = 167;
const MENU_ADVANCED: i32 = 8300;
const MENU_RULES: i32 = 8301;
const MENU_SPELLING: i32 = 8303;
const MENU_SMART: i32 = 8304;
const MENU_MACRO: i32 = 8305;
const MENU_MACRO_TABLE: i32 = 8306;
const MENU_CONVERTER: i32 = 8307;
const MENU_QUICK_CONVERT: i32 = 8308;
const MENU_KEYS: i32 = 8309;
const MENU_PAUSE_ALL: i32 = 8310;
const MENU_PAUSE_KEYS: i32 = 8320;
const MENU_METHOD: i32 = 8330;
const MENU_ENCODING: i32 = 8340;
const ACCENT_START: i32 = 300;
const EFFECTS: &[(&str, &str)] = &[
    ("UIAnimation", "Hoạt ảnh mở và đóng"),
    ("UIClickSound", "Âm thanh khi bấm"),
    ("UIHoverSound", "Âm thanh khi rê chuột"),
    ("UILanguageSound", "Âm thanh chuyển ngôn ngữ"),
];

fn scale(state: &State, pixels: i32) -> i32 {
    ((pixels as i64 * state.dpi as i64 + 48) / 96) as i32
}

fn child(
    state: &State,
    class: &str,
    text: &str,
    style: u32,
    rect: (i32, i32, i32, i32),
    id: i32,
) -> HWND {
    let (x, y, w, h) = rect;
    let button_class = class == "BUTTON";
    let class = wide(class);
    let text = wide(text);
    let hwnd = unsafe {
        CreateWindowExW(
            if class == wide("EDIT") {
                WS_EX_CLIENTEDGE
            } else {
                0
            },
            class.as_ptr(),
            text.as_ptr(),
            WS_CHILD | WS_VISIBLE | style,
            scale(state, x),
            scale(state, y),
            scale(state, w),
            scale(state, h),
            state.ui_window(),
            id as usize as _,
            state.instance,
            null_mut(),
        )
    };
    if !hwnd.is_null() && !state.ui_font().is_null() {
        unsafe {
            SendMessageW(hwnd, WM_SETFONT, state.ui_font() as usize, 1);
        }
    }
    if button_class {
        appearance::feedback(hwnd, state.ui_window());
    }
    hwnd
}

fn label(state: &State, text: &str, x: i32, y: i32, w: i32, h: i32, id: i32) {
    child(state, "STATIC", text, 0, (x, y, w, h), id);
}

fn button(state: &State, text: &str, x: i32, y: i32, w: i32, id: i32) {
    child(
        state,
        "BUTTON",
        text,
        WS_TABSTOP | BS_PUSHBUTTON as u32,
        (x, y, w, 31),
        id,
    );
}

fn combo(state: &State, items: &[&str], x: i32, y: i32, w: i32, id: i32, index: usize) {
    let hwnd = child(
        state,
        "COMBOBOX",
        "",
        WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
        (x, y, w, 170),
        id,
    );
    for item in items {
        let item = wide(item);
        unsafe {
            SendMessageW(hwnd, CB_ADDSTRING, 0, item.as_ptr() as isize);
        }
    }
    unsafe {
        SendMessageW(hwnd, CB_SETCURSEL, index, 0);
    }
}

fn check(state: &State, text: &str, x: i32, y: i32, w: i32, id: i32, value: bool) {
    let control = child(
        state,
        "BUTTON",
        text,
        WS_TABSTOP | BS_AUTOCHECKBOX as u32,
        (x, y, w, 26),
        id,
    );
    unsafe {
        SendMessageW(control, BM_SETCHECK, usize::from(value), 0);
    }
}

fn checked(state: &State, id: i32) -> bool {
    unsafe { SendDlgItemMessageW(state.ui_window(), id, BM_GETCHECK, 0, 0) == 1 }
}

fn selected(state: &State, id: i32) -> Option<usize> {
    let value = unsafe { SendDlgItemMessageW(state.ui_window(), id, CB_GETCURSEL, 0, 0) };
    usize::try_from(value).ok()
}

fn set_text(state: &State, id: i32, text: &str) {
    unsafe {
        SetDlgItemTextW(state.ui_window(), id, wide(text).as_ptr());
    }
}

fn read_text(state: &State, id: i32) -> String {
    let control = unsafe { GetDlgItem(state.ui_window(), id) };
    let length = unsafe { GetWindowTextLengthW(control) }.max(0);
    let mut text = vec![0; length as usize + 1];
    let size = unsafe { GetWindowTextW(control, text.as_mut_ptr(), length + 1) }.max(0) as usize;
    String::from_utf16_lossy(&text[..size])
}

fn editor(state: &State, value: &str, y: i32, height: i32, id: i32) {
    let edit = child(
        state,
        "EDIT",
        value,
        WS_TABSTOP
            | WS_VSCROLL
            | WS_HSCROLL
            | ES_MULTILINE as u32
            | ES_WANTRETURN as u32
            | ES_AUTOVSCROLL as u32
            | ES_AUTOHSCROLL as u32,
        (24, y, 634, height),
        id,
    );
    unsafe {
        SendMessageW(edit, EM_SETLIMITTEXT, 1024 * 1024, 0);
    }
}

fn flag_rows(state: &State, ids: &[u16], start_y: i32) {
    for (index, id) in ids.iter().enumerate() {
        if let Some(&(_, key, text, _)) = FLAGS.iter().find(|item| item.0 == *id) {
            let x = if index % 2 == 0 { 24 } else { 340 };
            let y = start_y + (index as i32 / 2) * 36;
            check(
                state,
                text,
                x,
                y,
                308,
                i32::from(*id),
                state.config.flag(key),
            );
        }
    }
}

pub fn layout(state: &mut State) {
    if state.tool_window.is_null() && !state.reference_panel.is_null() {
        unsafe {
            DestroyWindow(state.reference_panel);
        }
        state.reference_panel = null_mut();
        state.reference_pages = [null_mut(); 3];
        unsafe {
            SetWindowLongPtrW(
                state.ui_window(),
                GWL_STYLE,
                (WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN)
                    as isize,
            );
            SetWindowTextW(
                state.ui_window(),
                wide("Jkeyboard — Cài đặt nâng cao").as_ptr(),
            );
            SetWindowPos(
                state.ui_window(),
                null_mut(),
                0,
                0,
                scale(state, 700),
                scale(state, 586),
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }
    loop {
        let child = unsafe { GetWindow(state.ui_window(), GW_CHILD) };
        if child.is_null() {
            break;
        }
        if unsafe { DestroyWindow(child) } == 0 {
            break;
        }
    }
    let previous = state.ui_font();
    if !previous.is_null() {
        unsafe {
            DeleteObject(previous);
        }
    }
    let font = unsafe {
        CreateFontW(
            -(((8 * state.dpi as i32 + 36) / 72 * 135 + 50) / 100),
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

    if state.tool_window.is_null() {
        state.font = font;
    } else {
        state.tool_font = font;
    }
    let visible: &[usize] = if state.tool_window.is_null() {
        &[0, 1, 2, 3, 4, 5, 6]
    } else if matches!(state.page, Page::Macros | Page::Convert) {
        &[]
    } else {
        &[2, 3, 6, 5]
    };
    for (position, &index) in visible.iter().enumerate() {
        let (page, text) = PAGES[index];
        let text = if !state.tool_window.is_null() && page == Page::System {
            "Sao lưu"
        } else {
            text
        };
        let x = 23 + position as i32 * if state.tool_window.is_null() { 91 } else { 131 };
        let style = if state.page == page {
            BS_DEFPUSHBUTTON
        } else {
            BS_PUSHBUTTON
        };
        child(
            state,
            "BUTTON",
            text,
            WS_TABSTOP | style as u32,
            (
                x,
                17,
                if state.tool_window.is_null() { 88 } else { 122 },
                34,
            ),
            200 + index as i32,
        );
    }

    match state.page {
        Page::About => {
            label(state, "Jkeyboard", 24, 30, 500, 36, -1);
            label(state, "Tác giả: Junlangzi", 24, 80, 500, 28, -1);
            label(
                state,
                "https://github.com/junlangzi/jkeyboard",
                24,
                122,
                620,
                32,
                -1,
            );
        }
        Page::Input => {
            label(state, "CHẾ ĐỘ GÕ", 24, 69, 400, 22, -1);
            label(state, "Ngôn ngữ", 24, 104, 96, 21, -1);
            combo(
                state,
                &["Tiếng Việt", "Tiếng Anh"],
                127,
                99,
                196,
                ID_LANGUAGE,
                usize::from(!state.config.vietnamese),
            );
            label(state, "Kiểu gõ", 24, 146, 84, 21, -1);
            combo(
                state,
                INPUTS,
                127,
                142,
                196,
                ID_METHOD,
                state.config.opts.method as usize,
            );
            label(state, "Bảng mã", 342, 146, 89, 21, -1);
            combo(
                state,
                CODES,
                429,
                142,
                230,
                ID_ENCODING,
                state.config.opts.encoding as usize,
            );
            flag_rows(
                state,
                &[30, 32, 31, 33, 34, 35, 36, 37, 38, 39, 46, 47],
                183,
            );
            label(
                state,
                "Phím chuyển Việt/Anh (ví dụ Ctrl+Shift hoặc Ctrl+Alt+F12)",
                24,
                411,
                630,
                23,
                -1,
            );
            let hotkey = hotkey_label(state.config.hotkey);
            child(
                state,
                "EDIT",
                &hotkey,
                WS_TABSTOP,
                (24, 437, 205, 27),
                ID_HOTKEY,
            );
            button(state, "Lưu phím chuyển", 246, 434, 156, ID_APPLY);
        }
        Page::Macros => {
            label(state, "GÕ TẮT", 24, 70, 400, 22, -1);
            flag_rows(state, &[40, 41, 42], 99);
            label(
                state,
                "Mỗi dòng nhập từ gõ tắt, dấu hai chấm và nội dung. Ví dụ tv:Tiếng Việt.",
                24,
                171,
                634,
                25,
                -1,
            );
            let text = state.config.entries_for_macros.export_text();
            editor(
                state,
                text.split_once('\n').map_or("", |(_, body)| body),
                202,
                260,
                ID_MACRO_TEXT,
            );
            button(state, "Lưu gõ tắt", 24, 474, 134, ID_APPLY);
        }
        Page::Shortcuts => {
            label(state, "TÙY CHỈNH PHÍM", 24, 70, 450, 24, -1);
            check(
                state,
                "Bật tùy chỉnh phím",
                24,
                104,
                265,
                ID_RULES_ON,
                state.config.key_rules_on,
            );
            label(
                state,
                "Mỗi dòng: phím gốc=phím thay thế, rồi Tab và phạm vi nếu cần.",
                24,
                142,
                634,
                23,
                -1,
            );
            label(
                state,
                "Ví dụ Ctrl+A+C=F5. Phạm vi dùng all, *.exe riêng hoặc *;!notepad.exe.",
                24,
                165,
                634,
                23,
                -1,
            );
            let rules: String = state
                .config
                .rules
                .iter()
                .map(|r| format!("{}={}\t{}\r\n", r.source.label(), r.target.label(), r.scope))
                .collect();
            editor(state, &rules, 196, 140, ID_RULE_TEXT);
            label(state, "Tổ hợp gốc", 24, 350, 244, 24, -1);
            label(state, "Tổ hợp thay thế", 347, 350, 244, 24, -1);
            child(state, "EDIT", "", WS_TABSTOP, (24, 377, 225, 30), ID_SOURCE);
            child(
                state,
                "EDIT",
                "",
                WS_TABSTOP,
                (347, 377, 232, 30),
                ID_TARGET,
            );
            button(state, "Chọn", 257, 377, 68, ID_PICK_SOURCE);
            button(state, "Chọn", 588, 377, 70, ID_PICK_TARGET);
            label(state, "Phạm vi áp dụng", 24, 426, 140, 24, -1);
            combo(
                state,
                &[
                    "Toàn bộ ứng dụng (all)",
                    "Toàn bộ ứng dụng trừ ứng dụng",
                    "Ứng dụng riêng lẻ",
                ],
                169,
                421,
                340,
                ID_SCOPE_MODE,
                0,
            );
            child(state, "EDIT", "all", 0, (0, 0, 0, 0), ID_SCOPE);
            button(state, "Thêm dòng", 524, 420, 134, ID_ADD_RULE);
            button(state, "Lưu tổ hợp", 24, 474, 136, ID_APPLY);
            button(state, "Quét App…", 173, 474, 127, ID_SCOPE_APPS);
        }
        Page::Applications => {
            label(state, "CẤU HÌNH THEO ỨNG DỤNG", 24, 70, 634, 23, -1);
            label(state,"Mỗi dòng: tên tệp EXE, ngôn ngữ, kiểu gõ, bật phím tùy chỉnh. Các ô cách bằng Tab.",24,104,634,40,-1);
            label(state,"Ngôn ngữ: -1 mặc định, 0 Anh, 1 Việt. Kiểu gõ: -1 mặc định, 0–3 như danh sách bộ gõ.",24,146,634,42,-1);
            label(
                state,
                "Phím tùy chỉnh: 0 tắt hoặc 1 bật.",
                24,
                190,
                634,
                24,
                -1,
            );
            let profiles = state
                .config
                .string(2, "Profiles")
                .replace("\r\n", "\n")
                .replace('\n', "\r\n");
            editor(state, &profiles, 220, 241, ID_PROFILE_TEXT);
            button(state, "Lưu ứng dụng", 24, 474, 138, ID_APPLY);
            button(state, "Tìm tệp EXE…", 175, 474, 142, ID_BROWSE_APP);
        }
        Page::Convert => {
            label(state, "CHUYỂN BẢNG MÃ", 24, 70, 550, 23, -1);
            label(state, "Từ bảng mã", 24, 103, 214, 25, -1);
            label(state, "Sang bảng mã", 342, 103, 214, 25, -1);
            combo(
                state,
                CODES,
                24,
                132,
                298,
                ID_CONVERT_FROM,
                state.config.number(0, "convertToolFromCode", 0).min(4) as usize,
            );
            combo(
                state,
                CODES,
                342,
                132,
                316,
                ID_CONVERT_TO,
                state.config.number(0, "convertToolToCode", 0).min(4) as usize,
            );
            for (i, (key, text)) in converter_flags().iter().enumerate() {
                check(
                    state,
                    text,
                    24 + (i % 3) as i32 * 208,
                    177 + (i / 3) as i32 * 31,
                    200,
                    60 + i as i32,
                    state.config.number(0, key, 0) != 0,
                );
            }
            editor(state, "", 247, 215, ID_CONVERT_TEXT);
            button(state, "Chuyển nội dung", 24, 474, 155, ID_CONVERT);
            button(state, "Chuyển clipboard", 191, 474, 166, ID_CLIPBOARD);
        }
        Page::Appearance => {
            label(state, "GIAO DIỆN", 24, 70, 610, 24, -1);
            combo(
                state,
                appearance::THEMES,
                24,
                105,
                231,
                ID_THEME,
                state.config.number(0, "vTheme", 1).min(8) as usize,
            );
            label(state, "TÙY CHỈNH ĐỘ TRONG SUỐT", 24, 153, 610, 24, -1);
            let track = child(
                state,
                "msctls_trackbar32",
                "",
                WS_TABSTOP,
                (24, 179, 610, 37),
                ID_OPACITY,
            );
            let opacity = state
                .config
                .number(2, "AeroAlphaSharp", 255)
                .clamp(191, 255);
            unsafe {
                SendMessageW(track, TBM_SETRANGE, 1, (255 << 16) | 191);
                SendMessageW(track, TBM_SETPOS, 1, opacity as isize);
            }
            label(state, "MÀU SẮC", 24, 226, 610, 24, -1);
            for (index, _) in appearance::PALETTE.iter().enumerate() {
                child(
                    state,
                    "BUTTON",
                    &format!("Màu {}", index + 1),
                    WS_TABSTOP | BS_OWNERDRAW as u32,
                    (
                        24 + (index % 10) as i32 * 62,
                        255 + (index / 10) as i32 * 36,
                        48,
                        28,
                    ),
                    ACCENT_START + index as i32,
                );
            }
            label(state, "HIỆU ỨNG VÀ ÂM THANH", 24, 345, 610, 24, -1);
            for (i, (key, text)) in EFFECTS.iter().enumerate() {
                check(
                    state,
                    text,
                    24 + (i % 2) as i32 * 315,
                    376 + (i / 2) as i32 * 35,
                    300,
                    70 + i as i32,
                    state.config.ui_flag(key, true),
                );
            }
        }
        Page::System => {
            label(state, "HỆ THỐNG", 24, 70, 610, 24, -1);
            flag_rows(state, &[43, 44, 45, 48, 49, 50], 92);
            button(state, "Chạy với quyền quản trị", 24, 187, 203, ID_ADMIN);
            button(state, "Khởi tạo lại hook", 242, 187, 162, ID_RECOVER);
            button(state, "Cài đặt gốc", 418, 187, 131, ID_RESET);
            label(state, "SAO LƯU", 24, 239, 610, 24, -1);
            button(state, "Xuất cấu hình…", 24, 268, 156, ID_EXPORT);
            button(state, "Nhập cấu hình…", 195, 268, 158, ID_IMPORT);
            button(state, "Nhập cài đặt bản trước", 368, 268, 177, ID_LEGACY);
            label(state, "THÔNG TIN CHẨN ĐOÁN", 24, 327, 610, 24, -1);
            let startup = if startup_present(state.config.flag("vRunAsAdmin")) {
                "Đã đăng ký"
            } else {
                "Chưa đăng ký"
            };
            label(state,&format!("Hook bàn phím: {}\r\nChạy quyền quản trị: {}\r\nKhởi động cùng Windows: {}\r\nSố lần khởi tạo lại: {}",
                if state.keyboard.is_null() {"Chưa cài đặt"} else {"Đã cài đặt"},
                if elevated() {"Đang bật"} else {"Người dùng thường"},startup,state.recovered),24,354,625,110,-1);
        }
    }
    label(state, "", 24, 516, 450, 24, ID_STATUS);
    if state.tool_window.is_null() {
        button(state, "Quay lại", 478, 509, 77, ID_BACK_MAIN);
        button(state, "Thoát", 567, 509, 91, ID_EXIT);
    } else {
        button(state, "Đóng", 567, 509, 91, ID_BACK_MAIN);
    }
    sync_input(state);
    unsafe {
        InvalidateRect(state.ui_window(), std::ptr::null(), 1);
    }
}

pub fn sync_input(state: &State) {
    super::remap_hook::publish(state);
    if !state.reference_panel.is_null() {
        reference::sync(state);
        if state.tool_window.is_null() {
            return;
        }
    }
    if state.page == Page::Input {
        unsafe {
            SendDlgItemMessageW(
                state.ui_window(),
                ID_LANGUAGE,
                CB_SETCURSEL,
                usize::from(!state.config.vietnamese),
                0,
            );
        }
    }
    set_text(state, ID_STATUS, &status_text(state));
}

pub fn status_text(state: &State) -> String {
    let status = if state.paused(1) {
        "Tạm dừng bộ gõ"
    } else if state.config.vietnamese {
        "Tiếng Việt"
    } else {
        "Tiếng Anh"
    };
    let method = INPUTS[state.config.opts.method as usize];
    let keys = if state.config.key_rules_on && !state.paused(2) && !state.paused(1) {
        "Phím tùy chỉnh bật"
    } else {
        "Phím tùy chỉnh tắt"
    };
    format!("{status} · {method} · {keys}")
}

fn hotkey_label(hotkey: u32) -> String {
    let mut terms = Vec::new();
    for (bit, name) in ["Ctrl", "Alt", "Win", "Shift"].into_iter().enumerate() {
        if (hotkey >> (8 + bit)) & 1 != 0 {
            terms.push(name.to_owned());
        }
    }
    let vk = config::hotkey_vk(hotkey) as u16;
    if config::has_primary(vk as u32) {
        let chord = shortcuts::Chord {
            modifiers: 0,
            keys: vec![shortcuts::Key {
                vk,
                numpad_enter: false,
            }],
        };
        terms.push(chord.label());
    }
    terms.join("+")
}

fn parse_hotkey(input: &str) -> Option<u32> {
    if input.is_empty() {
        return Some(0xff);
    }
    let mut masks = 0;
    let mut last = None;
    for term in input.split('+').map(str::trim) {
        let index = ["Ctrl", "Alt", "Win", "Shift"]
            .iter()
            .position(|name| term.eq_ignore_ascii_case(name));
        if let Some(index) = index {
            if masks & (1 << index) != 0 {
                return None;
            }
            masks |= 1 << index;
        } else {
            if last.is_some() {
                return None;
            }
            let key = shortcuts::Chord::parse(term)?;
            let [first] = key.keys.as_slice() else {
                return None;
            };
            if !config::has_primary(u32::from(first.vk)) || first.numpad_enter {
                return None;
            }
            last = Some(u32::from(first.vk));
        }
    }
    (masks != 0).then_some((masks << 8) | last.unwrap_or(0xfe))
}

fn converter_flags() -> [(&'static str, &'static str); 5] {
    [
        ("convertToolToAllCaps", "In hoa"),
        ("convertToolToAllNonCaps", "In thường"),
        ("convertToolToCapsFirstLetter", "Hoa đầu câu"),
        ("convertToolToCapsEachWord", "Hoa mỗi từ"),
        ("convertToolRemoveMark", "Bỏ dấu"),
    ]
}

fn convert(state: &mut State, clipboard: bool) -> Result<(), String> {
    let from = selected(state, ID_CONVERT_FROM).unwrap_or(0);
    let to = selected(state, ID_CONVERT_TO).unwrap_or(0);
    let value = if clipboard {
        clipboard_text(state.ui_window()).ok_or("Clipboard không có văn bản.")?
    } else {
        read_text(state, ID_CONVERT_TEXT)
    };
    let options = codec::Options {
        upper: checked(state, 60),
        lower: checked(state, 61),
        sentence_case: checked(state, 62),
        title_case: checked(state, 63),
        strip_marks: checked(state, 64),
    };
    let result = codec::convert(
        &value,
        Encoding::try_from(from)?,
        Encoding::try_from(to)?,
        options,
    );
    if clipboard && !set_clipboard(state.ui_window(), &result) {
        return Err("Không ghi được vào clipboard.".into());
    }
    set_text(state, ID_CONVERT_TEXT, &result);
    state
        .config
        .put_number(0, "convertToolFromCode", from as u32);
    state.config.put_number(0, "convertToolToCode", to as u32);
    for (i, (key, _)) in converter_flags().iter().enumerate() {
        state
            .config
            .put_number(0, key, u32::from(checked(state, 60 + i as i32)));
    }
    state.queue_save();
    Ok(())
}

fn clipboard_text(window: HWND) -> Option<String> {
    unsafe {
        if OpenClipboard(window) == 0 {
            return None;
        }
        let data = GetClipboardData(13);
        let result = if data.is_null() {
            None
        } else {
            let ptr = GlobalLock(data).cast::<u16>();
            if ptr.is_null() {
                None
            } else {
                let units = std::slice::from_raw_parts(ptr, GlobalSize(data) / 2);
                let len = units
                    .iter()
                    .position(|&unit| unit == 0)
                    .unwrap_or(units.len());
                let content = String::from_utf16_lossy(&units[..len]);
                GlobalUnlock(data);
                Some(content)
            }
        };
        CloseClipboard();
        result
    }
}

pub fn set_clipboard(window: HWND, value: &str) -> bool {
    let text = wide(value);
    unsafe {
        let mem = GlobalAlloc(GMEM_MOVEABLE, text.len() * 2);
        if mem.is_null() {
            return false;
        }
        let ptr = GlobalLock(mem).cast::<u16>();
        if ptr.is_null() {
            GlobalFree(mem);
            return false;
        }
        std::ptr::copy_nonoverlapping(text.as_ptr(), ptr, text.len());
        GlobalUnlock(mem);
        if OpenClipboard(window) == 0 {
            GlobalFree(mem);
            return false;
        }
        let ok = EmptyClipboard() != 0 && !SetClipboardData(13, mem).is_null();
        CloseClipboard();
        if !ok {
            GlobalFree(mem);
        }
        ok
    }
}

pub fn choose_file(owner: HWND, save: bool, application: bool) -> Option<PathBuf> {
    if application {
        choose_file_kind(
            owner,
            save,
            "Chương trình Windows (*.exe)\0*.exe\0",
            "exe",
            "",
        )
    } else {
        choose_file_kind(
            owner,
            save,
            "Cấu hình Jkeyboard (*.jlz;*.jlzcfg)\0*.jlz;*.jlzcfg\0Tất cả tệp\0*.*\0",
            "jlz",
            "Jkeyboard.jlz",
        )
    }
}

pub fn choose_text_file(owner: HWND, save: bool, name: &str) -> Option<PathBuf> {
    choose_file_kind(
        owner,
        save,
        "Văn bản (*.txt)\0*.txt\0Tất cả tệp\0*.*\0",
        "txt",
        name,
    )
}

pub fn choose_diagnostic_file(owner: HWND) -> Option<PathBuf> {
    choose_file_kind(
        owner,
        true,
        "Văn bản (*.txt)\0*.txt\0",
        "txt",
        "Jkeyboard-chan-doan.txt",
    )
}

fn choose_file_kind(
    owner: HWND,
    save: bool,
    filter: &str,
    extension: &str,
    default_name: &str,
) -> Option<PathBuf> {
    choose_paths(owner, save, filter, extension, default_name, false)?
        .into_iter()
        .next()
}

pub(super) fn choose_executables(owner: HWND) -> Vec<PathBuf> {
    choose_paths(
        owner,
        false,
        "Chương trình Windows (*.exe)\0*.exe\0",
        "exe",
        "",
        true,
    )
    .unwrap_or_default()
}

fn choose_paths(
    owner: HWND,
    save: bool,
    filter: &str,
    extension: &str,
    default_name: &str,
    multi: bool,
) -> Option<Vec<PathBuf>> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt};
    let filter = wide(filter);
    let ext = wide(extension);
    let mut file = vec![0u16; 32768];
    if save {
        for (cell, val) in file.iter_mut().zip(default_name.encode_utf16()) {
            *cell = val;
        }
    }
    let mut params = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: filter.as_ptr(),
        lpstrFile: file.as_mut_ptr(),
        nMaxFile: file.len() as u32,
        lpstrDefExt: ext.as_ptr(),
        Flags: OFN_EXPLORER
            | OFN_NOCHANGEDIR
            | OFN_PATHMUSTEXIST
            | if multi { OFN_ALLOWMULTISELECT } else { 0 }
            | if save {
                OFN_OVERWRITEPROMPT
            } else {
                OFN_FILEMUSTEXIST
            },
        ..unsafe { zeroed() }
    };
    let result = unsafe {
        if save {
            GetSaveFileNameW(&mut params)
        } else {
            GetOpenFileNameW(&mut params)
        }
    };
    if result == 0 {
        return None;
    }
    let mut parts = file
        .split(|&unit| unit == 0)
        .take_while(|part| !part.is_empty());
    let first = PathBuf::from(OsString::from_wide(parts.next()?));
    if !multi {
        return Some(vec![first]);
    }
    let mut files: Vec<_> = parts
        .map(|name| first.join(OsString::from_wide(name)))
        .collect();
    if files.is_empty() {
        files.push(first);
    }
    Some(files)
}

pub fn error(state: &State, text: &str) {
    super::notice::post(state, text);
}

fn apply(state: &mut State) -> Result<(), String> {
    match state.page {
        Page::Input => {
            let raw = read_text(state, ID_HOTKEY);
            let hotkey = parse_hotkey(raw.trim())
                .ok_or("Dùng một tổ hợp như Ctrl+Shift hoặc Ctrl+Alt+F12.")?;
            state.config.hotkey = hotkey;
            state.config.put_number(0, "vSwitchKeyStatus", hotkey);
            state.hotkey();
            if config::has_primary(config::hotkey_vk(hotkey)) && !state.hotkey_registered {
                return Err(
                    "Windows không đăng ký được phím chuyển. Có thể tổ hợp đã được dùng.".into(),
                );
            }
        }
        Page::Macros => {
            let raw = read_text(state, ID_MACRO_TEXT);
            let mut macros = Macros::new(state.config.opts.encoding);
            macros.import_text(&format!("Header\n{raw}"), false);
            macros.encode().ok_or("Dữ liệu gõ tắt quá dài.")?;
            state.config.entries_for_macros = macros;
        }
        Page::Shortcuts => {
            let raw = read_text(state, ID_RULE_TEXT).replace("\r\n", "\n");
            let rules = shortcuts::parse_rules(&raw);
            if rules.len() != raw.lines().filter(|line| !line.trim().is_empty()).count() {
                return Err(
                    "Có tổ hợp hoặc phạm vi không hợp lệ. Kiểm tra từng dòng (tối đa 128 quy tắc)."
                        .into(),
                );
            }
            state.config.rules = rules;
            state.config.put_string(1, "Rules", &raw);
        }
        Page::Applications => {
            let raw = read_text(state, ID_PROFILE_TEXT);
            state.config.profiles = config::parse_profiles(&raw)
                .ok_or("Có cấu hình ứng dụng không hợp lệ hoặc trùng tên.")?;
            state
                .config
                .put_string(2, "Profiles", &raw.replace("\r\n", "\n"));
        }
        _ => (),
    }
    state.composition.clear();
    state.remapper.reset();
    state.config.save().map_err(|error| error.to_string())?;
    sync_input(state);
    Ok(())
}

pub fn startup_present(admin: bool) -> bool {
    matches!(startup_status(admin), StartupStatus::Registered)
}

pub(super) enum StartupStatus {
    Registered,
    Missing,
    Unavailable,
}

pub(super) fn startup_status(admin: bool) -> StartupStatus {
    #[cfg(feature = "store")]
    {
        let _ = admin;
        return match super::store::startup_enabled() {
            Ok(true) => StartupStatus::Registered,
            Ok(false) => StartupStatus::Missing,
            Err(_) => StartupStatus::Unavailable,
        };
    }

    #[cfg(not(feature = "store"))]
    match super::startup::registered(admin) {
        Ok(true) => StartupStatus::Registered,
        Ok(false) => StartupStatus::Missing,
        Err(_) => StartupStatus::Unavailable,
    }
}

pub fn elevated() -> bool {
    use windows_sys::Win32::Security::*;
    let mut token = null_mut();
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut result: TOKEN_ELEVATION = zeroed();
        let mut bytes = 0;
        let success = GetTokenInformation(
            token,
            TokenElevation,
            (&mut result as *mut TOKEN_ELEVATION).cast(),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut bytes,
        ) != 0;
        CloseHandle(token);
        success && result.TokenIsElevated != 0
    }
}

pub(super) fn launch_elevated(owner: HWND, tray: bool) -> bool {
    if super::STORE_BUILD {
        return false;
    }
    let Ok(path) = std::env::current_exe() else {
        return false;
    };
    let path: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    let args = wide(if tray {
        "--wait-for-previous --sync-startup --tray"
    } else {
        "--wait-for-previous --sync-startup"
    });
    let result = unsafe {
        ShellExecuteW(
            owner,
            wide("runas").as_ptr(),
            path.as_ptr(),
            args.as_ptr(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    result as usize > 32
}

pub fn elevate(state: &mut State) -> bool {
    if elevated() {
        return true;
    }
    // Persist before launching: the elevated child reads these preferences on startup.
    if let Err(problem) = state.config.save() {
        error(state, &problem.to_string());
        return false;
    }
    if launch_elevated(state.ui_window(), false) {
        unsafe {
            DestroyWindow(state.main);
        }
        true
    } else {
        false
    }
}

pub(super) fn change_startup_options(state: &mut State, enabled: bool, admin: bool) -> bool {
    if super::STORE_BUILD {
        if admin {
            return false;
        }
        if !state.smoke {
            if let Err(problem) = config::startup(enabled, false) {
                error(state, &problem.to_string());
                return false;
            }
        }
        state.config.put_number(0, "vRunAsAdmin", 0);
        state
            .config
            .put_number(0, "vRunWithWindows", u32::from(enabled));
        state.queue_save();
        return true;
    }
    let old_enabled = state.config.flag("vRunWithWindows");
    let old_admin = state.config.flag("vRunAsAdmin");
    state
        .config
        .put_number(0, "vRunWithWindows", u32::from(enabled));
    state.config.put_number(0, "vRunAsAdmin", u32::from(admin));
    if state.smoke {
        return true;
    }
    let saved = state.config.save();
    if let Err(problem) = saved {
        state
            .config
            .put_number(0, "vRunWithWindows", u32::from(old_enabled));
        state
            .config
            .put_number(0, "vRunAsAdmin", u32::from(old_admin));
        error(state, &problem.to_string());
        return false;
    }
    if !state.smoke && (old_admin || admin) && !elevated() {
        // One UAC request also permits removing a previous elevated task.
        if elevate(state) {
            return true;
        }
    } else {
        let result = if state.smoke {
            Ok(())
        } else {
            config::startup(enabled, admin)
        };
        match result {
            Ok(()) => return true,
            Err(problem) => {
                let _ = config::startup(old_enabled, old_admin);
                error(
                    state,
                    &format!("Không cập nhật được khởi động cùng Windows: {problem}"),
                );
            }
        }
    }
    state
        .config
        .put_number(0, "vRunWithWindows", u32::from(old_enabled));
    state
        .config
        .put_number(0, "vRunAsAdmin", u32::from(old_admin));
    if let Err(problem) = state.config.save() {
        error(state, &problem.to_string());
    }
    false
}

pub fn show_tools(state: &mut State, page: Page) {
    let same_group = advanced::page_index(state.page).is_some()
        && advanced::page_index(page).is_some()
        || state.page == page;
    if !state.tool_window.is_null() && !same_group {
        close_tools(state);
    }
    if advanced::open(state, page) || utility::open(state, page) {
        return;
    }
    if state.tool_window.is_null() {
        let class = wide("Jkeyboard.OwnedSettings");
        let wnd = WNDCLASSW {
            lpfnWndProc: Some(tool_proc),
            hInstance: state.instance,
            hIcon: state.icon,
            hCursor: unsafe { LoadCursorW(null_mut(), IDC_ARROW) },
            hbrBackground: (COLOR_WINDOW + 1) as _,
            lpszClassName: class.as_ptr(),
            ..unsafe { zeroed() }
        };
        let mut parent = RECT::default();
        unsafe {
            RegisterClassW(&wnd);
            GetWindowRect(state.main, &mut parent);
        }
        let width = scale(state, 700);
        let height = scale(state, 586);
        let title = match page {
            Page::Macros => "Thiết lập gõ tắt - Jkeyboard",
            Page::Convert => "Công cụ chuyển mã - Jkeyboard",
            _ => "Jkeyboard v0.3.5 - Cài đặt nâng cao",
        };
        let window = unsafe {
            CreateWindowExW(
                WS_EX_DLGMODALFRAME,
                class.as_ptr(),
                wide(title).as_ptr(),
                WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN,
                (parent.left + parent.right - width) / 2,
                (parent.top + parent.bottom - height) / 2,
                width,
                height,
                state.main,
                null_mut(),
                state.instance,
                null_mut(),
            )
        };
        if window.is_null() {
            error(state, "Không thể mở cửa sổ cài đặt.");
            return;
        }
        state.tool_window = window;
        unsafe {
            windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow(state.main, 0);
        }
    }
    show_page(state, page);
    appearance::opacity(state);
    if !state.smoke {
        unsafe {
            ShowWindow(state.tool_window, SW_SHOWNORMAL);
            SetForegroundWindow(state.tool_window);
        }
    }
}

pub fn close_tools(state: &mut State) {
    unsafe {
        KillTimer(state.main, 2);
    }
    let window = std::mem::replace(&mut state.tool_window, null_mut());
    if window.is_null() {
        return;
    }
    unsafe {
        let active = GetForegroundWindow() == window;
        windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow(state.main, 1);
        DestroyWindow(window);
        if active {
            SetForegroundWindow(state.main);
        }
    }
    if !state.tool_font.is_null() {
        unsafe {
            DeleteObject(state.tool_font);
        }
        state.tool_font = null_mut();
    }
    state.advanced = advanced::Advanced::default();
    reference::sync(state);
}

unsafe extern "system" fn tool_proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if route_minimize_to_tray(window, message, w) {
        return 0;
    }
    if message == WM_MEASUREITEM && l != 0 && unsafe { super::tray::measure(&mut *(l as *mut _)) } {
        return 1;
    }
    if message == WM_DRAWITEM && l != 0 && unsafe { super::tray::draw(&*(l as *const _)) } {
        return 1;
    }

    let result = APP_STATE.with(|slot| {
        let mut slot = slot.try_borrow_mut().ok()?;
        let state = slot.as_mut().filter(|state| state.tool_window == window)?;
        match message {
            WM_CLOSE => close_tools(state),
            WM_COMMAND => command(state, w, l),
            WM_HSCROLL => scroll(state, l),
            WM_DRAWITEM if l != 0 => {
                return Some(draw(state, unsafe { &*(l as *const DRAWITEMSTRUCT) }) as isize)
            }
            WM_ERASEBKGND => return Some(appearance::paint_surface(state, window, w as _)),
            WM_CTLCOLORSTATIC | WM_CTLCOLORBTN | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
                let result = appearance::control_color(state, message, w as _, l as _);
                return (result != 0).then_some(result);
            }
            _ => return None,
        }
        Some(0)
    });
    result.unwrap_or_else(|| unsafe { DefWindowProcW(window, message, w, l) })
}

fn show_page(state: &mut State, page: Page) {
    state.page = page;
    layout(state);
}

pub fn show(state: &State) {
    unsafe {
        PostMessageW(state.main, super::APP_VISIBILITY, 1, 0);
    }
}

pub fn hide(state: &State) {
    unsafe {
        PostMessageW(state.main, super::APP_VISIBILITY, 0, 0);
    }
}

pub(super) fn route_minimize_to_tray(window: HWND, message: u32, w: WPARAM) -> bool {
    if message != WM_SYSCOMMAND || w & 0xfff0 != SC_MINIMIZE as usize {
        return false;
    }
    unsafe {
        let mut root = GetAncestor(window, GA_ROOT);
        loop {
            let owner = GetWindow(root, GW_OWNER);
            if owner.is_null() {
                break;
            }
            root = owner;
        }
        PostMessageW(root, super::APP_VISIBILITY, 0, 0);
    }
    true
}

pub(super) fn set_visibility(main: HWND, tool: HWND, visible: bool, animate: bool) {
    // This runs after the initiating command released the application-state borrow.
    unsafe {
        if visible {
            let style = GetWindowLongW(main, GWL_EXSTYLE) as u32;
            SetWindowLongW(
                main,
                GWL_EXSTYLE,
                ((style & !WS_EX_TOOLWINDOW) | WS_EX_APPWINDOW) as i32,
            );
            SetWindowPos(
                main,
                null_mut(),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
            if animate && IsWindowVisible(main) == 0 {
                AnimateWindow(main, 105, AW_BLEND | AW_ACTIVATE);
            }
            ShowWindow(main, SW_RESTORE);
            RedrawWindow(
                main,
                std::ptr::null(),
                null_mut(),
                RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_UPDATENOW,
            );
            let foreground = if !tool.is_null() && IsWindow(tool) != 0 {
                ShowWindow(tool, SW_RESTORE);
                tool
            } else {
                main
            };
            SetForegroundWindow(foreground);
        } else {
            if !tool.is_null() && IsWindow(tool) != 0 {
                ShowWindow(tool, SW_HIDE);
            }
            if animate && IsWindowVisible(main) != 0 && IsIconic(main) == 0 {
                AnimateWindow(main, 105, AW_BLEND | AW_HIDE);
            }
            ShowWindow(main, SW_HIDE);
            // Also exclude the hidden owner from Explorer's taskbar enumeration.
            // Never substitute SW_MINIMIZE while waiting for the tray to become ready.
            let style = GetWindowLongW(main, GWL_EXSTYLE) as u32;
            SetWindowLongW(
                main,
                GWL_EXSTYLE,
                ((style & !WS_EX_APPWINDOW) | WS_EX_TOOLWINDOW) as i32,
            );
            SetWindowPos(
                main,
                null_mut(),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }
}

pub fn scroll(state: &mut State, control: LPARAM) {
    if control == 0 || unsafe { GetDlgCtrlID(control as HWND) } != ID_OPACITY {
        return;
    }
    let alpha = unsafe { SendMessageW(control as HWND, TBM_GETPOS, 0, 0) } as u32;
    if state.config.number(2, "AeroAlphaSharp", 255) != alpha {
        state.config.put_number(2, "AeroAlphaSharp", alpha);
        appearance::opacity(state);
        state.queue_save();
    }
}

pub fn draw(state: &State, item: &DRAWITEMSTRUCT) -> bool {
    let index = item.CtlID as i32 - ACCENT_START;
    let Some(&(r, g, b)) = appearance::PALETTE.get(index as usize) else {
        return false;
    };
    let color = u32::from(r) | (u32::from(g) << 8) | (u32::from(b) << 16);
    let is_selected = state.config.number(2, "Accent", 0) as i32 == index;
    appearance::paint_surface(state, item.hwndItem, item.hDC);
    unsafe {
        let mut box_rect = item.rcItem;
        let pad = widgets::scale(item.hwndItem, 2);
        InflateRect(&mut box_rect, -pad, -pad);
        let shade = |channel| (u16::from(channel) * 220 / 255) as u8;
        widgets::shape(
            item.hDC,
            box_rect,
            color,
            widgets::rgb(shade(r), shade(g), shade(b)),
            widgets::scale(item.hwndItem, 5),
        );
        if is_selected {
            let width = box_rect.right - box_rect.left;
            let height = box_rect.bottom - box_rect.top;
            let at = |x: i32, y: i32| POINT {
                x: box_rect.left + width * x / 100,
                y: box_rect.top + height * y / 100,
            };
            let ink = if u32::from(r) * 299 + u32::from(g) * 587 + u32::from(b) * 114 > 155_000 {
                0
            } else {
                0xffffff
            };
            widgets::stroke(
                item.hDC,
                &[at(25, 50), at(43, 72), at(78, 25)],
                ink,
                pad.max(2),
            );
        }
    }
    true
}

pub fn command(state: &mut State, w: WPARAM, _: LPARAM) {
    let id = (w & 0xffff) as i32;
    let notify = (w >> 16) as u32;
    if notify == 0 && tray_command(state, id) {
        return;
    }
    if (200..200 + PAGES.len() as i32).contains(&id) {
        show_page(state, PAGES[(id - 200) as usize].0);
        return;
    }
    if (ACCENT_START..ACCENT_START + appearance::PALETTE.len() as i32).contains(&id) {
        state
            .config
            .put_number(2, "Accent", (id - ACCENT_START) as u32);
        state.queue_save();
        unsafe {
            RedrawWindow(
                state.ui_window(),
                std::ptr::null(),
                null_mut(),
                RDW_INVALIDATE | RDW_ALLCHILDREN,
            );
        }
        return;
    }
    if (70..74).contains(&id) {
        state.config.put_number(
            2,
            EFFECTS[(id - 70) as usize].0,
            u32::from(checked(state, id)),
        );
        state.queue_save();
        return;
    }
    if (30..=50).contains(&id) {
        if let Some(&(_, key, _, _)) = FLAGS.iter().find(|item| i32::from(item.0) == id) {
            let set = checked(state, id);
            if id == 43 {
                change_startup_options(state, set, state.config.flag("vRunAsAdmin"));
                if unsafe { IsWindow(state.ui_window()) } != 0 {
                    layout(state);
                }
                return;
            }
            if id == 45 {
                state.config.put_number(2, "UISoundEnabled", u32::from(set));
            } else if id == 50 {
                state
                    .config
                    .put_number(0, "vSendKeyStepByStep", u32::from(!set));
            } else {
                state.config.put_number(0, key, u32::from(set));
            }
            state.config.refresh_options();
            state.composition.clear();
            state.queue_save();
            if id == 43 {
                layout(state);
            }
        }
        return;
    }
    if notify == CBN_SELCHANGE {
        match id {
            ID_SCOPE_MODE => {
                let mode = selected(state, id).unwrap_or(0);
                if mode == 0 {
                    set_text(state, ID_SCOPE, "all");
                } else {
                    pick_scope(state, mode);
                }
            }
            ID_THEME => {
                state
                    .config
                    .put_number(0, "vTheme", selected(state, id).unwrap_or(1) as u32);
                appearance::theme_accent(state, state.config.number(0, "vTheme", 1));
                appearance::refresh(state);
                state.queue_save();
            }
            ID_LANGUAGE => {
                let wanted = selected(state, id) == Some(0);
                if wanted != state.config.vietnamese {
                    state.toggle();
                }
            }
            ID_METHOD | ID_ENCODING => {
                let selection = selected(state, id).unwrap_or(0);
                state.config.put_number(
                    0,
                    if id == ID_METHOD {
                        "vInputType"
                    } else {
                        "vCodeTable"
                    },
                    selection as u32,
                );
                state.config.refresh_options();
                if id == ID_ENCODING {
                    state
                        .config
                        .entries_for_macros
                        .change_encoding(state.config.opts.encoding);
                }
                state.composition.clear();
                state.queue_save();
                sync_input(state);
            }
            _ => (),
        }
        return;
    }
    match id {
        ID_SCOPE_APPS => {
            let current = selected(state, ID_SCOPE_MODE).unwrap_or(0);
            pick_scope(state, if current == 0 { 2 } else { current });
        }
        ID_PICK_SOURCE | ID_PICK_TARGET => {
            let field = if id == ID_PICK_SOURCE {
                ID_SOURCE
            } else {
                ID_TARGET
            };
            if let Some(chord) = picker::choose(state, &read_text(state, field), field == ID_TARGET)
            {
                set_text(state, field, &chord);
            }
        }
        ID_ADD_RULE => {
            let from = shortcuts::Chord::parse(&read_text(state, ID_SOURCE));
            let to = shortcuts::Chord::parse(&read_text(state, ID_TARGET));
            let scope = read_text(state, ID_SCOPE);
            match (from, to) {
                (Some(from), Some(to))
                    if from != to && shortcuts::valid_scope(&scope) && from.action().is_none() =>
                {
                    let mut current = read_text(state, ID_RULE_TEXT);
                    if !current.is_empty() && !current.ends_with('\n') {
                        current.push_str("\r\n");
                    }
                    current.push_str(&format!("{}={}\t{}\r\n", from.label(), to.label(), scope));
                    set_text(state, ID_RULE_TEXT, &current);
                    set_text(state, ID_SOURCE, "");
                    set_text(state, ID_TARGET, "");
                }
                _ => error(state, "Chọn hai tổ hợp khác nhau và phạm vi hợp lệ."),
            }
        }
        ID_BROWSE_APP => {
            if let Some(path) = choose_file(state.ui_window(), false, true) {
                if let Some(name) = path.file_name().and_then(|name| name.to_str()) {
                    let mut apps = read_text(state, ID_PROFILE_TEXT);
                    if !apps.is_empty() && !apps.ends_with('\n') {
                        apps.push_str("\r\n");
                    }
                    apps.push_str(&format!("{name}\t-1\t-1\t1\r\n"));
                    set_text(state, ID_PROFILE_TEXT, &apps);
                }
            }
        }
        ID_APPLY => {
            if let Err(message) = apply(state) {
                error(state, &message);
            }
        }
        ID_RULES_ON => {
            state.config.key_rules_on = checked(state, ID_RULES_ON);
            state
                .config
                .put_number(1, "Enabled", u32::from(state.config.key_rules_on));
            state.remapper.reset();
            state.queue_save();
            sync_input(state);
        }
        ID_RECOVER => {
            state.hooks();
            state.recovered += 1;
            layout(state);
        }
        ID_HIDE => hide(state),
        ID_BACK_MAIN => {
            if state.tool_window.is_null() {
                reference::layout(state);
            } else {
                close_tools(state);
            }
        }
        ID_SHOW => show(state),
        ID_TOGGLE => state.toggle(),
        ID_ADMIN => {
            elevate(state);
        }
        ID_EXIT => {
            if !state.smoke {
                if let Err(problem) = state.config.save() {
                    error(state, &problem.to_string());
                    return;
                }
            }
            unsafe {
                DestroyWindow(state.main);
            }
        }
        ID_PAUSE | ID_PAUSE_KEYS | ID_RESUME => {
            state.pause_mode = match id {
                ID_PAUSE => 1,
                ID_PAUSE_KEYS => 2,
                _ => 0,
            };
            state.pause_until =
                (id != ID_RESUME).then(|| Instant::now() + Duration::from_secs(300));
            state.composition.clear();
            state.remapper.reset();
            sync_input(state);
        }
        ID_CONVERT | ID_CLIPBOARD => {
            if let Err(problem) = convert(state, id == ID_CLIPBOARD) {
                error(state, &problem);
            }
        }
        ID_LEGACY => {
            let answer = unsafe {
                MessageBoxW(
                    state.ui_window(),
                    wide("Nhập cài đặt từ phiên bản trước?").as_ptr(),
                    wide("Jkeyboard").as_ptr(),
                    MB_YESNO | MB_ICONQUESTION,
                )
            };
            if answer == IDYES {
                match config::legacy_entries().and_then(|entries| state.config.replace(entries)) {
                    Ok(()) => refresh_import(state),
                    Err(problem) => error(state, &problem.to_string()),
                }
            }
        }
        ID_IMPORT | ID_EXPORT => {
            if let Some(path) = choose_file(state.ui_window(), id == ID_EXPORT, false) {
                let result = if id == ID_EXPORT {
                    state.config.export(&path)
                } else {
                    state.config.import(&path)
                };
                if let Err(problem) = result {
                    error(state, &problem.to_string());
                } else if id == ID_IMPORT {
                    refresh_import(state);
                }
            }
        }
        ID_RESET => restore_defaults(state),
        _ => (),
    }
}

pub fn restore_defaults(state: &mut State) {
    let response = unsafe {
        MessageBoxW(
            state.ui_window(),
            wide("Khôi phục tùy chọn bộ gõ về mặc định?").as_ptr(),
            wide("Jkeyboard").as_ptr(),
            MB_YESNO | MB_ICONQUESTION,
        )
    };
    if response == IDYES {
        let startup = state.config.flag("vRunWithWindows");
        state.config.put_number(0, "vSendKeyStepByStep", 1);
        state.config.put_number(2, "UISoundEnabled", 0);
        for &(id, key, _, default) in FLAGS {
            if id != 43 {
                state.config.put_number(0, key, u32::from(default));
            }
        }
        state
            .config
            .put_number(0, "vRunWithWindows", u32::from(startup));
        for (key, value) in [
            ("vLanguage", 1),
            ("vInputType", 0),
            ("vCodeTable", 0),
            ("vSwitchKeyStatus", 0x7a000206),
        ] {
            state.config.put_number(0, key, value);
        }
        state.config.refresh_options();
        state
            .config
            .entries_for_macros
            .change_encoding(state.config.opts.encoding);
        state.config.hotkey = 0x7a000206;
        state.hotkey();
        state.composition.clear();
        state.queue_save();
        if state.reference_panel.is_null() {
            layout(state);
        } else {
            reference::sync(state);
        }
    }
}

fn pick_scope(state: &State, mode: usize) {
    let prior = read_text(state, ID_SCOPE);
    let exclusions = mode == 1;
    let seeded = prior
        .split(';')
        .map(str::trim)
        .map(|name| name.trim_start_matches('!').to_owned());
    if let Some(values) = apps::choose(state, seeded, exclusions) {
        let next = if values.is_empty() {
            "all".to_owned()
        } else if exclusions {
            format!("*;!{}", values.join(";!"))
        } else {
            values.join(";")
        };
        if !shortcuts::valid_scope(&next) {
            error(
                state,
                "Danh sách ứng dụng vượt 512 ký tự. Hãy chọn ít ứng dụng hơn.",
            );
            unsafe {
                SendDlgItemMessageW(
                    state.ui_window(),
                    ID_SCOPE_MODE,
                    CB_SETCURSEL,
                    scope_mode(&prior),
                    0,
                );
            }
        } else {
            set_text(state, ID_SCOPE, &next);
            unsafe {
                SendDlgItemMessageW(
                    state.ui_window(),
                    ID_SCOPE_MODE,
                    CB_SETCURSEL,
                    scope_mode(&next),
                    0,
                );
            }
        }
    } else {
        unsafe {
            SendDlgItemMessageW(
                state.ui_window(),
                ID_SCOPE_MODE,
                CB_SETCURSEL,
                scope_mode(&prior),
                0,
            );
        }
    }
}

fn scope_mode(value: &str) -> usize {
    if value == "all" || value.is_empty() {
        0
    } else if value.starts_with("*;!") {
        1
    } else {
        2
    }
}

fn refresh_import(state: &mut State) {
    super::remap_hook::publish(state);
    if !state.smoke {
        super::context::set_enabled(state.config.flag("vPasswordCompatibility"));
    }
    state.hotkey();
    state.composition.clear();
    state.remapper.reset();
    appearance::refresh(state);
    layout(state);
}

fn tray_command(state: &mut State, id: i32) -> bool {
    match id {
        MENU_ADVANCED | MENU_KEYS => show_tools(state, Page::Shortcuts),
        MENU_MACRO_TABLE => show_tools(state, Page::Macros),
        MENU_CONVERTER => show_tools(state, Page::Convert),
        MENU_RULES => {
            state.config.key_rules_on = !state.config.key_rules_on;
            state
                .config
                .put_number(1, "Enabled", u32::from(state.config.key_rules_on));
            state.remapper.reset();
            state.queue_save();
            sync_input(state);
        }
        MENU_SPELLING | MENU_SMART | MENU_MACRO => {
            let name = match id {
                MENU_SPELLING => "vCheckSpelling",
                MENU_SMART => "vUseSmartSwitchKey",
                _ => "vUseMacro",
            };
            state
                .config
                .put_number(0, name, u32::from(!state.config.flag(name)));
            state.config.refresh_options();
            state.composition.clear();
            state.queue_save();
            sync_input(state);
        }
        MENU_QUICK_CONVERT => {
            if let Err(problem) = quick_convert(state) {
                error(state, &problem);
            }
        }
        MENU_PAUSE_ALL..=8313 | MENU_PAUSE_KEYS..=8322 => {
            let all = id < MENU_PAUSE_KEYS;
            let n = if all {
                id - MENU_PAUSE_ALL
            } else {
                id - MENU_PAUSE_KEYS
            };
            let minutes = if all {
                [5, 15, 30, 0][n as usize]
            } else {
                [5, 15, 0][n as usize]
            };
            state.pause_mode = if all { 1 } else { 2 };
            state.pause_until =
                (minutes != 0).then(|| Instant::now() + Duration::from_secs(minutes * 60));
            state.composition.clear();
            state.remapper.reset();
            sync_input(state);
        }
        MENU_METHOD..=8332 | MENU_ENCODING..=8344 => {
            let method = id < MENU_ENCODING;
            let (key, value) = if method {
                ("vInputType", id - MENU_METHOD)
            } else {
                ("vCodeTable", id - MENU_ENCODING)
            };
            state.config.put_number(0, key, value as u32);
            state.config.refresh_options();
            if !method {
                state
                    .config
                    .entries_for_macros
                    .change_encoding(state.config.opts.encoding);
            }
            state.composition.clear();
            state.queue_save();
            sync_input(state);
        }
        _ => return false,
    }
    true
}

pub fn quick_convert(state: &State) -> Result<(), String> {
    let from = state.config.number(0, "convertToolFromCode", 0) as usize;
    let to = state.config.number(0, "convertToolToCode", 0) as usize;
    let flags = converter_flags().map(|(name, _)| state.config.number(0, name, 0) != 0);
    let owner = state.ui_window();
    let text = clipboard_text(owner).ok_or("Clipboard không có văn bản.")?;
    let output = codec::convert(
        &text,
        Encoding::try_from(from)?,
        Encoding::try_from(to)?,
        codec::Options {
            upper: flags[0],
            lower: flags[1],
            sentence_case: flags[2],
            title_case: flags[3],
            strip_marks: flags[4],
        },
    );
    set_clipboard(owner, &output)
        .then_some(())
        .ok_or_else(|| "Không ghi được vào clipboard.".into())
}

fn create_tray_menu(state: &State) -> super::tray::Menu {
    let mut result = super::tray::Menu::new(state);
    let menu = result.handle;
    if menu.is_null() {
        return result;
    }
    result.command(menu, ID_SHOW, "Mở cài đặt", false);
    result.command(menu, MENU_ADVANCED, "Cài đặt nâng cao...", false);
    result.command(
        menu,
        MENU_RULES,
        "Bật tùy chỉnh phím",
        state.config.key_rules_on,
    );
    for (label, id, times) in [
        (
            "Tạm dừng bộ gõ",
            MENU_PAUSE_ALL,
            &["5 phút", "15 phút", "30 phút", "Đến khi bật lại"][..],
        ),
        (
            "Tạm dừng tùy chỉnh phím",
            MENU_PAUSE_KEYS,
            &["5 phút", "15 phút", "Đến khi bật lại"][..],
        ),
    ] {
        let child = result.submenu(label);
        for (index, caption) in times.iter().enumerate() {
            result.command(child, id + index as i32, caption, false);
        }
    }
    result.command(menu, ID_RESUME, "Tiếp tục hoạt động", false);
    if !state.paused(1) && !state.paused(2) {
        unsafe {
            EnableMenuItem(menu, ID_RESUME as u32, MF_BYCOMMAND | MF_GRAYED);
        }
    }
    result.command(menu, ID_TOGGLE, "Bật Tiếng Việt", state.config.vietnamese);
    result.command(
        menu,
        MENU_SPELLING,
        "Bật kiểm tra chính tả",
        state.config.flag("vCheckSpelling"),
    );
    result.command(
        menu,
        MENU_SMART,
        "Bật loại trừ ứng dụng thông minh",
        state.config.flag("vUseSmartSwitchKey"),
    );
    result.command(
        menu,
        MENU_MACRO,
        "Bật gõ tắt",
        state.config.flag("vUseMacro"),
    );
    result.command(menu, MENU_MACRO_TABLE, "Cấu hình gõ tắt...", false);
    result.command(menu, MENU_CONVERTER, "Công cụ chuyển mã...", false);
    result.command(menu, MENU_QUICK_CONVERT, "Chuyển mã nhanh", false);
    let method = result.submenu("Kiểu gõ");
    for (index, label) in ["Telex", "VNI", "Simple Telex"].iter().enumerate() {
        result.command(
            method,
            MENU_METHOD + index as i32,
            label,
            index == state.config.opts.method as usize,
        );
    }
    let encoding = result.submenu("Bảng mã");
    for (index, label) in [
        "Unicode",
        "TCVN3 (ABC)",
        "VNI Windows",
        "Unicode Tổ hợp",
        "Vietnamese Locale CP 1258",
    ]
    .iter()
    .enumerate()
    {
        result.command(
            encoding,
            MENU_ENCODING + index as i32,
            label,
            index == state.config.opts.encoding as usize,
        );
    }
    result.command(menu, MENU_KEYS, "Tùy chỉnh phím", false);
    result.command(menu, ID_EXIT, "Thoát", false);
    result
}

pub fn tray_menu(state: &mut State) {
    let owned_menu = create_tray_menu(state);
    let menu = owned_menu.handle;
    if menu.is_null() {
        return;
    }
    unsafe {
        let mut point = POINT::default();
        let owner = state.ui_window();
        if GetCursorPos(&mut point) != 0 {
            SetForegroundWindow(owner);
            let id = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
                point.x,
                point.y,
                0,
                owner,
                std::ptr::null(),
            );
            PostMessageW(owner, WM_NULL, 0, 0);
            if id != 0 {
                PostMessageW(owner, WM_COMMAND, id as usize, 0);
            }
        }
    }
}

pub fn smoke(state: &mut State) {
    let mut status = if state.keyboard.is_null() || state.mouse.is_null() {
        21
    } else {
        0
    };
    let owned_menu = create_tray_menu(state);
    let menu = owned_menu.handle;
    if menu.is_null()
        || unsafe { GetMenuItemCount(menu) } != 17
        || unsafe { GetMenuItemCount(GetSubMenu(menu, 3)) } != 4
        || unsafe { GetMenuItemCount(GetSubMenu(menu, 4)) } != 3
    {
        status = 27;
    }
    drop(owned_menu);
    if !reference::validate(state) || !super::canvas::validate(state) {
        status = 25;
    }
    show_tools(state, Page::Shortcuts);
    let aux = state.tool_window;
    if aux.is_null()
        || unsafe { GetWindow(aux, GW_OWNER) } != state.main
        || state.reference_panel.is_null()
        || !advanced::validate(state)
    {
        status = 26;
    }
    close_tools(state);
    for page in [Page::Macros, Page::Convert] {
        show_tools(state, page);
        if !utility::validate(state, page) {
            status = 28;
        }
        close_tools(state);
    }
    for (page, id) in [
        (Page::Input, ID_ENCODING),
        (Page::Macros, ID_MACRO_TEXT),
        (Page::Shortcuts, ID_RULE_TEXT),
        (Page::Applications, ID_PROFILE_TEXT),
        (Page::Convert, ID_CONVERT_TEXT),
        (Page::System, ID_RECOVER),
        (Page::Appearance, ID_OPACITY),
    ] {
        show_page(state, page);
        if unsafe { GetDlgItem(state.ui_window(), id) }.is_null() {
            status = 22;
        }
    }
    if apps::choose(
        state,
        ["editor.exe".into(), "notepad.exe".into()].into_iter(),
        false,
    ) != Some(vec!["editor.exe".into(), "notepad.exe".into()])
    {
        status = 24;
    }
    if picker::choose(state, "ToggleSpelling", true).as_deref() != Some("ToggleSpelling") {
        status = 23;
    }
    if picker::choose(state, "Ctrl+A+C", false).as_deref() != Some("Ctrl+A+C") {
        status = 23;
    }
    if !super::toast::validate(state) {
        status = 28;
    }
    unsafe {
        DestroyWindow(state.ui_window());
        PostQuitMessage(status);
    }
}

#[cfg(test)]
mod visibility_tests {
    use super::*;
    #[test]
    fn hiding_removes_owner_and_owned_settings_without_minimizing_to_taskbar() {
        unsafe {
            let main = CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                wide("Jkeyboard visibility test").as_ptr(),
                WS_OVERLAPPEDWINDOW,
                -32000,
                -32000,
                24,
                24,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
            );
            assert!(!main.is_null());
            let tool = CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                wide("Jkeyboard owned settings test").as_ptr(),
                WS_OVERLAPPEDWINDOW,
                -32000,
                -32000,
                24,
                24,
                main,
                null_mut(),
                null_mut(),
                null_mut(),
            );
            assert!(!tool.is_null());
            set_visibility(main, tool, true, false);
            assert_ne!(IsWindowVisible(main), 0);
            assert_ne!(IsWindowVisible(tool), 0);
            set_visibility(main, tool, false, false);
            assert_eq!(IsWindowVisible(main), 0);
            assert_eq!(IsWindowVisible(tool), 0);
            assert_eq!(IsIconic(main), 0);
            assert_eq!(IsIconic(tool), 0);
            let style = GetWindowLongW(main, GWL_EXSTYLE) as u32;
            assert_ne!(style & WS_EX_TOOLWINDOW, 0);
            assert_eq!(style & WS_EX_APPWINDOW, 0);
            // A late tray-registration success must not be needed to hide windows.
            set_visibility(main, tool, true, false);
            assert_ne!(IsWindowVisible(main), 0);
            assert_ne!(IsWindowVisible(tool), 0);
            assert_eq!(
                GetWindowLongW(main, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW,
                0
            );
            assert!(route_minimize_to_tray(
                tool,
                WM_SYSCOMMAND,
                SC_MINIMIZE as usize
            ));
            let mut msg = MSG::default();
            assert_ne!(
                PeekMessageW(
                    &mut msg,
                    main,
                    super::super::APP_VISIBILITY,
                    super::super::APP_VISIBILITY,
                    PM_REMOVE
                ),
                0
            );
            assert_eq!(msg.wParam, 0);
            DestroyWindow(tool);
            DestroyWindow(main);
        }
    }
}
