//! Prints every key of the Cardputer ADV to the serial port.
//!
//! For the first run on the device: it needs neither the display nor storage and
//! writes nothing to the flash. It has not run on the device yet. In QEMU it can
//! only report that there is no keyboard.

use std::{thread, time::Duration};

use astra_cardputer::Keyboard;
use esp_idf_svc::{
    hal::{
        i2c::{I2cConfig, I2cDriver},
        peripherals::Peripherals,
        units::FromValueType,
    },
    sys::{self, EspError},
};

const POLL: Duration = Duration::from_millis(10);
const RETRY: Duration = Duration::from_secs(1);

fn main() {
    sys::link_patches();
    esp_idf_svc::log::EspLogger::initialize_default();
    if let Err(error) = run() {
        log::error!("I2C: {error}");
    }
}

fn run() -> Result<(), EspError> {
    let peripherals = Peripherals::take()?;
    // SDA is GPIO 8 and SCL is GPIO 9, see docs/hardware/cardputer-adv.md.
    let mut bus = I2cDriver::new(
        peripherals.i2c0,
        peripherals.pins.gpio8,
        peripherals.pins.gpio9,
        &I2cConfig::new().baudrate(400.kHz().into()),
    )?;
    loop {
        if let Err(error) = print_keys(&mut bus) {
            log::error!("keyboard: {error:?}");
        }
        thread::sleep(RETRY);
    }
}

/// Runs until the bus fails.
fn print_keys<I: embedded_hal::i2c::I2c>(bus: I) -> Result<(), I::Error> {
    let mut keyboard = Keyboard::new(bus)?;
    log::info!("keyboard ready, press every key once");
    loop {
        keyboard.poll(|event| log::info!("{event:?}"))?;
        thread::sleep(POLL);
    }
}
