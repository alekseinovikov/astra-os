//! Runs an application in unit tests, without a system around it.
//!
//! [`TestHost`] calls the application and records what it asks for; nothing is
//! carried out. Use the simulator to test how applications work together.

use astra_hal::{
    system::{PlatformInfo, SystemStatus},
    time::Timestamp,
};

use astra_mesh::MeshLog;

use crate::{
    Action, AppContext, Application, Event, EventResult, InputEvent, Settings, SystemView,
    host::{Requests, Timers},
};

/// Stands in for the system. Change the fields to simulate a situation.
#[derive(Debug)]
pub struct TestHost {
    /// Time since boot.
    pub now: Timestamp,
    /// Battery, clock and memory; everything is unknown by default.
    pub status: SystemStatus,
    /// What was heard on the radio.
    pub mesh: MeshLog,
    /// Platform description.
    pub platform: PlatformInfo,
    /// Whether saved state survives a restart.
    pub persistent: bool,
    /// Settings in effect.
    pub settings: Settings,
    /// Whether the application is in the foreground.
    pub foreground: bool,
    /// What the application asked for. A later request replaces an earlier one
    /// of the same kind.
    pub requests: Requests,
    /// Timers the application has set.
    pub timers: Timers,
}

impl Default for TestHost {
    fn default() -> Self {
        Self {
            now: Timestamp::BOOT,
            status: SystemStatus::default(),
            mesh: MeshLog::default(),
            platform: PlatformInfo {
                name: "Test",
                cpu: "test",
                simulated: true,
                version: "0",
            },
            persistent: true,
            settings: Settings::default(),
            foreground: true,
            requests: Requests::default(),
            timers: Timers::default(),
        }
    }
}

impl TestHost {
    /// The view passed to `render`. It lists no applications.
    pub fn view(&self) -> SystemView<'_> {
        SystemView {
            now: self.now,
            status: &self.status,
            mesh: &self.mesh,
            platform: &self.platform,
            persistent: self.persistent,
            settings: self.settings,
            apps: &[],
        }
    }

    /// Calls the application with a context, for example to run `on_start`.
    pub fn with_context<T>(&mut self, call: impl FnOnce(&mut AppContext<'_>) -> T) -> T {
        let view = SystemView {
            now: self.now,
            status: &self.status,
            mesh: &self.mesh,
            platform: &self.platform,
            persistent: self.persistent,
            settings: self.settings,
            apps: &[],
        };
        call(&mut AppContext::new(
            view,
            self.foreground,
            &mut self.timers,
            &mut self.requests,
        ))
    }

    /// Sends an event.
    pub fn send(&mut self, app: &mut dyn Application, event: Event) -> EventResult {
        self.with_context(|ctx| app.on_event(event, ctx))
    }

    /// Sends one action that does not come from a held key.
    pub fn press(&mut self, app: &mut dyn Application, action: Action) -> EventResult {
        let repeat = false;
        self.send(app, Event::Input(InputEvent { action, repeat }))
    }

    /// Sends several actions, ignoring whether they were used.
    pub fn press_all(
        &mut self,
        app: &mut dyn Application,
        actions: impl IntoIterator<Item = Action>,
    ) {
        for action in actions {
            let _ = self.press(app, action);
        }
    }

    /// Types a text.
    pub fn type_text(&mut self, app: &mut dyn Application, text: &str) {
        self.press_all(app, text.chars().map(Action::Text));
    }

    /// The last notification.
    pub fn notification(&self) -> Option<&str> {
        self.requests.notification.as_deref()
    }
}
