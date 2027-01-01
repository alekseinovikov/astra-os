//! Builds packets. Whether and when they are sent is decided elsewhere.

use aes::{
    Aes128, Block,
    cipher::{BlockCipherEncrypt, KeyInit},
};
use heapless::Vec;
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};

use crate::{
    channels::Channel,
    direct::Owner,
    packet::{MAX_FRAME, Packet},
    payload::{KEY, MAX_APP_DATA},
};

/// A whole packet.
pub type Frame = Vec<u8, MAX_FRAME>;

/// Longest text in bytes. In a channel the sender's name is part of it.
pub const MAX_TEXT: usize = 160;

const DIRECT_TEXT: u8 = 2;
const ACK: u8 = 3;
const ADVERT: u8 = 4;
const CHANNEL_TEXT: u8 = 5;
const PATH: u8 = 8;

/// Starts a packet that every node passes on.
fn flood(kind: u8) -> Option<Frame> {
    // No region, and a path of no nodes with one byte each.
    Frame::from_slice(&[kind << 2 | 1, 0]).ok()
}

/// How far an announcement goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    /// To whoever hears this device.
    Nearby,
    /// To the whole network. Every node passes it on.
    Everybody,
}

/// Encrypts the text and adds it after a code of two bytes.
fn seal(frame: &mut Frame, key: &[u8; KEY], plain: &[&[u8]]) -> Option<()> {
    let mut data = Vec::<u8, 192>::new();
    for part in plain {
        data.extend_from_slice(part).ok()?;
    }
    data.resize(data.len().next_multiple_of(16), 0).ok()?;
    let (aes_key, _) = key.split_first_chunk::<16>()?;
    let aes = Aes128::new(aes_key.into());
    for block in data.as_chunks_mut::<16>().0 {
        let mut sealed = Block::from(*block);
        aes.encrypt_block(&mut sealed);
        block.copy_from_slice(&sealed);
    }
    let code = <Hmac<Sha256> as KeyInit>::new_from_slice(key)
        .ok()?
        .chain_update(&data)
        .finalize()
        .into_bytes();
    frame.extend_from_slice(&code[..2]).ok()?;
    frame.extend_from_slice(&data).ok()
}

/// The code with which the recipient confirms a text. `head` is the time and the
/// attempt, `sender` the public key of who wrote it.
pub(crate) fn confirmation(head: &[u8; 5], text: &[u8], sender: &[u8; KEY]) -> [u8; 4] {
    let digest = Sha256::new()
        .chain_update(head)
        .chain_update(text)
        .chain_update(sender)
        .finalize();
    [digest[0], digest[1], digest[2], digest[3]]
}

fn head(time: u32, attempt: u8) -> [u8; 5] {
    let [t0, t1, t2, t3] = time.to_le_bytes();
    [t0, t1, t2, t3, attempt & 3]
}

/// A text for a channel.
pub(crate) fn channel_text(channel: &Channel, name: &str, time: u32, text: &str) -> Option<Frame> {
    if text.is_empty() || name.len() + 2 + text.len() > MAX_TEXT {
        return None;
    }
    let mut frame = flood(CHANNEL_TEXT)?;
    frame.push(channel.hash()).ok()?;
    let parts = [&head(time, 0)[..], name.as_bytes(), b": ", text.as_bytes()];
    seal(&mut frame, channel.key(), &parts)?;
    Some(frame)
}

impl Owner {
    /// Tells others the name and the public key, so that they can write to the owner.
    pub fn announce(&self, time: u32, reach: Reach) -> Option<Frame> {
        // A person who has a name. The position is not given.
        let mut about = Vec::<u8, MAX_APP_DATA>::from_slice(&[0x81]).ok()?;
        for c in self.name.chars() {
            let mut bytes = [0; 4];
            if about
                .extend_from_slice(c.encode_utf8(&mut bytes).as_bytes())
                .is_err()
            {
                break;
            }
        }
        let (key, time) = (self.identity.public(), time.to_le_bytes());
        let mut signed = Vec::<u8, { KEY + 4 + MAX_APP_DATA }>::new();
        for part in [&key[..], &time, &about] {
            signed.extend_from_slice(part).ok()?;
        }
        let signature = self.identity.sign(&signed)?;
        let mut frame = flood(ADVERT)?;
        if reach == Reach::Nearby {
            // A route of no nodes, so nobody passes it on.
            frame[0] = ADVERT << 2 | 2;
        }
        for part in [&key[..], &time, &signature, &about] {
            frame.extend_from_slice(part).ok()?;
        }
        Some(frame)
    }

    /// A text for one contact, and the code that will confirm it.
    pub fn text(
        &self,
        to: &[u8; KEY],
        time: u32,
        attempt: u8,
        text: &str,
    ) -> Option<(Frame, [u8; 4])> {
        if text.is_empty() || text.len() > MAX_TEXT {
            return None;
        }
        let key = self.identity.shared_key(to)?;
        let head = head(time, attempt);
        let mut frame = flood(DIRECT_TEXT)?;
        frame
            .extend_from_slice(&[to[0], self.identity.public()[0]])
            .ok()?;
        seal(&mut frame, &key, &[&head, text.as_bytes()])?;
        let code = confirmation(&head, text.as_bytes(), self.identity.public());
        Some((frame, code))
    }

    /// Confirms a text that arrived in `packet`.
    ///
    /// If it was flooded, the answer also contains the way it took, so that the
    /// sender can use this way next time.
    pub fn confirm(
        &self,
        packet: &Packet<'_>,
        sender: &[u8; KEY],
        code: [u8; 4],
        attempt: u8,
        random: u8,
    ) -> Option<Frame> {
        let [c0, c1, c2, c3] = code;
        // The last two bytes make every confirmation a different packet. Otherwise
        // the nodes in between would not pass on the second one.
        let code = [c0, c1, c2, c3, attempt, random];
        if packet.hops.is_none() {
            let mut frame = flood(ACK)?;
            frame.extend_from_slice(&code).ok()?;
            return Some(frame);
        }
        let key = self.identity.shared_key(sender)?;
        let mut frame = flood(PATH)?;
        frame
            .extend_from_slice(&[sender[0], self.identity.public()[0]])
            .ok()?;
        let parts = [&[packet.path_length][..], packet.path, &[ACK], &code];
        seal(&mut frame, &key, &parts)?;
        Some(frame)
    }
}

/// Finds a confirmation in a decrypted packet of the kind [`PATH`].
pub(crate) fn code_after_path(plain: &[u8]) -> Option<[u8; 4]> {
    let (&length, rest) = plain.split_first()?;
    let path = usize::from(length & 0x3F) * (usize::from(length >> 6) + 1);
    let (&kind, rest) = rest.get(path..)?.split_first()?;
    let (code, _) = rest.split_first_chunk::<4>()?;
    (kind & 0x0F == ACK).then_some(*code)
}
