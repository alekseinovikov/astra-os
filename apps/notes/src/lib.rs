//! Short text notes. The first line of a note is its title.
//!
//! Notes stay in memory while the system runs and are saved after changes. On
//! a device without storage they are lost on restart, and the user is told so.
#![cfg_attr(not(test), no_std)]

use astra_sdk::{
    Action, AppContext, AppError, AppId, AppMetadata, Application, Event, EventResult, Icon,
    SystemView, Ui,
    display::WIDTH,
    embedded_graphics::prelude::*,
    heapless::Vec,
    state::{StateError, StateReader, StateWriter},
    text::TextBuffer,
    widgets::{self, ActionHint, CONTENT_HEIGHT, ListState, TEXT_LINE_HEIGHT},
};

/// Maximum number of notes.
const MAX_NOTES: usize = 8;
/// Maximum size of a note in bytes.
const NOTE_SIZE: usize = 512;

const ROW_HEIGHT: u32 = 18;
const VISIBLE_ROWS: usize = widgets::visible_rows(CONTENT_HEIGHT, ROW_HEIGHT);
const COLUMNS: usize = widgets::text_columns(WIDTH as u32);
const EDITOR_ROWS: usize = widgets::visible_rows(CONTENT_HEIGHT, TEXT_LINE_HEIGHT);

static ICON: Icon = Icon([
    0x0000, 0x3FF0, 0x3FF8, 0x3FFC, 0x3FFC, 0x300C, 0x3FFC, 0x3FFC, 0x300C, 0x3FFC, 0x3FFC, 0x307C,
    0x3FFC, 0x3FFC, 0x3FFC, 0x0000,
]);

type Note = TextBuffer<NOTE_SIZE>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Mode {
    #[default]
    List,
    /// Editing a note, showing it from this wrapped line on.
    Edit { index: usize, scroll: usize },
    /// Asking whether to delete a note.
    Delete { index: usize, confirmed: bool },
}

/// The notes application.
#[derive(Debug, Default)]
pub struct Notes {
    notes: Vec<Note, MAX_NOTES>,
    /// Row 0 creates a note; the notes follow.
    list: ListState,
    mode: Mode,
}

fn title(note: &Note) -> &str {
    note.text()
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("Untitled")
}

impl Notes {
    fn select(&mut self, row: usize) {
        self.list.select(row, self.notes.len() + 1, VISIBLE_ROWS);
    }

    fn on_list(&mut self, action: Action, ctx: &mut AppContext<'_>) -> EventResult {
        let rows = self.notes.len() + 1;
        let selected = self.list.selected().checked_sub(1);
        match action {
            Action::Up | Action::FocusPrevious => self.list.previous(rows, VISIBLE_ROWS),
            Action::Down | Action::FocusNext => self.list.next(rows, VISIBLE_ROWS),
            Action::Confirm => match selected {
                Some(index) => self.edit(index),
                None if self.notes.push(Note::new()).is_ok() => self.edit(self.notes.len() - 1),
                None => ctx.notify("All notes are in use"),
            },
            Action::Backspace | Action::Delete => {
                if let Some(index) = selected {
                    self.mode = Mode::Delete {
                        index,
                        confirmed: false,
                    };
                }
            }
            _ => return EventResult::Ignored,
        }
        EventResult::Handled
    }

    fn edit(&mut self, index: usize) {
        self.mode = Mode::Edit { index, scroll: 0 };
        self.scroll_to_cursor();
    }

    fn scroll_to_cursor(&mut self) {
        if let Mode::Edit { index, scroll } = &mut self.mode
            && let Some(note) = self.notes.get(*index)
        {
            let (row, _) = note.position(COLUMNS);
            *scroll = widgets::scroll_to(row, *scroll, EDITOR_ROWS);
        }
    }

    fn on_edit(&mut self, index: usize, action: Action, ctx: &mut AppContext<'_>) -> EventResult {
        let Some(note) = self.notes.get_mut(index) else {
            return EventResult::Ignored;
        };
        if matches!(
            action,
            Action::Text(_) | Action::Confirm | Action::Backspace | Action::Delete
        ) {
            ctx.save_state();
        }
        match action {
            Action::Back => {
                self.finish_editing(index);
                return EventResult::Handled;
            }
            Action::Text(c) => Self::insert(note, c, ctx),
            Action::Confirm => Self::insert(note, '\n', ctx),
            Action::Backspace => note.backspace(),
            Action::Delete => note.delete(),
            Action::Left => _ = note.left(),
            Action::Right => _ = note.right(),
            Action::Up => note.up(COLUMNS),
            Action::Down => note.down(COLUMNS),
            _ => return EventResult::Ignored,
        }
        self.scroll_to_cursor();
        EventResult::Handled
    }

    fn insert(note: &mut Note, c: char, ctx: &mut AppContext<'_>) {
        if note.insert(c).is_err() {
            ctx.notify("This note is full");
        }
    }

