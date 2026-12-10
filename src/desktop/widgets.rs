use super::{appearance::PALETTE, canvas, reference, State};
use std::{
    mem::{size_of, zeroed},
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::SystemServices::{
        SS_CENTER, SS_CENTERIMAGE, SS_LEFT, SS_LEFTNOWORDWRAP, SS_RIGHT, SS_SIMPLE, SS_TYPEMASK,
    },
    UI::{
        Controls::*,
        HiDpi::GetDpiForWindow,
        Input::KeyboardAndMouse::{GetFocus, IsWindowEnabled},
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

pub(super) const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

const WHITE: u32 = rgb(255, 255, 255);
const DISABLED: u32 = rgb(138, 147, 165);
const CLASS_DIALOG: usize = 1;
const CLASS_MAIN: usize = 2;
const CLASS_ADVANCED: usize = 3;
const CLASS_STATIC: usize = 4;
const CLASS_BUTTON: usize = 5;
const CLASS_COMBO: usize = 6;
const CLASS_HEADER: usize = 7;
const CLASS_TRACK: usize = 8;
const CLASS_EDIT: usize = 9;
const CLASS_KEYFIELD: usize = 10;

#[derive(Clone, Copy)]
pub(super) struct Theme {
    pub mode: u32,
    accent_index: usize,
    pub card: u32,
    pub text: u32,
    pub edge: u32,
    pub accent: u32,
}

impl Theme {
    pub(super) fn new(mode: u32, accent_index: usize) -> Self {
        let (_, _, card, text, edge, _preset) = super::appearance::colors(mode);
        let (r, g, b) = PALETTE[accent_index];
        Self {
            mode,
            accent_index,
            card,
            text,
            edge,
            accent: rgb(r, g, b),
        }
    }

    pub fn from_state(state: &State) -> Self {
        Self::new(
            state.config.number(0, "vTheme", 1).min(8),
            (state.config.number(2, "Accent", 0) as usize).min(PALETTE.len() - 1),
        )
    }
}

pub(super) fn install(
    window: HWND,
    is_class: impl Fn(&str) -> bool,
    chrome: Option<bool>,
    theme: Theme,
) {
    let style = unsafe { GetWindowLongW(window, GWL_STYLE) };
    let kind = if let Some(advanced) = chrome {
        if advanced {
            CLASS_ADVANCED
        } else {
            CLASS_MAIN
        }
    } else if is_class("#32770") || is_class("jkeyboard.keypicker") {
        CLASS_DIALOG
    } else if is_class("static")
        && matches!(
            style as u32 & SS_TYPEMASK,
            SS_LEFT | SS_CENTER | SS_RIGHT | SS_SIMPLE | SS_LEFTNOWORDWRAP
        )
    {
        CLASS_STATIC
    } else if is_class("button")
        && style & BS_TYPEMASK == BS_OWNERDRAW
        && matches!(unsafe { GetDlgCtrlID(window) }, 5003 | 5004)
    {
        CLASS_KEYFIELD
    } else if is_class("button") && style & BS_TYPEMASK != BS_OWNERDRAW {
        CLASS_BUTTON
    } else if is_class("combobox") && style & 3 == CBS_DROPDOWNLIST {
        CLASS_COMBO
    } else if is_class("edit") {
        CLASS_EDIT
    } else if is_class("sysheader32") {
        CLASS_HEADER
    } else if is_class("msctls_trackbar32") {
        CLASS_TRACK
    } else {
        return;
    };
    let data = (kind << 10) | (theme.accent_index << 4) | theme.mode as usize;
    unsafe {
        if matches!(kind, CLASS_DIALOG | CLASS_MAIN | CLASS_ADVANCED) {
            SetWindowLongW(window, GWL_STYLE, style | WS_CLIPCHILDREN as i32);
        }
        SetWindowSubclass(window, Some(widget), 41, data);
        if kind == CLASS_EDIT {
            round_edit(window);
        }
        if kind == CLASS_DIALOG {
            prepare_dialog(window);
        }
        if matches!(kind, CLASS_DIALOG | CLASS_MAIN | CLASS_ADVANCED) {
            super::shadow::install(window);
        }
    }
}

pub(super) fn mix(a: u32, b: u32, weight: u32) -> u32 {
    let blend = |shift: u32| {
        ((((a >> shift) & 255u32) * (255 - weight) + ((b >> shift) & 255u32) * weight) / 255u32)
            << shift
    };
    blend(0) | blend(8) | blend(16)
}

pub(super) fn scale(window: HWND, n: i32) -> i32 {
    let dpi = unsafe { GetDpiForWindow(window) }.max(96) as i32;
    (n * dpi * 135 + 4800) / 9600
}

pub(super) unsafe fn shape(dc: HDC, r: RECT, fill: u32, edge: u32, radius: i32) {
    let brush = CreateSolidBrush(fill);
    let pen = CreatePen(PS_SOLID, 1, edge);
    let old_brush = SelectObject(dc, brush);
    let old_pen = SelectObject(dc, pen);
    if radius == 0 {
        Ellipse(dc, r.left, r.top, r.right, r.bottom);
    } else {
        RoundRect(dc, r.left, r.top, r.right, r.bottom, radius, radius);
    }
    SelectObject(dc, old_pen);
    SelectObject(dc, old_brush);
    DeleteObject(pen);
    DeleteObject(brush);
}

pub(super) unsafe fn surface(
    dc: HDC,
    r: RECT,
    theme: Theme,
    active: bool,
    pressed: bool,
    hovered: bool,
) {
    let (top, mut bottom) = match (active, theme.mode) {
        (true, _) => (mix(theme.accent, WHITE, 32), mix(theme.accent, 0, 12)),
        (false, 0) => (rgb(251, 252, 253), rgb(211, 216, 223)),
        (false, 2..=8) => (theme.card, theme.card),
        _ => (WHITE, rgb(249, 248, 247)),
    };
    if pressed {
        bottom = mix(bottom, theme.edge, 80);
    } else if hovered && !active {
        bottom = mix(bottom, theme.accent, 12);
    }
    let edge = if active { theme.accent } else { theme.edge };
    let region = CreateRoundRectRgn(r.left, r.top, r.right, r.bottom, 7, 7);
    if region.is_null() {
        return;
    }
    let saved = SaveDC(dc);
    ExtSelectClipRgn(dc, region, RGN_AND);
    let vertex = |x, y, color: u32| TRIVERTEX {
        x,
        y,
        Red: ((color & 255) << 8) as u16,
        Green: (color & 0xff00) as u16,
        Blue: ((color >> 8) & 0xff00) as u16,
        Alpha: 0,
    };
    let points = [
        vertex(r.left, r.top, top),
        vertex(r.right, r.bottom, bottom),
    ];
    let mesh = GRADIENT_RECT {
        UpperLeft: 0,
        LowerRight: 1,
    };
    GradientFill(
        dc,
        points.as_ptr(),
        2,
        (&mesh as *const GRADIENT_RECT).cast(),
        1,
        GRADIENT_FILL_RECT_V,
    );
    RestoreDC(dc, saved);
    let border = CreateSolidBrush(edge);
    FrameRgn(dc, region, border, 1, 1);
    DeleteObject(border);
    DeleteObject(region);
}

pub(super) unsafe fn stroke(dc: HDC, points: &[POINT], color: u32, width: i32) {
    let pen = CreatePen(PS_SOLID, width, color);
    let old = SelectObject(dc, pen);
    Polyline(dc, points.as_ptr(), points.len() as i32);
    SelectObject(dc, old);
    DeleteObject(pen);
}

unsafe fn font_and_color(window: HWND, dc: HDC, text: u32) {
    let font = SendMessageW(window, WM_GETFONT, 0, 0) as HFONT;
    if !font.is_null() {
        SelectObject(dc, font);
    }
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(
        dc,
        if IsWindowEnabled(window) != 0 {
            text
        } else {
            DISABLED
        },
    );
}

fn is_edit(window: HWND) -> bool {
    let mut name = [0u16; 8];
    (unsafe { GetClassNameW(window, name.as_mut_ptr(), name.len() as i32) == 4 })
        && name[..4].iter().map(|c| *c | 32).eq("edit".encode_utf16())
}

unsafe fn button(window: HWND, dc: HDC, mut r: RECT, theme: Theme, style: i32, text: &[u16]) {
    let kind = style & BS_TYPEMASK;
    let check = matches!(
        kind,
        BS_CHECKBOX
            | BS_AUTOCHECKBOX
            | BS_3STATE
            | BS_AUTO3STATE
            | BS_RADIOBUTTON
            | BS_AUTORADIOBUTTON
    );
    let state = SendMessageW(window, BM_GETSTATE, 0, 0) as u32;
    let pressed = state & BST_PUSHED != 0;
    let active = check && SendMessageW(window, BM_GETCHECK, 0, 0) != BST_UNCHECKED as isize;
    let hot = state & BST_HOT != 0;
    if check && style & BS_PUSHLIKE == 0 {
        let size = scale(window, 12).min(r.bottom - 2);
        let y = (r.bottom - size) / 2;
        let mark = RECT {
            left: 1,
            top: y,
            right: size,
            bottom: y + size - 1,
        };
        let radio = matches!(kind, BS_RADIOBUTTON | BS_AUTORADIOBUTTON);
        let fill = if active { theme.accent } else { theme.card };
        let fill = if pressed { mix(fill, 0, 25) } else { fill };
        shape(
            dc,
            mark,
            fill,
            if active || hot {
                theme.accent
            } else {
                theme.edge
            },
            if radio { 0 } else { 5 },
        );
        if active {
            if radio {
                let d = (size / 3).max(2);
                let left = (size - d) / 2;
                let top = y + left;
                shape(
                    dc,
                    RECT {
                        left,
                        top,
                        right: left + d,
                        bottom: top + d,
                    },
                    WHITE,
                    WHITE,
                    0,
                );
            } else {
                stroke(
                    dc,
                    &[
                        POINT {
                            x: size / 4,
                            y: y + size / 2,
                        },
                        POINT {
                            x: size * 43 / 100,
                            y: y + size * 72 / 100,
                        },
                        POINT {
                            x: size * 79 / 100,
                            y: y + size / 4,
                        },
                    ],
                    WHITE,
                    2,
                );
            }
        }
        r.left = size + 7;
    } else if kind == BS_GROUPBOX {
        let mut label = r;
        label.left += scale(window, 10);
        DrawTextW(dc, text.as_ptr(), -1, &mut label, DT_LEFT | DT_SINGLELINE);
        return;
    } else {
        surface(dc, r, theme, active, pressed, hot);
        if active {
            SetTextColor(dc, WHITE);
        }
    }
    let alignment = if check && style & BS_PUSHLIKE == 0 {
        DT_LEFT
    } else {
        DT_CENTER
    };
    DrawTextW(
        dc,
        text.as_ptr(),
        -1,
        &mut r,
        alignment | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    );
    if GetFocus() == window
        && SendMessageW(window, WM_QUERYUISTATE, 0, 0) & UISF_HIDEFOCUS as isize == 0
    {
        InflateRect(&mut r, -2, -2);
        DrawFocusRect(dc, &r);
    }
}

unsafe fn combo(window: HWND, dc: HDC, r: RECT, theme: Theme) {
    surface(
        dc,
        r,
        theme,
        false,
        SendMessageW(window, CB_GETDROPPEDSTATE, 0, 0) != 0,
        false,
    );
    let selection = SendMessageW(window, CB_GETCURSEL, 0, 0);
    if selection >= 0 {
        let len = SendMessageW(window, CB_GETLBTEXTLEN, selection as usize, 0);
        if len >= 0 {
            let mut text = vec![0u16; len as usize + 1];
            SendMessageW(
                window,
                CB_GETLBTEXT,
                selection as usize,
                text.as_mut_ptr() as isize,
            );
            let mut label = RECT {
                left: 9,
                right: r.right - scale(window, 18),
                ..r
            };
            DrawTextW(
                dc,
                text.as_ptr(),
                -1,
                &mut label,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
            );
        }
    }
    let arrow = RECT {
        left: r.right - scale(window, 15),
        top: scale(window, 2),
        right: r.right - scale(window, 2),
        bottom: r.bottom - scale(window, 2),
    };
    let color = if IsWindowEnabled(window) != 0 {
        theme.accent
    } else {
        theme.edge
    };
    shape(dc, arrow, color, color, scale(window, 4));
    let x = (arrow.left + arrow.right) / 2;
    let y = (arrow.top + arrow.bottom) / 2;
    let d = scale(window, 3);
    for direction in [-1, 1] {
        stroke(
            dc,
            &[
                POINT {
                    x: x - d,
                    y: y + direction * scale(window, 2),
                },
                POINT {
                    x,
                    y: y + direction * scale(window, 5),
                },
                POINT {
                    x: x + d,
                    y: y + direction * scale(window, 2),
                },
            ],
            WHITE,
            1,
        );
    }
}

unsafe fn header(window: HWND, dc: HDC, r: RECT, theme: Theme) {
    let emphasized = matches!(GetDlgCtrlID(GetParent(window)), 5002 | 8100 | 8301);
    let background = if emphasized {
        mix(
            theme.card,
            theme.accent,
            if super::appearance::is_dark(theme.mode) {
                29
            } else {
                14
            },
        )
    } else {
        theme.card
    };
    let brush = CreateSolidBrush(background);
    FillRect(dc, &r, brush);
    DeleteObject(brush);
    let edge = mix(theme.edge, theme.text, 34);
    let font = SendMessageW(window, WM_GETFONT, 0, 0) as HFONT;
    let mut lf: LOGFONTW = zeroed();
    let bold = if emphasized
        && GetObjectW(
            font,
            size_of::<LOGFONTW>() as i32,
            (&mut lf as *mut LOGFONTW).cast(),
        ) != 0
    {
        lf.lfWeight = FW_BOLD as i32;
        CreateFontIndirectW(&lf)
    } else {
        null_mut()
    };
    let old = if !bold.is_null() {
        SelectObject(dc, bold)
    } else {
        null_mut()
    };
    for i in 0..SendMessageW(window, HDM_GETITEMCOUNT, 0, 0).max(0) as usize {
        let mut cell = RECT::default();
        let mut text = [0u16; 256];
        let mut item = HDITEMW {
            mask: HDI_TEXT,
            pszText: text.as_mut_ptr(),
            cchTextMax: text.len() as i32,
            ..zeroed()
        };
        if SendMessageW(
            window,
            HDM_GETITEMRECT,
            i,
            (&mut cell as *mut RECT) as isize,
        ) == 0
            || SendMessageW(
                window,
                HDM_GETITEMW,
                i,
                (&mut item as *mut HDITEMW) as isize,
            ) == 0
        {
            continue;
        }
        if emphasized {
            stroke(
                dc,
                &[
                    POINT {
                        x: cell.right - 1,
                        y: 0,
                    },
                    POINT {
                        x: cell.right - 1,
                        y: r.bottom,
                    },
                ],
                edge,
                1,
            );
        }
        cell.left += scale(window, 5);
        cell.right -= scale(window, 3);
        DrawTextW(
            dc,
            text.as_ptr(),
            -1,
            &mut cell,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );
    }
    if emphasized {
        stroke(
            dc,
            &[
                POINT {
                    x: 0,
                    y: r.bottom - 1,
                },
                POINT {
                    x: r.right,
                    y: r.bottom - 1,
                },
            ],
            edge,
            1,
        );
    }
    if !bold.is_null() {
        SelectObject(dc, old);
        DeleteObject(bold);
    }
}

// Keep native edit text, caret, selection, IME and accessibility. Only the
// nonclient frame is painted; clipping excludes the complete text viewport.
unsafe fn round_edit(window: HWND) {
    let mut r = RECT::default();
    GetWindowRect(window, &mut r);
    let radius = scale(window, 6);
    let region = CreateRoundRectRgn(
        0,
        0,
        r.right - r.left + 1,
        r.bottom - r.top + 1,
        radius,
        radius,
    );
    if !region.is_null() && SetWindowRgn(window, region, 1) == 0 {
        DeleteObject(region);
    }
}
unsafe fn edit_frame(window: HWND, theme: Theme) {
    let dc = GetWindowDC(window);
    if dc.is_null() {
        return;
    }
    let saved = SaveDC(dc);
    let mut outer = RECT::default();
    GetWindowRect(window, &mut outer);
    let mut client = RECT::default();
    GetClientRect(window, &mut client);
    let mut origin = POINT::default();
    ClientToScreen(window, &mut origin);
    let dx = origin.x - outer.left;
    let dy = origin.y - outer.top;
    ExcludeClipRect(dc, dx, dy, dx + client.right, dy + client.bottom);
    let r = RECT {
        left: 0,
        top: 0,
        right: outer.right - outer.left,
        bottom: outer.bottom - outer.top,
    };
    shape(
        dc,
        r,
        theme.card,
        if GetFocus() == window {
            theme.accent
        } else {
            theme.edge
        },
        scale(window, 6),
    );
    RestoreDC(dc, saved);
    ReleaseDC(window, dc);
}
unsafe fn edit_message(
    window: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    theme: Theme,
) -> LRESULT {
    if msg == WM_NCPAINT {
        edit_frame(window, theme);
        return 0;
    }
    if msg == WM_NCDESTROY {
        RemoveWindowSubclass(window, Some(widget), id);
    }
    let result = DefSubclassProc(window, msg, w, l);
    if msg == WM_SIZE {
        round_edit(window);
    }
    if matches!(
        msg,
        WM_SETFOCUS | WM_KILLFOCUS | WM_ENABLE | WM_THEMECHANGED | WM_PRINT
    ) {
        edit_frame(window, theme);
    }
    result
}

unsafe fn prepare_dialog(window: HWND) {
    let style = GetWindowLongW(window, GWL_STYLE) as u32;
    if style & WS_CAPTION == 0 {
        return;
    }
    let mut outer = RECT::default();
    GetWindowRect(window, &mut outer);
    let mut origin = POINT::default();
    ClientToScreen(window, &mut origin);
    let dx = origin.x - outer.left;
    let dy = origin.y - outer.top;
    let mut children = Vec::new();
    let mut child = GetWindow(window, GW_CHILD);
    while !child.is_null() {
        let mut r = RECT::default();
        GetWindowRect(child, &mut r);
        children.push((child, r.left - outer.left, r.top - outer.top));
        child = GetWindow(child, GW_HWNDNEXT);
    }
    SetPropW(
        window,
        super::wide("Jkeyboard.CaptionHeight").as_ptr(),
        dy.max(scale(window, 24)) as usize as HANDLE,
    );
    SetWindowLongW(
        window,
        GWL_STYLE,
        (style & !(WS_CAPTION | WS_THICKFRAME | WS_SYSMENU)) as i32,
    );
    let ex = GetWindowLongW(window, GWL_EXSTYLE) as u32;
    SetWindowLongW(
        window,
        GWL_EXSTYLE,
        (ex & !(WS_EX_DLGMODALFRAME | WS_EX_WINDOWEDGE | WS_EX_CLIENTEDGE)) as i32,
    );
    SetWindowPos(
        window,
        null_mut(),
        outer.left,
        outer.top,
        outer.right - outer.left,
        outer.bottom - outer.top,
        SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
    );
    for (child, x, y) in children {
        SetWindowPos(
            child,
            null_mut(),
            x,
            y,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
    let region = CreateRoundRectRgn(
        0,
        0,
        outer.right - outer.left + 1,
        outer.bottom - outer.top + 1,
        scale(window, 10),
        scale(window, 10),
    );
    if !region.is_null() && SetWindowRgn(window, region, 1) == 0 {
        DeleteObject(region);
    }
    let _ = dx;
}
unsafe fn caption_height(window: HWND) -> i32 {
    GetPropW(window, super::wide("Jkeyboard.CaptionHeight").as_ptr()) as usize as i32
}

unsafe fn dialog_caption(window: HWND, theme: Theme, target: HDC) {
    if caption_height(window) == 0 {
        return;
    }
    let mut r = RECT::default();
    GetWindowRect(window, &mut r);
    let mut client = POINT::default();
    ClientToScreen(window, &mut client);
    let height = caption_height(window);
    let width = r.right - r.left;
    if height <= 0 {
        return;
    }
    let dc = if target.is_null() {
        GetWindowDC(window)
    } else {
        target
    };
    if dc.is_null() {
        return;
    }
    let saved = SaveDC(dc);
    IntersectClipRect(dc, 0, 0, width, height);
    let brush = CreateSolidBrush(theme.card);
    FillRect(
        dc,
        &RECT {
            left: 0,
            top: 0,
            right: width,
            bottom: height,
        },
        brush,
    );
    DeleteObject(brush);
    let font =
        super::reference::chrome_font(GetDpiForWindow(window).max(96) as i32, 9, FW_SEMIBOLD);
    SelectObject(dc, font);
    SetTextColor(dc, theme.text);
    SetBkMode(dc, TRANSPARENT as i32);
    let mut text = vec![0u16; GetWindowTextLengthW(window).max(0) as usize + 1];
    GetWindowTextW(window, text.as_mut_ptr(), text.len() as i32);
    let mut label = RECT {
        left: scale(window, 12),
        top: 0,
        right: width - scale(window, 64),
        bottom: height,
    };
    DrawTextW(
        dc,
        text.as_ptr(),
        -1,
        &mut label,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
    );
    if super::STORE_BUILD {
        windows_caption(dc, width, height, theme, true);
    } else {
        for (i, color) in [rgb(255, 95, 87), rgb(255, 189, 46), rgb(40, 200, 64)]
            .into_iter()
            .enumerate()
        {
            let size = scale(window, 9);
            let x = width - scale(window, 47 - i as i32 * 15);
            let y = (height - size) / 2;
            shape(
                dc,
                RECT {
                    left: x,
                    top: y,
                    right: x + size,
                    bottom: y + size,
                },
                if i == 0 {
                    color
                } else {
                    mix(color, theme.card, 150)
                },
                if i == 0 {
                    color
                } else {
                    mix(color, theme.card, 150)
                },
                0,
            );
        }
    }
    RestoreDC(dc, saved);
    DeleteObject(font);
    if target.is_null() {
        ReleaseDC(window, dc);
    }
}
unsafe fn caption_hit(window: HWND, l: LPARAM) -> Option<i32> {
    let x = (l & 0xffff) as i16 as i32;
    let y = ((l >> 16) & 0xffff) as i16 as i32;
    let mut r = RECT::default();
    GetWindowRect(window, &mut r);
    let mut client = POINT::default();
    ClientToScreen(window, &mut client);
    if y < r.top || y >= r.top + caption_height(window) {
        return None;
    }
    if super::STORE_BUILD {
        return windows_caption_hit(
            r.right - r.left,
            y - r.top,
            x - r.left,
            caption_height(window),
        );
    }
    for i in 0..3 {
        let left = r.right - scale(window, 47 - i * 15);
        if x >= left && x < left + scale(window, 12) {
            return Some(i);
        }
    }
    None
}

// These picker fields must paint even when a modal settings callback borrows APP_STATE.
pub(super) unsafe fn key_field(window: HWND, dc: HDC, mut r: RECT, theme: Theme) {
    let saved = SaveDC(dc);
    canvas::paint_mode(theme.mode, window, dc);
    InflateRect(&mut r, -1, -1);
    let focused = GetFocus() == window;
    let pressed = SendMessageW(window, BM_GETSTATE, 0, 0) & BST_PUSHED as isize != 0;
    shape(
        dc,
        r,
        theme.card,
        if focused || pressed {
            theme.accent
        } else {
            theme.edge
        },
        scale(window, 5),
    );
    let mut value = vec![0u16; GetWindowTextLengthW(window).max(0) as usize + 1];
    let count = GetWindowTextW(window, value.as_mut_ptr(), value.len() as i32).max(0) as usize;
    let raw = String::from_utf16_lossy(&value[..count]);
    let label = if raw.is_empty() {
        "Chọn phím…".into()
    } else {
        jkeyboard::shortcuts::Chord::parse(&raw).map_or(raw.clone(), |chord| chord.display_label())
    };
    font_and_color(
        window,
        dc,
        if raw.is_empty() {
            mix(theme.text, theme.card, 85)
        } else {
            theme.text
        },
    );
    r.left += scale(window, 8);
    r.right -= scale(window, 8);
    DrawTextW(
        dc,
        super::wide(&label).as_ptr(),
        -1,
        &mut r,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
    );
    RestoreDC(dc, saved);
}

unsafe fn render(window: HWND, dc: HDC, mut r: RECT, kind: usize, theme: Theme) {
    if kind != CLASS_HEADER {
        canvas::paint_mode(theme.mode, window, dc);
    }
    match kind {
        CLASS_DIALOG => dialog_caption(window, theme, dc),
        CLASS_MAIN | CLASS_ADVANCED => {
            reference::paint_chrome(window, dc, kind == CLASS_ADVANCED, theme)
        }
        CLASS_KEYFIELD => key_field(window, dc, r, theme),
        CLASS_STATIC | CLASS_BUTTON => {
            let mut text = vec![0u16; GetWindowTextLengthW(window).max(0) as usize + 1];
            GetWindowTextW(window, text.as_mut_ptr(), text.len() as i32);
            let style = GetWindowLongW(window, GWL_STYLE);
            font_and_color(window, dc, theme.text);
            if kind == CLASS_BUTTON {
                button(window, dc, r, theme, style, &text);
            } else {
                let flags = if style as u32 & SS_CENTERIMAGE != 0 {
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE
                } else {
                    match style as u32 & SS_TYPEMASK {
                        SS_CENTER => DT_CENTER | DT_WORDBREAK,
                        SS_RIGHT => DT_RIGHT | DT_WORDBREAK,
                        SS_SIMPLE | SS_LEFTNOWORDWRAP => DT_LEFT | DT_SINGLELINE,
                        _ => DT_LEFT | DT_WORDBREAK,
                    }
                };
                DrawTextW(dc, text.as_ptr(), -1, &mut r, flags | DT_NOPREFIX);
            }
        }
        CLASS_COMBO => {
            font_and_color(window, dc, theme.text);
            combo(window, dc, r, theme);
        }
        CLASS_HEADER => {
            font_and_color(window, dc, theme.text);
            header(window, dc, r, theme);
        }
        CLASS_TRACK => {
            let mut rail = RECT::default();
            let mut thumb = RECT::default();
            SendMessageW(
                window,
                TBM_GETCHANNELRECT,
                0,
                (&mut rail as *mut RECT) as isize,
            );
            SendMessageW(
                window,
                TBM_GETTHUMBRECT,
                0,
                (&mut thumb as *mut RECT) as isize,
            );
            let y = (thumb.top + thumb.bottom) / 2;
            let x = (thumb.left + thumb.right) / 2;
            for (end, color) in [(rail.right, theme.edge), (x, theme.accent)] {
                stroke(
                    dc,
                    &[POINT { x: rail.left, y }, POINT { x: end, y }],
                    color,
                    3,
                );
            }
            shape(dc, thumb, theme.accent, theme.accent, 0);
        }
        _ => (),
    }
}

// A subtle neutral hairline complements the soft shadow on every theme.
unsafe fn window_outline(window: HWND, dc: HDC, r: RECT, kind: usize, theme: Theme) {
    if !matches!(kind, CLASS_DIALOG | CLASS_MAIN | CLASS_ADVANCED)
        || GetWindowLongW(window, GWL_STYLE) as u32 & WS_CHILD != 0
    {
        return;
    }
    let active = GetForegroundWindow() == window;
    let edge = if active {
        mix(theme.card, theme.text, 58)
    } else {
        mix(theme.card, theme.text, 35)
    };
    let radius = scale(window, if kind == CLASS_DIALOG { 10 } else { 12 });
    let region = CreateRoundRectRgn(0, 0, r.right + 1, r.bottom + 1, radius, radius);
    if region.is_null() {
        return;
    }
    let brush = CreateSolidBrush(edge);
    if !brush.is_null() {
        // Match the window region and scale the outline with the monitor DPI.
        let thickness = (GetDpiForWindow(window).max(96) as i32 + 48) / 96;
        FrameRgn(dc, region, brush, thickness, thickness);
        DeleteObject(brush);
    }
    DeleteObject(region);
}

unsafe fn list_notify(l: LPARAM, theme: Theme) -> Option<LRESULT> {
    if l == 0 {
        return None;
    }
    let note = &*(l as *const NMHDR);
    if note.code != NM_CUSTOMDRAW || !matches!(note.idFrom, 5002 | 8100 | 8301) {
        return None;
    }
    let item = &mut *(l as *mut NMLVCUSTOMDRAW);
    match item.nmcd.dwDrawStage {
        CDDS_PREPAINT => Some(CDRF_NOTIFYITEMDRAW as isize),
        CDDS_ITEMPREPAINT => {
            let selected = SendMessageW(
                note.hwndFrom,
                LVM_GETITEMSTATE,
                item.nmcd.dwItemSpec,
                LVIS_SELECTED as isize,
            ) != 0;
            item.clrText = theme.text;
            item.clrTextBk = if selected {
                mix(
                    theme.card,
                    theme.accent,
                    if super::appearance::is_dark(theme.mode) {
                        65
                    } else {
                        35
                    },
                )
            } else if item.nmcd.dwItemSpec % 2 != 0 {
                mix(theme.card, theme.text, 8)
            } else {
                theme.card
            };
            item.nmcd.uItemState &= !CDIS_SELECTED;
            Some(CDRF_NEWFONT as isize)
        }
        _ => None,
    }
}

unsafe extern "system" fn widget(
    window: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    data: usize,
) -> LRESULT {
    let kind = data >> 10;
    let theme = Theme::new((data & 15) as u32, (data >> 4) & 31);
    if kind == CLASS_EDIT {
        return edit_message(window, msg, w, l, id, theme);
    }
    if kind == CLASS_DIALOG && caption_height(window) > 0 {
        // A modal tool has a disabled owner and no taskbar entry to restore it.
        // Never let native caption commands turn it into a tiny desktop icon.
        if msg == WM_SYSCOMMAND && matches!((w & 0xfff0) as u32, SC_MINIMIZE | SC_MAXIMIZE) {
            return 0;
        }
        if msg == WM_NCLBUTTONDBLCLK && w == HTCAPTION as usize {
            return 0;
        }
        if msg == WM_SIZE && w == SIZE_MINIMIZED as usize {
            ShowWindow(window, SW_RESTORE);
            return 0;
        }
        if msg == WM_NCHITTEST {
            if caption_hit(window, l).is_some() {
                return HTCLIENT as isize;
            }
            let mut r = RECT::default();
            GetWindowRect(window, &mut r);
            let y = ((l >> 16) & 0xffff) as i16 as i32;
            if y >= r.top && y < r.top + caption_height(window) {
                return HTCAPTION as isize;
            }
        }
        if msg == WM_LBUTTONDOWN {
            let mut p = POINT {
                x: (l & 0xffff) as i16 as i32,
                y: ((l >> 16) & 0xffff) as i16 as i32,
            };
            ClientToScreen(window, &mut p);
            let packed = (u32::from(p.x as u16) | (u32::from(p.y as u16) << 16)) as LPARAM;
            if let Some(index) = caption_hit(window, packed) {
                match index {
                    0 => {
                        PostMessageW(window, WM_CLOSE, 0, 0);
                    }
                    1 => {
                        // Auxiliary dialogs stay open at their normal size.
                        // Only the main window owns the minimize-to-tray action.
                    }
                    _ => {
                        ShowWindow(window, SW_RESTORE);
                    }
                }
                return 0;
            }
        }
    }
    match msg {
        WM_ERASEBKGND => return 1,
        WM_PAINT | WM_PRINTCLIENT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let out = if msg == WM_PAINT {
                BeginPaint(window, &mut ps)
            } else {
                w as HDC
            };
            let mut r = RECT::default();
            if !out.is_null() && GetClientRect(window, &mut r) != 0 && r.right > 0 && r.bottom > 0 {
                let buffer = CreateCompatibleDC(out);
                let bitmap = CreateCompatibleBitmap(out, r.right, r.bottom);
                let previous = if !buffer.is_null() && !bitmap.is_null() {
                    SelectObject(buffer, bitmap)
                } else {
                    null_mut()
                };
                let dc = if previous.is_null() { out } else { buffer };
                let saved = SaveDC(dc);
                // A complete frame avoids the native erase pass flashing through on updates.
                render(window, dc, r, kind, theme);
                window_outline(window, dc, r, kind, theme);
                RestoreDC(dc, saved);
                if !previous.is_null() {
                    BitBlt(out, 0, 0, r.right, r.bottom, buffer, 0, 0, SRCCOPY);
                    SelectObject(buffer, previous);
                }
                if !bitmap.is_null() {
                    DeleteObject(bitmap);
                }
                if !buffer.is_null() {
                    DeleteDC(buffer);
                }
            }
            if msg == WM_PAINT {
                EndPaint(window, &ps);
            }
            return 0;
        }
        WM_NOTIFY if matches!(kind, CLASS_DIALOG | CLASS_MAIN | CLASS_ADVANCED) => {
            if let Some(result) = list_notify(l, theme) {
                return result;
            }
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX | WM_CTLCOLORSTATIC
            if matches!(kind, CLASS_DIALOG | CLASS_MAIN | CLASS_ADVANCED)
                && (msg != WM_CTLCOLORSTATIC || is_edit(l as HWND)) =>
        {
            let dc = w as HDC;
            SetTextColor(dc, theme.text);
            SetBkColor(dc, theme.card);
            SetDCBrushColor(dc, theme.card);
            return GetStockObject(DC_BRUSH) as isize;
        }
        WM_SETTEXT if kind == CLASS_STATIC => {
            let visible = GetWindowLongW(window, GWL_STYLE) as u32 & WS_VISIBLE != 0;
            if visible {
                DefSubclassProc(window, WM_SETREDRAW, 0, 0);
            }
            let result = DefSubclassProc(window, msg, w, l);
            if visible {
                DefSubclassProc(window, WM_SETREDRAW, 1, 0);
            }
            InvalidateRect(window, std::ptr::null(), 0);
            return result;
        }
        WM_NCDESTROY => {
            super::shadow::remove(window);
            RemovePropW(window, super::wide("Jkeyboard.CaptionHeight").as_ptr());
            RemoveWindowSubclass(window, Some(widget), id);
        }
        _ => (),
    }
    let result = DefSubclassProc(window, msg, w, l);
    if matches!(kind, CLASS_DIALOG | CLASS_MAIN | CLASS_ADVANCED)
        && matches!(
            msg,
            WM_WINDOWPOSCHANGED | WM_SHOWWINDOW | WM_SIZE | WM_ACTIVATE | WM_DPICHANGED
        )
    {
        super::shadow::sync(window, matches!(msg, WM_ACTIVATE | WM_DPICHANGED));
    }
    if matches!(kind, CLASS_DIALOG | CLASS_MAIN | CLASS_ADVANCED)
        && matches!(msg, WM_ACTIVATE | WM_NCACTIVATE | WM_ENABLE)
    {
        InvalidateRect(window, std::ptr::null(), 0);
    }
    if kind >= CLASS_STATIC
        && matches!(
            msg,
            BM_SETCHECK
                | BM_SETSTATE
                | CB_SETCURSEL
                | CB_SHOWDROPDOWN
                | TBM_SETPOS
                | WM_ENABLE
                | WM_SETFOCUS
                | WM_KILLFOCUS
                | WM_KEYUP
                | WM_LBUTTONUP
                | WM_SETTEXT
                | WM_THEMECHANGED
        )
    {
        InvalidateRect(window, std::ptr::null(), 0);
    }
    result
}

// Runs against the real subclass in UI smoke mode, including while APP_STATE is borrowed.
pub(super) fn validate_auxiliary_chrome(window: HWND) -> bool {
    unsafe {
        let mut before = RECT::default();
        GetWindowRect(window, &mut before);
        for _ in 0..8 {
            SendMessageW(window, WM_NCLBUTTONDBLCLK, HTCAPTION as usize, 0);
            SendMessageW(window, WM_SYSCOMMAND, SC_MINIMIZE as usize, 0);
            SendMessageW(window, WM_SYSCOMMAND, SC_MAXIMIZE as usize, 0);
            let x = before.right - before.left - scale(window, 29);
            let y = caption_height(window) / 2;
            SendMessageW(
                window,
                WM_LBUTTONDOWN,
                0,
                (u32::from(x as u16) | (u32::from(y as u16) << 16)) as isize,
            );
        }
        let mut after = RECT::default();
        GetWindowRect(window, &mut after);
        IsIconic(window) == 0
            && IsZoomed(window) == 0
            && before.left == after.left
            && before.top == after.top
            && before.right == after.right
            && before.bottom == after.bottom
    }
}

pub(super) fn windows_caption_hit(width: i32, y: i32, x: i32, height: i32) -> Option<i32> {
    if y < 0 || y >= height || x < width - 3 * height || x >= width {
        return None;
    }
    Some(match (width - 1 - x) / height {
        0 => 0,
        1 => 2,
        _ => 1,
    })
}
pub(super) fn windows_caption(dc: HDC, width: i32, height: i32, theme: Theme, auxiliary: bool) {
    unsafe {
        let edge = (height / 4).max(4);
        for i in 0..3 {
            let center = width - height * (3 - i) + height / 2;
            let ink = if i == 1 || (auxiliary && i == 0) {
                mix(theme.text, theme.card, 150)
            } else {
                theme.text
            };
            let pen = CreatePen(PS_SOLID, (height / 22).max(1), ink);
            let old = SelectObject(dc, pen);
            let brush = SelectObject(dc, GetStockObject(NULL_BRUSH));
            match i {
                0 => {
                    MoveToEx(dc, center - edge / 2, height / 2 + edge / 3, null_mut());
                    LineTo(dc, center + edge / 2, height / 2 + edge / 3);
                }
                1 => {
                    Rectangle(
                        dc,
                        center - edge / 2,
                        height / 2 - edge / 2,
                        center + edge / 2,
                        height / 2 + edge / 2,
                    );
                }
                _ => {
                    MoveToEx(dc, center - edge / 2, height / 2 - edge / 2, null_mut());
                    LineTo(dc, center + edge / 2, height / 2 + edge / 2);
                    MoveToEx(dc, center + edge / 2, height / 2 - edge / 2, null_mut());
                    LineTo(dc, center - edge / 2, height / 2 + edge / 2);
                }
            }
            SelectObject(dc, brush);
            SelectObject(dc, old);
            DeleteObject(pen);
        }
    }
}
