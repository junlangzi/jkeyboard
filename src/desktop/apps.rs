use super::{advanced, input, reference, ui, wide, State};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    fs,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::*,
    System::Registry::*,
    UI::{
        Controls::*,
        Input::KeyboardAndMouse::{EnableWindow, SetActiveWindow, VK_ESCAPE},
        Shell::{SHGetFolderPathW, CSIDL_COMMON_PROGRAMS, CSIDL_PROGRAMS, SHGFP_TYPE_CURRENT},
        WindowsAndMessaging::*,
    },
};

const SEARCH: i32 = 8302;
const LIST: i32 = 8301;
const BROWSE: i32 = 8303;
const CHOOSE: i32 = 1;
const CANCEL: i32 = 2;

struct Scan {
    names: BTreeSet<String>,
    shortcuts: BTreeMap<String, (String, String)>,
    selected: BTreeSet<String>,
    visible: Vec<String>,
    result: Option<Vec<String>>,
}

thread_local! {static SCAN:RefCell<Option<Scan>>=const{RefCell::new(None)};}

fn valid_name(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".exe")
        && !name.contains([';', '!', '*'])
        && jkeyboard::shortcuts::valid_scope(name)
}

unsafe extern "system" fn running(window: HWND, arg: LPARAM) -> windows_sys::core::BOOL {
    if unsafe { IsWindowVisible(window) } != 0 {
        let apps = unsafe { &mut *(arg as *mut BTreeSet<String>) };
        let (name, _, _) = input::foreground_name(window);
        if valid_name(&name) {
            apps.insert(name);
        }
    }
    1
}

fn registered(root: HKEY, names: &mut BTreeSet<String>) {
    let path = wide(r"Software\Microsoft\Windows\CurrentVersion\App Paths");
    for view in [0, KEY_WOW64_32KEY, KEY_WOW64_64KEY] {
        let mut handle = null_mut();
        if unsafe {
            RegOpenKeyExW(
                root,
                path.as_ptr(),
                0,
                KEY_ENUMERATE_SUB_KEYS | view,
                &mut handle,
            )
        } != 0
        {
            continue;
        }
        for index in 0..4096 {
            let mut name = [0u16; 256];
            let mut size = name.len() as u32;
            let result = unsafe {
                RegEnumKeyExW(
                    handle,
                    index,
                    name.as_mut_ptr(),
                    &mut size,
                    null_mut(),
                    null_mut(),
                    null_mut(),
                    null_mut(),
                )
            };
            if result == 259 {
                break;
            }
            if result == 0 {
                let name = String::from_utf16_lossy(&name[..size as usize]).to_lowercase();
                if valid_name(&name) {
                    names.insert(name);
                }
            }
        }
        unsafe {
            RegCloseKey(handle);
        }
    }
}

fn scan_shortcuts() -> BTreeMap<String, (String, String)> {
    use windows::{
        core::{Interface, PCWSTR},
        Win32::{
            System::Com::{
                CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile,
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
            },
            UI::Shell::{IShellLinkW, ShellLink},
        },
    };

    fn visit(dir: &Path, depth: usize, apps: &mut BTreeMap<String, (String, String)>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if depth > 0 && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                visit(&path, depth - 1, apps);
            } else if path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"))
            {
                let source: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
                let target = unsafe {
                    (|| {
                        let link: IShellLinkW =
                            CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
                        link.cast::<IPersistFile>()?
                            .Load(PCWSTR(source.as_ptr()), Default::default())?;
                        let mut target = vec![0u16; 32768];
                        link.GetPath(&mut target, null_mut(), 0)?;
                        Ok::<_, windows::core::Error>(target)
                    })()
                };
                let Ok(target) = target else {
                    continue;
                };
                let end = target
                    .iter()
                    .position(|&unit| unit == 0)
                    .unwrap_or(target.len());
                let exe_path = PathBuf::from(std::ffi::OsString::from_wide(&target[..end]));
                let Some(exe) = exe_path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .filter(|name| valid_name(name))
                else {
                    continue;
                };
                if let Some(label) = path.file_stem().and_then(|name| name.to_str()) {
                    apps.entry(exe.to_lowercase())
                        .or_insert_with(|| (label.into(), exe.into()));
                }
            }
        }
    }

    let mut apps = BTreeMap::new();
    unsafe {
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
            return apps;
        }
        for folder in [CSIDL_PROGRAMS, CSIDL_COMMON_PROGRAMS] {
            let mut path = [0; 260];
            if SHGetFolderPathW(
                null_mut(),
                folder as i32,
                null_mut(),
                SHGFP_TYPE_CURRENT as u32,
                path.as_mut_ptr(),
            ) >= 0
            {
                let len = path.iter().position(|&u| u == 0).unwrap_or(path.len());
                visit(
                    Path::new(&std::ffi::OsString::from_wide(&path[..len])),
                    6,
                    &mut apps,
                );
            }
        }
        CoUninitialize();
    }
    apps
}

