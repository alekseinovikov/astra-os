//! An invented mesh network.
//!
//! Its packets are signed and encrypted like real ones, so everything behind the
//! radio is the same as on a device. The people and places do not exist.

use aes::{
    Aes128,
    cipher::{BlockCipherDecrypt, BlockCipherEncrypt, KeyInit},
};
use astra_hal::system::Radio;
use astra_mesh::{Decoder, Identity, MAX_FRAME, PUBLIC_KEY, Signal};
use ed25519_dalek::{Signer, SigningKey, VerifyingKey};
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256, Sha512};

/// What the simulated radio is tuned to: the settings MeshCore uses in Europe.
pub const RADIO: Radio = Radio {
    frequency_hz: 869_618_000,
    bandwidth_hz: 62_500,
    spreading_factor: 8,
};

/// 1 January 2027. Only the order matters.
const TIME: u32 = 1_798_761_600;

enum Item {
    /// Number of the node, kind, name, and place in millionths of a degree.
    Advert(u8, u8, &'static str, Option<(i32, i32)>),
    Text(&'static str),
    /// Number of the sender, and a text to the owner of the device.
    ToOwner(u8, &'static str),
    /// Something that cannot be read: a text between two others.
    Direct,
    /// Noise that looked like a packet.
    Noise,
}

/// Content, hops, dBm, and quarters of a decibel above the noise.
const TRAFFIC: [(Item, u8, i16, i8); 12] = [
    (
        Item::Advert(1, 2, "Lighthouse", Some((59_750_000, 23_500_000))),
        0,
        -88,
        38,
    ),
    (Item::Text("Mari: Hello, is anybody here?"), 1, -101, 12),
    (Item::Advert(2, 1, "Mari", None), 1, -101, 14),
    (Item::Direct, 2, -109, -6),
    (
        Item::Text("Пётр: Привет! Слышу тебя хорошо, через два ретранслятора 👍"),
        2,
        -112,
        -18,
    ),
    (Item::Advert(3, 1, "Пётр", None), 2, -112, -20),
    (Item::Noise, 0, -118, -40),
    (
        Item::Advert(4, 4, "Weather buoy", Some((59_612_345, -24_056_789))),
        0,
        -95,
        25,
    ),
    (
        Item::Text(
            "Mari: Great. The new antenna on the lighthouse works much better than the old one, \
             I can even hear you from the harbour. Tere õhtust!",
        ),
        1,
        -99,
        16,
    ),
    (Item::Advert(5, 3, "Harbour room", None), 3, -115, -30),
    (
        Item::ToOwner(2, "Coming for tea at five? The door is open."),
        1,
        -98,
        18,
    ),
    (Item::Text("Пётр: 73!"), 2, -111, -15),
];

/// Name of the invented owner.
pub const OWNER: &str = "Alex";
/// Number of the owner's node.
const OWNER_NODE: u8 = 9;

/// A decoder with the invented keys of the owner. The contacts come from adverts.
pub fn decoder() -> Decoder {
    let (public, private) = keys(OWNER_NODE);
    let file = [&public[..], &private].concat();
    let mut decoder = Decoder::new();
    if let Some(identity) = Identity::from_meshcore(&file) {
        decoder.set_identity(identity, OWNER.chars().collect());
    }
    decoder
}

/// Public and private key of a node, in the form in which MeshCore stores them.
fn keys(node: u8) -> ([u8; 32], [u8; 64]) {
    let public = SigningKey::from_bytes(&[node; 32]).verifying_key();
    let mut private: [u8; 64] = Sha512::digest([node; 32]).into();
    private[0] &= 0xF8;
    private[31] = private[31] & 0x3F | 0x40;
    (public.to_bytes(), private)
}

/// The packet with this number, or `None` when there are no more.
pub fn packet(number: usize) -> Option<(Vec<u8>, Signal)> {
    let (item, hops, rssi, snr_quarters) = TRAFFIC.get(number)?;
    let time = TIME + number as u32 * 60;
    let signal = Signal {
        rssi: *rssi,
        snr_quarters: *snr_quarters,
    };
    let frame = match item {
        Item::Advert(node, kind, name, place) => {
            frame(4, *hops, &advert(*node, time, *kind, name, *place))
        }
        Item::Text(text) => frame(5, *hops, &channel_text(time, text)),
        Item::ToOwner(sender, text) => frame(2, *hops, &direct_text(*sender, time, text)),
        Item::Direct => frame(2, *hops, &[0x5A; 36]),
        Item::Noise => vec![0xFF; 20],
    };
    Some((frame, signal))
}

/// A flooded packet that was passed on by `hops` nodes.
fn frame(kind: u8, hops: u8, payload: &[u8]) -> Vec<u8> {
    let mut frame = vec![kind << 2 | 1, hops];
    frame.extend(1..=hops);
    frame.extend(payload);
    assert!(frame.len() <= MAX_FRAME);
    frame
}

fn advert(node: u8, time: u32, kind: u8, name: &str, place: Option<(i32, i32)>) -> Vec<u8> {
    let key = SigningKey::from_bytes(&[node; 32]);
    let mut data = vec![kind | 0x80];
    if let Some((latitude, longitude)) = place {
        data[0] |= 0x10;
        data.extend(latitude.to_le_bytes());
        data.extend(longitude.to_le_bytes());
    }
    data.extend(name.as_bytes());
    let public = key.verifying_key().to_bytes();
    let time = time.to_le_bytes();
    let signature = key.sign(&[&public[..], &time, &data].concat());
    [&public[..], &time, &signature.to_bytes(), &data].concat()
}

fn channel_text(time: u32, text: &str) -> Vec<u8> {
    let mut key = [0; 32];
    key[..16].copy_from_slice(&PUBLIC_KEY);
    let hash = Sha256::digest(PUBLIC_KEY)[0];
    [vec![hash], seal_text(&key, time, 0, text)].concat()
}

/// A node in the channel #test that answers "test", as real ones do.
fn pong(frame: &[u8]) -> Option<(Vec<u8>, Signal)> {
    let mut key = [0; 32];
    key[..16].copy_from_slice(&Sha256::digest("#test")[..16]);
    let hash = Sha256::digest(&key[..16])[0];
    let [0x15, 0, to, code_1, code_2, sealed @ ..] = frame else {
        return None;
    };
    let plain = unseal(&key, [*code_1, *code_2], sealed).filter(|_| *to == hash)?;
    let (time, text) = plain.split_first_chunk::<4>()?;
    let text = String::from_utf8_lossy(text.get(1..)?);
    let (name, text) = text.trim_end_matches('\0').split_once(": ")?;
    if !text.eq_ignore_ascii_case("test") {
        return None;
    }
    let answer = format!("Echo: @[{name}] pong, 2 hops");
    let time = u32::from_le_bytes(*time) + 1;
    let payload = [vec![hash], seal_text(&key, time, 0, &answer)].concat();
    let signal = Signal {
        rssi: -104,
        snr_quarters: 9,
    };
    Some((self::frame(5, 2, &payload), signal))
}

/// Checks the code and decrypts the content.
fn unseal(key: &[u8; 32], code: [u8; 2], sealed: &[u8]) -> Option<Vec<u8>> {
    let mut plain = sealed.to_vec();
    let aes = Aes128::new(key.first_chunk::<16>()?.into());
    for block in plain.as_chunks_mut::<16>().0 {
        aes.decrypt_block(block.into());
    }
    (seal(key, &plain)[..2] == code).then_some(plain)
}

/// What the invented network answers to a packet from the owner. Mari confirms
/// messages, and somebody answers in #test. Everything else stays without an answer.
///
/// This is written from the documentation of MeshCore and shares no code with the
/// system, so that it can find mistakes there.
pub fn answer(frame: &[u8]) -> Option<(Vec<u8>, Signal)> {
    const MARI: u8 = 2;
    let (mari, owner) = (keys(MARI).0, keys(OWNER_NODE).0);
    let sealed = match frame {
        [0x09, 0, to, from, _, _, sealed @ ..] if (*to, *from) == (mari[0], owner[0]) => sealed,
        _ => return pong(frame),
    };
    let shared = shared_key(MARI, OWNER_NODE);
    let mut plain = unseal(&shared, [frame[4], frame[5]], sealed)?;
    let end = plain.iter().skip(5).position(|b| *b == 0);
    plain.truncate(end.map_or(plain.len(), |end| end + 5));
    let code = Sha256::digest([&plain[..], &owner].concat());
    // A path of one node, and then the confirmation with two more bytes.
    let content = [&[1, 7, 3][..], &code[..4], &[plain[4], 0x42]].concat();
    let payload = [&[owner[0], mari[0]][..], &seal(&shared, &content)].concat();
    let signal = Signal {
        rssi: -98,
        snr_quarters: 18,
    };
    Some((self::frame(8, 1, &payload), signal))
}

/// A new message to the owner from the node with this number.
pub fn to_owner(sender: u8, text: &str) -> (Vec<u8>, Signal) {
    let time = TIME + TRAFFIC.len() as u32 * 60;
    let signal = Signal {
        rssi: -98,
        snr_quarters: 18,
    };
    (frame(2, 1, &direct_text(sender, time, text)), signal)
}

fn direct_text(sender: u8, time: u32, text: &str) -> Vec<u8> {
    let (from, to) = (keys(sender).0, keys(OWNER_NODE).0);
    let shared = shared_key(sender, OWNER_NODE);
    [vec![to[0], from[0]], seal_text(&shared, time, 0, text)].concat()
}

/// The key that only these two nodes can calculate.
fn shared_key(one: u8, other: u8) -> [u8; 32] {
    let (_, private) = keys(one);
    let (to, _) = keys(other);
    let mut half = [0; 32];
    half.copy_from_slice(&private[..32]);
    // The key of an invented node is always valid.
    VerifyingKey::from_bytes(&to)
        .map(|k| k.to_montgomery().mul_clamped(half).to_bytes())
        .unwrap_or_default()
}

/// A code of two bytes and the encrypted text.
fn seal_text(key: &[u8; 32], time: u32, attempt: u8, text: &str) -> Vec<u8> {
    let plain = [&time.to_le_bytes()[..], &[attempt], text.as_bytes()].concat();
    seal(key, &plain)
}

/// A code of two bytes and the encrypted content.
fn seal(key: &[u8; 32], plain: &[u8]) -> Vec<u8> {
    let mut plain = plain.to_vec();
    plain.resize(plain.len().next_multiple_of(16), 0);
    let mut aes_key = [0; 16];
    aes_key.copy_from_slice(&key[..16]);
    let aes = Aes128::new(&aes_key.into());
    for block in plain.as_chunks_mut::<16>().0 {
        aes.encrypt_block(block.into());
    }
    // HMAC pads a short key with zeros.
    let mut mac_key = [0; 64];
    mac_key[..32].copy_from_slice(key);
    let code = Hmac::<Sha256>::new(&mac_key.into())
        .chain_update(&plain)
        .finalize()
        .into_bytes();
    [&code[..2], &plain].concat()
}

#[cfg(test)]
mod tests {
    use super::*;
    use astra_mesh::{Addressee, Channel, Content, Kind};

    #[test]
    fn the_system_can_read_the_invented_packets() {
        let mut decoder = decoder();
        for (number, (item, hops, ..)) in TRAFFIC.iter().enumerate() {
            let (frame, signal) = packet(number).unwrap();
            let received = decoder.decode(&frame, signal);
            let readable = match (item, received.content) {
                (Item::Advert(_, _, name, place), Content::Node(node)) => {
                    node.name == *name && node.position.map(|p| (p.latitude, p.longitude)) == *place
                }
                (Item::Text(text), Content::Message(m)) => {
                    m.to == Addressee::Channel(Channel::public().id())
                        && format!("{}: {}", m.sender, m.text) == *text
                }
                (Item::ToOwner(_, text), Content::Message(m)) => {
                    (m.to, &*m.sender, &*m.text) == (Addressee::Owner, "Mari", *text)
                }
                (Item::Direct, Content::Other(Kind::DirectText)) => true,
                (Item::Noise, Content::Invalid) => continue,
                _ => false,
            };
            assert!(readable, "packet {number}");
            assert_eq!(received.hops, Some(*hops));
        }
        assert!(packet(TRAFFIC.len()).is_none());
    }

    #[test]
    fn a_message_to_the_owner_is_read_once_and_only_by_the_owner() {
        let (first, signal) = packet(10).unwrap();
        // Not without the keys, and not before the sender is known.
        for mut decoder in [Decoder::new(), decoder()] {
            let content = decoder.decode(&first, signal).content;
            assert_eq!(content, Content::Other(Kind::DirectText));
        }
        let mut decoder = decoder();
        decoder.decode(&packet(2).unwrap().0, signal);
        assert_eq!(decoder.contacts()[0].name, "Mari");
        let mut damaged = first.clone();
        damaged[10] ^= 1;
        assert_eq!(
            decoder.decode(&damaged, signal).content,
            Content::Other(Kind::DirectText)
        );
        assert!(matches!(
            decoder.decode(&first, signal).content,
            Content::Message(_)
        ));
        // The second attempt to send it looks different.
        let (from, to) = (keys(2).0, keys(OWNER_NODE).0);
        let shared = shared_key(2, OWNER_NODE);
        let Item::ToOwner(_, text) = TRAFFIC[10].0 else {
            panic!("packet 10 has changed");
        };
        let time = TIME + 10 * 60;
        let again = seal_text(&shared, time, 1, text);
        let again = frame(2, 1, &[vec![to[0], from[0]], again].concat());
        assert_ne!(again, first);
        assert_eq!(decoder.decode(&again, signal).content, Content::Repeated);
    }
}
