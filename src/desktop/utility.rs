use super::{
    advanced::{
        check, checked, choices, clear_grid, control, grid, message, row, selected, set, text,
    },
    appearance, config, reference,
    ui::{self, Page},
    wide, State, APP_STATE,
};
use jkeyboard::shortcuts::{Chord, Key};
use std::{io::Read, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::*,
    UI::{Controls::*, Input::KeyboardAndMouse::EnableWindow, WindowsAndMessaging::*},
};

const MACRO: u16 = 141;
const CONVERT: u16 = 142;
const MACRO_LIST: i32 = 1038;
const NAME: i32 = 1006;
const CONTENT: i32 = 1042;
const SEARCH: i32 = 8005;
const FROM: i32 = 1041;
const TO: i32 = 1007;
const HOTKEY: i32 = 1006;
const MODIFIERS: [i32; 4] = [1001, 1003, 1004, 1005];
const FLAGS: [(i32, &str); 5] = [
    (1040, "convertToolToAllCaps"),
    (1012, "convertToolToAllNonCaps"),
    (1013, "convertToolToCapsFirstLetter"),
    (1014, "convertToolToCapsEachWord"),
    (1011, "convertToolRemoveMark"),
];

pub fn open(state: &mut State, page: Page) -> bool {
    let resource = match page {
        Page::Macros => MACRO,
        Page::Convert => CONVERT,
        _ => return false,
    };
    if state.tool_window.is_null() {
        let window = unsafe {
            CreateDialogParamW(
                state.instance,
                resource as usize as *const u16,
                state.main,
                Some(proc),
                0,
            )
        };
        if window.is_null() {
            return false;
        }
        state.tool_window = window;
        state.page = page;
        let title = if page == Page::Macros {
            "Thiết lập gõ tắt - Jkeyboard"
        } else {
            "Công cụ chuyển mã - Jkeyboard"
        };
        unsafe {
            SetWindowTextW(window, wide(title).as_ptr());
            SendMessageW(window, WM_SETICON, ICON_SMALL as usize, state.icon as isize);
            EnableWindow(state.main, 0);
        }
        reference::apply_template_geometry(window, state.font, state.reference_heading);
        let (w, h) = if page == Page::Macros {
            (415, 253)
        } else {
            (283, 194)
        };
        let desired = reference::rect(window, 0, 0, w, h);
        let mut bounds = RECT::default();
        let mut client = RECT::default();
        unsafe {
            GetWindowRect(window, &mut bounds);
            GetClientRect(window, &mut client);
            let width = desired.right + bounds.right - bounds.left - client.right;
            let height = desired.bottom + bounds.bottom - bounds.top - client.bottom;
            let mut owner = RECT::default();
            GetWindowRect(state.main, &mut owner);
            let origin = (
                owner.left + (owner.right - owner.left - width) / 2,
                owner.top + (owner.bottom - owner.top - height) / 2,
            );
            SetWindowPos(
                window,
                null_mut(),
                origin.0,
                origin.1,
                width,
                height,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
        }
        if page == Page::Macros {
            init_macro(state);
        } else {
            init_convert(state);
        }
        appearance::style_controls(state, window);
        appearance::opacity(state);
    }
    if !state.smoke {
        unsafe {
            ShowWindow(state.tool_window, SW_SHOWNORMAL);
            SetForegroundWindow(state.tool_window);
        }
    }
    true
}

fn matching<'a>(state: &'a State, search: &'a str) -> impl Iterator<Item = (&'a str, &'a str)> {
    state
        .config
        .entries_for_macros
        .entries()
        .filter(move |(name, content)| {
            search.is_empty()
                || [name.to_lowercase(), content.to_lowercase()]
                    .iter()
                    .any(|value| value.contains(search))
        })
}

fn refresh_list(state: &State) {
    let window = state.tool_window;
    let list = control(window, MACRO_LIST);
    clear_grid(list);
    let query = text(window, SEARCH).to_lowercase();
    for (index, (name, content)) in matching(state, &query).enumerate() {
        row(list, index, &[name, content], index);
    }
}

fn init_macro(state: &State) {
    let window = state.tool_window;
    grid(
        control(window, MACRO_LIST),
        &["Từ gõ tắt", "Nội dung đầy đủ"],
        &[20, 80],
    );
    check(window, 1001, state.config.flag("vAutoCapsMacro"));
    refresh_list(state);
}

fn macro_selection(state: &State) {
    let window = state.tool_window;
    let query = text(window, SEARCH).to_lowercase();
    if let Some((name, content)) =
        selected(control(window, MACRO_LIST)).and_then(|index| matching(state, &query).nth(index))
    {
        set(window, NAME, name);
        set(window, CONTENT, content);
        set(window, 1022, "Cập nhật");
    }
}

