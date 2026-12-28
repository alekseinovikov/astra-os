//! Prints every key of the Cardputer ADV to the serial port.
//!
//! For the first run on the device: it needs neither the display nor storage and
//! writes nothing to the flash. It has not run on the device yet. In QEMU it can
//! only report that there is no keyboard.

use astra_firmware::cardputer;
use esp_idf_svc::sys::{self, EspError};

fn main() {
    sys::link_patches();
    esp_idf_svc::log::EspLogger::initialize_default();
    if let Err(error) = run() {
        log::error!("I2C: {error}");
    }
}

fn run() -> Result<(), EspError> {
    let (_, keyboard, _) = cardputer::ports()?;
    let bus = keyboard.open()?;
    log::info!("press every key once");
    cardputer::watch_keyboard(bus, |event| log::info!("{event:?}"));
    Ok(())
}
