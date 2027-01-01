use astra_hal::display::{Display, HEIGHT, WIDTH};
use embedded_graphics::pixelcolor::{Rgb565, RgbColor};
use embedded_hal::{
    delay::DelayNs,
    digital::{self, OutputPin},
    pwm::{self, SetDutyCycle},
    spi::{self, SpiDevice},
};
use mipidsi::{
    Builder, InitError,
    interface::{SpiError, SpiInterface},
    models::ST7789,
    options::{
        ColorInversion, ColorOrder, HorizontalRefreshOrder, Orientation, RefreshOrder, Rotation,
        VerticalRefreshOrder,
    },
};

/// Size of the transfer buffer: eight rows. Below the 4096 bytes that the
/// ESP32-S3 sends in one DMA transfer.
pub const SCREEN_BUFFER: usize = 8 * WIDTH * 2;

/// What went wrong with the screen. The chip itself cannot report anything.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenError {
    /// The transfer failed.
    Spi(spi::ErrorKind),
    /// The data/command or the reset pin failed.
    Pin(digital::ErrorKind),
    /// The backlight could not be set.
    Backlight(pwm::ErrorKind),
    /// The settings in this file contradict each other.
    Configuration,
}

impl<S: spi::Error, P: digital::Error> From<SpiError<S, P>> for ScreenError {
    fn from(error: SpiError<S, P>) -> Self {
        match error {
            SpiError::Spi(error) => Self::Spi(error.kind()),
            SpiError::Dc(error) => Self::Pin(error.kind()),
        }
    }
}

/// The built-in screen, an ST7789V2 with 240x135 visible pixels.
///
/// The settings are those of M5GFX for this board, with two exceptions. Voltages and
/// gamma stay as the chip comes. The colour order is RGB: with BGR, which M5GFX
/// sets, red and blue were swapped on the device.
pub struct Screen<'a, S: SpiDevice, D: OutputPin, R: OutputPin, B> {
    panel: mipidsi::Display<SpiInterface<'a, S, D>, ST7789, R>,
    backlight: B,
}

impl<'a, S, D, R, B> Screen<'a, S, D, R, B>
where
    S: SpiDevice,
    D: OutputPin,
    R: OutputPin,
    B: SetDutyCycle,
{
    /// Resets the panel and clears it. This blocks for about 0.3 seconds.
    ///
    /// The bus may run at 40 MHz in mode 0. The backlight stays off until
    /// [`Display::set_brightness`], because the memory of the panel holds noise
    /// after power-on.
    pub fn new(
        bus: S,
        data_command: D,
        reset: R,
        mut backlight: B,
        buffer: &'a mut [u8; SCREEN_BUFFER],
        delay: &mut impl DelayNs,
    ) -> Result<Self, ScreenError> {
        set_duty(&mut backlight, 0)?;
        // The glass is mounted sideways and shows a part of the chip's memory.
        let panel = Builder::new(ST7789, SpiInterface::new(bus, data_command, buffer))
            .reset_pin(reset)
            .display_size(HEIGHT as u16, WIDTH as u16)
            .display_offset(52, 40)
            .orientation(Orientation::new().rotate(Rotation::Deg90))
            .color_order(ColorOrder::Rgb)
            .invert_colors(ColorInversion::Inverted)
            .refresh_order(RefreshOrder::new(
                VerticalRefreshOrder::TopToBottom,
                HorizontalRefreshOrder::RightToLeft,
            ))
            .init(delay)
            .map_err(|error| match error {
                InitError::Interface(error) => error.into(),
                InitError::ResetPin(error) => ScreenError::Pin(digital::Error::kind(&error)),
                InitError::InvalidConfiguration(_) => ScreenError::Configuration,
            })?;
        let mut screen = Self { panel, backlight };
        let black = core::iter::repeat_n(Rgb565::BLACK, WIDTH * HEIGHT);
        screen.send(0, HEIGHT, black)?;
        Ok(screen)
    }

    fn send(
        &mut self,
        first_row: usize,
        rows: usize,
        pixels: impl Iterator<Item = Rgb565>,
    ) -> Result<(), ScreenError> {
        let (top, bottom) = (first_row as u16, (first_row + rows - 1) as u16);
        self.panel
            .set_pixels(0, top, WIDTH as u16 - 1, bottom, pixels)?;
        Ok(())
    }
}

