// Custom-key matching must not wait for the settings thread or its RefCell borrow.
use super::{config::Profile, input, picker, State};
use jkeyboard::{
    remap::{Context, PhysicalEvent, Remapper},
    shortcuts::Rule,
};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    ptr::null_mut,
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc, Arc, Mutex, OnceLock,
    },
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*, System::Threading::GetCurrentThreadId, UI::WindowsAndMessaging::*,
};
const UPDATE: u32 = WM_APP + 150;
static RUNNING: AtomicUsize = AtomicUsize::new(0);
static RECEIVED: AtomicUsize = AtomicUsize::new(0);
static FILTERED: AtomicUsize = AtomicUsize::new(0);
static EPOCH: AtomicUsize = AtomicUsize::new(0);
static CONTROL: OnceLock<Mutex<Option<Controller>>> = OnceLock::new();
#[derive(Clone)]
struct Settings {
    rules: Vec<Rule>,
    own_rules: Vec<Rule>,
    profiles: BTreeMap<String, Profile>,
    enabled: bool,
    pause: u8,
    until: Option<Instant>,
    password: bool,
}
impl Settings {
    fn from_state(state: &State) -> Self {
        Self {
            rules: state.config.rules.clone(),
            own_rules: state
                .config
                .rules
                .iter()
                .filter(|rule| {
                    matches!(
                        rule.target.action(),
                        Some(jkeyboard::shortcuts::Action::ToggleSetting(_))
                    )
                })
                .cloned()
                .collect(),
            profiles: state.config.profiles.clone(),
            enabled: state.config.key_rules_on,
            pause: state.pause_mode,
            until: state.pause_until,
            password: state.config.flag("vPasswordCompatibility"),
        }
    }
    fn paused(&self) -> bool {
        self.pause != 0 && self.until.is_none_or(|time| time > Instant::now())
    }
}
struct Controller {
    thread: u32,
    settings: Arc<Mutex<Settings>>,
    join: std::thread::JoinHandle<()>,
}
struct HookState {
    settings: Settings,
    mapper: Remapper,
    window: HWND,
    app: String,
    pid: u32,
    thread: u32,
}
impl HookState {
    fn update_settings(&mut self, settings: Settings) {
        let rules_changed =
            self.settings.rules != settings.rules || self.settings.enabled != settings.enabled;
        self.settings = settings;
        // Keep consumed keys held across a setting change, including autorepeat.
        if rules_changed {
            self.mapper.reset();
        }
    }
    fn handle(
        &mut self,
        info: &KBDLLHOOKSTRUCT,
        foreground: HWND,
        modifiers: u8,
        output: &mut impl jkeyboard::remap::Output,
    ) -> bool {
        if foreground.is_null() {
            self.mapper.reset();
            return false;
        }
        if foreground != self.window {
            self.window = foreground;
            (self.app, self.pid, self.thread) = input::foreground_name(foreground);
            self.mapper.reset();
        }
        if self.settings.paused()
            || super::context::password_state(foreground, self.thread, self.settings.password)
                == Some(true)
        {
            self.mapper.reset();
            return false;
        }
        let enabled = self.settings.enabled
            && self
                .settings
                .profiles
                .get(&self.app)
                .is_none_or(|profile| profile.keys);
        let context = Context {
            window: foreground as usize,
            app: &self.app,
            modifiers,
            enabled,
        };
        self.mapper.handle(
            PhysicalEvent {
                vk: info.vkCode as u16,
                scan_code: info.scanCode as u16,
                extended: info.flags & LLKHF_EXTENDED != 0,
                release: info.flags & LLKHF_UP != 0,
                injected: false,
                extra_info: 0,
            },
            context,
            if self.pid == std::process::id() {
                &self.settings.own_rules
            } else {
                &self.settings.rules
            },
            output,
        )
    }
}
thread_local! { static HOOK: RefCell<Option<HookState>> = const { RefCell::new(None) }; }
pub fn running() -> bool {
    RUNNING.load(Ordering::Acquire) != 0
}
pub(super) fn receive_status() -> String {
    format!(
        "Nhận {}; lọc {}",
        RECEIVED.load(Ordering::Relaxed),
        FILTERED.load(Ordering::Relaxed)
    )
}
pub fn composition_epoch() -> usize {
    EPOCH.load(Ordering::Acquire)
}
pub fn publish(state: &State) {
    let Some(control) = CONTROL.get() else {
        return;
    };
    if let Ok(control) = control.lock() {
        if let Some(control) = control.as_ref() {
            if let Ok(mut settings) = control.settings.lock() {
                *settings = Settings::from_state(state);
            }
            unsafe {
                PostThreadMessageW(control.thread, UPDATE, 0, 0);
            }
        }
    }
}
pub fn stop() {
    let Some(control) = CONTROL.get() else {
        return;
    };
    let controller = control.lock().ok().and_then(|mut control| control.take());
    if let Some(controller) = controller {
        unsafe {
            PostThreadMessageW(controller.thread, WM_QUIT, 0, 0);
        }
        drop(controller.join);
    }
    RUNNING.store(0, Ordering::Release);
}
pub fn start(state: &State) {
    if state.smoke && !cfg!(test) {
        return;
    }
    stop();
    let settings = Arc::new(Mutex::new(Settings::from_state(state)));
    let worker_settings = settings.clone();
    let initial = Settings::from_state(state);
    let instance = state.instance as usize;
    let (ready, receiver) = mpsc::sync_channel(1);
    let Ok(join) = std::thread::Builder::new()
        .name("jkeyboard-remap-hook".into())
        .spawn(move || {
            let mut message = MSG::default();
            unsafe {
                PeekMessageW(&mut message, null_mut(), 0, 0, PM_NOREMOVE);
            }
            HOOK.with(|slot| {
                *slot.borrow_mut() = Some(HookState {
                    settings: initial,
                    mapper: Remapper::default(),
                    window: null_mut(),
                    app: String::new(),
                    pid: 0,
                    thread: 0,
                })
            });
            let hook = unsafe {
                SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), instance as HINSTANCE, 0)
            };
            let active = !hook.is_null();
            let thread = unsafe { GetCurrentThreadId() };
            if active {
                RUNNING.store(thread as usize, Ordering::Release);
            }
            let _ = ready.send((thread, active));
            if active {
                while unsafe { GetMessageW(&mut message, null_mut(), 0, 0) } > 0 {
                    if message.message == UPDATE {
                        if let Ok(settings) = worker_settings.lock() {
                            HOOK.with(|slot| {
                                if let Some(state) = slot.borrow_mut().as_mut() {
                                    state.update_settings(settings.clone());
                                }
                            });
                        }
                    } else {
                        unsafe {
                            TranslateMessage(&message);
                            DispatchMessageW(&message);
                        }
                    }
                }
                unsafe {
                    UnhookWindowsHookEx(hook);
                }
            }
            HOOK.with(|slot| slot.borrow_mut().take());
            let _ =
                RUNNING.compare_exchange(thread as usize, 0, Ordering::AcqRel, Ordering::Acquire);
        })
    else {
        return;
    };
    match receiver.recv_timeout(Duration::from_secs(2)) {
        Ok((thread, true)) => {
            if let Ok(mut control) = CONTROL.get_or_init(|| Mutex::new(None)).lock() {
                *control = Some(Controller {
                    thread,
                    settings,
                    join,
                });
            }
        }
        Ok((_, false)) => {
            let _ = join.join();
        }
        Err(_) => { /* The main hook remains available if worker startup fails. */ }
    }
}
unsafe extern "system" fn keyboard(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32
        && !picker::capturing()
        && RUNNING.load(Ordering::Acquire) == unsafe { GetCurrentThreadId() } as usize
    {
        let info = unsafe { &*(l as *const KBDLLHOOKSTRUCT) };
        if info.dwExtraInfo != 0x4f4b4355 {
            RECEIVED.fetch_add(1, Ordering::Relaxed);
            if info.flags & LLKHF_INJECTED != 0 || info.dwExtraInfo != 0 {
                FILTERED.fetch_add(1, Ordering::Relaxed);
            }
        }
        #[cfg(test)]
        let converted = KBDLLHOOKSTRUCT {
            flags: info.flags & !LLKHF_INJECTED,
            dwExtraInfo: 0,
            ..*info
        };
        #[cfg(test)]
        let info = if info.dwExtraInfo == 0x4a4b5453 {
            &converted
        } else {
            info
        };
        if info.vkCode < 256 && info.flags & LLKHF_INJECTED == 0 && info.dwExtraInfo == 0 {
            let handled = HOOK.with(|slot| {
                let Ok(mut slot) = slot.try_borrow_mut() else {
                    return false;
                };
                let Some(state) = slot.as_mut() else {
                    return false;
                };
                state.handle(
                    info,
                    unsafe { GetForegroundWindow() },
                    input::modifier_status(),
                    &mut input::Injector,
                )
            });
            if handled {
                EPOCH.fetch_add(1, Ordering::AcqRel);
                return 1;
            }
        }
    }
    unsafe { CallNextHookEx(null_mut(), code, w, l) }
}

