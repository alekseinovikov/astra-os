use astra_ui::{Ui, icon::Icon, widgets::ActionHint};

use crate::{
    AppContext, Event, SystemView,
    state::{StateError, StateReader, StateWriter},
};

/// Unique, stable application identifier, for example `astra.calculator`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AppId(pub &'static str);

/// Static description of an application.
#[derive(Clone, Copy, Debug)]
pub struct AppMetadata {
    /// Unique identifier.
    pub id: AppId,
    /// Name shown in the launcher and the status bar.
    pub name: &'static str,
    /// One short line shown in the launcher.
    pub description: &'static str,
    /// Launcher icon.
    pub icon: &'static Icon,
}

/// Lifecycle state of an application.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppState {
    /// Not running.
    Stopped,
    /// In the foreground.
    Active,
    /// Running, but not in the foreground. Receives only its alarm.
    Suspended,
}

/// A registered application and its current state.
#[derive(Clone, Copy, Debug)]
pub struct AppEntry {
    /// Static description.
    pub metadata: AppMetadata,
    /// Current lifecycle state.
    pub state: AppState,
}

/// Why an application could not start. The message is shown to the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AppError(pub &'static str);

/// Whether an application consumed an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use]
pub enum EventResult {
    /// The event was used. The screen will be redrawn.
    Handled,
    /// The event was not used. The system applies its default behaviour.
    Ignored,
}

/// An Astra OS application.
///
/// ```text
///              on_start            on_suspend
///   Stopped ------------> Active -------------> Suspended
///      ^                  |    ^                 |  |
///      |     on_stop      |    |    on_resume    |  |
///      +------------------+    +-----------------+  |
///      +--------------------------------------------+
///                         on_stop
/// ```
///
/// Callbacks run on the system event loop and must return quickly.
pub trait Application {
    /// Static description. Must always return the same value.
    fn metadata(&self) -> AppMetadata;

    /// Called when the application is opened. View state left from a previous
    /// run must be reset here. User data may be kept in memory.
    fn on_start(&mut self, _ctx: &mut AppContext<'_>) -> Result<(), AppError> {
        Ok(())
    }

    /// Handles an event. Only the active application receives
    /// events, except for [`Event::Alarm`].
    fn on_event(&mut self, event: Event, ctx: &mut AppContext<'_>) -> EventResult;

    /// Called when the application leaves the foreground but keeps its state.
    /// Its timers are cancelled afterwards.
    fn on_suspend(&mut self, _ctx: &mut AppContext<'_>) {}

    /// Called when a suspended application returns to the foreground.
    /// Timers have to be set again.
    fn on_resume(&mut self, _ctx: &mut AppContext<'_>) {}

    /// Called when the application is closed.
    fn on_stop(&mut self, _ctx: &mut AppContext<'_>) {}

    /// Version of the format written by [`save`](Self::save).
    fn state_version(&self) -> u8 {
        0
    }

    /// Writes everything that must survive a restart. Called some time after
    /// [`AppContext::save_state`], at most
    /// [`STATE_CAPACITY`](crate::state::STATE_CAPACITY) bytes.
    fn save(&self, _out: &mut StateWriter<'_>) -> Result<(), StateError> {
        Ok(())
    }

    /// Restores saved state. Called once at boot, before the application is
    /// started, and only if something was saved. On an error, `self` must be
    /// left unchanged; the data is then set aside.
    fn restore(&mut self, _version: u8, _data: &mut StateReader<'_>) -> Result<(), StateError> {
        Ok(())
    }

    /// Whether characters are being typed right now. Some keyboards have the
    /// arrows on the keys `;` `,` `.` `/`. If this is `false`, those keys arrive as
    /// arrows and never as [`Action::Text`](crate::Action::Text).
    fn takes_text(&self) -> bool {
        false
    }

    /// Key hints for the action bar.
    fn actions(&self) -> &[ActionHint] {
        &[]
    }

    /// Draws the content area. Must not depend on anything except `self`
    /// and `view`, so that identical state produces identical pixels.
    fn render(&self, ui: &mut Ui<'_>, view: &SystemView<'_>);
}
