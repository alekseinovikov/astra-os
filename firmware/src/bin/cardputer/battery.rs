//! Measures the battery.
//!
//! This is not in the library on purpose. The ADC component of ESP-IDF calibrates
//! the converter before `main` in every program that it is linked into, and QEMU,
//! which has no ADC, waits there for ever.

use astra_cardputer::BatteryGauge;
use astra_firmware::cardputer::BatteryPort;
use astra_hal::system::Battery;
use esp_idf_svc::{
    hal::adc::{
        ADCCH9, ADCU1, attenuation,
        oneshot::{
            AdcChannelDriver, AdcDriver,
            config::{AdcChannelConfig, Calibration},
        },
    },
    sys::EspError,
};

/// Averaged for one measurement. Each takes a few dozen microseconds.
const SAMPLES: u32 = 16;

type Channel = AdcChannelDriver<'static, ADCCH9<ADCU1>, AdcDriver<'static, ADCU1>>;

/// Returns a function that measures the battery, for one call a second. If the
/// chip has no calibration data, the level stays unknown.
pub fn open(port: BatteryPort) -> impl FnMut() -> Option<Battery> + Send + 'static {
    let log = |error: &EspError| log::error!("battery: {error}");
    let mut channel = channel(port).inspect_err(log).ok();
    let mut gauge = BatteryGauge::new();
    move || {
        let millivolts = channel
            .as_mut()
            .and_then(|channel| measure(channel).inspect_err(log).ok());
        gauge.update(millivolts)
    }
}

fn channel(port: BatteryPort) -> Result<Channel, EspError> {
    let config = AdcChannelConfig {
        // Up to about 3.1 V. A full battery gives 2.1 V.
        attenuation: attenuation::DB_12,
        calibration: Calibration::Curve,
        ..AdcChannelConfig::new()
    };
    AdcChannelDriver::new(AdcDriver::new(port.adc)?, port.pin, &config)
}

fn measure(channel: &mut Channel) -> Result<u16, EspError> {
    let mut sum = 0;
    for _ in 0..SAMPLES {
        sum += u32::from(channel.read()?);
    }
    Ok((sum / SAMPLES) as u16)
}
