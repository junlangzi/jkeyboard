use super::{wide, widgets, State, APP_SOUND};
use std::{
    mem::size_of,
    ptr::null_mut,
    sync::OnceLock,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::DwmSetWindowAttribute, Gdi::*},
    Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT},
    UI::{
        Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT},
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

fn rgb(r: u8, g: u8, b: u8) -> u32 {
    u32::from(r) | (u32::from(g) << 8) | (u32::from(b) << 16)
}

pub const PALETTE: &[(u8, u8, u8)] = &[
    (35, 132, 245),
    (112, 86, 213),
    (49, 119, 212),
    (31, 142, 159),
    (0, 153, 188),
    (0, 120, 110),
    (39, 142, 75),
    (95, 145, 42),
    (164, 139, 23),
    (214, 135, 20),
    (224, 100, 35),
    (211, 65, 65),
    (194, 61, 115),
    (170, 65, 156),
    (135, 76, 185),
    (86, 103, 185),
    (65, 115, 143),
    (105, 117, 130),
    (132, 98, 72),
    (82, 87, 96),
    (83, 163, 255),
    (173, 104, 246),
    (48, 117, 64),
    (51, 117, 168),
    (185, 95, 47),
    (151, 52, 94),
];

pub const THEMES: &[&str] = &[
    "Kim loại",
    "Giao diện sáng",
    "Giao diện tối",
    "Deep Space",
    "Midnight Purple",
    "Forest & Cream",
    "Nordic Ice",
    "Terracotta",
    "Rose Quartz",
];
pub fn theme_accent(state: &mut State, mode: u32) {
    if (3..=8).contains(&mode) {
        state.config.put_number(2, "Accent", 20 + mode - 3);
    } else {
        state.config.put_number(2, "Accent", 0);
    }
}
pub fn is_dark(mode: u32) -> bool {
    matches!(mode, 2 | 3 | 4)
}
// Background endpoints and control surfaces share this palette in every window.
pub fn colors(mode: u32) -> (u32, u32, u32, u32, u32, Option<u32>) {
    match mode {
        0 => (
            rgb(246, 248, 250),
            rgb(205, 209, 214),
            rgb(245, 247, 249),
            rgb(30, 34, 41),
            rgb(159, 167, 177),
            None,
        ),
        2 => (
            rgb(49, 50, 55),
            rgb(36, 37, 41),
            rgb(49, 50, 55),
            rgb(235, 235, 240),
            rgb(75, 76, 82),
            None,
        ),
        3 => (
            rgb(41, 48, 57),
            rgb(23, 29, 37),
            rgb(53, 62, 74),
            rgb(236, 242, 249),
            rgb(81, 96, 114),
            Some(rgb(83, 163, 255)),
        ),
        4 => (
            rgb(35, 27, 56),
            rgb(19, 15, 34),
            rgb(54, 43, 77),
            rgb(241, 233, 255),
            rgb(89, 70, 119),
            Some(rgb(173, 104, 246)),
        ),
        5 => (
            rgb(249, 248, 239),
            rgb(234, 234, 215),
            rgb(255, 255, 249),
            rgb(40, 57, 42),
            rgb(185, 194, 170),
            Some(rgb(48, 117, 64)),
        ),
        6 => (
            rgb(245, 251, 255),
            rgb(222, 237, 247),
            rgb(252, 254, 255),
            rgb(34, 63, 87),
            rgb(171, 197, 215),
            Some(rgb(51, 117, 168)),
        ),
        7 => (
            rgb(255, 249, 242),
            rgb(245, 231, 219),
            rgb(255, 253, 249),
            rgb(83, 55, 39),
            rgb(214, 185, 163),
            Some(rgb(185, 95, 47)),
        ),
        8 => (
            rgb(255, 247, 250),
            rgb(244, 226, 233),
            rgb(255, 251, 253),
            rgb(86, 38, 61),
            rgb(217, 181, 196),
            Some(rgb(151, 52, 94)),
        ),
        _ => (
            rgb(253, 252, 250),
            rgb(245, 241, 238),
            rgb(253, 252, 250),
            rgb(36, 36, 38),
            rgb(218, 214, 210),
            None,
        ),
    }
}

pub fn refresh(state: &mut State) {
    let dark = is_dark(state.config.number(0, "vTheme", 1));
    let caption = u32::from(dark);
    opacity(state);
    unsafe {
        let _ = DwmSetWindowAttribute(
            state.main,
            20,
            (&caption as *const u32).cast(),
            size_of::<u32>() as u32,
        );
        if !state.background.is_null() {
            DeleteObject(state.background);
        }
        let color = colors(state.config.number(0, "vTheme", 1)).1;
        state.background = CreateSolidBrush(color);
        RedrawWindow(
            state.main,
            std::ptr::null(),
            null_mut(),
            RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
        );
    }
    style_controls(state, state.main);
    if !state.tool_window.is_null() {
        style_controls(state, state.tool_window);
        unsafe {
            RedrawWindow(
                state.tool_window,
                std::ptr::null(),
                null_mut(),
                RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
            );
        }
    }
}

