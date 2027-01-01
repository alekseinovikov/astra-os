//! Takes over what MeshCore left in the flash of the device: the keys of the node, the
//! name of its owner, the contacts and the channels.
//!
//! This happens once. The files are erased only after everything is in the [`Book`] and
//! was compared, and after that is noted there. Whenever the power fails, the next start
//! goes on from there. The keys are never logged.

use std::{error::Error, ffi::CStr, fs, io, thread, time::Duration};

use astra_mesh::{BOOK_VERSION, Channel, Contact, Identity, OwnerRecord, contact_time, owner_name};
use esp_idf_svc::sys::{
    EspError, esp, esp_partition_erase_range, esp_partition_find_first,
    esp_partition_subtype_t_ESP_PARTITION_SUBTYPE_ANY,
    esp_partition_type_t_ESP_PARTITION_TYPE_DATA, esp_vfs_spiffs_conf_t, esp_vfs_spiffs_register,
    esp_vfs_spiffs_unregister,
};

use crate::book::{Book, Import};

/// Name in `partitions.csv`.
const PARTITION: &CStr = c"data";
const FILES: &str = "/meshcore";
/// Erased at once. Other threads can use the flash in between.
const ERASE_STEP: usize = 64 * 1024;

/// The files can be read while this exists. `MountedSpiffs` of esp-idf-svc 0.54.2
/// panics when it is dropped, because it passes the path instead of the partition.
struct Mounted;

impl Mounted {
    fn new() -> Result<Self, EspError> {
        let config = esp_vfs_spiffs_conf_t {
            base_path: c"/meshcore".as_ptr(),
            partition_label: PARTITION.as_ptr(),
            max_files: 2,
            format_if_mount_failed: false,
        };
        // SAFETY: The function copies what it needs, and the strings are static.
        esp!(unsafe { esp_vfs_spiffs_register(&config) })?;
        Ok(Self)
    }
}

impl Drop for Mounted {
    fn drop(&mut self) {
        // SAFETY: The name is a valid C string. All files are closed by now.
        if let Err(error) = esp!(unsafe { esp_vfs_spiffs_unregister(PARTITION.as_ptr()) }) {
            log::warn!("files of MeshCore stay mounted: {error}");
        }
    }
}

/// Imports the files if that has not happened yet, and erases them. Failures are logged,
/// and the next start tries again.
pub fn import_once(book: &Book) {
    if let Err(error) = import(book) {
        log::error!("import from MeshCore: {error}");
    }
}

fn import(book: &Book) -> Result<(), Box<dyn Error>> {
    if book.import()? == Import::Open {
        if !copy(book)? {
            return Ok(());
        }
        book.set_import(Import::Copied)?;
    }
    if book.import()? == Import::Copied {
        // Asked again, since this may be another start.
        if !book.is_complete()? {
            return Err("the copy is not complete, so the files stay".into());
        }
        erase()?;
        book.set_import(Import::Done)?;
        log::info!("import: the files of MeshCore are erased");
    }
    Ok(())
}

/// Copies everything into the book. Returns `false` if there is nothing to copy.
fn copy(book: &Book) -> Result<bool, Box<dyn Error>> {
    // Without files, the partition cannot be mounted, and stays as it is.
    let _mounted = match Mounted::new() {
        Ok(mounted) => mounted,
        Err(error) => {
            log::info!("nothing to import: {error}");
            return Ok(false);
        }
    };
    let Some(mut keys) = read("identity/_main.id")? else {
        return Ok(false);
    };
    let identity = Identity::from_bytes(&keys);
    keys.fill(0);
    let identity = identity.ok_or("the keys are damaged")?;
    let name = read("prefs.json")?.and_then(|p| owner_name(&p));

    let file = read("contacts3")?.unwrap_or_default();
    let (entries, _) = file.as_chunks::<{ Contact::FILE_ENTRY }>();
    // The phone sets the clock of MeshCore, so this time has passed.
    let past = entries.iter().map(contact_time).max().unwrap_or(0);
    let mut contacts = vec![BOOK_VERSION];
    for contact in entries.iter().filter_map(Contact::from_meshcore) {
        contacts.extend(contact.to_bytes());
    }
    let file = read("channels2")?.unwrap_or_default();
    let (entries, _) = file.as_chunks::<{ Channel::FILE_ENTRY }>();
    let mut channels = vec![BOOK_VERSION];
    for channel in entries.iter().filter_map(Channel::from_meshcore) {
        channels.extend(channel.to_bytes());
    }
    let owner = OwnerRecord {
        identity,
        name: name.unwrap_or_default(),
        past,
    };
    if !book.store(&owner, &contacts, &channels)? {
        return Err("the copy differs, so the files stay".into());
    }
    log::info!(
        "import: {} contacts and {} channels copied",
        contacts.len() / Contact::SIZE,
        channels.len() / Channel::SIZE
    );
    Ok(true)
}

/// Erases the whole partition, which takes some seconds.
fn erase() -> Result<(), EspError> {
    // SAFETY: The name is a valid C string. The result is null or valid for ever.
    let partition = unsafe {
        esp_partition_find_first(
            esp_partition_type_t_ESP_PARTITION_TYPE_DATA,
            esp_partition_subtype_t_ESP_PARTITION_SUBTYPE_ANY,
            PARTITION.as_ptr(),
        )
        .as_ref()
    };
    let Some(partition) = partition else {
        return Ok(());
    };
    for offset in (0..partition.size as usize).step_by(ERASE_STEP) {
        let size = ERASE_STEP.min(partition.size as usize - offset);
        // SAFETY: The partition is valid, and nothing has its files open.
        esp!(unsafe { esp_partition_erase_range(partition, offset, size) })?;
        thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}

/// Reads a file. `None` if it does not exist.
fn read(name: &str) -> io::Result<Option<Vec<u8>>> {
    match fs::read(format!("{FILES}/{name}")) {
        Ok(data) => Ok(Some(data)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}
