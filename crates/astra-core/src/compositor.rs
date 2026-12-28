use astra_hal::display::{Display, HEIGHT, WIDTH};
use astra_ui::{
    embedded_graphics::pixelcolor::{IntoStorage, Rgb565},
    framebuffer::FrameBuffer,
};

/// Owns the framebuffer and sends only changed rows to the display.
///
/// Changes are found by comparing a 32-bit hash per row with the previous
/// frame. This costs 540 bytes instead of the 64,800 a second buffer needs.
/// A hash collision would leave a stale row until it changes again; the odds
/// are about one in four billion per changed row.
pub struct Compositor {
    frame: FrameBuffer,
    sent: [Option<u32>; HEIGHT],
}

impl Compositor {
    /// Creates a compositor that will send a full frame first. `const`, so it
    /// can live in a `static` instead of on a task stack.
    pub const fn new() -> Self {
        Self {
            frame: FrameBuffer::new(),
            sent: [None; HEIGHT],
        }
    }

    /// The last rendered frame.
    pub const fn frame(&self) -> &FrameBuffer {
        &self.frame
    }

    pub(crate) fn frame_mut(&mut self) -> &mut FrameBuffer {
        &mut self.frame
    }

    /// Sends changed rows, merging neighbours into one transfer. After an
    /// error the affected rows are sent again by the next call.
    pub(crate) fn present<D: Display>(&mut self, display: &mut D) -> Result<(), D::Error> {
        let rows = self.frame.pixels();
        let mut y = 0;
        while y < HEIGHT {
            let first = y;
            while y < HEIGHT {
                let hash = Some(hash_row(&rows[y * WIDTH..(y + 1) * WIDTH]));
                if self.sent[y] == hash {
                    break;
                }
                self.sent[y] = hash;
                y += 1;
            }
            if first == y {
                y += 1;
                continue;
            }
            let result = display.write_rows(first, &rows[first * WIDTH..y * WIDTH]);
            if result.is_err() {
                self.sent[first..y].fill(None);
                return result;
            }
        }
        Ok(())
    }
}

impl Default for Compositor {
    fn default() -> Self {
        Self::new()
    }
}

/// FNV-1a over 16-bit pixels.
fn hash_row(row: &[Rgb565]) -> u32 {
    row.iter().fold(0x811C_9DC5, |hash, pixel| {
        (hash ^ u32::from(pixel.into_storage())).wrapping_mul(0x0100_0193)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use astra_ui::embedded_graphics::{prelude::*, primitives::Rectangle};

    #[derive(Default)]
    struct Recorder {
        writes: Vec<(usize, usize)>,
        fail: bool,
    }

    impl Display for Recorder {
        type Error = ();
        fn write_rows(&mut self, first_row: usize, pixels: &[Rgb565]) -> Result<(), ()> {
            if self.fail {
                return Err(());
            }
            self.writes.push((first_row, pixels.len() / WIDTH));
            Ok(())
        }
        fn set_brightness(&mut self, _: u8) -> Result<(), ()> {
            Ok(())
        }
    }

    fn paint(compositor: &mut Compositor, y: i32, rows: u32) {
        let area = Rectangle::new(Point::new(5, y), Size::new(1, rows));
        compositor
            .frame_mut()
            .fill_solid(&area, Rgb565::WHITE)
            .unwrap();
    }

    #[test]
    fn sends_everything_once_and_then_only_changes() {
        let mut compositor = Compositor::new();
        let mut display = Recorder::default();
        compositor.present(&mut display).unwrap();
        compositor.present(&mut display).unwrap();
        paint(&mut compositor, 10, 3);
        paint(&mut compositor, 134, 1);
        compositor.present(&mut display).unwrap();
        assert_eq!(display.writes, [(0, 135), (10, 3), (134, 1)]);
    }

    #[test]
    fn failed_rows_are_sent_again() {
        let mut compositor = Compositor::new();
        let mut display = Recorder::default();
        compositor.present(&mut display).unwrap();
        paint(&mut compositor, 20, 2);
        display.fail = true;
        assert!(compositor.present(&mut display).is_err());
        display.fail = false;
        compositor.present(&mut display).unwrap();
        assert_eq!(display.writes, [(0, 135), (20, 2)]);
    }
}
