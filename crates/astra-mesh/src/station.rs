use core::time::Duration;

use astra_hal::{system::Radio, time::Timestamp};
use heapless::Vec;

use crate::{
    Airtime, Content, Decoder, Delivery, Frame, Outgoing, Received, Signal, airtime,
    outbox::{Outbox, Step},
};

/// MeshCore waits this long before it confirms a message, so that the nodes that
/// passed it on are listening again.
const REPLY_DELAY: Duration = Duration::from_millis(200);
/// Pause after finding the frequency in use.
const RETRY: Duration = Duration::from_millis(200);
/// What could not be sent for this long is given up.
const PATIENCE: Duration = Duration::from_secs(60);

/// Estimates the time from what others say, because the device has no clock.
#[derive(Clone, Debug, Default)]
struct Clock {
    /// A time that has certainly passed.
    past: u32,
    /// Difference between the time of others and ours, the oldest first.
    offsets: Vec<i64, 5>,
}

impl Clock {
    fn hear(&mut self, time: u32, now: Timestamp) {
        if self.offsets.is_full() {
            self.offsets.remove(0);
        }
        let _ = self
            .offsets
            .push(i64::from(time) - (now.as_millis() / 1000) as i64);
    }

    fn unix_time(&self, now: Timestamp) -> u32 {
        let mut offsets = self.offsets.clone();
        offsets.sort_unstable();
        // Some nodes have a wrong clock. The middle one of three is most likely right.
        // Among fewer, a clock that is behind does less harm than one that is ahead.
        let index = if offsets.len() < 3 {
            0
        } else {
            offsets.len() / 2
        };
        let seconds = (now.as_millis() / 1000) as i64;
        let offset = offsets.get(index).copied().unwrap_or(0);
        let time = (offset + seconds).max(i64::from(self.past) + seconds);
        u32::try_from(time).unwrap_or(self.past)
    }
}

/// A frame on its way to the radio.
#[derive(Clone, Debug)]
struct Held {
    /// The message in it. `None` for a confirmation.
    message: Option<u32>,
    frame: Frame,
    due: Timestamp,
    give_up: Timestamp,
}

/// What the radio has to do, or what became of a message.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(clippy::large_enum_variant, reason = "there is no heap to put it on")]
pub enum Task {
    /// Transmit this, unless the frequency is in use, and then call
    /// [`Station::transmitted`].
    Transmit(Frame),
    /// News about the message with this identifier.
    Report(u32, Delivery),
}

/// A node of the network: reads packets, confirms messages to the owner, and sends
/// the owner's messages.
///
/// It decides what to send and when, but has no radio itself. It sends nothing until
/// it is told that there is one, and never more than [`Airtime`] permits.
#[derive(Clone, Debug)]
pub struct Station {
    /// Reads and builds packets.
    pub decoder: Decoder,
    radio: Radio,
    working: bool,
    airtime: Airtime,
    clock: Clock,
    outbox: Outbox,
    /// The latest confirmation. A newer one replaces it; the sender tries again.
    reply: Option<(Timestamp, Frame)>,
    held: Option<Held>,
}

impl Station {
    /// A station that only listens.
    pub fn new(decoder: Decoder, radio: Radio) -> Self {
        Self {
            decoder,
            radio,
            working: false,
            airtime: Airtime::new(),
            clock: Clock::default(),
            outbox: Outbox::default(),
            reply: None,
            held: None,
        }
    }

    /// Tells whether there is a radio. Without one, everything that waits is dropped.
    pub fn set_radio(&mut self, works: bool) {
        self.working = works;
        if !works {
            self.reply = None;
        }
    }

    /// Tells a time that has passed, for as long as nobody else tells a later one.
    pub fn set_past(&mut self, unix_time: u32) {
        self.clock.past = unix_time;
    }

    /// Whether nothing waits to be sent or confirmed.
    pub fn is_idle(&self) -> bool {
        self.reply.is_none() && self.held.is_none() && self.outbox.is_empty()
    }

    /// Reads a frame from the radio.
    pub fn receive(&mut self, frame: &[u8], signal: Signal, now: Timestamp) -> Received {
        let received = self.decoder.decode(frame, signal);
        if let Some(reply) = self.decoder.take_reply()
            && self.working
        {
            self.reply = Some((now + REPLY_DELAY, reply));
        }
        match &received.content {
            Content::Node(advert) => self.clock.hear(advert.time, now),
            Content::Message(message) => self.clock.hear(message.time, now),
            Content::Confirmed(code) => self.outbox.confirm(*code, now),
            _ => {}
        }
        received
    }

