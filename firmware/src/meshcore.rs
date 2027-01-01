//! What MeshCore left in the flash of the device: the keys of the node, the name of
//! its owner, and the contacts.
//!
//! The files are used where they are and never changed. The partition is marked as
//! read-only, so ESP-IDF refuses to write to it. The keys are never logged.

use std::{ffi::CStr, fs, io};

use astra_mesh::{Contact, Decoder, Identity, owner_name};
use esp_idf_svc::sys::{
    EspError, esp, esp_vfs_spiffs_conf_t, esp_vfs_spiffs_register, esp_vfs_spiffs_unregister,
};
use heapless::String;

/// Name in `partitions.csv`.
const PARTITION: &CStr = c"meshcore";
const FILES: &str = "/meshcore";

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

/// Lets the decoder read messages to the owner. Returns the name of the owner,
/// possibly empty, or `None` if there are no keys.
pub fn load(decoder: &mut Decoder) -> Option<String<32>> {
    let _mounted = match Mounted::new() {
        Ok(mounted) => mounted,
        Err(error) => {
            log::info!("no files of MeshCore: {error}");
            return None;
        }
    };
    let mut keys = match read("identity/_main.id") {
        Ok(keys) => keys,
        Err(error) => {
            log::warn!("no keys of MeshCore: {error}");
            return None;
        }
    };
    let identity = Identity::from_meshcore(&keys);
    keys.fill(0);
    let Some(identity) = identity else {
        log::error!("the keys of MeshCore are damaged");
        return None;
    };
    decoder.set_identity(identity);

    match read("contacts3") {
        Ok(contacts) => {
            let (entries, _) = contacts.as_chunks::<{ Contact::FILE_ENTRY }>();
            let read = entries.iter().filter_map(Contact::from_meshcore);
            let left_out = read.filter(|c| !decoder.add_contact(c.clone())).count();
            let known = decoder.contacts().len();
            log::info!("MeshCore: keys and {known} contacts, {left_out} left out");
        }
        Err(error) => log::warn!("no contacts of MeshCore: {error}"),
    }
    let name = read("prefs.json").ok().and_then(|p| owner_name(&p));
    Some(name.unwrap_or_default())
}

fn read(name: &str) -> io::Result<Vec<u8>> {
    fs::read(format!("{FILES}/{name}"))
}
