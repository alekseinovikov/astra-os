//! The runtime side of [`AppContext`](crate::AppContext).
//!
//! Applications do not need this module. It is public for the runtime. Unit tests
//! of applications use [`testing`](crate::testing).

use core::{
    fmt::{self, Write},
    time::Duration,
};

use astra_hal::time::Timestamp;
use astra_mesh::{ChannelId, MAX_TEXT, Reach, Recipient, Region};
use heapless::{String, Vec};

use crate::{AppId, Settings, TimerError, TimerId};

/// Timers available to the active application.
pub const MAX_TIMERS: usize = 4;
/// Maximum notification length in bytes.
pub const NOTIFICATION_CAPACITY: usize = 80;

/// A pending application transition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Navigation {
    /// Open or resume an application.
    Launch(AppId),
    /// Stop the active application.
    Close,
    /// Suspend the active application.
    Home,
}

/// A change of the channels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChannelRequest {
    /// Join the channel with this name.
    Join(String<32>),
    /// Leave this channel.
    Leave(ChannelId),
}

/// Requests collected during a callback.
#[derive(Debug, Default)]
pub struct Requests {
    /// Pending transition.
    pub navigation: Option<Navigation>,
    /// Pending notification.
    pub notification: Option<String<NOTIFICATION_CAPACITY>>,
    /// New system settings.
    pub settings: Option<Settings>,
    /// Whether the state of the application has to be saved.
    pub save: bool,
    /// Text to send, and to whom.
    pub message: Option<(Recipient, String<MAX_TEXT>)>,
    /// Channel to join or to leave.
    pub channel: Option<ChannelRequest>,
    /// Where the device is used.
    pub region: Option<&'static Region>,
    /// Name of the owner on the mesh.
    pub owner: Option<String<32>>,
    /// Announce the owner on the mesh.
    pub announce: Option<Reach>,
    /// Chat that the user has seen.
    pub read: Option<Recipient>,
    /// Change of the alarm: a new time, or `None` to cancel it.
    pub alarm: Option<Option<Timestamp>>,
}

impl Requests {
    /// Stores a notification, cutting it at a character boundary.
    pub fn set_notification(&mut self, message: impl fmt::Display) {
        struct Truncating(String<NOTIFICATION_CAPACITY>);
        impl Write for Truncating {
            fn write_str(&mut self, s: &str) -> fmt::Result {
                s.chars()
                    .try_for_each(|c| self.0.push(c).map_err(|_| fmt::Error))
            }
        }
        let mut text = Truncating(String::new());
        // An error only means that the message was cut.
        let _ = write!(text, "{message}");
        self.notification = Some(text.0);
    }
}

#[derive(Clone, Copy, Debug)]
struct Timer {
    id: TimerId,
    deadline: Timestamp,
    interval: Option<Duration>,
}

/// Timers of the active application.
#[derive(Debug, Default)]
pub struct Timers(Vec<Timer, MAX_TIMERS>);

impl Timers {
    pub(crate) fn set(
        &mut self,
        id: TimerId,
        now: Timestamp,
        delay: Duration,
        repeat: bool,
    ) -> Result<(), TimerError> {
        // A zero delay would never let the event loop go idle.
        let delay = delay.max(Duration::from_millis(1));
        self.cancel(id);
        self.0
            .push(Timer {
                id,
                deadline: now + delay,
                interval: repeat.then_some(delay),
            })
            .map_err(|_| TimerError)
    }

    pub(crate) fn cancel(&mut self, id: TimerId) {
        self.0.retain(|t| t.id != id);
    }

    /// Cancels all timers.
    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// When the next timer fires.
    pub fn next_deadline(&self) -> Option<Timestamp> {
        self.0.iter().map(|t| t.deadline).min()
    }

    /// Takes the earliest expired timer. Each timer is returned at most once
    /// for a given `now`; equal deadlines fire in the order they were set.
    pub fn pop_expired(&mut self, now: Timestamp) -> Option<TimerId> {
        let (index, timer) = self
            .0
            .iter()
            .copied()
            .enumerate()
            .filter(|(_, t)| t.deadline <= now)
            .min_by_key(|(_, t)| t.deadline)?;
        match timer.interval {
            Some(interval) => {
                let next = timer.deadline + interval;
                self.0[index].deadline = if next > now { next } else { now + interval };
            }
            None => {
                self.0.remove(index);
            }
        }
        Some(timer.id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn at(ms: u64) -> Timestamp {
        Timestamp::from_millis(ms)
    }

    fn set(timers: &mut Timers, id: u8, delay: u64, repeat: bool) -> Result<(), TimerError> {
        timers.set(TimerId(id), at(0), Duration::from_millis(delay), repeat)
    }

    #[test]
    fn timers_fire_in_deadline_order() {
        let mut timers = Timers::default();
        set(&mut timers, 1, 30, false).unwrap();
        set(&mut timers, 2, 10, false).unwrap();
        set(&mut timers, 3, 10, false).unwrap();
        assert_eq!(timers.pop_expired(at(9)), None);
        assert_eq!(timers.pop_expired(at(50)), Some(TimerId(2)));
        assert_eq!(timers.pop_expired(at(50)), Some(TimerId(3)));
        assert_eq!(timers.pop_expired(at(50)), Some(TimerId(1)));
        assert_eq!(timers.pop_expired(at(50)), None);
        assert_eq!(timers.next_deadline(), None);
    }

    #[test]
    fn intervals_skip_missed_periods() {
        let mut timers = Timers::default();
        set(&mut timers, 1, 10, true).unwrap();
        assert_eq!(timers.pop_expired(at(12)), Some(TimerId(1)));
        assert_eq!(timers.next_deadline(), Some(at(20)));
        assert_eq!(timers.pop_expired(at(95)), Some(TimerId(1)));
        assert_eq!(timers.pop_expired(at(95)), None);
        assert_eq!(timers.next_deadline(), Some(at(105)));
    }

    #[test]
    fn slots_are_bounded_and_reusable() {
        let mut timers = Timers::default();
        for id in 0..MAX_TIMERS as u8 {
            set(&mut timers, id, 10, true).unwrap();
        }
        assert_eq!(set(&mut timers, 99, 10, true), Err(TimerError));
        assert_eq!(set(&mut timers, 0, 20, true), Ok(()));
    }

    #[test]
    fn zero_delay_never_expires_immediately() {
        let mut timers = Timers::default();
        set(&mut timers, 1, 0, true).unwrap();
        assert_eq!(timers.pop_expired(at(0)), None);
    }

    #[test]
    fn long_notifications_are_cut_at_a_character_boundary() {
        let mut requests = Requests::default();
        requests.set_notification("я".repeat(50));
        assert_eq!(
            requests.notification.unwrap().chars().count(),
            NOTIFICATION_CAPACITY / 2
        );
    }
}
