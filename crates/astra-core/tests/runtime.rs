//! Lifecycle, navigation, input and timer behaviour of the runtime.
#![allow(clippy::unwrap_used)]

use std::{cell::RefCell, rc::Rc, time::Duration};

use astra_core::{AppRegistry, BootError, Compositor, EVENT_QUEUE_CAPACITY, Runtime};
use astra_hal::{
    display::Display,
    input::{KeyCode, KeyEvent, KeyPhase, Modifiers},
    storage::NoStorage,
    system::{PlatformInfo, SystemStatus, TimeOfDay},
    time::Timestamp,
};
use astra_mesh::MeshLog;
use astra_sdk::{
    Action, AppContext, AppError, AppId, AppMetadata, AppState, Application, Event, EventResult,
    Icon, SystemView, TimerId, Ui,
};
use astra_ui::{embedded_graphics::pixelcolor::Rgb565, theme::ThemeId};

static ICON: Icon = Icon([0; 16]);

type Log = Rc<RefCell<Vec<String>>>;

/// Records every callback and runs commands typed as text.
struct Probe {
    id: &'static str,
    log: Log,
    fail_start: bool,
    keep_back: bool,
    launch_on_start: Option<&'static str>,
    typing: bool,
}

impl Probe {
    fn record(&self, what: impl std::fmt::Display) {
        self.log.borrow_mut().push(format!("{}:{what}", self.id));
    }
}

impl Application for Probe {
    fn metadata(&self) -> AppMetadata {
        AppMetadata {
            id: AppId(self.id),
            name: self.id,
            description: "",
            icon: &ICON,
        }
    }

    fn on_start(&mut self, ctx: &mut AppContext<'_>) -> Result<(), AppError> {
        self.record("start");
        if let Some(id) = self.launch_on_start {
            ctx.launch(AppId(id));
        }
        if self.fail_start {
            return Err(AppError("no hardware"));
        }
        Ok(())
    }

    fn on_event(&mut self, event: Event, ctx: &mut AppContext<'_>) -> EventResult {
        let input = match event {
            Event::Timer(TimerId(n)) => {
                self.record(format_args!("timer{n}"));
                return EventResult::Handled;
            }
            Event::Alarm => {
                self.record(if ctx.is_foreground() {
                    "alarm"
                } else {
                    "background alarm"
                });
                // Everything that the background must not be able to do.
                ctx.launch(AppId(self.id));
                let mut settings = ctx.view().settings;
                settings.theme = ThemeId::Paper;
                ctx.change_settings(settings);
                ctx.set_interval(TimerId(9), Duration::from_millis(1))
                    .unwrap();
                ctx.notify("ring");
                return EventResult::Handled;
            }
            Event::Input(input) => input,
            _ => return EventResult::Ignored,
        };
        let repeat = if input.repeat { "+" } else { "" };
        self.record(format_args!("{:?}{repeat}", input.action));
        match input.action {
            Action::Text('a') => ctx.launch(AppId("a")),
            Action::Text('b') => ctx.launch(AppId("b")),
            Action::Text('?') => ctx.launch(AppId("missing")),
            Action::Text('q') => ctx.close(),
            Action::Text('h') => ctx.go_home(),
            Action::Text('d') => {
                let mut settings = ctx.view().settings;
                settings.theme = ThemeId::Paper;
                settings.brightness = settings.brightness.darker();
                settings.key_repeat = false;
                ctx.change_settings(settings);
            }
            Action::Text('n') => ctx.notify("hello"),
            Action::Text('r') => ctx.set_alarm(Duration::from_millis(100)),
            Action::Text('R') => ctx.cancel_alarm(),
            Action::Text('t') => ctx
                .set_interval(TimerId(1), Duration::from_millis(100))
                .unwrap(),
            Action::Back if !self.keep_back => return EventResult::Ignored,
            Action::Left => return EventResult::Ignored,
            _ => {}
        }
        EventResult::Handled
    }

    fn on_suspend(&mut self, _: &mut AppContext<'_>) {
        self.record("suspend");
    }

    fn on_resume(&mut self, _: &mut AppContext<'_>) {
        self.record("resume");
    }

    fn on_stop(&mut self, _: &mut AppContext<'_>) {
        self.record("stop");
    }

    fn takes_text(&self) -> bool {
        self.typing
    }

    fn render(&self, _: &mut Ui<'_>, _: &SystemView<'_>) {}
}

struct Probes(Vec<Probe>);

