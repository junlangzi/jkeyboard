use super::wide;
use jkeyboard::{
    backup::{self, Entry},
    codec::Encoding,
    macros::Macros,
    profile::RememberedModes,
    shortcuts::{self, Rule},
    typing::{Method, Options},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
};
use windows_sys::Win32::Storage::FileSystem::{
    MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
};

const LEGACY_DEFAULT_HOTKEY: u32 = 0x7a000206;

pub fn hotkey_vk(value: u32) -> u32 {
    let vk = value & 0xff;
    if vk == 6 && value >> 24 == 0x7a {
        0x7a
    } else {
        vk
    }
}

pub fn has_primary(vk: u32) -> bool {
    (8..0xfe).contains(&vk)
}

pub fn hotkey_modifiers(value: u32) -> u8 {
    let bits = ((value >> 8) & 0xf) as u8;
    (bits & 3) | ((bits & 4) << 1) | ((bits & 8) >> 1)
}

pub const FLAGS: &[(u16, &str, &str, bool)] = &[
    (
        51,
        "vPasswordCompatibility",
        "Tương thích với Password",
        false,
    ),
    (30, "vCheckSpelling", "Kiểm tra chính tả", true),
    (
        31,
        "vRestoreIfWrongSpelling",
        "Khôi phục phím khi sai chính tả",
        true,
    ),
    (32, "vUseModernOrthography", "Vị trí dấu kiểu oà, uý", false),
    (33, "vUpperCaseFirstChar", "Viết hoa chữ cái đầu câu", false),
    (34, "vQuickTelex", "Gõ nhanh phụ âm lặp", false),
    (
        35,
        "vAllowConsonantZFWJ",
        "Cho phép z, f, w, j làm phụ âm đầu",
        false,
    ),
    (36, "vQuickStartConsonant", "Gõ nhanh phụ âm đầu", false),
    (37, "vQuickEndConsonant", "Gõ nhanh phụ âm cuối", false),
    (
        38,
        "vUseSmartSwitchKey",
        "Ghi nhớ ngôn ngữ theo ứng dụng",
        true,
    ),
    (39, "vRememberCode", "Ghi nhớ bảng mã theo ứng dụng", true),
    (40, "vUseMacro", "Bật gõ tắt", true),
    (
        41,
        "vUseMacroInEnglishMode",
        "Gõ tắt cả khi dùng tiếng Anh",
        false,
    ),
    (42, "vAutoCapsMacro", "Viết hoa theo chữ gõ tắt", false),
    (43, "vRunWithWindows", "Khởi động cùng Windows", false),
    (44, "vShowOnStartUp", "Mở cài đặt khi khởi động", true),
    (
        45,
        "InteractionSound",
        "Bật tiếng khi chuyển ngôn ngữ",
        false,
    ),
    (46, "vTempOffSpelling", "Tạm bỏ chính tả với Ctrl", false),
    (
        48,
        "vFixRecommendBrowser",
        "Sửa gợi ý trên trình duyệt",
        false,
    ),
    (49, "vFixChromiumBrowser", "Tương thích Chromium", false),
    (50, "UseClipboard", "Gửi văn bản bằng Clipboard", false),
    (47, "vTempOffOpenKey", "Tạm ngừng bộ gõ với Alt", false),
];

type Key = (u32, Vec<u16>);

#[derive(Clone, Copy)]
pub struct Profile {
    pub language: Option<bool>,
    pub method: Option<Method>,
    pub keys: bool,
}

pub struct Config {
    entries: BTreeMap<Key, Entry>,
    pub location: PathBuf,
    pub opts: Options,
    pub vietnamese: bool,
    pub entries_for_macros: Macros,
    pub rules: Vec<Rule>,
    pub key_rules_on: bool,
    pub profiles: BTreeMap<String, Profile>,
    pub remembered: RememberedModes,
    pub hotkey: u32,
}

impl Config {
    pub fn load() -> Self {
        #[cfg(feature = "store")]
        {
            let location = super::store::config_directory().join("config.jlzcfg");
            let entries = read_config(&location).unwrap_or_default();
            let mut config = Self::new(location, entries);
            config.put_number(0, "vRunAsAdmin", 0);
            if let Ok(enabled) = super::store::startup_enabled() {
                config.put_number(0, "vRunWithWindows", u32::from(enabled));
            }
            return config;
        }
        #[cfg(not(feature = "store"))]
        {
            let directory = std::env::var_os("APPDATA")
                .map(PathBuf::from)
                .or_else(|| {
                    std::env::current_exe()
                        .ok()
                        .and_then(|path| path.parent().map(Path::to_path_buf))
                })
                .unwrap_or_else(|| PathBuf::from("."));
            let location = directory.join("Jkeyboard").join("config.jlzcfg");
            let entries = if location.exists() {
                read_config(&location).unwrap_or_default()
            } else {
                // Read the previous Rust release only when the new profile does not exist.
                read_config(&directory.join("Junkeyboard").join("config.jlzcfg"))
                    .unwrap_or_default()
            };
            Self::new(location, entries)
        }
    }

