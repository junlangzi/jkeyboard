use super::{reference, toast, State};
use jkeyboard::shortcuts::SETTING_ACTIONS;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
pub const MESSAGE: u32 = WM_APP + 170;

use std::{
    collections::VecDeque,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Mutex,
    },
};
use windows_sys::Win32::Foundation::HWND;
static MAIN: AtomicUsize = AtomicUsize::new(0);
static PENDING: Mutex<VecDeque<u16>> = Mutex::new(VecDeque::new());
pub const RETRY_TIMER: usize = 4;

pub fn bind(window: HWND) {
    MAIN.store(window as usize, Ordering::Release);
    if let Ok(mut pending) = PENDING.lock() {
        pending.clear();
    }
}
// Target our own window directly; class-name lookup can find another process/version.
pub fn post(vk: u16) -> bool {
    if !SETTING_ACTIONS.iter().any(|item| item.0 == vk) {
        return false;
    }
    let main = MAIN.load(Ordering::Acquire) as HWND;
    if main.is_null() {
        return false;
    }
    let Ok(mut pending) = PENDING.lock() else {
        return false;
    };
    if pending.len() >= 64 {
        return false;
    }
    pending.push_back(vk);
    if unsafe { PostMessageW(main, MESSAGE, 0, 0) } == 0 {
        pending.pop_back();
        return false;
    }
    true
}
pub fn dispatch(window: HWND) {
    super::APP_STATE.with(|slot| {
        let Ok(mut slot) = slot.try_borrow_mut() else {
            // A nested settings loop is still holding state. Retain the command,
            // retry later rather than silently dropping it or spinning messages.
            unsafe {
                SetTimer(window, RETRY_TIMER, 30, None);
            }
            return;
        };
        let Some(state) = slot.as_mut() else {
            return;
        };
        unsafe {
            KillTimer(window, RETRY_TIMER);
        }
        let commands: Vec<_> = PENDING
            .lock()
            .map(|mut queue| queue.drain(..).collect())
            .unwrap_or_default();
        for vk in commands {
            apply(state, vk);
        }
    });
}
pub fn apply(state: &mut State, vk: u16) {
    let Some(&(_, _, flag, label)) = SETTING_ACTIONS.iter().find(|item| item.0 == vk) else {
        return;
    };
    let enabled = !state.config.flag(flag);
    if flag == "UseClipboard" {
        state
            .config
            .put_number(0, "vSendKeyStepByStep", u32::from(!enabled));
    } else {
        state.config.put_number(0, flag, u32::from(enabled));
    }
    if flag == "vPasswordCompatibility" && !state.smoke {
        super::context::set_enabled(enabled);
    }
    state.config.refresh_options();
    state.composition.clear();
    state.temp_literal = false;
    state.temp_spelling = false;
    reference::sync(state);
    if !state.main.is_null() {
        state.queue_save();
    }
    toast::show_setting(state, label, enabled, vk);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ctrl_alt_v_reaches_the_actual_window_dispatcher_and_survives_busy_state() {
        use super::super::{input, APP_STATE};
        use jkeyboard::remap::{Context, PhysicalEvent, Remapper};
        use jkeyboard::shortcuts::parse_rules;
        use std::ptr::null_mut;
        unsafe {
            let instance = windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(null_mut());
            let window = CreateWindowExW(
                0,
                super::super::wide("STATIC").as_ptr(),
                super::super::wide("Action bridge regression").as_ptr(),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                200,
                120,
                null_mut(),
                null_mut(),
                instance,
                std::ptr::null(),
            );
            assert!(!window.is_null());
            SetWindowLongPtrW(
                window,
                GWLP_WNDPROC,
                super::super::wndproc as *const () as isize,
            );
            let mut state = State::new(instance, true);
            state.main = window;
            state.config.put_number(0, "vSendKeyStepByStep", 1);
            APP_STATE.with(|slot| *slot.borrow_mut() = Some(state));
            bind(window);
            let rules = parse_rules("Ctrl+Alt+V=ToggleClipboard\tall");
            let context = Context {
                window: 1,
                app: "editor.exe",
                modifiers: 3,
                enabled: true,
            };
            let mut mapper = Remapper::default();
            let key = PhysicalEvent {
                vk: 0x56,
                scan_code: 0,
                extended: false,
                release: false,
                injected: false,
                extra_info: 0,
            };
            assert!(mapper.handle(key, context, &rules, &mut input::Injector));
            // Simulate the nested settings loop consuming the posted message while
            // its state borrow is still active. The command must remain pending.
            APP_STATE.with(|slot| {
                let _busy = slot.borrow_mut();
                let mut msg = MSG::default();
                assert_ne!(
                    PeekMessageW(&mut msg, window, MESSAGE, MESSAGE, PM_REMOVE),
                    0
                );
                DispatchMessageW(&msg);
            });
            assert_eq!(PENDING.lock().unwrap().len(), 1);
            SendMessageW(window, WM_TIMER, RETRY_TIMER, 0);
            APP_STATE
                .with(|slot| assert!(slot.borrow().as_ref().unwrap().config.flag("UseClipboard")));
            assert!(mapper.handle(
                PhysicalEvent {
                    release: true,
                    ..key
                },
                context,
                &rules,
                &mut input::Injector
            ));
            assert!(mapper.handle(key, context, &rules, &mut input::Injector));
            let mut msg = MSG::default();
            assert_ne!(
                PeekMessageW(&mut msg, window, MESSAGE, MESSAGE, PM_REMOVE),
                0
            );
            DispatchMessageW(&msg);
            APP_STATE
                .with(|slot| assert!(!slot.borrow().as_ref().unwrap().config.flag("UseClipboard")));
            KillTimer(window, 1);
            bind(null_mut());
            APP_STATE.with(|slot| {
                slot.borrow_mut().take();
            });
            SetWindowLongPtrW(window, GWLP_WNDPROC, DefWindowProcW as *const () as isize);
            DestroyWindow(window);
        }
    }

    #[test]
    fn every_action_toggles_its_real_setting_and_clipboard_inverse_twice() {
        let mut state = State::new(std::ptr::null_mut(), true);
        for &(vk, _, flag, _) in SETTING_ACTIONS {
            let before = state.config.flag(flag);
            apply(&mut state, vk);
            assert_eq!(state.config.flag(flag), !before, "{flag}");
            apply(&mut state, vk);
            assert_eq!(state.config.flag(flag), before, "{flag}");
        }
    }
}