fn macro_command(state: &mut State, id: i32, event: u32) {
    let window = state.tool_window;
    match (id, event) {
        (SEARCH, EN_CHANGE) => {
            set(window, NAME, "");
            set(window, CONTENT, "");
            set(window, 1022, "+ Thêm");
        }
        (1022, BN_CLICKED) => {
            let name = text(window, NAME);
            let content = text(window, CONTENT);
            if name.trim().is_empty()
                || content.is_empty()
                || name.len() > u8::MAX as usize
                || content.len() > u16::MAX as usize
            {
                ui::error(state, "Kiểm tra từ gõ tắt và nội dung.");
                return;
            }
            state.config.entries_for_macros.set(&name, &content);
            state.queue_save();
            set(window, NAME, "");
            set(window, CONTENT, "");
            set(window, 1022, "+ Thêm");
        }
        (1043, BN_CLICKED) => {
            let name = text(window, NAME);
            if state.config.entries_for_macros.remove(&name) {
                state.queue_save();
            }
            set(window, NAME, "");
            set(window, CONTENT, "");
            set(window, 1022, "+ Thêm");
        }
        (1044 | 1045, BN_CLICKED) => {
            let save = id == 1045;
            let Some(path) = ui::choose_text_file(window, save, "Jkeyboard-go-tat.txt") else {
                return;
            };
            let result = if save {
                config::atomic_write(
                    &path,
                    state.config.entries_for_macros.export_text().as_bytes(),
                )
            } else {
                let mut value = String::new();
                let read = std::fs::File::open(&path)
                    .and_then(|f| f.take(4 * 1024 * 1024 + 1).read_to_string(&mut value));
                read.and_then(|count| {
                    if count > 4 * 1024 * 1024 {
                        return Err(std::io::Error::other("Tệp gõ tắt quá lớn."));
                    }
                    state
                        .config
                        .entries_for_macros
                        .import_text(value.trim_start_matches('\u{feff}'), true);
                    state.queue_save();
                    Ok(())
                })
            };
            if let Err(error) = result {
                ui::error(state, &error.to_string());
            }
        }
        (1001, BN_CLICKED) => {
            state
                .config
                .put_number(0, "vAutoCapsMacro", u32::from(checked(window, 1001)));
            state.queue_save();
            reference::sync(state);
        }
        _ => return,
    }
    refresh_list(state);
}

fn init_convert(state: &State) {
    let window = state.tool_window;
    let codes = [
        "Unicode",
        "TCVN3 (ABC)",
        "VNI Windows",
        "Unicode Tổ hợp",
        "Vietnamese Locale CP 1258",
    ];
    choices(
        window,
        FROM,
        &codes,
        state.config.number(0, "convertToolFromCode", 0).min(4) as usize,
    );
    choices(
        window,
        TO,
        &codes,
        state.config.number(0, "convertToolToCode", 0).min(4) as usize,
    );
    for (id, key) in FLAGS {
        check(window, id, state.config.number(0, key, 0) != 0);
    }
    check(
        window,
        1015,
        state
            .config
            .number(0, "convertToolDontAlertWhenCompleted", 0)
            == 0,
    );
    check(window, 1016, true);
    unsafe {
        EnableWindow(control(window, 1016), 0);
    }
    message(window, HOTKEY, EM_SETREADONLY, 1, 0);
    sync_key(state);
}

fn sync_key(state: &State) {
    let window = state.tool_window;
    let value = state.config.number(0, "convertToolHotKey", 0xfe0000fe);
    for (i, id) in MODIFIERS.into_iter().enumerate() {
        check(window, id, (value >> (8 + i)) & 1 != 0);
    }
    let key = config::hotkey_vk(value);
    let label = if config::has_primary(key) {
        Chord {
            modifiers: 0,
            keys: vec![Key {
                vk: key as u16,
                numpad_enter: false,
            }],
        }
        .label()
    } else {
        String::new()
    };
    set(window, HOTKEY, &label);
}

fn update_key(state: &mut State, value: u32) {
    state.config.put_number(0, "convertToolHotKey", value);
    state.hotkey();
    sync_key(state);
    state.queue_save();
}

pub fn key_message(state: &mut State, msg: &MSG) -> bool {
    if state.tool_window.is_null()
        || state.page != Page::Convert
        || msg.message != WM_KEYDOWN
        || msg.hwnd != control(state.tool_window, HOTKEY)
    {
        return false;
    }
    let key = match msg.wParam as u32 {
        8 | 46 => 0xfe,
        0x20 | 0x30..=0x39 | 0x41..=0x5a | 0x70..=0x87 => msg.wParam as u32,
        _ => return false,
    };
    let current = state.config.number(0, "convertToolHotKey", 0xfe0000fe);
    update_key(state, (current & 0x00ff_ff00) | key | (key << 24));
    true
}

