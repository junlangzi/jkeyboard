use super::{
    appearance, apps,
    config::{self, Profile},
    picker, reference,
    ui::{self, Page},
    wide, widgets, State, APP_STATE,
};
use jkeyboard::{
    shortcuts::{self, Chord, Rule},
    typing::Method,
};
use std::{mem::zeroed, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    UI::{Controls::*, Input::KeyboardAndMouse::EnableWindow, WindowsAndMessaging::*},
};

const ROOT: u16 = 8020;
const PAGES: [u16; 4] = [8021, 8022, 8023, 8024];
const NAV: i32 = 8200;
const SOURCE: i32 = 5003;
const TARGET: i32 = 5004;
const LIST: i32 = 5002;
const RULE_SCOPE: i32 = 8004;
const PICK_SRC: i32 = 8600;
const PICK_DST: i32 = 8601;
const APP_LIST: i32 = 8100;
const THEME: i32 = 5011;
const EFFECTS: [&str; 4] = [
    "UIAnimation",
    "UIClickSound",
    "UIHoverSound",
    "UILanguageSound",
];

#[derive(Default)]
pub struct Advanced {
    pages: [HWND; 4],
    rule_edit: Option<usize>,
    scope: String,
}

pub fn page_index(page: Page) -> Option<usize> {
    match page {
        Page::Shortcuts => Some(0),
        Page::Applications => Some(1),
        Page::Appearance => Some(2),
        Page::System => Some(3),
        _ => None,
    }
}

pub(super) fn control(window: HWND, id: i32) -> HWND {
    unsafe { GetDlgItem(window, id) }
}
pub(super) fn message(window: HWND, id: i32, msg: u32, w: usize, l: isize) -> isize {
    unsafe { SendDlgItemMessageW(window, id, msg, w, l) }
}
pub(super) fn check(window: HWND, id: i32, value: bool) {
    message(window, id, BM_SETCHECK, usize::from(value), 0);
}
pub(super) fn checked(window: HWND, id: i32) -> bool {
    message(window, id, BM_GETCHECK, 0, 0) == 1
}
pub(super) fn set(window: HWND, id: i32, value: &str) {
    unsafe {
        SetDlgItemTextW(window, id, wide(value).as_ptr());
        InvalidateRect(control(window, id), std::ptr::null(), 0);
    }
}
pub(super) fn text(window: HWND, id: i32) -> String {
    let child = control(window, id);
    let length = unsafe { GetWindowTextLengthW(child) }.max(0);
    let mut value = vec![0; length as usize + 1];
    let count = unsafe { GetWindowTextW(child, value.as_mut_ptr(), length + 1) }.max(0) as usize;
    String::from_utf16_lossy(&value[..count])
}
pub(super) fn choices(window: HWND, id: i32, items: &[&str], selected: usize) {
    for item in items {
        message(window, id, CB_ADDSTRING, 0, wide(item).as_ptr() as isize);
    }
    message(window, id, CB_SETCURSEL, selected, 0);
}
pub(super) fn grid(list: HWND, headers: &[&str], widths: &[i32]) {
    let mut bounds = RECT::default();
    unsafe {
        GetClientRect(list, &mut bounds);
        let width = (bounds.right - GetSystemMetrics(SM_CXVSCROLL) - 2).max(1);
        SendMessageW(
            list,
            LVM_SETEXTENDEDLISTVIEWSTYLE,
            0,
            (LVS_EX_FULLROWSELECT
                | LVS_EX_DOUBLEBUFFER
                | if GetDlgCtrlID(list) == LIST {
                    LVS_EX_GRIDLINES | LVS_EX_LABELTIP
                } else {
                    0
                }) as isize,
        );
        let mut allocated = 0;
        for (i, (&header, &ratio)) in headers.iter().zip(widths).enumerate() {
            let mut caption = wide(header);
            let column_width = if i + 1 == headers.len() {
                width - allocated
            } else {
                width * ratio / 100
            };
            allocated += column_width;
            let column = LVCOLUMNW {
                mask: LVCF_TEXT | LVCF_WIDTH,
                cx: column_width,
                pszText: caption.as_mut_ptr(),
                ..zeroed()
            };
            SendMessageW(
                list,
                LVM_INSERTCOLUMNW,
                i,
                (&column as *const LVCOLUMNW) as isize,
            );
        }
    }
}

pub(super) fn row(list: HWND, index: usize, values: &[&str], key: usize) {
    unsafe {
        for (col, value) in values.iter().enumerate() {
            let mut caption = wide(value);
            let item = LVITEMW {
                mask: LVIF_TEXT | if col == 0 { LVIF_PARAM } else { 0 },
                iItem: index as i32,
                iSubItem: col as i32,
                pszText: caption.as_mut_ptr(),
                lParam: key as isize,
                ..zeroed()
            };
            SendMessageW(
                list,
                if col == 0 {
                    LVM_INSERTITEMW
                } else {
                    LVM_SETITEMW
                },
                0,
                (&item as *const LVITEMW) as isize,
            );
        }
    }
}

