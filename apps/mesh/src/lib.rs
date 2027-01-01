//! Chats and nodes of a MeshCore network. It can write to
//! channels and to people, and join channels by name. The first time it asks for the
//! region and the name of the owner.
#![cfg_attr(not(test), no_std)]

use core::fmt::{self, Write};

use astra_sdk::{
    Action, AppContext, AppError, AppId, AppMetadata, Application, Duration, Event, EventResult,
    Icon, JoinError, MAX_OWNER_NAME, SendError, SystemView, TimerId, Timestamp, Ui,
    display::WIDTH,
    embedded_graphics::{pixelcolor::Rgb565, prelude::*, primitives::Rectangle},
    heapless::String,
    mesh::{
        Channel, Delivery, HeardNode, LoggedMessage, MAX_TEXT, MeshLog, NodeKind, Reach, Recipient,
        Region, Signal, Way,
    },
    system::Radio as RadioSettings,
    text::{TextBuffer, wrap},
    widgets::{self, ActionHint, CONTENT_HEIGHT, ListState, TEXT_LINE_HEIGHT},
};

/// Space between the names of two pages.
const TAB_GAP: i32 = 18;
const TABS_HEIGHT: u32 = 20;
const LIST_HEIGHT: u32 = CONTENT_HEIGHT - TABS_HEIGHT;
const CHAT_HEIGHT: u32 = 22;
const VISIBLE_CHATS: usize = widgets::visible_rows(LIST_HEIGHT, CHAT_HEIGHT);
const ROW_HEIGHT: u32 = 12;
const VISIBLE_NODES: usize = widgets::visible_rows(LIST_HEIGHT, ROW_HEIGHT);
const HEADING_HEIGHT: u32 = 18;
const VISIBLE_REGIONS: usize = widgets::visible_rows(CONTENT_HEIGHT - HEADING_HEIGHT, CHAT_HEIGHT);
/// Rows at the top of the page Radio that can be opened.
const RADIO_ROWS: usize = 3;
const COLUMNS: usize = widgets::text_columns(WIDTH as u32);
/// Lines of a chat on the screen, and of a draft.
const EDITOR_ROWS: usize = widgets::visible_rows(CONTENT_HEIGHT - HEADING_HEIGHT, TEXT_LINE_HEIGHT);
/// Keeps the ages up to date.
const REFRESH: TimerId = TimerId(0);
/// Looks once whether a question at the start was needed.
const CHECK: TimerId = TimerId(1);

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
    Chats,
    Channels,
    /// Everybody who can be written to, for a direct message.
    People,
    Nodes,
    Radio,
}

impl Page {
    const ALL: [(Self, &'static str); 5] = [
        (Self::Chats, "Chats"),
        (Self::Channels, "Channels"),
        (Self::People, "DM"),
        (Self::Nodes, "Nodes"),
        (Self::Radio, "Radio"),
    ];
}

/// Something shown on its own. New packets move the lists, so this does not refer
/// to a position.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Open {
    /// A chat, scrolled up by this many lines from the end.
    Chat {
        with: Recipient,
        scroll: usize,
    },
    Node([u8; 32]),
    /// Writing the draft, showing it from this wrapped line on.
    Draft {
        scroll: usize,
    },
    /// Typing the name of a channel to join.
    Join,
    /// Asking how far to announce the owner.
    Announce(Reach),
    /// Choosing the region.
    Regions,
    /// Typing the name of the owner.
    Name,
}

/// The mesh application.
#[derive(Debug, Default)]
pub struct Mesh {
    page: Page,
    chats: ListState,
    /// The chat selected in the list, which moves when messages arrive. `None` means
    /// whichever is the first.
    selected_chat: Option<Recipient>,
    /// The last row is for joining another channel.
    channels: ListState,
    people: ListState,
    nodes: ListState,
    open: Option<Open>,
    /// Kept until it is sent or somebody else is written to.
    draft: Draft,
    draft_to: Option<Recipient>,
    channel_name: ChannelName,
    /// How to be announced, one's name, and the region.
    radio: ListState,
    regions: ListState,
    owner_name: OwnerName,
    /// The open question came up by itself, because something was not known.
    asked: bool,
}

type ChannelName = TextBuffer<32>;

type OwnerName = TextBuffer<MAX_OWNER_NAME>;

type Draft = TextBuffer<MAX_TEXT>;

impl Mesh {
    fn start_refresh(ctx: &mut AppContext<'_>) -> Result<(), AppError> {
        ctx.set_interval(REFRESH, Duration::from_secs(10))
            .and_then(|()| ctx.set_timer(CHECK, Duration::from_secs(1)))
            .map_err(|_| AppError("no free timer"))
    }

    /// Asks for what is missing before the mesh can be used.
    fn set_up(&mut self, mesh: &MeshLog) {
        if mesh.region().is_none() {
            self.open_regions(mesh);
        } else if mesh.owner().is_none() {
            self.open_name(mesh);
        }
        self.asked = self.open.is_some();
    }

