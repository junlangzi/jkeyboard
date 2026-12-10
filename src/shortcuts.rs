include!("key_names.rs");

/// Stable virtual action IDs, persisted as names in custom-key rules.
pub const SETTING_ACTIONS: &[(u16, &str, &str, &str)] = &[
    (
        0x110,
        "ToggleModernOrthography",
        "vUseModernOrthography",
        "Đặt dấu oà, uý",
    ),
    (
        0x111,
        "ToggleBrowserFix",
        "vFixRecommendBrowser",
        "Sửa lỗi gợi ý (trình duyệt, Excel)",
    ),
    (
        0x112,
        "ToggleSentenceCaps",
        "vUpperCaseFirstChar",
        "Viết hoa chữ cái đầu câu",
    ),
    (
        0x113,
        "ToggleSmartSwitch",
        "vUseSmartSwitchKey",
        "Loại trừ ứng dụng thông minh",
    ),
    (
        0x114,
        "ToggleRememberEncoding",
        "vRememberCode",
        "Tự ghi nhớ bảng mã theo ứng dụng",
    ),
    (
        0x115,
        "ToggleOtherLanguages",
        "vOtherLanguage",
        "Cho phép gõ trong các ngôn ngữ khác",
    ),
    (
        0x116,
        "ToggleSpelling",
        "vCheckSpelling",
        "Kiểm tra chính tả",
    ),
    (
        0x117,
        "ToggleRestoreSpelling",
        "vRestoreIfWrongSpelling",
        "Tự khôi phục phím với từ sai",
    ),
    (
        0x118,
        "ToggleInitialZWJF",
        "vAllowConsonantZFWJ",
        "Cho phép z w j f làm phụ âm đầu",
    ),
    (
        0x119,
        "ToggleCtrlSpelling",
        "vTempOffSpelling",
        "Tạm tắt chính tả bằng phím Ctrl",
    ),
    (
        0x11a,
        "ToggleAltPause",
        "vTempOffOpenKey",
        "Tạm tắt Jkeyboard bằng phím Alt",
    ),
    (
        0x11b,
        "TogglePasswordCompatibility",
        "vPasswordCompatibility",
        "Tương thích với Password",
    ),
    (
        0x11c,
        "ToggleClipboard",
        "UseClipboard",
        "Dùng clipboard để gửi phím",
    ),
];

