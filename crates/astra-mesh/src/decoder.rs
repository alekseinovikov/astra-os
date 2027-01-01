use heapless::{String, Vec};
use sha2::{Digest, Sha256};

use crate::{
    Frame, Reach, Recipient,
    channels::Channels,
    compose::{channel_text, code_after_path},
    direct::{Contact, Identity, Owner},
    packet::{Kind, Packet},
    payload::{Advert, Message, NodeKind, Unreadable},
};

/// How well a packet was received.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Signal {
    /// Strength in dBm.
    pub rssi: i16,
    /// Signal-to-noise ratio in quarters of a decibel, as the radio reports it.
    pub snr_quarters: i8,
}

/// What a packet turned out to be.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(clippy::large_enum_variant, reason = "there is no heap to put it on")]
pub enum Content {
    /// A node announced itself.
    Node(Advert),
    /// Somebody wrote to the public channel or to the owner.
    Message(Message),
    /// Somebody confirmed the message with this code.
    Confirmed([u8; 4]),
    /// The same packet as before, passed on by another node.
    Repeated,
    /// A valid packet that is not for us, or that nothing here can show.
    Other(Kind),
    /// Damaged, forged, or not from MeshCore.
    Invalid,
}

/// A packet that was heard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Received {
    /// How well it was received.
    pub signal: Signal,
    /// How many nodes passed it on, if the packet tells.
    pub hops: Option<u8>,
    /// What it contains.
    pub content: Content,
}

/// Repeated packets are recognised among this many different ones.
const REMEMBERED: usize = 64;

/// Reads packets.
///
/// Checking a signature takes long on a microcontroller. Run this where the
/// radio is read, not in the main loop.
#[derive(Clone, Debug)]
pub struct Decoder {
    /// Hashes of the latest packets. The oldest one is replaced.
    seen: [u64; REMEMBERED],
    next: usize,
    owner: Option<Owner>,
    /// Channels whose messages can be read.
    pub channels: Channels,
    /// Confirmation of the latest message to the owner.
    reply: Option<Frame>,
    /// Somebody was heard who is new or has a new name.
    contacts_changed: bool,
}

impl Default for Decoder {
    fn default() -> Self {
        Self::new()
    }
}

impl Decoder {
    /// A decoder that has not heard anything.
    pub fn new() -> Self {
        Self {
            seen: [0; REMEMBERED],
            next: 0,
            owner: None,
            channels: Channels::default(),
            reply: None,
            contacts_changed: false,
        }
    }

    /// From now on, messages to this node can be read if their sender is known.
    /// Forgets the contacts of the identity before.
    ///
    /// `name` is what others see in channels.
    pub fn set_identity(&mut self, identity: Identity, name: String<32>) {
        self.owner = Some(Owner {
            identity,
            name,
            contacts: Vec::new(),
        });
    }

    /// Whether messages can be written and read.
    pub fn has_identity(&self) -> bool {
        self.owner.is_some()
    }

    /// Changes the name of the owner. Returns `false` without an identity.
    pub fn set_name(&mut self, name: String<32>) -> bool {
        let Some(owner) = &mut self.owner else {
            return false;
        };
        owner.name = name;
        true
    }

    /// Whether the contacts were changed by adverts since the last call.
    pub fn take_contacts_changed(&mut self) -> bool {
        core::mem::take(&mut self.contacts_changed)
    }

    /// Adds somebody whose messages can be read. Returns `false` without an identity
    /// or if there are [`MAX_CONTACTS`](crate::MAX_CONTACTS) already.
    pub fn add_contact(&mut self, contact: Contact) -> bool {
        let Some(owner) = &mut self.owner else {
            return false;
        };
        match owner.contacts.iter_mut().find(|c| c.key == contact.key) {
            Some(known) => {
                *known = contact;
                true
            }
            None => owner.contacts.push(contact).is_ok(),
        }
    }

    /// The confirmation for the message that was decoded last, if its sender expects
    /// one. Whoever takes it has to send it soon.
    pub fn take_reply(&mut self) -> Option<Frame> {
        self.reply.take()
    }

    /// Builds a message, and for a contact the code that will confirm it. `None`
    /// without an identity, for an unknown contact, or if the text is empty or too long.
    pub fn compose(
        &mut self,
        to: Recipient,
        time: u32,
        attempt: u8,
        text: &str,
    ) -> Option<(Frame, Option<[u8; 4]>)> {
        let owner = self.owner.as_ref()?;
        let (frame, code) = match to {
            Recipient::Channel(id) => {
                let channel = self.channels.get(id)?;
                (channel_text(channel, &owner.name, time, text)?, None)
            }
            Recipient::Contact(key) => {
                let contact = owner.contacts.iter().find(|c| c.key == key)?;
                if contact.kind != NodeKind::Chat {
                    return None;
                }
                let (frame, code) = owner.text(&contact.key, time, attempt, text)?;
                (frame, Some(code))
            }
        };
        self.remember(&frame);
        Some((frame, code))
    }

