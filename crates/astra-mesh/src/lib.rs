//! Reads the packets of a MeshCore network and remembers what was heard.
//!
//! [`Decoder`] turns the bytes from the radio into [`Received`], and [`MeshLog`]
//! keeps the latest nodes and messages. [`Station`] decides what to send and when. See
//! `docs/adr/0012-mesh-receiver.md` and `docs/adr/0014-sending.md`.
//!
//! The format is described in `docs/packet_format.md` and `docs/payloads.md` of
//! <https://github.com/meshcore-dev/MeshCore>, read at commit 0ec9083. Where they
//! leave something open, this follows the source code there.
#![cfg_attr(not(test), no_std)]

mod book;
mod channels;
mod compose;
mod decoder;
mod direct;
mod log;
mod outbox;
mod packet;
mod payload;
mod region;
mod station;

pub use book::{BOOK_VERSION, OwnerRecord, read_channels, read_contacts, write_contacts};
pub use channels::{Channel, ChannelId, Channels, Joined, MAX_CHANNELS, MAX_JOINED, PUBLIC_KEY};
pub use compose::{Frame, MAX_TEXT, Reach};
pub use decoder::{Content, Decoder, Received, Signal};
pub use direct::{Contact, Identity, MAX_CONTACTS, contact_time, owner_name};
pub use log::{
    HeardNode, LoggedMessage, MAX_CHAT, MAX_LISTED_CONTACTS, MAX_MESSAGES, MAX_NODES, MeshLog, Way,
};
pub use outbox::{Airtime, Delivery, MAX_OUTGOING, Outgoing, Recipient, airtime};
pub use packet::{Kind, MAX_FRAME, Packet};
pub use payload::{Addressee, Advert, Message, NodeKind, Position};
pub use region::{Limits, Region};
pub use station::{ANNOUNCEMENT, Station, Task};
