//! Reading and writing the saved state of an application.
//!
//! The format is a plain sequence of values without field names. When it
//! changes, raise [`Application::state_version`](crate::Application::state_version)
//! and keep reading the old one.

/// Largest state of one application in bytes.
pub const STATE_CAPACITY: usize = 4608;

/// The state is damaged, has an unknown version or does not fit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StateError;

/// Collects the state to be saved.
#[derive(Debug)]
pub struct StateWriter<'a> {
    buffer: &'a mut [u8],
    length: usize,
}

impl<'a> StateWriter<'a> {
    /// Creates a writer that fills `buffer` from the start.
    pub fn new(buffer: &'a mut [u8]) -> Self {
        Self { buffer, length: 0 }
    }

    /// Number of bytes written.
    pub fn len(&self) -> usize {
        self.length
    }

    /// Whether nothing was written.
    pub fn is_empty(&self) -> bool {
        self.length == 0
    }

    /// Writes raw bytes.
    pub fn bytes(&mut self, data: &[u8]) -> Result<(), StateError> {
        let end = self.length + data.len();
        let target = self.buffer.get_mut(self.length..end).ok_or(StateError)?;
        target.copy_from_slice(data);
        self.length = end;
        Ok(())
    }

    /// Writes one byte.
    pub fn u8(&mut self, value: u8) -> Result<(), StateError> {
        self.bytes(&[value])
    }

    /// Writes a number of two bytes.
    pub fn u16(&mut self, value: u16) -> Result<(), StateError> {
        self.bytes(&value.to_le_bytes())
    }

    /// Writes a number of four bytes.
    pub fn u32(&mut self, value: u32) -> Result<(), StateError> {
        self.bytes(&value.to_le_bytes())
    }

    /// Writes a string of at most 65,535 bytes.
    pub fn str(&mut self, value: &str) -> Result<(), StateError> {
        let length = u16::try_from(value.len()).map_err(|_| StateError)?;
        self.u16(length)?;
        self.bytes(value.as_bytes())
    }
}

/// Reads saved state in the order in which it was written.
#[derive(Debug)]
pub struct StateReader<'a>(&'a [u8]);

impl<'a> StateReader<'a> {
    /// Creates a reader.
    pub const fn new(data: &'a [u8]) -> Self {
        Self(data)
    }

    /// Reads raw bytes.
    pub fn bytes(&mut self, length: usize) -> Result<&'a [u8], StateError> {
        let (value, rest) = self.0.split_at_checked(length).ok_or(StateError)?;
        self.0 = rest;
        Ok(value)
    }

    /// Reads one byte.
    pub fn u8(&mut self) -> Result<u8, StateError> {
        self.array().map(|[value]| value)
    }

    /// Reads a number of two bytes.
    pub fn u16(&mut self) -> Result<u16, StateError> {
        self.array().map(u16::from_le_bytes)
    }

    /// Reads a number of four bytes.
    pub fn u32(&mut self) -> Result<u32, StateError> {
        self.array().map(u32::from_le_bytes)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], StateError> {
        self.bytes(N)?.try_into().map_err(|_| StateError)
    }

    /// Reads a string.
    pub fn str(&mut self) -> Result<&'a str, StateError> {
        let length = self.u16()?;
        core::str::from_utf8(self.bytes(length.into())?).map_err(|_| StateError)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_survive_a_round_trip() {
        let mut buffer = [0; 16];
        let mut out = StateWriter::new(&mut buffer);
        out.u8(7).unwrap();
        out.str("привет").unwrap();
        assert_eq!(out.str("x"), Err(StateError), "one byte is left");
        let length = out.len();
        let mut data = StateReader::new(&buffer[..length]);
        assert_eq!(data.u8(), Ok(7));
        assert_eq!(data.str(), Ok("привет"));
        assert_eq!(data.u8(), Err(StateError));
    }

    #[test]
    fn numbers_are_little_endian() {
        let mut buffer = [0; 6];
        let mut out = StateWriter::new(&mut buffer);
        out.u16(0x0102).unwrap();
        out.u32(0x0304_0506).unwrap();
        assert_eq!(buffer, [2, 1, 6, 5, 4, 3]);
        let mut data = StateReader::new(&buffer);
        assert_eq!((data.u16(), data.u32()), (Ok(0x0102), Ok(0x0304_0506)));
        assert_eq!(data.u16(), Err(StateError));
    }

    #[test]
    fn damaged_strings_are_rejected() {
        assert_eq!(StateReader::new(&[5, 0, b'a']).str(), Err(StateError));
        assert_eq!(StateReader::new(&[1, 0, 0xFF]).str(), Err(StateError));
    }
}
