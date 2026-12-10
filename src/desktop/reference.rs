use super::{appearance, config, ui, wide, widgets, State, APP_STATE};
use jkeyboard::{codec::Encoding, shortcuts::Chord};
use std::{mem::zeroed, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    UI::{
        Controls::{DRAWITEMSTRUCT, ODS_SELECTED},
        HiDpi::GetDpiForWindow,
        Input::KeyboardAndMouse::{GetFocus, ReleaseCapture},
        WindowsAndMessaging::*,
    },
};

const PANEL: usize = 129;
const PAGES: [usize; 3] = [145, 146, 147];
const METHOD: i32 = 1000;
const ENCODING: i32 = 1002;
const THEME: i32 = 5011;
const VIET: i32 = 1008;
const ENGLISH: i32 = 1009;
const SOUND: i32 = 1007;
const HOTKEY: i32 = 1006;
const STATUS: i32 = 8002;
const TOOLBAR: i32 = 8060;
const CTRL: [i32; 4] = [1001, 1003, 1004, 1005];
const INPUT: [[i32; 6]; 2] = [
    [1010, 1013, 1018, 1017, 1019, 1068],
    [1011, 1012, 1026, 1025, 1027, 5010],
];
const MACRO: [[i32; 3]; 2] = [[1020, 1021, 1001], [1019, 1027, 1028]];
const SYSTEM: [[i32; 5]; 2] = [
    [1053, 1050, 1014, 1024, 1015],
    [1052, 1048, 1016, 8414, 1023],
];

const INPUT_FIELDS: [(i32, &str, bool); 12] = [
    (1010, "vUseModernOrthography", false),
    (1013, "vFixRecommendBrowser", true),
    (1018, "vUpperCaseFirstChar", false),
    (1017, "vUseSmartSwitchKey", true),
    (1019, "vRememberCode", true),
    (1068, "vOtherLanguage", true),
    (1011, "vCheckSpelling", true),
    (1012, "vRestoreIfWrongSpelling", true),
    (1026, "vAllowConsonantZFWJ", false),
    (1025, "vTempOffSpelling", false),
    (1027, "vTempOffOpenKey", false),
    (5010, "vPasswordCompatibility", false),
];
const MACRO_FIELDS: [(i32, &str, bool); 6] = [
    (1020, "vUseMacro", true),
    (1021, "vUseMacroInEnglishMode", false),
    (1001, "vAutoCapsMacro", false),
    (1019, "vQuickTelex", false),
    (1027, "vQuickStartConsonant", false),
    (1028, "vQuickEndConsonant", false),
];
const SYSTEM_FIELDS: [(i32, &str, bool); 8] = [
    (1053, "vSupportMetroApp", false),
    (1050, "vCreateDesktopShortcut", false),
    (1014, "vShowOnStartUp", true),
    (1024, "vUseGrayIcon", false),
    (1015, "vRunWithWindows", false),
    (1052, "vFixChromiumBrowser", false),
    (1048, "vRunAsAdmin", false),
    (1016, "vSendKeyStepByStep", true),
];

const fn fields(page: usize) -> &'static [(i32, &'static str, bool)] {
    match page {
        0 => &INPUT_FIELDS,
        1 => &MACRO_FIELDS,
        _ => &SYSTEM_FIELDS,
    }
}

pub(super) fn rect(dialog: HWND, x: i32, y: i32, w: i32, h: i32) -> RECT {
    let mut rect = RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    };
    unsafe {
        MapDialogRect(dialog, &mut rect);
    }
    let zoom = |value: i32| (value * 135 + 50) / 100;
    RECT {
        left: zoom(rect.left),
        top: zoom(rect.top),
        right: zoom(rect.right),
        bottom: zoom(rect.bottom),
    }
}

pub(super) fn move_to(window: HWND, r: RECT) {
    if !window.is_null() {
        unsafe {
            SetWindowPos(
                window,
                null_mut(),
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOREDRAW,
            );
        }
    }
}

pub(super) fn round_frame(window: HWND) {
    let mut bounds = RECT::default();
    unsafe {
        if GetWindowRect(window, &mut bounds) == 0 {
            return;
        }
        let radius = widgets::scale(window, 12);
        let region = CreateRoundRectRgn(
            0,
            0,
            bounds.right - bounds.left + 1,
            bounds.bottom - bounds.top + 1,
            radius,
            radius,
        );
        if !region.is_null() && SetWindowRgn(window, region, 0) == 0 {
            DeleteObject(region);
        }
    }
}

fn main_extent(panel: HWND) -> RECT {
    let edge = |id| {
        let mut rect = RECT::default();
        unsafe {
            GetWindowRect(GetDlgItem(panel, id), &mut rect);
            MapWindowPoints(null_mut(), panel, (&mut rect as *mut RECT).cast(), 2);
        }
        rect
    };
    let margin = widgets::scale(panel, 12);
    RECT {
        right: edge(ENCODING).right + margin,
        bottom: edge(3).bottom + margin,
        ..RECT::default()
    }
}