impl Scan {
    fn preserve(&mut self, window: HWND) {
        let list = unsafe { GetDlgItem(window, LIST) };
        for (i, name) in self.visible.iter().enumerate() {
            let chosen = unsafe {
                SendMessageW(list, LVM_GETITEMSTATE, i, LVIS_STATEIMAGEMASK as isize) as u32
            } >> 12;
            if chosen == 2 {
                self.selected.insert(name.clone());
            } else if chosen == 1 {
                self.selected.remove(name);
            }
        }
    }

    fn refresh(&mut self, window: HWND) {
        let mut field = [0u16; 256];
        let size = unsafe { GetDlgItemTextW(window, SEARCH, field.as_mut_ptr(), 256) } as usize;
        let match_text = String::from_utf16_lossy(&field[..size]).to_lowercase();
        let list = unsafe { GetDlgItem(window, LIST) };
        self.visible.clear();
        unsafe {
            SendMessageW(list, WM_SETREDRAW, 0, 0);
            SendMessageW(list, LVM_DELETEALLITEMS, 0, 0);
        }
        for name in &self.names {
            let (label, exe) = self
                .shortcuts
                .get(name)
                .map_or((name.as_str(), name.as_str()), |(label, exe)| {
                    (label.as_str(), exe.as_str())
                });
            if !name.contains(&match_text) && !label.to_lowercase().contains(&match_text) {
                continue;
            }
            let index = self.visible.len();
            advanced::row(list, index, &[label, exe], index);
            if self.selected.contains(name) {
                let item = LVITEMW {
                    state: 2 << 12,
                    stateMask: LVIS_STATEIMAGEMASK,
                    ..unsafe { std::mem::zeroed() }
                };
                unsafe {
                    SendMessageW(
                        list,
                        LVM_SETITEMSTATE,
                        index,
                        (&item as *const LVITEMW) as isize,
                    );
                }
            }
            self.visible.push(name.clone());
        }
        unsafe {
            SendMessageW(list, WM_SETREDRAW, 1, 0);
            windows_sys::Win32::Graphics::Gdi::InvalidateRect(list, std::ptr::null(), 1);
        }
    }
}

unsafe extern "system" fn procedure(window: HWND, message: u32, w: WPARAM, _l: LPARAM) -> LRESULT {
    match message {
        WM_INITDIALOG => 1,
        WM_COMMAND => {
            let id = (w & 0xffff) as i32;
            if id == CANCEL || id == CHOOSE {
                if id == CHOOSE {
                    SCAN.with(|slot| {
                        if let Some(state) = slot.borrow_mut().as_mut() {
                            state.preserve(window);
                            state.result = Some(state.selected.iter().cloned().collect());
                        }
                    });
                }
                unsafe {
                    DestroyWindow(window);
                }
            } else if id == BROWSE || (id == SEARCH && (w >> 16) as u32 == EN_CHANGE) {
                let browse = if id == BROWSE {
                    ui::choose_executables(window)
                } else {
                    Vec::new()
                };
                SCAN.with(|slot| {
                    if let Ok(mut slot) = slot.try_borrow_mut() {
                        if let Some(state) = slot.as_mut() {
                            state.preserve(window);
                            if !browse.is_empty() {
                                advanced::set(window, SEARCH, "");
                                for name in browse
                                    .iter()
                                    .filter_map(|path| path.file_name()?.to_str())
                                    .filter(|name| valid_name(name))
                                {
                                    let key = name.to_lowercase();
                                    state.names.insert(key.clone());
                                    state.selected.insert(key);
                                }
                            }
                            state.refresh(window);
                        }
                    }
                });
            }
            0
        }
        WM_CLOSE => {
            unsafe {
                DestroyWindow(window);
            };
            0
        }
        _ => 0,
    }
}

