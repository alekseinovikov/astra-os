//! The format in which Astra OS keeps the owner, the contacts and the channels.
//!
//! The owner is one record. Contacts and channels are documents: a version and then
//! entries of a fixed size. A name is stored with its length, filled up with zeros.

use heapless::String;

use crate::{
    Channel, Contact, Identity, NodeKind,
    payload::{KEY, clean},
};

/// First byte of the record and of each document.
pub const BOOK_VERSION: u8 = 1;

const NAME: usize = 32;

/// Who the owner is.
#[derive(Clone, Debug)]
pub struct OwnerRecord {
    /// Keys of the node.
    pub identity: Identity,
    /// Name that others see, possibly empty.
    pub name: String<NAME>,
    /// A Unix time that has passed, for estimating the present.
    pub past: u32,
}

impl OwnerRecord {
    /// Size as bytes.
    pub const SIZE: usize = 5 + Identity::SIZE + 1 + NAME;

    /// Contains the private key. Never log or send these bytes.
    pub fn to_bytes(&self) -> [u8; Self::SIZE] {
        let mut bytes = [0; Self::SIZE];
        bytes[0] = BOOK_VERSION;
        bytes[1..5].copy_from_slice(&self.past.to_le_bytes());
        bytes[5..5 + Identity::SIZE].copy_from_slice(&self.identity.to_bytes());
        write_name(&mut bytes[5 + Identity::SIZE..], &self.name);
        bytes
    }

    /// `None` if the version is unknown or the keys do not belong together.
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let (version, rest) = bytes.split_first()?;
        let (past, rest) = rest.split_first_chunk::<4>()?;
        let (identity, name) = rest.split_first_chunk::<{ Identity::SIZE }>()?;
        (*version == BOOK_VERSION).then_some(())?;
        Some(Self {
            identity: Identity::from_bytes(identity)?,
            name: read_name(name)?,
            past: u32::from_le_bytes(*past),
        })
    }
}

impl Contact {
    /// Size of an entry.
    pub const SIZE: usize = KEY + 2 + NAME;

    /// An entry: the key, the kind and the name.
    pub fn to_bytes(&self) -> [u8; Self::SIZE] {
        let mut bytes = [0; Self::SIZE];
        bytes[..KEY].copy_from_slice(&self.key);
        bytes[KEY] = self.kind.number();
        write_name(&mut bytes[KEY + 1..], &self.name);
        bytes
    }

    fn from_bytes(bytes: &[u8; Self::SIZE]) -> Option<Self> {
        let (key, rest) = bytes.split_first_chunk::<KEY>()?;
        let (kind, name) = rest.split_first()?;
        Some(Self {
            key: *key,
            kind: NodeKind::from_number(*kind),
            name: read_name(name)?,
        })
    }
}

impl Channel {
    /// Size of an entry.
    pub const SIZE: usize = KEY + 1 + NAME;

    /// An entry: the key and the name. Never log these bytes.
    pub fn to_bytes(&self) -> [u8; Self::SIZE] {
        let mut bytes = [0; Self::SIZE];
        bytes[..KEY].copy_from_slice(self.key());
        write_name(&mut bytes[KEY..], self.name());
        bytes
    }

    fn from_bytes(bytes: &[u8; Self::SIZE]) -> Option<Self> {
        let (key, name) = bytes.split_first_chunk::<KEY>()?;
        Self::with_key(read_name(name)?, *key)
    }
}

/// Reads the contacts in a document. `None` if it is damaged or has another version.
pub fn read_contacts(document: &[u8]) -> Option<impl Iterator<Item = Contact>> {
    Some(entries(document)?.iter().filter_map(Contact::from_bytes))
}

/// Reads the channels in a document. `None` if it is damaged or has another version.
pub fn read_channels(document: &[u8]) -> Option<impl Iterator<Item = Channel>> {
    Some(entries(document)?.iter().filter_map(Channel::from_bytes))
}

/// Writes a document of contacts, piece by piece.
pub fn write_contacts(contacts: &[Contact], mut out: impl FnMut(&[u8])) {
    out(&[BOOK_VERSION]);
    contacts.iter().for_each(|c| out(&c.to_bytes()));
}

fn entries<const N: usize>(document: &[u8]) -> Option<&[[u8; N]]> {
    let (version, entries) = document.split_first()?;
    let (entries, rest) = entries.as_chunks::<N>();
    (*version == BOOK_VERSION && rest.is_empty()).then_some(entries)
}

fn write_name(out: &mut [u8], name: &str) {
    // A name has at most 32 bytes, so the length fits.
    out[0] = name.len() as u8;
    out[1..=name.len()].copy_from_slice(name.as_bytes());
}

fn read_name(bytes: &[u8]) -> Option<String<NAME>> {
    let (length, name) = bytes.split_first()?;
    Some(clean(name.get(..usize::from(*length))?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::direct::tests::identity;

    fn document(entries: &[&[u8]]) -> std::vec::Vec<u8> {
        [&[BOOK_VERSION], &entries.concat()[..]].concat()
    }

    #[test]
    fn the_owner_survives_with_the_whole_key() {
        let owner = OwnerRecord {
            identity: identity(),
            name: "Алекс".try_into().unwrap(),
            past: 1_800_000_000,
        };
        let mut bytes = owner.to_bytes();
        let read = OwnerRecord::from_bytes(&bytes).unwrap();
        assert_eq!((&*read.name, read.past), ("Алекс", owner.past));
        assert_eq!(read.identity.to_bytes(), owner.identity.to_bytes());
        assert!(OwnerRecord::from_bytes(&bytes[..100]).is_none());
        bytes[40] ^= 1;
        assert!(OwnerRecord::from_bytes(&bytes).is_none(), "damaged key");
        bytes[40] ^= 1;
        bytes[0] = 2;
        assert!(OwnerRecord::from_bytes(&bytes).is_none(), "version");
    }

    #[test]
    fn contacts_and_channels_survive() {
        let contacts = [
            (1, NodeKind::Chat, "Пётр"),
            (2, NodeKind::Repeater, ""),
            (3, NodeKind::Room, "12345678901234567890123456789012"),
            (4, NodeKind::Sensor, "x"),
        ]
        .map(|(key, kind, name)| Contact {
            key: [key; KEY],
            kind,
            name: name.try_into().unwrap(),
        });
        let mut stored = std::vec::Vec::new();
        write_contacts(&contacts, |bytes| stored.extend(bytes));
        assert!(read_contacts(&stored).unwrap().eq(contacts));
        stored.pop();
        assert!(read_contacts(&stored).is_none());
        assert!(read_contacts(&[]).is_none());

        let public = Channel::public();
        let stored = document(&[&public.to_bytes()]);
        assert!(read_channels(&stored).unwrap().eq([public]));
    }
}