fn create(
    parent: HWND,
    state: &State,
    class: &str,
    text: &str,
    id: i32,
    r: RECT,
    style: u32,
) -> HWND {
    unsafe {
        let child = CreateWindowExW(
            0,
            wide(class).as_ptr(),
            wide(text).as_ptr(),
            WS_CHILD | WS_VISIBLE | style,
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
            parent,
            id as usize as _,
            state.instance,
            null_mut(),
        );
        SendMessageW(child, WM_SETFONT, state.font as usize, 0);
        child
    }
}

pub(super) fn apply_template_geometry(dialog: HWND, normal: HFONT, heading: HFONT) {
    let mut child = unsafe { GetWindow(dialog, GW_CHILD) };
    while !child.is_null() {
        unsafe {
            let mut r = RECT::default();
            GetWindowRect(child, &mut r);
            MapWindowPoints(null_mut(), dialog, (&mut r as *mut RECT).cast(), 2);
            let zoom = |value: i32| (value * 135 + 50) / 100;
            let left = zoom(r.left);
            let top = zoom(r.top);
            move_to(
                child,
                RECT {
                    left,
                    top,
                    right: left + zoom(r.right - r.left),
                    bottom: top + zoom(r.bottom - r.top),
                },
            );
            SendMessageW(
                child,
                WM_SETFONT,
                if matches!(GetDlgCtrlID(child), 8040 | 8420..=8440) {
                    heading as usize
                } else {
                    normal as usize
                },
                0,
            );
            let mut class = [0u16; 32];
            let len = GetClassNameW(child, class.as_mut_ptr(), 32).max(0) as usize;
            if class[..len].eq_ignore_ascii_case_utf16("Button") {
                appearance::feedback(child, GetAncestor(dialog, GA_ROOT));
            }
            child = GetWindow(child, GW_HWNDNEXT);
        }
    }
}

trait ClassName {
    fn eq_ignore_ascii_case_utf16(&self, text: &str) -> bool;
}
impl ClassName for [u16] {
    fn eq_ignore_ascii_case_utf16(&self, text: &str) -> bool {
        self.len() == text.len()
            && self
                .iter()
                .zip(text.bytes())
                .all(|(&w, c)| u8::try_from(w).is_ok_and(|v| v.eq_ignore_ascii_case(&c)))
    }
}

fn fonts(state: &mut State, panel: HWND) {
    // Match Themes::prepareDialog in the reference: native template font x 135%.
    let mut descriptor: LOGFONTW = unsafe { zeroed() };
    let native = unsafe { SendMessageW(panel, WM_GETFONT, 0, 0) } as HFONT;
    if unsafe {
        GetObjectW(
            native,
            std::mem::size_of::<LOGFONTW>() as i32,
            (&mut descriptor as *mut LOGFONTW).cast(),
        )
    } == 0
    {
        descriptor.lfHeight = -((8 * state.dpi as i32 + 36) / 72);
    }
    descriptor.lfHeight = -((descriptor.lfHeight.abs() * 135 + 50) / 100);
    descriptor.lfWeight = FW_SEMIBOLD as i32;
    descriptor.lfCharSet = DEFAULT_CHARSET;
    descriptor.lfQuality = CLEARTYPE_QUALITY;
    descriptor.lfFaceName.fill(0);
    for (slot, value) in descriptor
        .lfFaceName
        .iter_mut()
        .zip("Segoe UI Semibold".encode_utf16())
    {
        *slot = value;
    }
    unsafe {
        if !state.font.is_null() {
            DeleteObject(state.font);
        }
        if !state.reference_heading.is_null() {
            DeleteObject(state.reference_heading);
        }
        state.font = CreateFontIndirectW(&descriptor);
        descriptor.lfWeight = FW_BOLD as i32;
        state.reference_heading = CreateFontIndirectW(&descriptor);
    }
}

pub(super) fn button_paint(panel: HWND, id: i32) {
    let child = unsafe { GetDlgItem(panel, id) };
    unsafe {
        let before = GetWindowLongW(child, GWL_STYLE);
        SetWindowLongW(child, GWL_STYLE, (before & !0xf) | BS_OWNERDRAW);
    }
}