    /// Builds an announcement of the owner. `None` without an identity.
    pub fn announce(&mut self, time: u32, reach: Reach) -> Option<Frame> {
        let frame = self.owner.as_ref()?.announce(time, reach)?;
        self.remember(&frame);
        Some(frame)
    }

    /// Other nodes will pass on what we send. It is nothing new then.
    fn remember(&mut self, frame: &Frame) {
        if let Some(packet) = Packet::parse(frame) {
            self.is_repeated(&packet);
        }
    }

    /// Contacts whose messages can be read.
    pub fn contacts(&self) -> &[Contact] {
        self.owner.as_ref().map_or(&[], |o| &o.contacts)
    }

    /// Reads one frame from the radio.
    pub fn decode(&mut self, frame: &[u8], signal: Signal) -> Received {
        self.reply = None;
        let packet = Packet::parse(frame);
        Received {
            signal,
            hops: packet.and_then(|p| p.hops),
            content: packet.map_or(Content::Invalid, |p| self.content(&p)),
        }
    }

    fn content(&mut self, packet: &Packet<'_>) -> Content {
        if self.is_repeated(packet) {
            return Content::Repeated;
        }
        match packet.kind {
            Kind::Advert => match Advert::parse(packet.payload) {
                // From before the last start, still on its way.
                Some(advert) if self.is_owner(&advert.key) => Content::Repeated,
                Some(advert) => {
                    // Whoever was heard can write. MeshCore adds them as well.
                    if matches!(advert.kind, NodeKind::Chat | NodeKind::Room) {
                        let contact = Contact {
                            key: advert.key,
                            name: advert.name.clone(),
                            kind: advert.kind,
                        };
                        if !self.contacts().contains(&contact) && self.add_contact(contact) {
                            self.contacts_changed = true;
                        }
                    }
                    Content::Node(advert)
                }
                None => Content::Invalid,
            },
            Kind::ChannelText => match self.channels.read(packet.payload) {
                Ok(message) => Content::Message(message),
                Err(Unreadable::NotForUs) => Content::Other(packet.kind),
                Err(Unreadable::Damaged) => Content::Invalid,
            },
            Kind::DirectText => self.direct(packet),
            Kind::Ack => packet
                .payload
                .first_chunk()
                .map_or(Content::Invalid, |code| Content::Confirmed(*code)),
            // An acknowledgement in several copies: the kind, then as above.
            Kind::Other(10) if packet.payload[0] & 0x0F == 3 => packet.payload[1..]
                .first_chunk()
                .map_or(Content::Invalid, |code| Content::Confirmed(*code)),
            Kind::Path => {
                let opened = self.owner.as_ref().map(|o| o.open(packet.payload));
                match opened {
                    Some(Ok((_, plain))) => code_after_path(&plain)
                        .map_or(Content::Other(packet.kind), Content::Confirmed),
                    Some(Err(Unreadable::Damaged)) => Content::Invalid,
                    _ => Content::Other(packet.kind),
                }
            }
            _ => Content::Other(packet.kind),
        }
    }

    fn is_owner(&self, key: &[u8; 32]) -> bool {
        let owner = self.owner.as_ref();
        owner.is_some_and(|o| o.identity.public() == key)
    }

    fn direct(&mut self, packet: &Packet<'_>) -> Content {
        let result = self.owner.as_ref().map(|o| o.read(packet.payload));
        match result {
            Some(Ok(opened)) => {
                let (sender, message) = (opened.sender, opened.message);
                // Also when it is not new: then the first confirmation got lost.
                if let Some((code, attempt)) = opened.confirmation {
                    // Different for every packet, which is all that is needed.
                    let random = packet.payload[2] ^ packet.path_length;
                    let owner = self.owner.as_ref();
                    self.reply =
                        owner.and_then(|o| o.confirm(packet, &sender, code, attempt, random));
                    if let Some(reply) = self.reply.clone() {
                        self.remember(&reply);
                    }
                }
                // If the sender tries again, the number of the attempt differs, and
                // so does all of the encrypted text.
                let digest = Sha256::new()
                    .chain_update(sender)
                    .chain_update(message.time.to_le_bytes())
                    .chain_update(&message.text)
                    .finalize();
                if self.is_known(&digest) {
                    Content::Repeated
                } else {
                    Content::Message(message)
                }
            }
            Some(Err(Unreadable::Damaged)) => Content::Invalid,
            Some(Err(Unreadable::NotForUs)) | None => Content::Other(packet.kind),
        }
    }

    /// The path differs between copies of a packet, the payload does not.
    fn is_repeated(&mut self, packet: &Packet<'_>) -> bool {
        let kind = match packet.kind {
            Kind::Advert => 4,
            Kind::ChannelText => 5,
            Kind::DirectText => 2,
            Kind::Ack => 3,
            Kind::Path => 8,
            Kind::Other(kind) => kind,
        };
        let digest = Sha256::new()
            .chain_update([kind])
            .chain_update(packet.payload)
            .finalize();
        self.is_known(&digest)
    }

