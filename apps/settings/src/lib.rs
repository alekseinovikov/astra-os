//! Changes the system settings. Every change takes effect immediately.
#![cfg_attr(not(test), no_std)]

use astra_sdk::{
    Action, AppContext, AppError, AppId, AppMetadata, Application, Event, EventResult, Icon,
    RepeatSpeed, Settings, SystemView, Ui,
    embedded_graphics::{prelude::*, primitives::Rectangle},
    heapless,
    theme::ThemeId,
    widgets::{self, ActionHint, CONTENT_HEIGHT, ListState},
};

const ROW_HEIGHT: u32 = 27;
const VISIBLE_ROWS: usize = widgets::visible_rows(CONTENT_HEIGHT, ROW_HEIGHT);

static ICON: Icon = Icon([
    0x0000, 0x1E00, 0xDEFF, 0xDEFF, 0x1E00, 0x0000, 0x0078, 0xFF7B, 0xFF7B, 0x0078, 0x0000, 0x1E00,
    0xDEFF, 0xDEFF, 0x1E00, 0x0000,
]);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Item {
    Theme,
    Brightness,
    KeyRepeat,
    RepeatSpeed,
}

const ITEMS: [Item; 4] = [
    Item::Theme,
    Item::Brightness,
    Item::KeyRepeat,
    Item::RepeatSpeed,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Change {
    Previous,
    Next,
    /// Confirm: flips a switch, or moves on and starts over after the end.
    Cycle,
}

impl Item {
    fn label(self) -> &'static str {
        match self {
            Self::Theme => "Theme",
            Self::Brightness => "Brightness",
            Self::KeyRepeat => "Key repeat",
            Self::RepeatSpeed => "Repeat speed",
        }
    }

    fn apply(self, change: Change, settings: &mut Settings) {
        match self {
            Self::Theme => settings.theme = step(&ThemeId::ALL, settings.theme, change),
            Self::Brightness => {
                let current = settings.brightness;
                settings.brightness = match change {
                    Change::Previous => current.darker(),
                    // Starting over would jump from bright to dark.
                    Change::Next | Change::Cycle => current.brighter(),
                }
            }
            Self::KeyRepeat => {
                settings.key_repeat = match change {
                    Change::Previous => false,
                    Change::Next => true,
                    Change::Cycle => !settings.key_repeat,
                }
            }
            Self::RepeatSpeed => {
                settings.repeat_speed = step(&RepeatSpeed::ALL, settings.repeat_speed, change);
            }
        }
    }

    /// Draws the current value, right-aligned at `right` and vertically
    /// centred on `center`.
    fn draw_value(self, ui: &mut Ui<'_>, right: i32, center: i32, settings: &Settings) {
        let (colors, font) = (ui.theme().colors, ui.theme().fonts.body);
        let text = Point::new(right, center - 5);
        match self {
            Self::Theme => {
                let (previous, next) = neighbours(&ThemeId::ALL, settings.theme);
                widgets::selector(ui, text, settings.theme.name(), previous, next);
            }
            Self::Brightness => {
                let percent = settings.brightness.percent();
                if let Ok(label) = heapless::format!(4; "{percent}%") {
                    ui.text_right(text, &label, font, colors.text);
                }
                let bar = Rectangle::new(Point::new(right - 94, center - 4), Size::new(64, 8));
                widgets::progress_bar(ui, bar, percent);
            }
            Self::KeyRepeat => {
                widgets::toggle(ui, Point::new(right, center - 6), settings.key_repeat);
            }
            Self::RepeatSpeed => {
                let (previous, next) = neighbours(&RepeatSpeed::ALL, settings.repeat_speed);
                widgets::selector(ui, text, settings.repeat_speed.name(), previous, next);
            }
        }
    }
}

fn position<T: PartialEq>(all: &[T], current: &T) -> usize {
    all.iter().position(|v| v == current).unwrap_or(0)
}

fn neighbours<T: PartialEq>(all: &[T], current: T) -> (bool, bool) {
    let index = position(all, &current);
    (index > 0, index + 1 < all.len())
}

fn step<T: Copy + PartialEq>(all: &[T], current: T, change: Change) -> T {
    let index = position(all, &current);
    let target = match change {
        Change::Previous => index.saturating_sub(1),
        Change::Next => index + 1,
        Change::Cycle => (index + 1) % all.len().max(1),
    };
    all.get(target).copied().unwrap_or(current)
}

