//! Messages and nodes of a MeshCore network. It can write to
//! channels and to people, and join channels by name.
#![cfg_attr(not(test), no_std)]

use core::fmt::{self, Write};

use astra_sdk::{
    Action, AppContext, AppError, AppId, AppMetadata, Application, Duration, Event, EventResult,
    Icon, JoinError, SendError, SystemView, TimerId, Timestamp, Ui,
    display::WIDTH,
    embedded_graphics::{prelude::*, primitives::Rectangle},
    heapless::String,
    mesh::{
        Addressee, Channel, ChannelId, Channels, Delivery, HeardNode, LoggedMessage, MAX_TEXT,
        MeshLog, NodeKind, Recipient, Signal, Way,
    },
    text::{TextBuffer, wrap},
    widgets::{self, ActionHint, CONTENT_HEIGHT, ListState, TEXT_LINE_HEIGHT},
};

const TAB_WIDTH: i32 = 60;
const TABS_HEIGHT: u32 = 20;
const LIST_HEIGHT: u32 = CONTENT_HEIGHT - TABS_HEIGHT;
const MESSAGE_HEIGHT: u32 = 22;
const VISIBLE_MESSAGES: usize = widgets::visible_rows(LIST_HEIGHT, MESSAGE_HEIGHT);
const ROW_HEIGHT: u32 = 12;
const VISIBLE_NODES: usize = widgets::visible_rows(LIST_HEIGHT, ROW_HEIGHT);
const HEADING_HEIGHT: u32 = 18;
const COLUMNS: usize = widgets::text_columns(WIDTH as u32);
const EDITOR_ROWS: usize = widgets::visible_rows(CONTENT_HEIGHT - HEADING_HEIGHT, TEXT_LINE_HEIGHT);
/// Keeps the ages up to date.
const REFRESH: TimerId = TimerId(0);

static ICON: Icon = Icon([
    0x0000, 0x700E, 0x700E, 0x700E, 0x1818, 0x0C30, 0x07E0, 0x03C0, 0x03C0, 0x07E0, 0x0C30, 0x1818,
    0x700E, 0x700E, 0x700E, 0x0000,
]);

type Value = String<64>;

/// Text made of parts. An error only means that a long text was cut.
fn text(parts: fmt::Arguments<'_>) -> Value {
    let mut out = Value::new();
    let _ = out.write_fmt(parts);
    out
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Page {
    #[default]
    Messages,
    /// Whom to write to.
    Write,
    Nodes,
    Radio,
}

impl Page {
    const ALL: [(Self, &'static str); 4] = [
        (Self::Messages, "Messages"),
        (Self::Write, "Write"),
        (Self::Nodes, "Nodes"),
        (Self::Radio, "Radio"),
    ];
}

/// Something shown on its own. New packets move the lists, so this does not refer
/// to a position.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Open {
    Message(u32),
    Node([u8; 32]),
    /// Writing the draft, showing it from this wrapped line on.
    Draft {
        scroll: usize,
    },
    /// Typing the name of a channel to join.
    Join,
}

/// The mesh application.
#[derive(Debug, Default)]
pub struct Mesh {
    page: Page,
    messages: ListState,
    /// See [`Row`].
    recipients: ListState,
    nodes: ListState,
    open: Option<Open>,
    /// Kept until it is sent or somebody else is written to.
    draft: Draft,
    draft_to: Option<Recipient>,
    channel_name: ChannelName,
}

type ChannelName = TextBuffer<32>;

/// A row of the page for writing: the channels, one to join another, the contacts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row {
    Channel(usize),
    Join,
    Contact(usize),
}

impl Row {
    fn at(index: usize, channels: &Channels) -> Self {
        match index.checked_sub(channels.all().len()) {
            None => Self::Channel(index),
            Some(0) => Self::Join,
            Some(after) => Self::Contact(after - 1),
        }
    }

    fn count(mesh: &MeshLog) -> usize {
        mesh.channels.all().len() + 1 + mesh.contacts().len()
    }
}

type Draft = TextBuffer<MAX_TEXT>;

impl Mesh {
    fn start_refresh(ctx: &mut AppContext<'_>) -> Result<(), AppError> {
        ctx.set_interval(REFRESH, Duration::from_secs(10))
            .map_err(|_| AppError("no free timer"))
    }

