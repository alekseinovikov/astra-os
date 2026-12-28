//! The single full-screen framebuffer.

use core::convert::Infallible;

use astra_hal::display::{HEIGHT, WIDTH};
use embedded_graphics::{pixelcolor::Rgb565, prelude::*, primitives::Rectangle};

/// A full RGB565 frame: 64,800 bytes. Allocate exactly one.
pub struct FrameBuffer {
    pixels: [Rgb565; WIDTH * HEIGHT],
}

impl FrameBuffer {
    /// Creates a black frame. `const`, so it can live in a `static`.
    pub const fn new() -> Self {
        Self {
            pixels: [Rgb565::new(0, 0, 0); WIDTH * HEIGHT],
        }
    }

    /// All pixels in row-major order.
    pub const fn pixels(&self) -> &[Rgb565] {
        &self.pixels
    }

    /// The colour at a position, or `None` outside the display.
    pub fn pixel(&self, x: usize, y: usize) -> Option<Rgb565> {
        if x >= WIDTH {
            return None;
        }
        self.pixels.get(y * WIDTH + x).copied()
    }

    /// Replaces full rows starting at `first_row`; anything outside is ignored.
    pub fn write_rows(&mut self, first_row: usize, rows: &[Rgb565]) {
        for (dst, src) in self.pixels.iter_mut().skip(first_row * WIDTH).zip(rows) {
            *dst = *src;
        }
    }
}

impl Default for FrameBuffer {
    fn default() -> Self {
        Self::new()
    }
}

impl OriginDimensions for FrameBuffer {
    fn size(&self) -> Size {
        Size::new(WIDTH as u32, HEIGHT as u32)
    }
}

impl DrawTarget for FrameBuffer {
    type Color = Rgb565;
    type Error = Infallible;

    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Pixel<Self::Color>>,
    {
        for Pixel(point, color) in pixels {
            let (Ok(x), Ok(y)) = (usize::try_from(point.x), usize::try_from(point.y)) else {
                continue;
            };
            if x < WIDTH && y < HEIGHT {
                self.pixels[y * WIDTH + x] = color;
            }
        }
        Ok(())
    }

    fn fill_solid(&mut self, area: &Rectangle, color: Self::Color) -> Result<(), Self::Error> {
        let area = area.intersection(&self.bounding_box());
        let x = area.top_left.x as usize;
        let width = area.size.width as usize;
        for y in area.rows() {
            let start = y as usize * WIDTH + x;
            self.pixels[start..start + width].fill(color);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drawing_outside_the_display_is_ignored() {
        let mut fb = FrameBuffer::new();
        let points = [(-1, 0), (0, -1), (240, 0), (0, 135), (i32::MAX, i32::MIN)];
        fb.draw_iter(points.map(|(x, y)| Pixel(Point::new(x, y), Rgb565::WHITE)))
            .unwrap();
        fb.fill_solid(
            &Rectangle::new(Point::new(300, 300), Size::new(10, 10)),
            Rgb565::WHITE,
        )
        .unwrap();
        assert!(fb.pixels().iter().all(|p| *p == Rgb565::BLACK));
    }

    #[test]
    fn fill_is_clamped_to_the_edges() {
        let mut fb = FrameBuffer::new();
        fb.fill_solid(
            &Rectangle::new(Point::new(238, 133), Size::new(50, 50)),
            Rgb565::WHITE,
        )
        .unwrap();
        let lit = fb.pixels().iter().filter(|p| **p == Rgb565::WHITE).count();
        assert_eq!(lit, 4);
        assert_eq!(fb.pixel(239, 134), Some(Rgb565::WHITE));
        assert_eq!(fb.pixel(240, 0), None);
    }

    #[test]
    fn frame_size_matches_the_memory_budget() {
        assert_eq!(size_of::<FrameBuffer>(), 64_800);
    }
}
