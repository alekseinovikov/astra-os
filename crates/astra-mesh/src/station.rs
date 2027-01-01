use core::time::Duration;

use astra_hal::time::Timestamp;
use heapless::Vec;

use crate::{
    Airtime, Content, Decoder, Delivery, Frame, Outgoing, Reach, Received, Region, Signal, airtime,
    outbox::{Outbox, Step},
};

/// MeshCore waits this long before it confirms a message, so that the nodes that
/// passed it on are listening again.
const REPLY_DELAY: Duration = Duration::from_millis(200);
/// Pause after finding the frequency in use.
const RETRY: Duration = Duration::from_millis(200);
/// What could not be sent for this long is given up.
const PATIENCE: Duration = Duration::from_secs(60);
/// Identifies the announcement in [`Task::Report`]. No message has this number.
pub const ANNOUNCEMENT: u32 = u32::MAX;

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
    /// The message in it, or [`ANNOUNCEMENT`]. `None` for a confirmation.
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
    region: Option<&'static Region>,
    working: bool,
    /// `None` until something may be sent for the first time.
    airtime: Option<Airtime>,
    clock: Clock,
    outbox: Outbox,
    /// The latest confirmation. A newer one replaces it; the sender tries again.
    reply: Option<(Timestamp, Frame)>,
    /// An announcement that waits.
    announcement: Option<Reach>,
    /// Unix time in the latest announcement.
    announced: u32,
    held: Option<Held>,
}

impl Station {
    /// A station that only listens, until it knows its region and that there is a radio.
    pub fn new(decoder: Decoder) -> Self {
        Self {
            decoder,
            region: None,
            working: false,
            airtime: None,
            clock: Clock::default(),
            outbox: Outbox::default(),
            reply: None,
            announcement: None,
            announced: 0,
            held: None,
        }
    }

    /// Tells whether there is a radio. Without one, everything that waits is dropped.
    pub fn set_radio(&mut self, works: bool) {
        self.working = works;
        self.drop_reply();
    }

    /// Changes the region, which decides about the settings of the radio and about what
    /// may be sent.
    pub fn set_region(&mut self, region: &'static Region) {
        self.region = Some(region);
        if let Some(limits) = region.limits {
            match &mut self.airtime {
                Some(airtime) => airtime.set_limits(limits),
                None => self.airtime = Some(Airtime::new(limits)),
            }
        }
        self.drop_reply();
    }

