//! The hardware of the Cardputer ADV. Screen and keyboard work on the device,
//! the battery level looks plausible there.
//!
//! Pins, clocks and addresses come from `docs/hardware/cardputer-adv.md`.

use std::{sync::mpsc, thread, time::Duration};

use astra_cardputer::{Keyboard, SCREEN_BUFFER, Screen};
use astra_hal::input::KeyEvent;
use embedded_hal::i2c::I2c;
use esp_idf_svc::{
    hal::{
        adc::ADC1,
        delay::FreeRtos,
        gpio::{
            AnyIOPin, Gpio8, Gpio9, Gpio10, Gpio33, Gpio34, Gpio35, Gpio36, Gpio37, Gpio38, Output,
            PinDriver,
        },
        i2c::{I2C0, I2cConfig, I2cDriver},
        ledc::{CHANNEL0, LedcDriver, LedcTimerDriver, Resolution, TIMER0, config::TimerConfig},
        peripherals::Peripherals,
        spi::{
            Dma, SPI3, SpiDeviceDriver, SpiDriver,
            config::{Config, DriverConfig},
        },
        units::FromValueType,
    },
    sys::EspError,
};

/// The controller scans the keys every 25 ms.
const KEYBOARD_POLL: Duration = Duration::from_millis(10);
const KEYBOARD_RETRY: Duration = Duration::from_secs(1);
const KEYBOARD_STACK: usize = 8 * 1024;
/// Key events between the keyboard and the system.
const KEY_QUEUE: usize = 32;

/// The screen with the peripherals it is connected to.
pub type CardputerScreen = Screen<
    'static,
    SpiDeviceDriver<'static, SpiDriver<'static>>,
    PinDriver<'static, Output>,
    PinDriver<'static, Output>,
    LedcDriver<'static>,
>;

/// The chip's peripherals for the screen.
pub struct ScreenPort {
    spi: SPI3<'static>,
    clock: Gpio36<'static>,
    data: Gpio35<'static>,
    select: Gpio37<'static>,
    data_command: Gpio34<'static>,
    reset: Gpio33<'static>,
    backlight: Gpio38<'static>,
    timer: TIMER0<'static>,
    channel: CHANNEL0<'static>,
}

/// The chip's peripherals for the keyboard.
pub struct KeyboardPort {
    i2c: I2C0<'static>,
    data: Gpio8<'static>,
    clock: Gpio9<'static>,
}

/// The chip's peripherals for measuring the battery. The code that uses them is
/// in the program `cardputer`, see there.
pub struct BatteryPort {
    /// Converter 1, to which the pin belongs.
    pub adc: ADC1<'static>,
    /// Half of the battery voltage.
    pub pin: Gpio10<'static>,
}

/// Takes the peripherals. Works once.
pub fn ports() -> Result<(ScreenPort, KeyboardPort, BatteryPort), EspError> {
    let Peripherals {
        pins,
        spi3,
        ledc,
        i2c0,
        adc1,
        ..
    } = Peripherals::take()?;
    let screen = ScreenPort {
        spi: spi3,
        clock: pins.gpio36,
        data: pins.gpio35,
        select: pins.gpio37,
        data_command: pins.gpio34,
        reset: pins.gpio33,
        backlight: pins.gpio38,
        timer: ledc.timer0,
        channel: ledc.channel0,
    };
    let keyboard = KeyboardPort {
        i2c: i2c0,
        data: pins.gpio8,
        clock: pins.gpio9,
    };
    let battery = BatteryPort {
        adc: adc1,
        pin: pins.gpio10,
    };
    Ok((screen, keyboard, battery))
}

impl ScreenPort {
    /// Starts the screen. It is black and dark until it is used.
    pub fn open(self) -> Result<CardputerScreen, String> {
        let pins = |e: EspError| format!("screen pins: {e}");
        let bus = SpiDriver::new(
            self.spi,
            self.clock,
            self.data,
            AnyIOPin::none(),
            &DriverConfig::new().dma(Dma::Auto(4096)),
        )
        .map_err(pins)?;
        let config = Config::new().baudrate(40.MHz().into()).write_only(true);
        let timer = TimerConfig::new()
            .frequency(256.Hz())
            .resolution(Resolution::Bits9);
        let timer = LedcTimerDriver::new(self.timer, &timer).map_err(pins)?;
        Screen::new(
            SpiDeviceDriver::new(bus, Some(self.select), &config).map_err(pins)?,
            PinDriver::output(self.data_command).map_err(pins)?,
            PinDriver::output(self.reset).map_err(pins)?,
            LedcDriver::new(self.channel, timer, self.backlight).map_err(pins)?,
            // Used until power-off.
            Box::leak(Box::new([0; SCREEN_BUFFER])),
            &mut FreeRtos,
        )
        .map_err(|e| format!("screen: {e:?}"))
    }
}

impl KeyboardPort {
    /// Opens the bus. It is not known yet whether a keyboard answers.
    pub fn open(self) -> Result<I2cDriver<'static>, EspError> {
        let config = I2cConfig::new().baudrate(400.kHz().into());
        I2cDriver::new(self.i2c, self.data, self.clock, &config)
    }
}

/// Reads the keyboard on a thread of its own, because a transfer that fails
/// blocks for up to a second. Returns a function that takes the next key.
///
/// If the system falls behind by [`KEY_QUEUE`] events, the thread waits. Keys
/// that the controller cannot store then are lost, and the driver releases
/// everything that is held.
pub fn keyboard_thread(
    port: KeyboardPort,
) -> std::io::Result<impl FnMut() -> Option<KeyEvent> + Send + 'static> {
    let (sender, receiver) = mpsc::sync_channel(KEY_QUEUE);
    thread::Builder::new()
        .name("keyboard".into())
        .stack_size(KEYBOARD_STACK)
        .spawn(move || match port.open() {
            // Sending fails only after the system has stopped.
            Ok(bus) => watch_keyboard(bus, |event| {
                let _ = sender.send(event);
            }),
            Err(error) => log::error!("no keyboard, I2C: {error}"),
        })?;
    Ok(move || receiver.try_recv().ok())
}

/// Reports key events for ever. After an error it starts the keyboard again,
/// once a second, and logs only the first failure of a series.
pub fn watch_keyboard(mut bus: impl I2c, mut report: impl FnMut(KeyEvent)) {
    let mut failing = false;
    loop {
        let result = Keyboard::new(&mut bus).and_then(|mut keyboard| {
            log::info!("keyboard ready");
            failing = false;
            loop {
                keyboard.poll(&mut report)?;
                thread::sleep(KEYBOARD_POLL);
            }
        });
        let Err::<(), _>(error) = result else { return };
        if !failing {
            log::error!("keyboard: {error:?}, trying again every second");
        }
        failing = true;
        thread::sleep(KEYBOARD_RETRY);
    }
}
