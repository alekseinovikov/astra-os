use aes::{
    Aes128, Block,
    cipher::{BlockCipherDecrypt, KeyInit},
};
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use heapless::{String, Vec};
use hmac::{Hmac, Mac};
use sha2::Sha256;

use crate::channels::{ChannelId, Channels};

pub(crate) const KEY: usize = 32;
const SIGNATURE: usize = 64;
/// MeshCore ignores what goes beyond this, also when checking the signature.
pub(crate) const MAX_APP_DATA: usize = 32;
const BLOCK: usize = 16;

/// What a node says it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeKind {
    /// A person.
    Chat,
    /// Passes on the packets of others.
    Repeater,
    /// Stores messages for a group.
    Room,
    /// Reports measurements.
    Sensor,
    /// Something else.
    Other,
}

/// A place in millionths of a degree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Position {
    /// North is positive.
    pub latitude: i32,
    /// East is positive.
    pub longitude: i32,
}

/// A node announcing itself. The signature has been checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Advert {
    /// Public key, which identifies the node.
    pub key: [u8; KEY],
    /// Unix time, according to the clock of the node.
    pub time: u32,
    /// What the node is.
    pub kind: NodeKind,
    /// Where the node is, if it says so.
    pub position: Option<Position>,
    /// Name of the node, possibly empty. Anybody can use any name.
    pub name: String<MAX_APP_DATA>,
}

fn number(data: &mut &[u8]) -> Option<[u8; 4]> {
    let (number, rest) = data.split_first_chunk()?;
    *data = rest;
    Some(*number)
}

impl NodeKind {
    /// Reads the number of MeshCore.
    pub(crate) fn from_number(number: u8) -> Self {
        match number {
            1 => Self::Chat,
            2 => Self::Repeater,
            3 => Self::Room,
            4 => Self::Sensor,
            _ => Self::Other,
        }
    }

    pub(crate) fn number(self) -> u8 {
        match self {
            Self::Chat => 1,
            Self::Repeater => 2,
            Self::Room => 3,
            Self::Sensor => 4,
            Self::Other => 0,
        }
    }
}

impl Advert {
    /// Reads and verifies the payload of an advert.
    pub fn parse(payload: &[u8]) -> Option<Self> {
        let (key, rest) = payload.split_first_chunk::<KEY>()?;
        let (time, rest) = rest.split_first_chunk::<4>()?;
        let (signature, rest) = rest.split_first_chunk::<SIGNATURE>()?;
        let app_data = &rest[..rest.len().min(MAX_APP_DATA)];

        let mut signed = Vec::<u8, { KEY + 4 + MAX_APP_DATA }>::new();
        for part in [&key[..], time, app_data] {
            signed.extend_from_slice(part).ok()?;
        }
        VerifyingKey::from_bytes(key)
            .ok()?
            .verify(&signed, &Signature::from_bytes(signature))
            .ok()?;

        let (flags, mut rest) = app_data
            .split_first()
            .map_or((0, app_data), |(f, r)| (*f, r));
        let position = if flags & 0x10 != 0 {
            Some(Position {
                latitude: i32::from_le_bytes(number(&mut rest)?),
                longitude: i32::from_le_bytes(number(&mut rest)?),
            })
        } else {
            None
        };
        // Two fields without a meaning yet.
        for feature in [0x20, 0x40] {
            if flags & feature != 0 {
                rest = rest.get(2..)?;
            }
        }
        Some(Self {
            key: *key,
            time: u32::from_le_bytes(*time),
            kind: NodeKind::from_number(flags & 0x0F),
            position,
            name: clean(if flags & 0x80 != 0 { rest } else { &[] }),
        })
    }
}

/// Who can read a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Addressee {
    /// Everybody who has the key of this channel.
    Channel(ChannelId),
    /// Only the owner of this device.
    Owner,
}

/// A text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    /// Who it is for.
    pub to: Addressee,
    /// Unix time, according to the clock of the sender.
    pub time: u32,
    /// Name of the sender, possibly empty. For a message to the owner it is the name
    /// of the contact whose key was used. In a channel anybody can claim any name.
    pub sender: String<32>,
    /// Public key of the sender. Unknown in a channel.
    pub key: Option<[u8; KEY]>,
    /// The text.
    pub text: String<172>,
}

/// Why a message was not read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Unreadable {
    /// It is for others, or not a text.
    NotForUs,
    /// It is damaged.
    Damaged,
}

