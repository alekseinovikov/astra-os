//! A deterministic Astra OS machine on the host.
//!
//! [`Machine`] runs the same runtime and applications as the firmware, with
//! simulated hardware and virtual time. The window and the headless mode are
//! thin layers on top of it.

pub mod machine;
pub mod screenshot;
pub mod script;

pub use machine::{Config, Machine};
