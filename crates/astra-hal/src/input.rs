//! Raw keyboard input as reported by a platform.
//!
//! Platforms resolve their own layout (including `Fn` layers) and report the
//! resulting logical key. Turning keys into semantic actions and generating
//! repeats is the job of the core, so both behave the same everywhere.

/// A logical key after the platform applied its layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyCode {
    /// A key producing a printable character, with Shift already applied.
    Char(char),
    /// Enter / OK.
    Enter,
    /// Escape.
    Escape,
    /// Delete the character before the cursor.
    Backspace,
    /// Forward delete.
    Delete,
    /// Focus traversal.
    Tab,
    /// Arrow up.
    Up,
    /// Arrow down.
    Down,
    /// Arrow left.
    Left,
    /// Arrow right.
    Right,
    /// Return to the launcher.
    Home,
    /// Context menu.
    Menu,
}

/// Modifier keys held while a key was pressed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    /// Shift.
    pub shift: bool,
    /// Control.
    pub ctrl: bool,
    /// Alt / Option.
    pub alt: bool,
}

/// Whether a key went down or up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyPhase {
    /// The key went down.
    Pressed,
    /// The key went up.
    Released,
}

/// One raw key transition. Platforms must not send auto-repeats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyEvent {
    /// The logical key.
    pub code: KeyCode,
    /// What the key means instead where no text is typed. For keyboards that
    /// have arrows only as a second legend on character keys.
    pub navigation: Option<KeyCode>,
    /// Modifiers at the time of the transition.
    pub modifiers: Modifiers,
    /// Press or release.
    pub phase: KeyPhase,
}
