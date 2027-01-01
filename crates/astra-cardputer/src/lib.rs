//! Drivers for the M5Stack Cardputer ADV that do not depend on a platform.
//!
//! They use the bus traits of `embedded-hal`, so they are tested on the host
//! with a simulated chip. **Screen and keyboard work on the device, the
//! battery level looks plausible there.** Sources of all hardware facts are in
//! `docs/hardware/cardputer-adv.md`.
#![cfg_attr(not(test), no_std)]

mod battery;
mod keyboard;
mod layout;
mod radio;
mod screen;
mod tca8418;

pub use battery::BatteryGauge;
pub use keyboard::Keyboard;
/// A picture that shows wrong offsets, orientation and colours.
pub use mipidsi::TestImage;
pub use radio::{MAX_PACKET, RadioError, Reception, Transceiver, connect_antenna};
pub use screen::{SCREEN_BUFFER, Screen, ScreenError};
