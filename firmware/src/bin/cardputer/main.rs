//! Astra OS for the Cardputer ADV. It starts on the device, see `docs/project-status.md`.
//!
//! Run `screen-test` and `keyboard-test` first, see
//! `docs/hardware/cardputer-adv.md`. QEMU stops before `main`, see
//! `battery.rs`.

mod battery;

use astra_firmware::cardputer;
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
    let (screen, keyboard, battery) = cardputer::ports()?;
    // Without a keyboard the system still starts and shows that it works.
    let keys = cardputer::keyboard_thread(keyboard)?;
    astra_firmware::start(platform, || screen.open(), keys, battery::open(battery));
    Ok(())
}
