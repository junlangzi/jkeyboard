use super::State;
use std::{cell::RefCell, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::{
        Gdi::{CreateRectRgn, DeleteObject, GetClipRgn, MapWindowPoints, HDC},
        GdiPlus::*,
    },
    UI::WindowsAndMessaging::{GetAncestor, GetClientRect, GA_ROOT},
};

const ARGB_32: i32 = 0x26200a;
const GRAIN_SIDE: i32 = 128;

struct Canvas {
    token: usize,
    grain: *mut GpBitmap,
}

thread_local! {
    static CANVAS:RefCell<Option<Canvas>>=const{RefCell::new(None)};
}

const fn argb(red: u8, green: u8, blue: u8) -> u32 {
    0xff00_0000 | ((red as u32) << 16) | ((green as u32) << 8) | blue as u32
}

impl Canvas {
    fn new() -> Option<Self> {
        let input = GdiplusStartupInput {
            GdiplusVersion: 1,
            ..Default::default()
        };
        let mut token = 0;
        (unsafe { GdiplusStartup(&mut token, &input, null_mut()) } == 0).then_some(Self {
            token,
            grain: null_mut(),
        })
    }

    fn texture(&mut self) -> *mut GpBitmap {
        if !self.grain.is_null() {
            return self.grain;
        }
        unsafe {
            if GdipCreateBitmapFromScan0(
                GRAIN_SIDE,
                GRAIN_SIDE,
                0,
                ARGB_32,
                std::ptr::null(),
                &mut self.grain,
            ) != 0
            {
                return null_mut();
            }
            let mut graphics = null_mut();
            if GdipGetImageGraphicsContext(self.grain.cast(), &mut graphics) != 0 {
                GdipDisposeImage(self.grain.cast());
                self.grain = null_mut();
                return self.grain;
            }
            GdipGraphicsClear(graphics, 0);
            let mut seed = 10853_u32;
            for y in 0..GRAIN_SIDE {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let tone = if seed & 0x10_0000 != 0 { 0xffffff } else { 0 };
                let alpha = 1 + (seed >> 30);
                let mut pen = null_mut();
                if GdipCreatePen1((alpha << 24) | tone, 1.0, UnitWorld, &mut pen) == 0 {
                    GdipDrawLineI(graphics, pen, 0, y, GRAIN_SIDE - 1, y);
                    GdipDeletePen(pen);
                }
            }
            GdipDeleteGraphics(graphics);
        }
        self.grain
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            if !self.grain.is_null() {
                GdipDisposeImage(self.grain.cast());
            }
            GdiplusShutdown(self.token);
        }
    }
}

pub fn paint(state: &State, window: HWND, dc: HDC) -> bool {
    paint_mode(state.config.number(0, "vTheme", 1), window, dc)
}

pub(super) fn paint_mode(mode: u32, window: HWND, dc: HDC) -> bool {
    let mut local = RECT::default();
    if unsafe { GetClientRect(window, &mut local) } == 0 {
        return false;
    }
    paint_rect(mode, window, dc, local, POINT::default())
}

pub(super) fn paint_rect(mode: u32, window: HWND, dc: HDC, local: RECT, shift: POINT) -> bool {
    if local.right <= 0 || local.bottom <= 0 {
        return false;
    }
    let root = unsafe { GetAncestor(window, GA_ROOT) };
    if root.is_null() {
        return false;
    }
    let mut frame = RECT::default();
    if unsafe { GetClientRect(root, &mut frame) } == 0 {
        return false;
    }
    let mut offset = POINT::default();
    unsafe {
        MapWindowPoints(window, root, &mut offset, 1);
    }
    offset.x += shift.x;
    offset.y += shift.y;
    CANVAS.with(|cell| {
        let Some(mut canvas) = cell.try_borrow_mut().ok() else {
            return false;
        };
        if canvas.is_none() {
            *canvas = Canvas::new();
        }
        let Some(canvas) = canvas.as_mut() else {
            return false;
        };
        let metal = mode == 0;
        let (top, bottom, _, _, _, _) = super::appearance::colors(mode);
        let to_argb = |c: u32| 0xff000000 | ((c & 255) << 16) | (c & 0xff00) | ((c >> 16) & 255);
        let (card, base) = (to_argb(top), to_argb(bottom));
        unsafe {
            let mut graphics = null_mut();
            if GdipCreateFromHDC(dc, &mut graphics) != 0 {
                return false;
            }
            let clip = CreateRectRgn(0, 0, 0, 0);
            if !clip.is_null() {
                if GetClipRgn(dc, clip) == 1 {
                    GdipSetClipHrgn(graphics, clip, CombineModeIntersect);
                }
                DeleteObject(clip);
            }
            let mut gradient = null_mut();
            let start = Point {
                X: if metal { 0 } else { -offset.x },
                Y: -offset.y,
            };
            let end = Point {
                X: if metal { 0 } else { frame.right - offset.x },
                Y: frame.bottom - offset.y,
            };
            let valid =
                GdipCreateLineBrushI(&start, &end, card, base, WrapModeTile, &mut gradient) == 0;
            if valid {
                if metal {
                    let colors = [
                        argb(244, 246, 249),
                        argb(224, 228, 233),
                        argb(246, 248, 250),
                        argb(205, 209, 214),
                    ];
                    let stops = [0.0, 0.30, 0.60, 1.0];
                    GdipSetLinePresetBlend(
                        gradient,
                        colors.as_ptr(),
                        stops.as_ptr(),
                        colors.len() as i32,
                    );
                }
                GdipFillRectangleI(graphics, gradient.cast(), 0, 0, local.right, local.bottom);
                GdipDeleteBrush(gradient.cast());
                if metal {
                    let grain = canvas.texture();
                    let mut brush = null_mut();
                    if !grain.is_null()
                        && GdipCreateTexture(grain.cast(), WrapModeTile, &mut brush) == 0
                    {
                        GdipTranslateTextureTransform(
                            brush,
                            -(offset.x as f32),
                            -(offset.y as f32),
                            MatrixOrderPrepend,
                        );
                        GdipFillRectangleI(graphics, brush.cast(), 0, 0, local.right, local.bottom);
                        GdipDeleteBrush(brush.cast());
                    }
                }
            }
            GdipDeleteGraphics(graphics);
            valid
        }
    })
}

pub fn validate(state: &mut State) -> bool {
    use windows_sys::Win32::Graphics::Gdi::*;
    let window = state.reference_panel;
    let mut bounds = RECT::default();
    if window.is_null()
        || unsafe { GetClientRect(window, &mut bounds) } == 0
        || bounds.right < 16
        || bounds.bottom < 16
    {
        return false;
    }
    let previous = state.config.number(0, "vTheme", 1);
    let result = unsafe {
        let screen = GetDC(window);
        let scratch = CreateCompatibleDC(screen);
        let bitmap = CreateCompatibleBitmap(screen, bounds.right, bounds.bottom);
        let prev = SelectObject(scratch, bitmap);
        let checked = (0..3).all(|mode| {
            state.config.put_number(0, "vTheme", mode);
            if !paint(state, window, scratch) {
                return false;
            }
            let first = GetPixel(scratch, 6, 6);
            let last = GetPixel(scratch, bounds.right - 6, bounds.bottom - 6);
            first != last && first != u32::MAX && last != u32::MAX
        });
        SelectObject(scratch, prev);
        DeleteObject(bitmap);
        DeleteDC(scratch);
        ReleaseDC(window, screen);
        checked
    };
    state.config.put_number(0, "vTheme", previous);
    result
}
