//! Astra OS on the ESP32-S3: everything that the programs in this package share.
//!
//! - `astra-firmware` runs in Espressif's QEMU.
//! - `cardputer` is for the Cardputer ADV. It starts on the device.
//! - `screen-test` and `keyboard-test` check the drivers one at a time.

mod book;
pub mod cardputer;
mod meshcore;
pub mod radio;
pub mod storage;
mod system;

pub use system::start;
