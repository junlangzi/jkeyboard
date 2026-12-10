// Vietnamese composition based on the OpenKey grammar tables (GPL-3.0).
use crate::codec::{Encoding, ROWS};
use std::collections::VecDeque;

include!("grammar.rs");

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(u8)]
pub enum Method {
    #[default]
    Telex,
    Vni,
    SimpleTelex1,
    SimpleTelex2,
}

impl Method {
    pub const ALL: [Self; 4] = [
        Self::Telex,
        Self::Vni,
        Self::SimpleTelex1,
        Self::SimpleTelex2,
    ];
}

#[derive(Clone, Copy)]
pub struct Options {
    pub method: Method,
    pub encoding: Encoding,
    pub modern: bool,
    pub spelling: bool,
    pub restore: bool,
    pub uppercase: bool,
    pub extra_initials: bool,
    pub quick_telex: bool,
    pub quick_start: bool,
    pub quick_end: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            method: Method::Telex,
            encoding: Encoding::Unicode,
            modern: false,
            spelling: true,
            restore: true,
            uppercase: false,
            extra_initials: false,
            quick_telex: false,
            quick_start: false,
            quick_end: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Letter {
    key: u8,
    upper: bool,
    shape: u8,
    tone: u8,
    standalone: bool,
}

impl Letter {
    fn new(input: u8) -> Self {
        Self {
            key: input.to_ascii_uppercase(),
            upper: input.is_ascii_uppercase(),
            shape: 0,
            tone: 0,
            standalone: false,
        }
    }

    fn plain(self) -> u16 {
        u16::from(if self.upper {
            self.key
        } else {
            self.key.to_ascii_lowercase()
        })
    }

