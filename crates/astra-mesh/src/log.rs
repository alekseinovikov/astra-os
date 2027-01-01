use astra_hal::time::Timestamp;
use heapless::{String, Vec};

use crate::{
    ANNOUNCEMENT, Addressee, Advert, Channels, Contact, Content, Delivery, NodeKind, Received,
    Recipient, Region, Signal,
};

/// Nodes remembered. Beyond that, a new one replaces the one not heard for longest.
pub const MAX_NODES: usize = 32;
/// Messages remembered. Beyond that, a new one replaces the oldest of the longest chat.
pub const MAX_MESSAGES: usize = 64;
/// Messages remembered of one chat. Beyond that, a new one replaces the oldest.
pub const MAX_CHAT: usize = 30;
/// People listed to write to. Beyond that, new ones are left out.
pub const MAX_LISTED_CONTACTS: usize = 64;

/// A node and when it last announced itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeardNode {
    /// What the node says about itself.
    pub advert: Advert,
    /// When it was heard.
    pub heard: Timestamp,
    /// How well it was received. This is the last node on the way here, which is
    /// the node itself only without hops.
    pub signal: Signal,
    /// How many nodes passed the packet on, if known.
    pub hops: Option<u8>,
}

/// Where a message came from, or where it went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Way {
    /// Somebody else sent it.
    Received {
        /// Name of the sender, possibly empty. In a channel anybody can claim any.
        sender: String<32>,
        /// Public key of the sender. Unknown in a channel.
        key: Option<[u8; 32]>,
        /// Who it is for.
        to: Addressee,
        /// How well it was received.
        signal: Signal,
        /// How many nodes passed the packet on, if known.
        hops: Option<u8>,
    },
    /// The owner sent it.
    Sent {
        /// Who it is for.
        to: Recipient,
        /// Name of the recipient.
        name: String<32>,
        /// How far it got.
        delivery: Delivery,
    },
}

/// A message that was received or sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoggedMessage {
    /// Counts all messages, so it stays the same while messages move down the list.
    pub id: u32,
    /// When it was received or written. Unknown if that was before the start, because
    /// the device has no clock.
    pub at: Option<Timestamp>,
    /// Unix time according to the sender, or 0 if the owner wrote it.
    pub time: u32,
    /// The text.
    pub text: String<172>,
    /// Where it came from or went.
    pub way: Way,
    /// The owner has not seen it yet.
    pub unread: bool,
}

impl LoggedMessage {
    /// The chat it belongs to: the channel, or the person at the other end. This is
    /// also whom to write to when answering.
    pub fn chat(&self) -> Recipient {
        match self.way {
            Way::Received {
                to: Addressee::Channel(id),
                ..
            } => Recipient::Channel(id),
            Way::Received { key: Some(key), .. } => Recipient::Contact(key),
            // The decoder always knows who wrote to the owner.
            Way::Received { .. } => Recipient::Contact([0; 32]),
            Way::Sent { to, .. } => to,
        }
    }
}

/// Everything heard and sent since the start.
#[derive(Clone, Debug, Default)]
pub struct MeshLog {
    nodes: Vec<HeardNode, MAX_NODES>,
    messages: Vec<LoggedMessage, MAX_MESSAGES>,
    contacts: Vec<Contact, MAX_LISTED_CONTACTS>,
    /// Channels to write to.
    pub channels: Channels,
    next_id: u32,
    /// Where each message is stored, in the order of `messages`.
    places: Vec<u8, MAX_MESSAGES>,
    /// A bit for every place whose message has changed since it was stored.
    unsaved: u64,
    packets: u32,
    invalid: u32,
    latest: Option<(Timestamp, Signal)>,
    owner: Option<String<32>>,
    region: Option<&'static Region>,
    /// When the owner asked to be announced, and what became of it.
    announced: Option<(Timestamp, Delivery)>,
}

impl MeshLog {
    /// Nodes in the order in which they were first heard.
    pub fn nodes(&self) -> &[HeardNode] {
        &self.nodes
    }

    /// Messages, the newest first.
    pub fn messages(&self) -> &[LoggedMessage] {
        &self.messages
    }

