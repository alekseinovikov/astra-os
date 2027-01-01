use core::fmt;

use heapless::{String, Vec};
use sha2::{Digest, Sha256};

use crate::payload::KEY;

/// Channels kept, including the public one. Beyond that, new ones are left out.
pub const MAX_CHANNELS: usize = 24;
/// Channels the owner can join by name.
pub const MAX_JOINED: usize = 8;

/// Names of the channels that the owner joined.
pub type Joined = Vec<String<32>, MAX_JOINED>;

/// Key of the channel that every MeshCore device has. It is published in the FAQ of
/// MeshCore, so everybody can read and write there.
pub const PUBLIC_KEY: [u8; 16] = [
    0x8B, 0x33, 0x87, 0xE9, 0xC5, 0xCD, 0xEA, 0x6A, 0xC9, 0xE5, 0xED, 0xBA, 0xA1, 0x15, 0xCD, 0x72,
];

/// Joined until the owner changes it. Nodes there answer, which shows whether others
/// can hear this one.
const TEST: &str = "#test";

/// Identifies a channel without telling its key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChannelId([u8; 4]);

impl ChannelId {
    /// Reads a stored identifier.
    pub const fn from_bytes(bytes: [u8; 4]) -> Self {
        Self(bytes)
    }

    /// The identifier, to store it.
    pub const fn to_bytes(self) -> [u8; 4] {
        self.0
    }
}

/// A group that shares a key.
#[derive(Clone, PartialEq, Eq)]
pub struct Channel {
    id: ChannelId,
    name: String<32>,
    /// A short key is filled with zeros.
    key: [u8; KEY],
    joined: bool,
}

impl fmt::Debug for Channel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Not the key.
        f.debug_struct("Channel")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

impl Channel {
    /// Size of an entry in the file `channels2` of MeshCore.
    pub const FILE_ENTRY: usize = 68;

    fn new(name: String<32>, key: [u8; KEY], joined: bool) -> Self {
        let length = if key[16..] == [0; 16] { 16 } else { KEY };
        let [a, b, c, d, ..] = <[u8; 32]>::from(Sha256::digest(&key[..length]));
        Self {
            id: ChannelId([a, b, c, d]),
            name,
            key,
            joined,
        }
    }

    fn with_short_key(name: String<32>, short: &[u8; 16], joined: bool) -> Self {
        let mut key = [0; KEY];
        key[..16].copy_from_slice(short);
        Self::new(name, key, joined)
    }

    /// The channel of everybody.
    pub fn public() -> Self {
        Self::with_short_key("Public".chars().collect(), &PUBLIC_KEY, false)
    }

    /// A channel whose key is made from its name. Whoever knows the name can read and
    /// write there. Adds the `#` if it is missing. `None` if the name is empty or too
    /// long, or contains a space.
    pub fn from_hashtag(name: &str) -> Option<Self> {
        let word = name.trim().trim_start_matches('#');
        if word.is_empty() || word.contains(char::is_whitespace) {
            return None;
        }
        let mut name = String::new();
        name.push('#').ok()?;
        name.push_str(word).ok()?;
        let digest = Sha256::digest(&name);
        let key = digest.first_chunk::<16>()?;
        Some(Self::with_short_key(name, key, true))
    }

    /// Reads an entry of the file. `None` for an empty one.
    pub fn from_meshcore(entry: &[u8; Self::FILE_ENTRY]) -> Option<Self> {
        let (name, key) = entry[4..].split_first_chunk::<32>()?;
        let name: String<32> = crate::payload::clean(name.split(|b| *b == 0).next()?);
        let key = *key.first_chunk::<KEY>()?;
        Self::with_key(name, key)
    }

    /// A channel that was not joined by name. `None` without a name or a key.
    pub(crate) fn with_key(name: String<32>, key: [u8; KEY]) -> Option<Self> {
        // Everybody would have a key of zeros.
        (!name.is_empty() && key != [0; KEY]).then(|| Self::new(name, key, false))
    }

    /// Identifies the channel.
    pub fn id(&self) -> ChannelId {
        self.id
    }

    /// Name shown to the user.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Whether the owner joined it by name, and can leave it.
    pub fn is_joined(&self) -> bool {
        self.joined
    }

    pub(crate) fn key(&self) -> &[u8; KEY] {
        &self.key
    }

