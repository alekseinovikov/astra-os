//! The 56 keys of the Cardputer ADV, 4 rows of 14.

use astra_hal::input::{KeyCode, KeyEvent, KeyPhase, Modifiers};

use crate::tca8418::RawKey;

const WIDTH: usize = 14;
const KEYS: usize = 4 * WIDTH;

const FN: usize = 2 * WIDTH;
const SHIFT: usize = 2 * WIDTH + 1;
const CTRL: usize = 3 * WIDTH;
const OPT: usize = 3 * WIDTH + 1;
const ALT: usize = 3 * WIDTH + 2;

const BACKSPACE: u8 = 0x08;
/// A zero marks the keys above.
const PLAIN: &[u8; KEYS] = b"`1234567890-=\x08\tqwertyuiop[]\\\0\0asdfghjkl;'\r\0\0\0zxcvbnm,./ ";
const SHIFTED: &[u8; KEYS] = b"~!@#$%^&*()_+\x08\tQWERTYUIOP{}|\0\0ASDFGHJKL:\"\r\0\0\0ZXCVBNM<>? ";

/// Where a key of the electrical matrix is on the keyboard.
fn position(key: RawKey) -> Option<usize> {
    let (row, column) = (usize::from(key.row), usize::from(key.column));
    (row < 7 && column < 8).then(|| (column % 4) * WIDTH + row * 2 + column / 4)
}

/// The keys printed in a second colour. `None` for F1 to F12, which the system
/// does not have.
fn fn_layer(plain: u8) -> Option<KeyCode> {
    Some(match plain {
        BACKSPACE => KeyCode::Delete,
        // Not printed on the key.
        b'\r' => KeyCode::Menu,
        b'0'..=b'9' | b'-' | b'=' => return None,
        _ => arrow(plain).unwrap_or(base(plain)),
    })
}

fn arrow(plain: u8) -> Option<KeyCode> {
    Some(match plain {
        b';' => KeyCode::Up,
        b',' => KeyCode::Left,
        b'.' => KeyCode::Down,
        b'/' => KeyCode::Right,
        _ => return None,
    })
}

fn base(character: u8) -> KeyCode {
    match character {
        BACKSPACE => KeyCode::Backspace,
        b'\t' => KeyCode::Tab,
        b'\r' => KeyCode::Enter,
        _ => KeyCode::Char(character.into()),
    }
}

/// Turns positions into logical keys and remembers which are held.
#[derive(Debug)]
pub struct Layout {
    /// What each held key meant when it went down. Its release has to mean the
    /// same, even if `Fn` or `Shift` was released first.
    held: [Option<KeyCode>; KEYS],
    modifiers: Modifiers,
    function: bool,
}

impl Layout {
    pub const fn new() -> Self {
        Self {
            held: [None; KEYS],
            modifiers: Modifiers {
                shift: false,
                ctrl: false,
                alt: false,
            },
            function: false,
        }
    }

    pub fn handle(&mut self, key: RawKey) -> Option<KeyEvent> {
        let position = position(key)?;
        match position {
            FN => self.function = key.pressed,
            SHIFT => self.modifiers.shift = key.pressed,
            CTRL => self.modifiers.ctrl = key.pressed,
            ALT => self.modifiers.alt = key.pressed,
            _ => {
                let held = self.held.get_mut(position)?;
                let (code, phase) = if key.pressed {
                    *held = code(position, self.modifiers.shift, self.function);
                    (*held, KeyPhase::Pressed)
                } else {
                    (held.take(), KeyPhase::Released)
                };
                // Shift and Fn have already chosen between the legends.
                let navigation = match code {
                    Some(KeyCode::Char(c)) => u8::try_from(c).ok().and_then(arrow),
                    _ => None,
                };
                return code.map(|code| KeyEvent {
                    code,
                    navigation,
                    modifiers: self.modifiers,
                    phase,
                });
            }
        }
        None
    }

    /// Releases every key. Needed when releases may have been lost: without it a
    /// key would repeat, or Shift stay on, until it is pressed again.
    pub fn release_all(&mut self) -> impl Iterator<Item = KeyEvent> {
        let held = core::mem::replace(self, Self::new()).held;
        held.into_iter().flatten().map(|code| KeyEvent {
            code,
            navigation: None,
            modifiers: Modifiers::default(),
            phase: KeyPhase::Released,
        })
    }
}

fn code(position: usize, shift: bool, function: bool) -> Option<KeyCode> {
    if position == OPT {
        // The keyboard has no key for the launcher.
        return Some(KeyCode::Home);
    }
    let plain = *PLAIN.get(position)?;
    if plain == b'`' && !shift {
        // Swapped: Escape is needed all the time, the character almost never.
        return Some(if function {
            base(plain)
        } else {
            KeyCode::Escape
        });
    }
    if function {
        fn_layer(plain)
    } else if shift {
        SHIFTED.get(position).copied().map(base)
    } else {
        Some(base(plain))
    }
}
