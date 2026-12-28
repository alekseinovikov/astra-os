//! The home application: lists installed applications and opens them.
#![cfg_attr(not(test), no_std)]

use astra_sdk::{
    Action, AppContext, AppId, AppMetadata, AppState, Application, Event, EventResult, Icon,
    SystemView, Ui,
    embedded_graphics::{prelude::*, primitives::Rectangle},
    widgets::{self, ActionHint, CONTENT_HEIGHT, ListState},
};

const ROW_HEIGHT: u32 = 27;
const VISIBLE_ROWS: usize = widgets::visible_rows(CONTENT_HEIGHT, ROW_HEIGHT);

static ICON: Icon = Icon([
    0x0000, 0x7E7E, 0x7E7E, 0x7E7E, 0x7E7E, 0x7E7E, 0x7E7E, 0x0000, 0x0000, 0x7E7E, 0x7E7E, 0x7E7E,
    0x7E7E, 0x7E7E, 0x7E7E, 0x0000,
]);

/// The application launcher. Must be registered first.
#[derive(Debug, Default)]
pub struct Launcher {
    list: ListState,
}

impl Application for Launcher {
    fn metadata(&self) -> AppMetadata {
        AppMetadata {
            id: AppId("astra.launcher"),
            name: "Launcher",
            description: "Home screen",
            icon: &ICON,
        }
    }

    fn on_event(&mut self, event: Event, ctx: &mut AppContext<'_>) -> EventResult {
        let Event::Input(input) = event else {
            return EventResult::Ignored;
        };
        // The launcher itself is always the first entry.
        let apps = ctx.view().apps.get(1..).unwrap_or_default();
        match input.action {
            Action::Up | Action::FocusPrevious => self.list.previous(apps.len(), VISIBLE_ROWS),
            Action::Down | Action::FocusNext => self.list.next(apps.len(), VISIBLE_ROWS),
            Action::Confirm => {
                if let Some(app) = apps.get(self.list.selected()) {
                    ctx.launch(app.metadata.id);
                }
            }
            _ => return EventResult::Ignored,
        }
        EventResult::Handled
    }

    fn actions(&self) -> &[ActionHint] {
        const {
            &[
                ActionHint::new("ENTER", "Open"),
                ActionHint::new("UP/DOWN", "Select"),
            ]
        }
    }

    fn render(&self, ui: &mut Ui<'_>, view: &SystemView<'_>) {
        let apps = view.apps.get(1..).unwrap_or_default();
        widgets::list(
            ui,
            &self.list,
            apps.len(),
            ROW_HEIGHT,
            |ui, row, index, selected| {
                let app = &apps[index];
                let (colors, fonts) = (ui.theme().colors, ui.theme().fonts);
                let origin = row.top_left;
                let icon_color = if selected {
                    colors.accent
                } else {
                    colors.text_dim
                };
                ui.icon(origin + Point::new(10, 5), app.metadata.icon, icon_color);
                ui.text(
                    origin + Point::new(36, 2),
                    app.metadata.name,
                    fonts.title,
                    colors.text,
                );
                ui.text(
                    origin + Point::new(36, 16),
                    app.metadata.description,
                    fonts.small,
                    colors.text_dim,
                );
                if app.state != AppState::Stopped {
                    let right = origin.x + row.size.width as i32 - 10;
                    let y = origin.y + 9;
                    ui.text_right(
                        Point::new(right - 8, y),
                        "running",
                        fonts.small,
                        colors.text_dim,
                    );
                    let dot = Rectangle::new(Point::new(right - 4, y + 2), Size::new(4, 4));
                    ui.fill(dot, colors.accent_alt);
                }
            },
        );
    }
}
