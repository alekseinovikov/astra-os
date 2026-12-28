use astra_sdk::{Duration, Timestamp};

/// Largest number of digits typed for a duration: two for minutes and two for
/// seconds.
const LIMIT: u16 = 10_000;

/// A duration typed like on a microwave oven: digits enter from the right, so
/// 130 means one minute and thirty seconds, and 90 means ninety seconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Digits(u16);

impl Digits {
    pub const DEFAULT: Self = Self(500);

    /// Accepts stored digits if they are in range.
    pub fn from_raw(raw: u16) -> Option<Self> {
        (raw < LIMIT).then_some(Self(raw))
    }

    pub const fn raw(self) -> u16 {
        self.0
    }

    pub const fn minutes(self) -> u16 {
        self.0 / 100
    }

    pub const fn seconds(self) -> u16 {
        self.0 % 100
    }

    pub fn duration(self) -> Duration {
        Duration::from_secs(u64::from(self.minutes()) * 60 + u64::from(self.seconds()))
    }

    /// Appends a digit; the first one falls out when all four are in use.
    pub fn push(self, digit: u16) -> Self {
        Self((self.0 % (LIMIT / 10)) * 10 + digit)
    }

    pub fn pop(self) -> Self {
        Self(self.0 / 10)
    }

    pub fn add_minute(self) -> Self {
        Self::from_raw(self.0 + 100).unwrap_or(self)
    }

    pub fn remove_minute(self) -> Self {
        Self(self.0.checked_sub(100).unwrap_or(self.0))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Countdown {
    /// The duration can be changed.
    Setup,
    Running {
        end: Timestamp,
    },
    Paused {
        left: Duration,
    },
    /// Time is up. The user is reminded this many more times.
    Ringing {
        reminders: u8,
    },
}

impl Countdown {
    /// Time left, or `None` if nothing was started.
    pub fn left(self, now: Timestamp) -> Option<Duration> {
        match self {
            Self::Setup => None,
            Self::Running { end } => Some(end.since(now)),
            Self::Paused { left } => Some(left),
            Self::Ringing { .. } => Some(Duration::ZERO),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digits_enter_from_the_right() {
        let typed = [1, 3, 0].into_iter().fold(Digits(0), Digits::push);
        assert_eq!(typed.duration(), Duration::from_secs(90));
        assert_eq!(Digits(90).duration(), Duration::from_secs(90));
        assert_eq!(Digits(1234).push(5), Digits(2345));
        assert_eq!(Digits(1234).pop(), Digits(123));
    }

    #[test]
    fn minutes_stay_in_range_and_keep_the_seconds() {
        assert_eq!(Digits(30).add_minute(), Digits(130));
        assert_eq!(Digits(130).remove_minute(), Digits(30));
        assert_eq!(Digits(30).remove_minute(), Digits(30));
        assert_eq!(Digits(9930).add_minute(), Digits(9930));
        assert_eq!(Digits::from_raw(LIMIT), None);
    }
}
