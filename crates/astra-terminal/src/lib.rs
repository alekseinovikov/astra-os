//! Turns the bytes a serial terminal sends into keys.
//!
//! Used where no real keyboard is available, such as in QEMU. A terminal does
//! not report releases, so holding a key repeats at the terminal's own rate.
//! Text is limited to ASCII.
#![no_std]

use astra_hal::input::KeyCode;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum State {
    #[default]
    Ground,
    /// After ESC, which is also a key of its own.
    Escape,
    /// Inside `ESC [` or `ESC O`, with the last digit seen.
    Sequence(u8),
}

/// Decodes one byte at a time.
#[derive(Clone, Copy, Debug, Default)]
pub struct Decoder(State);

impl Decoder {
    /// Creates a decoder.
    pub const fn new() -> Self {
        Self(State::Ground)
    }

    /// Takes the next byte and returns the key it completes.
    pub fn push(&mut self, byte: u8) -> Option<KeyCode> {
        match (core::mem::take(&mut self.0), byte) {
            (State::Escape, b'[' | b'O') => {
                self.0 = State::Sequence(0);
                None
            }
            (State::Escape, 0x1B) => {
                self.0 = State::Escape;
                Some(KeyCode::Escape)
            }
            // Alt with a key. The system has no use for it.
            (State::Escape, _) => None,
            (State::Sequence(digit), _) => match byte {
                b'0'..=b'9' | b';' => {
                    self.0 = State::Sequence(byte);
                    None
                }
                b'A' => Some(KeyCode::Up),
                b'B' => Some(KeyCode::Down),
                b'C' => Some(KeyCode::Right),
                b'D' => Some(KeyCode::Left),
                b'H' => Some(KeyCode::Home),
                b'~' => match digit {
                    b'1' | b'7' => Some(KeyCode::Home),
                    b'3' => Some(KeyCode::Delete),
                    _ => None,
                },
                _ => None,
            },
            (State::Ground, _) => match byte {
                0x1B => {
                    self.0 = State::Escape;
                    None
                }
                b'\r' | b'\n' => Some(KeyCode::Enter),
                b'\t' => Some(KeyCode::Tab),
                0x08 | 0x7F => Some(KeyCode::Backspace),
                // Ctrl+L, because many terminals keep Home for themselves.
                0x0C => Some(KeyCode::Home),
                b' '..=b'~' => Some(KeyCode::Char(byte.into())),
                _ => None,
            },
        }
    }

    /// Has to be called when no byte arrived for some 50 milliseconds. Only
    /// then can the Escape key be told from the start of a sequence.
    pub fn idle(&mut self) -> Option<KeyCode> {
        let state = core::mem::take(&mut self.0);
        (state == State::Escape).then_some(KeyCode::Escape)
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec::Vec;

    fn keys(bytes: &[u8]) -> Vec<KeyCode> {
        let mut decoder = Decoder::new();
        let mut keys: Vec<_> = bytes.iter().filter_map(|b| decoder.push(*b)).collect();
        keys.extend(decoder.idle());
        keys
    }

    #[test]
    fn plain_keys() {
        let expected = [
            KeyCode::Char('a'),
            KeyCode::Char('~'),
            KeyCode::Enter,
            KeyCode::Backspace,
            KeyCode::Home,
        ];
        assert_eq!(keys(b"a~\r\x7f\x0c"), expected);
    }

    #[test]
    fn sequences() {
        let expected = [KeyCode::Up, KeyCode::Left, KeyCode::Delete, KeyCode::Home];
        assert_eq!(keys(b"\x1b[A\x1bOD\x1b[3~\x1b[H"), expected);
        assert_eq!(keys(b"\x1b[1;5C"), [KeyCode::Right]);
        assert_eq!(keys(b"\x1b[24~x"), [KeyCode::Char('x')]);
    }

    #[test]
    fn escape_is_a_key_only_when_nothing_follows() {
        assert_eq!(keys(b"\x1b"), [KeyCode::Escape]);
        assert_eq!(keys(b"\x1b\x1b"), [KeyCode::Escape; 2]);
        assert_eq!(keys(b"\x1b["), []);
    }
}
