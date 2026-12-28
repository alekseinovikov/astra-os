use heapless::Deque;

/// The queue was full and the event was dropped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QueueFull;

/// A bounded FIFO queue.
///
/// When full, the *newest* event is rejected: events already accepted keep
/// their order and meaning. The consumer can detect losses with
/// [`EventQueue::take_overflowed`].
#[derive(Debug, Default)]
pub struct EventQueue<T, const N: usize> {
    events: Deque<T, N>,
    overflowed: bool,
}

impl<T, const N: usize> EventQueue<T, N> {
    /// Creates an empty queue.
    pub const fn new() -> Self {
        Self {
            events: Deque::new(),
            overflowed: false,
        }
    }

    /// Appends an event.
    pub fn push(&mut self, event: T) -> Result<(), QueueFull> {
        self.events.push_back(event).map_err(|_| {
            self.overflowed = true;
            QueueFull
        })
    }

    /// Takes the oldest event.
    pub fn pop(&mut self) -> Option<T> {
        self.events.pop_front()
    }

    /// Whether no events are waiting.
    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    /// Reports and clears whether any event was dropped.
    pub fn take_overflowed(&mut self) -> bool {
        core::mem::take(&mut self.overflowed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_order_and_rejects_the_newest_when_full() {
        let mut queue = EventQueue::<u8, 3>::new();
        for n in 1..=3 {
            queue.push(n).unwrap();
        }
        assert_eq!(queue.push(4), Err(QueueFull));
        assert!(queue.take_overflowed());
        assert!(!queue.take_overflowed());
        assert_eq!(
            [queue.pop(), queue.pop(), queue.pop()],
            [Some(1), Some(2), Some(3)]
        );
        assert!(queue.is_empty());
        queue.push(5).unwrap();
        assert_eq!(queue.pop(), Some(5));
    }
}
