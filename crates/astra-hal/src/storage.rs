//! Persistent storage contract.

/// Why a storage operation failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StorageError {
    /// There is no storage, or it was removed.
    Unavailable,
    /// The document does not fit.
    TooLarge,
    /// The medium reported an error.
    Io,
}

/// Stores small named documents, each replaced as a whole.
///
/// Names consist of lowercase letters, digits, `.` and `-`.
pub trait Storage {
    /// Whether documents can be stored at all.
    fn is_available(&self) -> bool;

    /// Reads a document into `buffer` and returns its length, or `None` if it
    /// does not exist.
    fn read(&mut self, name: &str, buffer: &mut [u8]) -> Result<Option<usize>, StorageError>;

    /// Replaces a document. After a power loss, either the old or the new
    /// version must be readable, but never a mixture.
    fn write(&mut self, name: &str, data: &[u8]) -> Result<(), StorageError>;

    /// Moves an unreadable document out of the way, keeping it for recovery.
    /// Reading it afterwards returns `None`.
    fn set_aside(&mut self, name: &str) -> Result<(), StorageError>;
}

/// A platform without persistent storage.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoStorage;

impl Storage for NoStorage {
    fn is_available(&self) -> bool {
        false
    }

    fn read(&mut self, _: &str, _: &mut [u8]) -> Result<Option<usize>, StorageError> {
        Err(StorageError::Unavailable)
    }

    fn write(&mut self, _: &str, _: &[u8]) -> Result<(), StorageError> {
        Err(StorageError::Unavailable)
    }

    fn set_aside(&mut self, _: &str) -> Result<(), StorageError> {
        Err(StorageError::Unavailable)
    }
}
