//! Monotonic time without a dependency on a wall clock.

use core::{ops::Add, time::Duration};

/// Milliseconds since the system booted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Timestamp(u64);

impl Timestamp {
    /// The moment of boot.
    pub const BOOT: Self = Self(0);

    /// Creates a timestamp from milliseconds since boot.
    pub const fn from_millis(millis: u64) -> Self {
        Self(millis)
    }

    /// Milliseconds since boot.
    pub const fn as_millis(self) -> u64 {
        self.0
    }

    /// Time elapsed since `earlier`, or zero if `earlier` is in the future.
    pub const fn since(self, earlier: Self) -> Duration {
        Duration::from_millis(self.0.saturating_sub(earlier.0))
    }
}

impl Add<Duration> for Timestamp {
    type Output = Self;

    fn add(self, rhs: Duration) -> Self {
        let millis = u64::try_from(rhs.as_millis()).unwrap_or(u64::MAX);
        Self(self.0.saturating_add(millis))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arithmetic_saturates() {
        let t = Timestamp::from_millis(100);
        assert_eq!((t + Duration::from_millis(50)).as_millis(), 150);
        assert_eq!((t + Duration::MAX).as_millis(), u64::MAX);
        assert_eq!(t.since(Timestamp::from_millis(500)), Duration::ZERO);
    }
}
