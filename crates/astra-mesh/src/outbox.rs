use core::time::Duration;

use astra_hal::{system::Radio, time::Timestamp};
use heapless::{String, Vec};

use crate::{ChannelId, Decoder, Frame, Limits, compose::MAX_TEXT};

/// Messages that wait to be sent or confirmed.
pub const MAX_OUTGOING: usize = 4;
/// How often a message is sent if nobody confirms it.
const ATTEMPTS: u8 = 3;

/// Who a message is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recipient {
    /// Everybody in this channel. Nobody confirms these.
    Channel(ChannelId),
    /// The contact with this public key.
    Contact([u8; 32]),
}

/// How far a message got.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivery {
    /// It has not been sent yet.
    Waiting,
    /// It was sent. Nobody has confirmed it, which for a channel is final.
    Sent,
    /// The recipient confirmed it.
    Delivered,
    /// It could not be sent, or nobody confirmed it after several attempts.
    Failed,
}

/// A message to send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outgoing {
    /// Identifies the message in reports about its delivery.
    pub id: u32,
    /// Who it is for.
    pub to: Recipient,
    /// The text.
    pub text: String<MAX_TEXT>,
}

#[derive(Clone, Debug)]
struct Item {
    message: Outgoing,
    /// Unix time in the message. It stays the same for all attempts.
    time: u32,
    attempts: u8,
    /// Codes that confirm any of the attempts.
    codes: Vec<[u8; 4], { ATTEMPTS as usize }>,
    confirmed: bool,
    /// When to send again, or to give up.
    due: Timestamp,
}

/// What to do next.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(clippy::large_enum_variant, reason = "there is no heap to put it on")]
pub(crate) enum Step {
    /// Send this frame with the message.
    Send(u32, Frame),
    /// Report this. The message is not kept any longer.
    Report(u32, Delivery),
}

/// Messages that are sent again until they are confirmed.
#[derive(Clone, Debug, Default)]
pub(crate) struct Outbox {
    items: Vec<Item, MAX_OUTGOING>,
    latest_time: u32,
}

impl Outbox {
    /// Adds a message, dated `time` or later. Returns `false` if there are
    /// [`MAX_OUTGOING`] already.
    pub fn push(&mut self, message: Outgoing, time: u32, now: Timestamp) -> bool {
        // Two messages with the same time and text would count as one.
        let time = time.max(self.latest_time.saturating_add(1));
        let item = Item {
            message,
            time,
            attempts: 0,
            codes: Vec::new(),
            confirmed: false,
            due: now,
        };
        let added = self.items.push(item).is_ok();
        if added {
            self.latest_time = time;
        }
        added
    }

    /// What is due now. After [`Step::Send`], call [`sent`](Self::sent) or
    /// [`forget`](Self::forget).
    pub fn poll(&mut self, node: &mut Decoder, now: Timestamp) -> Option<Step> {
        let index = self.items.iter().position(|i| i.due <= now)?;
        let item = &mut self.items[index];
        let id = item.message.id;
        let frame = if item.confirmed || item.attempts == ATTEMPTS {
            None
        } else {
            node.compose(
                item.message.to,
                item.time,
                item.attempts,
                &item.message.text,
            )
        };
        let Some((frame, code)) = frame else {
            let delivery = if item.confirmed {
                Delivery::Delivered
            } else {
                Delivery::Failed
            };
            self.items.remove(index);
            return Some(Step::Report(id, delivery));
        };
        item.attempts += 1;
        // There is room for the code of every attempt.
        let _ = code.map(|code| item.codes.push(code));
        Some(Step::Send(id, frame))
    }

