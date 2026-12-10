// Opt-in render audit. Captures only this smoke-test process and its empty profile.
use super::{appearance, ui, State, APP_STATE};
use std::{
    fs,
    mem::{size_of, zeroed},
    path::PathBuf,
    ptr::null_mut,
};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, UI::WindowsAndMessaging::*};
#[link(name = "user32")]
unsafe extern "system" {
    fn PrintWindow(window: HWND, dc: HDC, flags: u32) -> i32;
}
pub const MESSAGE: u32 = WM_APP + 160;
fn directory() -> Option<PathBuf> {
    std::env::var_os("JKEYBOARD_UI_CAPTURE_DIR").map(PathBuf::from)
}
pub(super) fn modal(state: &State, window: HWND, name: &str) {
    if state.smoke && directory().is_some() {
        let _ = capture(window, name);
    }
}
fn capture(window: HWND, name: &str) -> std::io::Result<()> {
    let Some(directory) = directory() else {
        return Ok(());
    };
    fs::create_dir_all(&directory)?;
    unsafe {
        ShowWindow(window, SW_SHOWNOACTIVATE);
        RedrawWindow(
            window,
            null_mut(),
            null_mut(),
            RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_UPDATENOW,
        );
        let mut bounds = RECT::default();
        GetWindowRect(window, &mut bounds);
        let width = bounds.right - bounds.left;
        let height = bounds.bottom - bounds.top;
        if width <= 0 || height <= 0 {
            return Err(std::io::Error::other("Empty capture"));
        }
        let screen = GetDC(window);
        let dc = CreateCompatibleDC(screen);
        let bitmap = CreateCompatibleBitmap(screen, width, height);
        let old = SelectObject(dc, bitmap);
        let painted = PrintWindow(window, dc, 2);
        SelectObject(dc, old);
        let mut info: BITMAPINFO = zeroed();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = width;
        info.bmiHeader.biHeight = -height;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biCompression = BI_RGB;
        let mut pixels = vec![0u8; width as usize * height as usize * 4];
        let rows = GetDIBits(
            dc,
            bitmap,
            0,
            height as u32,
            pixels.as_mut_ptr().cast(),
            &mut info,
            DIB_RGB_COLORS,
        );
        DeleteObject(bitmap);
        DeleteDC(dc);
        ReleaseDC(window, screen);
        if painted == 0 || rows == 0 {
            return Err(std::io::Error::other("Render capture failed"));
        }
        let mut data = Vec::with_capacity(54 + pixels.len());
        data.extend_from_slice(b"BM");
        data.extend_from_slice(&((54 + pixels.len()) as u32).to_le_bytes());
        data.extend_from_slice(&[0; 4]);
        data.extend_from_slice(&54u32.to_le_bytes());
        data.extend_from_slice(&40u32.to_le_bytes());
        data.extend_from_slice(&width.to_le_bytes());
        data.extend_from_slice(&(-height).to_le_bytes());
        data.extend_from_slice(&1u16.to_le_bytes());
        data.extend_from_slice(&32u16.to_le_bytes());
        data.extend_from_slice(&[0; 24]);
        data.extend_from_slice(&pixels);
        fs::write(directory.join(format!("{name}.bmp")), data)?;
    }
    Ok(())
}
pub(super) fn step(stage: usize) {
    if stage > 16 {
        APP_STATE.with(|slot| {
            if let Some(state) = slot.borrow_mut().as_mut() {
                ui::close_tools(state);
            }
        });
        let main =
            APP_STATE.with(|slot| slot.borrow().as_ref().map(|s| s.main).unwrap_or(null_mut()));
        unsafe {
            PostMessageW(main, super::APP_SMOKE, 0, 0);
        }
        return;
    }
    let view = APP_STATE.with(|slot| {
        let mut slot = slot.borrow_mut();
        let state = slot.as_mut()?;
        let name = match stage {
            16 => {
                ui::close_tools(state);
                state.config.put_number(0, "vTheme", 1);
                super::reference::capture_tab(state, 2);
                appearance::refresh(state);
                "main-system"
            }
            0..=8 => {
                state.config.put_number(0, "vTheme", stage as u32);
                appearance::theme_accent(state, stage as u32);
                super::reference::sync(state);
                appearance::refresh(state);
                [
                    "main-metal",
                    "main-light",
                    "main-dark",
                    "main-deep-space",
                    "main-midnight-purple",
                    "main-forest",
                    "main-nordic",
                    "main-terracotta",
                    "main-rose",
                ][stage]
            }
            _ => {
                if stage == 9 {
                    // Illustrative rules in the isolated capture profile only.
                    state.config.rules = jkeyboard::shortcuts::parse_rules(
                        "Alt+5=F5\tall\nCtrl+PageUp=PageDown\tall\nAlt+Up=BrightnessUp\tall\n",
                    );
                }
                state.config.put_number(0, "vTheme", 1);
                appearance::theme_accent(state, 1);
                appearance::refresh(state);
                let (page, name) = match stage - 6 {
                    3 => (ui::Page::Shortcuts, "advanced-keys"),
                    4 => (ui::Page::Applications, "advanced-apps"),
                    5 => (ui::Page::Appearance, "advanced-appearance"),
                    6 => (ui::Page::System, "advanced-backup"),
                    7 => (ui::Page::Macros, "macros"),
                    9 => (ui::Page::About, "advanced-about"),
                    _ => (ui::Page::Convert, "converter"),
                };
                ui::show_tools(state, page);
                name
            }
        };
        Some((
            state.main,
            if stage < 9 || stage == 16 {
                state.main
            } else {
                state.tool_window
            },
            name,
        ))
    });
    if let Some((main, window, name)) = view {
        if let Err(error) = capture(window, name) {
            eprintln!("{name}: {error}");
        }
        unsafe {
            PostMessageW(main, MESSAGE, stage + 1, 0);
        }
    }
}

// Preserve per-pixel alpha for inspecting layered notifications; PrintWindow cannot.
pub(super) fn layered(pixels: &[u32], width: i32, height: i32, name: &str) {
    let Some(directory) = directory() else {
        return;
    };
    let _ = fs::create_dir_all(&directory);
    let mut bytes = Vec::with_capacity(8 + pixels.len() * 4);
    bytes.extend_from_slice(&width.to_le_bytes());
    bytes.extend_from_slice(&height.to_le_bytes());
    for pixel in pixels {
        bytes.extend_from_slice(&pixel.to_le_bytes());
    }
    let _ = fs::write(directory.join(format!("{name}.bgra")), bytes);
}
