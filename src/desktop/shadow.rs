//! Soft, neutral shadows for region-shaped windows, independent of DWM frames.
use super::{wide, widgets::scale};
use std::{
    mem::{size_of, zeroed},
    ptr::null_mut,
    sync::OnceLock,
};
use windows_sys::Win32::{
    Foundation::*, Graphics::Gdi::*, System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::*,
};

const PROPERTY: &str = "Jkeyboard.Shadow";

unsafe extern "system" fn proc(window: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => HTTRANSPARENT as LRESULT,
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        _ => DefWindowProcW(window, msg, w, l),
    }
}

pub unsafe fn install(window: HWND) {
    if GetWindowLongW(window, GWL_STYLE) as u32 & WS_CHILD != 0
        || !GetPropW(window, wide(PROPERTY).as_ptr()).is_null()
    {
        return;
    }
    static CLASS: OnceLock<bool> = OnceLock::new();
    let name = wide("Jkeyboard.SoftShadow");
    let instance = GetModuleHandleW(std::ptr::null());
    if !*CLASS.get_or_init(|| {
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance,
            lpszClassName: name.as_ptr(),
            ..zeroed()
        }) != 0
    }) {
        return;
    }
    // Unowned so the shadow can sit immediately BELOW its associated window.
    // Tool/noactivate/transparent prevent taskbar entries, focus and input capture.
    let shadow = CreateWindowExW(
        WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
        name.as_ptr(),
        std::ptr::null(),
        WS_POPUP,
        0,
        0,
        0,
        0,
        null_mut(),
        null_mut(),
        instance,
        std::ptr::null(),
    );
    if shadow.is_null() {
        return;
    }
    if SetPropW(window, wide(PROPERTY).as_ptr(), shadow) == 0 {
        DestroyWindow(shadow);
        return;
    }
    sync(window, true);
}

pub unsafe fn remove(window: HWND) {
    let shadow = RemovePropW(window, wide(PROPERTY).as_ptr());
    if !shadow.is_null() {
        DestroyWindow(shadow);
    }
}

pub unsafe fn sync(window: HWND, repaint: bool) {
    let shadow = GetPropW(window, wide(PROPERTY).as_ptr());
    if shadow.is_null() {
        return;
    }
    if IsWindowVisible(window) == 0 || IsIconic(window) != 0 || IsZoomed(window) != 0 {
        ShowWindow(shadow, SW_HIDE);
        return;
    }
    let mut bounds = RECT::default();
    if GetWindowRect(window, &mut bounds) == 0 {
        return;
    }
    let pad = scale(window, 16).max(12);
    let offset = scale(window, 3);
    let width = bounds.right - bounds.left + 2 * pad;
    let height = bounds.bottom - bounds.top + 2 * pad;
    if width <= 2 * pad || height <= 2 * pad {
        return;
    }
    let mut previous = RECT::default();
    GetWindowRect(shadow, &mut previous);
    if repaint
        || width != previous.right - previous.left
        || height != previous.bottom - previous.top
    {
        if !paint(window, shadow, width, height, pad, offset) {
            ShowWindow(shadow, SW_HIDE);
            return;
        }
    }
    // One atomic operation handles visibility and z-order without activating it.
    SetWindowPos(
        shadow,
        window,
        bounds.left - pad,
        bounds.top - pad,
        width,
        height,
        SWP_NOACTIVATE | SWP_SHOWWINDOW,
    );
}

unsafe fn paint(
    window: HWND,
    shadow: HWND,
    width: i32,
    height: i32,
    pad: i32,
    offset: i32,
) -> bool {
    let screen = GetDC(null_mut());
    if screen.is_null() {
        return false;
    }
    let dc = CreateCompatibleDC(screen);
    if dc.is_null() {
        ReleaseDC(null_mut(), screen);
        return false;
    }
    let mut info: BITMAPINFO = zeroed();
    info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    info.bmiHeader.biWidth = width;
    info.bmiHeader.biHeight = -height;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    info.bmiHeader.biCompression = BI_RGB;
    let mut bits = null_mut();
    let bitmap = CreateDIBSection(screen, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    if bitmap.is_null() || bits.is_null() {
        if !bitmap.is_null() {
            DeleteObject(bitmap);
        }
        DeleteDC(dc);
        ReleaseDC(null_mut(), screen);
        return false;
    }
    let old = SelectObject(dc, bitmap);
    let pixels = std::slice::from_raw_parts_mut(bits as *mut u32, width as usize * height as usize);
    let half_x = (width - 2 * pad) as f32 / 2.0;
    let half_y = (height - 2 * pad) as f32 / 2.0;
    let radius = scale(window, 6) as f32;
    let sigma = (pad as f32 / 2.6).max(1.0);
    let strength = if GetForegroundWindow() == window {
        76.0
    } else {
        48.0
    };
    for y in 0..height {
        for x in 0..width {
            // Signed distance to a rounded rectangle, shifted slightly down.
            let qx = (x as f32 + 0.5 - width as f32 / 2.0).abs() - half_x + radius;
            let qy = (y as f32 + 0.5 - height as f32 / 2.0 - offset as f32).abs() - half_y + radius;
            let distance =
                (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - radius;
            // Transparent interior avoids darkening windows with reduced opacity.
            let ox = (x as f32 + 0.5 - width as f32 / 2.0).abs() - half_x + radius;
            let oy = (y as f32 + 0.5 - height as f32 / 2.0).abs() - half_y + radius;
            let inside =
                (ox.max(0.0).powi(2) + oy.max(0.0).powi(2)).sqrt() + ox.max(oy).min(0.0) - radius;
            let alpha = if inside < 0.0 {
                0
            } else {
                (strength * (-distance.max(0.0).powi(2) / (2.0 * sigma * sigma)).exp()) as u32
            };
            // Premultiplied BGRA: black RGB is zero at every alpha.
            pixels[y as usize * width as usize + x as usize] = alpha << 24;
        }
    }
    let size = SIZE {
        cx: width,
        cy: height,
    };
    let origin = POINT::default();
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };
    let result = UpdateLayeredWindow(
        shadow,
        screen,
        std::ptr::null(),
        &size,
        dc,
        &origin,
        0,
        &blend,
        ULW_ALPHA,
    ) != 0;
    SelectObject(dc, old);
    DeleteObject(bitmap);
    DeleteDC(dc);
    ReleaseDC(null_mut(), screen);
    result
}