fn convert_command(state: &mut State, id: i32, event: u32) {
    let window = state.tool_window;
    match (id, event) {
        (1022, BN_CLICKED) => convert_clipboard(state),
        (FROM | TO, CBN_SELCHANGE) => {
            let value = message(window, id, CB_GETCURSEL, 0, 0).clamp(0, 4) as u32;
            state.config.put_number(
                0,
                if id == FROM {
                    "convertToolFromCode"
                } else {
                    "convertToolToCode"
                },
                value,
            );
        }
        (1039, BN_CLICKED) => {
            let from = message(window, FROM, CB_GETCURSEL, 0, 0).clamp(0, 4);
            let to = message(window, TO, CB_GETCURSEL, 0, 0).clamp(0, 4);
            message(window, FROM, CB_SETCURSEL, to as usize, 0);
            message(window, TO, CB_SETCURSEL, from as usize, 0);
            state.config.put_number(0, "convertToolFromCode", to as u32);
            state.config.put_number(0, "convertToolToCode", from as u32);
        }
        (_, BN_CLICKED) => {
            if let Some((_, name)) = FLAGS.iter().find(|(field, _)| *field == id) {
                let checked = checked(window, id);
                state.config.put_number(0, name, u32::from(checked));
                if checked && id != 1011 {
                    for &(other, key) in &FLAGS[..4] {
                        if other != id {
                            check(window, other, false);
                            state.config.put_number(0, key, 0);
                        }
                    }
                }
            } else if id == 1015 {
                state.config.put_number(
                    0,
                    "convertToolDontAlertWhenCompleted",
                    u32::from(!checked(window, id)),
                );
            } else if let Some(bit) = MODIFIERS.iter().position(|&field| id == field) {
                let before = state.config.number(0, "convertToolHotKey", 0xfe0000fe);
                let mask = 1 << (8 + bit);
                update_key(
                    state,
                    (before & !mask) | (u32::from(checked(window, id)) << (8 + bit)),
                );
            } else {
                return;
            }
        }
        _ => return,
    }
    state.queue_save();
}

pub fn convert_clipboard(state: &State) {
    match ui::quick_convert(state) {
        Ok(()) => {
            if state
                .config
                .number(0, "convertToolDontAlertWhenCompleted", 0)
                == 0
            {
                unsafe {
                    MessageBoxW(
                        state.ui_window(),
                        wide("Chuyển mã thành công.").as_ptr(),
                        wide("Jkeyboard").as_ptr(),
                        MB_OK | MB_ICONINFORMATION,
                    );
                }
            }
        }
        Err(problem) => ui::error(state, &problem),
    }
}

unsafe extern "system" fn proc(window: HWND, msg: u32, w: WPARAM, l: LPARAM) -> isize {
    if ui::route_minimize_to_tray(window, msg, w) {
        return 1;
    }
    if msg == WM_MEASUREITEM && l != 0 {
        return unsafe { super::tray::measure(&mut *(l as *mut _)) } as isize;
    }
    if msg == WM_DRAWITEM && l != 0 && unsafe { super::tray::draw(&*(l as *const _)) } {
        return 1;
    }
    if msg == WM_INITDIALOG {
        return 1;
    }
    if !matches!(
        msg,
        WM_CLOSE
            | WM_COMMAND
            | WM_NOTIFY
            | WM_ERASEBKGND
            | WM_CTLCOLORSTATIC
            | WM_CTLCOLORBTN
            | WM_CTLCOLOREDIT
    ) {
        return 0;
    }
    APP_STATE.with(|slot| {
        let Ok(mut slot) = slot.try_borrow_mut() else {
            return 0;
        };
        let Some(state) = slot.as_mut().filter(|state| state.tool_window == window) else {
            return 0;
        };
        let id = (w & 0xffff) as i32;
        let event = (w >> 16) as u32;
        match msg {
            WM_CLOSE => ui::close_tools(state),
            WM_COMMAND if id >= 8300 || id == 142 => ui::command(state, w, l),
            WM_COMMAND if matches!(id, 1 | 2) => ui::close_tools(state),
            WM_COMMAND if state.page == Page::Macros => macro_command(state, id, event),
            WM_COMMAND => convert_command(state, id, event),
            WM_NOTIFY if l != 0 && state.page == Page::Macros => {
                let header = unsafe { &*(l as *const NMHDR) };
                if header.idFrom == MACRO_LIST as usize && header.code == LVN_ITEMCHANGED {
                    macro_selection(state);
                }
            }
            WM_ERASEBKGND => return appearance::paint_surface(state, window, w as _),
            WM_CTLCOLORSTATIC | WM_CTLCOLORBTN | WM_CTLCOLOREDIT => {
                return appearance::control_color(state, msg, w as _, l as _)
            }
            _ => return 0,
        }
        1
    })
}

pub fn validate(state: &State, page: Page) -> bool {
    let window = state.tool_window;
    if !reference::validate_fonts(state, window) {
        return false;
    }
    match page {
        Page::Macros => {
            !control(window, MACRO_LIST).is_null() && text(window, 1044) == "Nạp từ file..."
        }
        Page::Convert => !control(window, FROM).is_null() && text(window, 1022) == "Chuyển mã",
        _ => false,
    }
}
