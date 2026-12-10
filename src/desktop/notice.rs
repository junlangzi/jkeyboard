//! Modal warnings must run after the settings callback releases APP_STATE.
use super::{wide, State};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, UI::WindowsAndMessaging::*};
pub const MESSAGE: u32 = WM_APP + 171;
struct Warning {
    owner: HWND,
    text: String,
}
pub fn post(state: &State, text: &str) {
    if state.smoke {
        return;
    }
    let payload = Box::into_raw(Box::new(Warning {
        owner: state.ui_window(),
        text: text.into(),
    }));
    if unsafe { PostMessageW(state.main, MESSAGE, 0, payload as isize) } == 0 {
        unsafe {
            drop(Box::from_raw(payload));
        }
    }
}
pub unsafe fn display(payload: LPARAM) {
    unsafe {
        display_with(payload, |owner, text| {
            MessageBoxW(
                owner,
                wide(text).as_ptr(),
                wide("Jkeyboard").as_ptr(),
                MB_OK | MB_ICONWARNING,
            );
        });
    }
}
unsafe fn display_with(payload: LPARAM, show: impl FnOnce(HWND, &str)) {
    if payload == 0 {
        return;
    }
    let warning = unsafe { Box::from_raw(payload as *mut Warning) };
    // No APP_STATE borrow spans the nested message loop: keyboard hooks and paint
    // handlers continue to work while this box is open.
    unsafe {
        let owner = if IsWindow(warning.owner) != 0 {
            warning.owner
        } else {
            std::ptr::null_mut()
        };
        show(owner, &warning.text);
        if !owner.is_null() {
            RedrawWindow(
                owner,
                std::ptr::null(),
                std::ptr::null_mut(),
                RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_UPDATENOW,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::APP_STATE;
    use super::*;
    #[test]
    fn queued_warning_releases_the_state_needed_by_keyboard_and_paint() {
        unsafe {
            let instance =
                windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null());
            let class = wide("Jkeyboard.WarningRegression");
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(DefWindowProcW),
                hInstance: instance,
                lpszClassName: class.as_ptr(),
                ..Default::default()
            });
            let owner = CreateWindowExW(
                0,
                class.as_ptr(),
                wide("Warning test").as_ptr(),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                200,
                120,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                instance,
                std::ptr::null(),
            );
            assert!(!owner.is_null());
            let mut state = State::new(instance, false);
            state.main = owner;
            APP_STATE.with(|slot| *slot.borrow_mut() = Some(state));
            APP_STATE.with(|slot| {
                let state = slot.borrow_mut();
                post(
                    state.as_ref().unwrap(),
                    "Tổ hợp không hợp lệ hoặc hai tổ hợp giống nhau.",
                );
            });
            let mut msg = MSG::default();
            assert_ne!(
                PeekMessageW(&mut msg, owner, MESSAGE, MESSAGE, PM_REMOVE),
                0
            );
            let mut available = false;
            display_with(msg.lParam, |target, text| {
                assert_eq!(target, owner);
                assert!(text.contains("Tổ hợp không hợp lệ"));
                available = APP_STATE.with(|slot| slot.try_borrow_mut().is_ok());
            });
            APP_STATE.with(|slot| {
                slot.borrow_mut().take();
            });
            DestroyWindow(owner);
            assert!(
                available,
                "warning callback blocked the keyboard's APP_STATE borrow"
            );
        }
    }
}