#[cfg(test)]
mod tests {
    use super::super::APP_STATE;
    use super::*;
    #[derive(Default)]
    struct Capture(Vec<String>);
    impl jkeyboard::remap::Output for Capture {
        fn send(&mut self, chord: &jkeyboard::shortcuts::Chord) -> bool {
            self.0.push(chord.label());
            true
        }
        fn replay(&mut self, events: &[PhysicalEvent]) -> usize {
            events.len()
        }
    }
    #[test]
    fn own_settings_window_accepts_toggles_but_not_keyboard_replacements() {
        let mut state = State::new(null_mut(), true);
        state.config.rules = jkeyboard::shortcuts::parse_rules(
            "Ctrl+Alt+V=ToggleClipboard\tall\nCtrl+Alt+F=F5\tall",
        );
        state.config.key_rules_on = true;
        state.config.profiles.clear();
        state.config.put_number(0, "vPasswordCompatibility", 0);
        let mut hook = HookState {
            settings: Settings::from_state(&state),
            mapper: Remapper::default(),
            window: 1usize as HWND,
            app: "jkeyboard.exe".into(),
            pid: std::process::id(),
            thread: u32::MAX,
        };
        let mut output = Capture::default();
        let key = KBDLLHOOKSTRUCT {
            vkCode: 0x56,
            ..unsafe { std::mem::zeroed() }
        };
        assert!(hook.handle(&key, 1usize as HWND, 3, &mut output));
        assert!(hook.handle(
            &KBDLLHOOKSTRUCT {
                flags: LLKHF_UP,
                ..key
            },
            1usize as HWND,
            3,
            &mut output
        ));
        assert!(!hook.handle(
            &KBDLLHOOKSTRUCT {
                vkCode: 0x46,
                ..key
            },
            1usize as HWND,
            3,
            &mut output
        ));
        assert_eq!(output.0, ["ToggleClipboard"]);
    }