/// The settings application.
#[derive(Debug, Default)]
pub struct SettingsApp {
    list: ListState,
}

impl Application for SettingsApp {
    fn metadata(&self) -> AppMetadata {
        AppMetadata {
            id: AppId("astra.settings"),
            name: "Settings",
            description: "Theme, display and keyboard",
            icon: &ICON,
        }
    }

    fn on_start(&mut self, _ctx: &mut AppContext<'_>) -> Result<(), AppError> {
        *self = Self::default();
        Ok(())
    }

    fn on_event(&mut self, event: Event, ctx: &mut AppContext<'_>) -> EventResult {
        let Event::Input(input) = event else {
            return EventResult::Ignored;
        };
        let change = match input.action {
            Action::Up | Action::FocusPrevious => {
                self.list.previous(ITEMS.len(), VISIBLE_ROWS);
                return EventResult::Handled;
            }
            Action::Down | Action::FocusNext => {
                self.list.next(ITEMS.len(), VISIBLE_ROWS);
                return EventResult::Handled;
            }
            Action::Left => Change::Previous,
            Action::Right => Change::Next,
            Action::Confirm | Action::Text(' ') => Change::Cycle,
            _ => return EventResult::Ignored,
        };
        if let Some(item) = ITEMS.get(self.list.selected()) {
            let mut settings = ctx.view().settings;
            item.apply(change, &mut settings);
            ctx.change_settings(settings);
        }
        EventResult::Handled
    }

    fn actions(&self) -> &[ActionHint] {
        const {
            &[
                ActionHint::new("LEFT/RIGHT", "Change"),
                ActionHint::new("UP/DOWN", "Select"),
                ActionHint::new("ESC", "Close"),
            ]
        }
    }

    fn render(&self, ui: &mut Ui<'_>, view: &SystemView<'_>) {
        widgets::list(
            ui,
            &self.list,
            ITEMS.len(),
            ROW_HEIGHT,
            |ui, row, index, _| {
                let item = ITEMS[index];
                let (colors, fonts) = (ui.theme().colors, ui.theme().fonts);
                // The speed has no effect while repeating is off.
                let active = item != Item::RepeatSpeed || view.settings.key_repeat;
                let color = if active { colors.text } else { colors.text_dim };
                let label = row.top_left + Point::new(10, 7);
                ui.text(label, item.label(), fonts.title, color);
                let right = row.top_left.x + row.size.width as i32 - 10;
                let center = row.top_left.y + ROW_HEIGHT as i32 / 2;
                item.draw_value(ui, right, center, &view.settings);
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn changed(item: Item, changes: &[Change]) -> Settings {
        let mut settings = Settings::default();
        changes.iter().for_each(|c| item.apply(*c, &mut settings));
        settings
    }

    #[test]
    fn arrows_stop_at_the_ends_and_confirm_starts_over() {
        use Change::{Cycle, Next, Previous};
        assert_eq!(changed(Item::Theme, &[Previous]).theme, ThemeId::AstraDark);
        assert_eq!(changed(Item::Theme, &[Next; 9]).theme, ThemeId::Amber);
        assert_eq!(changed(Item::Theme, &[Cycle; 2]).theme, ThemeId::Amber);
        assert_eq!(changed(Item::Theme, &[Cycle; 3]).theme, ThemeId::AstraDark);
    }

    #[test]
    fn switches_have_a_direction() {
        use Change::{Cycle, Next, Previous};
        assert!(!changed(Item::KeyRepeat, &[Previous, Previous]).key_repeat);
        assert!(changed(Item::KeyRepeat, &[Previous, Next, Next]).key_repeat);
        assert!(!changed(Item::KeyRepeat, &[Cycle]).key_repeat);
    }

    #[test]
    fn an_item_changes_only_its_own_setting() {
        let default = Settings::default();
        for item in ITEMS {
            let s = changed(item, &[Change::Cycle]);
            assert_eq!(s.theme != default.theme, item == Item::Theme);
            assert_eq!(s.brightness != default.brightness, item == Item::Brightness);
            assert_eq!(s.key_repeat != default.key_repeat, item == Item::KeyRepeat);
            assert_eq!(
                s.repeat_speed != default.repeat_speed,
                item == Item::RepeatSpeed
            );
        }
    }
}