    fn new(location: PathBuf, entries: Vec<Entry>) -> Self {
        let mut result = Self {
            entries: entries
                .into_iter()
                .map(|item| ((item.area, item.name.clone()), item))
                .collect(),
            location,
            opts: Options::default(),
            vietnamese: true,
            entries_for_macros: Macros::new(Encoding::Unicode),
            rules: Vec::new(),
            key_rules_on: true,
            profiles: BTreeMap::new(),
            remembered: RememberedModes::default(),
            hotkey: LEGACY_DEFAULT_HOTKEY,
        };
        result.refresh_options();
        result.entries_for_macros = result
            .get(0, "macroData")
            .and_then(|entry| Macros::decode(&entry.data, result.opts.encoding))
            .unwrap_or_else(|| Macros::new(result.opts.encoding));
        result.remembered = result
            .get(0, "smartSwitchKey")
            .and_then(|entry| RememberedModes::decode(&entry.data))
            .unwrap_or_default();
        let profiles = result.string(2, "Profiles");
        result.profiles = parse_profiles(&profiles).unwrap_or_default();
        result.rules = shortcuts::parse_rules(&result.string(1, "Rules"));
        result.key_rules_on = result.number(1, "Enabled", 1) != 0;
        result.hotkey = result.number(0, "vSwitchKeyStatus", LEGACY_DEFAULT_HOTKEY);
        result
    }

    fn get(&self, area: u32, name: &str) -> Option<&Entry> {
        self.entries.get(&(area, name.encode_utf16().collect()))
    }

    pub fn number(&self, area: u32, name: &str, default: u32) -> u32 {
        self.get(area, name)
            .filter(|item| item.kind == 4)
            .and_then(|item| item.data.as_slice().try_into().ok())
            .map(u32::from_le_bytes)
            .unwrap_or(default)
    }

    pub fn string(&self, area: u32, name: &str) -> String {
        let Some(entry) = self.get(area, name).filter(|item| item.kind == 1) else {
            return String::new();
        };
        let units: Vec<_> = entry
            .data
            .chunks_exact(2)
            .map(|x| u16::from_le_bytes([x[0], x[1]]))
            .take_while(|&x| x != 0)
            .collect();
        String::from_utf16_lossy(&units)
    }

    fn update(&mut self, area: u32, name: &str, kind: u32, data: Vec<u8>) {
        let name: Vec<_> = name.encode_utf16().collect();
        self.entries.insert(
            (area, name.clone()),
            Entry {
                area,
                kind,
                name,
                data,
            },
        );
    }

    pub fn put_number(&mut self, area: u32, name: &str, number: u32) {
        self.update(area, name, 4, number.to_le_bytes().to_vec());
    }

    pub fn put_string(&mut self, area: u32, name: &str, string: &str) {
        let units = string
            .encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect();
        self.update(area, name, 1, units);
    }

    pub fn ui_flag(&self, name: &str, default: bool) -> bool {
        self.number(2, name, u32::from(default)) != 0
    }

    pub fn flag(&self, name: &str) -> bool {
        if super::STORE_BUILD && name == "vRunAsAdmin" {
            return false;
        }
        if name == "UseClipboard" {
            return self.number(0, "vSendKeyStepByStep", 1) == 0;
        }
        if name == "InteractionSound" {
            return self.ui_flag("UISoundEnabled", false);
        }
        let default = if name == "vFixRecommendBrowser" || name == "vOtherLanguage" {
            true
        } else {
            FLAGS
                .iter()
                .find(|item| item.1 == name)
                .is_some_and(|item| item.3)
        };
        self.number(0, name, default as u32) != 0
    }