impl AppRegistry for Probes {
    fn len(&self) -> usize {
        self.0.len()
    }
    fn get(&self, index: usize) -> Option<&dyn Application> {
        self.0.get(index).map(|p| p as _)
    }
    fn get_mut(&mut self, index: usize) -> Option<&mut dyn Application> {
        self.0.get_mut(index).map(|p| p as _)
    }
}

#[derive(Default)]
struct CountingDisplay {
    rows: usize,
    brightness: Vec<u8>,
    fail_brightness: bool,
}

impl Display for CountingDisplay {
    type Error = &'static str;
    fn write_rows(&mut self, _: usize, pixels: &[Rgb565]) -> Result<(), &'static str> {
        self.rows += pixels.len() / 240;
        Ok(())
    }
    fn set_brightness(&mut self, percent: u8) -> Result<(), &'static str> {
        if self.fail_brightness {
            return Err("bus error");
        }
        self.brightness.push(percent);
        Ok(())
    }
}

const PLATFORM: PlatformInfo = PlatformInfo {
    name: "test",
    cpu: "test",
    simulated: true,
    version: "0",
};

struct Rig {
    runtime: Runtime<Probes, NoStorage>,
    log: Log,
}

fn boot_with(configure: impl FnOnce(&mut Vec<Probe>)) -> Result<Rig, BootError> {
    let log = Log::default();
    let mut probes: Vec<_> = ["home", "a", "b"]
        .map(|id| Probe {
            id,
            log: log.clone(),
            fail_start: false,
            keep_back: false,
            launch_on_start: None,
            typing: false,
        })
        .into();
    configure(&mut probes);
    let runtime = Runtime::boot(
        Probes(probes),
        NoStorage,
        MeshLog::default(),
        PLATFORM,
        Timestamp::BOOT,
    )?;
    Ok(Rig { runtime, log })
}

fn boot() -> Rig {
    let rig = boot_with(|_| {}).unwrap();
    rig.take_log();
    rig
}

impl Rig {
    fn take_log(&self) -> Vec<String> {
        self.log.take()
    }

    fn post(&mut self, code: KeyCode, phase: KeyPhase) -> bool {
        let modifiers = Modifiers::default();
        self.runtime
            .post_key(KeyEvent {
                code,
                navigation: None,
                modifiers,
                phase,
            })
            .is_ok()
    }

    fn tap(&mut self, code: KeyCode) {
        self.post(code, KeyPhase::Pressed);
        self.post(code, KeyPhase::Released);
        self.runtime.tick(Timestamp::BOOT);
    }

    fn type_text(&mut self, text: &str) {
        text.chars().for_each(|c| self.tap(KeyCode::Char(c)));
    }

    fn tick(&mut self, ms: u64) {
        self.runtime.tick(Timestamp::from_millis(ms));
    }

    fn active(&self) -> &'static str {
        self.runtime.active_app().0
    }

    fn states(&self) -> Vec<AppState> {
        self.runtime.apps().iter().map(|a| a.state).collect()
    }
}

use AppState::{Active, Stopped, Suspended};

#[test]
fn the_active_application_decides_what_a_shared_key_means() {
    let mut rig = boot_with(|probes| probes[1].typing = true).unwrap();
    rig.take_log();
    // All in one tick: the second one must already see the new application.
    for (code, navigation) in [
        (KeyCode::Char(';'), Some(KeyCode::Up)),
        (KeyCode::Char('a'), None),
        (KeyCode::Char(';'), Some(KeyCode::Up)),
    ] {
        let event = KeyEvent {
            code,
            navigation,
            modifiers: Modifiers::default(),
            phase: KeyPhase::Pressed,
        };
        rig.runtime.post_key(event).unwrap();
    }
    rig.tick(0);
    let inputs = ["home:Up", "home:Text('a')", "home:suspend", "a:start"];
    assert_eq!(rig.take_log(), [&inputs[..], &["a:Text(';')"]].concat());
}

#[test]
fn back_closes_and_home_suspends() {
    let mut rig = boot();
    rig.type_text("a");
    assert_eq!(rig.states(), [Suspended, Active, Stopped]);
    rig.tap(KeyCode::Home);
    assert_eq!(rig.states(), [Active, Suspended, Stopped]);
    rig.type_text("a");
    rig.tap(KeyCode::Escape);
    assert_eq!(rig.states(), [Active, Stopped, Stopped]);
    assert_eq!(
        rig.take_log(),
        [
            "home:Text('a')",
            "home:suspend",
            "a:start",
            "a:suspend",
            "home:resume",
            "home:Text('a')",
            "home:suspend",
            "a:resume",
            "a:Back",
            "a:stop",
            "home:resume",
        ]
    );
}

