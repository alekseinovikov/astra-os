use astra_hal::{
    input::{KeyCode, KeyEvent, KeyPhase, Modifiers},
    time::Timestamp,
};
use astra_sdk::{Action, RepeatSpeed};

/// What a key press means to the system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Intent {
    /// Reserved by the system: return to the launcher.
    Home,
    /// Delivered to the active application.
    Action(Action),
}

fn interpret(code: KeyCode, modifiers: Modifiers) -> Option<Intent> {
    let action = match code {
        KeyCode::Home => return Some(Intent::Home),
        // Ctrl and Alt combinations are not text. None are assigned yet.
        KeyCode::Char(_) if modifiers.ctrl || modifiers.alt => return None,
        KeyCode::Char(c) => Action::Text(c),
        KeyCode::Enter => Action::Confirm,
        KeyCode::Escape => Action::Back,
        KeyCode::Backspace => Action::Backspace,
        KeyCode::Delete => Action::Delete,
        KeyCode::Tab if modifiers.shift => Action::FocusPrevious,
        KeyCode::Tab => Action::FocusNext,
        KeyCode::Up => Action::Up,
        KeyCode::Down => Action::Down,
        KeyCode::Left => Action::Left,
        KeyCode::Right => Action::Right,
        KeyCode::Menu => Action::Menu,
    };
    Some(Intent::Action(action))
}

/// Only actions that are safe to run many times in a row repeat.
fn repeats(action: Action) -> bool {
    matches!(
        action,
        Action::Up
            | Action::Down
            | Action::Left
            | Action::Right
            | Action::Backspace
            | Action::Text(_)
    )
}

#[derive(Clone, Copy, Debug)]
struct Held {
    code: KeyCode,
    action: Action,
    next: Timestamp,
}

/// Turns raw key transitions into semantic actions and generates repeats for
/// the most recently pressed key.
#[derive(Debug)]
pub(crate) struct Keyboard {
    /// `None` turns repeating off.
    speed: Option<RepeatSpeed>,
    held: Option<Held>,
}

impl Keyboard {
    pub const fn new(speed: Option<RepeatSpeed>) -> Self {
        Self { speed, held: None }
    }

    /// Changes the speed. A held key continues at the new one.
    pub fn set_speed(&mut self, speed: Option<RepeatSpeed>) {
        self.speed = speed;
        if speed.is_none() {
            self.held = None;
        }
    }

    /// `typing` tells whether the active application is taking text.
    pub fn handle(&mut self, event: KeyEvent, now: Timestamp, typing: bool) -> Option<Intent> {
        if event.phase == KeyPhase::Released {
            if self.held.is_some_and(|h| h.code == event.code) {
                self.held = None;
            }
            return None;
        }
        let command = event.modifiers.ctrl || event.modifiers.alt;
        let code = match event.navigation {
            Some(navigation) if !typing && !command => navigation,
            _ => event.code,
        };
        let intent = interpret(code, event.modifiers);
        self.held = match (intent, self.speed) {
            (Some(Intent::Action(action)), Some(speed)) if repeats(action) => Some(Held {
                code: event.code,
                action,
                next: now + speed.delay(),
            }),
            _ => None,
        };
        intent
    }

    /// Returns at most one repeat per call. Late calls do not cause a burst.
    pub fn poll_repeat(&mut self, now: Timestamp) -> Option<Action> {
        let speed = self.speed?;
        let held = self.held.as_mut().filter(|h| h.next <= now)?;
        held.next = now + speed.interval();
        Some(held.action)
    }

    pub fn next_deadline(&self) -> Option<Timestamp> {
        self.held.map(|h| h.next)
    }

