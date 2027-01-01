//! Who the owner is, the contacts, and the channels with a secret key, in the flash.
//!
//! The contents are in the format of `astra_mesh`. Nothing of them is logged.

use astra_mesh::{
    BOOK_VERSION, Contact, OwnerRecord, Station, read_channels, read_contacts, write_contacts,
};
use esp_idf_svc::{nvs::EspCustomNvs, sys::EspError};
use heapless::String;

use crate::storage::Partition;

const OWNER: &str = "owner";
const CONTACTS: &str = "contacts";
const CHANNELS: &str = "channels";
const IMPORT: &str = "import";
const ANNOUNCED: &str = "announced";

/// How far the import from MeshCore got.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Import {
    /// Nothing was imported.
    Open,
    /// Everything is in the book and was compared. The files can be erased.
    Copied,
    /// The files are erased, and the partition belongs to Astra OS.
    Done,
}

/// The stored data.
pub struct Book(EspCustomNvs);

impl Book {
    /// Opens the book. A failure is logged.
    pub fn new(partition: Partition) -> Option<Self> {
        let nvs = EspCustomNvs::new(partition, "mesh", true);
        nvs.inspect_err(|e| log::error!("no book: {e}"))
            .ok()
            .map(Self)
    }

    /// How far the import got.
    pub fn import(&self) -> Result<Import, EspError> {
        Ok(match self.0.get_u8(IMPORT)? {
            None => Import::Open,
            Some(1) => Import::Copied,
            // Also what a later version may write. Nothing must be erased then.
            Some(_) => Import::Done,
        })
    }

    /// Notes how far the import got.
    pub fn set_import(&self, import: Import) -> Result<(), EspError> {
        let value = match import {
            Import::Open => return self.0.remove(IMPORT).map(drop),
            Import::Copied => 1,
            Import::Done => 2,
        };
        self.0.set_u8(IMPORT, value)
    }

    /// Stores everything and compares it with what can be read back. Returns whether
    /// it is the same. The two lists are documents of `astra_mesh`.
    pub fn store(
        &self,
        owner: &OwnerRecord,
        contacts: &[u8],
        channels: &[u8],
    ) -> Result<bool, EspError> {
        let mut record = owner.to_bytes();
        let parts = [
            (CONTACTS, contacts),
            (CHANNELS, channels),
            (OWNER, &record[..]),
        ];
        let mut same = true;
        for (key, data) in parts {
            self.0.set_blob(key, data)?;
            same &= self.read(key)?.as_deref() == Some(data);
        }
        same &= read_contacts(contacts).is_some() && read_channels(channels).is_some();
        same &= OwnerRecord::from_bytes(&record).is_some();
        record.fill(0);
        Ok(same)
    }

    /// Notes the Unix time in the latest announcement. A failure is logged.
    pub fn set_announced(&self, time: u32) {
        if let Err(error) = self.0.set_u32(ANNOUNCED, time) {
            log::error!("announcement not noted: {error}");
        }
    }

    /// Whether there is an owner. Also `true` if that cannot be read, so that nobody is
    /// replaced by mistake.
    pub fn has_owner(&self) -> bool {
        !matches!(self.0.blob_len(OWNER), Ok(None))
    }

    /// Stores a new owner who knows nobody yet.
    pub fn create(&self, owner: &OwnerRecord) -> Result<(), EspError> {
        // Files of MeshCore that could not be imported must not replace the owner later.
        self.set_import(Import::Done)?;
        self.save_contacts(&[])?;
        self.0.set_blob(CHANNELS, &[BOOK_VERSION])?;
        let mut record = owner.to_bytes();
        let result = self.0.set_blob(OWNER, &record);
        record.fill(0);
        result
    }

    /// Changes the name of the owner.
    pub fn rename(&self, name: String<32>) -> Result<(), EspError> {
        let Some(mut record) = self.read(OWNER)? else {
            return Ok(());
        };
        let owner = OwnerRecord::from_bytes(&record);
        record.fill(0);
        let Some(owner) = owner else {
            return Ok(());
        };
        let mut record = OwnerRecord { name, ..owner }.to_bytes();
        let result = self.0.set_blob(OWNER, &record);
        record.fill(0);
        result
    }

    /// Replaces the contacts.
    pub fn save_contacts(&self, contacts: &[Contact]) -> Result<(), EspError> {
        let mut document = Vec::with_capacity(1 + contacts.len() * Contact::SIZE);
        write_contacts(contacts, |bytes| document.extend_from_slice(bytes));
        self.0.set_blob(CONTACTS, &document)
    }

    /// Whether the owner, the contacts and the channels can be read.
    pub fn is_complete(&self) -> Result<bool, EspError> {
        let owner = self.read(OWNER)?;
        let contacts = self.read(CONTACTS)?;
        let channels = self.read(CHANNELS)?;
        Ok(owner.is_some_and(|o| OwnerRecord::from_bytes(&o).is_some())
            && contacts.is_some_and(|c| read_contacts(&c).is_some())
            && channels.is_some_and(|c| read_channels(&c).is_some()))
    }

    /// Lets the station act for the owner. Returns the name of the owner, possibly
    /// empty, or `None` if there is none.
    pub fn load(&self, station: &mut Station) -> Option<String<32>> {
        let read = |key| {
            let result = self.read(key);
            result
                .inspect_err(|e| log::error!("{key} cannot be read: {e}"))
                .ok()
                .flatten()
        };
        let mut record = read(OWNER)?;
        let owner = OwnerRecord::from_bytes(&record);
        record.fill(0);
        let Some(owner) = owner else {
            log::error!("the record of the owner is damaged");
            return None;
        };
        // The next announcement has to be later than the one before.
        let announced = self.0.get_u32(ANNOUNCED).ok().flatten().unwrap_or(0);
        station.set_past(owner.past.max(announced.saturating_add(1)));
        let decoder = &mut station.decoder;
        decoder.set_identity(owner.identity, owner.name.clone());

        let mut left_out = 0;
        let contacts = read(CONTACTS).unwrap_or_default();
        for contact in read_contacts(&contacts).into_iter().flatten() {
            left_out += usize::from(!decoder.add_contact(contact));
        }
        let channels = read(CHANNELS).unwrap_or_default();
        for channel in read_channels(&channels).into_iter().flatten() {
            left_out += usize::from(!decoder.channels.add(channel));
        }
        log::info!(
            "book: {} contacts and {} channels with #test, {left_out} left out",
            decoder.contacts().len(),
            decoder.channels.all().len()
        );
        Some(owner.name)
    }

    fn read(&self, key: &str) -> Result<Option<Vec<u8>>, EspError> {
        let Some(length) = self.0.blob_len(key)? else {
            return Ok(None);
        };
        let mut data = vec![0; length];
        let length = self.0.get_blob(key, &mut data)?.map(<[u8]>::len);
        Ok(length.map(|length| {
            data.truncate(length);
            data
        }))
    }
}