    fn on_input(&mut self, action: Action, ctx: &mut AppContext<'_>) -> EventResult {
        match self.open {
            Some(Open::Draft { .. }) => return self.on_draft(action, ctx),
            Some(Open::Join) => return self.on_join(action, ctx),
            Some(Open::Message(id)) if action == Action::Confirm => {
                match ctx.view().mesh.messages().iter().find(|m| m.id == id) {
                    Some(message) => self.write_to(answer_to(message)),
                    None => self.open = None,
                }
                return EventResult::Handled;
            }
            Some(_) => {
                if !matches!(action, Action::Back | Action::Confirm) {
                    return EventResult::Ignored;
                }
                self.open = None;
                return EventResult::Handled;
            }
            None => {}
        }
        let mesh = ctx.view().mesh;
        let (messages, nodes) = (mesh.messages(), mesh.nodes());
        let recipients = Row::count(mesh);
        match (self.page, action) {
            (page, Action::Left | Action::Right) => {
                let index = Page::ALL.iter().position(|(p, _)| *p == page).unwrap_or(0);
                let next = if action == Action::Left {
                    index.checked_sub(1)
                } else {
                    index.checked_add(1)
                };
                let Some((page, _)) = next.and_then(|i| Page::ALL.get(i)) else {
                    return EventResult::Ignored;
                };
                self.page = *page;
            }
            (Page::Messages, Action::Confirm) => {
                let selected = messages.get(self.messages.selected());
                self.open = selected.map(|m| Open::Message(m.id));
            }
            (Page::Write, Action::Confirm) => {
                let to = match Row::at(self.recipients.selected(), &mesh.channels) {
                    Row::Channel(i) => {
                        let channel = mesh.channels.all().get(i);
                        channel.map(|c| Recipient::Channel(c.id()))
                    }
                    Row::Join => {
                        self.channel_name.clear();
                        self.open = Some(Open::Join);
                        return EventResult::Handled;
                    }
                    Row::Contact(i) => {
                        let contact = mesh.contacts().get(i);
                        contact.map(|c| Recipient::Contact(c.key))
                    }
                };
                if let Some(to) = to {
                    self.write_to(to);
                }
            }
            (Page::Write, Action::Backspace | Action::Delete) => {
                let Row::Channel(i) = Row::at(self.recipients.selected(), &mesh.channels) else {
                    return EventResult::Ignored;
                };
                match mesh.channels.all().get(i) {
                    Some(channel) if channel.is_joined() => {
                        ctx.notify(format_args!("Left {}", channel.name()));
                        ctx.leave_channel(channel.id());
                    }
                    _ => ctx.notify("This channel cannot be left"),
                }
            }
            (Page::Nodes, Action::Confirm) => {
                let selected = nodes.get(self.nodes.selected());
                self.open = selected.map(|n| Open::Node(n.advert.key));
            }
            (Page::Messages, action)
                if self
                    .messages
                    .navigate(action, messages.len(), VISIBLE_MESSAGES) => {}
            (Page::Write, action)
                if self.recipients.navigate(action, recipients, VISIBLE_NODES) => {}
            (Page::Nodes, action) if self.nodes.navigate(action, nodes.len(), VISIBLE_NODES) => {}
            _ => return EventResult::Ignored,
        }
        EventResult::Handled
    }

    fn write_to(&mut self, to: Recipient) {
        if self.draft_to != Some(to) {
            self.draft.clear();
            self.draft_to = Some(to);
        }
        self.open_draft(0);
    }

    /// Shows the draft, scrolled so that the cursor is visible.
    fn open_draft(&mut self, scroll: usize) {
        let (row, _) = self.draft.position(COLUMNS);
        let scroll = widgets::scroll_to(row, scroll, EDITOR_ROWS);
        self.open = Some(Open::Draft { scroll });
    }

    fn on_draft(&mut self, action: Action, ctx: &mut AppContext<'_>) -> EventResult {
        let draft = &mut self.draft;
        match action {
            Action::Back => {
                self.open = None;
                return EventResult::Handled;
            }
            Action::Confirm => {
                self.send(ctx);
                return EventResult::Handled;
            }
            Action::Text(c) => {
                if draft.insert(c).is_err() {
                    ctx.notify("A message cannot be longer");
                }
            }
            Action::Backspace => draft.backspace(),
            Action::Delete => draft.delete(),
            Action::Left => _ = draft.left(),
            Action::Right => _ = draft.right(),
            Action::Up => draft.up(COLUMNS),
            Action::Down => draft.down(COLUMNS),
            _ => return EventResult::Ignored,
        }
        if let Some(Open::Draft { scroll }) = self.open {
            self.open_draft(scroll);
        }
        EventResult::Handled
    }