    fn grammar(self) -> u32 {
        u32::from(self.key) | (u32::from(self.shape) << 17)
    }
}

fn encoded(value: u16, encoding: Encoding) -> [u16; 2] {
    match encoding {
        Encoding::Unicode => [value, 0],
        Encoding::Compound => {
            const MARKS: [u16; 6] = [0, 0x301, 0x300, 0x309, 0x303, 0x323];
            [
                value & 0x1fff,
                MARKS.get((value >> 13) as usize).copied().unwrap_or(0),
            ]
        }
        _ => [value & 0xff, if value >> 8 > 32 { value >> 8 } else { 0 }],
    }
}

fn units(letter: Letter, encoding: Encoding) -> [u16; 2] {
    let key = letter.key;
    let family = if letter.tone == 0 && key != b'D' {
        0
    } else {
        letter.shape
    };
    let row = match (family, key) {
        (0, b'A') => 0,
        (1, b'D') => 1,
        (0, b'E') => 2,
        (0, b'I') => 3,
        (0, b'O') => 4,
        (0, b'U') => 5,
        (0, b'Y') => 6,
        (1, b'A') => 7,
        (1, b'E') => 8,
        (1, b'O') => 9,
        (2, b'A') => 10,
        (2, b'O') => 11,
        (2, b'U') => 12,
        _ => return [letter.plain(), 0],
    };
    let case = usize::from(!letter.upper);
    let column = if letter.tone > 0 {
        let shape_offset =
            usize::from(letter.shape == 0 && matches!(key, b'A' | b'E' | b'O' | b'U')) * 4;
        usize::from(letter.tone - 1) * 2 + shape_offset + case
    } else if letter.shape == 0 {
        return [letter.plain(), 0];
    } else {
        case + usize::from(letter.shape == 2) * 2
    };
    ROWS[row].value[encoding as usize]
        .get(column)
        .copied()
        .filter(|&value| value != 0)
        .map_or([letter.plain(), 0], |value| encoded(value, encoding))
}

pub fn macro_units(codes: &[u32], encoding: Encoding) -> Vec<u16> {
    codes
        .iter()
        .flat_map(|&code| {
            if code & 0x80000000 != 0 {
                [code as u16, 0]
            } else if code & 0x02000000 != 0 {
                encoded(code as u16, encoding)
            } else {
                [
                    crate::macros::character_for_key(code).unwrap_or(code as u16),
                    0,
                ]
            }
        })
        .filter(|&unit| unit != 0)
        .collect()
}

fn is_vowel(key: u8) -> bool {
    matches!(key, b'A' | b'E' | b'I' | b'O' | b'U' | b'Y')
}

fn nucleus(word: &[Letter]) -> Option<(usize, usize)> {
    let end = word.iter().rposition(|letter| is_vowel(letter.key))? + 1;
    let start = word[..end]
        .iter()
        .rposition(|letter| !is_vowel(letter.key))
        .map_or(0, |i| i + 1);
    let prefix = start.checked_sub(1).map(|i| (word[i].key, word[start].key));
    let leading = matches!(prefix, Some((b'G', b'I') | (b'Q', b'U')));
    if leading && end - start == 1 && prefix == Some((b'Q', b'U')) && end == word.len() {
        return None;
    }
    Some((start + usize::from(leading && end - start > 1), end))
}

fn allowed_final(word: &[Letter], start: usize, end: usize) -> Option<bool> {
    let candidates = NUCLEI.iter().find(|(key, _)| *key == word[start].key)?.1;
    candidates.iter().find_map(|pattern| {
        (pattern[1..]
            .iter()
            .copied()
            .eq(word[start..end].iter().map(|letter| letter.grammar())))
        .then(|| pattern[0] == 1)
    })
}

fn tone_slot(word: &[Letter], modern: bool) -> Option<usize> {
    let (start, end) = nucleus(word)?;
    if end - start == 1 {
        return Some(start);
    }
    if let Some(position) = (start..end).rev().find(|&i| word[i].shape > 0) {
        return Some(position);
    }
    if end - start >= 3 {
        return Some(end - 2);
    }
    let pair = (word[start].key, word[start + 1].key);
    let final_position = end < word.len() && allowed_final(word, start, end) == Some(true);
    let last = final_position
        || pair == (b'O', b'O')
        || (modern && matches!(pair, (b'O', b'A' | b'E') | (b'U', b'Y' | b'O')));
    Some(start + usize::from(last))
}

fn redistribute(word: &mut [Letter], modern: bool) {
    let tone = word
        .iter()
        .find(|letter| letter.tone != 0)
        .map_or(0, |letter| letter.tone);
    if tone != 0 {
        if let Some(slot) = tone_slot(word, modern) {
            for (position, letter) in word.iter_mut().enumerate() {
                letter.tone = if position == slot { tone } else { 0 };
            }
        }
    }
}

fn suffix(word: &[Letter], pattern: &[u32], mask: u32) -> bool {
    let Some(start) = word.len().checked_sub(pattern.len()) else {
        return false;
    };
    word[start..]
        .iter()
        .zip(pattern)
        .all(|(letter, &key)| u32::from(letter.key) == key & !mask)
        && (start == 0 || word[start - 1].key != word[start].key)
}

fn spelling(word: &[Letter], options: Options, whole: bool) -> bool {
    let Some((start, end)) = nucleus(word) else {
        return !whole
            || word.is_empty()
            || (word.len() == 1 && word[0].key == b'D' && word[0].shape == 1);
    };
    let flags = if options.extra_initials { 0x8000 } else { 0 }
        | if options.quick_start { 0x4000 } else { 0 };
    let start_valid = start == 0
        || (start == 2 && matches!((word[0].key, word[1].key), (b'Q', b'U') | (b'G', b'I')))
        || STARTS.iter().any(|pattern| {
            pattern
                .iter()
                .map(|&key| key & !flags)
                .eq(word[..start].iter().map(|letter| u32::from(letter.key)))
        });
    let final_valid = end == word.len()
        || FINALS.iter().any(|pattern| {
            let flags = if options.quick_end { 0x4000 } else { 0 };
            pattern
                .iter()
                .map(|&key| key & !flags)
                .eq(word[end..].iter().map(|letter| u32::from(letter.key)))
        });
    let nuclei_valid = !whole
        || end - start == 1
        || allowed_final(word, start, end).is_some_and(|allowed| end == word.len() || allowed);
    start_valid && final_valid && nuclei_valid
}

#[derive(Default)]
pub struct Composition {
    spaces: VecDeque<(Vec<Letter>, Vec<u8>, bool)>,
    letters: Vec<Letter>,
    raw: Vec<u8>,
    capital_next: bool,
    after_period: bool,
    literal: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Output {
    Pass,
    Replace {
        erase: usize,
        insert: Vec<u16>,
        pass_key: bool,
    },
}

impl Composition {
    pub fn clear(&mut self) {
        self.letters.clear();
        self.raw.clear();
        self.spaces.clear();
        self.literal = false;
        self.capital_next = false;
        self.after_period = false;
    }

