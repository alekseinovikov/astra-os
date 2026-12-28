//! Contracts between the portable system and a platform (simulator or device).
//!
//! This crate holds plain data types and narrow traits only. It must not know
//! about SDL, ESP-IDF or any other concrete platform.
#![cfg_attr(not(test), no_std)]

pub mod display;
pub mod input;
pub mod storage;
pub mod system;
pub mod time;