pub fn choose(
    state: &State,
    selected: impl Iterator<Item = String>,
    exclusions: bool,
) -> Option<Vec<String>> {
    let selected: BTreeSet<_> = selected
        .filter(|name| valid_name(name))
        .map(|name| name.to_lowercase())
        .collect();
    let mut names = selected.clone();
    let mut shortcuts = BTreeMap::new();
    let argument = (&mut names as *mut BTreeSet<String>) as LPARAM;
    if !state.smoke {
        registered(HKEY_CURRENT_USER, &mut names);
        registered(HKEY_LOCAL_MACHINE, &mut names);
        unsafe {
            EnumWindows(Some(running), argument);
        }
        shortcuts = scan_shortcuts();
        names.extend(shortcuts.keys().cloned());
    }
    SCAN.with(|slot| {
        *slot.borrow_mut() = Some(Scan {
            names,
            shortcuts,
            selected,
            visible: Vec::new(),
            result: None,
        });
    });
    let owner = state.ui_window();
    let window = unsafe {
        CreateDialogParamW(
            state.instance,
            8031_usize as *const u16,
            owner,
            Some(procedure),
            0,
        )
    };
    if window.is_null() {
        SCAN.with(|slot| slot.borrow_mut().take());
        return None;
    }
    reference::apply_template_geometry(window, state.ui_font(), state.reference_heading);
    let list = unsafe { GetDlgItem(window, LIST) };
    advanced::grid(list, &["Ứng dụng", "Tệp thực thi"], &[57, 43]);
    super::appearance::style_controls(state, window);
    unsafe {
        SendMessageW(
            list,
            LVM_SETEXTENDEDLISTVIEWSTYLE,
            LVS_EX_CHECKBOXES as usize,
            LVS_EX_CHECKBOXES as isize,
        );
        let mut bounds = RECT::default();
        let mut parent = RECT::default();
        GetWindowRect(window, &mut bounds);
        GetWindowRect(owner, &mut parent);
        let width = ((bounds.right - bounds.left) * 135 + 50) / 100;
        let height = ((bounds.bottom - bounds.top) * 135 + 50) / 100;
        SetWindowTextW(
            window,
            wide(if exclusions {
                "Quét App · Chọn ứng dụng loại trừ"
            } else {
                "Quét App · Chọn ứng dụng áp dụng"
            })
            .as_ptr(),
        );
        SetWindowPos(
            window,
            null_mut(),
            (parent.left + parent.right - width) / 2,
            (parent.top + parent.bottom - height) / 2,
            width,
            height,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        EnableWindow(owner, 0);
    }
    SCAN.with(|slot| {
        if let Some(scan) = slot.borrow_mut().as_mut() {
            scan.refresh(window);
        }
    });
    unsafe {
        if state.smoke {
            PostMessageW(window, WM_COMMAND, CHOOSE as usize, 0);
        } else {
            ShowWindow(window, SW_SHOWNORMAL);
        }
    }
    super::visual_test::modal(state, window, "app-scope");
    let mut msg = MSG::default();
    while unsafe { IsWindow(window) } != 0 {
        match unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) } {
            -1 => break,
            0 => {
                unsafe {
                    PostQuitMessage(msg.wParam as i32);
                }
                break;
            }
            _ => {
                if msg.message == WM_KEYDOWN && msg.wParam == usize::from(VK_ESCAPE) {
                    unsafe {
                        DestroyWindow(window);
                    }
                } else if unsafe { IsDialogMessageW(window, &msg) } == 0 {
                    unsafe {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
            }
        }
    }
    unsafe {
        EnableWindow(state.ui_window(), 1);
        if IsWindow(window) != 0 {
            DestroyWindow(window);
        }
        if !state.smoke {
            SetActiveWindow(state.ui_window());
            SetForegroundWindow(state.ui_window());
        }
    }
    SCAN.with(|slot| slot.borrow_mut().take().and_then(|entry| entry.result))
}