    pub fn word(&self) -> String {
        let units: Vec<_> = self
            .letters
            .iter()
            .flat_map(|&letter| units(letter, Encoding::Unicode))
            .filter(|&item| item != 0)
            .collect();
        String::from_utf16_lossy(&units)
    }

    pub fn erase_word(&self, encoding: Encoding) -> usize {
        self.letters
            .iter()
            .flat_map(|&letter| units(letter, encoding))
            .filter(|&unit| unit != 0)
            .count()
    }

    pub fn backspace(&mut self) {
        if self.letters.pop().is_some() {
            self.raw.clear();
            // Backspace starts a correction: a previous repeated accent key
            // must not keep the remaining word locked in literal mode.
            self.literal = false;
        } else if let Some((letters, raw, literal)) = self.spaces.pop_back() {
            self.letters = letters;
            self.raw = raw;
            self.literal = literal;
        }
        self.after_period = false;
        self.capital_next = false;
    }

    fn change(old: &[Letter], new: &[Letter], encoding: Encoding, pass_key: bool) -> Output {
        let common = old
            .iter()
            .zip(new)
            .take_while(|(&a, &b)| units(a, encoding) == units(b, encoding))
            .count();
        if common == old.len() && common == new.len() && pass_key {
            return Output::Pass;
        }
        let erase = old[common..]
            .iter()
            .flat_map(|&letter| units(letter, encoding))
            .filter(|&unit| unit != 0)
            .count();
        let insert = new[common..]
            .iter()
            .flat_map(|&letter| units(letter, encoding))
            .filter(|&unit| unit != 0)
            .collect();
        Output::Replace {
            erase,
            insert,
            pass_key,
        }
    }

    pub fn finish(&mut self, delimiter: u8, options: Options) -> Output {
        let mut result = Output::Pass;
        if options.spelling
            && options.restore
            && !self.raw.is_empty()
            && self
                .letters
                .iter()
                .any(|letter| letter.shape != 0 || letter.tone != 0)
            && !spelling(&self.letters, options, true)
        {
            let raw: Vec<_> = self.raw.iter().map(|&input| Letter::new(input)).collect();
            result = Self::change(&self.letters, &raw, options.encoding, true);
            self.letters = raw;
        } else if (options.quick_start || options.quick_end) && self.letters.len() > 1 {
            let mut expanded = self.letters.clone();
            let sentinel = self.letters.len() == 2
                && self.letters[0].grammar() == u32::from(b'O')
                && self.letters[0].tone == 0
                && self.letters[1].key == b'K';
            let spelling_tail = expanded.len() - 2;
            if options.quick_end && !sentinel && is_vowel(expanded[spelling_tail].key) {
                let last = expanded.last_mut().unwrap();
                if let Some((first, second)) = match last.key {
                    b'G' => Some((b'N', b'G')),
                    b'H' => Some((b'N', b'H')),
                    b'K' => Some((b'C', b'H')),
                    _ => None,
                } {
                    last.key = first;
                    let next = Letter {
                        key: second,
                        ..*last
                    };
                    expanded.push(next);
                }
            }
            if options.quick_start {
                let first = &mut expanded[0];
                if let Some((a, b)) = match first.key {
                    b'F' => Some((b'P', b'H')),
                    b'J' => Some((b'G', b'I')),
                    b'W' => Some((b'Q', b'U')),
                    _ => None,
                } {
                    first.key = a;
                    let letter = Letter { key: b, ..*first };
                    expanded.insert(1, letter);
                }
            }
            result = Self::change(&self.letters, &expanded, options.encoding, true);
            self.letters = expanded;
        }
        if delimiter == b' ' {
            if self.spaces.len() == 32 {
                self.spaces.pop_front();
            }
            self.spaces.push_back((
                std::mem::take(&mut self.letters),
                std::mem::take(&mut self.raw),
                self.literal,
            ));
        } else {
            self.spaces.clear();
        }
        self.letters.clear();
        self.raw.clear();
        self.literal = false;
        match delimiter {
            b'.' => self.after_period = true,
            b' ' if self.after_period => self.capital_next = true,
            b'\n' | b'\r' => {
                self.capital_next = true;
                self.after_period = false;
            }
            b' ' => (),
            _ => {
                self.after_period = false;
                self.capital_next = false;
            }
        }
        result
    }