    fn send(&mut self, ctx: &mut AppContext<'_>) {
        let Some(to) = self.draft_to else { return };
        match ctx.send_message(to, self.draft.text().trim()) {
            Ok(()) => {
                self.draft.clear();
                self.open = None;
                // The message is the first one there.
                self.page = Page::Messages;
                self.messages = ListState::default();
            }
            Err(SendError::NoRadio) => ctx.notify("There is no radio"),
            Err(SendError::NoKeys) => ctx.notify("Your MeshCore keys are not known"),
            Err(SendError::Empty) => ctx.notify("Write something first"),
            Err(SendError::TooLong) => ctx.notify("Too long for a channel"),
        }
    }

    fn on_join(&mut self, action: Action, ctx: &mut AppContext<'_>) -> EventResult {
        let name = &mut self.channel_name;
        match action {
            Action::Back => self.open = None,
            Action::Confirm => match ctx.join_channel(name.text()) {
                Ok(id) => self.write_to(Recipient::Channel(id)),
                Err(JoinError::Name) => ctx.notify("A name is one word, like #test"),
                Err(JoinError::Full) => ctx.notify("Leave another channel first"),
            },
            Action::Text(c) => {
                if name.insert(c).is_err() {
                    ctx.notify("A name cannot be longer");
                }
            }
            Action::Backspace => name.backspace(),
            Action::Delete => name.delete(),
            Action::Left => _ = name.left(),
            Action::Right => _ = name.right(),
            _ => return EventResult::Ignored,
        }
        EventResult::Handled
    }

    /// The new message is above all others now.
    fn on_message(&mut self, view: &SystemView<'_>) -> EventResult {
        let count = view.mesh.messages().len();
        // Stay with the selected message, unless it was the newest one.
        if self.messages.selected() > 0 {
            self.messages.next(count, VISIBLE_MESSAGES);
        }
        if self.page == Page::Messages && self.open.is_none() && self.messages.offset() == 0 {
            EventResult::Handled
        } else {
            // It is not on the screen, so the system has to announce it.
            EventResult::Ignored
        }
    }
}

/// Whom to write to when answering.
fn answer_to(message: &LoggedMessage) -> Recipient {
    match message.way {
        Way::Received {
            to: Addressee::Owner,
            key: Some(key),
            ..
        } => Recipient::Contact(key),
        // A message to the owner always has the key of its sender.
        Way::Received {
            to: Addressee::Channel(id),
            ..
        } => Recipient::Channel(id),
        Way::Received { .. } => Recipient::Channel(Channel::public().id()),
        Way::Sent { to, .. } => to,
    }
}

fn channel_name(channels: &Channels, id: ChannelId) -> &str {
    channels.get(id).map_or("(left)", Channel::name)
}

/// The other side of a message, for a heading.
fn other_side(message: &LoggedMessage) -> Value {
    match &message.way {
        Way::Received { sender, .. } => text(format_args!("{}", or_unnamed(sender))),
        Way::Sent { name, .. } => text(format_args!("To {}", or_unnamed(name))),
    }
}

fn delivery(delivery: Delivery, to: Recipient) -> &'static str {
    match (delivery, to) {
        (Delivery::Waiting, _) => "waiting",
        (Delivery::Sent, Recipient::Channel(_)) => "sent",
        (Delivery::Sent, Recipient::Contact(_)) => "sending",
        (Delivery::Delivered, _) => "delivered",
        (Delivery::Failed, _) => "not delivered",
    }
}

/// Time since something was heard.
fn age(now: Timestamp, heard: Timestamp) -> Value {
    let minutes = now.since(heard).as_secs() / 60;
    match minutes {
        0 => text(format_args!("now")),
        1..60 => text(format_args!("{minutes}m")),
        60..1440 => text(format_args!("{}h", minutes / 60)),
        _ => text(format_args!("{}d", minutes / 1440)),
    }
}

fn path(hops: Option<u8>) -> Value {
    match hops {
        None => text(format_args!("route unknown")),
        Some(0) => text(format_args!("direct")),
        Some(1) => text(format_args!("1 hop")),
        Some(hops) => text(format_args!("{hops} hops")),
    }
}

fn signal(signal: Signal) -> Value {
    let snr = f32::from(signal.snr_quarters) / 4.0;
    text(format_args!("{} dBm, SNR {snr:.1} dB", signal.rssi))
}

fn kind(kind: NodeKind) -> &'static str {
    match kind {
        NodeKind::Chat => "Person",
        NodeKind::Repeater => "Repeater",
        NodeKind::Room => "Room",
        NodeKind::Sensor => "Sensor",
        NodeKind::Other => "Other",
    }
}

