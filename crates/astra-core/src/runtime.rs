use core::{borrow::BorrowMut, time::Duration};

use astra_hal::{
    display::Display,
    input::KeyEvent,
    storage::Storage,
    system::{PlatformInfo, SystemStatus},
    time::Timestamp,
};
use astra_mesh::{
    Channel, Contact, Delivery, Joined, MAX_MESSAGES, MAX_OUTGOING, MeshLog, Outgoing, Reach,
    Received, Region, Way,
};
use astra_sdk::{
    Action, AppContext, AppEntry, AppError, AppId, AppMetadata, AppState, Application, Brightness,
    Event, EventResult, InputEvent, RepeatSpeed, Settings, SystemView,
    host::{ChannelRequest, NOTIFICATION_CAPACITY, Navigation, Requests, Timers},
    state::StateError,
};
use astra_ui::{Ui, widgets};
use heapless::{Deque, String, Vec};

use crate::{
    Compositor, EventQueue, QueueFull, history,
    keyboard::{Intent, Keyboard},
    persistence::{HISTORY, Persistence, SYSTEM},
};

/// Maximum number of registered applications.
pub const MAX_APPS: usize = 32;
/// Raw key events buffered between two ticks.
pub const EVENT_QUEUE_CAPACITY: usize = 32;

const HOME: usize = 0;
/// Name of the document with the system settings.
const SYSTEM_DOCUMENT: &str = "astra.system";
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
///
/// `M` holds the [`MeshLog`]. It is large, so a platform with little stack keeps it
/// somewhere else, for example in a box.
pub struct Runtime<R, S, M = MeshLog> {
    registry: R,
    persistence: Persistence<S>,
    entries: Vec<AppEntry, MAX_APPS>,
    active: usize,
    queue: EventQueue<KeyEvent, EVENT_QUEUE_CAPACITY>,
    keyboard: Keyboard,
    timers: Timers,
    /// One alarm per application, also while it is suspended.
    alarms: [Option<Timestamp>; MAX_APPS],
    requests: Requests,
    toast: Option<Toast>,
    platform: PlatformInfo,
    status: SystemStatus,
    mesh: M,
    /// Messages that the platform has not taken yet.
    outgoing: Deque<Outgoing, MAX_OUTGOING>,
    /// An announcement that the platform has not taken yet.
    announcement: Option<Reach>,
    /// A name of the owner that the platform has not taken yet.
    new_owner: Option<heapless::String<32>>,
    /// The platform does not know the region yet.
    region_changed: bool,
    /// The platform does not know the joined channels yet.
    channels_changed: bool,
    settings: Settings,
    /// Brightness the display last accepted.
    sent_brightness: Option<Brightness>,
    now: Timestamp,
    redraw: bool,
}

impl<R: AppRegistry, S: Storage, M: BorrowMut<MeshLog>> Runtime<R, S, M> {
    /// Registers all applications, restores saved state and starts the home
    /// application. Unreadable state does not prevent booting.
    pub fn boot(
        registry: R,
        storage: S,
        mesh: M,
        platform: PlatformInfo,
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
            persistence: Persistence::new(storage),
            entries,
            active: HOME,
            queue: EventQueue::new(),
            keyboard: Keyboard::new(None),
            timers: Timers::default(),
            alarms: [None; MAX_APPS],
            requests: Requests::default(),
            toast: None,
            platform,
            status: SystemStatus::default(),
            mesh,
            outgoing: Deque::new(),
            announcement: None,
            new_owner: None,
            region_changed: true,
            channels_changed: true,
            settings: Settings::default(),
            sent_brightness: None,
            now,
            redraw: true,
        };
        runtime.restore();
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

    /// Adds a packet from the radio to [`mesh`](Self::mesh), and announces it if it
    /// is a message.
    pub fn receive(&mut self, received: Received, now: Timestamp) {
        self.now = self.now.max(now);
        self.redraw = true;
        if self.mesh.borrow_mut().record(received, self.now)
            && self.dispatch(Event::MeshMessage) == EventResult::Ignored
            && let Some(message) = self.mesh.borrow().messages().first()
            && let Way::Received { sender, .. } = &message.way
        {
            let text = &message.text;
            self.requests
                .set_notification(format_args!("{sender}: {text}"));
            self.apply_requests();
        }
    }