    /// Takes a question back if the answer has arrived. Just after the start of the
    /// device the owner may not be known yet.
    fn check_question(&mut self, mesh: &MeshLog) {
        let answered = match self.open {
            Some(Open::Regions) => mesh.region().is_some(),
            Some(Open::Name) => mesh.owner().is_some(),
            _ => false,
        };
        if self.asked && answered {
            self.open = None;
        }
    }

    fn open_regions(&mut self, mesh: &MeshLog) {
        let regions = Region::all();
        let current = regions.iter().position(|r| Some(r) == mesh.region());
        self.regions
            .select(current.unwrap_or(0), regions.len(), VISIBLE_REGIONS);
        self.open = Some(Open::Regions);
    }

    fn open_name(&mut self, mesh: &MeshLog) {
        // A name from MeshCore may be one byte longer. It has to be typed again then.
        let name = mesh.owner().unwrap_or("");
        self.owner_name = OwnerName::from_text(name).unwrap_or_default();
        self.owner_name.move_to_end();
        self.open = Some(Open::Name);
    }

    fn on_regions(&mut self, action: Action, ctx: &mut AppContext<'_>) -> EventResult {
        let regions = Region::all();
        match action {
            Action::Back => self.open = None,
            Action::Confirm => {
                let Some(region) = regions.get(self.regions.selected()) else {
                    return EventResult::Ignored;
                };
                ctx.set_region(region);
                if region.limits.is_none() {
                    ctx.notify("Here it only listens");
                }
                self.open = None;
                let mesh = ctx.view().mesh;
                if mesh.owner().is_none() {
                    self.open_name(mesh);
                }
            }
            action
                if self
                    .regions
                    .navigate(action, regions.len(), VISIBLE_REGIONS) => {}
            _ => return EventResult::Ignored,
        }
        EventResult::Handled
    }

    fn on_name(&mut self, action: Action, ctx: &mut AppContext<'_>) -> EventResult {
        let name = &mut self.owner_name;
        match action {
            Action::Back => self.open = None,
            Action::Confirm => {
                if !ctx.set_owner_name(name.text()) {
                    ctx.notify("Write a name first");
                    return EventResult::Handled;
                }
                // Others know the name only after that.
                let region = ctx.view().mesh.region();
                let may_send = region.is_some_and(|r| r.limits.is_some());
                let ready = may_send && ctx.view().status.radio.is_some();
                self.open = ready.then_some(Open::Announce(Reach::Everybody));
            }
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

    fn on_input(&mut self, action: Action, ctx: &mut AppContext<'_>) -> EventResult {
        match self.open {
            Some(Open::Draft { .. }) => return self.on_draft(action, ctx),
            Some(Open::Join) => return self.on_join(action, ctx),
            Some(Open::Announce(reach)) => return self.on_announce(reach, action, ctx),
            Some(Open::Regions) => return self.on_regions(action, ctx),
            Some(Open::Name) => return self.on_name(action, ctx),
            Some(Open::Chat { with, scroll }) => return self.on_chat(with, scroll, action, ctx),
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
        let nodes = mesh.nodes();
        let (chats, channels) = (mesh.chats().count(), mesh.channels.all());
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
            (Page::Chats, Action::Confirm) => {
                if let Some(latest) = mesh.chats().nth(self.chats.selected()) {
                    self.open_chat(latest.chat(), ctx);
                }
            }
            (Page::Channels, Action::Confirm) => match channels.get(self.channels.selected()) {
                Some(channel) => self.open_chat(Recipient::Channel(channel.id()), ctx),
                None => {
                    self.channel_name.clear();
                    self.open = Some(Open::Join);
                }
            },
            (Page::Channels, Action::Backspace | Action::Delete) => {
                match channels.get(self.channels.selected()) {
                    Some(channel) if channel.is_joined() => {
                        ctx.notify(format_args!("Left {}", channel.name()));
                        ctx.leave_channel(channel.id());
                    }
                    Some(_) => ctx.notify("This channel cannot be left"),
                    None => return EventResult::Ignored,
                }
            }
            (Page::People, Action::Confirm) => {
                if let Some(contact) = mesh.contacts().get(self.people.selected()) {
                    self.open_chat(Recipient::Contact(contact.key), ctx);
                }
            }
            (Page::Nodes, Action::Confirm) => {
                let selected = nodes.get(self.nodes.selected());
                self.open = selected.map(|n| Open::Node(n.advert.key));
            }
            (Page::Radio, Action::Confirm) => match self.radio.selected() {
                0 => self.open = Some(Open::Announce(Reach::Nearby)),
                chosen => {
                    self.asked = false;
                    if chosen == 1 {
                        self.open_name(mesh);
                    } else {
                        self.open_regions(mesh);
                    }
                }
            },
            (Page::Radio, action) if self.radio.navigate(action, RADIO_ROWS, RADIO_ROWS) => {}
            (Page::Chats, action) if self.chats.navigate(action, chats, VISIBLE_CHATS) => {
                let index = self.chats.selected();
                let selected = mesh.chats().nth(index).filter(|_| index > 0);
                self.selected_chat = selected.map(LoggedMessage::chat);
            }
            (Page::Channels, action)
                if self
                    .channels
                    .navigate(action, channels.len() + 1, VISIBLE_NODES) => {}
            (Page::People, action)
                if self
                    .people
                    .navigate(action, mesh.contacts().len(), VISIBLE_NODES) => {}
            (Page::Nodes, action) if self.nodes.navigate(action, nodes.len(), VISIBLE_NODES) => {}
            _ => return EventResult::Ignored,
        }
        EventResult::Handled
    }

    /// Shows a chat, or starts to write if there is nothing to show yet.
    fn open_chat(&mut self, with: Recipient, ctx: &mut AppContext<'_>) {
        if ctx.view().mesh.chat(with).next().is_none() {
            return self.write_to(with);
        }
        ctx.mark_read(with);
        self.open = Some(Open::Chat { with, scroll: 0 });
    }

    fn on_chat(
        &mut self,
        with: Recipient,
        scroll: usize,
        action: Action,
        ctx: &mut AppContext<'_>,
    ) -> EventResult {
        let mesh = ctx.view().mesh;
        let highest = mesh.chat(with).map(lines).sum::<usize>();
        let highest = highest.saturating_sub(EDITOR_ROWS);
        let scroll = match action {
            Action::Back => {
                self.open = None;
                return EventResult::Handled;
            }
            Action::Confirm => {
                match with {
                    Recipient::Channel(id) if mesh.channels.get(id).is_none() => {
                        ctx.notify("You have left this channel");
                    }
                    _ => self.write_to(with),
                }
                return EventResult::Handled;
            }
            Action::Up => (scroll + 1).min(highest),
            Action::Down => scroll.min(highest).saturating_sub(1),
            _ => return EventResult::Ignored,
        };
        if scroll == 0 {
            ctx.mark_read(with);
        }
        self.open = Some(Open::Chat { with, scroll });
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
                let chat = self.draft_to.filter(|to| {
                    let mut messages = ctx.view().mesh.chat(*to);
                    messages.next().is_some()
                });
                self.open = chat.map(|with| Open::Chat { with, scroll: 0 });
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
                ctx.mark_read(to);
                // The message will be at the end of the chat.
                self.open = Some(Open::Chat {
                    with: to,
                    scroll: 0,
                });
                // Its chat is the first one in the list.
                self.selected_chat = None;
                self.chats = ListState::default();
            }
            Err(SendError::Empty) => ctx.notify("Write something first"),
            Err(SendError::TooLong) => ctx.notify("Too long for a channel"),
            Err(error) => ctx.notify(why_not(error)),
        }
    }

