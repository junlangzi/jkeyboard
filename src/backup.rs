use std::collections::BTreeSet;

const MAGIC: &[u8] = b"JLZCFG1\0";
pub const MAX_FILE_SIZE: usize = 16 * 1024 * 1024;
const MAX_VALUE_SIZE: usize = 4 * 1024 * 1024;
const MAX_ENTRIES: usize = 512;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub area: u32,
    pub kind: u32,
    pub name: Vec<u16>,
    pub data: Vec<u8>,
}

fn hash(bytes: &[u8]) -> u32 {
    bytes.iter().fold(2166136261, |state, byte| {
        (state ^ u32::from(*byte)).wrapping_mul(16777619)
    })
}

fn number(bytes: &mut &[u8]) -> Option<u32> {
    let (head, tail) = bytes.split_at_checked(4)?;
    *bytes = tail;
    Some(u32::from_le_bytes(head.try_into().ok()?))
}

fn valid(entry: &Entry) -> bool {
    entry.area <= 2
        && entry.name.len() <= 255
        && !entry.name.contains(&0)
        && entry.data.len() <= MAX_VALUE_SIZE
        && match entry.kind {
            1 => entry.data.len().is_multiple_of(2) && entry.data.ends_with(&[0, 0]),
            3 => true,
            4 => entry.data.len() == 4,
            _ => false,
        }
}

pub fn decode(file: &[u8]) -> Option<Vec<Entry>> {
    if !(16..=MAX_FILE_SIZE).contains(&file.len()) || !file.starts_with(MAGIC) {
        return None;
    }
    let (payload, mut checksum) = file.split_at(file.len() - 4);
    if number(&mut checksum)? != hash(payload) {
        return None;
    }
    let mut bytes = &payload[MAGIC.len()..];
    let count = number(&mut bytes)? as usize;
    if count > MAX_ENTRIES {
        return None;
    }
    let mut entries = Vec::with_capacity(count);
    let mut names = BTreeSet::new();
    for _ in 0..count {
        let area = number(&mut bytes)?;
        let kind = number(&mut bytes)?;
        let name_length = number(&mut bytes)? as usize;
        let data_length = number(&mut bytes)? as usize;
        if name_length > 255 || data_length > MAX_VALUE_SIZE {
            return None;
        }
        let (name_units, rest) = bytes.split_at_checked(name_length * 2)?;
        let (data, rest) = rest.split_at_checked(data_length)?;
        bytes = rest;
        let name: Vec<_> = name_units
            .chunks_exact(2)
            .map(|unit| u16::from_le_bytes([unit[0], unit[1]]))
            .collect();
        let entry = Entry {
            area,
            kind,
            name,
            data: data.to_vec(),
        };
        if !valid(&entry) || !names.insert((entry.area, entry.name.clone())) {
            return None;
        }
        entries.push(entry);
    }
    bytes.is_empty().then_some(entries)
}

pub fn encode(entries: &[Entry]) -> Option<Vec<u8>> {
    if entries.len() > MAX_ENTRIES {
        return None;
    }
    let mut names = BTreeSet::new();
    let mut size = 16;
    for entry in entries {
        if !valid(entry) || !names.insert((entry.area, &entry.name)) {
            return None;
        }
        size += 16 + entry.name.len() * 2 + entry.data.len();
        if size > MAX_FILE_SIZE {
            return None;
        }
    }
    let mut bytes = Vec::with_capacity(size);
    bytes.extend_from_slice(MAGIC);
    bytes.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    for entry in entries {
        for value in [
            entry.area,
            entry.kind,
            entry.name.len() as u32,
            entry.data.len() as u32,
        ] {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        for unit in &entry.name {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        bytes.extend_from_slice(&entry.data);
    }
    bytes.extend_from_slice(&hash(&bytes).to_le_bytes());
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_rejects_corrupt_files() {
        let expected = vec![
            Entry {
                area: 1,
                kind: 1,
                name: "Rules".encode_utf16().collect(),
                data: vec![0, 0],
            },
            Entry {
                area: 0,
                kind: 4,
                name: "Mode".encode_utf16().collect(),
                data: vec![1, 0, 0, 0],
            },
        ];
        let mut file = encode(&expected).unwrap();
        assert_eq!(decode(&file), Some(expected));
        for end in 0..file.len() {
            assert_eq!(decode(&file[..end]), None);
        }
        file[12] ^= 0x40;
        assert_eq!(decode(&file), None);
    }
}