    /// Forgets the held key, for example when the focus changes.
    pub fn reset(&mut self) {
        self.held = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn at(ms: u64) -> Timestamp {
        Timestamp::from_millis(ms)
    }

    fn key(code: KeyCode, phase: KeyPhase) -> KeyEvent {
        KeyEvent {
            code,
            navigation: None,
            modifiers: Modifiers::default(),
            phase,
        }
    }

    #[test]
    fn holding_a_key_repeats_without_bursts() {
        let mut kb = Keyboard::new(Some(RepeatSpeed::Normal));
        let intent = kb.handle(key(KeyCode::Down, KeyPhase::Pressed), at(0), false);
        assert_eq!(intent, Some(Intent::Action(Action::Down)));
        assert_eq!(kb.poll_repeat(at(399)), None);
        assert_eq!(kb.poll_repeat(at(400)), Some(Action::Down));
        assert_eq!(kb.poll_repeat(at(400)), None);
        assert_eq!(kb.poll_repeat(at(5000)), Some(Action::Down));
        assert_eq!(kb.poll_repeat(at(5000)), None);
        kb.handle(key(KeyCode::Down, KeyPhase::Released), at(5001), false);
        assert_eq!(kb.poll_repeat(at(9000)), None);
    }

    #[test]
    fn repeating_can_be_turned_off_while_a_key_is_held() {
        let mut kb = Keyboard::new(Some(RepeatSpeed::Fast));
        kb.handle(key(KeyCode::Down, KeyPhase::Pressed), at(0), false);
        assert_eq!(kb.poll_repeat(at(250)), Some(Action::Down));
        kb.set_speed(None);
        assert_eq!(kb.poll_repeat(at(900)), None);
        kb.handle(key(KeyCode::Down, KeyPhase::Pressed), at(1000), false);
        assert_eq!(kb.next_deadline(), None);
    }

    #[test]
    fn a_shared_key_is_an_arrow_unless_text_is_typed() {
        let shared = |phase| KeyEvent {
            navigation: Some(KeyCode::Up),
            ..key(KeyCode::Char(';'), phase)
        };
        let mut kb = Keyboard::new(Some(RepeatSpeed::Normal));
        let intent = kb.handle(shared(KeyPhase::Pressed), at(0), false);
        assert_eq!(intent, Some(Intent::Action(Action::Up)));
        assert_eq!(kb.poll_repeat(at(400)), Some(Action::Up));
        kb.handle(shared(KeyPhase::Released), at(401), false);
        assert_eq!(kb.next_deadline(), None);

        let intent = kb.handle(shared(KeyPhase::Pressed), at(500), true);
        assert_eq!(intent, Some(Intent::Action(Action::Text(';'))));

        let mut with_ctrl = shared(KeyPhase::Pressed);
        with_ctrl.modifiers.ctrl = true;
        assert_eq!(kb.handle(with_ctrl, at(600), false), None);
    }

    #[test]
    fn releasing_another_key_keeps_the_repeat() {
        let mut kb = Keyboard::new(Some(RepeatSpeed::Normal));
        kb.handle(key(KeyCode::Up, KeyPhase::Pressed), at(0), false);
        kb.handle(key(KeyCode::Down, KeyPhase::Pressed), at(10), false);
        kb.handle(key(KeyCode::Up, KeyPhase::Released), at(20), false);
        assert_eq!(kb.poll_repeat(at(500)), Some(Action::Down));
    }

    #[test]
    fn confirm_and_back_never_repeat() {
        for code in [KeyCode::Enter, KeyCode::Escape, KeyCode::Home] {
            let mut kb = Keyboard::new(Some(RepeatSpeed::Normal));
            kb.handle(key(code, KeyPhase::Pressed), at(0), false);
            assert_eq!(kb.next_deadline(), None);
        }
    }

    #[test]
    fn control_combinations_are_not_text() {
        let ctrl = Modifiers {
            ctrl: true,
            ..Modifiers::default()
        };
        assert_eq!(interpret(KeyCode::Char('c'), ctrl), None);
        let shift = Modifiers {
            shift: true,
            ..Modifiers::default()
        };
        assert_eq!(
            interpret(KeyCode::Tab, shift),
            Some(Intent::Action(Action::FocusPrevious))
        );
    }
}
