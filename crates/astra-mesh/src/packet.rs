/// Largest frame the radio can receive.
pub const MAX_FRAME: usize = 255;
const MAX_PATH: usize = 64;
const MAX_PAYLOAD: usize = 184;

/// What a packet carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A node announces itself.
    Advert,
    /// A text for everybody who has the key of a channel.
    ChannelText,
    /// A text for one node. Only that node can read it.
    DirectText,
    /// Confirms a message.
    Ack,
    /// The way to a node, often together with a confirmation.
    Path,
    /// Everything else, with its number in the protocol.
    Other(u8),
}

/// The outer structure of a packet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Packet<'a> {
    /// What the payload is.
    pub kind: Kind,
    /// For a flooded packet, how many nodes repeated it on its way here. `None` for
    /// a packet that follows a given route: its path lists the nodes still ahead.
    pub hops: Option<u8>,
    /// Number and size of the hashes in `path`, as in the packet.
    pub path_length: u8,
    /// Hashes of the nodes on the way.
    pub path: &'a [u8],
    /// The content, in a format that depends on the kind.
    pub payload: &'a [u8],
}

impl<'a> Packet<'a> {
    /// Splits a frame. `None` if it is damaged, or not from MeshCore, or in a
    /// version of the format that does not exist yet.
    pub fn parse(frame: &'a [u8]) -> Option<Self> {
        let (&header, rest) = frame.split_first()?;
        if header >> 6 != 0 {
            return None;
        }
        let route = header & 0x03;
        // Routes 0 and 3 carry two codes that limit the packet to a region.
        let rest = if matches!(route, 0 | 3) {
            rest.get(4..)?
        } else {
            rest
        };
        let (&path_length, rest) = rest.split_first()?;
        let (count, hash_size) = (path_length & 0x3F, usize::from(path_length >> 6) + 1);
        let path_size = usize::from(count) * hash_size;
        if hash_size > 3 || path_size > MAX_PATH {
            return None;
        }
        let (path, payload) = rest.split_at_checked(path_size)?;
        if payload.is_empty() || payload.len() > MAX_PAYLOAD {
            return None;
        }
        let kind = match header >> 2 & 0x0F {
            2 => Kind::DirectText,
            3 => Kind::Ack,
            4 => Kind::Advert,
            5 => Kind::ChannelText,
            8 => Kind::Path,
            other => Kind::Other(other),
        };
        let hops = matches!(route, 0 | 1).then_some(count);
        Some(Self {
            kind,
            hops,
            path_length,
            path,
            payload,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(frame: &[u8]) -> Option<(Kind, Option<u8>, &[u8])> {
        Packet::parse(frame).map(|p| (p.kind, p.hops, p.payload))
    }

    #[test]
    fn splits_header_path_and_payload() {
        // Flood, acknowledgement, two hops of one byte.
        let frame = [0x0D, 0x02, 0xAA, 0xBB, 1, 2];
        assert_eq!(parse(&frame), Some((Kind::Ack, Some(2), &[1, 2][..])));
        // Two hops of three bytes.
        let frame = [0x0D, 0x82, 1, 2, 3, 4, 5, 6, 9];
        assert_eq!(parse(&frame), Some((Kind::Ack, Some(2), &[9][..])));
        // With region codes.
        let frame = [0x0C, 7, 7, 7, 7, 0x00, 9];
        assert_eq!(parse(&frame), Some((Kind::Ack, Some(0), &[9][..])));
        // On a given route, the path is not where the packet has been.
        let frame = [0x0E, 0x01, 0xAA, 9];
        assert_eq!(parse(&frame), Some((Kind::Ack, None, &[9][..])));
    }

    #[test]
    fn rejects_what_cannot_be_right() {
        for frame in [
            &[][..],
            &[0x0D],
            &[0x0D, 0x00],
            &[0x0D, 0x02, 0xAA],
            &[0x0C, 7, 7, 7],
            // A later version, four-byte hashes, and a path that is too long.
            &[0x4D, 0x00, 1],
            &[0x0D, 0xC1, 1, 2, 3, 4, 5],
            &[&[0x0D, 0x7F][..], &[0; 200]].concat(),
            &[&[0x0D, 0x00][..], &[0; 185]].concat(),
        ] {
            assert_eq!(parse(frame), None, "{frame:?}");
        }
    }

    #[test]
    fn never_panics() {
        let mut state = 1_u32;
        for length in 0..=MAX_FRAME {
            for _ in 0..50 {
                let mut frame = [0; MAX_FRAME];
                for byte in &mut frame {
                    state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                    *byte = (state >> 16) as u8;
                }
                let _ = parse(&frame[..length]);
            }
        }
    }
}