fn or_unnamed(name: &str) -> &str {
    if name.is_empty() { "(no name)" } else { name }
}

/// Millionths of a degree. A float would round the last digits.
fn degrees(value: i32) -> Value {
    let (sign, value) = (if value < 0 { "-" } else { "" }, value.unsigned_abs());
    text(format_args!(
        "{sign}{}.{:05}",
        value / 1_000_000,
        value % 1_000_000 / 10
    ))
}

fn frequency(hz: u32) -> Value {
    let khz = hz / 1000;
    text(format_args!("{}.{:03} MHz", khz / 1000, khz % 1000))
}

/// A caption for a page without content.
fn nothing(ui: &mut Ui<'_>, what: &str, view: &SystemView<'_>) {
    let (colors, font) = (ui.theme().colors, ui.theme().fonts.body);
    let center = ui.area().top_left + Point::new(ui.area().size.width as i32 / 2, 24);
    ui.text_centered(center, what, font, colors.text);
    let (state, color) = match view.status.radio {
        Some(radio) => {
            let frequency = frequency(radio.frequency_hz);
            (
                text(format_args!("Listening on {frequency}")),
                colors.text_dim,
            )
        }
        None => (text(format_args!("There is no radio")), colors.warning),
    };
    ui.text_centered(center + Point::new(0, 16), &state, font, color);
}

/// Draws a label and a value in line `line` of the area.
fn field(ui: &mut Ui<'_>, line: usize, label: &str, value: &str) {
    let (colors, font) = (ui.theme().colors, ui.theme().fonts.body);
    let origin = ui.area().top_left + Point::new(8, line as i32 * 13 + 4);
    ui.text(origin, label, font, colors.text_dim);
    ui.text(origin + Point::new(72, 0), value, font, colors.text);
}

/// Draws a heading and returns the area below it.
fn heading(ui: &mut Ui<'_>, title: &str, note: &str) -> Rectangle {
    let (area, colors, fonts) = (ui.area(), ui.theme().colors, ui.theme().fonts);
    let right = area.top_left + Point::new(area.size.width as i32 - 8, 5);
    ui.text_right(right, note, fonts.body, colors.text_dim);
    let width = area.size.width - 24 - astra_sdk::text_width(fonts.body, note);
    let origin = area.top_left + Point::new(8, 3);
    ui.text_ellipsis(origin, title, width, fonts.title, colors.accent);
    below(area, HEADING_HEIGHT)
}

fn below(area: Rectangle, height: u32) -> Rectangle {
    let size = Size::new(area.size.width, area.size.height.saturating_sub(height));
    Rectangle::new(area.top_left + Point::new(0, height as i32), size)
}

fn render_message(ui: &mut Ui<'_>, message: &LoggedMessage, view: &SystemView<'_>) {
    let now = view.now;
    let area = heading(ui, &other_side(message), &age(now, message.at));
    let (colors, fonts) = (ui.theme().colors, ui.theme().fonts);
    // The longest message needs six lines, unless its words are very long.
    let columns = widgets::text_columns(area.size.width);
    let rows = widgets::visible_rows(area.size.height - 12, TEXT_LINE_HEIGHT);
    for (row, line) in wrap(&message.text, columns).take(rows).enumerate() {
        let y = row as i32 * TEXT_LINE_HEIGHT as i32 + 2;
        let line = &message.text[line.start..line.end];
        ui.text(
            area.top_left + Point::new(8, y),
            line,
            fonts.body,
            colors.text,
        );
    }
    let details = match &message.way {
        Way::Received {
            to,
            signal: strength,
            hops,
            ..
        } => text(format_args!(
            "{}, {}, {}",
            match to {
                Addressee::Channel(id) => channel_name(&view.mesh.channels, *id),
                Addressee::Owner => "To you",
            },
            path(*hops),
            signal(*strength)
        )),
        Way::Sent {
            to, delivery: got, ..
        } => text(format_args!(
            "{}",
            match (got, to) {
                (Delivery::Waiting, _) => "Waiting to be sent",
                (Delivery::Sent, Recipient::Channel(_)) => "Sent. Nobody confirms it in a channel",
                (Delivery::Sent, _) => "Sent, not confirmed yet",
                (Delivery::Delivered, _) => "Delivered",
                (Delivery::Failed, Recipient::Channel(_)) => "Could not be sent",
                (Delivery::Failed, _) => "Not delivered: nobody confirmed it",
            }
        )),
    };
    let bottom = area.top_left + Point::new(8, area.size.height as i32 - 10);
    let width = area.size.width - 16;
    ui.text_ellipsis(bottom, &details, width, fonts.small, colors.text_dim);
}