    /// The latest message of every chat, the newest first.
    pub fn chats(&self) -> impl Iterator<Item = &LoggedMessage> {
        let messages = self.messages.iter().enumerate();
        messages
            .filter(|(i, m)| self.messages[..*i].iter().all(|n| n.chat() != m.chat()))
            .map(|(_, m)| m)
    }

    /// Messages of one chat, the newest first.
    pub fn chat(&self, with: Recipient) -> impl DoubleEndedIterator<Item = &LoggedMessage> {
        self.messages.iter().filter(move |m| m.chat() == with)
    }

    /// How many messages of a chat the owner has not seen.
    pub fn unread(&self, chat: Recipient) -> usize {
        self.chat(chat).filter(|m| m.unread).count()
    }

    /// Notes that the owner has seen a chat.
    pub fn mark_read(&mut self, chat: Recipient) {
        for (message, place) in self.messages.iter_mut().zip(&self.places) {
            if message.unread && message.chat() == chat {
                message.unread = false;
                self.unsaved |= 1 << place;
            }
        }
    }

    /// Packets of any kind, including repeated and invalid ones.
    pub fn packets(&self) -> u32 {
        self.packets
    }

    /// Packets that were damaged, forged, or not from MeshCore.
    pub fn invalid(&self) -> u32 {
        self.invalid
    }

    /// When and how well the latest packet was received.
    pub fn latest(&self) -> Option<(Timestamp, Signal)> {
        self.latest
    }

    /// Name of the owner, if messages to the owner can be read. It may be empty.
    pub fn owner(&self) -> Option<&str> {
        self.owner.as_deref()
    }

    /// Tells that messages to the owner can be read, and the owner's name.
    pub fn set_owner(&mut self, name: String<32>) {
        self.owner = Some(name);
    }

    /// Adds a packet. Returns whether there is a new message.
    pub fn record(&mut self, received: Received, now: Timestamp) -> bool {
        let Received {
            signal,
            hops,
            content,
        } = received;
        self.packets = self.packets.saturating_add(1);
        self.latest = Some((now, signal));
        match content {
            Content::Node(advert) => {
                self.add_contact(Contact {
                    key: advert.key,
                    name: advert.name.clone(),
                    kind: advert.kind,
                });
                self.record_node(HeardNode {
                    advert,
                    heard: now,
                    signal,
                    hops,
                });
            }
            Content::Message(message) => {
                let way = Way::Received {
                    sender: message.sender,
                    key: message.key,
                    to: message.to,
                    signal,
                    hops,
                };
                // After a restart, old packets seem to be new.
                if self.is_known(&message.text, message.time, &way) {
                    return false;
                }
                self.add_message(message.text, message.time, way, now);
                return true;
            }
            Content::Invalid => self.invalid = self.invalid.saturating_add(1),
            Content::Confirmed(_) | Content::Repeated | Content::Other(_) => {}
        }
        false
    }

    fn add_message(&mut self, text: String<172>, time: u32, way: Way, at: Timestamp) -> u32 {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        let message = LoggedMessage {
            id,
            at: Some(at),
            time,
            text,
            unread: matches!(way, Way::Received { .. }),
            way,
        };
        self.make_room(message.chat());
        let free = (0..MAX_MESSAGES as u8).find(|place| !self.places.contains(place));
        let place = free.unwrap_or_default();
        // There is room now.
        let _ = self.messages.insert(0, message);
        let _ = self.places.insert(0, place);
        self.unsaved |= 1 << place;
        id
    }

    fn is_known(&self, text: &str, time: u32, way: &Way) -> bool {
        self.messages.iter().any(|m| {
            let same_sender = match (&m.way, way) {
                (
                    Way::Received {
                        sender: a,
                        key: key_a,
                        to: to_a,
                        ..
                    },
                    Way::Received {
                        sender: b,
                        key: key_b,
                        to: to_b,
                        ..
                    },
                ) => (a, key_a, to_a) == (b, key_b, to_b),
                _ => false,
            };
            same_sender && m.time == time && m.text == text
        })
    }

