//! Astra OS for the Cardputer ADV. It starts on the device, see `docs/project-status.md`.
//!
//! Run `screen-test` and `keyboard-test` first, see
//! `docs/hardware/cardputer-adv.md`. QEMU stops before `main`, see
//! `battery.rs`.

mod battery;

use astra_cardputer::connect_antenna;
use astra_firmware::{cardputer, radio::radio_thread, storage};
use astra_hal::system::PlatformInfo;

fn main() {
    esp_idf_svc::sys::link_patches();
    esp_idf_svc::log::EspLogger::initialize_default();
    if let Err(error) = run() {
        log::error!("{error}");
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let platform = PlatformInfo {
        name: "Cardputer ADV",
        cpu: "ESP32-S3, 240 MHz",
        simulated: false,
        version: env!("CARGO_PKG_VERSION"),
    };
    let ports = cardputer::ports()?;
    let mut bus = ports.keyboard.open();
    // The Cap must not be attached or removed while the device is on, so looking
    // for it once is enough.
    let radio = match bus.as_mut().map(connect_antenna) {
        Ok(Ok(())) => Some(ports.radio.open()?),
        _ => {
            log::warn!("no Cap LoRa-1262");
            None
        }
    };
    let storage = storage::open();
    let link = radio_thread(radio, storage.clone())?;
    // Without a keyboard the system still starts and shows that it works.
    let keys = cardputer::keyboard_thread(bus)?;
    astra_firmware::start(
        platform,
        storage,
        || ports.screen.open(),
        keys,
        battery::open(ports.battery),
        link,
    );
    Ok(())
}