fn render_node(ui: &mut Ui<'_>, node: &HeardNode, now: Timestamp) {
    let advert = &node.advert;
    let area = heading(ui, or_unnamed(&advert.name), &age(now, node.heard));
    let mut ui = ui.clipped(area);
    let position = advert.position.map_or_else(
        || text(format_args!("not given")),
        |p| {
            text(format_args!(
                "{}, {}",
                degrees(p.latitude),
                degrees(p.longitude)
            ))
        },
    );
    let mut key = Value::new();
    for byte in &advert.key[..8] {
        let _ = write!(key, "{byte:02X}");
    }
    let _ = key.push_str("..");
    let fields: [(&str, &str); 5] = [
        ("Type", kind(advert.kind)),
        ("Position", &position),
        ("Path", &path(node.hops)),
        ("Signal", &signal(node.signal)),
        ("Key", &key),
    ];
    for (line, (label, value)) in fields.into_iter().enumerate() {
        field(&mut ui, line, label, value);
    }
}

impl Mesh {
    fn render_messages(&self, ui: &mut Ui<'_>, view: &SystemView<'_>) {
        let messages = view.mesh.messages();
        if messages.is_empty() {
            return nothing(ui, "No messages yet", view);
        }
        let len = messages.len();
        widgets::list(ui, &self.messages, len, MESSAGE_HEIGHT, |ui, row, i, _| {
            let (colors, fonts) = (ui.theme().colors, ui.theme().fonts);
            let message = &messages[i];
            let origin = row.top_left + Point::new(8, 1);
            let right = row.top_left + Point::new(row.size.width as i32 - 8, 1);
            let age = age(view.now, message.at);
            ui.text_right(right, &age, fonts.body, colors.text_dim);
            let (note, color) = match message.way {
                Way::Received {
                    to: Addressee::Owner,
                    ..
                } => ("to you", colors.warning),
                // The public channel is what one expects.
                Way::Received {
                    to: Addressee::Channel(id),
                    ..
                } if id != Channel::public().id() => {
                    let name = channel_name(&view.mesh.channels, id);
                    let end = name.char_indices().nth(12).map_or(name.len(), |(i, _)| i);
                    (&name[..end], colors.text_dim)
                }
                Way::Received { .. } => ("", colors.text_dim),
                Way::Sent {
                    to, delivery: got, ..
                } => {
                    let color = match got {
                        Delivery::Failed => colors.warning,
                        _ => colors.text_dim,
                    };
                    (delivery(got, to), color)
                }
            };
            let note_at = right - Point::new(30, 0);
            ui.text_right(note_at, note, fonts.body, color);
            let taken = 46 + astra_sdk::text_width(fonts.body, note) + 6;
            let width = row.size.width - taken;
            let name = other_side(message);
            ui.text_ellipsis(origin, &name, width, fonts.body, colors.accent);
            let (origin, width) = (origin + Point::new(0, 10), row.size.width - 16);
            ui.text_ellipsis(origin, &message.text, width, fonts.body, colors.text);
        });
    }

    fn render_recipients(&self, ui: &mut Ui<'_>, mesh: &MeshLog) {
        let rows = Row::count(mesh);
        widgets::list(ui, &self.recipients, rows, ROW_HEIGHT, |ui, row, i, _| {
            let (colors, font) = (ui.theme().colors, ui.theme().fonts.body);
            let (name, note, color) = match Row::at(i, &mesh.channels) {
                Row::Channel(i) => {
                    let channel = mesh.channels.all().get(i);
                    (channel.map_or("", Channel::name), "channel", colors.accent)
                }
                Row::Join => ("Join a channel...", "", colors.text_dim),
                Row::Contact(i) => {
                    let contact = mesh.contacts().get(i);
                    let name = contact.map_or("", |c| or_unnamed(&c.name));
                    (name, "", colors.text)
                }
            };
            let right = row.top_left + Point::new(row.size.width as i32 - 8, 1);
            ui.text_right(right, note, font, colors.text_dim);
            let width = row.size.width - 22 - astra_sdk::text_width(font, note);
            ui.text_ellipsis(row.top_left + Point::new(8, 1), name, width, font, color);
        });
    }