    /// Takes a message to send. Returns `false` if too many are waiting.
    #[must_use]
    pub fn send(&mut self, message: Outgoing, now: Timestamp) -> bool {
        self.outbox.push(message, self.clock.unix_time(now), now)
    }

    /// What is due now. Call it until it returns `None`, and again soon.
    pub fn poll(&mut self, now: Timestamp) -> Option<Task> {
        if let Some(held) = &self.held {
            let done = held.message.is_some_and(|id| self.outbox.is_confirmed(id));
            if done {
                self.held = None;
            } else if !self.working || held.give_up <= now {
                let message = held.message;
                self.held = None;
                if let Some(id) = message {
                    self.outbox.forget(id);
                    return Some(Task::Report(id, Delivery::Failed));
                }
            }
        }
        if self.held.is_none() {
            let (message, frame) =
                if let Some((_, frame)) = self.reply.take_if(|(due, _)| *due <= now) {
                    (None, frame)
                } else {
                    match self.outbox.poll(&mut self.decoder, now)? {
                        Step::Report(id, delivery) => return Some(Task::Report(id, delivery)),
                        Step::Send(id, frame) => (Some(id), frame),
                    }
                };
            self.held = Some(Held {
                message,
                frame,
                due: now,
                give_up: now + PATIENCE,
            });
            if !self.working {
                return self.poll(now);
            }
        }
        let held = self.held.as_mut().filter(|h| h.due <= now)?;
        let needed = airtime(&self.radio, held.frame.len());
        held.due = now + RETRY;
        self.airtime
            .has(needed, now)
            .then(|| Task::Transmit(held.frame.clone()))
    }

    /// Tells whether the frame of [`Task::Transmit`] was transmitted, or the frequency
    /// was in use. Returns what to report.
    pub fn transmitted(&mut self, sent: bool, now: Timestamp) -> Option<(u32, Delivery)> {
        if !sent {
            if let Some(held) = &mut self.held {
                held.due = now + RETRY;
            }
            return None;
        }
        let held = self.held.take()?;
        let time = airtime(&self.radio, held.frame.len());
        self.airtime.take(time, now);
        let id = held.message?;
        // MeshCore waits as long for a confirmation.
        let patience = Duration::from_millis(500) + time * 16;
        self.outbox.sent(id, now + patience);
        Some((id, Delivery::Sent))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Channel, Contact, Identity, Kind, MAX_TEXT, Message, NodeKind, Packet, Recipient};
    use sha2::{Digest, Sha512};

    const RADIO: Radio = Radio {
        frequency_hz: 869_618_000,
        bandwidth_hz: 62_500,
        spreading_factor: 8,
    };
    const SIGNAL: Signal = Signal {
        rssi: -90,
        snr_quarters: 0,
    };

    fn at(ms: u64) -> Timestamp {
        Timestamp::from_millis(ms)
    }

    fn public_key(seed: u8) -> [u8; 32] {
        ed25519_dalek::SigningKey::from_bytes(&[seed; 32])
            .verifying_key()
            .to_bytes()
    }

    /// A station that may send and knows the other one.
    fn station(seed: u8, name: &str, other: u8, other_name: &str) -> Station {
        let private = Sha512::digest([seed; 32]);
        let mut file = [&public_key(seed)[..], &private].concat();
        file[32] &= 0xF8;
        file[63] = file[63] & 0x3F | 0x40;
        let mut decoder = Decoder::new();
        let identity = Identity::from_meshcore(&file).unwrap();
        decoder.set_identity(identity, name.try_into().unwrap());
        assert!(decoder.add_contact(Contact {
            key: public_key(other),
            name: other_name.try_into().unwrap(),
            kind: NodeKind::Chat,
        }));
        let mut station = Station::new(decoder, RADIO);
        station.set_radio(true);
        station
    }

    fn pair() -> (Station, Station) {
        (station(1, "Alex", 2, "Mari"), station(2, "Mari", 1, "Alex"))
    }

    fn write(to: Recipient, text: &str) -> Outgoing {
        let text = text.try_into().unwrap();
        Outgoing { id: 7, to, text }
    }

    fn public() -> Recipient {
        Recipient::Channel(Channel::public().id())
    }

    fn to_mari(text: &str) -> Outgoing {
        write(Recipient::Contact(public_key(2)), text)
    }

    fn transmit(station: &mut Station, now: Timestamp) -> Frame {
        match station.poll(now) {
            Some(Task::Transmit(frame)) => frame,
            other => panic!("{other:?}"),
        }
    }