    /// The message was sent. If somebody can confirm it, it is due again at `due`.
    pub fn sent(&mut self, id: u32, due: Timestamp) {
        if let Some(item) = self.items.iter_mut().find(|i| i.message.id == id) {
            item.due = due;
            if item.codes.is_empty() {
                self.forget(id);
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Drops a message.
    pub fn forget(&mut self, id: u32) {
        self.items.retain(|i| i.message.id != id);
    }

    /// Takes a confirmation, which may be for somebody else.
    pub fn confirm(&mut self, code: [u8; 4], now: Timestamp) {
        if let Some(item) = self.items.iter_mut().find(|i| i.codes.contains(&code)) {
            item.confirmed = true;
            item.due = now;
        }
    }

    pub fn is_confirmed(&self, id: u32) -> bool {
        self.items.iter().any(|i| i.message.id == id && i.confirmed)
    }
}

/// Symbols before a packet, as many as MeshCore uses up to spreading factor 8.
const PREAMBLE: u32 = 32;

/// How long it takes to send a frame, from the datasheet
/// of the SX1262, section 6.1.4.
pub fn airtime(radio: &Radio, length: usize) -> Duration {
    let sf = u32::from(radio.spreading_factor);
    let symbol = Duration::from_micros((1_000_000_u64 << sf) / u64::from(radio.bandwidth_hz));
    let slow = symbol >= Duration::from_micros(16_380);
    // Header with 20 bits, checksum with 16.
    let bits = (8 * length as u32 + 16 + 20 + 8).saturating_sub(4 * sf);
    let per_block = 4 * (sf - if slow { 2 } else { 0 });
    let symbols = PREAMBLE + 8 + bits.div_ceil(per_block) * u32::from(radio.coding_rate);
    symbol * symbols + symbol * 17 / 4
}

/// Keeps to the time that the rules allow for sending.
#[derive(Clone, Copy, Debug)]
pub struct Airtime {
    limits: Limits,
    left: Duration,
    updated: Timestamp,
}

impl Airtime {
    /// The full allowance.
    pub const fn new(limits: Limits) -> Self {
        Self {
            limits,
            left: limits.at_once,
            updated: Timestamp::BOOT,
        }
    }

    /// Changes the limits. What was used stays used.
    pub fn set_limits(&mut self, limits: Limits) {
        let used = self.limits.at_once.saturating_sub(self.left);
        self.limits = limits;
        self.left = limits.at_once.saturating_sub(used);
    }

    /// Whether so much time is left.
    pub fn has(&mut self, time: Duration, now: Timestamp) -> bool {
        let gained = now.since(self.updated) / self.limits.one_in;
        self.left = (self.left + gained).min(self.limits.at_once);
        self.updated = now;
        self.left >= time
    }

    /// Takes the time from what is left.
    pub fn take(&mut self, time: Duration, now: Timestamp) {
        self.has(time, now);
        self.left = self.left.saturating_sub(time);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RADIO: Radio = Radio {
        frequency_hz: 869_618_000,
        bandwidth_hz: 62_500,
        spreading_factor: 8,
        coding_rate: 8,
    };

    #[test]
    fn airtime_follows_the_datasheet() {
        // 32 + 4.25 + 8 + ceil((8 * 60 + 44 - 32) / 32) * 8 symbols of 4.096 ms.
        let expected = Duration::from_micros(4096) * (40 + 16 * 8) + Duration::from_micros(17_408);
        assert_eq!(airtime(&RADIO, 60), expected);
        let slow = Radio {
            bandwidth_hz: 125_000,
            spreading_factor: 11,
            ..RADIO
        };
        // Low data rate optimisation from here on.
        // 32 + 4.25 + 8 + 3 * 8 symbols of 16.384 ms.
        assert_eq!(airtime(&slow, 10).as_millis(), 1118);
    }

    #[test]
    fn never_exceeds_the_allowed_time() {
        let mut allowance = Airtime::new(crate::Region::europe().limits.unwrap());
        let packet = Duration::from_millis(1700);
        let mut sent = Duration::ZERO;
        for second in 0..3600 {
            let now = Timestamp::from_millis(second * 1000);
            while allowance.has(packet, now) {
                allowance.take(packet, now);
                sent += packet;
            }
        }
        assert!(
            sent > Duration::from_secs(230) && sent < Duration::from_secs(241),
            "{sent:?}"
        );
    }
}
