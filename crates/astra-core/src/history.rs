//! The stored form of a message. Every message is a document of its own, so that a new
//! one does not rewrite the others.

use astra_mesh::{Addressee, ChannelId, Delivery, LoggedMessage, Recipient, Signal, Way};
use astra_sdk::state::{StateError, StateReader, StateWriter};
use heapless::String;

pub(crate) const VERSION: u8 = 1;

/// Name of the document for a place in the log.
pub(crate) fn document(place: u8) -> String<8> {
    let digit = |n: u8| char::from(b'0' + n % 10);
    let mut name = String::new();
    // It always fits.
    let _ = name.push_str("mesh.m");
    let _ = name.push(digit(place / 10));
    let _ = name.push(digit(place));
    name
}

pub(crate) fn save(message: &LoggedMessage, out: &mut StateWriter<'_>) -> Result<(), StateError> {
    out.u32(message.id)?;
    out.u32(message.time)?;
    out.u8(message.unread.into())?;
    out.str(&message.text)?;
    match &message.way {
        Way::Received {
            sender,
            key,
            to,
            signal,
            hops,
        } => {
            match (to, key) {
                (Addressee::Channel(id), _) => {
                    out.u8(0)?;
                    out.bytes(&id.to_bytes())?;
                }
                (Addressee::Owner, key) => {
                    out.u8(1)?;
                    out.bytes(&key.unwrap_or_default())?;
                }
            }
            out.str(sender)?;
            out.u16(signal.rssi.cast_unsigned())?;
            out.u8(signal.snr_quarters.cast_unsigned())?;
            out.u8(hops.unwrap_or(u8::MAX))
        }
        Way::Sent { to, name, delivery } => {
            match to {
                Recipient::Channel(id) => {
                    out.u8(2)?;
                    out.bytes(&id.to_bytes())?;
                }
                Recipient::Contact(key) => {
                    out.u8(3)?;
                    out.bytes(key)?;
                }
            }
            out.str(name)?;
            out.u8(match delivery {
                Delivery::Waiting => 0,
                Delivery::Sent => 1,
                Delivery::Delivered => 2,
                Delivery::Failed => 3,
            })
        }
    }
}

pub(crate) fn load(version: u8, data: &mut StateReader<'_>) -> Result<LoggedMessage, StateError> {
    if version != VERSION {
        return Err(StateError);
    }
    let (id, time, unread) = (data.u32()?, data.u32()?, data.u8()? == 1);
    let text = text(data)?;
    let kind = data.u8()?;
    let way = match kind {
        0 | 1 => {
            let (to, key) = if kind == 0 {
                (Addressee::Channel(channel(data)?), None)
            } else {
                (Addressee::Owner, Some(key(data)?))
            };
            Way::Received {
                to,
                key,
                sender: self::text(data)?,
                signal: Signal {
                    rssi: data.u16()?.cast_signed(),
                    snr_quarters: data.u8()?.cast_signed(),
                },
                hops: Some(data.u8()?).filter(|hops| *hops != u8::MAX),
            }
        }
        2 | 3 => Way::Sent {
            to: if kind == 2 {
                Recipient::Channel(channel(data)?)
            } else {
                Recipient::Contact(key(data)?)
            },
            name: self::text(data)?,
            delivery: match data.u8()? {
                0 => Delivery::Waiting,
                1 => Delivery::Sent,
                2 => Delivery::Delivered,
                3 => Delivery::Failed,
                _ => return Err(StateError),
            },
        },
        _ => return Err(StateError),
    };
    Ok(LoggedMessage {
        id,
        at: None,
        time,
        text,
        way,
        unread,
    })
}

fn text<const N: usize>(data: &mut StateReader<'_>) -> Result<String<N>, StateError> {
    String::try_from(data.str()?).map_err(|_| StateError)
}

fn channel(data: &mut StateReader<'_>) -> Result<ChannelId, StateError> {
    let bytes = data.bytes(4)?.try_into().map_err(|_| StateError)?;
    Ok(ChannelId::from_bytes(bytes))
}

fn key(data: &mut StateReader<'_>) -> Result<[u8; 32], StateError> {
    data.bytes(32)?.try_into().map_err(|_| StateError)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_of_message_survives() {
        let channel = ChannelId::from_bytes([1, 2, 3, 4]);
        let received = |to, key, hops| Way::Received {
            sender: "Пётр".try_into().unwrap(),
            key,
            to,
            signal: Signal {
                rssi: -112,
                snr_quarters: -18,
            },
            hops,
        };
        let sent = |to, delivery| Way::Sent {
            to,
            name: "Mari".try_into().unwrap(),
            delivery,
        };
        let ways = [
            received(Addressee::Channel(channel), None, Some(3)),
            received(Addressee::Owner, Some([7; 32]), None),
            sent(Recipient::Channel(channel), Delivery::Sent),
            sent(Recipient::Contact([9; 32]), Delivery::Delivered),
        ];
        for way in ways {
            let message = LoggedMessage {
                id: 70_000,
                at: None,
                time: 1_800_000_000,
                text: "ж".repeat(86).as_str().try_into().unwrap(),
                way,
                unread: true,
            };
            let mut buffer = [0; 400];
            let mut out = StateWriter::new(&mut buffer);
            save(&message, &mut out).unwrap();
            let length = out.len();
            let read = |version, end| load(version, &mut StateReader::new(&buffer[..end]));
            assert_eq!(read(VERSION, length), Ok(message));
            assert_eq!(read(VERSION, length - 1), Err(StateError));
            assert_eq!(read(VERSION + 1, length), Err(StateError));
        }
        assert_eq!(document(63), "mesh.m63");
    }
}