    /// Whether this was seen lately. Remembers it.
    fn is_known(&mut self, digest: &[u8]) -> bool {
        let hash = digest.iter().take(8).fold(0, |h, b| h << 8 | u64::from(*b));
        if self.seen.contains(&hash) {
            return true;
        }
        self.seen[self.next] = hash;
        self.next = (self.next + 1) % REMEMBERED;
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Channel, NodeKind, Position};

    /// All packets here were recorded from real networks. They are examples and
    /// tests of <https://github.com/michaelhart/meshcore-decoder> (MIT).
    const ADVERT: &str = "11007E7662676F7F0850A8A355BAAFBFC1EB7B4174C340442D7D7161C9474A2C9400\
        6CE7CF682E58408DD8FCC51906ECA98EBF94A037886BDADE7ECD09FD92B839491DF3809C9454F5286D1D3370\
        AC31A34593D569E9A042A3B41FD331DFFB7E18599CE1E60992A076D50238C5B8F85757375354522F50756765\
        744D65736820436F75676172";
    const MESSAGE: &str =
        "150011C3C1354D619BAE9590E4D177DB7EEAF982F5BDCF78005D75157D9535FA90178F785D";

    const SIGNAL: Signal = Signal {
        rssi: -90,
        snr_quarters: 22,
    };

    fn bytes(hex: &str) -> std::vec::Vec<u8> {
        (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
            .collect()
    }

    fn content(frame: &[u8]) -> Content {
        Decoder::new().decode(frame, SIGNAL).content
    }

    #[test]
    fn reads_a_real_advert() {
        let received = Decoder::new().decode(&bytes(ADVERT), SIGNAL);
        assert_eq!((received.signal, received.hops), (SIGNAL, Some(0)));
        let Content::Node(node) = received.content else {
            panic!("{received:?}");
        };
        assert_eq!(node.name, "WW7STR/PugetMesh Cougar");
        assert_eq!(node.kind, NodeKind::Repeater);
        assert_eq!(node.key[..4], [0x7E, 0x76, 0x62, 0x67]);
        assert_eq!(node.time, 1_758_455_660);
        let position = Position {
            latitude: 47_543_968,
            longitude: -122_108_616,
        };
        assert_eq!(node.position, Some(position));
    }

    #[test]
    fn a_changed_advert_is_a_forgery() {
        let original = bytes(ADVERT);
        // Key, time, signature, position and name.
        for index in [2, 34, 40, 104, original.len() - 1] {
            let mut frame = original.clone();
            frame[index] ^= 1;
            assert_eq!(content(&frame), Content::Invalid, "byte {index}");
        }
    }

    #[test]
    fn reads_a_real_message() {
        let Content::Message(message) = content(&bytes(MESSAGE)) else {
            panic!("not read");
        };
        assert_eq!(
            (message.sender.as_str(), message.text.as_str()),
            ("🌲 Tree", "☁")
        );
    }

    /// Two more recordings, with the texts that the other decoder reads in them.
    #[test]
    fn reads_the_same_as_another_decoder() {
        let mut bot = Channels::default();
        assert!(bot.add(Channel::from_hashtag("bot").unwrap()));
        for (frame, hops, sender, text) in [
            (
                "15833fa002860ccae0eed9ca78b9ab0775d477c1f6490a398bf4edc75240",
                3,
                "Roy B V4",
                "P",
            ),
            (
                "1540cab3b15626481a5ba64247ab25766e410b026e0678a32da9f0c3946fae5b714cab170f",
                0,
                "Howl 👾",
                "prefix 0101",
            ),
        ] {
            let frame = bytes(frame);
            let packet = Packet::parse(&frame).unwrap();
            assert_eq!(packet.hops, Some(hops));
            let message = bot.read(packet.payload).unwrap();
            assert_eq!(message.sender, sender);
            assert_eq!(message.text, text);
        }
    }

    #[test]
    fn a_message_of_another_channel_stays_closed() {
        for index in [2, 3, 10] {
            let mut frame = bytes(MESSAGE);
            frame[index] ^= 1;
            assert_eq!(content(&frame), Content::Other(Kind::ChannelText));
        }
        let frame = bytes(MESSAGE);
        assert_eq!(content(&frame[..frame.len() - 1]), Content::Invalid);
    }

    #[test]
    fn a_copy_from_another_node_is_recognised() {
        let mut decoder = Decoder::new();
        let first = bytes(MESSAGE);
        let mut copy = first.clone();
        copy[1] = 2;
        copy.splice(2..2, [0xAA, 0xBB]);
        assert!(matches!(
            decoder.decode(&first, SIGNAL).content,
            Content::Message(_)
        ));
        let received = decoder.decode(&copy, SIGNAL);
        assert_eq!(
            (received.content, received.hops),
            (Content::Repeated, Some(2))
        );
        // Forgotten after enough other packets.
        for i in 0..REMEMBERED as u8 {
            decoder.decode(&[0x0D, 0x00, i], SIGNAL);
        }
        assert!(matches!(
            decoder.decode(&first, SIGNAL).content,
            Content::Message(_)
        ));
    }
}
