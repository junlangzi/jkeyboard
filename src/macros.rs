// Port of the OpenKey gõ tắt data and matching functions (GPL-3.0).
use crate::codec::{lookup, Encoding, ROWS};
use std::collections::BTreeMap;
use std::fmt::Write;

include!("macro_keys.rs");

const CAPS: u32 = 0x10000;
const CODE: u32 = 0x02000000;
const PURE: u32 = 0x80000000;
const TEXT_HEADER: &str = ";Compatible OpenKey Macro Data file for UniKey*** version=1 ***";

#[derive(Clone, Debug)]
struct Entry {
    name: String,
    body: String,
    codes: Vec<u32>,
}

pub struct Macros {
    encoding: Encoding,
    entries: BTreeMap<Vec<u32>, Entry>,
}

fn virtual_key(character: u16) -> Option<u32> {
    let index = usize::from(character.checked_sub(32)?);
    PRINTABLE_KEYS.get(index).copied()
}

fn keys(text: &str, encoding: Encoding) -> Vec<u32> {
    text.encode_utf16()
        .take_while(|&unit| unit != 0)
        .map(|unit| {
            if let Some(code) = virtual_key(unit) {
                return code;
            }
            if let Some((row, col)) = lookup(Encoding::Unicode, unit) {
                return u32::from(ROWS[row].value[encoding as usize][col]) | CODE;
            }
            u32::from(unit) | PURE
        })
        .collect()
}

fn take<'a>(bytes: &mut &'a [u8], len: usize) -> Option<&'a [u8]> {
    let (front, rest) = bytes.split_at_checked(len)?;
    *bytes = rest;
    Some(front)
}

fn number(bytes: &mut &[u8]) -> Option<u16> {
    Some(u16::from_le_bytes(take(bytes, 2)?.try_into().ok()?))
}

fn set_case(code: &mut u32, upper: bool, encoding: Encoding) -> bool {
    let start = *code;
    if *code & CODE == 0 {
        *code &= if upper { CAPS } else { !CAPS };
    } else if let Some((row, col)) = lookup(encoding, *code as u16) {
        let col = (col & !1) | usize::from(!upper);
        *code = u32::from(ROWS[row].value[encoding as usize][col]) | CODE;
    }
    *code != start
}

impl Macros {
    pub fn new(encoding: Encoding) -> Self {
        Self {
            encoding,
            entries: BTreeMap::new(),
        }
    }

    pub fn decode(mut bytes: &[u8], encoding: Encoding) -> Option<Self> {
        let mut result = Self::new(encoding);
        if bytes.is_empty() {
            return Some(result);
        }
        let count = number(&mut bytes)?;
        for _ in 0..count {
            let size = usize::from(take(&mut bytes, 1)?[0]);
            let name = std::str::from_utf8(take(&mut bytes, size)?).ok()?;
            let size = usize::from(number(&mut bytes)?);
            let body = std::str::from_utf8(take(&mut bytes, size)?).ok()?;
            let entry = Entry {
                name: name.into(),
                body: body.into(),
                codes: keys(body, encoding),
            };
            result.entries.insert(keys(name, Encoding::Unicode), entry);
        }
        Some(result)
    }

    pub fn encode(&self) -> Option<Vec<u8>> {
        let count = u16::try_from(self.entries.len()).ok()?;
        let mut bytes = count.to_le_bytes().to_vec();
        for entry in self.entries.values() {
            bytes.push(u8::try_from(entry.name.len()).ok()?);
            bytes.extend_from_slice(entry.name.as_bytes());
            bytes.extend_from_slice(&u16::try_from(entry.body.len()).ok()?.to_le_bytes());
            bytes.extend_from_slice(entry.body.as_bytes());
        }
        Some(bytes)
    }

    pub fn set(&mut self, name: &str, body: &str) {
        let entry = self
            .entries
            .entry(keys(name, Encoding::Unicode))
            .or_insert_with(|| Entry {
                name: name.into(),
                body: String::new(),
                codes: Vec::new(),
            });
        entry.body = body.into();
        entry.codes = keys(body, self.encoding);
    }

