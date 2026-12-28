//! Clock, stopwatch and countdown.
//!
//! The stopwatch needs nothing in the background, because it only remembers when
//! it was started. The countdown uses the alarm of the application, so it also
//! ends while another application is open.
#![cfg_attr(not(test), no_std)]

mod countdown;

use core::fmt::Write;

use astra_sdk::{
    Action, AppContext, AppError, AppId, AppMetadata, Application, Duration, Event, EventResult,
    Icon, SystemView, TimerId, Timestamp, Ui,
    embedded_graphics::{pixelcolor::Rgb565, prelude::*, primitives::Rectangle},
    heapless::String,
    state::{StateError, StateReader, StateWriter},
    widgets::{self, ActionHint},
};

use countdown::{Countdown, Digits};

const REFRESH: TimerId = TimerId(0);
const STOPWATCH_REFRESH: Duration = Duration::from_millis(100);
/// Without a sound, one short notification is easily missed.
const REMINDERS: u8 = 11;
const REMINDER_INTERVAL: Duration = Duration::from_secs(5);

const TAB_WIDTH: i32 = 80;
const DIGITS_Y: i32 = 40;

static ICON: Icon = Icon([
    0x07E0, 0x1FF8, 0x3C3C, 0x700E, 0x6186, 0xE187, 0xC183, 0xC183, 0xC1F3, 0xC1F3, 0xE007, 0x6006,
    0x700E, 0x3C3C, 0x1FF8, 0x07E0,
]);

type Label = String<16>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Page {
    #[default]
    Clock,
    Stopwatch,
    Timer,
}

impl Page {
    const ALL: [(Self, &str); 3] = [
        (Self::Clock, "Clock"),
        (Self::Stopwatch, "Stopwatch"),
        (Self::Timer, "Timer"),
    ];

    fn next(self) -> Self {
        match self {
            Self::Clock => Self::Stopwatch,
            Self::Stopwatch | Self::Timer => Self::Timer,
        }
    }