pub fn style_controls(state: &State, parent: HWND) {
    use windows_sys::Win32::UI::Controls::{
        SetWindowTheme, LVM_SETBKCOLOR, LVM_SETEXTENDEDLISTVIEWSTYLE, LVM_SETTEXTBKCOLOR,
        LVM_SETTEXTCOLOR, LVS_EX_GRIDLINES,
    };
    struct Styling {
        palette: widgets::Theme,
        panel: HWND,
    }
    unsafe extern "system" fn visit(window: HWND, data: LPARAM) -> windows_sys::core::BOOL {
        let styling = unsafe { &*(data as *const Styling) };
        let palette = styling.palette;
        let mut kind = [0u16; 32];
        let len =
            unsafe { GetClassNameW(window, kind.as_mut_ptr(), kind.len() as i32) }.max(0) as usize;
        let matches = |name: &str| {
            name.encode_utf16().eq(kind[..len].iter().map(|c| {
                if (65..=90).contains(c) {
                    *c + 32
                } else {
                    *c
                }
            }))
        };
        widgets::install(
            window,
            matches,
            (styling.panel == window).then_some(false),
            palette,
        );
        unsafe {
            if matches("syslistview32") {
                let id = GetDlgCtrlID(window);
                let style = if matches!(id, 5002 | 8100 | 8301) {
                    ""
                } else if is_dark(palette.mode) {
                    "DarkMode_Explorer"
                } else {
                    "Explorer"
                };
                SetWindowTheme(window, wide(style).as_ptr(), std::ptr::null());
                if id == 5002 {
                    SendMessageW(
                        window,
                        LVM_SETEXTENDEDLISTVIEWSTYLE,
                        LVS_EX_GRIDLINES as usize,
                        if is_dark(palette.mode) {
                            0
                        } else {
                            LVS_EX_GRIDLINES as isize
                        },
                    );
                }
                SendMessageW(window, LVM_SETBKCOLOR, 0, palette.card as isize);
                SendMessageW(window, LVM_SETTEXTBKCOLOR, 0, palette.card as isize);
                SendMessageW(window, LVM_SETTEXTCOLOR, 0, palette.text as isize);
            } else if matches("edit") || matches("combobox") {
                SetWindowTheme(
                    window,
                    wide(if is_dark(palette.mode) {
                        "DarkMode_Explorer"
                    } else {
                        "Explorer"
                    })
                    .as_ptr(),
                    std::ptr::null(),
                );
            }
        }
        1
    }
    let styling = Styling {
        palette: widgets::Theme::from_state(state),
        panel: state.reference_panel,
    };
    if parent != state.main {
        let mut name = [0u16; 32];
        let length =
            unsafe { GetClassNameW(parent, name.as_mut_ptr(), name.len() as i32) }.max(0) as usize;
        widgets::install(
            parent,
            |class| {
                class.encode_utf16().eq(name[..length].iter().map(|c| {
                    if (65..=90).contains(c) {
                        *c + 32
                    } else {
                        *c
                    }
                }))
            },
            (!unsafe { GetDlgItem(parent, 8200) }.is_null()).then_some(true),
            styling.palette,
        );
        let dark = u32::from(is_dark(styling.palette.mode));
        unsafe {
            SendMessageW(parent, WM_SETICON, ICON_SMALL as usize, state.icon as isize);
            SendMessageW(parent, WM_SETICON, ICON_BIG as usize, state.icon as isize);
            DwmSetWindowAttribute(
                parent,
                20,
                (&dark as *const u32).cast(),
                size_of::<u32>() as u32,
            );
        }
    }
    unsafe {
        EnumChildWindows(parent, Some(visit), (&styling as *const Styling) as LPARAM);
    }
}

pub fn opacity(state: &State) {
    apply_opacity(state, state.main);
    if !state.tool_window.is_null() {
        apply_opacity(state, state.tool_window);
    }
}
fn apply_opacity(state: &State, window: HWND) {
    let alpha = state
        .config
        .number(2, "AeroAlphaSharp", 255)
        .clamp(191, 255) as u8;
    unsafe {
        let ex = GetWindowLongPtrW(window, GWL_EXSTYLE);
        if alpha != 255 {
            SetWindowLongPtrW(window, GWL_EXSTYLE, ex | WS_EX_LAYERED as isize);
            SetLayeredWindowAttributes(window, 0, alpha, LWA_ALPHA);
        } else if ex & WS_EX_LAYERED as isize != 0 {
            SetWindowLongPtrW(window, GWL_EXSTYLE, ex & !(WS_EX_LAYERED as isize));
        }
    }
}

pub fn paint_background(state: &State, dc: HDC) -> LRESULT {
    paint_surface(state, state.main, dc)
}
pub fn paint_surface(state: &State, window: HWND, dc: HDC) -> LRESULT {
    if super::canvas::paint(state, window, dc) {
        return 1;
    }
    unsafe {
        let mut rect = RECT::default();
        if GetClientRect(window, &mut rect) == 0 || state.background.is_null() {
            return 0;
        }
        FillRect(dc, &rect, state.background);
    }
    1
}