    /// Tells that messages to the owner can be read, and the owner's name on the mesh.
    ///
    /// An owner without a region comes from MeshCore, or from a version that knew only
    /// Europe. This is the region then.
    pub fn set_mesh_owner(&mut self, name: heapless::String<32>) {
        let mesh = self.mesh.borrow_mut();
        mesh.set_owner(name);
        if mesh.region().is_none() {
            // This needs no saving, because the next start concludes the same.
            mesh.set_region(Region::europe());
            self.region_changed = true;
        }
        self.redraw = true;
    }

    fn set_region(&mut self, region: &'static Region) {
        self.mesh.borrow_mut().set_region(region);
        self.region_changed = true;
        self.persistence.mark(SYSTEM, self.now);
        self.redraw = true;
    }

    /// The region, if it has changed since the last call. Until there is one, the radio
    /// has to stay off.
    pub fn take_region(&mut self) -> Option<&'static Region> {
        let changed = core::mem::take(&mut self.region_changed);
        self.mesh.borrow().region().filter(|_| changed)
    }

    /// Takes a new name of the owner. The platform stores it, creates keys if there are
    /// none, and then calls [`set_mesh_owner`](Self::set_mesh_owner).
    pub fn take_new_owner(&mut self) -> Option<heapless::String<32>> {
        self.new_owner.take()
    }

    /// Adds somebody to write to.
    pub fn add_mesh_contact(&mut self, contact: Contact) {
        self.mesh.borrow_mut().add_contact(contact);
        self.redraw = true;
    }

    /// Adds a channel that the owner did not join here. Returns `false` if there is no
    /// room.
    pub fn add_mesh_channel(&mut self, channel: Channel) -> bool {
        self.redraw = true;
        self.mesh.borrow_mut().channels.add(channel)
    }

    /// The joined channels, if they have changed since the last call.
    pub fn take_joined(&mut self) -> Option<Joined> {
        let changed = core::mem::take(&mut self.channels_changed);
        changed.then(|| self.mesh.borrow().channels.joined())
    }

    /// Takes a message that has to be sent. Report what becomes of it with
    /// [`set_delivery`](Self::set_delivery).
    pub fn take_outgoing(&mut self) -> Option<Outgoing> {
        self.outgoing.pop_front()
    }

    /// Takes a request to announce the owner. Report what becomes of it like for a
    /// message, with the number [`ANNOUNCEMENT`](astra_mesh::ANNOUNCEMENT).
    pub fn take_announcement(&mut self) -> Option<Reach> {
        self.announcement.take()
    }

    /// Tells how far a message got.
    pub fn set_delivery(&mut self, id: u32, delivery: Delivery) {
        self.mesh.borrow_mut().set_delivery(id, delivery);
        self.redraw = true;
    }

    /// What was heard on the radio and sent with it.
    pub fn mesh(&self) -> &MeshLog {
        self.mesh.borrow()
    }

    /// Processes everything that is due at `now`, in a fixed order: queued
    /// keys, key repeat, timers, alarms, saving, notification expiry.
    pub fn tick(&mut self, now: Timestamp) {
        self.now = self.now.max(now);
        let now = self.now;
        self.mark_history();

        while let Some(event) = self.queue.pop() {
            // Asked for every key, because the one before may have changed it.
            let app = self.registry.get(self.active);
            let typing = app.is_some_and(|app| app.takes_text());
            match self.keyboard.handle(event, now, typing) {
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
        while let Some(index) = self.pop_alarm(now) {
            self.ring(index);
        }
        while let Some(slot) = self.persistence.due(now) {
            self.save(slot);
        }
        self.apply_requests();
        self.mark_history();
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
            self.alarms.iter().flatten().min().copied(),
            self.persistence.next_deadline(),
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

    /// Stops all running applications, the active one first, and saves
    /// everything that is not saved yet.
    pub fn shutdown(&mut self) {
        self.stop(self.active);
        for index in 0..self.entries.len() {
            self.stop(index);
        }
        // Applications may not navigate during shutdown.
        self.requests = Requests::default();
        self.mark_history();
        for slot in 0..=HISTORY {
            self.persistence.hurry(slot, self.now);
        }
        while let Some(slot) = self.persistence.due(self.now) {
            self.save(slot);
        }
    }

    /// Gives the storage back. Without [`shutdown`](Self::shutdown) before,
    /// this is what a power loss leaves behind.
    pub fn into_storage(self) -> S {
        self.persistence.into_storage()
    }

    fn restore(&mut self) {
        let settings = &mut self.settings;
        let mesh = self.mesh.borrow_mut();
        let result = self
            .persistence
            .load(SYSTEM, SYSTEM_DOCUMENT, |version, data| {
                let loaded = Settings::load(version, data)?;
                // Before version 3 there was nothing but the settings.
                if version >= 3 {
                    let mut names = Joined::new();
                    for _ in 0..data.u8()? {
                        let name = data.str()?.chars().collect();
                        names.push(name).map_err(|_| StateError)?;
                    }
                    mesh.channels.set_joined(&names);
                }
                if version >= 4
                    && let Some(region) = Region::by_id(data.u8()?)
                {
                    mesh.set_region(region);
                }
                *settings = loaded;
                Ok(())
            });
        if result.is_err() {
            self.requests.set_notification("Settings could not be read");
        }
        self.keyboard.set_speed(repeat_speed(&self.settings));

        let mesh = self.mesh.borrow_mut();
        let mut damaged = false;
        for place in 0..MAX_MESSAGES as u8 {
            let name = history::document(place);
            let result = self.persistence.load(HISTORY, &name, |version, data| {
                mesh.restore(place, history::load(version, data)?);
                Ok(())
            });
            damaged |= result.is_err();
        }
        if damaged {
            self.requests
                .set_notification("Some messages could not be read");
        }

        for (index, entry) in self.entries.iter().enumerate() {
            let Some(app) = self.registry.get_mut(index) else {
                continue;
            };
            let AppMetadata { id, name, .. } = entry.metadata;
            let result = self
                .persistence
                .load(index, id.0, |version, data| app.restore(version, data));
            if result.is_err() {
                self.requests
                    .set_notification(format_args!("{name}: data could not be read"));
            }
        }
    }

    fn save(&mut self, slot: usize) {
        let now = self.now;
        let (name, saved) = if slot == SYSTEM {
            let settings = &self.settings;
            let joined = self.mesh.borrow().channels.joined();
            let region = self.mesh.borrow().region().map_or(0, |r| r.id);
            let version = Settings::VERSION;
            let saved = self
                .persistence
                .store(slot, SYSTEM_DOCUMENT, version, now, |out| {
                    settings.save(out)?;
                    out.u8(joined.len() as u8)?;
                    joined.iter().try_for_each(|name| out.str(name))?;
                    out.u8(region)
                });
            ("Settings", saved)
        } else if slot == HISTORY {
            ("Messages", self.save_history())
        } else {
            let Some(app) = self.registry.get(slot) else {
                return;
            };
            let AppMetadata { id, name, .. } = self.entries[slot].metadata;
            let version = app.state_version();
            let saved = self
                .persistence
                .store(slot, id.0, version, now, |out| app.save(out));
            (name, saved)
        };
        if !saved {
            self.requests
                .set_notification(format_args!("{name}: could not be saved"));
        }
    }

    /// Has changed messages stored soon.
    fn mark_history(&mut self) {
        if !self.persistence.is_pending(HISTORY) && self.mesh.borrow().unsaved().is_some() {
            self.persistence.mark(HISTORY, self.now);
        }
    }

    /// Stores every message that has changed. After an error the rest is tried later.
    fn save_history(&mut self) -> bool {
        let mesh = self.mesh.borrow_mut();
        while let Some((place, message)) = mesh.unsaved() {
            let name = history::document(place);
            let result =
                self.persistence
                    .store(HISTORY, &name, history::VERSION, self.now, |out| {
                        history::save(message, out)
                    });
            if !self.persistence.is_saved(HISTORY) {
                return result;
            }
            mesh.set_saved(place);
        }
        true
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
            mesh: self.mesh.borrow(),
            platform: &self.platform,
            persistent: self.persistence.is_available(),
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

    /// Takes the earliest alarm that is due and returns its application.
    fn pop_alarm(&mut self, now: Timestamp) -> Option<usize> {
        let (index, _) = self
            .alarms
            .iter()
            .enumerate()
            .filter_map(|(i, alarm)| Some((i, (*alarm)?)))
            .filter(|(_, time)| *time <= now)
            .min_by_key(|(_, time)| *time)?;
        self.alarms[index] = None;
        Some(index)
    }

    fn ring(&mut self, index: usize) {
        if index == self.active {
            let _ = self.dispatch(Event::Alarm);
            return;
        }
        // The timers belong to the active application.
        let timers = core::mem::take(&mut self.timers);
        self.with_app(index, |app, ctx| {
            let _ = app.on_event(Event::Alarm, ctx);
        });
        self.timers = timers;
        // A background application must not take over the screen.
        self.requests.navigation = None;
        self.requests.settings = None;
        self.requests.message = None;
        self.requests.channel = None;
        self.requests.read = None;
        self.requests.announce = None;
        self.requests.region = None;
        self.requests.owner = None;
        self.apply_requests();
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
            self.persistence.mark(SYSTEM, self.now);
            self.redraw = true;
        }
        if let Some(region) = self.requests.region.take() {
            self.set_region(region);
        }
        if let Some(name) = self.requests.owner.take() {
            self.new_owner = Some(name);
        }
        if let Some(reach) = self.requests.announce.take() {
            self.mesh.borrow_mut().record_announcement(self.now);
            self.announcement = Some(reach);
            self.redraw = true;
        }
        if let Some(chat) = self.requests.read.take() {
            self.mesh.borrow_mut().mark_read(chat);
            self.redraw = true;
        }
        if let Some(request) = self.requests.channel.take() {
            let channels = &mut self.mesh.borrow_mut().channels;
            match request {
                ChannelRequest::Join(name) => {
                    if let Some(channel) = Channel::from_hashtag(&name) {
                        channels.add(channel);
                    }
                }
                ChannelRequest::Leave(id) => channels.leave(id),
            }
            self.channels_changed = true;
            self.persistence.mark(SYSTEM, self.now);
            self.redraw = true;
        }
        if let Some((to, text)) = self.requests.message.take() {
            let id = self.mesh.borrow_mut().record_sent(to, &text, self.now);
            let message = Outgoing { id, to, text };
            if self.outgoing.push_back(message).is_err() {
                self.mesh.borrow_mut().set_delivery(id, Delivery::Failed);
            }
            self.redraw = true;
        }
        if let Some(message) = self.requests.notification.take() {
            let expires = self.now + NOTIFICATION_DURATION;
            self.toast = Some(Toast { message, expires });
            self.redraw = true;
        }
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
        self.persistence.hurry(self.active, self.now);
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
            self.alarms[index] = None;
            self.entries[index].state = AppState::Stopped;
        }
        result
    }

    fn stop(&mut self, index: usize) {
        if self.entries[index].state != AppState::Stopped {
            self.entries[index].state = AppState::Stopped;
            self.with_app(index, |app, ctx| app.on_stop(ctx));
            self.alarms[index] = None;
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
            mesh: self.mesh.borrow(),
            platform: &self.platform,
            persistent: self.persistence.is_available(),
            settings: self.settings,
            apps: &self.entries,
        };
        let foreground = self.entries[index].state == AppState::Active;
        let mut ctx = AppContext::new(view, foreground, &mut self.timers, &mut self.requests);
        let result = self.registry.get_mut(index).map(|app| call(app, &mut ctx));
        if core::mem::take(&mut self.requests.save) {
            self.persistence.mark(index, self.now);
        }
        if let Some(alarm) = self.requests.alarm.take() {
            self.alarms[index] = alarm;
        }
        result
    }
}