const MODIFIERS: [(&str, u16); 4] = [
    ("Ctrl", 0xa2),
    ("Alt", 0xa4),
    ("Shift", 0xa0),
    ("Win", 0x5b),
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Key {
    pub vk: u16,
    pub numpad_enter: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Chord {
    pub modifiers: u8,
    pub keys: Vec<Key>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    BrightnessDown,
    BrightnessUp,
    ToggleSetting(u16),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct KeyEvent {
    pub key: Key,
    pub release: bool,
}

impl Chord {
    pub fn parse(text: &str) -> Option<Self> {
        let compact: String = text
            .chars()
            .filter(|letter| !letter.is_whitespace())
            .collect();
        let mut chord = Self {
            modifiers: 0,
            keys: Vec::new(),
        };
        for part in compact.split('+') {
            if let Some(index) = MODIFIERS
                .iter()
                .position(|(name, _)| part.eq_ignore_ascii_case(name))
            {
                let bit = 1 << index;
                if chord.modifiers & bit != 0 {
                    return None;
                }
                chord.modifiers |= bit;
                continue;
            }
            let upper = part.to_ascii_uppercase();
            let (vk, numpad_enter) = match upper.as_bytes() {
                [letter] if letter.is_ascii_alphanumeric() => (u16::from(*letter), false),
                [b'F', tail @ ..]
                    if !tail.is_empty()
                        && tail.len() <= 2
                        && tail.iter().all(u8::is_ascii_digit) =>
                {
                    let function = upper[1..].parse::<u16>().ok()?;
                    if !(1..=24).contains(&function) {
                        return None;
                    }
                    (0x6f + function, false)
                }
                _ => {
                    let &(_, vk, numpad_enter) = NAMED
                        .iter()
                        .find(|(name, _, _)| part.eq_ignore_ascii_case(name))?;
                    (vk, numpad_enter)
                }
            };
            let key = Key { vk, numpad_enter };
            if chord.keys.contains(&key) {
                return None;
            }
            chord.keys.push(key);
        }
        if chord.keys.is_empty()
            || (chord.keys.iter().any(|key| key.vk >= 0x100)
                && (chord.keys.len() != 1 || chord.modifiers != 0))
        {
            return None;
        }
        Some(chord)
    }

    pub fn label(&self) -> String {
        let mut fields = Vec::new();
        for (index, (name, _)) in MODIFIERS.iter().enumerate() {
            if self.modifiers & (1 << index) != 0 {
                fields.push((*name).into());
            }
        }
        for key in &self.keys {
            let label = if (0x70..=0x87).contains(&key.vk) {
                format!("F{}", key.vk - 0x6f)
            } else if let Some(&(name, _, _)) = NAMED
                .iter()
                .find(|(_, vk, numpad)| *vk == key.vk && *numpad == key.numpad_enter)
            {
                name.into()
            } else {
                String::from_utf16_lossy(&[key.vk])
            };
            fields.push(label);
        }
        fields.join("+")
    }

    pub fn action(&self) -> Option<Action> {
        match self.keys.as_slice() {
            [Key { vk: 0x100, .. }] => Some(Action::BrightnessDown),
            [Key { vk: 0x101, .. }] => Some(Action::BrightnessUp),
            [Key { vk, .. }] if SETTING_ACTIONS.iter().any(|item| item.0 == *vk) => {
                Some(Action::ToggleSetting(*vk))
            }
            _ => None,
        }
    }

    pub fn display_label(&self) -> String {
        if let Some(Action::ToggleSetting(vk)) = self.action() {
            if let Some(item) = SETTING_ACTIONS.iter().find(|item| item.0 == vk) {
                return format!("Bật/tắt: {}", item.3);
            }
        }
        self.label()
    }

    pub fn events(&self) -> Option<Vec<KeyEvent>> {
        if self.action().is_some() {
            return None;
        }
        let ordered: Vec<_> = MODIFIERS
            .iter()
            .enumerate()
            .filter(|(index, _)| self.modifiers & (1 << index) != 0)
            .map(|(_, &(_, vk))| Key {
                vk,
                numpad_enter: false,
            })
            .chain(self.keys.iter().copied())
            .collect();
        Some(
            ordered
                .iter()
                .map(|&key| KeyEvent {
                    key,
                    release: false,
                })
                .chain(
                    ordered
                        .iter()
                        .rev()
                        .map(|&key| KeyEvent { key, release: true }),
                )
                .collect(),
        )
    }
}

pub fn valid_scope(scope: &str) -> bool {
    if scope.is_empty() || scope.eq_ignore_ascii_case("all") {
        return true;
    }
    if scope.encode_utf16().count() > 512
        || scope.contains(['\t', '\r', '\n', '\\', '/', ':', '?', '<', '>', '|', '"'])
    {
        return false;
    }
    scope.split(';').all(|part| {
        let part = part.trim();
        let token = part.strip_prefix('!').unwrap_or(part);
        token == "*"
            || (token.encode_utf16().count() >= 5
                && token.to_ascii_lowercase().ends_with(".exe")
                && !token.contains('*'))
    })
}

pub fn matches_scope(scope: &str, app: &str) -> bool {
    if scope.is_empty() || scope == "*" || scope.eq_ignore_ascii_case("all") {
        return true;
    }
    let mut positive = false;
    let mut matched = false;
    for token in scope.split_terminator(';').map(str::trim) {
        if let Some(exclusion) = token.strip_prefix('!') {
            if exclusion == "*" || exclusion.eq_ignore_ascii_case(app) {
                return false;
            }
        } else {
            positive = true;
            matched |= token == "*" || token.eq_ignore_ascii_case(app);
        }
    }
    !positive || matched
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Rule {
    pub source: Chord,
    pub target: Chord,
    pub scope: String,
}

pub fn parse_rules(input: &str) -> Vec<Rule> {
    input
        .split('\0')
        .next()
        .unwrap_or("")
        .split('\n')
        .filter_map(|line| {
            let (pair, scope) = line.split_once('\t').unwrap_or((line, ""));
            let (source, target) = pair.split_once('=')?;
            let (source, target) = (Chord::parse(source)?, Chord::parse(target)?);
            (source.action().is_none() && source != target && valid_scope(scope)).then(|| Rule {
                source,
                target,
                scope: scope.into(),
            })
        })
        .take(128)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setting_actions_round_trip_and_cannot_be_physical_source_chords() {
        for &(vk, name, _, label) in SETTING_ACTIONS {
            let chord = Chord::parse(name).unwrap();
            assert_eq!(chord.action(), Some(Action::ToggleSetting(vk)));
            assert_eq!(Chord::parse(&chord.label()), Some(chord.clone()));
            assert!(chord.display_label().contains(label));
            assert!(chord.events().is_none());
            assert!(Chord::parse(&format!("Ctrl+{name}")).is_none());
            assert!(Chord::parse(&format!("{name}+A")).is_none());
            assert!(parse_rules(&format!("{name}=F5\tall")).is_empty());
            let rule = parse_rules(&format!("Alt+F8={name}\tall"));
            assert_eq!(rule.len(), 1);
            assert_eq!(rule[0].target, chord);
        }
    }

    #[test]
    fn multi_key_chords_keep_press_and_release_order() {
        let chord = Chord::parse("Ctrl + a + c").unwrap();
        assert_eq!(chord.label(), "Ctrl+A+C");
        let events = chord.events().unwrap();
        assert_eq!(events.len(), 6);
        assert_eq!(
            events.iter().map(|event| event.key.vk).collect::<Vec<_>>(),
            [0xa2, 65, 67, 67, 65, 0xa2]
        );
        assert_eq!(
            events.iter().map(|event| event.release).collect::<Vec<_>>(),
            [false, false, false, true, true, true]
        );
        assert_eq!(Chord::parse("NumEnter").unwrap().keys[0].vk, 13);
        assert_ne!(Chord::parse("NumEnter"), Chord::parse("Enter"));
        assert!(Chord::parse("A+A").is_none());
        assert!(Chord::parse("Ctrl+BrightnessUp").is_none());
        assert_eq!(
            Chord::parse("BrightnessUp").unwrap().action(),
            Some(Action::BrightnessUp)
        );
    }

    #[test]
    fn exclusions_override_wildcard_and_inclusions() {
        assert!(valid_scope("*;!chrome.exe"));
        assert!(!matches_scope("*;!chrome.exe", "Chrome.EXE"));
        assert!(matches_scope("*;!chrome.exe", "editor.exe"));
        assert!(!matches_scope("chrome.exe;editor.exe", "word.exe"));
        assert!(matches_scope("chrome.exe;editor.exe", "Editor.EXE"));
        assert!(!valid_scope("chrome.exe;"));
        assert_eq!(parse_rules("Alt+5=F5\tall\nA=A\n").len(), 1);
    }
}
