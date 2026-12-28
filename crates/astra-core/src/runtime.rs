use core::time::Duration;

use astra_hal::{
    display::Display,
    input::KeyEvent,
    system::{PlatformInfo, SystemStatus},
    time::Timestamp,
};
use astra_sdk::{
    Action, AppContext, AppEntry, AppError, AppId, AppState, Application, Brightness, Event,
    EventResult, InputEvent, RepeatSpeed, Settings, SystemView,
    host::{NOTIFICATION_CAPACITY, Navigation, Requests, Timers},
};
use astra_ui::{Ui, widgets};
use heapless::{String, Vec};

use crate::{
    Compositor, EventQueue, QueueFull,
    keyboard::{Intent, Keyboard},
};

/// Maximum number of registered applications.
pub const MAX_APPS: usize = 32;
/// Raw key events buffered between two ticks.
pub const EVENT_QUEUE_CAPACITY: usize = 32;

const HOME: usize = 0;
const NOTIFICATION_DURATION: Duration = Duration::from_millis(2500);
/// Transitions allowed in response to one event. Guards against applications
/// that launch each other from their lifecycle callbacks.
const MAX_CHAINED_TRANSITIONS: usize = 4;

/// The applications compiled into the system.
///
/// Index 0 is the home application. The set must not change at runtime.
pub trait AppRegistry {
    /// Number of applications.
    fn len(&self) -> usize;
    /// Whether there are no applications.
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// The application at `index`.
    fn get(&self, index: usize) -> Option<&dyn Application>;
    /// The application at `index`, mutably.
    fn get_mut(&mut self, index: usize) -> Option<&mut dyn Application>;
}

/// Why the system could not boot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BootError {
    /// The registry is empty.
    NoApplications,
    /// The registry exceeds [`MAX_APPS`].
    TooManyApplications,
    /// Two applications share an identifier.
    DuplicateId(AppId),
    /// The home application failed to start.
    Home(AppError),
}

fn repeat_speed(settings: &Settings) -> Option<RepeatSpeed> {
    settings.key_repeat.then_some(settings.repeat_speed)
}

struct Toast {
    message: String<NOTIFICATION_CAPACITY>,
    expires: Timestamp,
}

/// The system: application manager, input, timers and rendering.
pub struct Runtime<R> {
    registry: R,
    entries: Vec<AppEntry, MAX_APPS>,
    active: usize,
    queue: EventQueue<KeyEvent, EVENT_QUEUE_CAPACITY>,
    keyboard: Keyboard,
    timers: Timers,
    requests: Requests,
    toast: Option<Toast>,
    platform: PlatformInfo,
    status: SystemStatus,
    settings: Settings,
    /// Brightness the display last accepted.
    sent_brightness: Option<Brightness>,
    now: Timestamp,
    redraw: bool,
}

impl<R: AppRegistry> Runtime<R> {
    /// Registers all applications and starts the home application.
    pub fn boot(
        registry: R,
        platform: PlatformInfo,
        settings: Settings,
        now: Timestamp,
    ) -> Result<Self, BootError> {
        let mut entries = Vec::<AppEntry, MAX_APPS>::new();
        for app in (0..registry.len()).filter_map(|i| registry.get(i)) {
            let metadata = app.metadata();
            if entries.iter().any(|e| e.metadata.id == metadata.id) {
                return Err(BootError::DuplicateId(metadata.id));
            }
            let state = AppState::Stopped;
            entries
                .push(AppEntry { metadata, state })
                .map_err(|_| BootError::TooManyApplications)?;
        }
        if entries.is_empty() {
            return Err(BootError::NoApplications);
        }
        let mut runtime = Self {
            registry,
            entries,
            active: HOME,
            queue: EventQueue::new(),
            keyboard: Keyboard::new(repeat_speed(&settings)),
            timers: Timers::default(),
            requests: Requests::default(),
            toast: None,
            platform,
            status: SystemStatus::default(),
            settings,
            sent_brightness: None,
            now,
            redraw: true,
        };
        runtime.enter(HOME).map_err(BootError::Home)?;
        runtime.apply_requests();
        Ok(runtime)
    }