pub(super) fn clear_grid(list: HWND) {
    unsafe {
        SendMessageW(list, LVM_DELETEALLITEMS, 0, 0);
    }
}

fn rules(state: &State) {
    let page = state.advanced.pages[0];
    let list = control(page, LIST);
    clear_grid(list);
    unsafe {
        EnableWindow(control(page, 5006), 0);
    }
    let query = text(page, 8003).to_lowercase();
    let mut index = 0;
    for (key, rule) in state.config.rules.iter().enumerate() {
        let source = rule.source.label();
        let target = rule.target.label();
        let scope = scope_label(&rule.scope);
        if query.is_empty()
            || [&source, &target, &rule.scope]
                .iter()
                .any(|value| value.to_lowercase().contains(&query))
        {
            row(list, index, &[&source, &target, scope], key);
            index += 1;
        }
    }
}

fn profiles(state: &State) {
    let list = control(state.advanced.pages[1], APP_LIST);
    clear_grid(list);
    const MODES: [&str; 5] = ["Mặc định", "Telex", "VNI", "Simple Telex", "Simple Telex 2"];
    for (key, (name, profile)) in state.config.profiles.iter().enumerate() {
        row(
            list,
            key,
            &[
                name,
                match profile.language {
                    Some(true) => "Việt",
                    Some(false) => "Anh",
                    None => "Mặc định",
                },
                MODES[profile.method.map_or(0, |m| 1 + m as usize)],
                if profile.keys { "Bật" } else { "Tắt" },
            ],
            key,
        );
    }
}

pub(super) fn selected(list: HWND) -> Option<usize> {
    unsafe {
        let index = SendMessageW(list, LVM_GETNEXTITEM, usize::MAX, LVNI_SELECTED as isize);
        if index < 0 {
            return None;
        }
        let mut item = LVITEMW {
            mask: LVIF_PARAM,
            iItem: index as i32,
            ..zeroed()
        };
        (SendMessageW(list, LVM_GETITEMW, 0, (&mut item as *mut LVITEMW) as isize) != 0)
            .then_some(item.lParam as usize)
    }
}

fn init(state: &mut State) {
    let window = state.tool_window;
    for (i, id) in PAGES.into_iter().enumerate() {
        let child = unsafe {
            CreateDialogParamW(
                state.instance,
                id as usize as *const u16,
                window,
                Some(proc),
                0,
            )
        };
        state.advanced.pages[i] = child;
        if child.is_null() {
            continue;
        }
        reference::apply_template_geometry(child, state.font, state.reference_heading);
        reference::move_to(child, reference::rect(window, 80, 24, 212, 202));
    }
    let [keys, app, theme, _backup] = state.advanced.pages;
    grid(
        control(keys, LIST),
        &["Tổ hợp gốc", "Tổ hợp thay thế", "Ứng dụng áp dụng"],
        &[29, 29, 42],
    );
    grid(
        control(app, APP_LIST),
        &["Ứng dụng", "Chế độ", "Kiểu gõ", "Phím"],
        &[43, 22, 22, 13],
    );
    choices(
        keys,
        RULE_SCOPE,
        &[
            "Toàn bộ ứng dụng (all)",
            "Toàn bộ ứng dụng trừ ứng dụng",
            "Ứng dụng riêng lẻ",
        ],
        0,
    );
    choices(app, 8103, &["Mặc định", "Tiếng Anh", "Tiếng Việt"], 0);
    choices(
        app,
        8104,
        &["Mặc định", "Telex", "VNI", "Simple Telex", "Simple Telex 2"],
        0,
    );
    choices(theme, THEME, appearance::THEMES, 0);
    check(keys, 5001, state.config.key_rules_on);
    check(app, 8105, true);
    message(app, 8101, EM_SETLIMITTEXT, 239, 0);
    message(theme, 8110, TBM_SETRANGE, 1, (255 << 16) | 191);
    for id in 8500..8520 {
        reference::button_paint(theme, id);
    }
    save_scope(state, "all".into());
    rules(state);
    profiles(state);
    sync_theme(state);
    sync_diagnostics(state);
}

fn sync_theme(state: &State) {
    let page = state.advanced.pages[2];
    message(
        page,
        THEME,
        CB_SETCURSEL,
        state.config.number(0, "vTheme", 1).min(8) as usize,
        0,
    );
    message(
        page,
        8110,
        TBM_SETPOS,
        1,
        state
            .config
            .number(2, "AeroAlphaSharp", 255)
            .clamp(191, 255) as isize,
    );
    for (i, key) in EFFECTS.into_iter().enumerate() {
        check(page, 8410 + i as i32, state.config.ui_flag(key, true));
    }
    unsafe {
        InvalidateRect(page, std::ptr::null(), 1);
    }
}

