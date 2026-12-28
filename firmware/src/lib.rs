//! Astra OS on the ESP32-S3: everything that the programs in this package share.
//!
//! - `astra-firmware` runs in Espressif's QEMU.
//! - `cardputer` is for the Cardputer ADV. It has not run on the device yet.
//! - `screen-test` and `keyboard-test` check the drivers one at a time.

pub mod cardputer;
mod storage;
mod system;

pub use system::start;
