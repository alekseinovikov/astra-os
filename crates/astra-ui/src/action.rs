/// What the user meant, independent of which physical key was used.
///
/// More actions may follow, so a `match` needs a `_` arm that ignores them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Action {
    /// Move up.
    Up,
    /// Move down.
    Down,
    /// Move left.
    Left,
    /// Move right.
    Right,
    /// Activate the focused item.
    Confirm,
    /// Go back. If the application ignores it, the application is closed.
    Back,
    /// Open the context menu.
    Menu,
    /// Delete the previous character.
    Backspace,
    /// Delete the next character, or clear.
    Delete,
    /// Move focus forward.
    FocusNext,
    /// Move focus backward.
    FocusPrevious,
    /// A printable character.
    Text(char),
}
