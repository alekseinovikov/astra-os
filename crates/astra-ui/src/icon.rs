//! Monochrome 16x16 icons.

/// A 16x16 one-bit icon. The most significant bit is the leftmost pixel.
#[derive(Debug, PartialEq, Eq)]
pub struct Icon(pub [u16; 16]);

impl Icon {
    /// Icon width and height in pixels.
    pub const SIZE: u32 = 16;
}