#[test]
fn an_application_can_keep_the_back_key() {
    let mut rig = boot_with(|p| p[1].keep_back = true).unwrap();
    rig.type_text("a");
    rig.tap(KeyCode::Escape);
    assert_eq!(rig.active(), "a");
    rig.type_text("q");
    assert_eq!(rig.active(), "home");
}

#[test]
fn applications_can_launch_each_other() {
    let mut rig = boot();
    rig.type_text("ab");
    assert_eq!(rig.states(), [Suspended, Suspended, Active]);
    rig.type_text("h");
    assert_eq!(rig.states(), [Active, Suspended, Suspended]);
}

#[test]
fn home_cannot_be_left_or_restarted() {
    let mut rig = boot();
    rig.tap(KeyCode::Escape);
    rig.tap(KeyCode::Home);
    rig.type_text("qh");
    assert_eq!(rig.states(), [Active, Stopped, Stopped]);
    let log = rig.take_log();
    assert_eq!(log, ["home:Back", "home:Text('q')", "home:Text('h')"]);
}

#[test]
fn a_failed_start_returns_home_with_a_message() {
    let mut rig = boot_with(|p| p[1].fail_start = true).unwrap();
    rig.type_text("a");
    assert_eq!(rig.states(), [Active, Stopped, Stopped]);
    assert_eq!(rig.runtime.notification(), Some("a: no hardware"));
}

#[test]
fn launching_an_unknown_application_is_reported() {
    let mut rig = boot();
    rig.type_text("?");
    assert_eq!(rig.active(), "home");
    assert_eq!(rig.runtime.notification(), Some("Not installed: missing"));
}

#[test]
fn launch_loops_are_stopped() {
    let mut rig = boot_with(|p| {
        p[1].launch_on_start = Some("b");
        p[2].launch_on_start = Some("a");
        // Failing starts would otherwise bounce forever as well.
        p[2].fail_start = true;
    })
    .unwrap();
    rig.type_text("a");
    assert_eq!(rig.active(), "home");
}

#[test]
fn boot_rejects_invalid_registries() {
    let error = |configure: fn(&mut Vec<Probe>)| boot_with(configure).err();
    assert_eq!(error(Vec::clear), Some(BootError::NoApplications));
    assert_eq!(
        error(|p| p[2].id = "a"),
        Some(BootError::DuplicateId(AppId("a")))
    );
    assert_eq!(
        error(|p| p[0].fail_start = true),
        Some(BootError::Home(AppError("no hardware")))
    );
}

#[test]
fn shutdown_stops_running_applications_once() {
    let mut rig = boot();
    rig.type_text("a");
    rig.take_log();
    rig.runtime.shutdown();
    rig.runtime.shutdown();
    assert_eq!(rig.take_log(), ["a:stop", "home:stop"]);
}

#[test]
fn a_held_key_repeats_until_the_application_changes() {
    let mut rig = boot();
    rig.post(KeyCode::Char('a'), KeyPhase::Pressed);
    rig.tick(0);
    // `a` is still held, but must not be typed into the new application.
    rig.tick(5000);
    assert_eq!(rig.active(), "a");
    rig.take_log();

    rig.post(KeyCode::Down, KeyPhase::Pressed);
    rig.tick(6000);
    rig.tick(6400);
    assert_eq!(rig.take_log(), ["a:Down", "a:Down+"]);
}

#[test]
fn timers_belong_to_the_active_application() {
    let mut rig = boot();
    rig.type_text("at");
    rig.take_log();
    rig.tick(100);
    rig.tick(200);
    assert_eq!(rig.take_log(), ["a:timer1", "a:timer1"]);
    rig.tap(KeyCode::Home);
    rig.take_log();
    rig.tick(1000);
    assert!(rig.take_log().is_empty());
    assert_eq!(rig.runtime.next_deadline(), None);
}

#[test]
fn an_alarm_reaches_a_suspended_application_once() {
    let mut rig = boot();
    rig.type_text("ar");
    rig.tap(KeyCode::Home);
    rig.type_text("bt");
    rig.take_log();
    assert_eq!(
        rig.runtime.next_deadline(),
        Some(Timestamp::from_millis(100))
    );
    rig.tick(100);
    assert_eq!(rig.take_log(), ["b:timer1", "a:background alarm"]);
    assert_eq!(rig.runtime.notification(), Some("ring"));
    // It could neither come to the front, change settings nor set timers.
    assert_eq!(rig.active(), "b");
    assert_eq!(rig.runtime.settings().theme, ThemeId::AstraDark);
    rig.tick(200);
    assert_eq!(rig.take_log(), ["b:timer1"]);
}