    pub fn literal_input(&mut self, input: u8, options: Options) -> Output {
        if self.letters.len() >= 32 {
            self.clear();
        }
        self.literal = true;
        self.input(input, options)
    }

    pub fn input(&mut self, input: u8, options: Options) -> Output {
        if self.letters.len() >= 32 {
            self.clear();
        }
        let mut next = Letter::new(input);
        let capitalize =
            self.capital_next && options.uppercase && next.key.is_ascii_alphabetic() && !next.upper;
        self.after_period = false;
        self.capital_next = false;
        next.upper |= capitalize;
        self.raw.push(input);
        let old = self.letters.clone();
        if !self.literal {
            let vni = options.method == Method::Vni;
            let tone_keys = if vni { b"12345" } else { b"SFRXJ" };
            let flags = if options.quick_end { 0x4000 } else { 0 };
            let mut applied = false;
            if let Some(tone) = tone_keys.iter().position(|&key| key == next.key) {
                let tone = tone as u8 + 1;
                let valid_tone = !matches!(tone, 2..=4)
                    || !matches!(self.letters.last().map(|x| x.key), Some(b'C' | b'T'));
                if valid_tone && (!options.spelling || spelling(&self.letters, options, false)) {
                    if let Some(slot) = tone_slot(&self.letters, options.modern) {
                        let repeat = self.letters[slot].tone == tone;
                        for (index, letter) in self.letters.iter_mut().enumerate() {
                            letter.tone = if index == slot && !repeat { tone } else { 0 };
                        }
                        if repeat {
                            self.literal = true;
                            self.letters.push(next);
                        }
                        applied = true;
                    }
                }
            } else if next.key == if vni { b'0' } else { b'Z' } {
                applied = self.letters.iter().any(|letter| letter.tone != 0);
                for letter in &mut self.letters {
                    letter.tone = 0;
                }
            } else if next.key == if vni { b'9' } else { b'D' } {
                // D/9 may modify the initial D anywhere in the active syllable,
                // including after vowels, horns, final consonants and tone keys.
                if self
                    .letters
                    .first()
                    .is_some_and(|letter| letter.key == b'D')
                    && (!options.spelling || spelling(&self.letters, options, false))
                {
                    self.swap_shape(0, 1, next);
                    applied = true;
                }
            } else if (vni && matches!(next.key, b'6'..=b'8'))
                || (!vni && matches!(next.key, b'A' | b'E' | b'O' | b'W' | b'[' | b']'))
            {
                applied = self.shape(next, options, flags);
            }
            if applied {
                if !self.literal {
                    redistribute(&mut self.letters, options.modern);
                }
                return Self::change(&old, &self.letters, options.encoding, false);
            }
        }
        if options.quick_telex
            && self
                .letters
                .last()
                .is_some_and(|letter| letter.key == next.key)
        {
            if let Some(key) = match next.key {
                b'C' | b'K' | b'P' | b'T' => Some(b'H'),
                b'G' => Some(b'I'),
                b'N' => Some(b'G'),
                b'Q' => Some(b'U'),
                _ => None,
            } {
                self.letters.push(Letter { key, ..next });
                return Self::change(&old, &self.letters, options.encoding, false);
            }
        }
        self.letters.push(next);
        if !self.literal {
            redistribute(&mut self.letters, options.modern);
        }
        if !capitalize && self.letters[..old.len()] == old && self.letters.last() == Some(&next) {
            Output::Pass
        } else {
            Self::change(&old, &self.letters, options.encoding, false)
        }
    }

    fn swap_shape(&mut self, position: usize, shape: u8, next: Letter) {
        let repeat = self.letters[position].shape == shape;
        self.letters[position].shape = if repeat { 0 } else { shape };
        if repeat {
            self.literal = true;
            self.letters.push(next);
        }
    }