    pub fn remove(&mut self, name: &str) -> bool {
        self.entries
            .remove(&keys(name, Encoding::Unicode))
            .is_some()
    }

    pub fn change_encoding(&mut self, encoding: Encoding) {
        if self.encoding == encoding {
            return;
        }
        for entry in self.entries.values_mut() {
            entry.codes = keys(&entry.body, encoding);
        }
        self.encoding = encoding;
    }

    pub fn find(&self, word: &str, auto_caps: bool) -> Option<Vec<u32>> {
        let mut input = keys(word, Encoding::Unicode);
        if let Some(entry) = self.entries.get(&input) {
            return Some(entry.codes.clone());
        }
        if !auto_caps {
            return None;
        }
        let all_upper = input
            .get_mut(1)
            .is_some_and(|code| set_case(code, false, Encoding::Unicode));
        if all_upper {
            for code in input.iter_mut().skip(2) {
                set_case(code, false, Encoding::Unicode);
            }
        }
        if !set_case(input.first_mut()?, false, Encoding::Unicode) {
            return None;
        }
        let mut result = self.entries.get(&input)?.codes.clone();
        let count = if all_upper { result.len() } else { 1 };
        for code in result.iter_mut().take(count) {
            if let Some(index) = PRINTABLE_KEYS.iter().position(|entry| entry == code) {
                let unit = ((index + 32) as u8).to_ascii_uppercase();
                *code = PRINTABLE_KEYS[usize::from(unit) - 32];
            } else if *code & CODE != 0 {
                set_case(code, true, self.encoding);
            }
        }
        Some(result)
    }

    pub fn import_text(&mut self, text: &str, append: bool) {
        if !append {
            self.entries.clear();
        }
        for line in text.lines().skip(1) {
            let delimiter = if line.starts_with(':') {
                line[1..].find(':').map(|i| i + 1)
            } else {
                line.find(':')
            };
            if let Some(index) = delimiter {
                let (name, rest) = line.split_at(index);
                if !name.is_empty() && !self.entries.contains_key(&keys(name, Encoding::Unicode)) {
                    self.set(name, &rest[1..]);
                }
            }
        }
    }

    pub fn entries(&self) -> impl Iterator<Item = (&str, &str)> {
        self.entries
            .values()
            .map(|entry| (entry.name.as_str(), entry.body.as_str()))
    }

    pub fn export_text(&self) -> String {
        let mut output = format!("{TEXT_HEADER}\r\n");
        for entry in self.entries.values() {
            let _ = write!(output, "{}:{}\r\n", entry.name, entry.body);
        }
        output
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transfers_legacy_macros_and_title_case() {
        let mut macros = Macros::new(Encoding::Unicode);
        macros.import_text(
            "Header\r\ntr:trường học\r\n:x:văn bản Unicode\r\ntr:discard\r\n",
            false,
        );
        assert_eq!(
            macros.find("tr", false),
            Some(keys("trường học", Encoding::Unicode))
        );
        assert_eq!(
            macros.find("Tr", true),
            Some(keys("Trường học", Encoding::Unicode))
        );
        assert_eq!(
            macros.find("TR", true),
            Some(keys("TRƯỜNG HỌC", Encoding::Unicode))
        );
        assert_eq!(
            macros.find(":x", false),
            Some(keys("văn bản Unicode", Encoding::Unicode))
        );
        let bytes = macros.encode().unwrap();
        let restored = Macros::decode(&bytes, Encoding::Unicode).unwrap();
        assert_eq!(restored.export_text(), macros.export_text());
        assert!(Macros::decode(&bytes[..bytes.len() - 1], Encoding::Unicode).is_none());
    }
}
pub(crate) fn character_for_key(code: u32) -> Option<u16> {
    PRINTABLE_KEYS
        .iter()
        .position(|&key| key == code)
        .map(|index| (index as u16) + 32)
}