#[test]
fn an_alarm_ends_with_its_application() {
    let mut rig = boot();
    rig.type_text("arq");
    assert_eq!(rig.active(), "home");
    assert_eq!(rig.runtime.next_deadline(), None);
    rig.type_text("arR");
    assert_eq!(rig.runtime.next_deadline(), None);
}

#[test]
fn the_active_application_gets_its_alarm_too() {
    let mut rig = boot();
    rig.type_text("ar");
    rig.take_log();
    rig.tick(99);
    assert!(rig.take_log().is_empty());
    rig.tick(100);
    assert_eq!(rig.take_log(), ["a:alarm"]);
}

#[test]
fn notifications_expire() {
    let mut rig = boot();
    rig.type_text("n");
    assert_eq!(rig.runtime.notification(), Some("hello"));
    let expiry = rig.runtime.next_deadline().unwrap();
    rig.runtime.tick(expiry);
    assert_eq!(rig.runtime.notification(), None);
    assert_eq!(rig.runtime.next_deadline(), None);
}

#[test]
fn overflow_drops_new_keys_and_cancels_the_repeat() {
    let mut rig = boot();
    assert!((0..EVENT_QUEUE_CAPACITY).all(|_| rig.post(KeyCode::Down, KeyPhase::Pressed)));
    assert!(!rig.post(KeyCode::Down, KeyPhase::Released));
    rig.tick(0);
    assert_eq!(rig.take_log().len(), EVENT_QUEUE_CAPACITY);
    assert_eq!(rig.runtime.next_deadline(), None);
}

#[test]
fn time_never_runs_backwards() {
    let mut rig = boot();
    rig.type_text("t");
    rig.tick(100);
    rig.take_log();
    rig.tick(0);
    assert!(rig.take_log().is_empty());
}

#[test]
fn draws_only_when_something_changed() {
    let mut rig = boot();
    let mut compositor = Compositor::new();
    let mut display = CountingDisplay::default();
    let mut render = |rig: &mut Rig| {
        display.rows = 0;
        let drawn = rig.runtime.render(&mut compositor, &mut display).unwrap();
        (drawn, display.rows)
    };
    assert_eq!(render(&mut rig), (true, 135));
    rig.tick(10);
    assert_eq!(render(&mut rig), (false, 0));
    rig.tap(KeyCode::Left);
    assert_eq!(render(&mut rig), (false, 0));

    let clock = Some(TimeOfDay { hour: 1, minute: 2 });
    let status = SystemStatus {
        clock,
        ..SystemStatus::default()
    };
    rig.runtime.set_status(status);
    let (drawn, rows) = render(&mut rig);
    assert!(drawn && rows <= 13, "only the status bar changes: {rows}");
    rig.runtime.set_status(status);
    assert_eq!(render(&mut rig), (false, 0));
}

#[test]
fn settings_take_effect_everywhere() {
    let mut rig = boot();
    let mut compositor = Compositor::new();
    let mut display = CountingDisplay::default();
    rig.runtime.render(&mut compositor, &mut display).unwrap();
    rig.type_text("d");
    rig.runtime.render(&mut compositor, &mut display).unwrap();
    rig.type_text("x");
    rig.runtime.render(&mut compositor, &mut display).unwrap();

    assert_eq!(rig.runtime.settings().theme, ThemeId::Paper);
    let background = ThemeId::Paper.theme().colors.background;
    assert_eq!(compositor.frame().pixel(120, 60), Some(background));
    assert_eq!(display.brightness, [80, 70], "sent only when it changes");
    rig.post(KeyCode::Down, KeyPhase::Pressed);
    rig.tick(1);
    assert_eq!(rig.runtime.next_deadline(), None, "repeat is off");
}

#[test]
fn a_failed_brightness_change_is_retried() {
    let mut rig = boot();
    let mut compositor = Compositor::new();
    let mut display = CountingDisplay {
        fail_brightness: true,
        ..CountingDisplay::default()
    };
    let result = rig.runtime.render(&mut compositor, &mut display);
    assert_eq!(result, Err("bus error"));
    display.fail_brightness = false;
    let result = rig.runtime.render(&mut compositor, &mut display);
    assert_eq!(result, Ok(true));
    assert_eq!(display.brightness, [80]);
}
