//! Shows a test picture on the screen of the Cardputer ADV and fades the
//! backlight.
//!
//! For the first run on the device: it needs neither the keyboard nor storage and
//! writes nothing to the flash. It has not run on the device yet. QEMU has no
//! such screen, so there it only proves that the program starts.

use std::{
    fmt::Debug,
    sync::{Mutex, PoisonError},
    thread,
    time::{Duration, Instant},
};

use astra_cardputer::TestImage;
use astra_firmware::cardputer;
use astra_hal::display::Display;
use astra_ui::{embedded_graphics::Drawable, framebuffer::FrameBuffer};

/// Too large for a stack.
static FRAME: Mutex<FrameBuffer> = Mutex::new(FrameBuffer::new());

fn main() {
    esp_idf_svc::sys::link_patches();
    esp_idf_svc::log::EspLogger::initialize_default();
    if let Err(error) = run() {
        log::error!("{error}");
    }
}

fn run() -> Result<(), String> {
    let (screen, ..) = cardputer::ports().map_err(|e| e.to_string())?;
    show(&mut screen.open()?).map_err(|e| format!("screen: {e:?}"))
}

fn show<E: Debug>(screen: &mut impl Display<Error = E>) -> Result<(), E> {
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