impl<S, D, R, B> Display for Screen<'_, S, D, R, B>
where
    S: SpiDevice,
    D: OutputPin,
    R: OutputPin,
    B: SetDutyCycle,
{
    type Error = ScreenError;

    fn write_rows(&mut self, first_row: usize, pixels: &[Rgb565]) -> Result<(), ScreenError> {
        self.send(first_row, pixels.len() / WIDTH, pixels.iter().copied())
    }

    /// Starts at 1/16 of the full duty like M5GFX, which treats less as dark.
    fn set_brightness(&mut self, percent: u8) -> Result<(), ScreenError> {
        let duty = 16 + u32::from(percent.min(100)) * 240 / 100;
        set_duty(&mut self.backlight, duty)
    }
}

/// Sets the backlight in 1/256 of the full duty.
fn set_duty(backlight: &mut impl SetDutyCycle, duty: u32) -> Result<(), ScreenError> {
    let duty = u32::from(backlight.max_duty_cycle()) * duty / 256;
    backlight
        .set_duty_cycle(duty as u16)
        .map_err(|error| ScreenError::Backlight(pwm::Error::kind(&error)))
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use astra_ui::framebuffer::FrameBuffer;
    use embedded_graphics::{Drawable, pixelcolor::raw::RawU16, prelude::*};
    use embedded_hal::spi::Operation;
    use std::{boxed::Box, cell::RefCell, rc::Rc, vec, vec::Vec};

    /// Memory of the chip: 240 columns, 320 pages.
    const COLUMNS: usize = 240;
    const PAGES: usize = 320;

    /// Behaves like the chip as far as the datasheet describes what is used.
    struct Chip {
        memory: Vec<u16>,
        data: bool,
        command: u8,
        arguments: Vec<u8>,
        window: [u16; 4],
        written: usize,
        address_mode: u8,
        pixel_format: u8,
        inverted: bool,
        awake: bool,
        on: bool,
        reset_low: bool,
        /// Since the last reset.
        clock_ns: u64,
        duty: u16,
        /// Duty while the memory held noise.
        noise_duty: u16,
        fail: bool,
    }

    impl Chip {
        fn noise() -> Self {
            Self {
                memory: vec![0xDEAD; COLUMNS * PAGES],
                data: false,
                command: 0,
                arguments: vec![],
                window: [0; 4],
                written: 0,
                address_mode: 0,
                pixel_format: 0x66,
                inverted: false,
                awake: false,
                on: false,
                reset_low: false,
                clock_ns: 0,
                duty: u16::MAX,
                noise_duty: 0,
                fail: false,
            }
        }

        fn receive(&mut self, byte: u8) {
            if !self.data {
                // Section 7.4.5: 120 ms from the reset to "sleep out".
                assert!(self.clock_ns >= 5_000_000, "too early after the reset");
                self.command = byte;
                self.arguments.clear();
                self.written = 0;
                match byte {
                    0x11 => {
                        assert!(self.clock_ns >= 120_000_000, "sleep out too early");
                        self.awake = true;
                    }
                    0x20 => self.inverted = false,
                    0x21 => self.inverted = true,
                    0x29 => self.on = true,
                    0x13 | 0x2A..=0x2C | 0x36 | 0x3A => {}
                    _ => panic!("unexpected command {byte:#x}"),
                }
                return;
            }
            self.arguments.push(byte);
            let pair = |i: usize| u16::from_be_bytes([self.arguments[i], self.arguments[i + 1]]);
            match (self.command, self.arguments.len()) {
                (0x2A, 4) => (self.window[0], self.window[1]) = (pair(0), pair(2)),
                (0x2B, 4) => (self.window[2], self.window[3]) = (pair(0), pair(2)),
                (0x36, 1) => self.address_mode = byte,
                (0x3A, 1) => self.pixel_format = byte,
                (0x2C, 2) => {
                    let pixel = pair(0);
                    self.arguments.clear();
                    self.store(pixel);
                }
                _ => {}
            }
        }

        /// Section 8.12: the address mode maps a position to the memory.
        fn store(&mut self, pixel: u16) {
            let [left, right, top, bottom] = self.window.map(usize::from);
            let width = right - left + 1;
            let (x, y) = (left + self.written % width, top + self.written / width);
            assert!(y <= bottom, "more pixels than the window holds");
            self.written += 1;
            let bit = |n: u8| self.address_mode & (1 << n) != 0;
            let (mut column, mut page) = if bit(5) { (y, x) } else { (x, y) };
            if bit(6) {
                column = COLUMNS - 1 - column;
            }
            if bit(7) {
                page = PAGES - 1 - page;
            }
            self.memory[page * COLUMNS + column] = pixel;
        }

        /// What somebody in front of the device sees. The glass covers columns
        /// 52 to 186 and pages 40 to 279, and page 40 is on the left.
        fn seen(&self) -> Vec<u16> {
            assert!(self.awake && self.on && self.inverted);
            assert_eq!(self.pixel_format & 0x07, 5, "16 bits per pixel");
            // Seen on the device: this bit swaps red and blue.
            assert_eq!(self.address_mode & 0x08, 0, "colour order");
            (0..HEIGHT)
                .flat_map(|y| (0..WIDTH).map(move |x| (40 + x) * COLUMNS + 186 - y))
                .map(|address| self.memory[address])
                .collect()
        }
    }

    #[derive(Clone)]
    struct Wire(Rc<RefCell<Chip>>);
    struct DataCommand(Wire);
    struct Reset(Wire);

    impl spi::ErrorType for Wire {
        type Error = spi::ErrorKind;
    }
    impl SpiDevice for Wire {
        fn transaction(&mut self, ops: &mut [Operation<'_, u8>]) -> Result<(), spi::ErrorKind> {
            let mut chip = self.0.borrow_mut();
            if chip.fail {
                return Err(spi::ErrorKind::Other);
            }
            for operation in ops {
                let Operation::Write(bytes) = operation else {
                    panic!("the driver only writes")
                };
                assert!(bytes.len() <= SCREEN_BUFFER);
                bytes.iter().for_each(|byte| chip.receive(*byte));
            }
            Ok(())
        }
    }
    impl digital::ErrorType for DataCommand {
        type Error = digital::ErrorKind;
    }
    impl OutputPin for DataCommand {
        fn set_low(&mut self) -> Result<(), digital::ErrorKind> {
            self.0.0.borrow_mut().data = false;
            Ok(())
        }
        fn set_high(&mut self) -> Result<(), digital::ErrorKind> {
            self.0.0.borrow_mut().data = true;
            Ok(())
        }
    }
    impl digital::ErrorType for Reset {
        type Error = digital::ErrorKind;
    }
    impl OutputPin for Reset {
        fn set_low(&mut self) -> Result<(), digital::ErrorKind> {
            let mut chip = self.0.0.borrow_mut();
            chip.reset_low = true;
            chip.clock_ns = 0;
            Ok(())
        }
        fn set_high(&mut self) -> Result<(), digital::ErrorKind> {
            let mut chip = self.0.0.borrow_mut();
            assert!(
                chip.reset_low && chip.clock_ns >= 10_000,
                "reset pulse too short"
            );
            chip.clock_ns = 0;
            Ok(())
        }
    }
    impl DelayNs for Wire {
        fn delay_ns(&mut self, ns: u32) {
            self.0.borrow_mut().clock_ns += u64::from(ns);
        }
    }
    impl pwm::ErrorType for Wire {
        type Error = pwm::ErrorKind;
    }
    impl SetDutyCycle for Wire {
        fn max_duty_cycle(&self) -> u16 {
            512
        }
        fn set_duty_cycle(&mut self, duty: u16) -> Result<(), pwm::ErrorKind> {
            let mut chip = self.0.borrow_mut();
            chip.duty = duty;
            if chip.memory.contains(&0xDEAD) && chip.on {
                chip.noise_duty = duty;
            }
            Ok(())
        }
    }

    type TestScreen = Screen<'static, Wire, DataCommand, Reset, Wire>;

    fn screen() -> (Rc<RefCell<Chip>>, TestScreen) {
        let chip = Rc::new(RefCell::new(Chip::noise()));
        let wire = Wire(chip.clone());
        let screen = Screen::new(
            wire.clone(),
            DataCommand(wire.clone()),
            Reset(wire.clone()),
            wire.clone(),
            Box::leak(Box::new([0; SCREEN_BUFFER])),
            &mut wire.clone(),
        )
        .unwrap();
        (chip, screen)
    }

    fn raw(pixels: &[Rgb565]) -> Vec<u16> {
        pixels
            .iter()
            .map(|p| RawU16::from(*p).into_inner())
            .collect()
    }

    fn picture() -> Box<FrameBuffer> {
        let mut frame = Box::new(FrameBuffer::new());
        crate::TestImage::new().draw(frame.as_mut()).unwrap();
        frame
    }

    #[test]
    fn starts_black_with_the_backlight_off() {
        let (chip, _screen) = screen();
        let chip = chip.borrow();
        assert!(chip.seen().iter().all(|pixel| *pixel == 0));
        assert_eq!((chip.duty, chip.noise_duty), (0, 0));
    }

    #[test]
    fn uses_the_same_geometry_as_m5gfx() {
        let (chip, _screen) = screen();
        let chip = chip.borrow();
        // Panel_LCD.hpp, rotation 1. Offsets from setRotation.
        assert_eq!(chip.address_mode, 0x40 | 0x20 | 0x04);
        assert_eq!(chip.window, [40, 40 + 239, 53, 53 + 134]);
    }

    #[test]
    fn a_frame_appears_upright_and_complete() {
        let (chip, mut screen) = screen();
        let frame = picture();
        screen.write_rows(0, frame.pixels()).unwrap();
        assert!(chip.borrow().seen() == raw(frame.pixels()));
    }

    #[test]
    fn single_rows_replace_only_themselves() {
        let (chip, mut screen) = screen();
        let frame = picture();
        for (first, rows) in [(0, 1), (57, 20), (134, 1)] {
            let part = first * WIDTH..(first + rows) * WIDTH;
            screen
                .write_rows(first, &frame.pixels()[part.clone()])
                .unwrap();
            let mut expected = vec![0; WIDTH * HEIGHT];
            expected[part.clone()].copy_from_slice(&raw(&frame.pixels()[part]));
            assert!(chip.borrow().seen() == expected, "row {first}");
            let black = vec![Rgb565::BLACK; rows * WIDTH];
            screen.write_rows(first, &black).unwrap();
        }
    }

    #[test]
    fn brightness_never_turns_the_backlight_off() {
        let (chip, mut screen) = screen();
        let mut last = 0;
        for percent in 1..=100 {
            screen.set_brightness(percent).unwrap();
            let duty = chip.borrow().duty;
            assert!(duty > last);
            last = duty;
        }
        assert_eq!(last, 512);
    }

    #[test]
    fn a_failed_transfer_is_reported_and_can_be_repeated() {
        let (chip, mut screen) = screen();
        let frame = picture();
        chip.borrow_mut().fail = true;
        let result = screen.write_rows(0, frame.pixels());
        assert_eq!(result, Err(ScreenError::Spi(spi::ErrorKind::Other)));
        chip.borrow_mut().fail = false;
        screen.write_rows(0, frame.pixels()).unwrap();
        assert!(chip.borrow().seen() == raw(frame.pixels()));
    }
}
