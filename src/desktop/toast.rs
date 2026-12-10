//! Theme-aware, per-monitor DPI notification with a non-activating animated switch.
use super::{wide, widgets, State};
use std::{cell::Cell, ptr::null_mut, time::Instant};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, UI::WindowsAndMessaging::*};
thread_local! { static CURRENT: Cell<HWND> = const { Cell::new(null_mut()) }; }
const ANIMATION_MS: f32 = 220.0;
struct Toast {
    font: HFONT,
    small_font: HFONT,
    dc: HDC,
    bitmap: HBITMAP,
    old_bitmap: HGDIOBJ,
    bits: *mut u32,
    text_mask: Vec<u8>,
    outline_mask: Vec<u8>,
    status_mask: Vec<u8>,
    theme: widgets::Theme,
    dpi: i32,
    width: i32,
    height: i32,
    x: i32,
    y: i32,
    switch: RECT,
    enabled: bool,
    action: Option<u16>,
    started: Instant,
}
impl Drop for Toast {
    fn drop(&mut self) {
        unsafe {
            if !self.dc.is_null() {
                SelectObject(self.dc, self.old_bitmap);
            }
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap);
            }
            if !self.dc.is_null() {
                DeleteDC(self.dc);
            }
            if !self.font.is_null() {
                DeleteObject(self.font);
            }
            if !self.small_font.is_null() {
                DeleteObject(self.small_font);
            }
        }
    }
}
fn mix(a: u32, b: u32, t: f32) -> u32 {
    widgets::mix(a, b, (t.clamp(0.0, 1.0) * 255.0) as u32)
}
fn distance(x: f32, y: f32, rect: RECT, radius: f32) -> f32 {
    let qx = (x - (rect.left + rect.right) as f32 * 0.5).abs()
        - (rect.right - rect.left) as f32 * 0.5
        + radius;
    let qy = (y - (rect.top + rect.bottom) as f32 * 0.5).abs()
        - (rect.bottom - rect.top) as f32 * 0.5
        + radius;
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - radius
}
// Premultiplied BGRA compositing. Glyphs stay opaque; body alone has 50% opacity.
fn over(pixel: &mut [f32; 4], color: u32, alpha: f32) {
    let a = alpha.clamp(0.0, 1.0);
    for (i, shift) in [16, 8, 0].into_iter().enumerate() {
        pixel[i] = ((color >> shift) & 255) as f32 * a + pixel[i] * (1.0 - a);
    }
    pixel[3] = 255.0 * a + pixel[3] * (1.0 - a);
}
impl Toast {
    fn s(&self, value: i32) -> i32 {
        (value * self.dpi + 48) / 96
    }
    fn hit_switch(&self, l: LPARAM) -> bool {
        let x = (l & 0xffff) as i16 as i32;
        let y = ((l >> 16) & 0xffff) as i16 as i32;
        x >= self.switch.left
            && x < self.switch.right
            && y >= self.switch.top
            && y < self.switch.bottom
    }
    unsafe fn mask(&self, text: &str, font: HFONT, mut rect: RECT, flags: u32) -> Vec<u8> {
        unsafe {
            let pixels =
                std::slice::from_raw_parts_mut(self.bits, (self.width * self.height) as usize);
            pixels.fill(0);
            let old = SelectObject(self.dc, font);
            SetBkMode(self.dc, TRANSPARENT as i32);
            SetTextColor(self.dc, widgets::rgb(255, 255, 255));
            DrawTextW(
                self.dc,
                wide(text).as_ptr(),
                -1,
                &mut rect,
                flags | DT_NOPREFIX,
            );
            GdiFlush();
            SelectObject(self.dc, old);
            pixels
                .iter()
                .map(|pixel| {
                    (pixel & 255)
                        .max((pixel >> 8) & 255)
                        .max((pixel >> 16) & 255) as u8
                })
                .collect()
        }
    }
    unsafe fn render(&self, window: HWND, progress: f32) -> bool {
        unsafe {
            if self.bits.is_null() {
                return false;
            }
            let scale = self.dpi as f32 / 96.0;
            let pad = self.s(12);
            let card = RECT {
                left: pad,
                top: pad,
                right: self.width - pad,
                bottom: self.height - pad,
            };
            let radius = 12.0 * scale;
            let eased = 1.0 - (1.0 - progress.clamp(0.0, 1.0)).powi(3);
            let position = if self.enabled { eased } else { 1.0 - eased };
            let (top, bottom, _, _, _, _) = super::appearance::colors(self.theme.mode);
            let track = mix(
                mix(self.theme.card, self.theme.edge, 0.7),
                self.theme.accent,
                position,
            );
            let knob_radius = (self.switch.bottom - self.switch.top) as f32 * 0.5 - 3.0 * scale;
            let knob_x = self.switch.left as f32
                + (self.switch.bottom - self.switch.top) as f32 * 0.5
                + (self.switch.right - self.switch.left - (self.switch.bottom - self.switch.top))
                    as f32
                    * position;
            let knob_y = (self.switch.top + self.switch.bottom) as f32 * 0.5;
            let pixels =
                std::slice::from_raw_parts_mut(self.bits, (self.width * self.height) as usize);
            for row in 0..self.height {
                for col in 0..self.width {
                    let index = (row * self.width + col) as usize;
                    let x = col as f32 + 0.5;
                    let y = row as f32 + 0.5;
                    let mut out = [0.0; 4];
                    let shadow = distance(x, y - 3.0 * scale, card, radius).max(0.0);
                    over(
                        &mut out,
                        0,
                        0.25 * (-shadow * shadow / (2.0 * (4.5 * scale).powi(2))).exp(),
                    );
                    let d = distance(x, y, card, radius);
                    let coverage = (0.5 - d).clamp(0.0, 1.0);
                    let vertical =
                        ((y - card.top as f32) / (card.bottom - card.top) as f32).clamp(0.0, 1.0);
                    over(&mut out, mix(top, bottom, vertical), coverage * 0.50);
                    let ring = (coverage - (0.5 - (d + 1.3 * scale)).clamp(0.0, 1.0)).max(0.0);
                    let bevel = mix(
                        mix(self.theme.card, 0xffffff, 0.8),
                        mix(self.theme.edge, 0, 0.15),
                        vertical,
                    );
                    over(&mut out, bevel, ring * 0.95);
                    // White bold lettering with a subtle dark edge for contrast.
                    over(
                        &mut out,
                        widgets::rgb(35, 40, 48),
                        self.outline_mask[index] as f32 / 255.0 * 0.65,
                    );
                    over(&mut out, 0xffffff, self.text_mask[index] as f32 / 255.0);
                    let td = distance(
                        x,
                        y,
                        self.switch,
                        (self.switch.bottom - self.switch.top) as f32 * 0.5,
                    );
                    let tc = (0.5 - td).clamp(0.0, 1.0);
                    let ty = ((y - self.switch.top as f32)
                        / (self.switch.bottom - self.switch.top) as f32)
                        .clamp(0.0, 1.0);
                    // Recessed capsule with a broad beveled lip and inner shadow.
                    let lip = ((0.5 - td + 2.0 * scale).clamp(0.0, 1.0) - tc).max(0.0);
                    over(
                        &mut out,
                        mix(widgets::rgb(126, 132, 139), 0xffffff, ty),
                        lip * 0.95,
                    );
                    let track_top = mix(track, 0, if self.enabled { 0.30 } else { 0.17 });
                    let track_bottom = mix(track, 0xffffff, if self.enabled { 0.16 } else { 0.48 });
                    over(&mut out, mix(track_top, track_bottom, ty), tc);
                    let inset_shadow =
                        (-((y - self.switch.top as f32).max(0.0)) / (3.0 * scale)).exp();
                    over(&mut out, 0, inset_shadow * tc * 0.28);
                    let track_edge = (tc - (0.5 - td - scale).clamp(0.0, 1.0)).max(0.0);
                    over(&mut out, mix(track, 0, 0.35), track_edge * (1.0 - ty) * 0.7);
                    // Narrow glossy reflection along the lower rim of the groove.
                    over(&mut out, 0xffffff, track_edge * ty * 0.65);
                    over(
                        &mut out,
                        if self.enabled {
                            0xffffff
                        } else {
                            self.theme.text
                        },
                        self.status_mask[index] as f32 / 255.0,
                    );
                    let radial = (x - knob_x).hypot(y - knob_y);
                    let kd = radial - knob_radius;
                    let ks =
                        (x - knob_x - 1.0 * scale).hypot(y - knob_y - 2.5 * scale) - knob_radius;
                    over(
                        &mut out,
                        0,
                        (4.0 * scale - ks).clamp(0.0, 4.0 * scale) / (4.0 * scale) * 0.36 * tc,
                    );
                    let kc = (0.5 - kd).clamp(0.0, 1.0);
                    let ky = ((y - knob_y + knob_radius) / (2.0 * knob_radius)).clamp(0.0, 1.0);
                    // Raised silver bevel surrounds a softly domed porcelain face.
                    over(&mut out, mix(0xffffff, widgets::rgb(154, 160, 169), ky), kc);
                    let face = (0.5 - (radial - knob_radius + 2.0 * scale)).clamp(0.0, 1.0);
                    let highlight = ((x - knob_x + 3.0 * scale) / (8.0 * scale)).powi(2)
                        + ((y - knob_y + 4.0 * scale) / (7.0 * scale)).powi(2);
                    let face_color =
                        mix(widgets::rgb(250, 251, 253), widgets::rgb(207, 213, 221), ky);
                    over(&mut out, face_color, face);
                    over(&mut out, 0xffffff, (-highlight * 0.7).exp() * face * 0.85);
                    *pixels.get_unchecked_mut(index) = ((out[3].round() as u32) << 24)
                        | ((out[2].round() as u32) << 16)
                        | ((out[1].round() as u32) << 8)
                        | out[0].round() as u32;
                }
            }
            let point = POINT {
                x: self.x,
                y: self.y,
            };
            let size = SIZE {
                cx: self.width,
                cy: self.height,
            };
            let origin = POINT::default();
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            if progress >= 1.0 {
                super::visual_test::layered(
                    pixels,
                    self.width,
                    self.height,
                    if self.enabled {
                        "setting-toast-on"
                    } else {
                        "setting-toast-off"
                    },
                );
            }
            UpdateLayeredWindow(
                window,
                null_mut(),
                &point,
                &size,
                self.dc,
                &origin,
                0,
                &blend,
                ULW_ALPHA,
            ) != 0
        }
    }
}
unsafe extern "system" fn proc(window: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_NCCREATE {
        unsafe {
            SetWindowLongPtrW(
                window,
                GWLP_USERDATA,
                (*(l as *const CREATESTRUCTW)).lpCreateParams as isize,
            );
        }
        return 1;
    }
    let data = unsafe { GetWindowLongPtrW(window, GWLP_USERDATA) } as *mut Toast;
    match msg {
        WM_MOUSEACTIVATE => MA_NOACTIVATE as isize,
        WM_ERASEBKGND => 1,
        WM_PAINT => unsafe {
            let mut paint = PAINTSTRUCT::default();
            BeginPaint(window, &mut paint);
            EndPaint(window, &paint);
            0
        },
        WM_TIMER if w == 2 && !data.is_null() => unsafe {
            let toast = &*data;
            let progress = (toast.started.elapsed().as_secs_f32() * 1000.0 / ANIMATION_MS).min(1.0);
            toast.render(window, progress);
            if progress >= 1.0 {
                KillTimer(window, 2);
            }
            0
        },
        WM_LBUTTONUP if !data.is_null() => unsafe {
            let toast = &*data;
            if toast.hit_switch(l) && toast.action.is_some() {
                super::setting_actions::post(toast.action.unwrap());
            } else {
                DestroyWindow(window);
            }
            0
        },
        WM_TIMER | WM_CLOSE => {
            unsafe {
                DestroyWindow(window);
            }
            0
        }
        WM_NCDESTROY => {
            if !data.is_null() {
                unsafe {
                    SetWindowLongPtrW(window, GWLP_USERDATA, 0);
                    drop(Box::from_raw(data));
                }
            }
            CURRENT.with(|current| {
                if current.get() == window {
                    current.set(null_mut());
                }
            });
            unsafe { DefWindowProcW(window, msg, w, l) }
        }
        _ => unsafe { DefWindowProcW(window, msg, w, l) },
    }
}
pub fn show_setting(state: &State, label: &str, enabled: bool, vk: u16) {
    if !state.smoke {
        show_inner(state, label, enabled, Some(vk));
    }
}
fn show_inner(state: &State, label: &str, enabled: bool, action: Option<u16>) {
    CURRENT.with(|current| {
        if !current.get().is_null() {
            unsafe {
                DestroyWindow(current.get());
            }
        }
    });
    let class = wide("Jkeyboard.Toast");
    unsafe {
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: state.instance,
            lpszClassName: class.as_ptr(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..Default::default()
        });
        let monitor = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return;
        }
        let data = Box::into_raw(Box::new(Toast {
            font: null_mut(),
            small_font: null_mut(),
            dc: null_mut(),
            bitmap: null_mut(),
            old_bitmap: null_mut(),
            bits: null_mut(),
            text_mask: vec![],
            outline_mask: vec![],
            status_mask: vec![],
            theme: widgets::Theme::from_state(state),
            dpi: 96,
            width: 0,
            height: 0,
            x: 0,
            y: 0,
            switch: RECT::default(),
            enabled,
            action,
            started: Instant::now(),
        }));
        // Create on the destination monitor before querying DPI. GetDpiForWindow
        // on a different, DPI-unaware foreground application can incorrectly give 96.
        let window = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_LAYERED,
            class.as_ptr(),
            wide(&format!("{label}: {}", if enabled { "ON" } else { "OFF" })).as_ptr(),
            WS_POPUP,
            info.rcWork.left + 32,
            info.rcWork.top + 32,
            1,
            1,
            null_mut(),
            null_mut(),
            state.instance,
            data.cast(),
        );
        if window.is_null() {
            drop(Box::from_raw(data));
            return;
        }
        let toast = &mut *data;
        toast.dpi = windows_sys::Win32::UI::HiDpi::GetDpiForWindow(window).max(96) as i32;
        let font_dpi = toast.dpi;
        let make_font = |size: i32| {
            CreateFontW(
                -((size * font_dpi + 48) / 96),
                0,
                0,
                0,
                FW_BOLD as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                0,
                0,
                ANTIALIASED_QUALITY as u32,
                0,
                wide("Segoe UI").as_ptr(),
            )
        };
        toast.font = make_font(17);
        toast.small_font = make_font(10);
        toast.dc = CreateCompatibleDC(null_mut());
        let old_font = SelectObject(toast.dc, toast.font);
        let margin = toast.s(12);
        let inner = toast.s(16);
        let gap = toast.s(18);
        let switch_width = toast.s(66);
        let mut bounds = RECT {
            right: toast
                .s(460)
                .min(
                    info.rcWork.right
                        - info.rcWork.left
                        - 2 * margin
                        - 2 * inner
                        - switch_width
                        - gap
                        - toast.s(16),
                )
                .max(toast.s(80)),
            ..Default::default()
        };
        DrawTextW(
            toast.dc,
            wide(label).as_ptr(),
            -1,
            &mut bounds,
            DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX,
        );
        SelectObject(toast.dc, old_font);
        let card_height = (bounds.bottom + toast.s(20)).max(toast.s(46));
        toast.width = 2 * margin + 2 * inner + bounds.right + gap + switch_width;
        toast.height = 2 * margin + card_height;
        toast.x = info.rcWork.left + (info.rcWork.right - info.rcWork.left - toast.width) / 2;
        toast.y = info.rcWork.bottom - toast.height - toast.s(2);
        toast.switch = RECT {
            left: toast.width - margin - inner - switch_width,
            top: margin + (card_height - toast.s(28)) / 2,
            right: toast.width - margin - inner,
            bottom: margin + (card_height + toast.s(28)) / 2,
        };
        let mut bitmap_info = BITMAPINFO::default();
        bitmap_info.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: toast.width,
            biHeight: -toast.height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        };
        let mut bits = null_mut();
        toast.bitmap = CreateDIBSection(
            toast.dc,
            &bitmap_info,
            DIB_RGB_COLORS,
            &mut bits,
            null_mut(),
            0,
        );
        toast.bits = bits as *mut u32;
        if toast.bitmap.is_null() || bits.is_null() || toast.font.is_null() {
            DestroyWindow(window);
            return;
        }
        toast.old_bitmap = SelectObject(toast.dc, toast.bitmap);
        let text_top = margin + (card_height - bounds.bottom) / 2;
        toast.text_mask = toast.mask(
            label,
            toast.font,
            RECT {
                left: margin + inner,
                top: text_top,
                right: margin + inner + bounds.right,
                bottom: text_top + bounds.bottom,
            },
            DT_LEFT | DT_WORDBREAK,
        );
        toast.outline_mask = vec![0; toast.text_mask.len()];
        let radius = toast.dpi as f32 / 96.0 * 1.05;
        let reach = (radius + 0.5).ceil() as i32;
        for row in 0..toast.height {
            for col in 0..toast.width {
                let mut coverage = 0.0f32;
                for dy in -reach..=reach {
                    for dx in -reach..=reach {
                        let xx = col + dx;
                        let yy = row + dy;
                        if xx < 0 || yy < 0 || xx >= toast.width || yy >= toast.height {
                            continue;
                        }
                        let weight = (radius + 0.5 - (dx as f32).hypot(dy as f32)).clamp(0.0, 1.0);
                        coverage = coverage
                            .max(toast.text_mask[(yy * toast.width + xx) as usize] as f32 * weight);
                    }
                }
                toast.outline_mask[(row * toast.width + col) as usize] = coverage.round() as u8;
            }
        }
        let mut status_rect = toast.switch;
        if enabled {
            status_rect.right -= toast.s(28);
            status_rect.left += toast.s(4);
        } else {
            status_rect.left += toast.s(28);
            status_rect.right -= toast.s(3);
        }
        toast.status_mask = toast.mask(
            if enabled { "ON" } else { "OFF" },
            toast.small_font,
            status_rect,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        if !toast.render(window, 0.0) {
            DestroyWindow(window);
            return;
        }
        CURRENT.with(|current| current.set(window));
        ShowWindow(window, SW_SHOWNOACTIVATE);
        SetTimer(window, 1, 2600, None);
        if state.config.ui_flag("UIAnimation", true) {
            SetTimer(window, 2, 16, None);
        } else {
            toast.render(window, 1.0);
        }
    }
}
// Render both endpoints through the exact native notification pipeline.
pub fn validate(state: &State) -> bool {
    let foreground = unsafe { GetForegroundWindow() };
    let mut valid = true;
    for enabled in [false, true] {
        show_inner(state, "Dùng clipboard để gửi phím", enabled, None);
        let window = CURRENT.with(Cell::get);
        if window.is_null() {
            return false;
        }
        unsafe {
            let toast = &*(GetWindowLongPtrW(window, GWLP_USERDATA) as *const Toast);
            let style = GetWindowLongW(window, GWL_EXSTYLE) as u32;
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            GetMonitorInfoW(
                MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST),
                &mut info,
            );
            valid &= ((toast.x * 2 + toast.width) - (info.rcWork.left + info.rcWork.right)).abs()
                <= 1
                && toast.height <= toast.s(90)
                && style & (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_LAYERED)
                    == WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_LAYERED
                && GetForegroundWindow() == foreground;
            valid &= toast.render(window, 0.5) && toast.render(window, 1.0);
        }
        super::visual_test::modal(
            state,
            window,
            if enabled {
                "setting-toast-on"
            } else {
                "setting-toast-off"
            },
        );
        unsafe {
            DestroyWindow(window);
        }
        valid &= CURRENT.with(Cell::get).is_null();
    }
    valid
}