pub fn control_color(state: &State, message: u32, dc: HDC, control: HWND) -> LRESULT {
    if state.background.is_null() || message == WM_CTLCOLOREDIT || message == WM_CTLCOLORLISTBOX {
        return 0;
    }
    let dark = is_dark(state.config.number(0, "vTheme", 1));
    let accent_index = (state.config.number(2, "Accent", 0) as usize).min(PALETTE.len() - 1);
    let (r, g, b) = PALETTE[accent_index];
    let accent = if dark {
        rgb(
            r.saturating_add(105),
            g.saturating_add(105),
            b.saturating_add(105),
        )
    } else {
        rgb(r, g, b)
    };
    let id = unsafe { GetDlgCtrlID(control) };
    let color = if id == 113 {
        accent
    } else if dark {
        rgb(242, 243, 247)
    } else {
        rgb(25, 28, 32)
    };
    unsafe {
        SetTextColor(dc, color);
        SetBkMode(dc, TRANSPARENT as i32);
    }
    state.background as isize
}

pub unsafe extern "system" fn child_mouse(
    window: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    owner: usize,
) -> LRESULT {
    if msg == WM_MOUSEMOVE
        && unsafe { GetPropW(window, wide("Jkeyboard.Hover").as_ptr()) }.is_null()
    {
        let mut tracking = TRACKMOUSEEVENT {
            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE,
            hwndTrack: window,
            dwHoverTime: 0,
        };
        if unsafe { TrackMouseEvent(&mut tracking) } != 0 {
            unsafe {
                SetPropW(window, wide("Jkeyboard.Hover").as_ptr(), 1_usize as _);
                PostMessageW(owner as HWND, APP_SOUND, 0, 0);
            }
        }
    } else if msg == 0x02a3 {
        unsafe {
            RemovePropW(window, wide("Jkeyboard.Hover").as_ptr());
        }
    } else if msg == WM_LBUTTONUP {
        unsafe {
            PostMessageW(owner as HWND, APP_SOUND, 1, 0);
        }
    } else if msg == WM_NCDESTROY {
        unsafe {
            RemovePropW(window, wide("Jkeyboard.Hover").as_ptr());
            RemoveWindowSubclass(window, Some(child_mouse), id);
        }
    }
    unsafe { DefSubclassProc(window, msg, w, l) }
}

pub fn feedback(control: HWND, owner: HWND) {
    if !control.is_null() {
        unsafe {
            SetWindowSubclass(control, Some(child_mouse), 1, owner as usize);
        }
    }
}

fn wave(kind: usize) -> Vec<u8> {
    let rate = 22050_u32;
    let len = rate * [20, 32, 65, 65][kind] / 1000;
    let mut out = Vec::with_capacity(44 + (len * 2) as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + len * 2).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16_u32.to_le_bytes());
    out.extend_from_slice(&1_u16.to_le_bytes());
    out.extend_from_slice(&1_u16.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2).to_le_bytes());
    out.extend_from_slice(&2_u16.to_le_bytes());
    out.extend_from_slice(&16_u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(len * 2).to_le_bytes());
    let mut random = 0x4a756eu32;
    let mut phase = 0.0_f64;
    for frame in 0..len {
        let t = f64::from(frame) / f64::from(len);
        let hz = match kind {
            0 => 1800.0,
            1 => 920.0,
            2 => 650.0 + 650.0 * t,
            _ => 1300.0 - 650.0 * t,
        };
        phase += std::f64::consts::TAU * hz / f64::from(rate);
        random = random.wrapping_mul(1664525).wrapping_add(1013904223);
        let noise = f64::from(random >> 16) / 32767.5 - 1.0;
        let value = if kind == 0 {
            1800.0 * (0.72 * noise + 0.28 * phase.sin()) * (-t * 9.0).exp() * (t * 40.0).min(1.0)
        } else {
            (if kind == 1 { 1000.0 } else { 1600.0 })
                * (std::f64::consts::PI * t).sin().powi(2)
                * phase.sin()
        };
        out.extend_from_slice(&(value as i16).to_le_bytes());
    }
    out
}

pub fn sound(state: &mut State, kind: usize) {
    if kind > 3 || state.smoke || !state.config.flag("InteractionSound") {
        return;
    }
    if !state.config.ui_flag(
        [
            "UIHoverSound",
            "UIClickSound",
            "UILanguageSound",
            "UILanguageSound",
        ][kind],
        true,
    ) {
        return;
    }
    let now = Instant::now();
    if kind == 0 && state.sound_until.is_some_and(|time| time > now) {
        return;
    }
    state.sound_until = Some(now + Duration::from_millis(if kind >= 2 { 90 } else { 35 }));
    static WAVES: OnceLock<[Vec<u8>; 4]> = OnceLock::new();
    let pcm = &WAVES.get_or_init(|| std::array::from_fn(wave))[kind];
    unsafe {
        PlaySoundW(
            pcm.as_ptr().cast(),
            null_mut(),
            SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
        );
    }
}
