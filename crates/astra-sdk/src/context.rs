use core::{fmt, time::Duration};

use astra_hal::{
    system::{PlatformInfo, SystemStatus},
    time::Timestamp,
};

use astra_mesh::MeshLog;

use crate::{
    AppEntry, AppId, Settings, TimerId,
    host::{Navigation, Requests, Timers},
};

/// A read-only view of the system.
#[derive(Clone, Copy, Debug)]
pub struct SystemView<'a> {
    /// Time since boot.
    pub now: Timestamp,
    /// Battery, clock and memory.
    pub status: &'a SystemStatus,
    /// What was heard on the radio.
    pub mesh: &'a MeshLog,
    /// Platform description.
    pub platform: &'a PlatformInfo,
    /// Whether saved state survives a restart.
    pub persistent: bool,
    /// Settings in effect.
    pub settings: Settings,
    /// All registered applications. The first one is the home application.
    pub apps: &'a [AppEntry],
}

/// All timer slots are in use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimerError;

/// How an application talks to the system during a callback.
///
/// Requests are carried out after the callback returns.
pub struct AppContext<'a> {
    view: SystemView<'a>,
    foreground: bool,
    timers: &'a mut Timers,
    requests: &'a mut Requests,
}

impl<'a> AppContext<'a> {
    /// Creates a context. Called by the runtime, not by applications.
    pub fn new(
        view: SystemView<'a>,
        foreground: bool,
        timers: &'a mut Timers,
        requests: &'a mut Requests,
    ) -> Self {
        Self {
            view,
            foreground,
            timers,
            requests,
        }
    }

    /// The current state of the system.
    pub fn view(&self) -> &SystemView<'a> {
        &self.view
    }

    /// Whether this application is on screen. `false` in `on_suspend`,
    /// `on_stop` and when an alarm goes off in the background.
    pub fn is_foreground(&self) -> bool {
        self.foreground
    }

    /// Opens another application, or resumes it if it is suspended.
    /// The current application is suspended. The last navigation request wins.
    pub fn launch(&mut self, id: AppId) {
        self.requests.navigation = Some(Navigation::Launch(id));
    }

    /// Closes this application and returns to the launcher.
    pub fn close(&mut self) {
        self.requests.navigation = Some(Navigation::Close);
    }

    /// Returns to the launcher, leaving this application suspended.
    pub fn go_home(&mut self) {
        self.requests.navigation = Some(Navigation::Home);
    }

    /// Shows a short message, replacing the previous one. Text that does not
    /// fit into [`host::NOTIFICATION_CAPACITY`](crate::host::NOTIFICATION_CAPACITY)
    /// bytes is cut.
    pub fn notify(&mut self, message: impl fmt::Display) {
        self.requests.set_notification(message);
    }

    /// Replaces the system settings. They take effect after the callback and
    /// can be read from [`SystemView::settings`] from then on.
    pub fn change_settings(&mut self, settings: Settings) {
        self.requests.settings = Some(settings);
    }

    /// Saves the state of this application soon.
    ///
    /// Call it after every change. The system combines changes to spare the
    /// flash, and saves at once when the application leaves the foreground.
    pub fn save_state(&mut self) {
        self.requests.save = true;
    }

    /// Fires [`Event::Timer`](crate::Event::Timer) once after `delay`.
    /// Setting a timer again replaces it.
    pub fn set_timer(&mut self, id: TimerId, delay: Duration) -> Result<(), TimerError> {
        self.timers.set(id, self.view.now, delay, false)
    }

    /// Fires [`Event::Timer`](crate::Event::Timer) every `interval`.
    /// Intervals missed while the system was busy are skipped.
    pub fn set_interval(&mut self, id: TimerId, interval: Duration) -> Result<(), TimerError> {
        self.timers.set(id, self.view.now, interval, true)
    }

    /// Sends [`Event::Alarm`](crate::Event::Alarm) once after `delay`, even if
    /// the application is suspended by then. Each application has one alarm;
    /// setting it again replaces it.
    ///
    /// In the background, an application can show a notification, save its state
    /// and set the alarm again. Requests to navigate or to change settings are
    /// dropped, and so are timers. Closing the application or restarting the
    /// system cancels the alarm.
    pub fn set_alarm(&mut self, delay: Duration) {
        // A zero delay would never let the event loop go idle.
        let delay = delay.max(Duration::from_millis(1));
        self.requests.alarm = Some(Some(self.view.now + delay));
    }

    /// Cancels the alarm. Does nothing if it is not set.
    pub fn cancel_alarm(&mut self) {
        self.requests.alarm = Some(None);
    }

    /// Cancels a timer. Does nothing if it is not set.
    pub fn cancel_timer(&mut self, id: TimerId) {
        self.timers.cancel(id);
    }
}