    /// Forgets the oldest message of this chat if it is long, or else of the longest
    /// chat if there are too many messages. A busy channel therefore does not push out
    /// what a person wrote.
    fn make_room(&mut self, chat: Recipient) {
        let messages = self.messages.iter().enumerate();
        let oldest = if self.chat(chat).count() >= MAX_CHAT {
            messages.rev().find(|(_, m)| m.chat() == chat)
        } else if self.messages.is_full() {
            // Of several equal ones, this finds the last, which is the oldest.
            messages.max_by_key(|(_, m)| self.chat(m.chat()).count())
        } else {
            None
        };
        if let Some((index, _)) = oldest {
            self.messages.remove(index);
            let place = self.places.remove(index);
            self.unsaved &= !(1 << place);
        }
    }

    /// A message that has changed since it was stored, and its place, which is below
    /// [`MAX_MESSAGES`]. It replaces what was stored there.
    pub fn unsaved(&self) -> Option<(u8, &LoggedMessage)> {
        let mut all = self.places.iter().copied().zip(&self.messages);
        all.find(|(place, _)| self.unsaved & 1 << place != 0)
    }

    /// Notes that the message in this place was stored.
    pub fn set_saved(&mut self, place: u8) {
        self.unsaved &= !(1 << place);
    }

    /// Adds a stored message. Ignores it if the place is in use or does not exist.
    ///
    /// What the owner sent is not waited for any longer. If nobody had confirmed it,
    /// that stays so.
    pub fn restore(&mut self, place: u8, mut message: LoggedMessage) {
        if usize::from(place) >= MAX_MESSAGES || self.places.contains(&place) {
            return;
        }
        if let Way::Sent { to, delivery, .. } = &mut message.way {
            let open = match delivery {
                Delivery::Waiting => true,
                Delivery::Sent => matches!(to, Recipient::Contact(_)),
                _ => false,
            };
            if open {
                *delivery = Delivery::Failed;
            }
        }
        message.at = None;
        self.next_id = self.next_id.max(message.id.wrapping_add(1));
        let older = self.messages.iter().position(|m| m.id < message.id);
        let index = older.unwrap_or(self.messages.len());
        // There are as many places as messages.
        let _ = self.messages.insert(index, message);
        let _ = self.places.insert(index, place);
    }

    /// Adds a message of the owner, which waits to be sent. Returns its identifier.
    pub fn record_sent(&mut self, to: Recipient, text: &str, now: Timestamp) -> u32 {
        let name = match to {
            Recipient::Channel(id) => self.channels.get(id).map_or("", |c| c.name()),
            Recipient::Contact(key) => self
                .contacts
                .iter()
                .find(|c| c.key == key)
                .map_or("", |c| c.name.as_str()),
        };
        let way = Way::Sent {
            to,
            name: name.chars().collect(),
            delivery: Delivery::Waiting,
        };
        self.add_message(text.chars().collect(), 0, way, now)
    }

