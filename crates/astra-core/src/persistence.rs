use core::time::Duration;

use astra_hal::{
    storage::{Storage, StorageError},
    time::Timestamp,
};
use astra_sdk::state::{STATE_CAPACITY, StateError, StateReader, StateWriter};

use crate::MAX_APPS;

/// Slot of the system itself, behind those of the applications.
pub(crate) const SYSTEM: usize = MAX_APPS;
/// Slot of the messages on the mesh.
pub(crate) const HISTORY: usize = MAX_APPS + 1;

/// Saving starts when there was no change for this long, ...
const QUIET: Duration = Duration::from_secs(2);
/// ... but not later than this after the first unsaved change.
const LONGEST_DELAY: Duration = Duration::from_secs(30);
/// Pause after a failed attempt.
const RETRY: Duration = Duration::from_secs(30);

// Document layout, little-endian:
//   0  magic "AD"
//   2  layout version
//   3  state version, chosen by the application
//   4  CRC-32 of byte 3 and the state
//   8  state
const HEADER: usize = 8;
const MAGIC: [u8; 3] = [b'A', b'D', 1];

#[derive(Clone, Copy, Debug)]
struct Pending {
    since: Timestamp,
    due: Timestamp,
}

#[derive(Clone, Copy, Debug, Default)]
struct Slot {
    pending: Option<Pending>,
    /// Stored data could be neither read nor set aside. Writing would
    /// destroy it.
    blocked: bool,
    /// The last attempt to save failed, and the user knows.
    failed: bool,
}

/// Decides when state is written and guards the document format.
pub(crate) struct Persistence<S> {
    storage: S,
    slots: [Slot; HISTORY + 1],
    buffer: [u8; HEADER + STATE_CAPACITY],
}

impl<S: Storage> Persistence<S> {
    pub fn new(storage: S) -> Self {
        Self {
            storage,
            slots: [Slot::default(); HISTORY + 1],
            buffer: [0; HEADER + STATE_CAPACITY],
        }
    }

    pub fn is_available(&self) -> bool {
        self.storage.is_available()
    }

    pub fn into_storage(self) -> S {
        self.storage
    }

    /// Passes stored state to `restore`. Data that is damaged or rejected is
    /// set aside, so that the next save does not destroy it.
    pub fn load(
        &mut self,
        slot: usize,
        name: &str,
        restore: impl FnOnce(u8, &mut StateReader<'_>) -> Result<(), StateError>,
    ) -> Result<(), StorageError> {
        if !self.is_available() {
            return Ok(());
        }
        let result = match self.storage.read(name, &mut self.buffer) {
            Ok(None) => return Ok(()),
            Ok(Some(length)) => {
                let restored = open(self.buffer.get(..length).unwrap_or_default())
                    .and_then(|(version, state)| restore(version, &mut StateReader::new(state)));
                if restored.is_ok() {
                    return Ok(());
                }
                Err(StorageError::Io)
            }
            Err(StorageError::TooLarge) => Err(StorageError::TooLarge),
            Err(error) => {
                // The data may be fine, so it is left where it is.
                self.slots[slot].blocked = true;
                return Err(error);
            }
        };
        self.slots[slot].blocked = self.storage.set_aside(name).is_err();
        result
    }

    /// Notes that the state changed.
    pub fn mark(&mut self, slot: usize, now: Timestamp) {
        if !self.is_available() || self.slots[slot].blocked {
            return;
        }
        let pending = &mut self.slots[slot].pending;
        let since = pending.map_or(now, |p| p.since);
        let due = (now + QUIET).min(since + LONGEST_DELAY);
        // While retrying after an error, keep the longer pause.
        let due = pending
            .filter(|_| self.slots[slot].failed)
            .map_or(due, |p| p.due);
        self.slots[slot].pending = Some(Pending { since, due });
    }

    /// Whether there is something to save.
    pub fn is_pending(&self, slot: usize) -> bool {
        self.slots[slot].pending.is_some()
    }

    /// Whether the last attempt to save worked.
    pub fn is_saved(&self, slot: usize) -> bool {
        !self.slots[slot].failed
    }

    /// Makes unsaved state due immediately.
    pub fn hurry(&mut self, slot: usize, now: Timestamp) {
        if let Some(pending) = &mut self.slots[slot].pending {
            pending.due = now;
        }
    }

    pub fn next_deadline(&self) -> Option<Timestamp> {
        self.slots
            .iter()
            .filter_map(|s| s.pending.map(|p| p.due))
            .min()
    }

    /// The first slot that has to be saved now.
    pub fn due(&self, now: Timestamp) -> Option<usize> {
        self.slots
            .iter()
            .position(|s| s.pending.is_some_and(|p| p.due <= now))
    }

    /// Saves the state written by `save`. Returns `false` when the user has to
    /// be told that saving failed, which is only the first time in a row.
    pub fn store(
        &mut self,
        slot: usize,
        name: &str,
        version: u8,
        now: Timestamp,
        save: impl FnOnce(&mut StateWriter<'_>) -> Result<(), StateError>,
    ) -> bool {
        let saved = seal(&mut self.buffer, version, save)
            .is_ok_and(|length| self.storage.write(name, &self.buffer[..length]).is_ok());
        let slot = &mut self.slots[slot];
        if saved {
            *slot = Slot::default();
            return true;
        }
        let due = now + RETRY;
        slot.pending = Some(Pending { since: now, due });
        core::mem::replace(&mut slot.failed, true)
    }
}

/// Writes a document into `buffer` and returns its length.
fn seal(
    buffer: &mut [u8],
    version: u8,
    save: impl FnOnce(&mut StateWriter<'_>) -> Result<(), StateError>,
) -> Result<usize, StateError> {
    let (header, state) = buffer.split_at_mut(HEADER);
    let mut writer = StateWriter::new(state);
    save(&mut writer)?;
    let length = writer.len();
    header[..3].copy_from_slice(&MAGIC);
    header[3] = version;
    let checksum = crc32(version, &state[..length]);
    header[4..].copy_from_slice(&checksum.to_le_bytes());
    Ok(HEADER + length)
}

/// Checks a document and returns the state version and the state.
fn open(document: &[u8]) -> Result<(u8, &[u8]), StateError> {
    let (header, state) = document.split_at_checked(HEADER).ok_or(StateError)?;
    let version = header[3];
    let valid = header[..3] == MAGIC && header[4..] == crc32(version, state).to_le_bytes();
    valid.then_some((version, state)).ok_or(StateError)
}

/// CRC-32 (IEEE) without a table: documents are small and written rarely.
fn crc32(version: u8, data: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for byte in core::iter::once(&version).chain(data) {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xEDB8_8320 & (crc & 1).wrapping_neg());
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksum_matches_the_standard() {
        assert_eq!(crc32(b'1', b"23456789"), 0xCBF4_3926);
    }

    #[test]
    fn any_single_damaged_byte_is_detected() {
        let mut buffer = [0; 32];
        let length = seal(&mut buffer, 3, |out| out.str("hello")).unwrap();
        assert_eq!(open(&buffer[..length]), Ok((3, &b"\x05\0hello"[..])));
        for i in 0..length {
            let mut damaged = buffer;
            damaged[i] ^= 0x10;
            assert_eq!(open(&damaged[..length]), Err(StateError), "byte {i}");
            assert_eq!(open(&buffer[..i]), Err(StateError), "cut at {i}");
        }
    }

    #[test]
    fn oversized_state_is_an_error() {
        let result = seal(&mut [0; 12], 0, |out| out.str("too long"));
        assert_eq!(result, Err(StateError));
    }
}
