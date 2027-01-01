use astra_hal::input::KeyEvent;
use embedded_hal::i2c::I2c;

use crate::{layout::Layout, tca8418::Tca8418};

/// The built-in keyboard.
///
/// `Fn` gives the keys printed in a second colour. The arrows also work without it
/// where no text is typed, see [`KeyEvent::navigation`]. Escape works without `Fn`
/// everywhere, and `Fn` gives the character on that key instead. `Opt` is Home and
/// `Fn`+`Enter` is Menu, because the keyboard has no keys for them. F1 to F12 do
/// nothing.
#[derive(Debug)]
pub struct Keyboard<I> {
    chip: Tca8418<I>,
    layout: Layout,
}

impl<I: I2c> Keyboard<I> {
    /// Configures the keyboard controller. The bus may run at up to 1 MHz.
    pub fn new(bus: I) -> Result<Self, I::Error> {
        Ok(Self {
            chip: Tca8418::new(bus)?,
            layout: Layout::new(),
        })
    }

    /// Reports everything that happened since the last call.
    ///
    /// The controller stores ten events. If more happen between two calls, or if
    /// the bus fails, releases may be lost. All held keys are then reported as
    /// released, so that none of them gets stuck.
    pub fn poll(&mut self, mut report: impl FnMut(KeyEvent)) -> Result<(), I::Error> {
        let events = self.chip.poll();
        if events.as_ref().map_or(true, |events| events.overflow) {
            self.layout.release_all().for_each(&mut report);
        }
        events?
            .keys()
            .filter_map(|key| self.layout.handle(key))
            .for_each(report);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use crate::tca8418::{ADDRESS, FIFO};
    use astra_hal::input::{KeyCode, KeyPhase};
    use embedded_hal::i2c::{ErrorKind, ErrorType, Operation};
    use std::{cell::RefCell, collections::VecDeque, rc::Rc, vec, vec::Vec};

    /// Behaves like the chip as far as the datasheet describes what is used.
    struct Chip {
        registers: [u8; 0x30],
        fifo: VecDeque<u8>,
        broken: bool,
    }

    impl Chip {
        fn event(&mut self, raw: u8) {
            if self.fifo.len() == FIFO {
                // Errata: nothing is reported unless both bits are set.
                if self.registers[1] & 0x28 != 0x28 {
                    return;
                }
                self.registers[2] |= 0x08;
                self.fifo.pop_front();
            }
            self.fifo.push_back(raw);
            self.registers[2] |= 0x01;
        }
    }

    #[derive(Clone)]
    struct Bus(Rc<RefCell<Chip>>);

    impl ErrorType for Bus {
        type Error = ErrorKind;
    }

    impl I2c for Bus {
        fn transaction(&mut self, address: u8, ops: &mut [Operation<'_>]) -> Result<(), ErrorKind> {
            assert_eq!(address, ADDRESS);
            let mut chip = self.0.borrow_mut();
            if chip.broken {
                return Err(ErrorKind::Bus);
            }
            match ops {
                [Operation::Write([register, value])] => match register {
                    // Writing a one clears, but not while events are unread.
                    2 => {
                        chip.registers[2] &= !value;
                        chip.registers[2] |= u8::from(!chip.fifo.is_empty());
                    }
                    _ => chip.registers[usize::from(*register)] = *value,
                },
                [Operation::Write([register]), Operation::Read([value])] => {
                    *value = match register {
                        4 => chip.fifo.pop_front().unwrap_or(0),
                        _ => chip.registers[usize::from(*register)],
                    }
                }
                _ => panic!("unexpected transfer"),
            }
            Ok(())
        }
    }

    struct Rig {
        chip: Rc<RefCell<Chip>>,
        keyboard: Keyboard<Bus>,
    }

    impl Rig {
        fn new() -> Self {
            // Left over from a program that ran before.
            let chip = Rc::new(RefCell::new(Chip {
                registers: [0xFF; 0x30],
                fifo: VecDeque::from(vec![0x81; 3]),
                broken: false,
            }));
            let keyboard = Keyboard::new(Bus(chip.clone())).unwrap();
            Self { chip, keyboard }
        }

        /// Presses or releases the key in column `x` and row `y` of the keyboard.
        fn event(&self, (x, y): (u8, u8), pressed: bool) {
            let (row, column) = (x / 2, y + 4 * (x % 2));
            let raw = row * 10 + column + 1;
            let raw = if pressed { raw | 0x80 } else { raw };
            self.chip.borrow_mut().event(raw);
        }

        fn poll(&mut self) -> Vec<(KeyCode, KeyPhase)> {
            let mut events = Vec::new();
            self.keyboard
                .poll(|e| events.push((e.code, e.phase)))
                .unwrap();
            events
        }

        fn tap(&mut self, key: (u8, u8)) -> Vec<KeyCode> {
            self.event(key, true);
            self.event(key, false);
            let events = self.poll();
            if let [(down, KeyPhase::Pressed), (up, KeyPhase::Released)] = events[..] {
                assert_eq!(down, up);
                return vec![down];
            }
            assert!(events.is_empty(), "{events:?}");
            vec![]
        }

        fn row(&mut self, y: u8) -> Vec<KeyCode> {
            (0..14).flat_map(|x| self.tap((x, y))).collect()
        }
    }

    const FN: (u8, u8) = (0, 2);
    const SHIFT: (u8, u8) = (1, 2);
    const UP: (u8, u8) = (11, 2);

    fn chars(text: &str) -> Vec<KeyCode> {
        text.chars().map(KeyCode::Char).collect()
    }

    fn with(mut keys: Vec<KeyCode>, last: KeyCode) -> Vec<KeyCode> {
        keys.push(last);
        keys
    }

    #[test]
    fn every_key_means_what_is_printed_on_it() {
        let mut rig = Rig::new();
        let row = rig.row(0);
        assert_eq!(row[0], KeyCode::Escape);
        assert_eq!(row[1..], with(chars("1234567890-="), KeyCode::Backspace));
        assert_eq!(rig.row(1)[0], KeyCode::Tab);
        assert_eq!(rig.row(1)[1..], chars("qwertyuiop[]\\"));
        assert_eq!(rig.row(2), with(chars("asdfghjkl;'"), KeyCode::Enter));
        assert_eq!(rig.row(3)[0], KeyCode::Home);
        assert_eq!(rig.row(3)[1..], chars("zxcvbnm,./ "));
    }

    #[test]
    fn shift_selects_the_upper_legend() {
        let mut rig = Rig::new();
        rig.event(SHIFT, true);
        assert_eq!(rig.row(0), with(chars("~!@#$%^&*()_+"), KeyCode::Backspace));
        assert_eq!(rig.row(1)[1..], chars("QWERTYUIOP{}|"));
        rig.event(SHIFT, false);
        assert_eq!(rig.tap((1, 1)), chars("q"));
    }

    #[test]
    fn fn_selects_the_coloured_legend() {
        let mut rig = Rig::new();
        rig.event(FN, true);
        assert_eq!(rig.row(0), [KeyCode::Char('`'), KeyCode::Delete]);
        assert_eq!(rig.tap(UP), [KeyCode::Up]);
        assert_eq!(rig.tap((10, 3)), [KeyCode::Left]);
        assert_eq!(rig.tap((11, 3)), [KeyCode::Down]);
        assert_eq!(rig.tap((12, 3)), [KeyCode::Right]);
        assert_eq!(rig.tap((13, 2)), [KeyCode::Menu]);
        // Keys without such a legend keep their meaning.
        assert_eq!(rig.tap((1, 1)), chars("q"));
    }

    #[test]
    fn arrows_are_offered_without_fn_but_not_with_shift() {
        let mut rig = Rig::new();
        let mut navigation = |held: Option<(u8, u8)>, key| {
            held.into_iter().for_each(|held| rig.event(held, true));
            rig.event(key, true);
            rig.event(key, false);
            held.into_iter().for_each(|held| rig.event(held, false));
            let mut offered = Vec::new();
            rig.keyboard.poll(|e| offered.push(e.navigation)).unwrap();
            assert_eq!(offered[0], offered[1], "press and release");
            offered[0]
        };
        assert_eq!(navigation(None, UP), Some(KeyCode::Up));
        assert_eq!(navigation(None, (10, 3)), Some(KeyCode::Left));
        assert_eq!(navigation(None, (11, 3)), Some(KeyCode::Down));
        assert_eq!(navigation(None, (12, 3)), Some(KeyCode::Right));
        assert_eq!(navigation(None, (1, 1)), None);
        assert_eq!(navigation(Some(SHIFT), UP), None);
        assert_eq!(navigation(Some(FN), UP), None);
    }

    #[test]
    fn modifiers_are_reported_with_the_key() {
        let mut rig = Rig::new();
        rig.event((0, 3), true);
        rig.event((2, 3), true);
        rig.event((5, 3), true);
        let mut modifiers = None;
        rig.keyboard
            .poll(|e| modifiers = Some(e.modifiers))
            .unwrap();
        let modifiers = modifiers.unwrap();
        assert!(modifiers.ctrl && modifiers.alt && !modifiers.shift);
    }

    #[test]
    fn a_release_means_the_same_as_its_press() {
        let mut rig = Rig::new();
        rig.event(FN, true);
        rig.event(UP, true);
        rig.event(FN, false);
        rig.event(UP, false);
        let expected = [
            (KeyCode::Up, KeyPhase::Pressed),
            (KeyCode::Up, KeyPhase::Released),
        ];
        assert_eq!(rig.poll(), expected);
    }

    #[test]
    fn nothing_gets_stuck_when_events_are_lost() {
        let mut rig = Rig::new();
        rig.event(SHIFT, true);
        rig.event((1, 1), true);
        assert_eq!(rig.poll(), [(KeyCode::Char('Q'), KeyPhase::Pressed)]);
        // Both releases are pushed out by ten newer events.
        rig.event(SHIFT, false);
        rig.event((1, 1), false);
        for _ in 0..FIFO / 2 {
            rig.event((2, 1), true);
            rig.event((2, 1), false);
        }
        let events = rig.poll();
        assert_eq!(events[0], (KeyCode::Char('Q'), KeyPhase::Released));
        assert_eq!(events[1], (KeyCode::Char('w'), KeyPhase::Pressed));
        assert_eq!(events.len(), 1 + FIFO);
        assert!(rig.poll().is_empty(), "the overflow is reported once");
    }

    #[test]
    fn a_failing_bus_releases_held_keys_and_recovers() {
        let mut rig = Rig::new();
        rig.event((1, 1), true);
        rig.poll();
        rig.chip.borrow_mut().broken = true;
        let mut events = Vec::new();
        let result = rig.keyboard.poll(|e| events.push((e.code, e.phase)));
        assert_eq!(result, Err(ErrorKind::Bus));
        assert_eq!(events, [(KeyCode::Char('q'), KeyPhase::Released)]);
        rig.chip.borrow_mut().broken = false;
        assert_eq!(rig.tap((2, 1)), chars("w"));
    }

    #[test]
    fn events_from_other_pins_are_ignored() {
        let mut rig = Rig::new();
        // Column 8, row 7, numbers that do not exist, and a general input.
        for raw in [0x89, 0x80 | 71, 0x80 | 81, 0x80 | 97, 0xFF] {
            rig.chip.borrow_mut().event(raw);
        }
        assert!(rig.poll().is_empty());
    }

    #[test]
    fn setup_leaves_nothing_from_before() {
        let mut rig = Rig::new();
        assert!(rig.poll().is_empty());
        let chip = rig.chip.borrow();
        assert_eq!(chip.registers[0x01], 0x29);
        assert_eq!(chip.registers[0x1D..=0x22], [0x7F, 0xFF, 0, 0, 0, 0]);
    }
}
