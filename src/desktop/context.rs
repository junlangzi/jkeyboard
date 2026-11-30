use std::{
    mem::size_of,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
        Mutex,
    },
    thread,
    time::{Duration, Instant},
};
use windows::{
    core::Interface,
    Win32::{
        System::Com::{
            CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
            COINIT_MULTITHREADED,
        },
        UI::Accessibility::{CUIAutomation, CUIAutomation8, IUIAutomation, IUIAutomation2},
    },
};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{Input::Ime::ImmGetDefaultIMEWnd, WindowsAndMessaging::*},
};

static ENABLED: AtomicBool = AtomicBool::new(false);
static GENERATION: AtomicU64 = AtomicU64::new(0);
static RUNNING: AtomicBool = AtomicBool::new(false);
static SNAPSHOT: Mutex<Option<Snapshot>> = Mutex::new(None);
const FRESH: Duration = Duration::from_millis(700);

struct Snapshot {
    foreground: usize,
    measured: Instant,
    generation: u64,
    ime: bool,
    protected: Option<bool>,
}

pub fn start(password: bool) {
    if RUNNING.swap(true, Relaxed) {
        return;
    }
    set_enabled(password);
    if thread::Builder::new()
        .name("input-context".into())
        .spawn(run)
        .is_err()
    {
        RUNNING.store(false, Relaxed);
    }
}

pub fn set_enabled(enabled: bool) {
    if ENABLED.swap(enabled, Relaxed) != enabled {
        invalidate();
    }
}

pub fn stop() {
    RUNNING.store(false, Relaxed);
}

pub fn invalidate() {
    GENERATION.fetch_add(1, Relaxed);
}

fn automation() -> Option<IUIAutomation> {
    unsafe {
        if let Ok(found) =
            CoCreateInstance::<_, IUIAutomation2>(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)
        {
            let _ = found.SetConnectionTimeout(200);
            let _ = found.SetTransactionTimeout(250);
            found.cast().ok()
        } else {
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()
        }
    }
}

fn run() {
    let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    let mut access = None;
    while RUNNING.load(Relaxed) {
        let foreground = unsafe { GetForegroundWindow() };
        let generation = GENERATION.load(Relaxed);
        let ime = unsafe { ImmGetDefaultIMEWnd(foreground) };
        let mut status = 0;
        let ime_open = !ime.is_null()
            && unsafe {
                SendMessageTimeoutW(
                    ime,
                    WM_IME_CONTROL,
                    0x0005,
                    0,
                    SMTO_ABORTIFHUNG | SMTO_BLOCK,
                    20,
                    &mut status,
                ) != 0
            }
            && status != 0;
        let protected = if com && ENABLED.load(Relaxed) {
            let access = access.get_or_insert_with(automation);
            access.as_ref().and_then(|access| unsafe {
                let mut owning_pid = 0;
                GetWindowThreadProcessId(foreground, &mut owning_pid);
                let element = access.GetFocusedElement().ok()?;
                let same = owning_pid != 0 && element.CurrentProcessId().ok()? as u32 == owning_pid;
                if !same {
                    return None;
                }
                Some(element.CurrentIsPassword().ok()?.as_bool())
            })
        } else {
            None
        };
        if unsafe { GetForegroundWindow() } == foreground && generation == GENERATION.load(Relaxed)
        {
            if let Ok(mut slot) = SNAPSHOT.lock() {
                *slot = Some(Snapshot {
                    foreground: foreground as usize,
                    measured: Instant::now(),
                    generation,
                    ime: ime_open,
                    protected,
                });
            }
        }
        thread::sleep(Duration::from_millis(120));
    }
    drop(access);
    if com {
        unsafe {
            CoUninitialize();
        }
    }
}

fn native_password(thread: u32) -> Option<bool> {
    let mut gui = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..GUITHREADINFO::default()
    };
    if unsafe { GetGUIThreadInfo(thread, &mut gui) } == 0 || gui.hwndFocus.is_null() {
        return None;
    }
    let mut name = [0u16; 96];
    let len = unsafe { GetClassNameW(gui.hwndFocus, name.as_mut_ptr(), 96) }.max(0) as usize;
    let name = &name[..len];
    let starts = |expected: &str| {
        name.len() >= expected.len()
            && name.iter().zip(expected.bytes()).all(|(&wide, byte)| {
                u8::try_from(wide).is_ok_and(|x| x.eq_ignore_ascii_case(&byte))
            })
    };
    if (len == 4 && starts("Edit")) || starts("RichEdit") || starts("WindowsForms10.EDIT") {
        Some(unsafe { GetWindowLongPtrW(gui.hwndFocus, GWL_STYLE) } & ES_PASSWORD as isize != 0)
    } else {
        None
    }
}

// Unknown UI Automation state must not disable global keyboard shortcuts.
// Text composition still waits for a confirmed non-password context.
fn cached_password(foreground: HWND) -> Option<bool> {
    SNAPSHOT.try_lock().ok().and_then(|slot| {
        slot.as_ref()
            .filter(|snapshot| {
                snapshot.foreground == foreground as usize
                    && snapshot.generation == GENERATION.load(Relaxed)
                    && snapshot.measured.elapsed() < FRESH
            })
            .and_then(|snapshot| snapshot.protected)
    })
}

pub fn password_state(foreground: HWND, thread: u32, enabled: bool) -> Option<bool> {
    if let Some(native) = native_password(thread) {
        return Some(native);
    }
    if !enabled {
        return Some(false);
    }
    cached_password(foreground)
}

pub fn ime_open(foreground: HWND) -> bool {
    SNAPSHOT.try_lock().ok().is_some_and(|slot| {
        slot.as_ref().is_some_and(|snapshot| {
            snapshot.foreground == foreground as usize
                && snapshot.measured.elapsed() < FRESH
                && snapshot.ime
        })
    })
}
