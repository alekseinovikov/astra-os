//! Drivers for the M5Stack Cardputer ADV that do not depend on a platform.
//!
//! They use the bus traits of `embedded-hal`, so they are tested on the host
//! with a simulated chip. **They have not run on the device yet.** Sources of all
//! hardware facts are in `docs/hardware/cardputer-adv.md`.
#![no_std]

mod keyboard;
mod layout;
mod tca8418;

pub use keyboard::Keyboard;