    fn message(received: Received) -> Message {
        match received.content {
            Content::Message(message) => message,
            other => panic!("{other:?}"),
        }
    }

    /// The frame after two nodes have passed it on.
    fn passed_on(frame: &Frame) -> Frame {
        let parts = [&[frame[0], 2, 0xAA, 0xBB], &frame[2..]].concat();
        Frame::from_slice(&parts).unwrap()
    }

    #[test]
    fn a_message_is_read_and_confirmed() {
        let (mut alex, mut mari) = pair();
        assert!(alex.send(to_mari("Привет!"), at(0)));
        let frame = transmit(&mut alex, at(0));
        assert_eq!(alex.transmitted(true, at(900)), Some((7, Delivery::Sent)));
        // Our own packet, passed on by a neighbour.
        let copy = passed_on(&frame);
        let echo = alex.receive(&copy, SIGNAL, at(1000));
        assert_eq!(echo.content, Content::Repeated);

        let read = message(mari.receive(&copy, SIGNAL, at(1000)));
        assert_eq!((&*read.sender, &*read.text), ("Alex", "Привет!"));
        assert_eq!(read.key, Some(public_key(1)));
        assert_eq!(mari.poll(at(1100)), None, "the others need a moment");
        let reply = transmit(&mut mari, at(1200));
        assert_eq!(Packet::parse(&reply).unwrap().kind, Kind::Path);
        assert_eq!(mari.transmitted(true, at(1500)), None);

        let confirmed = alex.receive(&reply, SIGNAL, at(1600));
        assert!(matches!(confirmed.content, Content::Confirmed(_)));
        let delivered = Some(Task::Report(7, Delivery::Delivered));
        assert_eq!(alex.poll(at(1600)), delivered);
        assert_eq!(alex.poll(at(100_000)), None);
    }

    #[test]
    fn a_message_is_sent_three_times_and_confirmed_every_time() {
        let (mut alex, mut mari) = pair();
        assert!(alex.send(to_mari("hello"), at(0)));
        let mut now = 0;
        let mut replies = std::vec::Vec::new();
        for attempt in 0..3 {
            let frame = transmit(&mut alex, at(now));
            alex.transmitted(true, at(now));
            assert_eq!(alex.poll(at(now + 3000)), None);
            let received = mari.receive(&frame, SIGNAL, at(now));
            // It is shown once.
            let new = matches!(received.content, Content::Message(_));
            assert_eq!(new, attempt == 0, "{received:?}");
            now += 20_000;
            replies.push(transmit(&mut mari, at(now)));
            mari.transmitted(true, at(now));
        }
        assert!(replies[0] != replies[1] && replies[1] != replies[2]);
        let mut late = alex.clone();
        let failed = Some(Task::Report(7, Delivery::Failed));
        assert_eq!(alex.poll(at(now)), failed);
        // The confirmation of any attempt is enough.
        late.receive(&replies[1], SIGNAL, at(now));
        let delivered = Some(Task::Report(7, Delivery::Delivered));
        assert_eq!(late.poll(at(now)), delivered);
    }

    #[test]
    fn other_forms_of_a_confirmation_count_as_well() {
        for several in [false, true] {
            let (mut alex, mut mari) = pair();
            assert!(alex.send(to_mari("hello"), at(0)));
            let mut frame = transmit(&mut alex, at(0));
            alex.transmitted(true, at(0));
            // Along a known route instead of flooded.
            frame[0] = frame[0] & !3 | 2;
            mari.receive(&frame, SIGNAL, at(0));
            let mut reply = transmit(&mut mari, at(1000));
            assert_eq!((reply[0], reply.len()), (3 << 2 | 1, 2 + 6));
            if several {
                reply[0] = 10 << 2 | 2;
                reply.insert(2, 0x13).unwrap();
            }
            alex.receive(&reply, SIGNAL, at(1000));
            let delivered = Some(Task::Report(7, Delivery::Delivered));
            assert_eq!(alex.poll(at(1000)), delivered);
        }
    }

    #[test]
    fn a_message_to_everybody_is_sent_once() {
        let (mut alex, mut mari) = pair();
        assert!(alex.send(write(public(), "hello"), at(0)));
        let frame = transmit(&mut alex, at(0));
        assert_eq!(alex.transmitted(true, at(0)), Some((7, Delivery::Sent)));
        assert_eq!(alex.poll(at(100_000)), None);
        let read = message(mari.receive(&frame, SIGNAL, at(0)));
        assert_eq!((&*read.sender, &*read.text), ("Alex", "hello"));
        assert_eq!(mari.poll(at(10_000)), None, "nobody confirms it");
    }

