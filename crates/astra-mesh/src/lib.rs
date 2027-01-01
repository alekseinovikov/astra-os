//! Reads the packets of a MeshCore network and remembers what was heard.
//!
//! [`Decoder`] turns the bytes from the radio into [`Received`], and [`MeshLog`]
//! keeps the latest nodes and messages. There is nothing here to create or send a
//! packet, see `docs/adr/0012-mesh-receiver.md`.
//!
//! The format is described in `docs/packet_format.md` and `docs/payloads.md` of
//! <https://github.com/meshcore-dev/MeshCore>, read at commit 0ec9083. Where they
//! leave something open, this follows the source code there.
#![cfg_attr(not(test), no_std)]

mod decoder;
mod direct;
mod log;
mod packet;
mod payload;

pub use decoder::{Content, Decoder, Received, Signal};
pub use direct::{Contact, Identity, MAX_CONTACTS, owner_name};
pub use log::{HeardMessage, HeardNode, MAX_MESSAGES, MAX_NODES, MeshLog};
pub use packet::{Kind, MAX_FRAME, Packet};
pub use payload::{Addressee, Advert, Channel, Message, NodeKind, PUBLIC, Position};
