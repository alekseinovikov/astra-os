use core::fmt;

use ed25519_dalek::{
    SigningKey, VerifyingKey,
    hazmat::{ExpandedSecretKey, raw_sign},
};
use heapless::{String, Vec};
use sha2::{Digest, Sha256, Sha512};

use crate::compose::confirmation;
use crate::payload::{Addressee, KEY, Message, NodeKind, Unreadable, clean, open, read_text};

/// Contacts whose messages can be read.
pub const MAX_CONTACTS: usize = 128;

/// The base point of Ed25519, encoded like a public key.
const BASE_POINT: [u8; KEY] = {
    let mut point = [0x66; KEY];
    point[0] = 0x58;
    point
};

/// Keys of the owner's node. With them, messages to the owner can be read.
///
/// The private key never leaves this type, and `Debug` does not show it.
#[derive(Clone)]
pub struct Identity {
    public: [u8; KEY],
    /// First half of the private key.
    private: [u8; KEY],
    /// The other half, for signing.
    signing: [u8; KEY],
}

impl fmt::Debug for Identity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Identity").finish_non_exhaustive()
    }
}

impl Identity {
    /// Size of the keys as bytes, also in the file `_main.id` of MeshCore.
    pub const SIZE: usize = 3 * KEY;

    /// Reads the public key and then the private key. `None` if the two do not belong
    /// together.
    pub fn from_bytes(file: &[u8]) -> Option<Self> {
        let (public, rest) = file.split_first_chunk::<KEY>()?;
        let (private, _) = rest.split_first_chunk::<KEY>()?;
        let signing = rest.get(KEY..)?.first_chunk::<KEY>()?;
        let identity = Self {
            public: *public,
            private: *private,
            signing: *signing,
        };
        let own = VerifyingKey::from_bytes(public).ok()?.to_montgomery();
        (identity.shared_key(&BASE_POINT)? == own.to_bytes()).then_some(identity)
    }

    /// Makes new keys. The seed has to be random and secret, and must not be used for
    /// anything else.
    pub fn generate(seed: &[u8; KEY]) -> Self {
        let mut seed = *seed;
        loop {
            let hash: [u8; 2 * KEY] = Sha512::digest(seed).into();
            let mut identity = Self {
                public: SigningKey::from_bytes(&seed).verifying_key().to_bytes(),
                private: [0; KEY],
                signing: [0; KEY],
            };
            identity.private.copy_from_slice(&hash[..KEY]);
            identity.signing.copy_from_slice(&hash[KEY..]);
            identity.private[0] &= 0xF8;
            identity.private[KEY - 1] = identity.private[KEY - 1] & 0x3F | 0x40;
            // MeshCore reserves these two first bytes.
            if !matches!(identity.public[0], 0x00 | 0xFF) {
                return identity;
            }
            seed = Sha256::digest(seed).into();
        }
    }

    /// The keys, to store them. Never log or send these bytes.
    pub fn to_bytes(&self) -> [u8; Self::SIZE] {
        let mut bytes = [0; Self::SIZE];
        let halves = [&self.public, &self.private, &self.signing];
        for (part, half) in bytes.as_chunks_mut::<KEY>().0.iter_mut().zip(halves) {
            *part = *half;
        }
        bytes
    }

    /// Signs an advert. MeshCore stores the private key after hashing, so the usual
    /// functions, which start with the seed, cannot be used.
    pub(crate) fn sign(&self, message: &[u8]) -> Option<[u8; 64]> {
        let mut private = [0; 64];
        private[..KEY].copy_from_slice(&self.private);
        private[KEY..].copy_from_slice(&self.signing);
        let private = ExpandedSecretKey::from_bytes(&private);
        // Signing with a foreign public key would reveal the private one.
        // `from_bytes` has checked that they belong together.
        let public = VerifyingKey::from_bytes(&self.public).ok()?;
        Some(raw_sign::<Sha512>(&private, message, &public).to_bytes())
    }

    pub(crate) fn public(&self) -> &[u8; KEY] {
        &self.public
    }