    fn on_announce(
        &mut self,
        reach: Reach,
        action: Action,
        ctx: &mut AppContext<'_>,
    ) -> EventResult {
        self.open = match (action, reach) {
            (Action::Left, _) => Some(Open::Announce(Reach::Nearby)),
            (Action::Right, _) | (Action::FocusNext | Action::FocusPrevious, Reach::Nearby) => {
                Some(Open::Announce(Reach::Everybody))
            }
            (Action::FocusNext | Action::FocusPrevious, _) => Some(Open::Announce(Reach::Nearby)),
            (Action::Back, _) => None,
            (Action::Confirm, _) => {
                if let Err(error) = ctx.announce(reach) {
                    ctx.notify(why_not(error));
                }
                None
            }
            _ => return EventResult::Ignored,
        };
        EventResult::Handled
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

    /// The new message is the first one in the log now.
    fn on_message(&mut self, ctx: &mut AppContext<'_>) -> EventResult {
        let mesh = ctx.view().mesh;
        // Stay with the selected chat.
        let index = self
            .selected_chat
            .and_then(|chat| mesh.chats().position(|m| m.chat() == chat));
        let count = mesh.chats().count();
        self.chats.select(index.unwrap_or(0), count, VISIBLE_CHATS);

        let Some(message) = mesh.messages().first() else {
            return EventResult::Ignored;
        };
        // If it is not on the screen, the system has to announce it.
        match &mut self.open {
            Some(Open::Chat { with, scroll: 0 }) if *with == message.chat() => {
                ctx.mark_read(message.chat());
                EventResult::Handled
            }
            Some(Open::Chat { with, scroll }) if *with == message.chat() => {
                // Stay with the lines that are being read.
                *scroll += lines(message);
                EventResult::Ignored
            }
            None if self.page == Page::Chats && self.chats.offset() == 0 => EventResult::Handled,
            _ => EventResult::Ignored,
        }
    }
}

/// Why nothing at all can be sent.
fn why_not(error: SendError) -> &'static str {
    match error {
        SendError::NoRadio => "There is no radio",
        SendError::ListenOnly => "It only listens in this region",
        _ => "Choose your name first, on the page Radio",
    }
}

/// Lines that a message takes in a chat, including the one about it.
fn lines(message: &LoggedMessage) -> usize {
    1 + wrap(&message.text, COLUMNS).count()
}

/// Name of the channel or of the person.
fn chat_name(mesh: &MeshLog, chat: Recipient) -> &str {
    let key = match chat {
        Recipient::Channel(id) => return mesh.channels.get(id).map_or("(left)", Channel::name),
        Recipient::Contact(key) => key,
    };
    if let Some(contact) = mesh.contacts().iter().find(|c| c.key == key) {
        return or_unnamed(&contact.name);
    }
    // Not everybody is listed.
    let mut names = mesh.chat(chat).map(|m| match &m.way {
        Way::Received { sender: name, .. } | Way::Sent { name, .. } => name,
    });
    or_unnamed(names.next().map_or("", |name| name))
}

