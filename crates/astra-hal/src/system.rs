//! Snapshots of platform state shown to the user.
//!
//! Every value that a platform may be unable to provide is an `Option`.
//! `None` means "unknown", and must be displayed as such, never as a guess.

/// Immutable description of the platform.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlatformInfo {
    /// Human-readable platform name.
    pub name: &'static str,
    /// Processor architecture or model.
    pub cpu: &'static str,
    /// Whether hardware values come from a simulation.
    pub simulated: bool,
    /// Astra OS version.
    pub version: &'static str,
}

/// Battery reading.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Battery {
    /// Charge level, 0 to 100.
    pub percent: u8,
    /// Whether external power is charging the battery, if the platform can tell.
    pub charging: Option<bool>,
}

/// Local time of day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimeOfDay {
    /// Hour, 0 to 23.
    pub hour: u8,
    /// Minute, 0 to 59.
    pub minute: u8,
}

/// Heap usage in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemoryInfo {
    /// Bytes currently free.
    pub free: u32,
    /// Total heap size available to the system.
    pub total: u32,
}

/// What a radio receiver is listening to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Radio {
    /// Centre frequency.
    pub frequency_hz: u32,
    /// LoRa bandwidth.
    pub bandwidth_hz: u32,
    /// LoRa spreading factor, 5 to 12.
    pub spreading_factor: u8,
    /// Denominator of the coding rate used for sending, 5 to 8 for 4/5 to 4/8.
    pub coding_rate: u8,
}

/// Mutable platform state. The latest snapshot replaces the previous one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SystemStatus {
    /// Battery, if the platform can measure one.
    pub battery: Option<Battery>,
    /// Wall clock, if it has been set.
    pub clock: Option<TimeOfDay>,
    /// Heap usage, if the platform can report it.
    pub memory: Option<MemoryInfo>,
    /// The radio, if there is one and it is receiving.
    pub radio: Option<Radio>,
}
