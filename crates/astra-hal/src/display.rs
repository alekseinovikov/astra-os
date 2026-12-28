//! Display output contract.

use embedded_graphics::pixelcolor::Rgb565;

/// Logical display width in pixels.
pub const WIDTH: usize = 240;
/// Logical display height in pixels.
pub const HEIGHT: usize = 135;

/// A panel, window or in-memory screen that accepts finished rows of pixels.
pub trait Display {
    /// Platform-specific transfer error.
    type Error;

    /// Writes full-width rows starting at `first_row`.
    ///
    /// `pixels` is row-major and its length is always a non-zero multiple of
    /// [`WIDTH`]. Rows never extend past [`HEIGHT`].
    fn write_rows(&mut self, first_row: usize, pixels: &[Rgb565]) -> Result<(), Self::Error>;

    /// Sets the backlight, from 1 to 100 percent. Called before the first
    /// frame and whenever the setting changes.
    fn set_brightness(&mut self, percent: u8) -> Result<(), Self::Error>;
}