    /// The first byte of a packet for this channel. Others may have the same.
    pub(crate) fn hash(&self) -> u8 {
        self.id.0[0]
    }
}

/// The channels of the owner. The public one is the first.
#[derive(Clone, Debug)]
pub struct Channels(Vec<Channel, MAX_CHANNELS>);

impl Default for Channels {
    fn default() -> Self {
        let mut channels = Self(Vec::new());
        channels.add(Channel::public());
        if let Some(test) = Channel::from_hashtag(TEST) {
            channels.add(test);
        }
        channels
    }
}

impl Channels {
    /// All channels.
    pub fn all(&self) -> &[Channel] {
        &self.0
    }

    /// The channel with this identifier.
    pub fn get(&self, id: ChannelId) -> Option<&Channel> {
        self.0.iter().find(|c| c.id == id)
    }

    /// Adds a channel. One with the same key is replaced. Returns `false` if there is
    /// no room.
    pub fn add(&mut self, channel: Channel) -> bool {
        match self.0.iter_mut().find(|c| c.id == channel.id) {
            Some(known) => {
                // What does not come from a name cannot be left.
                let joined = known.joined && channel.joined;
                *known = Channel { joined, ..channel };
                true
            }
            None => self.0.push(channel).is_ok(),
        }
    }

    /// Leaves a channel that was joined.
    pub fn leave(&mut self, id: ChannelId) {
        self.0.retain(|c| c.id != id || !c.joined);
    }

    /// Names of the channels that were joined.
    pub fn joined(&self) -> Joined {
        let joined = self.0.iter().filter(|c| c.joined);
        joined.take(MAX_JOINED).map(|c| c.name.clone()).collect()
    }

    /// Leaves all joined channels and joins these.
    pub fn set_joined(&mut self, names: &Joined) {
        self.0.retain(|c| !c.joined);
        for channel in names.iter().filter_map(|n| Channel::from_hashtag(n)) {
            self.add(channel);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(channels: &Channels) -> std::vec::Vec<&str> {
        channels.all().iter().map(Channel::name).collect()
    }

    #[test]
    fn a_name_makes_a_key() {
        let test = Channel::from_hashtag(" test ").unwrap();
        assert_eq!(test.name(), "#test");
        assert_eq!(Channel::from_hashtag("#test"), Some(test.clone()));
        // `printf '#test' | shasum -a 256`
        let expected = [0x9C, 0xD8, 0xFC, 0xF2];
        assert_eq!(test.key()[..4], expected);
        assert_eq!(test.key()[16..], [0; 16]);
        assert!(!format!("{test:?}").contains("key"));
        for name in ["", "#", "two words", &"x".repeat(32)] {
            assert_eq!(Channel::from_hashtag(name), None, "{name}");
        }
    }

    #[test]
    fn reads_the_channels_of_meshcore() {
        let mut entry = [0; Channel::FILE_ENTRY];
        assert_eq!(Channel::from_meshcore(&entry), None);
        entry[4..9].copy_from_slice(b"Harbo");
        assert_eq!(Channel::from_meshcore(&entry), None, "no key");
        entry[36..52].fill(7);
        let short = Channel::from_meshcore(&entry).unwrap();
        assert_eq!((short.name(), short.is_joined()), ("Harbo", false));
        assert_eq!(short.hash(), Sha256::digest([7; 16])[0]);
        entry[52..68].fill(7);
        let long = Channel::from_meshcore(&entry).unwrap();
        assert_eq!(long.hash(), Sha256::digest([7; 32])[0]);
    }

    #[test]
    fn only_joined_channels_can_be_left() {
        let mut channels = Channels::default();
        assert_eq!(names(&channels), ["Public", "#test"]);
        channels.leave(Channel::public().id());
        channels.set_joined(&["#a", "#b"].map(|n| n.chars().collect()).into());
        assert_eq!(names(&channels), ["Public", "#a", "#b"]);
        channels.leave(Channel::from_hashtag("a").unwrap().id());
        assert_eq!(channels.joined(), ["#b"]);
        // The same channel from the file of MeshCore stays.
        let mut fixed = Channel::from_hashtag("b").unwrap();
        fixed.joined = false;
        assert!(channels.add(fixed.clone()));
        channels.leave(fixed.id());
        channels.set_joined(&["#b"].map(|n| n.chars().collect()).into());
        assert_eq!(names(&channels), ["Public", "#b"]);
        assert!(channels.joined().is_empty());
    }
}