    #[test]
    fn settings_update_preserves_consumed_key_until_release() {
        let mut state = State::new(null_mut(), true);
        state.config.rules = jkeyboard::shortcuts::parse_rules("F8=ToggleSpelling\tall");
        state.config.key_rules_on = true;
        state.config.profiles.clear();
        state.config.put_number(0, "vPasswordCompatibility", 0);
        let mut hook = HookState {
            settings: Settings::from_state(&state),
            mapper: Remapper::default(),
            window: 1usize as HWND,
            app: "editor.exe".into(),
            pid: 0,
            thread: u32::MAX,
        };
        let mut output = Capture::default();
        let key = KBDLLHOOKSTRUCT {
            vkCode: 0x77,
            ..unsafe { std::mem::zeroed() }
        };
        assert!(hook.handle(&key, 1usize as HWND, 0, &mut output));
        hook.update_settings(Settings::from_state(&state));
        assert!(hook.handle(&key, 1usize as HWND, 0, &mut output));
        assert_eq!(output.0, ["ToggleSpelling"]);
        let up = KBDLLHOOKSTRUCT {
            flags: LLKHF_UP,
            ..key
        };
        assert!(hook.handle(&up, 1usize as HWND, 0, &mut output));
        assert!(hook.handle(&key, 1usize as HWND, 0, &mut output));
        assert_eq!(output.0, ["ToggleSpelling", "ToggleSpelling"]);
    }

    #[test]
    fn remapping_is_independent_of_a_settings_state_borrow() {
        let mut state = State::new(null_mut(), true);
        state.config.rules =
            jkeyboard::shortcuts::parse_rules("Alt+5=F5\tall\nCtrl+PageUp=PageDown\tall\n");
        state.config.key_rules_on = true;
        state.config.profiles.clear();
        state.config.put_number(0, "vPasswordCompatibility", 0);
        let mut hook = HookState {
            settings: Settings::from_state(&state),
            mapper: Remapper::default(),
            window: 1usize as HWND,
            app: "editor.exe".into(),
            pid: 0,
            thread: u32::MAX,
        };
        let mut output = Capture::default();
        APP_STATE.with(|slot| {
            let _settings = slot.borrow_mut();
            for (key, modifiers, flags) in [(0x35, 2, 0), (0x21, 1, LLKHF_EXTENDED)] {
                let down = KBDLLHOOKSTRUCT {
                    vkCode: key,
                    flags,
                    ..unsafe { std::mem::zeroed() }
                };
                assert!(hook.handle(&down, 1usize as HWND, modifiers, &mut output));
                let up = KBDLLHOOKSTRUCT {
                    flags: flags | LLKHF_UP,
                    ..down
                };
                assert!(hook.handle(&up, 1usize as HWND, modifiers, &mut output));
            }
        });
        assert_eq!(output.0, ["F5", "PageDown"]);
        hook.settings.enabled = false;
        let key = KBDLLHOOKSTRUCT {
            vkCode: 0x35,
            ..unsafe { std::mem::zeroed() }
        };
        assert!(!hook.handle(&key, 1usize as HWND, 2, &mut output));
    }
}