    fn valid_late_shape(&self, selector: u8, next: Letter, options: Options) -> bool {
        let Some((start, end)) = nucleus(&self.letters) else {
            return false;
        };
        if options.spelling && !spelling(&self.letters, options, false) {
            return false;
        }
        let mut candidate = self.letters.clone();
        let vni = options.method == Method::Vni;
        let index = if selector == b'W' {
            let wanted = match (vni, next.key) {
                (true, b'7') => b"OU".as_slice(),
                (true, b'8') => b"A".as_slice(),
                _ => b"AOU".as_slice(),
            };
            let ua = end - start == 2
                && candidate[start].key == b'U'
                && candidate[start + 1].key == b'A'
                && (start == 0 || candidate[start - 1].key != b'Q');
            (start..end).rev().find(|&i| {
                wanted.contains(&candidate[i].key)
                    && !(ua && i == start + 1 && (!vni || next.key == b'7'))
            })
        } else {
            (start..end).rev().find(|&i| candidate[i].key == selector)
        };
        let Some(index) = index else {
            return false;
        };
        let shape = if selector == b'W' { 2 } else { 1 };
        candidate[index].shape = if candidate[index].shape == shape {
            0
        } else {
            shape
        };
        if selector == b'W'
            && index > start
            && candidate[index - 1].key == b'U'
            && candidate[index].key == b'O'
        {
            candidate[index - 1].shape = candidate[index].shape;
        }
        // Validate the resulting vowel cluster, rather than maintaining an
        // incomplete list of every possible suffix and accent-key ordering.
        !options.spelling || spelling(&candidate, options, true)
    }