    /// Queues a raw key event for the next [`tick`](Self::tick).
    pub fn post_key(&mut self, event: KeyEvent) -> Result<(), QueueFull> {
        self.queue.push(event)
    }

    /// Replaces the system status. Status is state rather than an event, so
    /// frequent updates cannot fill the event queue.
    pub fn set_status(&mut self, status: SystemStatus) {
        if self.status != status {
            self.status = status;
            self.redraw = true;
        }
    }

    /// Processes everything that is due at `now`, in a fixed order: queued
    /// keys, key repeat, timers, notification expiry.
    pub fn tick(&mut self, now: Timestamp) {
        self.now = self.now.max(now);
        let now = self.now;

        while let Some(event) = self.queue.pop() {
            match self.keyboard.handle(event, now) {
                Some(Intent::Home) => self.navigate(Navigation::Home),
                Some(Intent::Action(action)) => self.input(action, false),
                None => {}
            }
        }
        if self.queue.take_overflowed() {
            // A key release may have been lost. Without this the key would
            // repeat until it is pressed again.
            self.keyboard.reset();
        }
        if let Some(action) = self.keyboard.poll_repeat(now) {
            self.input(action, true);
        }
        while let Some(id) = self.timers.pop_expired(now) {
            // Timers have no default behaviour to fall back to.
            let _ = self.dispatch(Event::Timer(id));
        }
        if self.toast.as_ref().is_some_and(|t| t.expires <= now) {
            self.toast = None;
            self.redraw = true;
        }
    }

    /// When [`tick`](Self::tick) must be called next, if nothing else happens.
    /// `None` means the platform can sleep until there is input.
    pub fn next_deadline(&self) -> Option<Timestamp> {
        if !self.queue.is_empty() {
            return Some(self.now);
        }
        [
            self.keyboard.next_deadline(),
            self.timers.next_deadline(),
            self.toast.as_ref().map(|t| t.expires),
        ]
        .into_iter()
        .flatten()
        .min()
    }

    /// Draws a frame if anything changed. Returns whether it did.
    ///
    /// If the display fails, the frame stays pending and is retried by the
    /// next call.
    pub fn render<D: Display>(
        &mut self,
        compositor: &mut Compositor,
        display: &mut D,
    ) -> Result<bool, D::Error> {
        if !self.redraw {
            return Ok(false);
        }
        let brightness = self.settings.brightness;
        if self.sent_brightness != Some(brightness) {
            display.set_brightness(brightness.percent())?;
            self.sent_brightness = Some(brightness);
        }
        let theme = self.settings.theme.theme();
        self.draw(&mut Ui::new(compositor.frame_mut(), theme));
        compositor.present(display)?;
        self.redraw = false;
        Ok(true)
    }

    /// Stops all running applications, the active one first.
    pub fn shutdown(&mut self) {
        self.stop(self.active);
        for index in 0..self.entries.len() {
            self.stop(index);
        }
        // Applications may not navigate during shutdown.
        self.requests = Requests::default();
    }

    /// Identifier of the application in the foreground.
    pub fn active_app(&self) -> AppId {
        self.entries[self.active].metadata.id
    }

    /// All registered applications and their states.
    pub fn apps(&self) -> &[AppEntry] {
        &self.entries
    }

    /// Settings in effect. The platform can store them when they change.
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// The notification currently shown.
    pub fn notification(&self) -> Option<&str> {
        self.toast.as_ref().map(|t| t.message.as_str())
    }