    pub fn refresh_options(&mut self) {
        self.vietnamese = self.number(0, "vLanguage", 1) != 0;
        self.opts = Options {
            method: Method::ALL
                .get(self.number(0, "vInputType", 0) as usize)
                .copied()
                .unwrap_or_default(),
            encoding: Encoding::try_from(self.number(0, "vCodeTable", 0) as usize)
                .unwrap_or(Encoding::Unicode),
            modern: self.flag("vUseModernOrthography"),
            spelling: self.flag("vCheckSpelling"),
            restore: self.flag("vRestoreIfWrongSpelling"),
            uppercase: self.flag("vUpperCaseFirstChar"),
            extra_initials: self.flag("vAllowConsonantZFWJ"),
            quick_telex: self.flag("vQuickTelex"),
            quick_start: self.flag("vQuickStartConsonant"),
            quick_end: self.flag("vQuickEndConsonant"),
        };
    }

    fn snapshot(&mut self) -> io::Result<Vec<u8>> {
        let macro_bytes = self
            .entries_for_macros
            .encode()
            .ok_or_else(|| io::Error::other("Gõ tắt quá giới hạn."))?;
        self.update(0, "macroData", 3, macro_bytes);
        let modes = self
            .remembered
            .encode()
            .ok_or_else(|| io::Error::other("Quá nhiều ứng dụng được ghi nhớ."))?;
        self.update(0, "smartSwitchKey", 3, modes);
        let entries: Vec<_> = self.entries.values().cloned().collect();
        backup::encode(&entries).ok_or_else(|| io::Error::other("Dữ liệu cấu hình không hợp lệ."))
    }

    pub fn save(&mut self) -> io::Result<()> {
        let contents = self.snapshot()?;
        atomic_write(&self.location, &contents)
    }

    pub fn export(&mut self, path: &Path) -> io::Result<()> {
        atomic_write(path, &self.snapshot()?)
    }

    pub fn import(&mut self, path: &Path) -> io::Result<()> {
        self.replace(read_config(path)?)
    }

    pub fn replace(&mut self, entries: Vec<Entry>) -> io::Result<()> {
        let mut replacement = Self::new(self.location.clone(), entries);
        // Startup registrations belong to the current EXE and account.
        replacement.put_number(
            0,
            "vRunWithWindows",
            u32::from(self.flag("vRunWithWindows")),
        );
        replacement.put_number(0, "vRunAsAdmin", u32::from(self.flag("vRunAsAdmin")));
        replacement.save()?;
        *self = replacement;
        Ok(())
    }
}

fn read_config(path: &Path) -> io::Result<Vec<Entry>> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take((backup::MAX_FILE_SIZE + 1) as u64)
        .read_to_end(&mut bytes)?;
    backup::decode(&bytes).ok_or_else(|| io::Error::other("Tệp sao lưu JLZCFG1 không hợp lệ."))
}