    fn previous(self) -> Self {
        match self {
            Self::Clock | Self::Stopwatch => Self::Clock,
            Self::Timer => Self::Stopwatch,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Stopwatch {
    /// Time measured before the last pause.
    measured: Duration,
    running_since: Option<Timestamp>,
}

impl Stopwatch {
    fn elapsed(&self, now: Timestamp) -> Duration {
        let current = self.running_since.map(|start| now.since(start));
        self.measured + current.unwrap_or_default()
    }

    fn toggle(&mut self, now: Timestamp) {
        let running = self.running_since.is_some();
        self.measured = self.elapsed(now);
        self.running_since = (!running).then_some(now);
    }
}

/// The clock application.
#[derive(Debug)]
pub struct Clock {
    page: Page,
    visible: bool,
    stopwatch: Stopwatch,
    digits: Digits,
    countdown: Countdown,
}

impl Default for Clock {
    fn default() -> Self {
        Self {
            page: Page::default(),
            visible: false,
            stopwatch: Stopwatch::default(),
            digits: Digits::DEFAULT,
            countdown: Countdown::Setup,
        }
    }
}

impl Clock {
    /// Whether something would be lost by closing the application.
    fn is_busy(&self) -> bool {
        self.stopwatch.running_since.is_some()
            || matches!(self.countdown, Countdown::Running { .. })
    }

    fn show(&mut self, ctx: &mut AppContext<'_>) {
        self.visible = true;
        if matches!(self.countdown, Countdown::Ringing { .. }) {
            self.page = Page::Timer;
            ctx.cancel_alarm();
        }
        self.schedule_refresh(ctx);
    }

    /// Wakes up only when the visible page is about to change.
    fn schedule_refresh(&self, ctx: &mut AppContext<'_>) {
        ctx.cancel_timer(REFRESH);
        let now = ctx.view().now;
        // The only timer of this application, so there is always a free slot.
        let _ = match (self.page, self.countdown) {
            (Page::Stopwatch, _) if self.stopwatch.running_since.is_some() => {
                ctx.set_interval(REFRESH, STOPWATCH_REFRESH)
            }
            (Page::Timer, Countdown::Running { end }) if end > now => {
                let to_next_second = (end.since(now).as_millis() as u64 - 1) % 1000 + 1;
                ctx.set_timer(REFRESH, Duration::from_millis(to_next_second))
            }
            _ => Ok(()),
        };
    }

    fn on_alarm(&mut self, ctx: &mut AppContext<'_>) {
        let reminders = match self.countdown {
            Countdown::Running { .. } => REMINDERS,
            Countdown::Ringing { reminders } => reminders.saturating_sub(1),
            _ => return,
        };
        self.countdown = Countdown::Ringing { reminders };
        if self.visible && self.page == Page::Timer {
            return;
        }
        ctx.notify("Time is up");
        if reminders > 0 {
            ctx.set_alarm(REMINDER_INTERVAL);
        }
    }

    fn on_stopwatch(&mut self, action: Action, now: Timestamp) -> EventResult {
        match action {
            Action::Confirm | Action::Text(' ') => self.stopwatch.toggle(now),
            Action::Backspace | Action::Delete => self.stopwatch = Stopwatch::default(),
            _ => return EventResult::Ignored,
        }
        EventResult::Handled
    }

    fn on_timer(&mut self, action: Action, ctx: &mut AppContext<'_>) -> EventResult {
        let now = ctx.view().now;
        let start = matches!(action, Action::Confirm | Action::Text(' '));
        let clear = matches!(action, Action::Backspace | Action::Delete);
        match self.countdown {
            Countdown::Setup if start => {
                let duration = self.digits.duration();
                if duration.is_zero() {
                    return EventResult::Ignored;
                }
                self.run(duration, ctx);
            }
            Countdown::Setup => {
                let digits = match action {
                    Action::Up => self.digits.add_minute(),
                    Action::Down => self.digits.remove_minute(),
                    Action::Backspace => self.digits.pop(),
                    Action::Delete => Digits::DEFAULT,
                    Action::Text(c) => match c.to_digit(10) {
                        Some(digit) => self.digits.push(digit as u16),
                        None => return EventResult::Ignored,
                    },
                    _ => return EventResult::Ignored,
                };
                if digits != self.digits {
                    self.digits = digits;
                    ctx.save_state();
                }
            }
            Countdown::Running { end } if start => {
                self.countdown = Countdown::Paused {
                    left: end.since(now),
                };
                ctx.cancel_alarm();
            }
            Countdown::Paused { left } if start => self.run(left, ctx),
            Countdown::Ringing { .. } if start || clear => self.countdown = Countdown::Setup,
            _ if clear => {
                self.countdown = Countdown::Setup;
                ctx.cancel_alarm();
            }
            _ => return EventResult::Ignored,
        }
        EventResult::Handled
    }

    fn run(&mut self, left: Duration, ctx: &mut AppContext<'_>) {
        let end = ctx.view().now + left;
        self.countdown = Countdown::Running { end };
        ctx.set_alarm(left);
    }

    fn render_clock(&self, ui: &mut Ui<'_>, view: &SystemView<'_>) {
        let colors = ui.theme().colors;
        match view.status.clock {
            Some(time) => {
                let mut text = Label::new();
                let _ = write!(text, "{:02}:{:02}", time.hour, time.minute);
                big(ui, &text, colors.text);
            }
            None => {
                big(ui, "--:--", colors.text_dim);
                caption(ui, "The time is not set", colors.text_dim);
            }
        }
    }

    fn render_stopwatch(&self, ui: &mut Ui<'_>, now: Timestamp) {
        let colors = ui.theme().colors;
        let elapsed = self.stopwatch.elapsed(now);
        let tenths = elapsed.as_millis() / 100;
        let (seconds, minutes, hours) = (tenths / 10, tenths / 600, tenths / 36_000);
        let mut text = Label::new();
        // An error only means that the text was cut after thousands of years.
        let _ = if hours == 0 {
            write!(text, "{minutes:02}:{:02}.{}", seconds % 60, tenths % 10)
        } else {
            write!(text, "{hours}:{:02}:{:02}", minutes % 60, seconds % 60)
        };
        let running = self.stopwatch.running_since.is_some();
        let color = if running { colors.accent } else { colors.text };
        big(ui, &text, color);
        if !running && !elapsed.is_zero() {
            caption(ui, "Paused", colors.text_dim);
        }
    }

    fn render_timer(&self, ui: &mut Ui<'_>, now: Timestamp) {
        let colors = ui.theme().colors;
        let mut text = Label::new();
        let Some(left) = self.countdown.left(now) else {
            let (minutes, seconds) = (self.digits.minutes(), self.digits.seconds());
            let _ = write!(text, "{minutes:02}:{seconds:02}");
            big(ui, &text, colors.text);
            caption(ui, "Type digits, or UP/DOWN for minutes", colors.text_dim);
            return;
        };
        // Rounded up, so that zero appears exactly when time is up.
        let seconds = left.as_millis().div_ceil(1000);
        let _ = write!(text, "{:02}:{:02}", seconds / 60, seconds % 60);
        match self.countdown {
            Countdown::Ringing { .. } => {
                big(ui, &text, colors.warning);
                caption(ui, "Time is up", colors.warning);
            }
            countdown => {
                let paused = matches!(countdown, Countdown::Paused { .. });
                big(ui, &text, if paused { colors.text } else { colors.accent });
                let total = self.digits.duration().as_millis().max(1);
                let percent = left.as_millis() * 100 / total;
                let area = ui.area();
                let bar = Rectangle::new(
                    area.top_left + Point::new(40, 88),
                    Size::new(area.size.width.saturating_sub(80), 8),
                );
                widgets::progress_bar(ui, bar, percent.min(100) as u8);
            }
        }
    }
}

fn big(ui: &mut Ui<'_>, text: &str, color: Rgb565) {
    let width = widgets::big_digits_width(text);
    let area = ui.area();
    let left = (area.size.width.saturating_sub(width) / 2) as i32;
    widgets::big_digits(ui, area.top_left + Point::new(left, DIGITS_Y), text, color);
}

fn caption(ui: &mut Ui<'_>, text: &str, color: Rgb565) {
    let font = ui.theme().fonts.body;
    let area = ui.area();
    let left = (area.size.width as i32 - text.len() as i32 * 6) / 2;
    ui.text(area.top_left + Point::new(left, 88), text, font, color);
}

impl Application for Clock {
    fn metadata(&self) -> AppMetadata {
        AppMetadata {
            id: AppId("astra.clock"),
            name: "Clock",
            description: "Clock, stopwatch and timer",
            icon: &ICON,
        }
    }

    fn on_start(&mut self, ctx: &mut AppContext<'_>) -> Result<(), AppError> {
        self.page = Page::default();
        self.show(ctx);
        Ok(())
    }

    fn on_resume(&mut self, ctx: &mut AppContext<'_>) {
        self.show(ctx);
    }

    fn on_suspend(&mut self, _ctx: &mut AppContext<'_>) {
        self.visible = false;
    }

    fn on_stop(&mut self, _ctx: &mut AppContext<'_>) {
        self.visible = false;
        if matches!(self.countdown, Countdown::Ringing { .. }) {
            self.countdown = Countdown::Setup;
        }
    }

    fn on_event(&mut self, event: Event, ctx: &mut AppContext<'_>) -> EventResult {
        let result = match event {
            Event::Alarm => {
                self.on_alarm(ctx);
                EventResult::Handled
            }
            Event::Timer(REFRESH) => EventResult::Handled,
            Event::Timer(_) => EventResult::Ignored,
            Event::Input(input) => match input.action {
                Action::Left | Action::FocusPrevious => {
                    self.page = self.page.previous();
                    EventResult::Handled
                }
                Action::Right | Action::FocusNext => {
                    self.page = self.page.next();
                    EventResult::Handled
                }
                // Closing would stop the countdown, so stay in the background.
                Action::Back if self.is_busy() => {
                    ctx.go_home();
                    EventResult::Handled
                }
                // Holding Enter must not start and stop in turn.
                Action::Confirm if input.repeat => EventResult::Ignored,
                action => match self.page {
                    Page::Clock => EventResult::Ignored,
                    Page::Stopwatch => self.on_stopwatch(action, ctx.view().now),
                    Page::Timer => self.on_timer(action, ctx),
                },
            },
        };
        if self.visible && result == EventResult::Handled {
            self.schedule_refresh(ctx);
        }
        result
    }

    fn state_version(&self) -> u8 {
        1
    }

    /// Only the chosen duration. Without a clock that runs through a restart, a
    /// running countdown cannot be continued.
    fn save(&self, out: &mut StateWriter<'_>) -> Result<(), StateError> {
        out.bytes(&self.digits.raw().to_le_bytes())
    }

    fn restore(&mut self, version: u8, data: &mut StateReader<'_>) -> Result<(), StateError> {
        if version != 1 {
            return Err(StateError);
        }
        let raw = u16::from_le_bytes([data.u8()?, data.u8()?]);
        self.digits = Digits::from_raw(raw).ok_or(StateError)?;
        Ok(())
    }

    fn actions(&self) -> &[ActionHint] {
        const PAGE: ActionHint = ActionHint::new("LEFT/RIGHT", "Page");
        const CLOSE: ActionHint = ActionHint::new("ESC", "Close");
        const RESET: ActionHint = ActionHint::new("BACKSPACE", "Reset");
        const START: ActionHint = ActionHint::new("ENTER", "Start");
        const PAUSE: ActionHint = ActionHint::new("ENTER", "Pause");
        match (self.page, self.countdown) {
            (Page::Clock, _) => const { &[PAGE, CLOSE] },
            (Page::Stopwatch, _) if self.stopwatch.running_since.is_some() => {
                const { &[PAUSE, RESET] }
            }
            (Page::Stopwatch, _) if self.stopwatch.measured.is_zero() => const { &[START, PAGE] },
            (Page::Stopwatch, _) | (Page::Timer, Countdown::Paused { .. }) => {
                const { &[ActionHint::new("ENTER", "Continue"), RESET] }
            }
            (Page::Timer, Countdown::Setup) => const { &[START, PAGE] },
            (Page::Timer, Countdown::Running { .. }) => const { &[PAUSE, RESET] },
            (Page::Timer, Countdown::Ringing { .. }) => const { &[ActionHint::new("ENTER", "OK")] },
        }
    }

    fn render(&self, ui: &mut Ui<'_>, view: &SystemView<'_>) {
        let origin = ui.area().top_left;
        for (i, (page, name)) in Page::ALL.into_iter().enumerate() {
            let (colors, font) = (ui.theme().colors, ui.theme().fonts.body);
            let left = origin.x + i as i32 * TAB_WIDTH;
            let selected = page == self.page;
            let color = if selected {
                colors.accent
            } else {
                colors.text_dim
            };
            let text_left = left + (TAB_WIDTH - name.len() as i32 * 6) / 2;
            ui.text(Point::new(text_left, origin.y + 5), name, font, color);
            if selected {
                let line = Rectangle::new(
                    Point::new(left + 8, origin.y + 18),
                    Size::new(TAB_WIDTH as u32 - 16, 2),
                );
                ui.fill(line, colors.accent);
            }
        }
        match self.page {
            Page::Clock => self.render_clock(ui, view),
            Page::Stopwatch => self.render_stopwatch(ui, view.now),
            Page::Timer => self.render_timer(ui, view.now),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn at(ms: u64) -> Timestamp {
        Timestamp::from_millis(ms)
    }

    #[test]
    fn the_stopwatch_adds_up_its_runs() {
        let mut stopwatch = Stopwatch::default();
        stopwatch.toggle(at(1000));
        assert_eq!(stopwatch.elapsed(at(1500)), Duration::from_millis(500));
        stopwatch.toggle(at(2000));
        assert_eq!(stopwatch.elapsed(at(9000)), Duration::from_secs(1));
        stopwatch.toggle(at(10_000));
        assert_eq!(stopwatch.elapsed(at(10_250)), Duration::from_millis(1250));
    }

    #[test]
    fn the_duration_is_saved() {
        let clock = Clock {
            digits: Digits::DEFAULT.push(7),
            ..Clock::default()
        };
        let mut buffer = [0; 2];
        clock.save(&mut StateWriter::new(&mut buffer)).unwrap();
        let mut restored = Clock::default();
        restored.restore(1, &mut StateReader::new(&buffer)).unwrap();
        assert_eq!(restored.digits, clock.digits);
        let invalid = [0xFF, 0xFF];
        assert!(
            restored
                .restore(1, &mut StateReader::new(&invalid))
                .is_err()
        );
        assert_eq!(restored.digits, clock.digits);
    }
}