    fn view(&self) -> SystemView<'_> {
        SystemView {
            now: self.now,
            status: &self.status,
            platform: &self.platform,
            settings: self.settings,
            apps: &self.entries,
        }
    }

    fn draw(&self, ui: &mut Ui<'_>) {
        let [status, content, action] = widgets::screen_layout(ui.area());
        ui.fill(content, ui.theme().colors.background);

        let title = if self.active == HOME {
            "ASTRA"
        } else {
            self.entries[self.active].metadata.name
        };
        let SystemStatus { battery, clock, .. } = self.status;
        widgets::status_bar(&mut ui.clipped(status), title, battery, clock);

        if let Some(app) = self.registry.get(self.active) {
            app.render(&mut ui.clipped(content), &self.view());
            widgets::action_bar(&mut ui.clipped(action), app.actions());
        }
        if let Some(toast) = &self.toast {
            widgets::toast(&mut ui.clipped(content), &toast.message);
        }
    }

    fn input(&mut self, action: Action, repeat: bool) {
        let result = self.dispatch(Event::Input(InputEvent { action, repeat }));
        if result == EventResult::Ignored && action == Action::Back {
            self.navigate(Navigation::Close);
        }
    }

    fn dispatch(&mut self, event: Event) -> EventResult {
        let result = self
            .with_app(self.active, |app, ctx| app.on_event(event, ctx))
            .unwrap_or(EventResult::Ignored);
        if result == EventResult::Handled {
            self.redraw = true;
        }
        self.apply_requests();
        result
    }

    fn navigate(&mut self, navigation: Navigation) {
        self.requests.navigation = Some(navigation);
        self.apply_requests();
    }

    fn apply_requests(&mut self) {
        for _ in 0..MAX_CHAINED_TRANSITIONS {
            match self.requests.navigation.take() {
                Some(navigation) => self.transition(navigation),
                None => break,
            }
        }
        if self.requests.navigation.take().is_some() {
            self.requests.set_notification("Navigation loop stopped");
        }
        if let Some(settings) = self.requests.settings.take()
            && settings != self.settings
        {
            self.settings = settings;
            self.keyboard.set_speed(repeat_speed(&settings));
            self.redraw = true;
        }
        if let Some(message) = self.requests.notification.take() {
            let expires = self.now + NOTIFICATION_DURATION;
            self.toast = Some(Toast { message, expires });
            self.redraw = true;
        }
        self.redraw |= core::mem::take(&mut self.requests.redraw);
    }

    fn transition(&mut self, navigation: Navigation) {
        let target = match navigation {
            Navigation::Home | Navigation::Close => HOME,
            Navigation::Launch(id) => match self.entries.iter().position(|e| e.metadata.id == id) {
                Some(index) => index,
                None => {
                    self.requests
                        .set_notification(format_args!("Not installed: {}", id.0));
                    return;
                }
            },
        };
        // Also makes Home and Close do nothing in the home application.
        if target == self.active {
            return;
        }
        if navigation == Navigation::Close {
            self.stop(self.active);
        } else {
            self.entries[self.active].state = AppState::Suspended;
            self.with_app(self.active, |app, ctx| app.on_suspend(ctx));
        }
        self.timers.clear();
        self.keyboard.reset();
        self.redraw = true;

        if let Err(AppError(reason)) = self.enter(target) {
            self.timers.clear();
            self.requests = Requests::default();
            let name = self.entries[target].metadata.name;
            self.requests
                .set_notification(format_args!("{name}: {reason}"));
            // Home is already running, so entering it only resumes it.
            let _ = self.enter(HOME);
        }
    }

    /// Brings an application to the foreground, starting it if necessary.
    fn enter(&mut self, index: usize) -> Result<(), AppError> {
        let previous = self.entries[index].state;
        self.active = index;
        self.entries[index].state = AppState::Active;
        if previous == AppState::Suspended {
            self.with_app(index, |app, ctx| app.on_resume(ctx));
            return Ok(());
        }
        let result = self
            .with_app(index, |app, ctx| app.on_start(ctx))
            .unwrap_or(Err(AppError("missing from registry")));
        if result.is_err() {
            self.entries[index].state = AppState::Stopped;
        }
        result
    }

    fn stop(&mut self, index: usize) {
        if self.entries[index].state != AppState::Stopped {
            self.entries[index].state = AppState::Stopped;
            self.with_app(index, |app, ctx| app.on_stop(ctx));
        }
    }

    fn with_app<T>(
        &mut self,
        index: usize,
        call: impl FnOnce(&mut dyn Application, &mut AppContext<'_>) -> T,
    ) -> Option<T> {
        let view = SystemView {
            now: self.now,
            status: &self.status,
            platform: &self.platform,
            settings: self.settings,
            apps: &self.entries,
        };
        let mut ctx = AppContext::new(view, &mut self.timers, &mut self.requests);
        self.registry.get_mut(index).map(|app| call(app, &mut ctx))
    }
}
