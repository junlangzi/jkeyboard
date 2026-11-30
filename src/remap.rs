// Port of the chord buffering and matching logic in OpenKey CustomKeys.h (GPL-3.0).
use crate::shortcuts::{matches_scope, Chord, Key, Rule};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PhysicalEvent {
    pub vk: u16,
    pub scan_code: u16,
    pub extended: bool,
    pub release: bool,
    pub injected: bool,
    pub extra_info: usize,
}

#[derive(Clone, Copy)]
pub struct Context<'a> {
    pub window: usize,
    pub app: &'a str,
    pub modifiers: u8,
    pub enabled: bool,
}

pub trait Output {
    fn send(&mut self, chord: &Chord) -> bool;
    fn replay(&mut self, events: &[PhysicalEvent]) -> usize;
}

struct Pending {
    key: Key,
    event: PhysicalEvent,
}

pub struct Remapper {
    held: [bool; 512],
    pending: Vec<Pending>,
    window: usize,
    modifiers: u8,
}

impl Default for Remapper {
    fn default() -> Self {
        Self {
            held: [false; 512],
            pending: Vec::new(),
            window: 0,
            modifiers: 0,
        }
    }
}

impl PhysicalEvent {
    fn slot(self) -> usize {
        usize::from(self.vk) + usize::from(self.extended) * 256
    }

    fn key(self) -> Key {
        let vk = if self.extended {
            self.vk
        } else {
            match self.scan_code {
                0x52 => 0x60,
                0x4f => 0x61,
                0x50 => 0x62,
                0x51 => 0x63,
                0x4b => 0x64,
                0x4c => 0x65,
                0x4d => 0x66,
                0x47 => 0x67,
                0x48 => 0x68,
                0x49 => 0x69,
                0x53 => 0x6e,
                _ => self.vk,
            }
        };
        Key {
            vk,
            numpad_enter: self.vk == 0x0d && self.extended,
        }
    }
}

impl Remapper {
    pub fn reset(&mut self) {
        self.held.fill(false);
        self.pending.clear();
    }

    fn finish(
        &mut self,
        context: Context<'_>,
        rules: &[Rule],
        output: &mut impl Output,
        try_rule: bool,
        release: Option<usize>,
    ) {
        if self.pending.is_empty() {
            return;
        }
        if self.window != context.window {
            self.pending.clear();
            return;
        }
        if try_rule && context.enabled {
            let exact = rules.iter().find(|rule| {
                rule.source.modifiers == self.modifiers
                    && rule
                        .source
                        .keys
                        .iter()
                        .copied()
                        .eq(self.pending.iter().map(|item| item.key))
                    && matches_scope(&rule.scope, context.app)
            });
            if exact.is_some_and(|rule| output.send(&rule.target)) {
                self.pending.clear();
                return;
            }
        }

        let mut events: Vec<_> = self.pending.iter().map(|item| item.event).collect();
        if let Some(item) = self
            .pending
            .iter()
            .find(|item| Some(item.event.slot()) == release)
        {
            events.push(PhysicalEvent {
                release: true,
                ..item.event
            });
        }
        let replayed = output.replay(&events);
        for item in self.pending.iter().take(replayed) {
            let index = item.event.slot();
            if Some(index) != release || replayed < events.len() {
                self.held[index] = false;
            }
        }
        self.pending.clear();
    }

