//! UI framework for a fixed 240x135 RGB565 display.
//!
//! Drawing goes through [`Ui`], which clips everything to the area it was
//! given. Colours and fonts come from the [`theme::Theme`].
#![cfg_attr(not(test), no_std)]

mod action;
pub mod framebuffer;
pub mod icon;
pub mod text;
pub mod theme;
mod ui;
pub mod widgets;

pub use action::Action;
pub use embedded_graphics;
pub use ui::{Ui, text_width};
