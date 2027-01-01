use core::time::Duration;

use astra_hal::system::Radio;

/// What the rules of a country permit, as far as this was checked. The sources are in
/// `docs/adr/0018-regions.md`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Output power of the radio in dBm. It leaves 2 to 3 dB for the antenna.
    pub power_dbm: i8,
    /// Longest time of sending at once.
    pub at_once: Duration,
    /// After that, one part in so many of the time that passes.
    pub one_in: u32,
}

/// 500 mW e.r.p. and 10 % of an hour are allowed in 869.4 to 869.65 MHz. 100 mW is the
/// default of MeshCore, and the time adds up to 240 s in the busiest hour.
const EUROPE: Option<Limits> = Some(Limits {
    power_dbm: 20,
    at_once: Duration::from_secs(60),
    one_in: 20,
});

/// 50 mV/m at a distance of 3 m, which is -1.2 dBm e.i.r.p. More is only allowed for
/// signals of at least 500 kHz or with frequency hopping, and MeshCore has neither.
/// There is no limit for the time. This one leaves room for others.
const NORTH_AMERICA: Option<Limits> = Some(Limits {
    power_dbm: -4,
    at_once: Duration::from_secs(60),
    one_in: 20,
});

/// 3 mW e.i.r.p. for anything. Whether the 1 W for digital modulation applies to LoRa,
/// the rules do not say clearly.
const AUSTRALIA: Option<Limits> = Some(Limits {
    power_dbm: 2,
    at_once: Duration::from_secs(60),
    one_in: 20,
});

/// 50 mW e.i.r.p. and 1 % of an hour, which is 36 s.
const THAILAND: Option<Limits> = Some(Limits {
    power_dbm: 14,
    at_once: Duration::from_secs(18),
    one_in: 200,
});

/// The settings of a MeshCore network, and what may be sent there.
#[derive(Debug, PartialEq, Eq)]
pub struct Region {
    /// Stored. Never use a number again for something else. 0 means no region.
    pub id: u8,
    /// Where these settings are used.
    pub name: &'static str,
    /// Settings of the radio.
    pub radio: Radio,
    /// `None` if the rules are not known. Then nothing may be sent.
    pub limits: Option<Limits>,
}

const fn region(
    id: u8,
    name: &'static str,
    khz: u32,
    (spreading_factor, bandwidth_hz, coding_rate): (u8, u32, u8),
    limits: Option<Limits>,
) -> Region {
    Region {
        id,
        name,
        radio: Radio {
            frequency_hz: khz * 1000,
            bandwidth_hz,
            spreading_factor,
            coding_rate,
        },
        limits,
    }
}

/// The settings that MeshCore suggests, as far as the radio of the Cardputer can use
/// them, without those that are marked as deprecated.
static REGIONS: [Region; 16] = [
    region(1, "Europe", 869_618, (8, 62_500, 8), EUROPE),
    region(2, "Czech Republic", 869_432, (7, 62_500, 5), EUROPE),
    region(3, "Hungary, NL, Slovakia", 869_618, (7, 62_500, 5), EUROPE),
    region(4, "Portugal", 869_618, (7, 62_500, 6), EUROPE),
    region(5, "USA, Canada", 910_525, (7, 62_500, 5), NORTH_AMERICA),
    region(6, "Australia", 915_800, (10, 250_000, 5), AUSTRALIA),
    region(7, "Australia, narrow", 916_575, (7, 62_500, 7), AUSTRALIA),
    region(8, "Australia, mid", 915_075, (9, 125_000, 5), AUSTRALIA),
    region(
        9,
        "Australia, SA and WA",
        923_125,
        (8, 62_500, 8),
        AUSTRALIA,
    ),
    region(10, "Australia, QLD", 923_125, (8, 62_500, 5), AUSTRALIA),
    region(11, "New Zealand", 917_375, (7, 62_500, 5), None),
    region(12, "NZ, Gisborne", 917_375, (11, 250_000, 5), None),
    region(13, "Brazil", 923_125, (8, 62_500, 8), None),
    region(14, "Costa Rica", 910_525, (11, 125_000, 5), None),
    region(15, "Thailand", 921_000, (7, 62_500, 5), THAILAND),
    region(16, "Vietnam", 920_250, (8, 62_500, 5), None),
];

impl Region {
    /// All regions, in the order in which they are shown.
    pub fn all() -> &'static [Self] {
        &REGIONS
    }

    /// Finds a stored region.
    pub fn by_id(id: u8) -> Option<&'static Self> {
        REGIONS.iter().find(|region| region.id == id)
    }

    /// What MeshCore uses in most of Europe.
    pub fn europe() -> &'static Self {
        &REGIONS[0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regions_can_be_stored_and_found() {
        for (i, region) in Region::all().iter().enumerate() {
            assert_ne!(region.id, 0);
            assert!(REGIONS[..i].iter().all(|r| r.id != region.id));
            assert_eq!(Region::by_id(region.id), Some(region));
        }
        assert_eq!(Region::by_id(0), None);
        assert_eq!(Region::europe().radio.frequency_hz, 869_618_000);
    }

    #[test]
    fn signals_stay_inside_the_band_of_their_limits() {
        for region in Region::all() {
            let Radio {
                frequency_hz,
                bandwidth_hz,
                ..
            } = region.radio;
            let band = match region.limits {
                EUROPE => 869_400_000..=869_650_000,
                NORTH_AMERICA => 902_000_000..=928_000_000,
                THAILAND => 920_000_000..=925_000_000,
                AUSTRALIA => 915_000_000..=928_000_000,
                _ => continue,
            };
            let (low, high) = (
                frequency_hz - bandwidth_hz / 2,
                frequency_hz + bandwidth_hz / 2,
            );
            assert!(
                band.contains(&low) && band.contains(&high),
                "{}",
                region.name
            );
        }
    }

    #[test]
    fn an_hour_stays_within_the_rules() {
        for (limits, permitted) in [(EUROPE, 360), (THAILAND, 36)] {
            let Limits {
                at_once, one_in, ..
            } = limits.unwrap();
            assert!(at_once.as_secs() + u64::from(3600 / one_in) <= permitted);
        }
    }
}