/// Who wrote a message.
fn author(message: &LoggedMessage) -> &str {
    match &message.way {
        Way::Received { sender, .. } => or_unnamed(sender),
        Way::Sent { .. } => "You",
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

/// Without a clock, nobody knows how long the device was off.
fn message_age(now: Timestamp, message: &LoggedMessage) -> Value {
    message
        .at
        .map_or_else(|| text(format_args!("old")), |at| age(now, at))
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
        None if view.mesh.region().is_none() => (
            text(format_args!("Choose your region on the page Radio")),
            colors.warning,
        ),
        None => (text(format_args!("There is no radio")), colors.warning),
    };
    ui.text_centered(center + Point::new(0, 16), &state, font, color);
}

/// Draws a label and a value in line `line` of the area.
fn field(ui: &mut Ui<'_>, line: usize, label: &str, value: &str) {
    let origin = ui.area().top_left + Point::new(8, line as i32 * 13 + 4);
    field_at(ui, origin, label, value);
}

fn field_at(ui: &mut Ui<'_>, origin: Point, label: &str, value: &str) {
    let (colors, font) = (ui.theme().colors, ui.theme().fonts.body);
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

fn render_chat(ui: &mut Ui<'_>, with: Recipient, scroll: usize, view: &SystemView<'_>) {
    let mesh = view.mesh;
    let area = heading(ui, chat_name(mesh, with), "");
    let (colors, font) = (ui.theme().colors, ui.theme().fonts.body);
    let total = mesh.chat(with).map(lines).sum::<usize>();
    let hidden = total.saturating_sub(EDITOR_ROWS);
    let first = hidden.saturating_sub(scroll);
    let visible = first..first + EDITOR_ROWS;
    let place = |line: usize| {
        let y = (line - first) as i32 * TEXT_LINE_HEIGHT as i32;
        area.top_left + Point::new(8, y)
    };
    let mut next = 0;
    for message in mesh.chat(with).rev() {
        let head = next;
        next += lines(message);
        if visible.contains(&head) {
            let (note, color) = match message.way {
                Way::Received { hops, .. } => (path(hops), colors.text_dim),
                Way::Sent {
                    to, delivery: got, ..
                } => {
                    let color = match got {
                        Delivery::Failed => colors.warning,
                        _ => colors.text_dim,
                    };
                    (text(format_args!("{}", delivery(got, to))), color)
                }
            };
            let right = place(head) + Point::new(area.size.width as i32 - 16, 0);
            let age = message_age(view.now, message);
            ui.text_right(right, &age, font, colors.text_dim);
            ui.text_right(right - Point::new(26, 0), &note, font, color);
            let width = area.size.width - 54 - astra_sdk::text_width(font, &note);
            let color = match message.way {
                Way::Received { .. } => colors.accent,
                Way::Sent { .. } => colors.text_dim,
            };
            ui.text_ellipsis(place(head), author(message), width, font, color);
        }
        for (i, line) in wrap(&message.text, COLUMNS).enumerate() {
            let at = head + 1 + i;
            if visible.contains(&at) {
                let line = &message.text[line.start..line.end];
                ui.text(place(at), line, font, colors.text);
            }
        }
    }
    widgets::scrollbar(&mut ui.clipped(area), first, EDITOR_ROWS, total);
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

/// How many messages are new, if any.
fn news(unread: usize) -> Value {
    match unread {
        0 => Value::new(),
        unread => text(format_args!("{unread} new")),
    }
}

fn name_row(ui: &mut Ui<'_>, row: Rectangle, name: &str, unread: usize, color: Rgb565) {
    let (warning, font) = (ui.theme().colors.warning, ui.theme().fonts.body);
    let note = news(unread);
    let right = row.top_left + Point::new(row.size.width as i32 - 8, 1);
    ui.text_right(right, &note, font, warning);
    let width = row.size.width - 22 - astra_sdk::text_width(font, &note);
    ui.text_ellipsis(row.top_left + Point::new(8, 1), name, width, font, color);
}

impl Mesh {
    fn render_chats(&self, ui: &mut Ui<'_>, view: &SystemView<'_>) {
        let mesh = view.mesh;
        let len = mesh.chats().count();
        if len == 0 {
            return nothing(ui, "No messages yet", view);
        }
        widgets::list(ui, &self.chats, len, CHAT_HEIGHT, |ui, row, i, _| {
            let Some(latest) = mesh.chats().nth(i) else {
                return;
            };
            let (colors, font) = (ui.theme().colors, ui.theme().fonts.body);
            let origin = row.top_left + Point::new(8, 1);
            let right = row.top_left + Point::new(row.size.width as i32 - 8, 1);
            let age = message_age(view.now, latest);
            ui.text_right(right, &age, font, colors.text_dim);
            let (note, color) = match (mesh.unread(latest.chat()), &latest.way) {
                (
                    0,
                    Way::Sent {
                        to, delivery: got, ..
                    },
                ) => {
                    let color = match got {
                        Delivery::Failed => colors.warning,
                        _ => colors.text_dim,
                    };
                    (text(format_args!("{}", delivery(*got, *to))), color)
                }
                (unread, _) => (news(unread), colors.warning),
            };
            ui.text_right(right - Point::new(30, 0), &note, font, color);
            let width = row.size.width - 52 - astra_sdk::text_width(font, &note);
            let name = chat_name(mesh, latest.chat());
            ui.text_ellipsis(origin, name, width, font, colors.accent);

            // A person's chat shows who wrote only if it was the owner.
            let origin = origin + Point::new(0, 10);
            let mut author_width = 0;
            if !matches!(
                (&latest.way, latest.chat()),
                (Way::Received { .. }, Recipient::Contact(_))
            ) {
                let mut author: String<16> = author(latest).chars().take(12).collect();
                let _ = author.push_str(": ");
                ui.text(origin, &author, font, colors.text_dim);
                author_width = astra_sdk::text_width(font, &author);
            }
            let width = row.size.width - 16 - author_width;
            let at = origin + Point::new(author_width as i32, 0);
            ui.text_ellipsis(at, &latest.text, width, font, colors.text);
        });
    }

    fn render_channels(&self, ui: &mut Ui<'_>, mesh: &MeshLog) {
        let channels = mesh.channels.all();
        let rows = channels.len() + 1;
        widgets::list(ui, &self.channels, rows, ROW_HEIGHT, |ui, row, i, _| {
            let accent = ui.theme().colors.accent;
            match channels.get(i) {
                Some(channel) => {
                    let unread = mesh.unread(Recipient::Channel(channel.id()));
                    name_row(ui, row, channel.name(), unread, accent);
                }
                None => {
                    let color = ui.theme().colors.text_dim;
                    name_row(ui, row, "Join a channel...", 0, color);
                }
            }
        });
    }

    fn render_people(&self, ui: &mut Ui<'_>, view: &SystemView<'_>) {
        let people = view.mesh.contacts();
        if people.is_empty() {
            return nothing(ui, "Nobody is known yet", view);
        }
        widgets::list(
            ui,
            &self.people,
            people.len(),
            ROW_HEIGHT,
            |ui, row, i, _| {
                let unread = view.mesh.unread(Recipient::Contact(people[i].key));
                let color = ui.theme().colors.text;
                name_row(ui, row, or_unnamed(&people[i].name), unread, color);
            },
        );
    }

    fn render_join(&self, ui: &mut Ui<'_>) {
        let notes = [
            "One word, such as #test.",
            "Everybody who knows it can read along.",
        ];
        render_line(ui, "Join a channel", &self.channel_name, notes);
    }

    fn render_draft(&self, ui: &mut Ui<'_>, scroll: usize, view: &SystemView<'_>) {
        let name = self.draft_to.map_or("", |to| chat_name(view.mesh, to));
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

/// Frequency, bandwidth and spreading factor.
fn tuning(radio: &RadioSettings) -> Value {
    text(format_args!(
        "{}, {} kHz, SF{}",
        frequency(radio.frequency_hz),
        f64::from(radio.bandwidth_hz) / 1000.0,
        radio.spreading_factor
    ))
}

impl Mesh {
    fn render_radio(&self, ui: &mut Ui<'_>, view: &SystemView<'_>) {
        let mesh = view.mesh;
        let announced = match mesh.announced() {
            None => text(format_args!("not since the start")),
            Some((_, Delivery::Waiting)) => text(format_args!("waiting")),
            Some((_, Delivery::Failed)) => text(format_args!("failed")),
            Some((at, _)) => age(view.now, at),
        };
        let owner = match (mesh.owner(), view.platform.simulated) {
            (None, _) => text(format_args!("no name yet")),
            (Some(name), false) => text(format_args!("{}", or_unnamed(name))),
            (Some(name), true) => text(format_args!("{} (simulated)", or_unnamed(name))),
        };
        let region = mesh.region().map_or("not chosen", |r| r.name);
        let tuned = view.status.radio.as_ref().map(tuning);
        let packets = text(format_args!(
            "{}, {} not valid",
            mesh.packets(),
            mesh.invalid()
        ));
        let (latest, strength) = match mesh.latest() {
            Some((heard, strength)) => (age(view.now, heard), signal(strength)),
            None => (text(format_args!("none")), text(format_args!("-"))),
        };
        let fields: [(&str, &str); 7] = [
            ("Announced", &announced),
            ("You", &owner),
            ("Region", region),
            ("Tuned to", tuned.as_deref().unwrap_or("nothing")),
            ("Packets", &packets),
            ("Latest", &latest),
            ("Signal", &strength),
        ];
        let (open, rest) = fields.split_at(RADIO_ROWS);
        widgets::list(ui, &self.radio, open.len(), ROW_HEIGHT, |ui, row, i, _| {
            let (label, value) = open[i];
            field_at(ui, row.top_left + Point::new(8, 1), label, value);
        });
        for (i, (label, value)) in rest.iter().enumerate() {
            let y = (RADIO_ROWS + i) as i32 * ROW_HEIGHT as i32 + 5;
            field_at(ui, ui.area().top_left + Point::new(8, y), label, value);
        }
    }

    fn render_regions(&self, ui: &mut Ui<'_>) {
        let area = heading(ui, "Where are you?", "");
        let regions = Region::all();
        let mut ui = ui.clipped(area);
        widgets::list(
            &mut ui,
            &self.regions,
            regions.len(),
            CHAT_HEIGHT,
            |ui, row, i, _| {
                let (colors, font) = (ui.theme().colors, ui.theme().fonts.body);
                let region = &regions[i];
                let origin = row.top_left + Point::new(8, 1);
                ui.text(origin, region.name, font, colors.text);
                let origin = origin + Point::new(0, 10);
                ui.text(origin, &tuning(&region.radio), font, colors.text_dim);
                let right = row.top_left + Point::new(row.size.width as i32 - 8, 1);
                match region.limits {
                    Some(limits) => {
                        let power = text(format_args!("{} dBm", limits.power_dbm));
                        ui.text_right(right, &power, font, colors.text_dim);
                    }
                    None => ui.text_right(right, "listen only", font, colors.warning),
                }
            },
        );
    }

    fn render_name(&self, ui: &mut Ui<'_>) {
        let notes = [
            "Others see it with your messages.",
            "You can change it on the page Radio.",
        ];
        render_line(ui, "Your name on the mesh", &self.owner_name, notes);
    }
}

/// A question that is answered with one line of text.
fn render_line<const N: usize>(
    ui: &mut Ui<'_>,
    title: &str,
    answer: &TextBuffer<N>,
    notes: [&str; 2],
) {
    let area = heading(ui, title, "");
    let size = Size::new(area.size.width, TEXT_LINE_HEIGHT + 4);
    let line = Rectangle::new(area.top_left, size);
    widgets::text_area(&mut ui.clipped(line), answer, 0);
    let (colors, font) = (ui.theme().colors, ui.theme().fonts.body);
    for (i, note) in notes.into_iter().enumerate() {
        let origin = area.top_left + Point::new(8, 28 + i as i32 * 13);
        ui.text(origin, note, font, colors.text_dim);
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
        self.set_up(ctx.view().mesh);
        Self::start_refresh(ctx)
    }

    fn on_resume(&mut self, ctx: &mut AppContext<'_>) {
        // Messages that arrived meanwhile are at the top.
        self.selected_chat = None;
        self.chats = ListState::default();
        if let Some(Open::Chat { with, .. }) = self.open {
            self.open_chat(with, ctx);
        }
        if self.open.is_none() {
            self.set_up(ctx.view().mesh);
        }
        // Without the timer only the ages stop changing.
        let _ = Self::start_refresh(ctx);
    }

    fn on_event(&mut self, event: Event, ctx: &mut AppContext<'_>) -> EventResult {
        match event {
            Event::Input(input) => self.on_input(input.action, ctx),
            Event::MeshMessage => self.on_message(ctx),
            Event::Timer(REFRESH | CHECK) => {
                self.check_question(ctx.view().mesh);
                EventResult::Handled
            }
            _ => EventResult::Ignored,
        }
    }

    fn takes_text(&self) -> bool {
        matches!(
            self.open,
            Some(Open::Draft { .. } | Open::Join | Open::Name)
        )
    }

    fn actions(&self) -> &[ActionHint] {
        const PAGE: ActionHint = ActionHint::new("LEFT/RIGHT", "Page");
        const CLOSE: ActionHint = ActionHint::new("ESC", "Close");
        const BACK: ActionHint = ActionHint::new("ESC", "Back");
        match (self.open, self.page) {
            (Some(Open::Chat { .. }), _) => {
                const {
                    &[
                        ActionHint::new("ENTER", "Write"),
                        ActionHint::new("UP/DOWN", "Scroll"),
                        BACK,
                    ]
                }
            }
            (Some(Open::Node(_)), _) => const { &[BACK] },
            (Some(Open::Draft { .. }), _) => const { &[ActionHint::new("ENTER", "Send"), BACK] },
            (Some(Open::Announce(_)), _) => {
                const {
                    &[
                        ActionHint::new("LEFT/RIGHT", "Choose"),
                        ActionHint::new("ENTER", "Send"),
                        BACK,
                    ]
                }
            }
            (Some(Open::Join), _) => const { &[ActionHint::new("ENTER", "Join"), BACK] },
            (Some(Open::Regions), _) => {
                const {
                    &[
                        ActionHint::new("ENTER", "Choose"),
                        ActionHint::new("UP/DOWN", "Select"),
                        BACK,
                    ]
                }
            }
            (Some(Open::Name), _) => const { &[ActionHint::new("ENTER", "Done"), BACK] },
            (None, _) => const { &[ActionHint::new("ENTER", "Open"), PAGE, CLOSE] },
        }
    }

    fn render(&self, ui: &mut Ui<'_>, view: &SystemView<'_>) {
        let gone = "This is no longer in memory";
        match self.open {
            Some(Open::Chat { with, scroll }) => return render_chat(ui, with, scroll, view),
            Some(Open::Node(key)) => {
                return match view.mesh.nodes().iter().find(|n| n.advert.key == key) {
                    Some(node) => render_node(ui, node, view.now),
                    None => nothing(ui, gone, view),
                };
            }
            Some(Open::Draft { scroll }) => return self.render_draft(ui, scroll, view),
            Some(Open::Join) => return self.render_join(ui),
            Some(Open::Regions) => return self.render_regions(ui),
            Some(Open::Name) => return self.render_name(ui),
            Some(Open::Announce(_)) | None => {}
        }
        let mut left = ui.area().top_left;
        for (page, name) in Page::ALL {
            let (colors, font) = (ui.theme().colors, ui.theme().fonts.body);
            let width = astra_sdk::text_width(font, name);
            let origin = left + Point::new(TAB_GAP / 2, 4);
            left.x += width as i32 + TAB_GAP;
            if page == self.page {
                ui.text(origin, name, font, colors.accent);
                let line = Rectangle::new(origin + Point::new(0, 12), Size::new(width, 2));
                ui.fill(line, colors.accent);
            } else {
                ui.text(origin, name, font, colors.text_dim);
            }
        }
        let mut ui = ui.clipped(below(ui.area(), TABS_HEIGHT));
        match self.page {
            Page::Chats => self.render_chats(&mut ui, view),
            Page::Channels => self.render_channels(&mut ui, view.mesh),
            Page::People => self.render_people(&mut ui, view),
            Page::Nodes => self.render_nodes(&mut ui, view),
            Page::Radio => self.render_radio(&mut ui, view),
        }
        if let Some(Open::Announce(reach)) = self.open {
            let question = "Who will get your name?";
            let answers = ["Nearby", "Everybody"];
            let selected = usize::from(reach == Reach::Everybody);
            widgets::dialog(&mut ui, "Announce yourself", question, answers, selected);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use astra_sdk::{
        host::ChannelRequest,
        mesh::{Addressee, Content, Message, Received},
        testing::TestHost,
    };

    const SIGNAL: Signal = Signal {
        rssi: -112,
        snr_quarters: -18,
    };

    fn public() -> Recipient {
        Recipient::Channel(Channel::public().id())
    }

    fn hear(app: &mut Mesh, host: &mut TestHost, text: &str) -> EventResult {
        hear_from(app, host, None, text)
    }

    /// Somebody writes to the owner, or to everybody.
    fn hear_from(
        app: &mut Mesh,
        host: &mut TestHost,
        person: Option<u8>,
        text: &str,
    ) -> EventResult {
        let message = Message {
            to: match person {
                Some(_) => Addressee::Owner,
                None => Addressee::Channel(Channel::public().id()),
            },
            // Equal messages are not new.
            time: host.mesh.packets(),
            sender: String::new(),
            key: person.map(|number| [number; 32]),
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

    /// What the system does after a callback.
    fn apply_read(host: &mut TestHost) {
        if let Some(chat) = host.requests.read.take() {
            host.mesh.mark_read(chat);
        }
    }

    #[test]
    fn a_message_is_announced_unless_it_is_visible() {
        let (mut app, mut host) = (Mesh::default(), TestHost::default());
        assert_eq!(hear(&mut app, &mut host, "one"), EventResult::Handled);
        host.press_all(&mut app, [Action::Confirm]);
        assert_eq!(hear(&mut app, &mut host, "two"), EventResult::Handled);
        let other = hear_from(&mut app, &mut host, Some(1), "three");
        assert_eq!(other, EventResult::Ignored, "another chat");
        host.press_all(&mut app, [Action::Back, Action::Right]);
        assert_eq!(app.page, Page::Channels);
        assert_eq!(hear(&mut app, &mut host, "four"), EventResult::Ignored);
    }

    #[test]
    fn the_selected_chat_stays_selected() {
        let (mut app, mut host) = (Mesh::default(), TestHost::default());
        for person in [1, 2, 3] {
            let _ = hear_from(&mut app, &mut host, Some(person), "hi");
        }
        assert_eq!(app.chats.selected(), 0, "the newest stays selected");
        host.press_all(&mut app, [Action::Down]);
        let _ = hear(&mut app, &mut host, "new");
        assert_eq!(app.chats.selected(), 2);
        host.press_all(&mut app, [Action::Confirm]);
        let with = Recipient::Contact([2; 32]);
        assert_eq!(app.open, Some(Open::Chat { with, scroll: 0 }));
    }

    #[test]
    fn a_chat_is_read_when_it_is_seen() {
        let (mut app, mut host) = (Mesh::default(), TestHost::default());
        for _ in 0..6 {
            let _ = hear(&mut app, &mut host, "text");
        }
        assert_eq!(host.mesh.unread(public()), 6);
        host.press_all(&mut app, [Action::Confirm]);
        apply_read(&mut host);
        assert_eq!(host.mesh.unread(public()), 0);

        // While scrolled up, the lines stay and the new message is not seen.
        host.press_all(&mut app, [Action::Up]);
        assert_eq!(hear(&mut app, &mut host, "new"), EventResult::Ignored);
        apply_read(&mut host);
        assert_eq!(host.mesh.unread(public()), 1);
        let scroll = |app: &Mesh| match app.open {
            Some(Open::Chat { scroll, .. }) => scroll,
            _ => panic!("{:?}", app.open),
        };
        assert_eq!(scroll(&app), 3);
        (0..30).for_each(|_| host.press_all(&mut app, [Action::Up]));
        assert_eq!(scroll(&app), 14 - EDITOR_ROWS);
        (0..30).for_each(|_| host.press_all(&mut app, [Action::Down]));
        apply_read(&mut host);
        assert_eq!((scroll(&app), host.mesh.unread(public())), (0, 0));
    }

    #[test]
    fn back_closes_a_chat_before_the_application() {
        let (mut app, mut host) = (Mesh::default(), TestHost::default());
        assert_eq!(host.press(&mut app, Action::Confirm), EventResult::Handled);
        assert_eq!(app.open, None, "there is nothing to open");
        let _ = hear(&mut app, &mut host, "one");
        // The chat, and then a draft.
        host.press_all(&mut app, [Action::Confirm, Action::Confirm]);
        assert_eq!(app.draft_to, Some(public()));
        for open in [true, false] {
            assert_eq!(host.press(&mut app, Action::Back), EventResult::Handled);
            assert_eq!(app.open.is_some(), open);
        }
        assert_eq!(host.press(&mut app, Action::Back), EventResult::Ignored);
    }

    #[test]
    fn a_draft_is_kept_until_somebody_else_is_written_to() {
        let (mut app, mut host) = (Mesh::default(), TestHost::default());
        let _ = hear(&mut app, &mut host, "one");
        host.press_all(&mut app, [Action::Confirm, Action::Confirm]);
        assert!(app.takes_text());
        host.type_text(&mut app, "hello");
        host.press_all(&mut app, [Action::Back, Action::Back]);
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
    fn the_first_start_asks_for_region_and_name() {
        let (mut app, mut host) = (Mesh::default(), TestHost::default());
        host.with_context(|ctx| app.on_start(ctx)).unwrap();
        assert_eq!(app.open, Some(Open::Regions));
        host.press_all(&mut app, [Action::Down, Action::Confirm]);
        let region = host.requests.region.take().unwrap();
        assert_eq!(region, &Region::all()[1]);
        host.mesh.set_region(region);
        assert_eq!(app.open, Some(Open::Name));
        host.press_all(&mut app, [Action::Confirm]);
        assert_eq!(app.open, Some(Open::Name), "a name is needed");
        host.type_text(&mut app, "Alex");
        host.status.radio = Some(region.radio);
        host.press_all(&mut app, [Action::Confirm]);
        assert_eq!(host.requests.owner.take().as_deref(), Some("Alex"));
        assert_eq!(app.open, Some(Open::Announce(Reach::Everybody)));

        // Everything is known the next time.
        host.mesh.set_owner("Alex".try_into().unwrap());
        host.with_context(|ctx| app.on_start(ctx)).unwrap();
        assert_eq!(app.open, None);
    }

    #[test]
    fn a_question_disappears_when_the_answer_arrives() {
        let (mut app, mut host) = (Mesh::default(), TestHost::default());
        host.with_context(|ctx| app.on_start(ctx)).unwrap();
        assert_eq!(app.open, Some(Open::Regions));
        host.mesh.set_region(Region::europe());
        host.mesh.set_owner("Alex".try_into().unwrap());
        let _ = host.with_context(|ctx| app.on_event(Event::Timer(CHECK), ctx));
        assert_eq!(app.open, None);
        // Opened by hand, it stays.
        host.press_all(&mut app, [Action::Right; 4]);
        host.press_all(&mut app, [Action::Down, Action::Confirm]);
        let _ = host.with_context(|ctx| app.on_event(Event::Timer(REFRESH), ctx));
        assert_eq!(app.open, Some(Open::Name));
        assert_eq!(app.owner_name.text(), "Alex");
    }

    #[test]
    fn nothing_is_sent_where_the_rules_are_unknown() {
        let (mut app, mut host) = (Mesh::default(), TestHost::default());
        let region = Region::all().iter().find(|r| r.limits.is_none()).unwrap();
        host.mesh.set_region(region);
        host.mesh.set_owner("Alex".try_into().unwrap());
        host.status.radio = Some(region.radio);
        app.write_to(public());
        host.type_text(&mut app, "hi");
        host.press_all(&mut app, [Action::Confirm]);
        assert_eq!(host.notification(), Some("It only listens in this region"));
        assert!(host.requests.message.is_none());
    }

    #[test]
    fn values_are_formatted_exactly() {
        assert_eq!(signal(SIGNAL), "-112 dBm, SNR -4.5 dB");
        assert_eq!(degrees(59_750_000), "59.75000");
        assert_eq!(degrees(-56_789), "-0.05678");
        assert_eq!(frequency(869_618_000), "869.618 MHz");
        let tuned = [0, 5].map(|i| tuning(&Region::all()[i].radio));
        assert_eq!(tuned[0], "869.618 MHz, 62.5 kHz, SF8");
        assert_eq!(tuned[1], "915.800 MHz, 250 kHz, SF10");
        let at = |minutes: u64| age(Timestamp::from_millis(minutes * 60_000), Timestamp::BOOT);
        assert_eq!(
            [at(0), at(59), at(60), at(1440)],
            ["now", "59m", "1h", "1d"]
        );
    }
}