    fn shape(&mut self, next: Letter, options: Options, flags: u32) -> bool {
        let vni = options.method == Method::Vni;
        let selector = match (vni, next.key) {
            (true, b'6') => self
                .letters
                .iter()
                .rev()
                .find(|letter| matches!(letter.key, b'A' | b'E' | b'O'))
                .map_or(0, |letter| letter.key),
            (true, b'7' | b'8') => b'W',
            _ => next.key,
        };
        // A repeated quick-W restores the physical W, rather than producing UW.
        if next.key == b'W'
            && !vni
            && self
                .letters
                .last()
                .is_some_and(|l| l.key == b'U' && l.standalone)
        {
            self.letters.pop();
            self.letters.push(next);
            self.literal = true;
            return true;
        }
        let candidates = SHAPES.iter().find(|(key, _)| *key == selector);
        let allowed = candidates.is_some_and(|(_, patterns)| {
            patterns
                .iter()
                .any(|pattern| suffix(&self.letters, pattern, flags))
        }) || self.valid_late_shape(selector, next, options);
        if allowed {
            if selector == b'W' {
                let Some((start, end)) = nucleus(&self.letters) else {
                    return false;
                };
                let wanted = match (vni, next.key) {
                    (true, b'7') => b"OU".as_slice(),
                    (true, b'8') => b"A".as_slice(),
                    _ => b"AOU".as_slice(),
                };
                let ua = end - start == 2
                    && self.letters[start].key == b'U'
                    && self.letters[start + 1].key == b'A'
                    && (start == 0 || self.letters[start - 1].key != b'Q');
                let Some(index) = (start..end).rev().find(|&i| {
                    wanted.contains(&self.letters[i].key)
                        && !(ua && i == start + 1 && (!vni || next.key == b'7'))
                }) else {
                    return false;
                };
                let pair = index > start
                    && self.letters[index - 1].key == b'U'
                    && self.letters[index].key == b'O';
                let repeat = self.letters[index].shape == 2;
                self.swap_shape(index, 2, next);
                if pair {
                    self.letters[index - 1].shape = if repeat { 0 } else { 2 };
                }
                return true;
            }
            if let Some(index) = self
                .letters
                .iter()
                .rposition(|letter| letter.key == selector)
            {
                self.swap_shape(index, 1, next);
                return true;
            }
        }
        let key = match (options.method, next.key) {
            (Method::Telex, b'[') => b'U',
            (Method::Telex, b']') => b'O',
            (Method::Telex | Method::SimpleTelex2, b'W')
                if self.letters.is_empty()
                    || (self.letters.iter().all(|l| !is_vowel(l.key))
                        && (!options.spelling
                            || spelling(
                                &[
                                    self.letters.clone(),
                                    vec![Letter {
                                        key: b'U',
                                        shape: 2,
                                        ..next
                                    }],
                                ]
                                .concat(),
                                options,
                                false,
                            ))) =>
            {
                b'U'
            }
            _ => return false,
        };
        if let Some(last) = self.letters.last() {
            if last.key == key && last.standalone {
                self.letters.pop();
                self.letters.push(next);
                self.literal = true;
                return true;
            }
        }
        self.letters.push(Letter {
            key,
            shape: 2,
            standalone: true,
            ..next
        });
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn type_text(composition: &mut Composition, text: &str, opts: Options) -> String {
        let mut out = Vec::new();
        for key in text.bytes() {
            if key == 8 {
                composition.backspace();
                out.pop();
                continue;
            }
            let result = if key == b' ' || key == b'.' || key == b'@' {
                composition.finish(key, opts)
            } else {
                composition.input(key, opts)
            };
            match result {
                Output::Pass => out.push(u16::from(key)),
                Output::Replace {
                    erase,
                    insert,
                    pass_key,
                } => {
                    out.truncate(out.len() - erase);
                    out.extend(insert);
                    if pass_key {
                        out.push(u16::from(key));
                    }
                }
            }
        }
        String::from_utf16(&out).unwrap()
    }

    #[test]
    fn common_words_in_telex_and_vni() {
        let options = Options::default();
        let mut comp = Composition::default();
        assert_eq!(
            type_text(&mut comp, "tieengs Vieetj dduwowngf ", options),
            "tiếng Việt đường "
        );
        let options = Options {
            method: Method::Vni,
            ..options
        };
        assert_eq!(type_text(&mut comp, "Vie6t5 Nam ", options), "Việt Nam ");
    }

    #[test]
    fn flexible_horns_and_consonant_w() {
        for (input, expected) in [
            ("suwar ", "sửa "),
            ("suawr ", "sửa "),
            ("suraw ", "sửa "),
            ("mua w", "mua ư"),
            ("muaw ", "mưa "),
            ("cuawr ", "cửa "),
            ("quawn ", "quăn "),
            ("quawng ", "quăng "),
            ("dw ", "dư "),
            ("nhw ", "như "),
            ("twf ", "từ "),
            ("dwa ", "dưa "),
            ("dww ", "dw "),
            ("ww ", "w "),
            ("duwowngf ", "dường "),
            ("duongwf ", "dường "),
            ("hoawcs ", "hoắc "),
            ("aw ", "ă "),
            ("ow ", "ơ "),
            ("uw ", "ư "),
            ("dd ", "đ "),
            ("aas ", "ấ "),
            ("ees ", "ế "),
            ("oos ", "ố "),
            ("toanfs ", "toán "),
            ("toansz ", "toan "),
            ("ass ", "as "),
            ("[ ", "ư "),
            (" ] ", " ơ "),
        ] {
            let mut comp = Composition::default();
            assert_eq!(
                type_text(&mut comp, input, Options::default()),
                expected,
                "{input}"
            );
        }
    }

    #[test]
    fn vietnamese_vowels_all_tones_and_cases() {
        for (base, vni, expected) in [
            ("a", "a", "aáàảãạ"),
            ("aw", "a8", "ăắằẳẵặ"),
            ("aa", "a6", "âấầẩẫậ"),
            ("e", "e", "eéèẻẽẹ"),
            ("ee", "e6", "êếềểễệ"),
            ("i", "i", "iíìỉĩị"),
            ("o", "o", "oóòỏõọ"),
            ("oo", "o6", "ôốồổỗộ"),
            ("ow", "o7", "ơớờởỡợ"),
            ("u", "u", "uúùủũụ"),
            ("uw", "u7", "ưứừửữự"),
            ("y", "y", "yýỳỷỹỵ"),
        ] {
            for (method, base, tones) in [
                (Method::Telex, base, ["", "s", "f", "r", "x", "j"]),
                (Method::Vni, vni, ["", "1", "2", "3", "4", "5"]),
            ] {
                for (tone, want) in tones.into_iter().zip(expected.chars()) {
                    for upper in [false, true] {
                        let input = format!("{base}{tone} ");
                        let input = if upper {
                            input.to_ascii_uppercase()
                        } else {
                            input
                        };
                        let want = if upper {
                            want.to_uppercase().collect::<String>()
                        } else {
                            want.to_string()
                        };
                        let mut comp = Composition::default();
                        assert_eq!(
                            type_text(
                                &mut comp,
                                &input,
                                Options {
                                    method,
                                    ..Options::default()
                                }
                            ),
                            format!("{want} "),
                            "{input}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn backspace_resumes_composition_after_repeated_accents() {
        for method in Method::ALL {
            let opts = Options {
                method,
                ..Options::default()
            };
            let cases: &[(&str, &str)] = if method == Method::Vni {
                &[
                    ("a11\x081", "á"),
                    ("a66\x086", "â"),
                    ("d99\x089", "đ"),
                    ("a11\x08\x08a1", "á"),
                    ("a11n\x08\x081", "á"),
                    ("a11 \x08\x081", "á"),
                ]
            } else {
                &[
                    ("ass\x08s", "á"),
                    ("aaa\x08a", "â"),
                    ("ddd\x08d", "đ"),
                    ("ass\x08\x08as", "á"),
                    ("assn\x08\x08s", "á"),
                    ("ass \x08\x08s", "á"),
                ]
            };
            for &(input, expected) in cases {
                let mut comp = Composition::default();
                assert_eq!(
                    type_text(&mut comp, input, opts),
                    expected,
                    "method={method:?}, input={input:?}"
                );
            }
        }
    }

    #[test]
    fn accents_can_be_applied_in_any_order_before_the_word_boundary() {
        for method in Method::ALL {
            let opts = Options {
                method,
                ..Options::default()
            };
            let vni = method == Method::Vni;
            for (base, marks, expected) in [
                ("duom", if vni { "975" } else { "dwj" }, "đượm"),
                ("duong", if vni { "972" } else { "dwf" }, "đường"),
                ("dien", if vni { "965" } else { "dej" }, "điện"),
            ] {
                let keys = marks.as_bytes();
                for order in [
                    [0, 1, 2],
                    [0, 2, 1],
                    [1, 0, 2],
                    [1, 2, 0],
                    [2, 0, 1],
                    [2, 1, 0],
                ] {
                    let input = format!(
                        "{base}{}{}{}",
                        keys[order[0]] as char, keys[order[1]] as char, keys[order[2]] as char
                    );
                    for upper in [false, true] {
                        let input = if upper {
                            input.to_ascii_uppercase()
                        } else {
                            input.clone()
                        };
                        let expected = if upper {
                            expected.to_uppercase()
                        } else {
                            expected.to_owned()
                        };
                        let mut comp = Composition::default();
                        assert_eq!(
                            type_text(&mut comp, &input, opts),
                            expected,
                            "{method:?}: {input}"
                        );
                        assert_eq!(comp.word(), expected);
                        assert_eq!(
                            type_text(&mut comp, " ", opts),
                            " ",
                            "Unexpected restore: {input}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn late_marks_cover_user_examples_and_preserve_word_boundaries() {
        let opts = Options::default();
        for (input, expected) in [
            ("dduwa", "đưa"),
            ("duwda", "đưa"),
            ("duwad", "đưa"),
            ("dwda", "đưa"),
            ("dwad", "đưa"),
            ("tiengse", "tiếng"),
            ("tienges", "tiếng"),
            ("nguoifw", "người"),
            ("nguoiwf", "người"),
            ("thuanja", "thuận"),
            ("thuanaj", "thuận"),
            ("duomwx\x08mdj", "đượm"),
            ("duwa d", "dưa d"),
            ("duwa.d", "dưa.d"),
            ("hello software ", "hello software "),
        ] {
            let mut comp = Composition::default();
            assert_eq!(type_text(&mut comp, input, opts), expected, "{input}");
        }
    }

    #[test]
    fn protects_ok_and_email_capitalization() {
        let opts = Options {
            uppercase: true,
            quick_end: true,
            ..Options::default()
        };
        let mut comp = Composition::default();
        assert_eq!(type_text(&mut comp, "ok OK bak ", opts), "ok OK bach ");
        assert_eq!(type_text(&mut comp, "anh@yeu. ban", opts), "anh@yeu. Ban");
    }
}