const DIAGNOSTIC_NOTE: &str = "Lưu ý: Windows có thể âm thầm gỡ hook dù trạng thái báo đã cài.";

fn diagnostic_rows(state: &State) -> [(&'static str, String, bool); 6] {
    let installed = !state.keyboard.is_null();
    let (startup_label, startup_ok) = match ui::startup_status(state.config.flag("vRunAsAdmin")) {
        ui::StartupStatus::Registered => ("Đã đăng ký", true),
        ui::StartupStatus::Missing => ("Chưa đăng ký", !state.config.flag("vRunWithWindows")),
        ui::StartupStatus::Unavailable => ("Không đọc được cấu hình", false),
    };
    [
        (
            "Hook:",
            format!(
                "Bộ gõ: {}; phím: {}",
                if installed { "OK" } else { "lỗi" },
                if super::remap_hook::running() {
                    "OK"
                } else {
                    "dự phòng"
                }
            ),
            installed,
        ),
        ("Nhận phím:", super::remap_hook::receive_status(), true),
        {
            let (value, ok) = super::input::remap_status();
            ("Gửi phím:", value, ok)
        },
        (
            "Quyền thực tế:",
            if ui::elevated() {
                "Administrator"
            } else {
                "Người dùng thường"
            }
            .into(),
            true,
        ),
        ("Khởi động cùng Windows:", startup_label.into(), startup_ok),
        ("Số lần khởi tạo lại:", state.recovered.to_string(), true),
    ]
}

fn diagnostics(state: &State) -> String {
    let mut text = String::new();
    for (label, value, _) in diagnostic_rows(state) {
        text.push_str(&format!("{label} {value}\r\n"));
    }
    text.push_str("\r\n");
    text.push_str(DIAGNOSTIC_NOTE);
    text
}

pub(super) fn sync_diagnostics(state: &State) {
    let page = state.advanced.pages[3];
    let content = diagnostics(state);
    if text(page, 8120) != content {
        set(page, 8120, &content);
        unsafe {
            InvalidateRect(control(page, 8120), std::ptr::null(), 0);
        }
    }
}

pub fn open(state: &mut State, page: Page) -> bool {
    let Some(index) = page_index(page) else {
        return false;
    };
    if state.tool_window.is_null() {
        let window = unsafe {
            CreateDialogParamW(
                state.instance,
                ROOT as usize as *const u16,
                state.main,
                Some(proc),
                0,
            )
        };
        if window.is_null() {
            return false;
        }
        state.tool_window = window;
        state.tool_font = null_mut();
        state.advanced = Advanced::default();
        unsafe {
            SetWindowTextW(window, wide("Jkeyboard v0.3.4 - Cài đặt nâng cao").as_ptr());
        }
        reference::apply_template_geometry(window, state.font, state.reference_heading);
        unsafe {
            let style = GetWindowLongPtrW(window, GWL_STYLE);
            SetWindowLongPtrW(
                window,
                GWL_STYLE,
                style & !((WS_CAPTION | WS_DLGFRAME | WS_BORDER | WS_THICKFRAME) as isize),
            );
            let ex = GetWindowLongPtrW(window, GWL_EXSTYLE);
            SetWindowLongPtrW(
                window,
                GWL_EXSTYLE,
                ex & !((WS_EX_DLGMODALFRAME
                    | WS_EX_WINDOWEDGE
                    | WS_EX_CLIENTEDGE
                    | WS_EX_STATICEDGE) as isize),
            );
            SetWindowPos(
                window,
                null_mut(),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
        let extent = reference::rect(window, 0, 0, 300, 248);
        let mut bounds = RECT::default();
        let mut client = RECT::default();
        unsafe {
            GetWindowRect(window, &mut bounds);
            GetClientRect(window, &mut client);
            SetWindowPos(
                window,
                null_mut(),
                0,
                0,
                extent.right + bounds.right - bounds.left - client.right,
                extent.bottom + bounds.bottom - bounds.top - client.bottom,
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
            EnableWindow(state.main, 0);
        }
        reference::round_frame(window);
        reference::move_to(
            control(window, 1),
            reference::rect(window, 240, 232, 52, 12),
        );
        init(state);
        appearance::style_controls(state, window);
        appearance::opacity(state);
    }
    select(state, index);
    if !state.smoke {
        unsafe {
            ShowWindow(state.tool_window, SW_SHOWNORMAL);
            SetForegroundWindow(state.tool_window);
        }
    }
    true
}

fn select(state: &mut State, index: usize) {
    unsafe {
        if index == 3 {
            SetTimer(state.main, 2, 1000, None);
        } else {
            KillTimer(state.main, 2);
        }
    }
    if index == 3 {
        sync_diagnostics(state);
    }

    state.page = [
        Page::Shortcuts,
        Page::Applications,
        Page::Appearance,
        Page::System,
    ][index];
    for (i, window) in state.advanced.pages.into_iter().enumerate() {
        unsafe {
            ShowWindow(window, if i == index { SW_SHOW } else { SW_HIDE });
        }
        check(state.tool_window, NAV + i as i32, i == index);
    }
}

fn scope_mode(scope: &str) -> usize {
    if scope.is_empty() || scope == "*" || scope.eq_ignore_ascii_case("all") {
        0
    } else if scope.starts_with('!') || scope.starts_with("*;!") {
        1
    } else {
        2
    }
}
fn scope_label(scope: &str) -> &str {
    ["all", "all all custom", "custom"][scope_mode(scope)]
}

fn persist_rules(state: &mut State) {
    let value: String = state
        .config
        .rules
        .iter()
        .map(|rule| {
            format!(
                "{}={}\t{}\n",
                rule.source.label(),
                rule.target.label(),
                rule.scope
            )
        })
        .collect();
    state.config.put_string(1, "Rules", &value);
    state.remapper.reset();
    state.queue_save();
    rules(state);
}

fn save_scope(state: &mut State, scope: String) {
    state.advanced.scope = scope;
    let page = state.advanced.pages[0];
    unsafe {
        EnableWindow(
            control(page, 8030),
            (scope_mode(&state.advanced.scope) != 0) as i32,
        );
    }
    message(
        page,
        RULE_SCOPE,
        CB_SETCURSEL,
        scope_mode(&state.advanced.scope),
        0,
    );
}

fn pick_scope(state: &mut State, mode: usize) {
    if mode == 0 {
        save_scope(state, "all".into());
        return;
    }
    let seed = state
        .advanced
        .scope
        .split(';')
        .map(str::trim)
        .map(|name| name.trim_start_matches('!').to_owned());
    let changed =
        apps::choose(state, seed, mode == 1).map(|names| match (mode, names.is_empty()) {
            (_, true) => "all".into(),
            (1, false) => format!("*;!{}", names.join(";!")),
            _ => names.join(";"),
        });
    match changed {
        Some(scope) if shortcuts::valid_scope(&scope) => save_scope(state, scope),
        _ => message_scope(state),
    }
}

fn message_scope(state: &State) {
    message(
        state.advanced.pages[0],
        RULE_SCOPE,
        CB_SETCURSEL,
        scope_mode(&state.advanced.scope),
        0,
    );
}

fn edit_rule(state: &mut State, index: usize, fill: bool) {
    if let Some(rule) = state.config.rules.get(index) {
        let scope = rule.scope.clone();
        let page = state.advanced.pages[0];
        if fill {
            set(page, SOURCE, &rule.source.label());
            set(page, TARGET, &rule.target.label());
            state.advanced.rule_edit = Some(index);
        }
        save_scope(state, scope);
    }
}

fn rules_command(state: &mut State, id: i32, event: u32) {
    let page = state.advanced.pages[0];
    match (id, event) {
        (8003, EN_CHANGE) => rules(state),
        (RULE_SCOPE, CBN_SELENDOK) => {
            let mode = message(page, RULE_SCOPE, CB_GETCURSEL, 0, 0).clamp(0, 2) as usize;
            if let Some(index) = selected(control(page, LIST)) {
                edit_rule(state, index, false);
            }
            pick_scope(state, mode);
        }
        (8030, BN_CLICKED) => pick_scope(state, scope_mode(&state.advanced.scope).max(1)),
        (5001, BN_CLICKED) => {
            state.config.key_rules_on = checked(page, 5001);
            state
                .config
                .put_number(1, "Enabled", u32::from(state.config.key_rules_on));
            state.remapper.reset();
            state.queue_save();
            reference::sync(state);
        }
        (SOURCE | TARGET | PICK_SRC | PICK_DST, BN_CLICKED) => {
            let field = if matches!(id, SOURCE | PICK_SRC) {
                SOURCE
            } else {
                TARGET
            };
            if let Some(chord) = picker::choose(state, &text(page, field), field == TARGET) {
                set(page, field, &chord);
            }
        }
        (5005, BN_CLICKED) => {
            let selected = selected(control(page, LIST));
            let source = Chord::parse(&text(page, SOURCE));
            let target = Chord::parse(&text(page, TARGET));
            let scope = if state.advanced.scope.is_empty() {
                "all".into()
            } else {
                state.advanced.scope.clone()
            };
            match (source, target) {
                (Some(source), Some(target))
                    if source != target
                        && source.action().is_none()
                        && shortcuts::valid_scope(&scope) =>
                {
                    let collision = state
                        .config
                        .rules
                        .iter()
                        .position(|rule| rule.source == source);
                    let index = state.advanced.rule_edit.or(collision);
                    if let Some(index) = index.filter(|&i| i < state.config.rules.len()) {
                        state.config.rules[index] = Rule {
                            source,
                            target,
                            scope,
                        };
                    } else if state.config.rules.len() < 128 {
                        state.config.rules.push(Rule {
                            source,
                            target,
                            scope,
                        });
                    } else {
                        ui::error(
                            state,
                            "Đã đủ 128 quy tắc. Hãy xóa một quy tắc trước khi thêm.",
                        );
                        return;
                    }
                }
                (None, None) if selected.is_some() && shortcuts::valid_scope(&scope) => {
                    state.config.rules[selected.unwrap()].scope = scope;
                }
                _ => {
                    ui::error(state, "Tổ hợp không hợp lệ hoặc hai tổ hợp giống nhau.");
                    return;
                }
            }
            persist_rules(state);
            reset_rule(state);
        }
        (5006, BN_CLICKED) => {
            if let Some(index) = selected(control(page, LIST)) {
                state.config.rules.remove(index);
                persist_rules(state);
                reset_rule(state);
            }
        }
        _ => (),
    }
}

fn reset_rule(state: &mut State) {
    state.advanced.rule_edit = None;
    let page = state.advanced.pages[0];
    set(page, SOURCE, "");
    set(page, TARGET, "");
    save_scope(state, "all".into());
}

fn app_command(state: &mut State, id: i32) {
    let page = state.advanced.pages[1];
    match id {
        8102 => {
            if let Some(path) = ui::choose_file(state.tool_window, false, true) {
                if let Some(name) = path.file_name().and_then(|name| name.to_str()) {
                    set(page, 8101, name);
                }
            }
        }
        8106 | 8107 => {
            let name = text(page, 8101).trim().to_lowercase();
            if !name.ends_with(".exe")
                || !shortcuts::valid_scope(&name)
                || name.contains([';', '*', '!'])
            {
                ui::error(state, "Tên chương trình không hợp lệ.");
                return;
            }
            if id == 8107 {
                state.config.profiles.remove(&name);
            } else if state.config.profiles.len() < 128 || state.config.profiles.contains_key(&name)
            {
                let mode = message(page, 8103, CB_GETCURSEL, 0, 0);
                let method = message(page, 8104, CB_GETCURSEL, 0, 0);
                state.config.profiles.insert(
                    name,
                    Profile {
                        language: match mode {
                            1 => Some(false),
                            2 => Some(true),
                            _ => None,
                        },
                        method: Method::ALL.get((method - 1) as usize).copied(),
                        keys: checked(page, 8105),
                    },
                );
            }
            let values: String = state
                .config
                .profiles
                .iter()
                .map(|(name, profile)| {
                    format!(
                        "{name}\t{}\t{}\t{}\n",
                        profile.language.map_or(-1, |v| v as i8),
                        profile.method.map_or(-1, |m| m as i8),
                        u8::from(profile.keys)
                    )
                })
                .collect();
            state.config.put_string(2, "Profiles", &values);
            state.queue_save();
            profiles(state);
        }
        _ => (),
    }
}

fn app_selection(state: &State) {
    let page = state.advanced.pages[1];
    if let Some((name, profile)) =
        selected(control(page, APP_LIST)).and_then(|i| state.config.profiles.iter().nth(i))
    {
        set(page, 8101, name);
        message(
            page,
            8103,
            CB_SETCURSEL,
            profile.language.map_or(0, |v| 1 + usize::from(v)),
            0,
        );
        message(
            page,
            8104,
            CB_SETCURSEL,
            profile.method.map_or(0, |m| 1 + m as usize),
            0,
        );
        check(page, 8105, profile.keys);
    }
}

fn theme_command(state: &mut State, id: i32, event: u32) {
    let page = state.advanced.pages[2];
    match (id, event) {
        (THEME, CBN_SELCHANGE) => {
            state.config.put_number(
                0,
                "vTheme",
                message(page, THEME, CB_GETCURSEL, 0, 0).clamp(0, 8) as u32,
            );
            appearance::theme_accent(state, state.config.number(0, "vTheme", 1));
            appearance::refresh(state);
            reference::sync(state);
        }
        (8112, BN_CLICKED) => {
            state.config.put_number(2, "Accent", 0);
            state.config.put_number(2, "AeroAlphaSharp", 255);
            appearance::refresh(state);
        }
        (8410..=8413, BN_CLICKED) => {
            state.config.put_number(
                2,
                EFFECTS[(id - 8410) as usize],
                u32::from(checked(page, id)),
            );
        }
        (8500..=8519, BN_CLICKED) => {
            state.config.put_number(2, "Accent", (id - 8500) as u32);
            appearance::refresh(state);
        }
        _ => return,
    }
    sync_theme(state);
    state.queue_save();
}

fn backup_command(state: &mut State, id: i32) {
    if matches!(id, 8130 | 8131) {
        let save = id == 8130;
        if let Some(path) = ui::choose_file(state.tool_window, save, false) {
            let result = if save {
                state.config.export(&path)
            } else {
                state.config.import(&path)
            };
            if let Err(problem) = result {
                ui::error(state, &problem.to_string());
            } else if !save {
                super::context::set_enabled(state.config.flag("vPasswordCompatibility"));
                state.hotkey();
                state.composition.clear();
                state.remapper.reset();
                appearance::refresh(state);
                reference::sync(state);
                rules(state);
                profiles(state);
                sync_theme(state);
                sync_diagnostics(state);
                check(state.advanced.pages[0], 5001, state.config.key_rules_on);
            }
        }
    } else if id == 8121 {
        state.hooks();
        state.recovered += 1;
        sync_diagnostics(state);
    } else if id == 8122 {
        if let Some(path) = ui::choose_diagnostic_file(state.tool_window) {
            if let Err(problem) = config::atomic_write(&path, diagnostics(state).as_bytes()) {
                ui::error(state, &problem.to_string());
            }
        }
    }
}

fn draw(state: &State, window: HWND, item: &DRAWITEMSTRUCT) -> bool {
    let id = item.CtlID as i32;
    if window == state.advanced.pages[0] && matches!(id, SOURCE | TARGET) {
        let theme = widgets::Theme::from_state(state);
        let dc = item.hDC;
        unsafe {
            let saved = SaveDC(dc);
            // Owner-drawn button: no native Edit client/non-client paint passes.
            appearance::paint_surface(state, item.hwndItem, dc);
            let mut bounds = item.rcItem;
            InflateRect(&mut bounds, -1, -1);
            let focused = item.itemState & ODS_FOCUS != 0;
            let pressed = item.itemState & ODS_SELECTED != 0;
            widgets::shape(
                dc,
                bounds,
                theme.card,
                if focused || pressed {
                    theme.accent
                } else {
                    theme.edge
                },
                widgets::scale(window, 5),
            );
            let value = text(window, id);
            let label = if value.is_empty() {
                "Chọn phím…"
            } else {
                &value
            };
            SelectObject(dc, state.font);
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(
                dc,
                if value.is_empty() {
                    widgets::rgb(115, 122, 134)
                } else {
                    theme.text
                },
            );
            bounds.left += widgets::scale(window, 8);
            bounds.right -= widgets::scale(window, 8);
            DrawTextW(
                dc,
                wide(label).as_ptr(),
                -1,
                &mut bounds,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
            );
            RestoreDC(dc, saved);
        }
        return true;
    }
    if window == state.advanced.pages[2] && (8500..8520).contains(&id) {
        let mut item = *item;
        item.CtlID = (300 + id - 8500) as u32;
        return ui::draw(state, &item);
    }
    if window == state.advanced.pages[3] && id == 8120 {
        let mut rect = item.rcItem;
        let theme = widgets::Theme::from_state(state);
        appearance::paint_surface(state, item.hwndItem, item.hDC);
        unsafe {
            let dc = item.hDC;
            let saved = SaveDC(dc);
            SetBkMode(dc, TRANSPARENT as i32);
            SelectObject(dc, state.font);
            let mut metrics: TEXTMETRICW = zeroed();
            GetTextMetricsW(dc, &mut metrics);
            for (label, value, normal) in diagnostic_rows(state) {
                SelectObject(dc, state.reference_heading);
                SetTextColor(dc, theme.text);
                let label = wide(label);
                let len = label.len() as i32 - 1;
                let mut extent = SIZE::default();
                GetTextExtentPoint32W(dc, label.as_ptr(), len, &mut extent);
                TextOutW(dc, rect.left, rect.top, label.as_ptr(), len);
                SelectObject(dc, state.font);
                SetTextColor(
                    dc,
                    match (normal, theme.mode) {
                        (true, 2) => widgets::rgb(103, 225, 120),
                        (true, _) => widgets::rgb(24, 112, 38),
                        (false, 2) => widgets::rgb(255, 145, 145),
                        (false, _) => widgets::rgb(165, 35, 35),
                    },
                );
                let value = wide(&value);
                TextOutW(
                    dc,
                    rect.left + extent.cx + 6,
                    rect.top,
                    value.as_ptr(),
                    value.len() as i32 - 1,
                );
                rect.top += metrics.tmHeight;
            }
            rect.top += metrics.tmHeight;
            let mut lf: LOGFONTW = zeroed();
            let mut note_font = null_mut();
            if GetObjectW(
                state.font,
                size_of::<LOGFONTW>() as i32,
                (&mut lf as *mut LOGFONTW).cast(),
            ) != 0
            {
                lf.lfHeight = lf.lfHeight * 85 / 100;
                note_font = CreateFontIndirectW(&lf);
                if !note_font.is_null() {
                    SelectObject(dc, note_font);
                }
            }
            SetTextColor(dc, theme.text);
            DrawTextW(
                dc,
                wide(DIAGNOSTIC_NOTE).as_ptr(),
                -1,
                &mut rect,
                DT_LEFT | DT_WORDBREAK | DT_NOPREFIX,
            );
            RestoreDC(dc, saved);
            if !note_font.is_null() {
                DeleteObject(note_font);
            }
        }
        return true;
    }
    false
}

unsafe extern "system" fn proc(window: HWND, msg: u32, w: WPARAM, l: LPARAM) -> isize {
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
            | WM_LBUTTONDOWN
            | WM_COMMAND
            | WM_NOTIFY
            | WM_HSCROLL
            | WM_DRAWITEM
            | WM_ERASEBKGND
            | WM_CTLCOLORSTATIC
            | WM_CTLCOLORBTN
            | WM_CTLCOLOREDIT
            | WM_CTLCOLORLISTBOX
    ) {
        return 0;
    }
    APP_STATE.with(|slot| {
        let Ok(mut slot) = slot.try_borrow_mut() else {
            return 0;
        };
        let Some(state) = slot.as_mut() else {
            return 0;
        };
        let root = state.tool_window == window;
        let page = state.advanced.pages.iter().position(|&item| item == window);
        if !root && page.is_none() {
            return 0;
        }
        let id = (w & 0xffff) as i32;
        let event = (w >> 16) as u32;
        match msg {
            WM_CLOSE => ui::close_tools(state),
            WM_LBUTTONDOWN if root => {
                let y = ((l >> 16) & 0xffff) as i16 as i32;
                let scale = (state.dpi as i32 * 135 + 48) / 96;
                if y < 24 * scale / 100 {
                    let x = (l & 0xffff) as i16 as i32;
                    let mut bounds = RECT::default();
                    unsafe {
                        GetClientRect(window, &mut bounds);
                    }
                    let offset = bounds.right - x;
                    if offset >= 35 * scale / 100 && offset <= 47 * scale / 100 {
                        ui::close_tools(state);
                    } else {
                        let mut pos = POINT::default();
                        unsafe {
                            windows_sys::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture();
                            if GetCursorPos(&mut pos) != 0 {
                                let packed = (u32::from(pos.x as u16)
                                    | (u32::from(pos.y as u16) << 16))
                                    as LPARAM;
                                PostMessageW(window, WM_NCLBUTTONDOWN, HTCAPTION as usize, packed);
                            }
                        }
                    }
                }
            }
            WM_COMMAND if root => match id {
                1 | 2 => ui::close_tools(state),
                NAV..=8203 => select(state, (id - NAV) as usize),
                _ => ui::command(state, w, l),
            },
            WM_COMMAND => match page {
                Some(0) => rules_command(state, id, event),
                Some(1) => app_command(state, id),
                Some(2) => theme_command(state, id, event),
                Some(3) => backup_command(state, id),
                _ => (),
            },
            WM_NOTIFY if l != 0 => {
                let header = unsafe { &*(l as *const NMHDR) };
                if page == Some(0) && header.idFrom == LIST as usize && header.code == NM_DBLCLK {
                    if let Some(index) = selected(control(window, LIST)) {
                        edit_rule(state, index, true);
                    }
                } else if page == Some(0)
                    && header.idFrom == LIST as usize
                    && header.code == LVN_ITEMCHANGED
                {
                    unsafe {
                        EnableWindow(
                            control(window, 5006),
                            selected(control(window, LIST)).is_some() as i32,
                        );
                    }
                } else if page == Some(1)
                    && header.idFrom == APP_LIST as usize
                    && header.code == LVN_ITEMCHANGED
                {
                    app_selection(state);
                }
            }
            WM_HSCROLL if page == Some(2) => {
                let alpha = message(window, 8110, WM_USER, 0, 0).clamp(191, 255) as u32;
                if state.config.number(2, "AeroAlphaSharp", 255) != alpha {
                    state.config.put_number(2, "AeroAlphaSharp", alpha);
                    appearance::opacity(state);
                    state.queue_save();
                }
            }
            WM_DRAWITEM if l != 0 => {
                return draw(state, window, unsafe { &*(l as *const _) }) as isize
            }
            WM_ERASEBKGND => {
                return appearance::paint_surface(state, window, w as _);
            }
            WM_CTLCOLORSTATIC | WM_CTLCOLORBTN | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
                return appearance::control_color(state, msg, w as _, l as _)
            }
            _ => return 0,
        }
        1
    })
}

pub fn validate(state: &mut State) -> bool {
    let window = state.tool_window;
    let [keys, apps, theme, backup] = state.advanced.pages;
    if window.is_null()
        || [keys, apps, theme, backup]
            .iter()
            .any(|item| item.is_null())
    {
        return false;
    }
    if text(window, NAV) != "Tùy chỉnh phím" || text(theme, 8430) != "GIAO DIỆN CHƯƠNG TRÌNH"
    {
        return false;
    }
    if !reference::validate_fonts(state, window) {
        return false;
    }
    let rows = diagnostic_rows(state);
    if rows.iter().filter(|row| row.0 == "Hook:").count() != 1
        || rows
            .iter()
            .any(|row| row.0 == "Hook tùy chỉnh:" || row.0 == "Môi trường:")
    {
        return false;
    }
    let search = control(keys, 8003);
    let mut search_class = [0u16; 16];
    let length = unsafe { GetClassNameW(search, search_class.as_mut_ptr(), 16) } as usize;
    if !search_class[..length]
        .iter()
        .copied()
        .eq("Edit".encode_utf16())
    {
        return false;
    }
    for id in [SOURCE, TARGET] {
        let child = control(keys, id);
        let mut class = [0u16; 16];
        let length = unsafe { GetClassNameW(child, class.as_mut_ptr(), 16) } as usize;
        if !class[..length].iter().copied().eq("Button".encode_utf16())
            || unsafe { GetWindowLongW(child, GWL_STYLE) } & BS_TYPEMASK != BS_OWNERDRAW
        {
            return false;
        }
    }
    let original_theme = state.config.number(0, "vTheme", 1);
    let mut clean_edges = true;
    for mode in 0..3 {
        state.config.put_number(0, "vTheme", mode);
        for id in [SOURCE, TARGET] {
            let child = control(keys, id);
            unsafe {
                let mut bounds = RECT::default();
                GetClientRect(child, &mut bounds);
                let screen = GetDC(child);
                let dc = CreateCompatibleDC(screen);
                let bitmap = CreateCompatibleBitmap(screen, bounds.right + 8, bounds.bottom + 8);
                let old = SelectObject(dc, bitmap);
                let sentinel = widgets::rgb(255, 0, 255);
                let brush = CreateSolidBrush(sentinel);
                let full = RECT {
                    right: bounds.right + 8,
                    bottom: bounds.bottom + 8,
                    ..RECT::default()
                };
                FillRect(dc, &full, brush);
                let item = DRAWITEMSTRUCT {
                    CtlType: ODT_BUTTON,
                    CtlID: id as u32,
                    hwndItem: child,
                    hDC: dc,
                    rcItem: bounds,
                    ..zeroed()
                };
                clean_edges &= draw(state, keys, &item)
                    && GetPixel(dc, bounds.right + 3, bounds.bottom / 2) == sentinel
                    && GetPixel(dc, bounds.right / 2, bounds.bottom + 3) == sentinel;
                SelectObject(dc, old);
                DeleteObject(bitmap);
                DeleteObject(brush);
                DeleteDC(dc);
                ReleaseDC(child, screen);
            }
        }
    }
    state.config.put_number(0, "vTheme", original_theme);
    if !clean_edges {
        return false;
    }
    let mut baseline = RECT::default();
    unsafe {
        GetWindowRect(window, &mut baseline);
    }
    for i in 0..4 {
        select(state, i);
        let mut next = RECT::default();
        unsafe {
            GetWindowRect(window, &mut next);
        }
        if next.right - next.left != baseline.right - baseline.left
            || next.bottom - next.top != baseline.bottom - baseline.top
            || unsafe { GetWindowLongW(state.advanced.pages[i], GWL_STYLE) } as u32 & WS_VISIBLE
                == 0
        {
            return false;
        }
    }
    let original_rules = state.config.rules.clone();
    let original_serialized = state.config.string(1, "Rules");
    set(keys, SOURCE, "Alt+5");
    set(keys, TARGET, "F5");
    save_scope(state, "all".into());
    rules_command(state, 5005, BN_CLICKED);
    let stored = shortcuts::parse_rules(&state.config.string(1, "Rules"));
    let saved = stored
        .iter()
        .any(|r| r.source.label() == "Alt+5" && r.target.label() == "F5");
    state.config.rules = original_rules;
    state.config.put_string(1, "Rules", &original_serialized);
    rules(state);
    if !saved {
        return false;
    }
    select(state, 0);
    true
}
