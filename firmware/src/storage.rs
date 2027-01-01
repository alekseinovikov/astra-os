//! Saved state in a flash partition, managed by the NVS library of ESP-IDF.
//!
//! NVS spreads writes over the partition and replaces a value only after the
//! new one is complete.

use astra_hal::storage::{Storage, StorageError};
use esp_idf_svc::{
    nvs::{EspCustomNvs, EspCustomNvsPartition},
    sys::{EspError, esp, nvs_flash_init_partition},
};

const PARTITION: &str = "storage";
/// Longest key that NVS accepts.
const MAX_KEY: usize = 15;

struct Documents {
    current: EspCustomNvs,
    damaged: EspCustomNvs,
}

/// The opened partition. Parts of the system keep their data in it under different
/// names.
pub type Partition = EspCustomNvsPartition;

/// Documents in flash, or nothing if the partition cannot be used.
pub struct NvsStorage(Option<Documents>);

impl NvsStorage {
    /// Uses the partition, if there is one. A failure is logged.
    pub fn new(partition: Option<Partition>) -> Self {
        let documents = partition.map(|partition| {
            Ok::<_, EspError>(Documents {
                current: EspCustomNvs::new(partition.clone(), "state", true)?,
                damaged: EspCustomNvs::new(partition, "damaged", true)?,
            })
        });
        Self(documents.and_then(|d| d.inspect_err(|e| log::error!("no storage: {e}")).ok()))
    }

    fn documents(&self) -> Result<&Documents, StorageError> {
        self.0.as_ref().ok_or(StorageError::Unavailable)
    }
}

/// Opens the partition. A failure is logged and leaves it untouched.
pub fn open() -> Option<Partition> {
    let partition = take();
    partition
        .inspect_err(|e| log::error!("no storage: {e}"))
        .ok()
}

fn take() -> Result<Partition, EspError> {
    // `take` erases a partition that is full or has a newer format. Opening it
    // here first turns both cases into an error, and the data survives.
    // SAFETY: The name is a valid C string.
    esp!(unsafe { nvs_flash_init_partition(c"storage".as_ptr()) })?;
    EspCustomNvsPartition::take(PARTITION)
}

/// Shortens long names to a prefix and a hash. `#` never occurs in a name, so
/// the result cannot be equal to a short one.
fn key(name: &str) -> String {
    if name.len() <= MAX_KEY {
        return name.into();
    }
    // FNV-1a
    let hash = name.bytes().fold(0x811C_9DC5_u32, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    });
    let prefix: String = name.chars().take(MAX_KEY - 9).collect();
    format!("{prefix}#{hash:08x}")
}

fn io_error(error: EspError) -> StorageError {
    log::error!("storage: {error}");
    StorageError::Io
}

impl Storage for NvsStorage {
    fn is_available(&self) -> bool {
        self.0.is_some()
    }

    fn read(&mut self, name: &str, buffer: &mut [u8]) -> Result<Option<usize>, StorageError> {
        let documents = self.documents()?;
        let key = key(name);
        match documents.current.blob_len(&key).map_err(io_error)? {
            None => return Ok(None),
            Some(length) if length > buffer.len() => return Err(StorageError::TooLarge),
            Some(_) => {}
        }
        let data = documents.current.get_blob(&key, buffer).map_err(io_error)?;
        Ok(data.map(<[u8]>::len))
    }

    fn write(&mut self, name: &str, data: &[u8]) -> Result<(), StorageError> {
        let documents = self.documents()?;
        documents
            .current
            .set_blob(&key(name), data)
            .map_err(io_error)?;
        log::info!("saved {name}, {} bytes", data.len());
        Ok(())
    }

    fn set_aside(&mut self, name: &str) -> Result<(), StorageError> {
        let documents = self.documents()?;
        let key = key(name);
        let Some(length) = documents.current.blob_len(&key).map_err(io_error)? else {
            return Ok(());
        };
        let mut data = Vec::new();
        data.try_reserve_exact(length)
            .map_err(|_| StorageError::TooLarge)?;
        data.resize(length, 0);
        documents
            .current
            .get_blob(&key, &mut data)
            .map_err(io_error)?;
        documents.damaged.set_blob(&key, &data).map_err(io_error)?;
        documents.current.remove(&key).map_err(io_error)?;
        Ok(())
    }
}