    /// The region, if it is known.
    pub fn region(&self) -> Option<&'static Region> {
        self.region
    }

    fn drop_reply(&mut self) {
        if !self.may_send() {
            self.reply = None;
        }
    }

    /// Whether there is a radio, and the rules for sending are known.
    fn may_send(&self) -> bool {
        self.working && self.region.is_some_and(|r| r.limits.is_some())
    }

    /// Time that a frame needs. Nothing is sent without a region.
    fn airtime_of(&self, frame: &Frame) -> Duration {
        self.region
            .map_or(Duration::MAX, |r| airtime(&r.radio, frame.len()))
    }

    /// Tells a time that has passed, for as long as nobody else tells a later one.
    pub fn set_past(&mut self, unix_time: u32) {
        self.clock.past = unix_time;
    }

    /// Whether nothing waits to be sent or confirmed.
    pub fn is_idle(&self) -> bool {
        self.reply.is_none()
            && self.announcement.is_none()
            && self.held.is_none()
            && self.outbox.is_empty()
    }

    /// Reads a frame from the radio.
    pub fn receive(&mut self, frame: &[u8], signal: Signal, now: Timestamp) -> Received {
        let received = self.decoder.decode(frame, signal);
        if let Some(reply) = self.decoder.take_reply()
            && self.may_send()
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

    /// Announces the owner. Reports use the number [`ANNOUNCEMENT`]. A second one
    /// replaces the first if that still waits.
    pub fn announce(&mut self, reach: Reach) {
        self.announcement = Some(reach);
    }

    /// Unix time in the latest announcement, or 0. Others ignore one that is not later
    /// than the one before, so [`Station::set_past`] needs this after a restart.
    pub fn announced(&self) -> u32 {
        self.announced
    }

    /// Builds the announcement that waits.
    fn take_announcement(&mut self, now: Timestamp) -> Option<Step> {
        let reach = self.announcement.take()?;
        let time = self.clock.unix_time(now).max(self.announced + 1);
        self.announced = time;
        Some(match self.decoder.announce(time, reach) {
            Some(frame) => Step::Send(ANNOUNCEMENT, frame),
            None => Step::Report(ANNOUNCEMENT, Delivery::Failed),
        })
    }

    /// What is due now. Call it until it returns `None`, and again soon.
    pub fn poll(&mut self, now: Timestamp) -> Option<Task> {
        if let Some(held) = &self.held {
            let done = held.message.is_some_and(|id| self.outbox.is_confirmed(id));
            if done {
                self.held = None;
            } else if !self.may_send() || held.give_up <= now {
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
                    let message = self.outbox.poll(&mut self.decoder, now);
                    match message.or_else(|| self.take_announcement(now))? {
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
            if !self.may_send() {
                return self.poll(now);
            }
        }
        let held = self.held.as_mut().filter(|h| h.due <= now)?;
        held.due = now + RETRY;
        let frame = held.frame.clone();
        let needed = self.airtime_of(&frame);
        let free = self.airtime.as_mut().is_some_and(|a| a.has(needed, now));
        free.then_some(Task::Transmit(frame))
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
        let time = self.airtime_of(&held.frame);
        if let Some(airtime) = &mut self.airtime {
            airtime.take(time, now);
        }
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
        let identity = Identity::from_bytes(&file).unwrap();
        decoder.set_identity(identity, name.try_into().unwrap());
        assert!(decoder.add_contact(Contact {
            key: public_key(other),
            name: other_name.try_into().unwrap(),
            kind: NodeKind::Chat,
        }));
        let mut station = Station::new(decoder);
        station.set_region(Region::europe());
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
    fn an_announcement_makes_the_owner_known() {
        let (mut alex, mut mari) = pair();
        // Nobody has told the time yet.
        alex.announce(Reach::Everybody);
        let frame = transmit(&mut alex, at(1000));
        let sent = Some((ANNOUNCEMENT, Delivery::Sent));
        assert_eq!(alex.transmitted(true, at(1000)), sent);
        assert_eq!(alex.poll(at(100_000)), None, "only once");
        let echo = alex.receive(&passed_on(&frame), SIGNAL, at(2000));
        assert_eq!(echo.content, Content::Repeated);

        let Content::Node(first) = mari.receive(&frame, SIGNAL, at(2000)).content else {
            panic!("not valid");
        };
        assert_eq!((first.key, &*first.name), (public_key(1), "Alex"));
        assert_eq!((first.kind, first.position), (NodeKind::Chat, None));

        // The next one is later, and only for neighbours.
        alex.announce(Reach::Nearby);
        let frame = transmit(&mut alex, at(1000));
        assert_eq!(frame[..2], [0x12, 0]);
        match mari.receive(&frame, SIGNAL, at(3000)).content {
            Content::Node(second) => assert!(second.time > first.time),
            other => panic!("{other:?}"),
        }
        // Ours from before a restart is not somebody else, and the next one is later.
        let past = alex.announced();
        let (mut alex, _) = pair();
        alex.set_past(past + 1);
        alex.announce(Reach::Nearby);
        transmit(&mut alex, at(0));
        assert!(alex.announced() > past);
        let echo = alex.receive(&passed_on(&frame), SIGNAL, at(0));
        assert_eq!(echo.content, Content::Repeated);
        assert_eq!(alex.decoder.contacts().len(), 1);
    }

    #[test]
    fn new_contacts_are_noticed_once() {
        let (_, mut mari) = pair();
        mari.announce(Reach::Everybody);
        let advert = transmit(&mut mari, at(0));
        let mut decoder = Decoder::new();
        decoder.set_identity(Identity::generate(&[3; 32]), "Robin".try_into().unwrap());
        let mut known = decoder.clone();
        decoder.decode(&advert, SIGNAL);
        assert_eq!(decoder.contacts()[0].name, "Mari");
        assert!(decoder.take_contacts_changed());
        assert!(!decoder.take_contacts_changed());
        // Somebody stored is not news.
        known.add_contact(decoder.contacts()[0].clone());
        known.decode(&advert, SIGNAL);
        assert!(!known.take_contacts_changed());
    }

    #[test]
    fn nothing_is_sent_where_the_rules_are_not_known() {
        let (mut alex, mut mari) = pair();
        assert!(mari.send(write(Recipient::Contact(public_key(1)), "hello"), at(0)));
        let hello = transmit(&mut mari, at(0));
        let mut elsewhere = alex.clone();
        alex.set_region(Region::by_id(13).unwrap());
        let received = alex.receive(&hello, SIGNAL, at(0));
        assert!(matches!(received.content, Content::Message(_)));
        assert!(alex.is_idle(), "no confirmation");
        alex.announce(Reach::Everybody);
        let failed = Some(Task::Report(ANNOUNCEMENT, Delivery::Failed));
        assert_eq!(alex.poll(at(500)), failed);
        // With the limits of another region, the same message is confirmed.
        elsewhere.set_region(Region::by_id(15).unwrap());
        elsewhere.receive(&hello, SIGNAL, at(0));
        transmit(&mut elsewhere, at(500));
    }

    #[test]
    fn an_announcement_fails_without_a_radio_or_keys() {
        let failed = Some(Task::Report(ANNOUNCEMENT, Delivery::Failed));
        let (mut alex, _) = pair();
        alex.set_radio(false);
        let mut nobody = Station::new(Decoder::new());
        for station in [&mut alex, &mut nobody] {
            station.announce(Reach::Everybody);
            assert_eq!(station.poll(at(0)), failed);
            assert!(station.is_idle());
        }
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