    #[test]
    fn a_channel_is_read_only_by_its_members() {
        let (mut alex, mut mari) = pair();
        let secret = Channel::from_hashtag("harbour").unwrap();
        let to = Recipient::Channel(secret.id());
        let failed = Some(Task::Report(7, Delivery::Failed));
        assert!(alex.send(write(to, "hello"), at(0)));
        assert_eq!(alex.poll(at(0)), failed, "not a member");
        assert!(alex.decoder.channels.add(secret.clone()));
        assert!(alex.send(write(to, "hello"), at(0)));
        let frame = transmit(&mut alex, at(0));
        let mut stranger = mari.clone();
        let received = stranger.receive(&frame, SIGNAL, at(0));
        assert_eq!(received.content, Content::Other(Kind::ChannelText));
        assert!(mari.decoder.channels.add(secret.clone()));
        let read = message(mari.receive(&frame, SIGNAL, at(0)));
        assert_eq!(read.to, crate::Addressee::Channel(secret.id()));
        assert_eq!((&*read.sender, &*read.text), ("Alex", "hello"));
    }

    #[test]
    fn nothing_is_sent_without_a_radio() {
        let (mut alex, mut mari) = pair();
        assert!(alex.send(to_mari("hello"), at(0)));
        let frame = transmit(&mut alex, at(0));
        // It broke while the frame waits for a free frequency.
        alex.set_radio(false);
        let failed = Some(Task::Report(7, Delivery::Failed));
        assert_eq!(alex.poll(at(1)), failed);
        assert!(alex.send(to_mari("again"), at(1)));
        assert_eq!(alex.poll(at(1)), failed);
        assert_eq!(alex.poll(at(1)), None);

        mari.set_radio(false);
        message(mari.receive(&frame, SIGNAL, at(0)));
        assert_eq!(mari.poll(at(1000)), None);
        mari.set_radio(true);
        assert_eq!(mari.poll(at(1000)), None, "too late");
    }

    #[test]
    fn waits_while_the_frequency_is_in_use() {
        let (mut alex, _) = pair();
        assert!(alex.send(to_mari("hello"), at(0)));
        let frame = transmit(&mut alex, at(0));
        assert_eq!(alex.transmitted(false, at(0)), None);
        assert_eq!(alex.poll(at(199)), None);
        assert_eq!(transmit(&mut alex, at(200)), frame, "not a new attempt");
        // For ever.
        alex.transmitted(false, at(200));
        let failed = Some(Task::Report(7, Delivery::Failed));
        assert_eq!(alex.poll(at(60_000)), failed);
    }

    #[test]
    fn unsuitable_messages_fail() {
        let (mut alex, _) = pair();
        let long: std::string::String = "x".repeat(MAX_TEXT);
        for message in [
            write(Recipient::Contact([9; 32]), "to a stranger"),
            write(public(), &long),
            to_mari(""),
        ] {
            assert!(alex.send(message, at(0)));
            let failed = Some(Task::Report(7, Delivery::Failed));
            assert_eq!(alex.poll(at(0)), failed);
        }
        assert!(alex.send(to_mari(&long), at(0)));
        assert_eq!(transmit(&mut alex, at(0)).len(), 2 + 2 + 2 + 176);
    }

    #[test]
    fn the_time_comes_from_the_majority() {
        let mut clock = Clock::default();
        assert_eq!(clock.unix_time(at(5000)), 5);
        clock.past = 1000;
        assert_eq!(clock.unix_time(at(5000)), 1005);
        clock.hear(9_000_000, at(10_000));
        clock.hear(2000, at(10_000));
        assert_eq!(clock.unix_time(at(11_000)), 2001);
        clock.hear(2010, at(20_000));
        assert_eq!(clock.unix_time(at(21_000)), 2011);
        // Behind what is certain.
        let mut slow = Clock {
            past: 1000,
            ..Clock::default()
        };
        slow.hear(5, at(0));
        assert_eq!(slow.unix_time(at(0)), 1000);
    }

    #[test]
    fn equal_messages_get_different_times() {
        let (mut alex, _) = pair();
        let mut frames = std::vec::Vec::new();
        for _ in 0..2 {
            assert!(alex.send(write(public(), "hello"), at(0)));
            frames.push(transmit(&mut alex, at(0)));
            alex.transmitted(true, at(0));
        }
        assert_ne!(frames[0], frames[1]);
    }
}
