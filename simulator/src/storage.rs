//! Simulated persistent storage.

use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{ErrorKind, Write},
    path::PathBuf,
};

use astra_hal::storage::{Storage, StorageError};

/// Where the simulated device keeps its documents.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostStorage {
    /// The device has no storage.
    None,
    /// Kept in memory, for tests and scripts.
    Memory(BTreeMap<String, Vec<u8>>),
    /// One file per document in this directory, created when needed.
    Files(PathBuf),
}

impl HostStorage {
    /// Empty in-memory storage.
    pub const fn memory() -> Self {
        Self::Memory(BTreeMap::new())
    }
}

/// Suffix of documents that were set aside.
const DAMAGED: &str = "damaged";

/// Builds a file name, refusing anything that could leave the directory.
fn file_name(name: &str, suffix: &str) -> Result<String, StorageError> {
    let allowed = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || ".-".contains(c);
    if name.is_empty() || !name.chars().all(allowed) {
        return Err(StorageError::Io);
    }
    Ok(format!("{name}.{suffix}"))
}

fn io_error(_: std::io::Error) -> StorageError {
    StorageError::Io
}

impl Storage for HostStorage {
    fn is_available(&self) -> bool {
        *self != Self::None
    }

    fn read(&mut self, name: &str, buffer: &mut [u8]) -> Result<Option<usize>, StorageError> {
        let data = match self {
            Self::None => return Err(StorageError::Unavailable),
            Self::Memory(documents) => match documents.get(name) {
                Some(data) => data.clone(),
                None => return Ok(None),
            },
            Self::Files(directory) => match fs::read(directory.join(file_name(name, "bin")?)) {
                Ok(data) => data,
                Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
                Err(_) => return Err(StorageError::Io),
            },
        };
        let target = buffer.get_mut(..data.len()).ok_or(StorageError::TooLarge)?;
        target.copy_from_slice(&data);
        Ok(Some(data.len()))
    }

    fn write(&mut self, name: &str, data: &[u8]) -> Result<(), StorageError> {
        match self {
            Self::None => Err(StorageError::Unavailable),
            Self::Memory(documents) => {
                documents.insert(name.into(), data.into());
                Ok(())
            }
            Self::Files(directory) => {
                // Renaming replaces the old file in one step.
                let temporary = directory.join(file_name(name, "new")?);
                let target = directory.join(file_name(name, "bin")?);
                fs::create_dir_all(directory).map_err(io_error)?;
                let mut file = File::create(&temporary).map_err(io_error)?;
                file.write_all(data).map_err(io_error)?;
                file.sync_all().map_err(io_error)?;
                drop(file);
                fs::rename(temporary, target).map_err(io_error)
            }
        }
    }

    fn set_aside(&mut self, name: &str) -> Result<(), StorageError> {
        match self {
            Self::None => Err(StorageError::Unavailable),
            Self::Memory(documents) => {
                if let Some(data) = documents.remove(name) {
                    documents.insert(format!("{name}.{DAMAGED}"), data);
                }
                Ok(())
            }
            Self::Files(directory) => fs::rename(
                directory.join(file_name(name, "bin")?),
                directory.join(file_name(name, DAMAGED)?),
            )
            .map_err(io_error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_cannot_leave_the_directory() {
        for name in ["", "../x", "a/b", "a\\b", "C:x", "Upper"] {
            assert_eq!(file_name(name, "bin"), Err(StorageError::Io), "{name}");
        }
        assert_eq!(file_name("astra.notes", "bin").unwrap(), "astra.notes.bin");
    }
}
