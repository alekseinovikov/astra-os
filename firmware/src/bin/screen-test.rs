//! Shows a test picture on the screen of the Cardputer ADV and fades the
//! backlight.
//!
//! For the first run on the device: it needs neither the keyboard nor storage and
//! writes nothing to the flash. It has not run on the device yet. QEMU has no
//! such screen, so there it only proves that the program starts.

use std::{
    sync::{Mutex, PoisonError},
    thread,
    time::{Duration, Instant},
};

use astra_cardputer::{SCREEN_BUFFER, Screen, ScreenError, TestImage};
use astra_hal::display::Display;
use astra_ui::{embedded_graphics::Drawable, framebuffer::FrameBuffer};
use esp_idf_svc::{
    hal::{
        delay::FreeRtos,
        gpio::{AnyIOPin, PinDriver},
        ledc::{LedcDriver, LedcTimerDriver, Resolution, config::TimerConfig},
        peripherals::Peripherals,
        spi::{
            Dma, SpiDeviceDriver, SpiDriver,
            config::{Config, DriverConfig},
        },
        units::FromValueType,
    },
    sys::{self, EspError},
};

/// Too large for a stack.
static FRAME: Mutex<FrameBuffer> = Mutex::new(FrameBuffer::new());

fn main() {
    sys::link_patches();
    esp_idf_svc::log::EspLogger::initialize_default();
    if let Err(error) = run() {
        log::error!("{error}");
    }
}

fn run() -> Result<(), EspError> {
    // Pins, clock and backlight frequency: docs/hardware/cardputer-adv.md.
    let peripherals = Peripherals::take()?;
    let pins = peripherals.pins;
    let bus = SpiDriver::new(
        peripherals.spi3,
        pins.gpio36,
        pins.gpio35,
        AnyIOPin::none(),
        &DriverConfig::new().dma(Dma::Auto(4096)),
    )?;
    let config = Config::new().baudrate(40.MHz().into()).write_only(true);
    let device = SpiDeviceDriver::new(bus, Some(pins.gpio37), &config)?;
    let timer = LedcTimerDriver::new(
        peripherals.ledc.timer0,
        &TimerConfig::new()
            .frequency(256.Hz())
            .resolution(Resolution::Bits9),
    )?;
    let backlight = LedcDriver::new(peripherals.ledc.channel0, timer, pins.gpio38)?;

    let mut buffer = Box::new([0; SCREEN_BUFFER]);
    let screen = Screen::new(
        device,
        PinDriver::output(pins.gpio34)?,
        PinDriver::output(pins.gpio33)?,
        backlight,
        &mut buffer,
        &mut FreeRtos,
    );
    if let Err(error) = screen.and_then(|mut screen| show(&mut screen)) {
        log::error!("screen: {error:?}");
    }
    Ok(())
}

fn show(screen: &mut impl Display<Error = ScreenError>) -> Result<(), ScreenError> {
    let mut frame = FRAME.lock().unwrap_or_else(PoisonError::into_inner);
    let Ok(()) = TestImage::new().draw(&mut *frame);

    screen.set_brightness(100)?;
    let start = Instant::now();
    screen.write_rows(0, frame.pixels())?;
    log::info!("test picture sent in {} us", start.elapsed().as_micros());
    log::info!("the white frame must touch all four edges, the triangle is top left");
    loop {
        for percent in (1..=100).chain((1..100).rev()) {
            screen.set_brightness(percent)?;
            thread::sleep(Duration::from_millis(20));
        }
        log::info!("backlight faded from 1 to 100 percent and back");
    }
}