    /// Returns to the list. A note without any text is dropped.
    fn finish_editing(&mut self, index: usize) {
        self.mode = Mode::List;
        if self.notes.get(index).is_some_and(Note::is_empty) {
            self.notes.remove(index);
            self.select(index);
        } else {
            self.select(index + 1);
        }
    }

    fn on_delete(
        &mut self,
        index: usize,
        confirmed: bool,
        action: Action,
        ctx: &mut AppContext<'_>,
    ) -> EventResult {
        match action {
            Action::Left | Action::Right | Action::FocusNext | Action::FocusPrevious => {
                let confirmed = match action {
                    Action::Left => false,
                    Action::Right => true,
                    _ => !confirmed,
                };
                self.mode = Mode::Delete { index, confirmed };
            }
            Action::Confirm => {
                self.mode = Mode::List;
                if confirmed && index < self.notes.len() {
                    self.notes.remove(index);
                    self.select(self.list.selected());
                    ctx.save_state();
                }
            }
            Action::Back => self.mode = Mode::List,
            _ => return EventResult::Ignored,
        }
        EventResult::Handled
    }

    fn render_list(&self, ui: &mut Ui<'_>) {
        let rows = self.notes.len() + 1;
        widgets::list(ui, &self.list, rows, ROW_HEIGHT, |ui, row, index, _| {
            let (colors, font) = (ui.theme().colors, ui.theme().fonts.body);
            let origin = row.top_left + Point::new(10, 4);
            match index.checked_sub(1).and_then(|i| self.notes.get(i)) {
                Some(note) => {
                    let width = row.size.width - 20;
                    ui.text_ellipsis(origin, title(note), width, font, colors.text);
                }
                None => ui.text(origin, "+ New note", font, colors.accent),
            }
        });
    }
}

impl Application for Notes {
    fn metadata(&self) -> AppMetadata {
        AppMetadata {
            id: AppId("astra.notes"),
            name: "Notes",
            description: "Short texts",
            icon: &ICON,
        }
    }

    fn on_start(&mut self, ctx: &mut AppContext<'_>) -> Result<(), AppError> {
        self.mode = Mode::List;
        self.list = ListState::default();
        if !ctx.view().persistent {
            ctx.notify("Notes are lost on restart");
        }
        Ok(())
    }

    fn on_event(&mut self, event: Event, ctx: &mut AppContext<'_>) -> EventResult {
        let Event::Input(input) = event else {
            return EventResult::Ignored;
        };
        match self.mode {
            Mode::List => self.on_list(input.action, ctx),
            Mode::Edit { index, .. } => self.on_edit(index, input.action, ctx),
            Mode::Delete { index, confirmed } => {
                self.on_delete(index, confirmed, input.action, ctx)
            }
        }
    }

    fn on_stop(&mut self, _ctx: &mut AppContext<'_>) {
        if let Mode::Edit { index, .. } = self.mode {
            self.finish_editing(index);
        }
    }

    fn state_version(&self) -> u8 {
        1
    }

    fn save(&self, out: &mut StateWriter<'_>) -> Result<(), StateError> {
        // A note that was just created is still empty and not worth saving.
        let notes = || self.notes.iter().filter(|n| !n.is_empty());
        out.u8(notes().count() as u8)?;
        notes().try_for_each(|note| out.str(note.text()))
    }

    fn restore(&mut self, version: u8, data: &mut StateReader<'_>) -> Result<(), StateError> {
        if version != 1 {
            return Err(StateError);
        }
        let mut notes = Vec::new();
        for _ in 0..data.u8()? {
            let note = Note::from_text(data.str()?).map_err(|_| StateError)?;
            notes.push(note).map_err(|_| StateError)?;
        }
        self.notes = notes;
        Ok(())
    }

    fn actions(&self) -> &[ActionHint] {
        match self.mode {
            Mode::List => {
                const {
                    &[
                        ActionHint::new("ENTER", "Open"),
                        ActionHint::new("BACKSPACE", "Delete"),
                        ActionHint::new("ESC", "Close"),
                    ]
                }
            }
            Mode::Edit { .. } => {
                const {
                    &[
                        ActionHint::new("ENTER", "New line"),
                        ActionHint::new("ESC", "Done"),
                    ]
                }
            }
            Mode::Delete { .. } => {
                const {
                    &[
                        ActionHint::new("LEFT/RIGHT", "Choose"),
                        ActionHint::new("ENTER", "Confirm"),
                        ActionHint::new("ESC", "Cancel"),
                    ]
                }
            }
        }
    }