pub fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let directory = path
        .parent()
        .ok_or_else(|| io::Error::other("Đường dẫn không hợp lệ."))?;
    if !directory.as_os_str().is_empty() {
        fs::create_dir_all(directory)?;
    }
    let mut temporary = path.as_os_str().to_os_string();
    temporary.push(format!(".{}.tmp", std::process::id()));
    let temporary = PathBuf::from(temporary);
    let mut output = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&temporary)?;
    let result = (|| {
        output.write_all(bytes)?;
        output.sync_all()?;
        drop(output);
        let a: Vec<_> = temporary.as_os_str().encode_wide().chain([0]).collect();
        let b: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
        if unsafe {
            MoveFileExW(
                a.as_ptr(),
                b.as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

pub fn parse_profiles(text: &str) -> Option<BTreeMap<String, Profile>> {
    let mut profiles = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        let mut terms = line.split('\t');
        let name = terms.next()?.trim().to_lowercase();
        let language: i8 = terms.next()?.trim().parse().ok()?;
        let method: i8 = terms.next()?.trim().parse().ok()?;
        let keys: u8 = terms.next()?.trim().parse().ok()?;
        if terms.next().is_some()
            || !name.ends_with(".exe")
            || !shortcuts::valid_scope(&name)
            || name.contains([';', '!', '*'])
            || !seen.insert(name.clone())
            || keys > 1
            || profiles.len() >= 128
        {
            return None;
        }
        let language = match language {
            -1 => None,
            0 => Some(false),
            1 => Some(true),
            _ => return None,
        };
        let method = match method {
            -1 => None,
            0..=3 => Some(Method::ALL[method as usize]),
            _ => return None,
        };
        profiles.insert(
            name,
            Profile {
                language,
                method,
                keys: keys != 0,
            },
        );
    }
    Some(profiles)
}

pub fn startup(set: bool, admin: bool) -> io::Result<()> {
    #[cfg(feature = "store")]
    {
        let _ = admin;
        return super::store::startup(set);
    }
    #[cfg(not(feature = "store"))]
    super::startup::configure(set, admin)
}

#[cfg_attr(feature = "store", allow(dead_code))]
pub(super) fn startup_registry(set: bool) -> io::Result<()> {
    use windows_sys::Win32::System::Registry::*;
    let mut key = std::ptr::null_mut();
    let path = wide(r"Software\Microsoft\Windows\CurrentVersion\Run");
    let name = wide("Jkeyboard");
    let result =
        unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, KEY_SET_VALUE, &mut key) };
    if !set && result == windows_sys::Win32::Foundation::ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    if result != 0 {
        return Err(io::Error::from_raw_os_error(result as i32));
    }
    let result = if set {
        let executable = std::env::current_exe();
        match executable {
            Ok(path) => {
                let launch =
                    super::msix::startup_command(&path, super::startup::USER_STARTUP_ARGUMENTS);
                let command: Vec<u16> =
                    format!("\"{}\" {}", launch.executable.display(), launch.arguments)
                        .encode_utf16()
                        .chain([0])
                        .collect();
                unsafe {
                    RegSetValueExW(
                        key,
                        name.as_ptr(),
                        0,
                        REG_SZ,
                        command.as_ptr().cast(),
                        (command.len() * 2) as u32,
                    )
                }
            }
            Err(error) => {
                unsafe { RegCloseKey(key) };
                return Err(error);
            }
        }
    } else {
        let code = unsafe { RegDeleteValueW(key, name.as_ptr()) };
        if code == 2 {
            0
        } else {
            code
        }
    };
    unsafe { RegCloseKey(key) };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(result as i32))
    }
}
pub fn legacy_entries() -> io::Result<Vec<Entry>> {
    let directory = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .ok_or_else(|| io::Error::other("Không tìm thấy thư mục cài đặt."))?;
    read_config(&directory.join("Junkeyboard").join("config.jlzcfg"))
}

pub fn desktop_shortcut(enabled: bool) -> io::Result<()> {
    if super::STORE_BUILD {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "Bản Store dùng lối tắt trong Start Menu do Windows quản lý.",
        ));
    }
    use windows::core::Interface;
    use windows::{
        core::PCWSTR,
        Win32::{
            System::Com::{
                CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile,
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
            },
            UI::Shell::{IShellLinkW, ShellLink},
        },
    };
    use windows_sys::Win32::UI::Shell::{
        SHGetFolderPathW, CSIDL_DESKTOPDIRECTORY, SHGFP_TYPE_CURRENT,
    };
    if !enabled {
        return Ok(());
    }
    let executable = std::env::current_exe()?;
    let mut desktop = [0u16; 260];
    let result = unsafe {
        SHGetFolderPathW(
            std::ptr::null_mut(),
            CSIDL_DESKTOPDIRECTORY as i32,
            std::ptr::null_mut(),
            SHGFP_TYPE_CURRENT as u32,
            desktop.as_mut_ptr(),
        )
    };
    if result < 0 {
        return Err(io::Error::other("Không tìm được thư mục Desktop."));
    }
    let end = desktop
        .iter()
        .position(|&x| x == 0)
        .unwrap_or(desktop.len());
    use std::os::windows::ffi::OsStringExt;
    let file = PathBuf::from(std::ffi::OsString::from_wide(&desktop[..end])).join("Jkeyboard.lnk");
    if file.exists() {
        return Ok(());
    }
    let link: Vec<_> = file.as_os_str().encode_wide().chain([0]).collect();
    let launch = super::msix::shortcut_command(&executable);
    let target: Vec<_> = launch
        .executable
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect();
    let arguments = wide(&launch.arguments);
    let icon: Vec<_> = executable.as_os_str().encode_wide().chain([0]).collect();
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED)
            .ok()
            .map_err(|error| io::Error::other(error.to_string()))?;
        let saved = (|| {
            let shortcut: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            shortcut.SetPath(PCWSTR(target.as_ptr()))?;
            if !launch.arguments.is_empty() {
                shortcut.SetArguments(PCWSTR(arguments.as_ptr()))?;
            }
            shortcut.SetIconLocation(PCWSTR(icon.as_ptr()), 0)?;
            let persist: IPersistFile = shortcut.cast()?;
            persist.Save(PCWSTR(link.as_ptr()), true)
        })();
        CoUninitialize();
        saved.map_err(|error| io::Error::other(error.to_string()))
    }
}
