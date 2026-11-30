use std::collections::BTreeMap;

#[derive(Default)]
pub struct RememberedModes {
    modes: BTreeMap<Vec<u8>, i8>,
}

impl RememberedModes {
    pub fn decode(data: &[u8]) -> Option<Self> {
        if data.is_empty() {
            return Some(Self::default());
        }
        let (count, mut records) = data.split_at_checked(2)?;
        let count = u16::from_le_bytes([count[0], count[1]]);
        let mut result = Self::default();
        for _ in 0..count {
            let (&size, rest) = records.split_first()?;
            let (key, rest) = rest.split_at_checked(usize::from(size))?;
            let (&mode, rest) = rest.split_first()?;
            result.set(key, mode as i8);
            records = rest;
        }
        Some(result)
    }

    pub fn encode(&self) -> Option<Vec<u8>> {
        let count = u16::try_from(self.modes.len()).ok()?;
        let mut result = count.to_le_bytes().to_vec();
        for (app, &mode) in &self.modes {
            result.push(u8::try_from(app.len()).ok()?);
            result.extend_from_slice(app);
            result.push(mode as u8);
        }
        Some(result)
    }

    pub fn get_or_remember(&mut self, app: &[u8], default: i8) -> Option<i8> {
        match self.modes.get(app) {
            Some(&mode) => Some(mode),
            None => {
                self.set(app, default);
                None
            }
        }
    }

    pub fn set(&mut self, app: &[u8], mode: i8) {
        self.modes.insert(app.to_vec(), mode);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_and_round_trips_legacy_modes() {
        let file = b"\x02\x00\x05a.exe\x01\x05b.exe\x00";
        let mut modes = RememberedModes::decode(file).unwrap();
        assert_eq!(modes.encode().unwrap(), file);
        assert_eq!(modes.get_or_remember(b"a.exe", 0), Some(1));
        assert_eq!(modes.get_or_remember(b"c.exe", 0), None);
        assert_eq!(modes.get_or_remember(b"c.exe", 1), Some(0));
        assert!(RememberedModes::decode(&file[..file.len() - 1]).is_none());
    }
}
