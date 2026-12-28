use astra_hal::system::Battery;

/// The pin sees half of the battery voltage: two resistors of 100 kΩ.
const DIVIDER: u32 = 2;
/// Voltages that count as empty and full, in millivolts. From M5Unified.
const EMPTY: u32 = 3300;
const FULL: u32 = 4100;
/// One percent. The level changes only after a change of this size, so that noise
/// does not make it flicker between two values.
const STEP: u32 = (FULL - EMPTY) / 100;
/// No lithium cell is outside this range, so the measurement must be wrong.
const PLAUSIBLE: core::ops::RangeInclusive<u32> = 2500..=4500;
/// A new measurement counts for one part in this many. Radio, backlight and
/// processor pull the voltage down for moments.
const SMOOTHING: u32 = 8;

/// Estimates the charge from the voltage at the battery pin.
///
/// This is rough. The voltage of a lithium cell does not fall in a straight line,
/// it drops under load, and it rises while charging. The board cannot tell whether
/// it is charging, so this is always reported as unknown.
#[derive(Debug, Default)]
pub struct BatteryGauge {
    /// Smoothed battery voltage in 1/[`SMOOTHING`] of a millivolt.
    smoothed: Option<u32>,
    /// Voltage that belongs to the reported level.
    reported: u32,
}

impl BatteryGauge {
    /// A gauge without a measurement.
    pub const fn new() -> Self {
        Self {
            smoothed: None,
            reported: 0,
        }
    }

    /// Takes the voltage at the pin in millivolts, about once a second. `None`
    /// means that the measurement failed.
    ///
    /// Returns `None` if the measurement failed or makes no sense, and starts anew
    /// with the next one.
    pub fn update(&mut self, pin_millivolts: Option<u16>) -> Option<Battery> {
        let voltage = pin_millivolts
            .map(|pin| u32::from(pin) * DIVIDER)
            .filter(|voltage| PLAUSIBLE.contains(voltage));
        let Some(voltage) = voltage else {
            *self = Self::new();
            return None;
        };
        let smoothed = match self.smoothed {
            Some(smoothed) => smoothed - smoothed / SMOOTHING + voltage,
            None => voltage * SMOOTHING,
        };
        self.smoothed = Some(smoothed);
        let average = smoothed / SMOOTHING;
        if average.abs_diff(self.reported) >= STEP {
            self.reported = average;
        }
        let level = self.reported.clamp(EMPTY, FULL) - EMPTY;
        Some(Battery {
            percent: (level * 100 / (FULL - EMPTY)) as u8,
            charging: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn percent(gauge: &mut BatteryGauge, pin: u16) -> u8 {
        gauge.update(Some(pin)).unwrap().percent
    }

    #[test]
    fn first_measurement_counts_in_full() {
        for (pin, expected) in [
            (1250, 0),
            (1650, 0),
            (1850, 50),
            (2050, 100),
            (2100, 100),
            (2250, 100),
        ] {
            assert_eq!(percent(&mut BatteryGauge::new(), pin), expected, "{pin}");
        }
    }

    #[test]
    fn whether_it_charges_is_unknown() {
        let battery = BatteryGauge::new().update(Some(1850)).unwrap();
        assert_eq!(battery.charging, None);
    }

    #[test]
    fn a_short_dip_hardly_shows() {
        let mut gauge = BatteryGauge::new();
        assert_eq!(percent(&mut gauge, 1850), 50);
        assert!(percent(&mut gauge, 1800) >= 48);
        for _ in 0..40 {
            percent(&mut gauge, 1850);
        }
        assert!((49..=51).contains(&percent(&mut gauge, 1850)));
    }

    #[test]
    fn a_lasting_change_is_followed_in_both_directions() {
        let mut gauge = BatteryGauge::new();
        percent(&mut gauge, 2050);
        for (pin, expected) in [(1650, 0), (2050, 100)] {
            for _ in 0..100 {
                percent(&mut gauge, pin);
            }
            assert!(percent(&mut gauge, pin).abs_diff(expected) <= 1);
        }
    }

    #[test]
    fn noise_does_not_make_the_level_flicker() {
        let mut gauge = BatteryGauge::new();
        // Exactly between two levels.
        let first = percent(&mut gauge, 1852);
        for i in 0..200 {
            assert_eq!(percent(&mut gauge, 1852 - 5 + i * 7 % 11), first);
        }
    }

    #[test]
    fn nonsense_is_unknown_and_forgotten() {
        let mut gauge = BatteryGauge::new();
        percent(&mut gauge, 2050);
        for pin in [None, Some(0), Some(1249), Some(2251), Some(u16::MAX)] {
            assert_eq!(gauge.update(pin), None, "{pin:?}");
        }
        assert_eq!(percent(&mut gauge, 1850), 50);
    }
}