    fn render_join(&self, ui: &mut Ui<'_>) {
        let area = heading(ui, "Join a channel", "");
        let size = Size::new(area.size.width, TEXT_LINE_HEIGHT + 4);
        let line = Rectangle::new(area.top_left, size);
        widgets::text_area(&mut ui.clipped(line), &self.channel_name, 0);
        let (colors, font) = (ui.theme().colors, ui.theme().fonts.body);
        let notes = [
            "One word, such as #test.",
            "Everybody who knows it can read along.",
        ];
        for (i, note) in notes.into_iter().enumerate() {
            let origin = area.top_left + Point::new(8, 28 + i as i32 * 13);
            ui.text(origin, note, font, colors.text_dim);
        }
    }

    fn render_draft(&self, ui: &mut Ui<'_>, scroll: usize, view: &SystemView<'_>) {
        let name = match self.draft_to {
            Some(Recipient::Contact(key)) => {
                let contact = view.mesh.contacts().iter().find(|c| c.key == key);
                contact.map_or("(unknown)", |c| or_unnamed(&c.name))
            }
            Some(Recipient::Channel(id)) => channel_name(&view.mesh.channels, id),
            None => "",
        };
        let used = text(format_args!("{}/{MAX_TEXT}", self.draft.text().len()));
        let area = heading(ui, &text(format_args!("To {name}")), &used);
        widgets::text_area(&mut ui.clipped(area), &self.draft, scroll);
    }

    fn render_nodes(&self, ui: &mut Ui<'_>, view: &SystemView<'_>) {
        let nodes = view.mesh.nodes();
        if nodes.is_empty() {
            return nothing(ui, "No nodes yet", view);
        }
        widgets::list(ui, &self.nodes, nodes.len(), ROW_HEIGHT, |ui, row, i, _| {
            let (colors, font) = (ui.theme().colors, ui.theme().fonts.body);
            let node = &nodes[i];
            let origin = row.top_left + Point::new(8, 1);
            let name = or_unnamed(&node.advert.name);
            ui.text_ellipsis(origin, name, 132, font, colors.text);
            let kind_at = origin + Point::new(140, 0);
            ui.text(kind_at, kind(node.advert.kind), font, colors.text_dim);
            let right = row.top_left + Point::new(row.size.width as i32 - 8, 1);
            ui.text_right(right, &age(view.now, node.heard), font, colors.text_dim);
        });
    }
}

fn render_radio(ui: &mut Ui<'_>, view: &SystemView<'_>) {
    let Some(radio) = view.status.radio else {
        return nothing(ui, "Nothing can be received", view);
    };
    let you = if view.platform.simulated {
        " (simulated)"
    } else {
        ""
    };
    let bandwidth = radio.bandwidth_hz / 100;
    let tuned = text(format_args!(
        "{}, {}.{} kHz, SF{}",
        frequency(radio.frequency_hz),
        bandwidth / 10,
        bandwidth % 10,
        radio.spreading_factor
    ));
    let owner = view.mesh.owner().map_or("not known", or_unnamed);
    let packets = text(format_args!(
        "{}, {} not valid",
        view.mesh.packets(),
        view.mesh.invalid()
    ));
    let (latest, strength) = match view.mesh.latest() {
        Some((heard, strength)) => (age(view.now, heard), signal(strength)),
        None => (text(format_args!("none")), text(format_args!("-"))),
    };
    let fields: [(&str, &str); 5] = [
        ("Tuned to", &tuned),
        ("You", &text(format_args!("{owner}{you}"))),
        ("Packets", &packets),
        ("Latest", &latest),
        ("Signal", &strength),
    ];
    for (line, (label, value)) in fields.into_iter().enumerate() {
        field(ui, line, label, value);
    }
}

impl Application for Mesh {
    fn metadata(&self) -> AppMetadata {
        AppMetadata {
            id: AppId("astra.mesh"),
            name: "Mesh",
            description: "Messages by radio",
            icon: &ICON,
        }
    }

    fn on_start(&mut self, ctx: &mut AppContext<'_>) -> Result<(), AppError> {
        *self = Self::default();
        Self::start_refresh(ctx)
    }

    fn on_resume(&mut self, ctx: &mut AppContext<'_>) {
        // Messages that arrived meanwhile are at the top.
        self.messages = ListState::default();
        // Without the timer only the ages stop changing.
        let _ = Self::start_refresh(ctx);
    }

    fn on_event(&mut self, event: Event, ctx: &mut AppContext<'_>) -> EventResult {
        match event {
            Event::Input(input) => self.on_input(input.action, ctx),
            Event::MeshMessage => self.on_message(ctx.view()),
            Event::Timer(REFRESH) => EventResult::Handled,
            _ => EventResult::Ignored,
        }
    }

