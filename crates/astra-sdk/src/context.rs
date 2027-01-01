use core::{fmt, time::Duration};

use astra_hal::{
    system::{PlatformInfo, SystemStatus},
    time::Timestamp,
};

use astra_mesh::{Channel, ChannelId, MAX_CHANNELS, MAX_JOINED, MAX_TEXT, MeshLog, Recipient};

use crate::{
    AppEntry, AppId, Settings, TimerId,
    host::{ChannelRequest, Navigation, Requests, Timers},
};

/// A read-only view of the system.
#[derive(Clone, Copy, Debug)]
pub struct SystemView<'a> {
    /// Time since boot.
    pub now: Timestamp,
    /// Battery, clock and memory.
    pub status: &'a SystemStatus,
    /// What was heard on the radio and sent with it.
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

/// Why a message cannot be sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SendError {
    /// There is no radio.
    NoRadio,
    /// The keys of the owner are not known.
    NoKeys,
    /// The text is empty.
    Empty,
    /// The text has too many bytes. In a channel the owner's name counts.
    TooLong,
}

/// Why a channel cannot be joined.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JoinError {
    /// The name is empty or too long, or contains a space.
    Name,
    /// There are too many channels.
    Full,
}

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

    /// Sends a message over the mesh.
    ///
    /// It appears in [`SystemView::mesh`] after the callback, where its
    /// [`Delivery`](astra_mesh::Delivery) shows what becomes of it. A later request in
    /// the same callback replaces an earlier one.
    pub fn send_message(&mut self, to: Recipient, text: &str) -> Result<(), SendError> {
        if self.view.status.radio.is_none() {
            return Err(SendError::NoRadio);
        }
        let owner = self.view.mesh.owner().ok_or(SendError::NoKeys)?;
        if text.is_empty() {
            return Err(SendError::Empty);
        }
        let prefix = match to {
            Recipient::Channel(_) => owner.len() + 2,
            Recipient::Contact(_) => 0,
        };
        if prefix + text.len() > MAX_TEXT {
            return Err(SendError::TooLong);
        }
        let text = text.try_into().map_err(|_| SendError::TooLong)?;
        self.requests.message = Some((to, text));
        Ok(())
    }

    /// Joins the channel whose key is made from this name, after the callback. The
    /// system remembers it. Returns its identifier.
    pub fn join_channel(&mut self, name: &str) -> Result<ChannelId, JoinError> {
        let channel = Channel::from_hashtag(name).ok_or(JoinError::Name)?;
        let channels = &self.view.mesh.channels;
        if channels.get(channel.id()).is_none() {
            let full = channels.all().len() == MAX_CHANNELS;
            if full || channels.joined().len() == MAX_JOINED {
                return Err(JoinError::Full);
            }
            let name = channel.name().chars().collect();
            self.requests.channel = Some(ChannelRequest::Join(name));
        }
        Ok(channel.id())
    }

    /// Leaves a channel that was joined with [`join_channel`](Self::join_channel),
    /// after the callback. Does nothing for other channels.
    pub fn leave_channel(&mut self, id: ChannelId) {
        self.requests.channel = Some(ChannelRequest::Leave(id));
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
    /// and set the alarm again. Requests to navigate, to change settings, to
    /// send a message or to change channels are dropped, and so are timers. Closing the application or restarting the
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
