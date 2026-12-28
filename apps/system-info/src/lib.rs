//! Shows what the system knows about itself.
#![cfg_attr(not(test), no_std)]

use core::fmt::Write;

use astra_sdk::{
    Action, AppContext, AppError, AppId, AppMetadata, Application, Duration, Event, EventResult,
    Icon, SystemView, TimerId, Ui,
    display::{HEIGHT, WIDTH},
    embedded_graphics::prelude::*,
    heapless::String,
    widgets::{self, ActionHint, CONTENT_HEIGHT, ListState},
};

const ROW_HEIGHT: u32 = 13;
const VISIBLE_ROWS: usize = widgets::visible_rows(CONTENT_HEIGHT, ROW_HEIGHT);
const REFRESH: TimerId = TimerId(0);

static ICON: Icon = Icon([
    0x07E0, 0x1FF8, 0x3FFC, 0x7E7E, 0x7E7E, 0xFFFF, 0xFFFF, 0xFC7F, 0xFE7F, 0xFE7F, 0xFE7F, 0x7E7E,
    0x7C3E, 0x3FFC, 0x1FF8, 0x07E0,
]);

type Value = String<32>;

/// Builds one value from the current system state.
type Field = fn(&SystemView<'_>, &mut Value) -> core::fmt::Result;

const FIELDS: &[(&str, Field)] = &[
    ("Version", |v, out| {
        write!(out, "Astra OS {}", v.platform.version)
    }),
    ("Platform", |v, out| out.write_str(v.platform.name)),
    ("Processor", |v, out| out.write_str(v.platform.cpu)),
    ("Hardware", |v, out| {
        out.write_str(if v.platform.simulated {
            "simulated"
        } else {
            "physical"
        })
    }),
    ("Display", |_, out| write!(out, "{WIDTH}x{HEIGHT} RGB565")),
    ("Uptime", |v, out| {
        let seconds = v.now.as_millis() / 1000;
        let (minutes, hours) = (seconds / 60, seconds / 3600);
        write!(out, "{hours:02}:{:02}:{:02}", minutes % 60, seconds % 60)
    }),
    ("Battery", |v, out| match v.status.battery {
        Some(b) if b.charging => write!(out, "{}%, charging", b.percent),
        Some(b) => write!(out, "{}%", b.percent),
        None => out.write_str("unknown"),
    }),
    ("Free heap", |v, out| match v.status.memory {
        Some(m) => write!(out, "{} of {} KB", m.free / 1024, m.total / 1024),
        None => out.write_str("not reported"),
    }),
    ("Storage", |v, out| {
        out.write_str(if v.persistent { "available" } else { "none" })
    }),
    ("Applications", |v, out| write!(out, "{}", v.apps.len())),
];

/// The system information application.
#[derive(Debug, Default)]
pub struct SystemInfo {
    list: ListState,
}

impl SystemInfo {
    fn start_refresh(ctx: &mut AppContext<'_>) -> Result<(), AppError> {
        ctx.set_interval(REFRESH, Duration::from_secs(1))
            .map_err(|_| AppError("no free timer"))
    }
}

impl Application for SystemInfo {
    fn metadata(&self) -> AppMetadata {
        AppMetadata {
            id: AppId("astra.system-info"),
            name: "System Info",
            description: "Platform, power and memory",
            icon: &ICON,
        }
    }

    fn on_start(&mut self, ctx: &mut AppContext<'_>) -> Result<(), AppError> {
        self.list = ListState::default();
        Self::start_refresh(ctx)
    }

    fn on_resume(&mut self, ctx: &mut AppContext<'_>) {
        // Without the timer only the uptime stops moving.
        let _ = Self::start_refresh(ctx);
    }

    fn on_event(&mut self, event: Event, _ctx: &mut AppContext<'_>) -> EventResult {
        match event {
            Event::Timer(REFRESH) => {}
            Event::Input(input) => match input.action {
                Action::Up => self.list.previous(FIELDS.len(), VISIBLE_ROWS),
                Action::Down => self.list.next(FIELDS.len(), VISIBLE_ROWS),
                _ => return EventResult::Ignored,
            },
            Event::Timer(_) | Event::Alarm => return EventResult::Ignored,
        }
        EventResult::Handled
    }

    fn actions(&self) -> &[ActionHint] {
        const {
            &[
                ActionHint::new("UP/DOWN", "Scroll"),
                ActionHint::new("ESC", "Close"),
                ActionHint::new("HOME", "Keep running"),
            ]
        }
    }

    fn render(&self, ui: &mut Ui<'_>, view: &SystemView<'_>) {
        widgets::list(
            ui,
            &self.list,
            FIELDS.len(),
            ROW_HEIGHT,
            |ui, row, index, _| {
                let (colors, font) = (ui.theme().colors, ui.theme().fonts.body);
                let (label, field) = FIELDS[index];
                let mut value = Value::new();
                // An error only means that a long value was cut.
                let _ = field(view, &mut value);
                let origin = row.top_left + Point::new(8, 2);
                ui.text(origin, label, font, colors.text_dim);
                ui.text(origin + Point::new(90, 0), &value, font, colors.text);
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use astra_sdk::{
        Settings, Timestamp,
        system::{MemoryInfo, PlatformInfo, SystemStatus},
    };

    fn value(label: &str, now: u64, status: SystemStatus) -> Value {
        let platform = PlatformInfo {
            name: "Test",
            cpu: "test",
            simulated: true,
            version: "1.2.3",
        };
        let view = SystemView {
            now: Timestamp::from_millis(now),
            status: &status,
            platform: &platform,
            persistent: false,
            settings: Settings::default(),
            apps: &[],
        };
        let (_, field) = FIELDS.iter().find(|f| f.0 == label).unwrap();
        let mut out = Value::new();
        field(&view, &mut out).unwrap();
        out
    }

    #[test]
    fn uptime_is_split_into_units() {
        let ms = ((25 * 60 + 1) * 60 + 5) * 1000 + 999;
        assert_eq!(value("Uptime", ms, SystemStatus::default()), "25:01:05");
    }

    #[test]
    fn unknown_values_are_not_invented() {
        assert_eq!(value("Battery", 0, SystemStatus::default()), "unknown");
        assert_eq!(
            value("Free heap", 0, SystemStatus::default()),
            "not reported"
        );
    }

    #[test]
    fn heap_is_shown_in_kilobytes() {
        let status = SystemStatus {
            memory: Some(MemoryInfo {
                free: 2048,
                total: 10_240,
            }),
            ..SystemStatus::default()
        };
        assert_eq!(value("Free heap", 0, status), "2 of 10 KB");
    }
}
