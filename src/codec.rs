// Port of OpenKey ConvertTool.cpp, copyright Tuyen Mai, GPL-3.0.
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(usize)]
pub enum Encoding {
    Unicode,
    Tcvn3,
    Vni,
    Compound,
    Cp1258,
}

impl TryFrom<usize> for Encoding {
    type Error = &'static str;
    fn try_from(value: usize) -> Result<Self, Self::Error> {
        [
            Self::Unicode,
            Self::Tcvn3,
            Self::Vni,
            Self::Compound,
            Self::Cp1258,
        ]
        .get(value)
        .copied()
        .ok_or("encoding index must be 0–4")
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    pub upper: bool,
    pub lower: bool,
    pub sentence_case: bool,
    pub title_case: bool,
    pub strip_marks: bool,
}

pub(crate) struct Row {
    base: u8,
    pub(crate) value: [&'static [u16]; 5],
}
include!("tables.rs");
const MARKS: [u16; 5] = [0x0301, 0x0300, 0x0309, 0x0303, 0x0323];
type Lookup = [Vec<(u16, usize, usize)>; 5];

pub(crate) fn lookup(encoding: Encoding, value: u16) -> Option<(usize, usize)> {
    static LOOKUP: OnceLock<Lookup> = OnceLock::new();
    let table = &LOOKUP.get_or_init(|| {
        std::array::from_fn(|code| {
            let mut entries = Vec::new();
            for (row, data) in ROWS.iter().enumerate() {
                for (column, &value) in data.value[code].iter().enumerate() {
                    entries.push((value, row, column));
                }
            }
            entries.sort_unstable();
            entries.dedup_by_key(|entry| entry.0);
            entries
        })
    })[encoding as usize];
    table
        .binary_search_by_key(&value, |entry| entry.0)
        .ok()
        .map(|index| (table[index].1, table[index].2))
}

#[cfg(windows)]
fn case(value: u16, upper: bool) -> u16 {
    extern "C" {
        fn towupper(value: u16) -> u16;
        fn towlower(value: u16) -> u16;
    }
    // The reference converter uses the Windows CRT wide-character case functions.
    unsafe {
        if upper {
            towupper(value)
        } else {
            towlower(value)
        }
    }
}
#[cfg(not(windows))]
fn case(value: u16, upper: bool) -> u16 {
    match u8::try_from(value) {
        Ok(byte) if upper => u16::from(byte.to_ascii_uppercase()),
        Ok(byte) => u16::from(byte.to_ascii_lowercase()),
        _ => value,
    }
}

pub fn convert(input: &str, from: Encoding, to: Encoding, flags: Options) -> String {
    let units: Vec<u16> = input.encode_utf16().take_while(|&unit| unit != 0).collect();
    let mut output = Vec::with_capacity(units.len());
    let mut should_upper = (flags.sentence_case || flags.title_case) && !flags.lower;
    let mut after_period = false;
    let mut index = 0;
    while index < units.len() {
        let unit = units[index];
        index += 1;
        let mut matched = None;
        let mut pair_branch = false;
        if let Some(&next) = units.get(index) {
            let (candidate, consume) = match from {
                Encoding::Vni | Encoding::Cp1258 => (unit | (next << 8), true),
                Encoding::Compound => match MARKS.iter().position(|&mark| mark == next) {
                    Some(mark) => (unit | (((mark + 1) as u16) << 13), true),
                    None => (unit, false),
                },
                _ => (unit, false),
            };
            matched = lookup(from, candidate);
            pair_branch = matched.is_some();
            if pair_branch && consume {
                index += 1;
            }
        }
        if let Some((row_index, mut column)) = matched.or_else(|| lookup(from, unit)) {
            let row = &ROWS[row_index];
            if (flags.upper || should_upper) && column % 2 != 0 {
                column -= 1;
            } else if (flags.lower || !should_upper) && column % 2 == 0 {
                column += 1;
            }
            let target = if flags.strip_marks {
                if flags.upper {
                    row.base
                } else {
                    row.base.to_ascii_lowercase()
                }
                .into()
            } else {
                row.value[to as usize][column]
            };
            if pair_branch {
                match to {
                    Encoding::Vni | Encoding::Cp1258 => {
                        output.push(target & 0xff);
                        if target >> 8 > 32 {
                            output.push(target >> 8);
                        }
                    }
                    Encoding::Compound if target >> 13 > 0 => {
                        output.push(target & 0x1fff);
                        output.push(MARKS[(target >> 13) as usize - 1]);
                    }
                    _ => output.push(target),
                }
            } else {
                // Preserve the legacy converter's single-unit fallback behavior.
                output.push(target);
            }
            should_upper = false;
            after_period = false;
            continue;
        }
        output.push(case(unit, flags.upper || should_upper));
        match unit {
            10 => {
                if flags.sentence_case || flags.title_case {
                    should_upper = true;
                }
            }
            32 if after_period || flags.title_case => {
                if flags.sentence_case || flags.title_case {
                    should_upper = true;
                }
            }
            46 | 63 | 33 => after_period = true,
            _ => {
                should_upper = false;
                after_period = false;
            }
        }
    }
    let length = output
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(output.len());
    String::from_utf16_lossy(&output[..length])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_vietnamese_and_surrogate_pairs() {
        assert_eq!(
            convert(
                "Tiếng Việt 𠀀",
                Encoding::Unicode,
                Encoding::Unicode,
                Options::default()
            ),
            "tiếng việt 𠀀"
        );
    }
    #[test]
    fn removes_vietnamese_marks() {
        let options = Options {
            strip_marks: true,
            ..Options::default()
        };
        assert_eq!(
            convert("Đặng ơi!", Encoding::Unicode, Encoding::Unicode, options),
            "dang oi!"
        );
    }
}