    fn render(&self, ui: &mut Ui<'_>, _view: &SystemView<'_>) {
        match self.mode {
            Mode::List => self.render_list(ui),
            Mode::Edit { index, scroll } => {
                if let Some(note) = self.notes.get(index) {
                    widgets::text_area(ui, note, scroll);
                }
            }
            Mode::Delete { index, confirmed } => {
                self.render_list(ui);
                let name = self.notes.get(index).map_or("", title);
                let answers = ["Cancel", "Delete"];
                widgets::dialog(ui, "Delete note?", name, answers, confirmed.into());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use astra_sdk::{
        InputEvent, Settings, Timestamp,
        host::{Requests, Timers},
        system::{PlatformInfo, SystemStatus},
    };

    /// Runs actions and returns the last notification.
    fn act(
        notes: &mut Notes,
        actions: impl IntoIterator<Item = Action>,
    ) -> Option<std::string::String> {
        let platform = PlatformInfo {
            name: "Test",
            cpu: "test",
            simulated: true,
            version: "0",
        };
        let (mut timers, mut requests) = (Timers::default(), Requests::default());
        for action in actions {
            let view = SystemView {
                now: Timestamp::BOOT,
                status: &SystemStatus::default(),
                platform: &platform,
                persistent: false,
                settings: Settings::default(),
                apps: &[],
            };
            let mut ctx = AppContext::new(view, &mut timers, &mut requests);
            let repeat = false;
            let _ = notes.on_event(Event::Input(InputEvent { action, repeat }), &mut ctx);
        }
        requests.notification.map(|n| n.as_str().into())
    }

    fn write(notes: &mut Notes, text: &str) {
        notes.select(0);
        act(notes, [Action::Confirm]);
        act(notes, text.chars().map(Action::Text));
        act(notes, [Action::Back]);
    }

    fn titles(notes: &Notes) -> std::vec::Vec<&str> {
        notes.notes.iter().map(title).collect()
    }

    #[test]
    fn creates_edits_and_selects_notes() {
        let mut notes = Notes::default();
        write(&mut notes, "one");
        write(&mut notes, "two");
        assert_eq!(notes.list.selected(), 2);
        act(
            &mut notes,
            [Action::Up, Action::Confirm, Action::Text('!'), Action::Back],
        );
        assert_eq!(titles(&notes), ["one!", "two"]);
    }

    #[test]
    fn empty_notes_are_dropped() {
        let mut notes = Notes::default();
        write(&mut notes, "");
        assert!(notes.notes.is_empty());
        assert_eq!(notes.mode, Mode::List);
    }

    #[test]
    fn deleting_needs_a_confirmation() {
        use Action::{Back, Backspace, Confirm, Right};
        let mut notes = Notes::default();
        write(&mut notes, "one");
        write(&mut notes, "two");
        act(&mut notes, [Backspace, Confirm]);
        act(&mut notes, [Backspace, Right, Back]);
        assert_eq!(notes.notes.len(), 2);
        act(&mut notes, [Backspace, Right, Confirm]);
        assert_eq!(titles(&notes), ["one"]);
        assert_eq!(notes.list.selected(), 1);
        act(&mut notes, [Backspace, Right, Confirm]);
        // Only "New note" is left, and it cannot be deleted.
        act(&mut notes, [Backspace]);
        assert_eq!((notes.list.selected(), notes.mode), (0, Mode::List));
    }

    #[test]
    fn limits_are_reported_without_losing_text() {
        let mut notes = Notes::default();
        (0..MAX_NOTES).for_each(|_| write(&mut notes, "x"));
        notes.select(0);
        let message = act(&mut notes, [Action::Confirm]);
        assert_eq!(message.as_deref(), Some("All notes are in use"));

        act(&mut notes, [Action::Down, Action::Confirm]);
        let message = act(&mut notes, [Action::Text('y'); NOTE_SIZE]);
        assert_eq!(message.as_deref(), Some("This note is full"));
        assert_eq!(notes.notes[0].text().len(), NOTE_SIZE);
    }

    #[test]
    fn a_full_notebook_fits_into_the_state() {
        let mut notes = Notes::default();
        for _ in 0..MAX_NOTES {
            let note = Note::from_text(&"n".repeat(NOTE_SIZE)).unwrap();
            notes.notes.push(note).unwrap();
        }
        // The capacity guaranteed by the system.
        let mut buffer = [0; 4608];
        let mut out = StateWriter::new(&mut buffer);
        notes.save(&mut out).unwrap();
        let mut restored = Notes::default();
        restored.restore(1, &mut StateReader::new(&buffer)).unwrap();
        assert_eq!(restored.notes, notes.notes);
    }

    #[test]
    fn damaged_state_changes_nothing() {
        let mut notes = Notes::default();
        write(&mut notes, "kept");
        // Announces two notes but contains one.
        let data = [2, 1, 0, b'x'];
        assert!(notes.restore(1, &mut StateReader::new(&data)).is_err());
        assert!(notes.restore(9, &mut StateReader::new(&[0])).is_err());
        assert_eq!(titles(&notes), ["kept"]);
    }

    #[test]
    fn the_title_is_the_first_line_with_text() {
        let mut notes = Notes::default();
        act(&mut notes, [Action::Confirm, Action::Confirm]);
        act(&mut notes, "  milk".chars().map(Action::Text));
        act(&mut notes, [Action::Back]);
        assert_eq!(titles(&notes), ["milk"]);
    }
}