    /// Where the device is used. `None` until the user has chosen.
    pub fn region(&self) -> Option<&'static Region> {
        self.region
    }

    /// Changes the region.
    pub fn set_region(&mut self, region: &'static Region) {
        self.region = Some(region);
    }

    /// When the owner asked to be announced the last time since the start, and what
    /// became of it.
    pub fn announced(&self) -> Option<(Timestamp, Delivery)> {
        self.announced
    }

    /// Notes that an announcement waits to be sent.
    pub fn record_announcement(&mut self, now: Timestamp) {
        self.announced = Some((now, Delivery::Waiting));
    }

    /// Changes how far a message or the [`ANNOUNCEMENT`] got. Does nothing if the
    /// message is not kept any longer.
    pub fn set_delivery(&mut self, id: u32, new: Delivery) {
        if id == ANNOUNCEMENT {
            if let Some((_, delivery)) = &mut self.announced {
                *delivery = new;
            }
            return;
        }
        let mut all = self.messages.iter_mut().zip(&self.places);
        if let Some((message, place)) = all.find(|(m, _)| m.id == id)
            && let Way::Sent { delivery, .. } = &mut message.way
        {
            *delivery = new;
            self.unsaved |= 1 << place;
        }
    }

    /// People to write to. New ones are added at the end, and nobody is removed.
    pub fn contacts(&self) -> &[Contact] {
        &self.contacts
    }

    /// Adds somebody to write to, or changes the name. Leaves out nodes that are not
    /// a person.
    pub fn add_contact(&mut self, contact: Contact) {
        if contact.kind != NodeKind::Chat {
            return;
        }
        match self.contacts.iter_mut().find(|c| c.key == contact.key) {
            Some(known) => *known = contact,
            None => {
                let _ = self.contacts.push(contact);
            }
        }
    }

    fn record_node(&mut self, node: HeardNode) {
        if let Some(known) = self
            .nodes
            .iter_mut()
            .find(|n| n.advert.key == node.advert.key)
        {
            // Somebody may play back an old packet, which has a valid signature.
            if node.advert.time >= known.advert.time {
                *known = node;
            }
        } else if let Err(node) = self.nodes.push(node)
            && let Some(oldest) = self.nodes.iter_mut().min_by_key(|n| n.heard)
        {
            *oldest = node;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Message;

    fn hear(log: &mut MeshLog, content: Content, ms: u64) -> bool {
        let signal = Signal {
            rssi: -100,
            snr_quarters: 0,
        };
        let hops = Some(1);
        let mut content = content;
        if let Content::Message(message) = &mut content {
            // Equal ones are not new.
            message.time = log.packets();
        }
        let received = Received {
            signal,
            hops,
            content,
        };
        log.record(received, Timestamp::from_millis(ms))
    }

    fn node(key: u8, time: u32, name: &str) -> Content {
        Content::Node(Advert {
            key: [key; 32],
            time,
            kind: NodeKind::Chat,
            position: None,
            name: name.try_into().unwrap(),
        })
    }

    fn message(text: &str) -> Content {
        Content::Message(Message {
            to: Addressee::Channel(crate::Channel::public().id()),
            time: 0,
            key: None,
            sender: "me".try_into().unwrap(),
            text: text.try_into().unwrap(),
        })
    }

    fn names(log: &MeshLog) -> Vec<&str, MAX_NODES> {
        log.nodes().iter().map(|n| n.advert.name.as_str()).collect()
    }

    #[test]
    fn a_node_is_listed_once_with_its_latest_name() {
        let mut log = MeshLog::default();
        hear(&mut log, node(1, 10, "old"), 0);
        hear(&mut log, node(2, 10, "other"), 1);
        hear(&mut log, node(1, 11, "new"), 2);
        assert_eq!(names(&log), ["new", "other"]);
        hear(&mut log, node(1, 5, "played back"), 3);
        assert_eq!(names(&log), ["new", "other"]);
        assert_eq!(log.nodes()[0].heard, Timestamp::from_millis(2));
    }

    #[test]
    fn a_new_node_replaces_the_one_not_heard_for_longest() {
        let mut log = MeshLog::default();
        for key in 0..MAX_NODES as u8 {
            hear(&mut log, node(key, 1, "x"), u64::from(key));
        }
        hear(&mut log, node(0, 2, "again"), 100);
        hear(&mut log, node(200, 1, "new"), 101);
        assert_eq!(names(&log)[..3], ["again", "new", "x"]);
        assert_eq!(log.nodes().len(), MAX_NODES);
    }

    #[test]
    fn the_newest_messages_of_a_chat_are_kept() {
        let mut log = MeshLog::default();
        for i in 0..MAX_CHAT as u64 + 2 {
            assert!(hear(&mut log, message("x"), i));
        }
        let ids = log.messages().iter().map(|m| m.id);
        assert!(ids.eq((2..MAX_CHAT as u32 + 2).rev()));
    }

    #[test]
    fn stored_messages_come_back_in_order() {
        let mut log = MeshLog::default();
        hear(&mut log, node(1, 1, "Mari"), 0);
        for i in 0..MAX_CHAT as u64 + 5 {
            hear(&mut log, message("x"), i);
            hear(&mut log, direct((i % 4) as u8, "y"), i);
        }
        let to = Recipient::Contact([1; 32]);
        log.record_sent(to, "hello", Timestamp::BOOT);
        log.mark_read(to);
        let mut stored = std::collections::BTreeMap::new();
        while let Some((place, message)) = log.unsaved() {
            assert!(stored.insert(place, message.clone()).is_none());
            log.set_saved(place);
        }
        assert_eq!(stored.len(), log.messages().len());
        let latest = log.messages()[0].id;
        log.set_delivery(latest, Delivery::Sent);
        let (place, message) = log.unsaved().unwrap();
        stored.insert(place, message.clone());

        let mut again = MeshLog::default();
        for (place, message) in &stored {
            again.restore(*place, message.clone());
        }
        assert_eq!(again.unsaved(), None);
        let what = |log: &MeshLog| -> std::vec::Vec<_> {
            let messages = log.messages().iter();
            messages.map(|m| (m.id, m.text.clone(), m.unread)).collect()
        };
        assert_eq!(what(&again), what(&log));
        assert_eq!(again.messages()[0].at, None);
        let Way::Sent { delivery, .. } = again.messages()[0].way else {
            panic!()
        };
        assert_eq!(delivery, Delivery::Failed, "nobody waits for it now");
        assert_eq!(again.record_sent(to, "new", Timestamp::BOOT), latest + 1);

        // The same packet again, as after a restart.
        let old = log.messages().iter().find(|m| m.text == "y").unwrap();
        let Way::Received { key, .. } = old.way else {
            panic!()
        };
        let packet = Received {
            signal: Signal {
                rssi: 0,
                snr_quarters: 0,
            },
            hops: None,
            content: match direct(key.unwrap()[0], "y") {
                Content::Message(message) => Content::Message(Message {
                    time: old.time,
                    ..message
                }),
                other => other,
            },
        };
        assert!(!again.record(packet, Timestamp::BOOT));
    }

    fn direct(key: u8, text: &str) -> Content {
        let Content::Message(message) = message(text) else {
            unreachable!()
        };
        Content::Message(Message {
            to: Addressee::Owner,
            key: Some([key; 32]),
            ..message
        })
    }

    #[test]
    fn messages_are_grouped_into_chats() {
        let mut log = MeshLog::default();
        let public = Recipient::Channel(crate::Channel::public().id());
        let person = Recipient::Contact([1; 32]);
        hear(&mut log, direct(1, "one"), 0);
        hear(&mut log, message("two"), 1);
        hear(&mut log, direct(1, "three"), 2);
        let latest = log.chats().map(|m| (m.chat(), &*m.text));
        assert!(latest.eq([(person, "three"), (public, "two")]));
        assert_eq!((log.unread(person), log.unread(public)), (2, 1));
        log.mark_read(person);
        assert_eq!((log.unread(person), log.unread(public)), (0, 1));
        log.record_sent(public, "four", Timestamp::BOOT);
        assert_eq!(log.chats().next().unwrap().text, "four");
        assert_eq!(log.unread(public), 1, "one's own is not news");
        assert!(log.chat(public).map(|m| &*m.text).eq(["four", "two"]));
    }

    #[test]
    fn a_busy_channel_does_not_push_out_a_person() {
        let mut log = MeshLog::default();
        hear(&mut log, direct(1, "hello"), 0);
        for i in 0..2 * MAX_MESSAGES {
            hear(&mut log, message("noise"), 1);
            hear(&mut log, direct(2 + (i % 2) as u8, "noise"), 1);
        }
        assert_eq!(log.messages().len(), MAX_MESSAGES);
        assert_eq!(log.chat(Recipient::Contact([1; 32])).count(), 1);
    }

    #[test]
    fn the_delivery_of_a_sent_message_is_kept() {
        let mut log = MeshLog::default();
        hear(&mut log, node(1, 1, "Mari"), 0);
        let to = Recipient::Contact([1; 32]);
        let id = log.record_sent(to, "hello", Timestamp::BOOT);
        hear(&mut log, message("other"), 1);
        log.set_delivery(id, Delivery::Delivered);
        log.set_delivery(99, Delivery::Failed);
        let expected = Way::Sent {
            to,
            name: "Mari".try_into().unwrap(),
            delivery: Delivery::Delivered,
        };
        assert_eq!(log.messages()[1].way, expected);
    }

    #[test]
    fn counts_everything_that_was_heard() {
        let mut log = MeshLog::default();
        assert_eq!(log.latest(), None);
        assert!(!hear(&mut log, Content::Repeated, 1));
        assert!(!hear(&mut log, Content::Invalid, 2));
        assert_eq!((log.packets(), log.invalid()), (2, 1));
        assert_eq!(log.latest().unwrap().0, Timestamp::from_millis(2));
    }

    #[test]
    fn the_log_stays_small() {
        // It is resident in SRAM and is moved while the system starts.
        assert!(
            size_of::<MeshLog>() <= 32 * 1024,
            "{}",
            size_of::<MeshLog>()
        );
    }
}
