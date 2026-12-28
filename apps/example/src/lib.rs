//! Three counters: a small but complete application to copy from.
//!
//! It shows a list, saved state, a notification and unit tests. The guide in
//! `docs/applications/writing-an-app.md` explains it step by step. It is only
//! built into the system with the `example` feature.
#![cfg_attr(not(test), no_std)]

use astra_sdk::{
    Action, AppContext, AppError, AppId, AppMetadata, Application, Event, EventResult, Icon,
    SystemView, Ui,
    embedded_graphics::prelude::*,
    heapless,
    state::{StateError, StateReader, StateWriter},
    widgets::{self, ActionHint, CONTENT_HEIGHT, ListState},
};

const NAMES: [&str; 3] = ["Coffee", "Tea", "Water"];
const ROW_HEIGHT: u32 = 27;
const VISIBLE_ROWS: usize = widgets::visible_rows(CONTENT_HEIGHT, ROW_HEIGHT);

/// 16 rows of 16 pixels; the highest bit is on the left.
static ICON: Icon = Icon([
    0x0000, 0x0000, 0x0000, 0x7FE0, 0x7FFC, 0x7FE6, 0x7FE6, 0x7FE6, 0x7FE6, 0x7FFC, 0x7FE0, 0x3FC0,
    0x0000, 0xFFF0, 0x0000, 0x0000,
]);

/// The example application.
#[derive(Debug, Default)]
pub struct Counters {
    list: ListState,
    counts: [u16; NAMES.len()],
}

impl Application for Counters {
    fn metadata(&self) -> AppMetadata {
        AppMetadata {
            id: AppId("example.counters"),
            name: "Counters",
            description: "Example application",
            icon: &ICON,
        }
    }

    fn on_start(&mut self, _ctx: &mut AppContext<'_>) -> Result<(), AppError> {
        // The value is reused between runs. Reset the view, but keep the data:
        // it was restored before the first start.
        self.list = ListState::default();
        Ok(())
    }

    fn on_event(&mut self, event: Event, ctx: &mut AppContext<'_>) -> EventResult {
        let Event::Input(input) = event else {
            return EventResult::Ignored;
        };
        if self.list.navigate(input.action, NAMES.len(), VISIBLE_ROWS) {
            return EventResult::Handled;
        }
        let Some(count) = self.counts.get_mut(self.list.selected()) else {
            return EventResult::Ignored;
        };
        match input.action {
            Action::Confirm | Action::Right => *count = count.saturating_add(1),
            Action::Left => *count = count.saturating_sub(1),
            Action::Backspace => *count = 0,
            // Ignoring Back lets the system close the application.
            _ => return EventResult::Ignored,
        }
        if *count == 10 {
            ctx.notify("That is a lot!");
        }
        ctx.save_state();
        EventResult::Handled
    }

    fn state_version(&self) -> u8 {
        1
    }

    fn save(&self, out: &mut StateWriter<'_>) -> Result<(), StateError> {
        self.counts.iter().try_for_each(|count| out.u16(*count))
    }

    fn restore(&mut self, version: u8, data: &mut StateReader<'_>) -> Result<(), StateError> {
        if version != 1 {
            return Err(StateError);
        }
        // Read everything before changing `self`: it must stay as it is on error.
        let mut counts = [0; NAMES.len()];
        for count in &mut counts {
            *count = data.u16()?;
        }
        self.counts = counts;
        Ok(())
    }

    fn actions(&self) -> &[ActionHint] {
        const {
            &[
                ActionHint::new("ENTER", "Count"),
                ActionHint::new("BACKSPACE", "Reset"),
                ActionHint::new("ESC", "Close"),
            ]
        }
    }

    fn render(&self, ui: &mut Ui<'_>, _view: &SystemView<'_>) {
        let rows = NAMES.len();
        widgets::list(ui, &self.list, rows, ROW_HEIGHT, |ui, row, index, _| {
            let (colors, fonts) = (ui.theme().colors, ui.theme().fonts);
            let left = row.top_left + Point::new(10, 7);
            ui.text(left, NAMES[index], fonts.title, colors.text);
            if let Ok(count) = heapless::format!(5; "{}", self.counts[index]) {
                let right = row.top_left + Point::new(row.size.width as i32 - 10, 3);
                ui.text_right(right, &count, fonts.large, colors.accent_alt);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use astra_sdk::testing::TestHost;

    #[test]
    fn counts_the_selected_row_and_saves() {
        let (mut app, mut host) = (Counters::default(), TestHost::default());
        host.press_all(&mut app, [Action::Down, Action::Confirm, Action::Confirm]);
        assert_eq!(app.counts, [0, 2, 0]);
        assert!(host.requests.save);
        host.press_all(&mut app, [Action::Left; 5]);
        assert_eq!(app.counts, [0; 3]);
    }

    #[test]
    fn ten_is_reported() {
        let (mut app, mut host) = (Counters::default(), TestHost::default());
        host.press_all(&mut app, [Action::Confirm; 9]);
        assert_eq!(host.notification(), None);
        host.press_all(&mut app, [Action::Confirm]);
        assert_eq!(host.notification(), Some("That is a lot!"));
    }

    #[test]
    fn back_is_left_to_the_system() {
        let (mut app, mut host) = (Counters::default(), TestHost::default());
        assert_eq!(host.press(&mut app, Action::Back), EventResult::Ignored);
    }

    #[test]
    fn counts_survive_a_restart_and_damage_changes_nothing() {
        let app = Counters {
            counts: [1, 500, 3],
            ..Counters::default()
        };
        let mut buffer = [0; 6];
        app.save(&mut StateWriter::new(&mut buffer)).unwrap();
        let mut restored = Counters::default();
        restored.restore(1, &mut StateReader::new(&buffer)).unwrap();
        assert_eq!(restored.counts, app.counts);
        assert!(restored.restore(1, &mut StateReader::new(&[9; 5])).is_err());
        assert_eq!(restored.counts, app.counts);
    }
}
