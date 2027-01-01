use astra_hal::time::Timestamp;
use heapless::{String, Vec};

use crate::{Advert, Content, Message, Received, Signal};

/// Nodes remembered. Beyond that, a new one replaces the one not heard for longest.
pub const MAX_NODES: usize = 32;
/// Messages remembered. Beyond that, a new one replaces the oldest.
pub const MAX_MESSAGES: usize = 20;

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

/// A message and how it got here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeardMessage {
    /// Counts all messages since the start, so it stays the same while messages
    /// move down the list.
    pub id: u32,
    /// The message.
    pub message: Message,
    /// When it was heard.
    pub heard: Timestamp,
    /// How well it was received.
    pub signal: Signal,
    /// How many nodes passed the packet on, if known.
    pub hops: Option<u8>,
}

/// Everything heard since the start.
#[derive(Clone, Debug, Default)]
pub struct MeshLog {
    nodes: Vec<HeardNode, MAX_NODES>,
    messages: Vec<HeardMessage, MAX_MESSAGES>,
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
    pub fn messages(&self) -> &[HeardMessage] {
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
            Content::Node(advert) => self.record_node(HeardNode {
                advert,
                heard: now,
                signal,
                hops,
            }),
            Content::Message(message) => {
                let message = HeardMessage {
                    id: self.next_id,
                    message,
                    heard: now,
                    signal,
                    hops,
                };
                self.next_id = self.next_id.wrapping_add(1);
                if self.messages.is_full() {
                    self.messages.pop();
                }
                return self.messages.insert(0, message).is_ok();
            }
            Content::Invalid => self.invalid = self.invalid.saturating_add(1),
            Content::Repeated | Content::Other(_) => {}
        }
        false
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
    use crate::{Addressee, NodeKind};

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
            to: Addressee::Everybody,
            time: 0,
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
        assert_eq!(log.messages()[0].message.text, "odd");
        assert_eq!(log.messages()[MAX_MESSAGES - 1].id, 2);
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
        assert!(size_of::<MeshLog>() <= 9 * 1024, "{}", size_of::<MeshLog>());
    }
}
