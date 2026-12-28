//! The Astra OS application SDK.
//!
//! An application is a type implementing [`Application`]. It reacts to
//! [`Event`]s, asks the system for things through [`AppContext`] and draws
//! itself with [`Ui`]. Applications depend on this crate only.
//!
//! See `docs/applications/writing-an-app.md` for a walkthrough.
#![cfg_attr(not(test), no_std)]

mod app;
mod context;
mod event;
pub mod host;
mod settings;
pub mod state;

pub use app::{AppEntry, AppError, AppId, AppMetadata, AppState, Application, EventResult};
pub use context::{AppContext, SystemView, TimerError};
pub use event::{Action, Event, InputEvent, TimerId};
pub use settings::{Brightness, RepeatSpeed, Settings};

pub use astra_hal::{display, system, time::Timestamp};
pub use astra_ui::{Ui, embedded_graphics, icon::Icon, text, theme, widgets};
pub use core::time::Duration;
pub use heapless;
