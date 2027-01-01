//! Shows the messages and nodes of a MeshCore network. It only listens.
#![cfg_attr(not(test), no_std)]

use core::fmt::{self, Write};

use astra_sdk::{
    Action, AppContext, AppError, AppId, AppMetadata, Application, Duration, Event, EventResult,
    Icon, SystemView, TimerId, Timestamp, Ui,
    embedded_graphics::{prelude::*, primitives::Rectangle},
    heapless::String,
    mesh::{Addressee, HeardMessage, HeardNode, NodeKind, Signal},
    text::wrap,
    widgets::{self, ActionHint, CONTENT_HEIGHT, ListState, TEXT_LINE_HEIGHT},
};

const TAB_WIDTH: i32 = 80;
const TABS_HEIGHT: u32 = 20;
const LIST_HEIGHT: u32 = CONTENT_HEIGHT - TABS_HEIGHT;
const MESSAGE_HEIGHT: u32 = 22;
const VISIBLE_MESSAGES: usize = widgets::visible_rows(LIST_HEIGHT, MESSAGE_HEIGHT);
const ROW_HEIGHT: u32 = 12;
const VISIBLE_NODES: usize = widgets::visible_rows(LIST_HEIGHT, ROW_HEIGHT);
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
    Nodes,
    Radio,
}

impl Page {
    const ALL: [(Self, &'static str); 3] = [
        (Self::Messages, "Messages"),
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
}

/// The mesh application.
#[derive(Debug, Default)]
pub struct Mesh {
    page: Page,
    messages: ListState,
    nodes: ListState,
    open: Option<Open>,
}

impl Mesh {
    fn start_refresh(ctx: &mut AppContext<'_>) -> Result<(), AppError> {
        ctx.set_interval(REFRESH, Duration::from_secs(10))
            .map_err(|_| AppError("no free timer"))
    }

    fn on_input(&mut self, action: Action, view: &SystemView<'_>) -> EventResult {
        if self.open.is_some() {
            if !matches!(action, Action::Back | Action::Confirm) {
                return EventResult::Ignored;
            }
            self.open = None;
            return EventResult::Handled;
        }
        let (messages, nodes) = (view.mesh.messages(), view.mesh.nodes());
        match (self.page, action) {
            (Page::Nodes, Action::Left) => self.page = Page::Messages,
            (Page::Radio, Action::Left) | (Page::Messages, Action::Right) => {
                self.page = Page::Nodes;
            }
            (Page::Nodes, Action::Right) => self.page = Page::Radio,
            (Page::Messages, Action::Confirm) => {
                let selected = messages.get(self.messages.selected());
                self.open = selected.map(|m| Open::Message(m.id));
            }
            (Page::Nodes, Action::Confirm) => {
                let selected = nodes.get(self.nodes.selected());
                self.open = selected.map(|n| Open::Node(n.advert.key));
            }
            (Page::Messages, action)
                if self
                    .messages
                    .navigate(action, messages.len(), VISIBLE_MESSAGES) => {}
            (Page::Nodes, action) if self.nodes.navigate(action, nodes.len(), VISIBLE_NODES) => {}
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
    below(area, 18)
}

fn below(area: Rectangle, height: u32) -> Rectangle {
    let size = Size::new(area.size.width, area.size.height.saturating_sub(height));
    Rectangle::new(area.top_left + Point::new(0, height as i32), size)
}

fn render_message(ui: &mut Ui<'_>, heard: &HeardMessage, now: Timestamp) {
    let message = &heard.message;
    let area = heading(ui, or_unnamed(&message.sender), &age(now, heard.heard));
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
    let details = text(format_args!(
        "{}, {}, {}",
        match message.to {
            Addressee::Everybody => "Public",
            Addressee::Owner => "To you",
        },
        path(heard.hops),
        signal(heard.signal)
    ));
    let bottom = area.top_left + Point::new(8, area.size.height as i32 - 10);
    ui.text(bottom, &details, fonts.small, colors.text_dim);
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
            let heard = &messages[i];
            let origin = row.top_left + Point::new(8, 1);
            let sender = or_unnamed(&heard.message.sender);
            ui.text_ellipsis(origin, sender, 142, fonts.body, colors.accent);
            let right = row.top_left + Point::new(row.size.width as i32 - 8, 1);
            let age = age(view.now, heard.heard);
            ui.text_right(right, &age, fonts.body, colors.text_dim);
            if heard.message.to == Addressee::Owner {
                let to_you = right - Point::new(30, 0);
                ui.text_right(to_you, "to you", fonts.body, colors.warning);
            }
            let (origin, width) = (origin + Point::new(0, 10), row.size.width - 16);
            ui.text_ellipsis(origin, &heard.message.text, width, fonts.body, colors.text);
        });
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
    let mode = if view.platform.simulated {
        "simulated, receive only"
    } else {
        "receive only"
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
    let fields: [(&str, &str); 6] = [
        ("Mode", mode),
        ("Tuned to", &tuned),
        ("You", owner),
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
            description: "Listen to MeshCore",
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
            Event::Input(input) => self.on_input(input.action, ctx.view()),
            Event::MeshMessage => self.on_message(ctx.view()),
            Event::Timer(REFRESH) => EventResult::Handled,
            _ => EventResult::Ignored,
        }
    }

    fn actions(&self) -> &[ActionHint] {
        const PAGE: ActionHint = ActionHint::new("LEFT/RIGHT", "Page");
        const CLOSE: ActionHint = ActionHint::new("ESC", "Close");
        match (self.open, self.page) {
            (Some(_), _) => const { &[ActionHint::new("ESC", "Back")] },
            (None, Page::Radio) => const { &[PAGE, CLOSE] },
            (None, _) => const { &[ActionHint::new("ENTER", "Open"), PAGE, CLOSE] },
        }
    }

    fn render(&self, ui: &mut Ui<'_>, view: &SystemView<'_>) {
        let gone = "This is no longer in memory";
        match self.open {
            Some(Open::Message(id)) => {
                return match view.mesh.messages().iter().find(|m| m.id == id) {
                    Some(message) => render_message(ui, message, view.now),
                    None => nothing(ui, gone, view),
                };
            }
            Some(Open::Node(key)) => {
                return match view.mesh.nodes().iter().find(|n| n.advert.key == key) {
                    Some(node) => render_node(ui, node, view.now),
                    None => nothing(ui, gone, view),
                };
            }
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
            Page::Nodes => self.render_nodes(&mut ui, view),
            Page::Radio => render_radio(&mut ui, view),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use astra_sdk::{
        mesh::{Content, Message, Received},
        testing::TestHost,
    };

    const SIGNAL: Signal = Signal {
        rssi: -112,
        snr_quarters: -18,
    };

    fn hear(app: &mut Mesh, host: &mut TestHost, text: &str) -> EventResult {
        let message = Message {
            to: Addressee::Everybody,
            time: 0,
            sender: String::new(),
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
        host.press_all(&mut app, [Action::Back, Action::Right]);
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
