//! The Astra OS runtime.
//!
//! [`Runtime`] is a single-threaded, cooperative event loop without its own
//! clock or I/O: the platform posts input, passes the current time to
//! [`Runtime::tick`] and hands a display to [`Runtime::render`]. That makes
//! every run reproducible.
#![cfg_attr(not(test), no_std)]

mod compositor;
mod keyboard;
mod persistence;
mod queue;
mod runtime;

pub use compositor::Compositor;
pub use persistence::STATE_CAPACITY;
pub use queue::{EventQueue, QueueFull};
pub use runtime::{AppRegistry, BootError, EVENT_QUEUE_CAPACITY, MAX_APPS, Runtime};
