use astra_hal::time::Timestamp;
use heapless::{String, Vec};

use crate::{
    Addressee, Advert, Channels, Contact, Content, Delivery, NodeKind, Received, Recipient, Signal,
};

/// Nodes remembered. Beyond that, a new one replaces the one not heard for longest.
pub const MAX_NODES: usize = 32;
/// Messages remembered. Beyond that, a new one replaces the oldest.
pub const MAX_MESSAGES: usize = 20;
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
    /// Counts all messages since the start, so it stays the same while messages
    /// move down the list.
    pub id: u32,
    /// When it was received or written.
    pub at: Timestamp,
    /// The text.
    pub text: String<172>,
    /// Where it came from or went.
    pub way: Way,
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
    packets: u32,
    invalid: u32,
    latest: Option<(Timestamp, Signal)>,
    owner: Option<String<32>>,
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
                self.add_message(message.text, way, now);
                return true;
            }
            Content::Invalid => self.invalid = self.invalid.saturating_add(1),
            Content::Confirmed(_) | Content::Repeated | Content::Other(_) => {}
        }
        false
    }

    fn add_message(&mut self, text: String<172>, way: Way, at: Timestamp) -> u32 {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        if self.messages.is_full() {
            self.messages.pop();
        }
        // There is room now.
        let _ = self.messages.insert(0, LoggedMessage { id, at, text, way });
        id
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
        self.add_message(text.chars().collect(), way, now)
    }

    /// Changes how far a message got. Does nothing if it is not kept any longer.
    pub fn set_delivery(&mut self, id: u32, new: Delivery) {
        if let Some(message) = self.messages.iter_mut().find(|m| m.id == id)
            && let Way::Sent { delivery, .. } = &mut message.way
        {
            *delivery = new;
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
    fn the_newest_messages_are_kept() {
        let mut log = MeshLog::default();
        for i in 0..MAX_MESSAGES as u64 + 2 {
            assert!(hear(
                &mut log,
                message(if i % 2 == 0 { "even" } else { "odd" }),
                i
            ));
        }
        assert_eq!(log.messages().len(), MAX_MESSAGES);
        assert_eq!(log.messages()[0].id, MAX_MESSAGES as u32 + 1);
        assert_eq!(log.messages()[0].text, "odd");
        assert_eq!(log.messages()[MAX_MESSAGES - 1].id, 2);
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
            size_of::<MeshLog>() <= 17 * 1024,
            "{}",
            size_of::<MeshLog>()
        );
    }
}