    fn takes_text(&self) -> bool {
        matches!(self.open, Some(Open::Draft { .. } | Open::Join))
    }

    fn actions(&self) -> &[ActionHint] {
        const PAGE: ActionHint = ActionHint::new("LEFT/RIGHT", "Page");
        const CLOSE: ActionHint = ActionHint::new("ESC", "Close");
        const BACK: ActionHint = ActionHint::new("ESC", "Back");
        match (self.open, self.page) {
            (Some(Open::Message(_)), _) => const { &[ActionHint::new("ENTER", "Answer"), BACK] },
            (Some(Open::Node(_)), _) => const { &[BACK] },
            (Some(Open::Draft { .. }), _) => const { &[ActionHint::new("ENTER", "Send"), BACK] },
            (Some(Open::Join), _) => const { &[ActionHint::new("ENTER", "Join"), BACK] },
            (None, Page::Write) => const { &[ActionHint::new("ENTER", "Write"), PAGE, CLOSE] },
            (None, Page::Radio) => const { &[PAGE, CLOSE] },
            (None, _) => const { &[ActionHint::new("ENTER", "Open"), PAGE, CLOSE] },
        }
    }

    fn render(&self, ui: &mut Ui<'_>, view: &SystemView<'_>) {
        let gone = "This is no longer in memory";
        match self.open {
            Some(Open::Message(id)) => {
                return match view.mesh.messages().iter().find(|m| m.id == id) {
                    Some(message) => render_message(ui, message, view),
                    None => nothing(ui, gone, view),
                };
            }
            Some(Open::Node(key)) => {
                return match view.mesh.nodes().iter().find(|n| n.advert.key == key) {
                    Some(node) => render_node(ui, node, view.now),
                    None => nothing(ui, gone, view),
                };
            }
            Some(Open::Draft { scroll }) => return self.render_draft(ui, scroll, view),
            Some(Open::Join) => return self.render_join(ui),
            None => {}
        }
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
            let center = Point::new(left + TAB_WIDTH / 2, origin.y + 4);
            ui.text_centered(center, name, font, color);
            if selected {
                let corner = Point::new(left + 8, origin.y + 16);
                let line = Rectangle::new(corner, Size::new(TAB_WIDTH as u32 - 16, 2));
                ui.fill(line, colors.accent);
            }
        }
        let mut ui = ui.clipped(below(ui.area(), TABS_HEIGHT));
        match self.page {
            Page::Messages => self.render_messages(&mut ui, view),
            Page::Write => self.render_recipients(&mut ui, view.mesh),
            Page::Nodes => self.render_nodes(&mut ui, view),
            Page::Radio => render_radio(&mut ui, view),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use astra_sdk::{
        host::ChannelRequest,
        mesh::{Content, Message, Received},
        testing::TestHost,
    };

    const SIGNAL: Signal = Signal {
        rssi: -112,
        snr_quarters: -18,
    };

    fn hear(app: &mut Mesh, host: &mut TestHost, text: &str) -> EventResult {
        let message = Message {
            to: Addressee::Channel(Channel::public().id()),
            time: 0,
            sender: String::new(),
            key: None,
            text: text.try_into().unwrap(),
        };
        let received = Received {
            signal: SIGNAL,
            hops: Some(2),
            content: Content::Message(message),
        };
        assert!(host.mesh.record(received, host.now));
        host.send(app, Event::MeshMessage)
    }

    #[test]
    fn a_message_is_announced_unless_it_is_visible() {
        let (mut app, mut host) = (Mesh::default(), TestHost::default());
        assert_eq!(hear(&mut app, &mut host, "one"), EventResult::Handled);
        host.press_all(&mut app, [Action::Confirm]);
        assert_eq!(hear(&mut app, &mut host, "two"), EventResult::Ignored);
        host.press_all(&mut app, [Action::Back, Action::Right, Action::Right]);
        assert_eq!(app.page, Page::Nodes);
        assert_eq!(hear(&mut app, &mut host, "three"), EventResult::Ignored);
    }

    #[test]
    fn new_messages_do_not_move_what_is_being_read() {
        let (mut app, mut host) = (Mesh::default(), TestHost::default());
        for text in ["one", "two", "three"] {
            let _ = hear(&mut app, &mut host, text);
        }
        assert_eq!(app.messages.selected(), 0, "the newest stays selected");
        host.press_all(&mut app, [Action::Down, Action::Confirm]);
        assert_eq!(app.open, Some(Open::Message(1)));
        let _ = hear(&mut app, &mut host, "four");
        assert_eq!(app.open, Some(Open::Message(1)));
        assert_eq!(app.messages.selected(), 2);
    }

    #[test]
    fn back_closes_a_message_before_the_application() {
        let (mut app, mut host) = (Mesh::default(), TestHost::default());
        assert_eq!(host.press(&mut app, Action::Confirm), EventResult::Handled);
        assert_eq!(app.open, None, "there is nothing to open");
        let _ = hear(&mut app, &mut host, "one");
        host.press_all(&mut app, [Action::Confirm]);
        assert_eq!(host.press(&mut app, Action::Back), EventResult::Handled);
        assert_eq!(host.press(&mut app, Action::Back), EventResult::Ignored);
    }

    #[test]
    fn an_answer_goes_to_where_the_message_came_from() {
        let to_owner = |key| LoggedMessage {
            id: 0,
            at: Timestamp::BOOT,
            text: String::new(),
            way: Way::Received {
                sender: String::new(),
                key,
                to: if key.is_some() {
                    Addressee::Owner
                } else {
                    Addressee::Channel(Channel::public().id())
                },
                signal: SIGNAL,
                hops: None,
            },
        };
        let person = Recipient::Contact([3; 32]);
        assert_eq!(answer_to(&to_owner(Some([3; 32]))), person);
        let public = Recipient::Channel(Channel::public().id());
        assert_eq!(answer_to(&to_owner(None)), public);
    }

    #[test]
    fn a_draft_is_kept_until_somebody_else_is_written_to() {
        let (mut app, mut host) = (Mesh::default(), TestHost::default());
        for text in ["one", "two"] {
            let _ = hear(&mut app, &mut host, text);
        }
        host.press_all(&mut app, [Action::Confirm, Action::Confirm]);
        assert!(app.takes_text());
        host.type_text(&mut app, "hello");
        host.press_all(&mut app, [Action::Back, Action::Down]);
        host.press_all(&mut app, [Action::Confirm, Action::Confirm]);
        assert_eq!(app.draft.text(), "hello");
        app.write_to(Recipient::Contact([3; 32]));
        assert_eq!(app.draft.text(), "");
        // There is no radio here.
        host.type_text(&mut app, "hi");
        host.press_all(&mut app, [Action::Confirm]);
        assert_eq!(host.notification(), Some("There is no radio"));
        assert!(host.requests.message.is_none());
        assert_eq!(app.draft.text(), "hi");
    }

    #[test]
    fn channels_are_joined_and_left() {
        let (mut app, mut host) = (Mesh::default(), TestHost::default());
        // Public, #test, and then the row to join another one.
        host.press_all(&mut app, [Action::Right, Action::Down, Action::Down]);
        host.press_all(&mut app, [Action::Confirm]);
        assert!(app.takes_text());
        host.type_text(&mut app, "two words");
        host.press_all(&mut app, [Action::Confirm]);
        assert!(host.requests.channel.is_none());
        (0..6).for_each(|_| host.press_all(&mut app, [Action::Backspace]));
        host.press_all(&mut app, [Action::Confirm]);
        let join = ChannelRequest::Join("#two".try_into().unwrap());
        assert_eq!(host.requests.channel.take(), Some(join));
        let two = Channel::from_hashtag("two").unwrap();
        assert_eq!(app.draft_to, Some(Recipient::Channel(two.id())));

        host.press_all(&mut app, [Action::Back, Action::Up, Action::Backspace]);
        let test = Channel::from_hashtag("test").unwrap();
        let leave = ChannelRequest::Leave(test.id());
        assert_eq!(host.requests.channel.take(), Some(leave));
        host.press_all(&mut app, [Action::Up, Action::Backspace]);
        assert!(host.requests.channel.is_none(), "the public one stays");
    }

    #[test]
    fn values_are_formatted_exactly() {
        assert_eq!(signal(SIGNAL), "-112 dBm, SNR -4.5 dB");
        assert_eq!(degrees(59_750_000), "59.75000");
        assert_eq!(degrees(-56_789), "-0.05678");
        assert_eq!(frequency(869_618_000), "869.618 MHz");
        let at = |minutes: u64| age(Timestamp::from_millis(minutes * 60_000), Timestamp::BOOT);
        assert_eq!(
            [at(0), at(59), at(60), at(1440)],
            ["now", "59m", "1h", "1d"]
        );
    }
}
