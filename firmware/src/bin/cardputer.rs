//! Astra OS for the Cardputer ADV. **Has not run on the device yet.**
//!
//! Run `screen-test` and `keyboard-test` first, see
//! `docs/hardware/cardputer-adv.md`. QEMU stops at the first transfer to the screen.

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
    let (screen, keyboard) = cardputer::ports()?;
    // Without a keyboard the system still starts and shows that it works.
    let keys = cardputer::keyboard_thread(keyboard)?;
    astra_firmware::start(platform, || screen.open(), keys);
    Ok(())
}