impl Channels {
    /// Decrypts the payload of a channel text.
    pub(crate) fn read(&self, payload: &[u8]) -> Result<Message, Unreadable> {
        let (hash, sealed) = payload.split_first().ok_or(Unreadable::Damaged)?;
        // One byte fits many channels. The code tells whether it is the right one.
        for channel in self.all().iter().filter(|c| c.hash() == *hash) {
            let plain = match open(channel.key(), sealed) {
                Err(Unreadable::NotForUs) => continue,
                result => result?,
            };
            let (time, text) = read_text(&plain)?;
            let (sender, text) = match text.windows(2).position(|w| w == b": ") {
                Some(end) => (&text[..end], &text[end + 2..]),
                None => (&[][..], text),
            };
            return Ok(Message {
                to: Addressee::Channel(channel.id()),
                time,
                key: None,
                sender: clean(sender),
                text: clean(text),
            });
        }
        Err(Unreadable::NotForUs)
    }
}

/// Checks and decrypts what follows the addresses: a code of two bytes and whole
/// blocks. [`Unreadable::NotForUs`] means that the code does not fit the key.
pub(crate) fn open(key: &[u8; KEY], sealed: &[u8]) -> Result<Vec<u8, 192>, Unreadable> {
    let (code, cipher) = sealed.split_first_chunk::<2>().ok_or(Unreadable::Damaged)?;
    let (blocks, rest) = cipher.as_chunks::<BLOCK>();
    if blocks.is_empty() || !rest.is_empty() {
        return Err(Unreadable::Damaged);
    }
    let mac = <Hmac<Sha256> as KeyInit>::new_from_slice(key).map_err(|_| Unreadable::NotForUs)?;
    mac.chain_update(cipher)
        .verify_truncated_left(code)
        .map_err(|_| Unreadable::NotForUs)?;

    let (aes_key, _) = key
        .split_first_chunk::<BLOCK>()
        .ok_or(Unreadable::NotForUs)?;
    let aes = Aes128::new(aes_key.into());
    let mut plain = Vec::new();
    for block in blocks {
        let mut block = Block::from(*block);
        aes.decrypt_block(&mut block);
        plain
            .extend_from_slice(&block)
            .map_err(|_| Unreadable::Damaged)?;
    }
    Ok(plain)
}

/// Splits a decrypted text into its time and the text itself.
pub(crate) fn read_text(plain: &[u8]) -> Result<(u32, &[u8]), Unreadable> {
    let (&[t0, t1, t2, t3, flags], text) =
        plain.split_first_chunk::<5>().ok_or(Unreadable::Damaged)?;
    // The lower two bits count attempts to send.
    let text = match flags >> 2 {
        0 => text,
        // A room passes on what somebody wrote, after four bytes of their key.
        2 => text.get(4..).ok_or(Unreadable::Damaged)?,
        // Commands.
        _ => return Err(Unreadable::NotForUs),
    };
    // The rest of the last block is filled with zeros.
    let text = text.split(|b| *b == 0).next().unwrap_or_default();
    Ok((u32::from_le_bytes([t0, t1, t2, t3]), text))
}

/// Text from the air. Control characters become spaces, damaged characters are
/// marked, and marks that only modify an emoji are dropped, because no font here
/// can draw them. What does not fit is cut.
pub(crate) fn clean<const N: usize>(bytes: &[u8]) -> String<N> {
    let mut text = String::new();
    for chunk in bytes.utf8_chunks() {
        let damaged = (!chunk.invalid().is_empty()).then_some('\u{FFFD}');
        for c in chunk.valid().chars().chain(damaged) {
            let c = match c {
                '\u{200B}'..='\u{200F}' | '\u{FE00}'..='\u{FE0F}' | '\u{1F3FB}'..='\u{1F3FF}' => {
                    continue;
                }
                c if c.is_control() => ' ',
                c => c,
            };
            if text.push(c).is_err() {
                return text;
            }
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_from_the_air_is_made_harmless() {
        let clean = |bytes: &[u8]| clean::<12>(bytes);
        assert_eq!(clean("Привет".as_bytes()), "Привет");
        assert_eq!(clean(b"a\nb\x1B[2J"), "a b [2J");
        assert_eq!(clean(b"a\xFFb"), "a\u{FFFD}b");
        assert_eq!(clean("👍🏽!".as_bytes()), "👍!");
        assert_eq!(clean("❤\u{FE0F}".as_bytes()), "❤");
        assert_eq!(
            clean("Привет!".as_bytes()),
            "Привет",
            "cut between characters"
        );
    }
}