    /// The key that only this node and the other one can calculate.
    pub(crate) fn shared_key(&self, other: &[u8; KEY]) -> Option<[u8; KEY]> {
        let point = VerifyingKey::from_bytes(other).ok()?.to_montgomery();
        let shared = point.mul_clamped(self.private).to_bytes();
        // Some invalid public keys lead to zero, which everybody knows.
        (shared != [0; KEY]).then_some(shared)
    }
}

/// Somebody whose messages can be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Contact {
    /// Public key.
    pub key: [u8; KEY],
    /// Name, possibly empty.
    pub name: String<32>,
    /// What the node is. Only a person can be written to.
    pub kind: NodeKind,
}

impl Contact {
    /// Size of an entry in the file `contacts3` of MeshCore.
    pub const FILE_ENTRY: usize = 152;

    /// Reads an entry of the file. `None` for an empty one.
    pub fn from_meshcore(entry: &[u8; Self::FILE_ENTRY]) -> Option<Self> {
        let (key, rest) = entry.split_first_chunk::<KEY>()?;
        let (name, _) = rest.split_first_chunk::<32>()?;
        let name = name.split(|b| *b == 0).next().unwrap_or_default();
        (*key != [0; KEY]).then(|| Self {
            key: *key,
            name: clean(name),
            kind: NodeKind::from_number(entry[64]),
        })
    }
}

/// Finds the latest time at which MeshCore changed a contact, in Unix time.
pub fn contact_time(entry: &[u8; Contact::FILE_ENTRY]) -> u32 {
    u32::from_le_bytes([entry[140], entry[141], entry[142], entry[143]])
}

/// Finds the name of the owner in `prefs.json` of MeshCore, which looks like
/// `{name:"Alex",lat:0,...`.
pub fn owner_name(prefs: &[u8]) -> Option<String<32>> {
    const FIELD: &[u8] = b"name:\"";
    // JSON proper would have the field name in quotes.
    let start = prefs
        .windows(FIELD.len())
        .position(|w| w == FIELD)
        .map(|at| at + FIELD.len())?;
    let name = prefs[start..].split(|b| *b == b'"').next()?;
    let name = clean(name);
    (!name.is_empty()).then_some(name)
}

/// The owner of the device and whom the owner knows.
#[derive(Clone, Debug)]
pub(crate) struct Owner {
    pub identity: Identity,
    /// Name that others see in the public channel.
    pub name: String<32>,
    pub contacts: Vec<Contact, MAX_CONTACTS>,
}

/// A text that was decrypted.
pub(crate) struct Opened {
    /// Key of the sender.
    pub sender: [u8; KEY],
    pub message: Message,
    /// The code that confirms it, if the sender expects one, and the attempt.
    pub confirmation: Option<([u8; 4], u8)>,
}

impl Owner {
    /// Decrypts what follows the addresses of a packet to the owner. Returns the
    /// contact who sent it, and the content.
    pub fn open(&self, payload: &[u8]) -> Result<(&Contact, Vec<u8, 192>), Unreadable> {
        let (&[to, from], sealed) = payload
            .split_first_chunk::<2>()
            .ok_or(Unreadable::Damaged)?;
        // One byte of a key fits many nodes. The code tells whether it is right.
        if to != self.identity.public[0] {
            return Err(Unreadable::NotForUs);
        }
        for contact in self.contacts.iter().filter(|c| c.key[0] == from) {
            let Some(key) = self.identity.shared_key(&contact.key) else {
                continue;
            };
            match open(&key, sealed) {
                Ok(plain) => return Ok((contact, plain)),
                Err(Unreadable::NotForUs) => {}
                Err(Unreadable::Damaged) => return Err(Unreadable::Damaged),
            }
        }
        Err(Unreadable::NotForUs)
    }