    pub fn handle(
        &mut self,
        event: PhysicalEvent,
        context: Context<'_>,
        rules: &[Rule],
        output: &mut impl Output,
    ) -> bool {
        if event.vk >= 256 || event.injected || event.extra_info != 0 {
            return false;
        }
        if self.window != context.window {
            self.reset();
            self.window = context.window;
        }
        let slot = event.slot();
        if event.release {
            let modifier = matches!(event.vk, 0x10..=0x12 | 0x5b | 0x5c | 0xa0..=0xa5);
            if modifier || self.pending.iter().any(|item| item.event.slot() == slot) {
                self.finish(context, rules, output, true, Some(slot));
            }
            return std::mem::replace(&mut self.held[slot], false);
        }
        if self.held[slot] {
            return true;
        }
        if !context.enabled {
            self.finish(context, rules, output, false, None);
            return false;
        }

        let next = event.key();
        for _ in 0..2 {
            if self.pending.is_empty() {
                self.window = context.window;
                self.modifiers = context.modifiers;
            }
            let mut exact = None;
            let mut longer = false;
            if context.modifiers == self.modifiers {
                for rule in rules {
                    let keys = &rule.source.keys;
                    if rule.source.modifiers == self.modifiers
                        && keys.get(self.pending.len()) == Some(&next)
                        && keys
                            .iter()
                            .zip(&self.pending)
                            .all(|(key, item)| *key == item.key)
                        && matches_scope(&rule.scope, context.app)
                    {
                        if keys.len() == self.pending.len() + 1 {
                            exact = Some(rule);
                        } else {
                            longer = true;
                        }
                    }
                }
            }
            if longer {
                self.pending.push(Pending { key: next, event });
                self.held[slot] = true;
                return true;
            }
            if exact.is_some_and(|rule| output.send(&rule.target)) {
                self.pending.clear();
                self.held[slot] = true;
                return true;
            }
            if self.pending.is_empty() {
                return false;
            }
            self.finish(context, rules, output, exact.is_none(), None);
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shortcuts::parse_rules;

    #[derive(Default)]
    struct Transcript {
        sent: Vec<String>,
        replayed: Vec<PhysicalEvent>,
    }

    impl Output for Transcript {
        fn send(&mut self, chord: &Chord) -> bool {
            self.sent.push(chord.label());
            true
        }

        fn replay(&mut self, events: &[PhysicalEvent]) -> usize {
            self.replayed.extend_from_slice(events);
            events.len()
        }
    }

    fn event(key: u8, release: bool) -> PhysicalEvent {
        PhysicalEvent {
            vk: key.into(),
            scan_code: 0,
            extended: false,
            release,
            injected: false,
            extra_info: 0,
        }
    }

    #[test]
    fn resolves_long_chords_and_releases_short_chords() {
        let mut remapper = Remapper::default();
        let mut transcript = Transcript::default();
        let rules = parse_rules("Ctrl+A=F1\nCtrl+A+C=F2\tall\nCtrl+Z+Q=F3\n");
        let context = Context {
            window: 1,
            app: "editor.exe",
            modifiers: 1,
            enabled: true,
        };
        for (key, release) in [
            (b'A', false),
            (b'C', false),
            (b'C', true),
            (b'A', true),
            (b'A', false),
            (b'A', true),
            (b'Z', false),
            (b'Z', true),
        ] {
            assert!(remapper.handle(event(key, release), context, &rules, &mut transcript));
        }
        assert_eq!(transcript.sent, ["F2", "F1"]);
        assert_eq!(transcript.replayed, [event(b'Z', false), event(b'Z', true)]);
    }
    #[test]
    fn user_shortcuts_send_targets_and_respect_scope_and_enabled_state() {
        let rules = parse_rules("Alt+5=F5\tall\nCtrl+PageUp=PageDown\tall\nAlt+Left=VolumeDown\tall\nAlt+Right=VolumeUp\tall\nAlt+Up=BrightnessUp\tall\nAlt+Down=BrightnessDown\tall\n");
        assert_eq!(rules.len(), 6);
        for (key, modifiers, target) in [
            (0x35, 2, "F5"),
            (0x21, 1, "PageDown"),
            (0x25, 2, "VolumeDown"),
            (0x27, 2, "VolumeUp"),
            (0x26, 2, "BrightnessUp"),
            (0x28, 2, "BrightnessDown"),
        ] {
            let mut mapper = Remapper::default();
            let mut output = Transcript::default();
            let context = Context {
                window: 1,
                app: "editor.exe",
                modifiers,
                enabled: true,
            };
            assert!(mapper.handle(event(key, false), context, &rules, &mut output));
            assert!(mapper.handle(event(key, true), context, &rules, &mut output));
            assert_eq!(output.sent, [target]);
            assert!(!mapper.handle(
                event(key, false),
                Context {
                    enabled: false,
                    ..context
                },
                &rules,
                &mut output
            ));
        }
        let rules = parse_rules("Alt+5=F5\t*;!editor.exe\n");
        let mut mapper = Remapper::default();
        let mut output = Transcript::default();
        let context = Context {
            window: 1,
            app: "editor.exe",
            modifiers: 2,
            enabled: true,
        };
        assert!(!mapper.handle(event(0x35, false), context, &rules, &mut output));
        assert!(output.sent.is_empty());
    }

    #[test]
    fn changing_windows_does_not_leave_a_consumed_key_stuck() {
        let rules = parse_rules("A=B\tfirst.exe\n");
        let mut mapper = Remapper::default();
        let mut output = Transcript::default();
        let first = Context {
            window: 1,
            app: "first.exe",
            modifiers: 0,
            enabled: true,
        };
        assert!(mapper.handle(event(b'A', false), first, &rules, &mut output));
        let second = Context {
            window: 2,
            app: "second.exe",
            ..first
        };
        assert!(!mapper.handle(event(b'A', false), second, &rules, &mut output));
    }
}