pub fn layout(state: &mut State) -> bool {
    let mut child = unsafe { GetWindow(state.main, GW_CHILD) };
    while !child.is_null() {
        if unsafe { DestroyWindow(child) } == 0 {
            break;
        }
        child = unsafe { GetWindow(state.main, GW_CHILD) };
    }
    state.reference_panel = null_mut();
    state.reference_pages = [null_mut(); 3];
    let panel = unsafe {
        CreateDialogParamW(
            state.instance,
            PANEL as *const u16,
            state.main,
            Some(dialog),
            0,
        )
    };
    if panel.is_null() {
        return false;
    }
    state.reference_panel = panel;
    fonts(state, panel);
    unsafe {
        SetWindowLongPtrW(
            state.main,
            GWL_STYLE,
            (WS_POPUP | WS_CLIPCHILDREN | WS_SYSMENU | WS_MINIMIZEBOX) as isize,
        );
        SetWindowTextW(state.main, wide("Jkeyboard v0.3.5").as_ptr());
    }
    apply_template_geometry(panel, state.font, state.reference_heading);
    // Semibold labels need more room than the original regular-font layout.
    move_to(
        unsafe { GetDlgItem(panel, ENCODING) },
        rect(panel, 195, 68, 115, 100),
    );
    move_to(
        unsafe { GetDlgItem(panel, 2) },
        rect(panel, 236, 225, 34, 12),
    );
    move_to(
        unsafe { GetDlgItem(panel, 3) },
        rect(panel, 276, 225, 34, 12),
    );
    let extent = main_extent(panel);
    unsafe {
        SetWindowPos(
            state.main,
            null_mut(),
            0,
            0,
            extent.right,
            extent.bottom,
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }
    move_to(panel, extent);
    round_frame(state.main);
    for (index, text) in ["Bộ gõ", "Gõ tắt", "Hệ thống", "Cài đặt nâng cao"]
        .into_iter()
        .enumerate()
    {
        let x = 44 + index as i32 * 52;
        let control = create(
            panel,
            state,
            "BUTTON",
            text,
            TOOLBAR + index as i32,
            rect(panel, x, 16, if index == 3 { 76 } else { 48 }, 32),
            BS_OWNERDRAW as u32 | WS_TABSTOP,
        );
        appearance::feedback(control, state.main);
    }
    for (page, resource) in PAGES.into_iter().enumerate() {
        let viewport = unsafe {
            CreateDialogParamW(
                state.instance,
                resource as *const u16,
                panel,
                Some(dialog),
                0,
            )
        };
        if viewport.is_null() {
            continue;
        }
        state.reference_pages[page] = viewport;
        apply_template_geometry(viewport, state.font, state.reference_heading);
        move_to(viewport, rect(panel, 10, 136, 300, 75));
        let cols: &[&[i32]] = match page {
            0 => &[&INPUT[0], &INPUT[1]],
            1 => &[&MACRO[0], &MACRO[1]],
            2 if super::STORE_BUILD => &[&[1053, 1014, 1024, 1015], &[1052, 1016, 8414, 1023]],
            _ => &[&SYSTEM[0], &SYSTEM[1]],
        };
        for (col, col_controls) in cols.iter().enumerate() {
            for (row, &id) in col_controls.iter().enumerate() {
                let x = if col == 0 { 0 } else { 160 };
                let y = if page == 0 {
                    row as i32 * 25 / 2
                } else {
                    row as i32 * 14
                };
                let action = id == 1023 && page == 2;
                if id == 8414 {
                    create(
                        viewport,
                        state,
                        "STATIC",
                        if ui::elevated() {
                            "Phiên này: Administrator"
                        } else {
                            "Phiên này: Quyền thường"
                        },
                        id,
                        rect(panel, x, 42, 133, 12),
                        0,
                    );
                } else {
                    move_to(
                        unsafe { GetDlgItem(viewport, id) },
                        rect(
                            panel,
                            x,
                            y,
                            if action {
                                84
                            } else if col == 0 {
                                156
                            } else {
                                140
                            },
                            if action { 13 } else { 11 },
                        ),
                    );
                    if action {
                        button_paint(viewport, id);
                    }
                }
            }
        }
        if page == 1 {
            move_to(
                unsafe { GetDlgItem(viewport, 1022) },
                rect(panel, 0, 56, 84, 13),
            );
            button_paint(viewport, 1022);
        }
    }
    for (id, choices) in [
        (METHOD, &["Telex", "VNI", "Simple Telex"][..]),
        (
            ENCODING,
            &[
                "Unicode",
                "TCVN3 (ABC)",
                "VNI Windows",
                "Unicode Tổ hợp",
                "Vietnamese Locale CP 1258",
            ][..],
        ),
        (THEME, appearance::THEMES),
    ] {
        for option in choices {
            unsafe {
                SendDlgItemMessageW(panel, id, CB_ADDSTRING, 0, wide(option).as_ptr() as isize);
            }
        }
    }
    button_paint(panel, 2);
    button_paint(panel, 3);
    unsafe {
        SendDlgItemMessageW(panel, HOTKEY, EM_SETLIMITTEXT_VALUE, 8, 0);
        SendDlgItemMessageW(panel, HOTKEY, EM_SETREADONLY_VALUE, 1, 0);
    }
    tab(state, state.reference_tab);
    sync(state);
    unsafe {
        ShowWindow(panel, SW_SHOW);
    }
    true
}

const EM_SETLIMITTEXT_VALUE: u32 = 0xc5;
const EM_SETREADONLY_VALUE: u32 = 0xcf;

fn set_checked(window: HWND, id: i32, value: bool) {
    unsafe {
        SendDlgItemMessageW(window, id, BM_SETCHECK, usize::from(value), 0);
    }
}

pub fn sync(state: &State) {
    let panel = state.reference_panel;
    if panel.is_null() {
        return;
    }
    for (id, item) in [
        (METHOD, state.config.opts.method as usize),
        (ENCODING, state.config.opts.encoding as usize),
        (THEME, state.config.number(0, "vTheme", 1).min(8) as usize),
    ] {
        unsafe {
            SendDlgItemMessageW(panel, id, CB_SETCURSEL, item, 0);
        }
    }
    set_checked(panel, VIET, state.config.vietnamese);
    set_checked(panel, ENGLISH, !state.config.vietnamese);
    set_checked(panel, SOUND, state.config.flag("InteractionSound"));
    for (bit, id) in CTRL.into_iter().enumerate() {
        set_checked(panel, id, (state.config.hotkey >> (8 + bit)) & 1 != 0);
    }
    let key = config::hotkey_vk(state.config.hotkey);
    let label = if config::has_primary(key) {
        Chord {
            modifiers: 0,
            keys: vec![jkeyboard::shortcuts::Key {
                vk: key as u16,
                numpad_enter: false,
            }],
        }
        .label()
    } else {
        String::new()
    };
    unsafe {
        SetDlgItemTextW(panel, HOTKEY, wide(&label).as_ptr());
    }
    for (i, window) in state.reference_pages.into_iter().enumerate() {
        if window.is_null() {
            continue;
        }
        if super::STORE_BUILD && i == 2 {
            unsafe {
                for id in [1048, 1050] {
                    ShowWindow(GetDlgItem(window, id), SW_HIDE);
                }
            }
        }
        for &(id, name, default) in fields(i) {
            let value = state.config.number(0, name, u32::from(default)) != 0;
            set_checked(
                window,
                id,
                if id == 1016 && i == 2 { !value } else { value },
            );
        }
    }
    let status = ui::status_text(state);
    unsafe {
        SetDlgItemTextW(panel, STATUS, wide(&status).as_ptr());
    }
}

fn tab(state: &mut State, new: usize) {
    state.reference_tab = new.min(2);
    for (i, window) in state.reference_pages.into_iter().enumerate() {
        if !window.is_null() {
            unsafe {
                ShowWindow(
                    window,
                    if i == state.reference_tab {
                        SW_SHOW
                    } else {
                        SW_HIDE
                    },
                );
            }
        }
    }
    for index in 0..4 {
        unsafe {
            InvalidateRect(
                GetDlgItem(state.reference_panel, TOOLBAR + index),
                std::ptr::null(),
                0,
            );
        }
    }
}

fn command(state: &mut State, window: HWND, w: WPARAM) {
    let id = (w & 0xffff) as i32;
    let notification = (w >> 16) as u32;
    if window == state.reference_panel {
        if notification == CBN_SELCHANGE && matches!(id, METHOD | ENCODING | THEME) {
            let value = unsafe { SendDlgItemMessageW(window, id, CB_GETCURSEL, 0, 0) };
            if value < 0 {
                return;
            }
            let name = match id {
                METHOD => "vInputType",
                ENCODING => "vCodeTable",
                _ => "vTheme",
            };
            state.config.put_number(0, name, value as u32);
            state.config.refresh_options();
            if id == ENCODING {
                state.config.entries_for_macros.change_encoding(
                    Encoding::try_from(value as usize).unwrap_or(Encoding::Unicode),
                );
            }
            state.composition.clear();
            if id == THEME {
                appearance::theme_accent(state, value as u32);
                appearance::refresh(state);
            }
            state.queue_save();
        } else if notification == BN_CLICKED {
            match id {
                TOOLBAR..=8062 => tab(state, (id - TOOLBAR) as usize),
                8063 => ui::show_tools(state, ui::Page::Shortcuts),
                VIET | ENGLISH => {
                    if state.config.vietnamese != (id == VIET) {
                        state.toggle();
                    }
                }
                SOUND => {
                    let value = unsafe { SendDlgItemMessageW(window, id, BM_GETCHECK, 0, 0) } == 1;
                    state
                        .config
                        .put_number(2, "UISoundEnabled", u32::from(value));
                    state.queue_save();
                }
                2 => {
                    if !state.smoke {
                        if let Err(problem) = state.config.save() {
                            ui::error(state, &problem.to_string());
                            return;
                        }
                    }
                    ui::hide(state);
                }
                3 => ui::hide(state),
                _ => {
                    if let Some(bit) = CTRL.iter().position(|&item| item == id) {
                        let flag =
                            unsafe { SendDlgItemMessageW(window, id, BM_GETCHECK, 0, 0) } == 1;
                        state.config.hotkey = (state.config.hotkey & !(1 << (8 + bit)))
                            | (u32::from(flag) << (8 + bit));
                        persist_hotkey(state);
                    }
                }
            }
        } else {
            // Focus/dropdown notifications must not reset a pending selection.
            return;
        }
        sync(state);
        return;
    }
    let Some(page) = state
        .reference_pages
        .iter()
        .position(|&item| item == window)
    else {
        return;
    };
    if notification != BN_CLICKED {
        return;
    }
    if page == 1 && id == 1022 {
        ui::show_tools(state, ui::Page::Macros);
        return;
    }
    if page == 2 && id == 1023 {
        ui::restore_defaults(state);
        sync(state);
        return;
    }
    let Some(&(_, name, default)) = fields(page).iter().find(|item| item.0 == id) else {
        return;
    };
    if super::STORE_BUILD && matches!(name, "vRunAsAdmin" | "vCreateDesktopShortcut") {
        return;
    }
    let checked = unsafe { SendDlgItemMessageW(window, id, BM_GETCHECK, 0, 0) } == 1;
    if matches!(name, "vRunWithWindows" | "vRunAsAdmin") {
        let enabled = if name == "vRunWithWindows" {
            checked
        } else {
            state.config.flag("vRunWithWindows")
        };
        let admin = if name == "vRunAsAdmin" {
            checked
        } else {
            state.config.flag("vRunAsAdmin")
        };
        ui::change_startup_options(state, enabled, admin);
        if unsafe { IsWindow(window) } != 0 {
            sync(state);
        }
        return;
    }
    let result = match name {
        "vCreateDesktopShortcut" => config::desktop_shortcut(checked),
        _ => Ok(()),
    };
    if let Err(error) = result {
        set_checked(
            window,
            id,
            state.config.number(0, name, u32::from(default)) != 0,
        );
        ui::error(state, &error.to_string());
        return;
    }
    state.config.put_number(
        0,
        name,
        u32::from(if name == "vSendKeyStepByStep" {
            !checked
        } else {
            checked
        }),
    );
    if name == "vPasswordCompatibility" && !state.smoke {
        super::context::set_enabled(checked);
    }
    state.config.refresh_options();
    state.composition.clear();
    state.queue_save();
}

fn persist_hotkey(state: &mut State) {
    state
        .config
        .put_number(0, "vSwitchKeyStatus", state.config.hotkey);
    state.hotkey();
    state.queue_save();
}

pub fn key_message(state: &mut State, message: &MSG) -> bool {
    if state.reference_panel.is_null()
        || message.message != WM_KEYDOWN
        || message.hwnd != unsafe { GetDlgItem(state.reference_panel, HOTKEY) }
        || unsafe { GetFocus() } != message.hwnd
    {
        return false;
    }
    let key = message.wParam as u32;
    let key = match key {
        8 | 46 => 0xfe,
        0x20 | 0x30..=0x39 | 0x41..=0x5a | 0x70..=0x87 => key,
        _ => return false,
    };
    state.config.hotkey = (state.config.hotkey & 0x00ff_ff00) | key | (key << 24);
    persist_hotkey(state);
    sync(state);
    true
}

unsafe extern "system" fn dialog(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> isize {
    if message == WM_INITDIALOG {
        return 1;
    }
    match message {
        WM_COMMAND => {
            APP_STATE.with(|slot| {
                if let Ok(mut slot) = slot.try_borrow_mut() {
                    if let Some(state) = slot.as_mut() {
                        command(state, window, w);
                    }
                }
            });
            1
        }
        WM_ERASEBKGND | WM_CTLCOLORSTATIC | WM_CTLCOLORBTN | WM_CTLCOLOREDIT
        | WM_CTLCOLORLISTBOX | WM_DRAWITEM => APP_STATE.with(|slot| {
            let Ok(slot) = slot.try_borrow() else {
                return 0;
            };
            let Some(state) = slot.as_ref() else {
                return 0;
            };
            match message {
                WM_ERASEBKGND => paint(state, window, w as _),
                WM_DRAWITEM if l != 0 => {
                    draw(state, window, unsafe { &*(l as *const DRAWITEMSTRUCT) }) as isize
                }
                _ => appearance::control_color(state, message, w as _, l as _),
            }
        }),
        WM_LBUTTONDOWN => {
            APP_STATE.with(|slot| {
                let Ok(slot) = slot.try_borrow() else {
                    return;
                };
                let Some(state) = slot
                    .as_ref()
                    .filter(|state| state.reference_panel == window)
                else {
                    return;
                };
                let x = (l & 0xffff) as i16 as i32;
                let y = ((l >> 16) & 0xffff) as i16 as i32;
                let chrome = (24 * state.dpi as i32 * 135 + 4800) / 9600;
                if y >= chrome {
                    return;
                }
                let root = state.main;
                let u = (state.dpi as i32 * 135) / 96;
                let dot = |x: i32, start: i32| x >= start * u / 100 && x < (start + 12) * u / 100;
                let mut bounds = RECT::default();
                unsafe {
                    GetClientRect(window, &mut bounds);
                }
                if super::STORE_BUILD {
                    if let Some(command) = widgets::windows_caption_hit(bounds.right, y, x, chrome)
                    {
                        if command != 2 {
                            unsafe {
                                PostMessageW(root, WM_CLOSE, 0, 0);
                            }
                        }
                        return;
                    }
                }
                let from_right = bounds.right - x;
                if dot(from_right, 35) || dot(from_right, 20) {
                    unsafe {
                        PostMessageW(root, WM_CLOSE, 0, 0);
                    }
                } else {
                    unsafe {
                        ReleaseCapture();
                        let mut cursor = POINT::default();
                        if GetCursorPos(&mut cursor) != 0 {
                            let position = (u32::from(cursor.x as u16)
                                | (u32::from(cursor.y as u16) << 16))
                                as LPARAM;
                            PostMessageW(root, WM_NCLBUTTONDOWN, HTCAPTION as usize, position);
                        }
                    }
                }
            });
            1
        }
        _ => 0,
    }
}

fn font(dc: HDC, value: HFONT, r: &mut RECT, text: &str, color: u32, align: u32) {
    let text = wide(text);
    unsafe {
        let old = SelectObject(dc, value);
        SetTextColor(dc, color);
        SetBkMode(dc, TRANSPARENT as i32);
        DrawTextW(
            dc,
            text.as_ptr(),
            -1,
            r,
            align | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
        );
        SelectObject(dc, old);
    }
}

fn line(dc: HDC, x: i32, y: i32, end: i32, ink: u32) {
    unsafe {
        let pen = CreatePen(PS_SOLID, 1, ink);
        let old = SelectObject(dc, pen);
        MoveToEx(dc, x, y, null_mut());
        LineTo(dc, end, y);
        SelectObject(dc, old);
        DeleteObject(pen);
    }
}

fn paint(state: &State, window: HWND, dc: HDC) -> isize {
    appearance::paint_surface(state, window, dc);
    if window != state.reference_panel {
        return 1;
    }
    paint_chrome(window, dc, false, widgets::Theme::from_state(state));
    1
}

pub(super) fn paint_chrome(window: HWND, dc: HDC, advanced: bool, theme: widgets::Theme) {
    let mut bounds = RECT::default();
    unsafe {
        GetClientRect(window, &mut bounds);
    }
    let dpi = unsafe { GetDpiForWindow(window) }.max(96) as i32;
    let point = |n: i32| (n * dpi * 135 + 4800) / 9600;
    if super::STORE_BUILD {
        widgets::windows_caption(dc, bounds.right, point(24), theme, false);
    } else {
        for (index, color) in [0x00585fff, 0x002ebdff, 0x0040c828].into_iter().enumerate() {
            let x = bounds.right - point(47 - index as i32 * 15);
            let y = point(8);
            unsafe {
                let paint = CreateSolidBrush(color);
                let old = SelectObject(dc, paint);
                let pen = SelectObject(dc, GetStockObject(NULL_PEN));
                Ellipse(dc, x, y, x + point(9), y + point(9));
                SelectObject(dc, pen);
                SelectObject(dc, old);
                DeleteObject(paint);
            }
        }
    }
    if advanced {
        line(dc, 0, point(24), bounds.right, theme.edge);
    } else {
        for (index, y) in [50, 130, 218].into_iter().enumerate() {
            let pos = rect(window, 0, y, 0, 0).top;
            let inset = if index == 0 { 0 } else { point(12) };
            line(dc, inset, pos, bounds.right - inset, theme.edge);
        }
    }
    let heading = chrome_font(dpi, 9, FW_SEMIBOLD);
    font(
        dc,
        heading,
        &mut RECT {
            left: point(64),
            right: bounds.right - point(64),
            top: 0,
            bottom: point(24),
        },
        if advanced {
            "Jkeyboard v0.3.5 - Cài đặt nâng cao"
        } else {
            "Jkeyboard v0.3.5"
        },
        theme.text,
        DT_CENTER | DT_VCENTER,
    );
    unsafe {
        DeleteObject(heading);
    }
}

pub(super) fn chrome_font(dpi: i32, points: i32, weight: u32) -> HFONT {
    unsafe {
        CreateFontW(
            -((points * dpi * 135 + 3600) / 7200),
            0,
            0,
            0,
            weight as i32,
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
    }
}

fn draw(state: &State, window: HWND, item: &DRAWITEMSTRUCT) -> bool {
    let id = item.CtlID as i32;
    let toolbar = (TOOLBAR..TOOLBAR + 4).contains(&id);
    if !toolbar
        && !(window == state.reference_panel && matches!(id, 2 | 3))
        && !(window != state.reference_panel && matches!(id, 1022 | 1023))
    {
        return false;
    }
    let theme = widgets::Theme::from_state(state);
    let accent = theme.accent;
    let selected = toolbar && (id - TOOLBAR) as usize == state.reference_tab;
    let metal = theme.mode == 0;
    let pressed = item.itemState & ODS_SELECTED != 0;
    let active = window == state.reference_panel && id == 3;
    let mut r = item.rcItem;
    appearance::paint_surface(state, item.hwndItem, item.hDC);
    unsafe {
        if !toolbar {
            widgets::surface(item.hDC, r, theme, active, pressed, false);
        } else if !metal && (selected || pressed) {
            let fill = widgets::mix(theme.card, theme.accent, 24);
            widgets::shape(item.hDC, r, fill, fill, 8);
        }
    }
    let mut text = [0u16; 96];
    let count = unsafe { GetWindowTextW(item.hwndItem, text.as_mut_ptr(), 96) }.max(0) as usize;
    let text = String::from_utf16_lossy(&text[..count]);
    if toolbar {
        toolbar_icon(
            state,
            item.hDC,
            r,
            id - TOOLBAR,
            if selected {
                accent
            } else if appearance::is_dark(theme.mode) {
                0x00beb9b9
            } else {
                0x00747070
            },
        );
        r.top += (r.bottom - r.top) * 3 / 5;
    }
    let toolbar_font = toolbar.then_some(if selected {
        state.reference_heading
    } else {
        state.font
    });
    font(
        item.hDC,
        toolbar_font.unwrap_or(state.font),
        &mut r,
        &text,
        if selected {
            accent
        } else if active {
            0xffffff
        } else {
            theme.text
        },
        DT_CENTER | DT_VCENTER,
    );
    true
}

fn toolbar_icon(state: &State, dc: HDC, r: RECT, icon: i32, color: u32) {
    use windows_sys::Win32::Graphics::GdiPlus::*;
    let scale = state.dpi as f32 * 1.35 / 96.0;
    let x = (r.left + r.right) as f32 / 2.0;
    let y = r.top as f32 + 14.0 * scale;
    let ink = 0xff000000 | ((color & 255) << 16) | (color & 0xff00) | ((color >> 16) & 255);
    unsafe {
        let mut g = null_mut();
        let mut pen = null_mut();
        if GdipCreateFromHDC(dc, &mut g) != 0 {
            return;
        }
        GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
        if GdipCreatePen1(ink, 1.6 * scale, UnitPixel, &mut pen) == 0 {
            GdipSetPenStartCap(pen, LineCapRound);
            GdipSetPenEndCap(pen, LineCapRound);
            GdipSetPenLineJoin(pen, LineJoinRound);
            let line = |a: f32, b: f32, c: f32, d: f32| {
                GdipDrawLine(
                    g,
                    pen,
                    x + a * scale,
                    y + b * scale,
                    x + c * scale,
                    y + d * scale,
                );
            };
            let circle = |a: f32, b: f32, r: f32| {
                GdipDrawEllipse(
                    g,
                    pen,
                    x + (a - r) * scale,
                    y + (b - r) * scale,
                    2.0 * r * scale,
                    2.0 * r * scale,
                );
            };
            if icon == 0 {
                // Rounded keyboard outline and evenly spaced keys.
                for (a, b, angle) in [
                    (-11.0, -7.0, 180.0),
                    (7.0, -7.0, 270.0),
                    (7.0, 3.0, 0.0),
                    (-11.0, 3.0, 90.0),
                ] {
                    GdipDrawArc(
                        g,
                        pen,
                        x + a * scale,
                        y + b * scale,
                        4.0 * scale,
                        4.0 * scale,
                        angle,
                        90.0,
                    );
                }
                line(-9.0, -7.0, 9.0, -7.0);
                line(-9.0, 7.0, 9.0, 7.0);
                line(-11.0, -5.0, -11.0, 5.0);
                line(11.0, -5.0, 11.0, 5.0);
                for row in 0..2 {
                    for col in 0..5 {
                        let a = -7.5 + col as f32 * 3.6;
                        let b = -3.5 + row as f32 * 3.5;
                        line(a, b, a + 0.5, b);
                    }
                }
                line(-5.0, 4.0, 5.0, 4.0);
            } else if icon == 1 {
                // Text expansion: three text lines and a forward arrow.
                line(-10.0, -6.0, 8.0, -6.0);
                line(-10.0, 0.0, 1.0, 0.0);
                line(-10.0, 6.0, -2.0, 6.0);
                line(3.0, 5.0, 11.0, 5.0);
                line(7.0, 1.0, 11.0, 5.0);
                line(7.0, 9.0, 11.0, 5.0);
            } else if icon == 2 {
                let points: [PointF; 48] = std::array::from_fn(|i| {
                    let angle = i as f32 * std::f32::consts::TAU / 48.0;
                    let radius = if matches!(i % 6, 1..=3) { 10.0 } else { 8.0 };
                    PointF {
                        X: x + angle.cos() * radius * scale,
                        Y: y + angle.sin() * radius * scale,
                    }
                });
                GdipDrawPolygon(g, pen, points.as_ptr(), 48);
                circle(0.0, 0.0, 3.2);
            } else {
                // Adjustment sliders are distinct from the System gear.
                for (a, b) in [(-8.0, -3.0), (0.0, 4.0), (8.0, -1.0)] {
                    line(a, -9.0, a, b - 2.5);
                    line(a, b + 2.5, a, 9.0);
                    circle(a, b, 2.5);
                }
            }
            GdipDeletePen(pen);
        }
        GdipDeleteGraphics(g);
    }
}

pub(super) fn validate_fonts(state: &State, window: HWND) -> bool {
    struct Audit {
        height: i32,
        valid: bool,
    }
    unsafe extern "system" fn visit(child: HWND, data: LPARAM) -> windows_sys::core::BOOL {
        let audit = unsafe { &mut *(data as *mut Audit) };
        let mut class = [0u16; 32];
        let length = unsafe { GetClassNameW(child, class.as_mut_ptr(), 32) }.max(0) as usize;
        let kind = String::from_utf16_lossy(&class[..length]).to_ascii_lowercase();
        if !matches!(
            kind.as_str(),
            "button" | "static" | "edit" | "combobox" | "syslistview32" | "sysheader32"
        ) {
            return 1;
        }
        let font = unsafe { SendMessageW(child, WM_GETFONT, 0, 0) } as HFONT;
        if font.is_null() {
            return 1;
        }
        let mut descriptor: LOGFONTW = unsafe { zeroed() };
        if unsafe {
            GetObjectW(
                font,
                std::mem::size_of::<LOGFONTW>() as i32,
                (&mut descriptor as *mut LOGFONTW).cast(),
            )
        } == 0
        {
            audit.valid = false;
            return 1;
        }
        let length = descriptor
            .lfFaceName
            .iter()
            .position(|&n| n == 0)
            .unwrap_or(32);
        let valid = descriptor.lfHeight == audit.height
            && String::from_utf16_lossy(&descriptor.lfFaceName[..length]) == "Segoe UI Semibold"
            && matches!(descriptor.lfWeight as u32, FW_SEMIBOLD | FW_BOLD);
        audit.valid &= valid;
        if !valid {
            let message = format!(
                "id={} class={} face={} height={} expected={} weight={}\n",
                unsafe { GetDlgCtrlID(child) },
                kind,
                String::from_utf16_lossy(&descriptor.lfFaceName[..length]),
                descriptor.lfHeight,
                audit.height,
                descriptor.lfWeight
            );
            if let Some(directory) = std::env::var_os("JKEYBOARD_UI_CAPTURE_DIR") {
                use std::io::Write;
                if let Ok(mut file) = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(std::path::PathBuf::from(directory).join("font-audit.txt"))
                {
                    let _ = file.write_all(message.as_bytes());
                }
            }
        }

        1
    }
    let mut descriptor: LOGFONTW = unsafe { zeroed() };
    unsafe {
        GetObjectW(
            state.font,
            std::mem::size_of::<LOGFONTW>() as i32,
            (&mut descriptor as *mut LOGFONTW).cast(),
        );
    }
    let mut audit = Audit {
        height: descriptor.lfHeight,
        valid: descriptor.lfHeight < 0,
    };
    unsafe {
        EnumChildWindows(window, Some(visit), (&mut audit as *mut Audit) as LPARAM);
    }
    audit.valid
}

pub fn validate(state: &mut State) -> bool {
    let panel = state.reference_panel;
    if panel.is_null() {
        return false;
    }
    if !validate_fonts(state, panel) {
        return false;
    }
    for (index, width) in [48, 48, 48, 76].into_iter().enumerate() {
        let child = unsafe { GetDlgItem(panel, TOOLBAR + index as i32) };
        let mut actual = RECT::default();
        unsafe {
            GetWindowRect(child, &mut actual);
        }
        let expected = rect(panel, 44 + index as i32 * 52, 16, width, 32);
        if actual.right - actual.left != expected.right - expected.left
            || actual.bottom - actual.top != expected.bottom - expected.top
        {
            return false;
        }
    }

    for id in [
        METHOD,
        ENCODING,
        THEME,
        HOTKEY,
        VIET,
        ENGLISH,
        STATUS,
        TOOLBAR,
        TOOLBAR + 3,
    ] {
        if unsafe { GetDlgItem(panel, id) }.is_null() {
            return false;
        }
    }
    for (page, window) in state.reference_pages.into_iter().enumerate() {
        if window.is_null()
            || fields(page)
                .iter()
                .any(|item| unsafe { GetDlgItem(window, item.0) }.is_null())
        {
            return false;
        }
    }
    for (id, caption) in [
        (8040, "ĐIỀU KHIỂN"),
        (VIET, "Tiếng Việt"),
        (SOUND, "Bật tiếng"),
        (2, "Lưu"),
        (3, "Thoát"),
    ] {
        let mut buffer = [0u16; 64];
        let size = unsafe { GetDlgItemTextW(panel, id, buffer.as_mut_ptr(), 64) } as usize;
        if !buffer[..size].iter().copied().eq(caption.encode_utf16()) {
            return false;
        }
    }
    let scale = main_extent(panel);
    let mut actual = RECT::default();
    unsafe {
        GetClientRect(panel, &mut actual);
    }
    if actual.right != scale.right || actual.bottom != scale.bottom {
        return false;
    }
    let previous_method = state.config.opts.method;
    unsafe {
        SendDlgItemMessageW(panel, METHOD, CB_SETCURSEL, 1, 0);
    }
    command(
        state,
        panel,
        METHOD as usize | ((CBN_SELCHANGE as usize) << 16),
    );
    if state.config.opts.method != jkeyboard::typing::Method::Vni {
        return false;
    }
    state
        .config
        .put_number(0, "vInputType", previous_method as u32);
    state.config.refresh_options();
    sync(state);
    // A dropdown sends focus/close notifications before committing its selection.
    let previous_theme = state.config.number(0, "vTheme", 1);
    for theme in 0..appearance::THEMES.len() {
        unsafe {
            SendDlgItemMessageW(panel, THEME, CB_SETCURSEL, theme, 0);
        }
        for notification in [CBN_SELENDOK, CBN_CLOSEUP, CBN_SELCHANGE] {
            command(
                state,
                panel,
                THEME as usize | ((notification as usize) << 16),
            );
        }
        if state.config.number(0, "vTheme", 1) != theme as u32
            || widgets::Theme::from_state(state).mode != theme as u32
        {
            return false;
        }
    }
    state.config.put_number(0, "vTheme", previous_theme);
    appearance::refresh(state);
    sync(state);
    let old = state.reference_tab;
    for page in 0..3 {
        tab(state, page);
        if state
            .reference_pages
            .into_iter()
            .enumerate()
            .any(|(index, window)| {
                let visible = unsafe { GetWindowLongW(window, GWL_STYLE) } as u32 & WS_VISIBLE != 0;
                visible != (index == page)
            })
        {
            return false;
        }
    }
    tab(state, old);
    true
}

pub(super) fn capture_tab(state: &mut State, index: usize) {
    tab(state, index);
}