    /// Reads the payload of a direct text.
    pub fn read(&self, payload: &[u8]) -> Result<Opened, Unreadable> {
        let (contact, plain) = self.open(payload)?;
        let (time, text) = read_text(&plain)?;
        let confirmation = plain
            .first_chunk::<5>()
            // What a room passes on is confirmed in another way.
            .filter(|head| head[4] >> 2 == 0)
            .map(|head| (confirmation(head, text, &contact.key), head[4] & 3));
        Ok(Opened {
            sender: contact.key,
            message: Message {
                to: Addressee::Owner,
                time,
                sender: contact.name.clone(),
                key: Some(contact.key),
                text: clean(text),
            },
            confirmation,
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The example of a private key in MeshCore, `LocalIdentity::validatePrivateKey`.
    /// It is public and belongs to nobody.
    const PRIVATE: &str = "7065e18fd9fabb70c1ed90dca19907de698c88b709ea146eafd93d9b830c7b60\
        c4681193c79bbc39945ba8064104bb618f8fd7a84a0af6f57033d6e8ddcd6471";
    const PUBLIC: &str = "1ec77175b0918ed206f9ae04ec136d6d5d4315bb26305427f645b492e9350c10";

    fn bytes(hex: &str) -> std::vec::Vec<u8> {
        (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
            .collect()
    }

    pub(crate) fn identity() -> Identity {
        Identity::from_bytes(&[bytes(PUBLIC), bytes(PRIVATE)].concat()).unwrap()
    }

    #[test]
    fn reads_the_keys_of_meshcore() {
        let file = [bytes(PUBLIC), bytes(PRIVATE)].concat();
        assert_eq!(file.len(), Identity::SIZE);
        let identity = Identity::from_bytes(&file).unwrap();
        assert_eq!(identity.public[..2], [0x1E, 0xC7]);
        assert_eq!(identity.to_bytes()[..], file, "nothing is lost");
        assert_eq!(format!("{identity:?}"), "Identity { .. }");
    }

    #[test]
    fn new_keys_are_valid_and_differ() {
        let mut first_bytes = std::collections::BTreeSet::new();
        // Enough to meet the reserved ones.
        for n in 0..2000_u32 {
            let mut seed = [7; KEY];
            seed[..4].copy_from_slice(&n.to_le_bytes());
            let identity = Identity::generate(&seed);
            first_bytes.insert(identity.public[0]);
            if n < 20 {
                let signature = identity.sign(b"text").unwrap();
                let key = VerifyingKey::from_bytes(identity.public()).unwrap();
                key.verify_strict(b"text", &signature.into()).unwrap();
                assert!(Identity::from_bytes(&identity.to_bytes()).is_some());
            }
        }
        assert!(first_bytes.len() > 200);
        assert!(!first_bytes.contains(&0) && !first_bytes.contains(&255));
    }

    #[test]
    fn keys_that_do_not_belong_together_are_refused() {
        let file = [bytes(PUBLIC), bytes(PRIVATE)].concat();
        for index in [0, 31, 33, 60] {
            let mut file = file.clone();
            file[index] ^= 0x10;
            assert!(Identity::from_bytes(&file).is_none(), "byte {index}");
        }
        assert!(Identity::from_bytes(&file[..95]).is_none());
        assert!(Identity::from_bytes(&[0xFF; 96]).is_none());
        assert!(Identity::from_bytes(&[0; 96]).is_none());
    }

    #[test]
    fn reads_the_contacts_of_meshcore() {
        let mut entry = [0; Contact::FILE_ENTRY];
        assert_eq!(Contact::from_meshcore(&entry), None);
        entry[..32].fill(7);
        entry[32..38].copy_from_slice("Мир".as_bytes());
        let contact = Contact::from_meshcore(&entry).unwrap();
        assert_eq!((contact.key, contact.name.as_str()), ([7; 32], "Мир"));
        assert_eq!(contact.kind, NodeKind::Other);
        entry[32..64].fill(b'x');
        entry[64] = 1;
        entry[140..144].copy_from_slice(&1_798_761_600_u32.to_le_bytes());
        assert_eq!(contact_time(&entry), 1_798_761_600);
        let contact = Contact::from_meshcore(&entry).unwrap();
        assert_eq!(contact.name.len(), 32, "no zero at the end");
        assert_eq!(contact.kind, NodeKind::Chat);
    }

    #[test]
    fn finds_the_name_of_the_owner() {
        let name = |prefs: &str| owner_name(prefs.as_bytes());
        assert_eq!(name("{name:\"Алекс 1\",lat:0.0}").unwrap(), "Алекс 1");
        for prefs in ["", "{}", "{name:\"\",lat:0}", "{lat:0}"] {
            assert_eq!(name(prefs), None, "{prefs}");
        }
    }
}
