//! Receiver on the Cap LoRa-1262: an SX1262 behind an antenna switch.
//!
//! **This driver must never transmit.** Three things see to it:
//!
//! - The commands that start a transmission are not in this file, and a test checks
//!   what is sent to the chip.
//! - Every poll checks that the chip is receiving. In any other mode it is reset at
//!   once and stays in reset. This is not theoretical: a first version left the bytes
//!   sent while reading undefined, and the chip reported that it was transmitting.
//! - DIO2 does not control the antenna switch, so that stays on the receiver.
//!
//! Commands and registers are from the SX1261/2 datasheet by Semtech. The order
//! follows RadioLib and MeshCore, see `docs/hardware/cardputer-adv.md`.

use astra_hal::system::Radio;
use embedded_hal::{
    delay::DelayNs,
    digital::{InputPin, OutputPin},
    i2c::I2c,
    spi::{Operation, SpiDevice},
};

/// Longest packet the chip can receive.
pub const MAX_PACKET: usize = 255;

/// I/O expander PI4IOE5V6408 on the Cap.
const EXPANDER: u8 = 0x43;

/// Connects the antenna to the chip. Fails if the Cap is not attached.
pub fn connect_antenna<I: I2c>(bus: &mut I) -> Result<(), I::Error> {
    // Output 0 high, then an output, then no longer floating. The others stay
    // inputs.
    for command in [[0x05, 0x01], [0x03, 0x01], [0x07, 0xFE]] {
        bus.write(EXPANDER, &command)?;
    }
    Ok(())
}

/// Why the radio does not work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RadioError {
    /// The bus reported an error.
    Bus,
    /// A pin reported an error.
    Pin,
    /// No SX1262 answered.
    NotFound,
    /// The chip did not get ready in time.
    Busy,
    /// The driver does not support these settings.
    Settings,
    /// The chip reports faults, as in its command `GetDeviceErrors`.
    Fault(u16),
    /// The chip was not receiving any more, and has been reset. This is its status.
    Stopped(u8),
}

/// A packet in the buffer, and how well it was received.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reception {
    /// Bytes at the start of the buffer.
    pub length: usize,
    /// Strength in dBm.
    pub rssi: i16,
    /// Signal-to-noise ratio in quarters of a decibel.
    pub snr_quarters: i8,
}

mod command {
    pub const SET_STANDBY: u8 = 0x80;
    pub const SET_RX: u8 = 0x82;
    pub const SET_REGULATOR_MODE: u8 = 0x96;
    pub const CALIBRATE: u8 = 0x89;
    pub const CALIBRATE_IMAGE: u8 = 0x98;
    pub const WRITE_REGISTER: u8 = 0x0D;
    pub const READ_REGISTER: u8 = 0x1D;
    pub const READ_BUFFER: u8 = 0x1E;
    pub const SET_IRQ: u8 = 0x08;
    pub const GET_IRQ: u8 = 0x12;
    pub const CLEAR_IRQ: u8 = 0x02;
    pub const SET_DIO3_AS_TCXO: u8 = 0x97;
    pub const SET_FREQUENCY: u8 = 0x86;
    pub const SET_PACKET_TYPE: u8 = 0x8A;
    pub const SET_MODULATION: u8 = 0x8B;
    pub const SET_PACKET: u8 = 0x8C;
    pub const SET_BUFFER_BASE: u8 = 0x8F;
    pub const GET_RX_BUFFER: u8 = 0x13;
    pub const GET_PACKET_STATUS: u8 = 0x14;
    pub const GET_ERRORS: u8 = 0x17;
    pub const CLEAR_ERRORS: u8 = 0x07;
}

const IQ_CONFIG: u16 = 0x0736;
const SYNC_WORD: u16 = 0x0740;
const RX_GAIN: u16 = 0x08AC;

/// The sync word of private networks, which MeshCore uses. It is also what the
/// register holds after a reset.
const PRIVATE: [u8; 2] = [0x14, 0x24];

/// Mode in the status of the chip. Transmitting is 6.
const RECEIVING: u8 = 5;

const RX_DONE: u16 = 1 << 1;
const HEADER_ERROR: u16 = 1 << 5;
const CRC_ERROR: u16 = 1 << 6;

/// The receiver.
#[derive(Debug)]
pub struct Receiver<S, B, R, D> {
    bus: S,
    busy: B,
    reset: R,
    delay: D,
}

impl<S: SpiDevice, B: InputPin, R: OutputPin, D: DelayNs> Receiver<S, B, R, D> {
    /// Resets the chip and starts listening for packets of MeshCore.
    ///
    /// The bus may run at up to 16 MHz in mode 0. `busy` is an output of the chip.
    /// Call [`connect_antenna`] first, or almost nothing will be heard.
    pub fn new(bus: S, busy: B, reset: R, delay: D, settings: &Radio) -> Result<Self, RadioError> {
        let mut radio = Self {
            bus,
            busy,
            reset,
            delay,
        };
        radio.reset.set_low().map_err(|_| RadioError::Pin)?;
        radio.delay.delay_ms(1);
        radio.reset.set_high().map_err(|_| RadioError::Pin)?;
        radio.delay.delay_ms(5);
        let result = radio.start(settings);
        radio.or_reset(result)?;
        Ok(radio)
    }

    /// After an error nothing is known about the chip. In reset it does nothing.
    fn or_reset<T>(&mut self, result: Result<T, RadioError>) -> Result<T, RadioError> {
        if result.is_err() {
            let _ = self.reset.set_low();
        }
        result
    }

    fn start(&mut self, settings: &Radio) -> Result<(), RadioError> {
        let Radio {
            frequency_hz,
            bandwidth_hz,
            spreading_factor,
        } = *settings;
        // The image calibration below is for this band.
        if !(863_000_000..=870_000_000).contains(&frequency_hz)
            || !(7..=12).contains(&spreading_factor)
        {
            return Err(RadioError::Settings);
        }
        let bandwidth = match bandwidth_hz {
            62_500 => 3,
            125_000 => 4,
            250_000 => 5,
            _ => return Err(RadioError::Settings),
        };

        // Without a chip the lines float and read as anything.
        self.wait().map_err(|_| RadioError::NotFound)?;
        let mut word = [0; 2];
        self.read_register(SYNC_WORD, &mut word)?;
        if word != PRIVATE {
            return Err(RadioError::NotFound);
        }

        // On its internal oscillator.
        self.write(&[command::SET_STANDBY, 0])?;
        // Until the external oscillator is configured, it counts as broken.
        self.write(&[command::CLEAR_ERRORS, 0, 0])?;
        // It gets 1.8 V from DIO3 and has 5 ms to start, in steps of 15.625 us.
        self.write(&[command::SET_DIO3_AS_TCXO, 2, 0, 1, 0x40])?;
        self.write(&[command::CALIBRATE, 0x7F])?;
        self.write(&[command::SET_REGULATOR_MODE, 1])?;

        self.write(&[command::SET_PACKET_TYPE, 1])?;
        self.write(&[command::CALIBRATE_IMAGE, 0xD7, 0xDB])?;
        // In steps of 32 MHz / 2^25.
        let steps = ((u64::from(frequency_hz) << 25) / 32_000_000) as u32;
        let [f3, f2, f1, f0] = steps.to_be_bytes();
        self.write(&[command::SET_FREQUENCY, f3, f2, f1, f0])?;
        // Symbols of 16.38 ms and longer need an optimisation.
        let slow = (1_u32 << spreading_factor) * 1000 / (bandwidth_hz / 1000) >= 16_380;
        // The coding rate is only for sending. A packet names its own.
        self.write(&[
            command::SET_MODULATION,
            spreading_factor,
            bandwidth,
            1,
            u8::from(slow),
        ])?;
        // Preamble of 32 symbols, the longest MeshCore uses. A header with the
        // length, any length, with a checksum, not inverted.
        self.write(&[command::SET_PACKET, 0, 32, 0, MAX_PACKET as u8, 1, 0])?;
        // Known limitation 15.4 of the datasheet: needed for IQ that is not inverted.
        let mut iq = [0];
        self.read_register(IQ_CONFIG, &mut iq)?;
        self.write_register(IQ_CONFIG, iq[0] | 0x04)?;
        // More sensitive, for 0.6 mA more.
        self.write_register(RX_GAIN, 0x96)?;

        self.write(&[command::SET_BUFFER_BASE, 0, 0])?;
        let [high, low] = (RX_DONE | HEADER_ERROR | CRC_ERROR).to_be_bytes();
        self.write(&[command::SET_IRQ, high, low, 0, 0, 0, 0, 0, 0])?;
        self.clear_irq()?;

        let mut errors = [0; 3];
        self.read(&[command::GET_ERRORS], &mut errors)?;
        let errors = u16::from_be_bytes([errors[1], errors[2]]);
        if errors != 0 {
            return Err(RadioError::Fault(errors));
        }
        // Until told otherwise.
        self.write(&[command::SET_RX, 0xFF, 0xFF, 0xFF])?;
        self.delay.delay_ms(10);
        self.pending().map(|_| ())
    }

    /// Takes a packet that has arrived. Packets with a wrong checksum are skipped.
    ///
    /// Call this at least every 100 ms: the chip stores packets one after another
    /// in 256 bytes and overwrites the oldest ones. After an error the chip is in
    /// reset, and a new receiver is needed.
    pub fn receive(
        &mut self,
        buffer: &mut [u8; MAX_PACKET],
    ) -> Result<Option<Reception>, RadioError> {
        let result = self.take(buffer);
        self.or_reset(result)
    }

    fn take(&mut self, buffer: &mut [u8; MAX_PACKET]) -> Result<Option<Reception>, RadioError> {
        let irq = self.pending()?;
        if irq & (RX_DONE | HEADER_ERROR | CRC_ERROR) == 0 {
            return Ok(None);
        }
        let mut place = [0; 3];
        self.read(&[command::GET_RX_BUFFER], &mut place)?;
        let [_, length, start] = place;
        let mut quality = [0; 4];
        self.read(&[command::GET_PACKET_STATUS], &mut quality)?;
        self.clear_irq()?;
        if irq & RX_DONE == 0 || irq & (HEADER_ERROR | CRC_ERROR) != 0 || length == 0 {
            return Ok(None);
        }
        let length = usize::from(length);
        self.read(&[command::READ_BUFFER, start, 0], &mut buffer[..length])?;
        Ok(Some(Reception {
            length,
            rssi: -i16::from(quality[1]) / 2,
            snr_quarters: quality[2] as i8,
        }))
    }

    /// What has happened, if the chip is receiving.
    fn pending(&mut self) -> Result<u16, RadioError> {
        let mut answer = [0; 3];
        self.read(&[command::GET_IRQ], &mut answer)?;
        let [status, high, low] = answer;
        if status >> 4 & 7 == RECEIVING {
            Ok(u16::from_be_bytes([high, low]))
        } else {
            Err(RadioError::Stopped(status))
        }
    }

    fn clear_irq(&mut self) -> Result<(), RadioError> {
        self.write(&[command::CLEAR_IRQ, 0x43, 0xFF])
    }

    /// Waits until the chip accepts a command.
    fn wait(&mut self) -> Result<(), RadioError> {
        // The longest wait is for the calibration with 3.5 ms, after the oscillator.
        for _ in 0..500 {
            if self.busy.is_low().map_err(|_| RadioError::Pin)? {
                return Ok(());
            }
            self.delay.delay_us(100);
        }
        Err(RadioError::Busy)
    }

    fn write(&mut self, data: &[u8]) -> Result<(), RadioError> {
        self.wait()?;
        self.bus.write(data).map_err(|_| RadioError::Bus)
    }

    /// The chip needs zeros while it answers. `Operation::Read` would send anything.
    fn read(&mut self, command: &[u8], answer: &mut [u8]) -> Result<(), RadioError> {
        self.wait()?;
        answer.fill(0);
        self.bus
            .transaction(&mut [
                Operation::Write(command),
                Operation::TransferInPlace(answer),
            ])
            .map_err(|_| RadioError::Bus)
    }

    fn read_register(&mut self, address: u16, answer: &mut [u8]) -> Result<(), RadioError> {
        let [high, low] = address.to_be_bytes();
        self.read(&[command::READ_REGISTER, high, low, 0], answer)
    }

    fn write_register(&mut self, address: u16, value: u8) -> Result<(), RadioError> {
        let [high, low] = address.to_be_bytes();
        self.write(&[command::WRITE_REGISTER, high, low, value])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::{cell::Cell, convert::Infallible};
    use embedded_hal::{digital, i2c, spi};
    use std::rc::Rc;

    const SETTINGS: Radio = Radio {
        frequency_hz: 869_618_000,
        bandwidth_hz: 62_500,
        spreading_factor: 8,
    };

    /// Answers like the chip, as far as the driver asks.
    struct Chip {
        written: Vec<Vec<u8>>,
        sync_word: [u8; 2],
        errors: u8,
        mode: u8,
        irq: u16,
        memory: [u8; 256],
        /// Length and start of the latest packet.
        packet: [u8; 2],
        quality: [u8; 3],
    }

    impl Default for Chip {
        fn default() -> Self {
            Self {
                written: Vec::new(),
                sync_word: PRIVATE,
                errors: 0x20,
                mode: 2,
                irq: 0,
                memory: [0; 256],
                packet: [0; 2],
                quality: [0; 3],
            }
        }
    }

    impl Chip {
        fn answer(&self, command: &[u8]) -> Vec<u8> {
            let status = self.mode << 4 | 2;
            let [high, low] = self.irq.to_be_bytes();
            match command {
                [0x1D, 0x07, 0x40, 0] => self.sync_word.to_vec(),
                [0x1D, 0x07, 0x36, 0] => vec![0x0D & !0x04],
                [0x17] => vec![status, 0, self.errors],
                [0x12] => vec![status, high, low],
                [0x13] => [&[status][..], &self.packet].concat(),
                [0x14] => [&[status][..], &self.quality].concat(),
                [0x1E, start, 0] => {
                    let mut memory = self.memory;
                    memory.rotate_left(usize::from(*start));
                    memory.to_vec()
                }
                _ => panic!("unexpected question {command:02X?}"),
            }
        }
    }

    impl spi::ErrorType for Chip {
        type Error = Infallible;
    }

    impl SpiDevice for Chip {
        fn transaction(&mut self, operations: &mut [Operation<'_, u8>]) -> Result<(), Infallible> {
            match operations {
                [Operation::Write(data)] => {
                    self.written.push(data.to_vec());
                    match data[0] {
                        0x07 => self.errors = 0,
                        0x82 => self.mode = 5,
                        0x02 => self.irq = 0,
                        _ => {}
                    }
                }
                [
                    Operation::Write(command),
                    Operation::TransferInPlace(answer),
                ] => {
                    assert!(answer.iter().all(|b| *b == 0), "only zeros while reading");
                    let bytes = self.answer(command);
                    answer.copy_from_slice(&bytes[..answer.len()]);
                }
                _ => panic!("unexpected transfer"),
            }
            Ok(())
        }
    }

    /// A pin that stays high or low.
    struct Pin(bool);

    impl digital::ErrorType for Pin {
        type Error = Infallible;
    }

    impl InputPin for Pin {
        fn is_high(&mut self) -> Result<bool, Infallible> {
            Ok(self.0)
        }
        fn is_low(&mut self) -> Result<bool, Infallible> {
            Ok(!self.0)
        }
    }

    /// The reset pin. The test keeps a second reference to its level.
    #[derive(Clone, Default)]
    struct Reset(Rc<Cell<bool>>);

    impl digital::ErrorType for Reset {
        type Error = Infallible;
    }

    impl OutputPin for Reset {
        fn set_low(&mut self) -> Result<(), Infallible> {
            self.0.set(false);
            Ok(())
        }
        fn set_high(&mut self) -> Result<(), Infallible> {
            self.0.set(true);
            Ok(())
        }
    }

    struct NoDelay;

    impl DelayNs for NoDelay {
        fn delay_ns(&mut self, _: u32) {}
    }

    type Radio1262 = Receiver<Chip, Pin, Reset, NoDelay>;

    fn open(chip: Chip, busy: bool, settings: &Radio) -> Result<Radio1262, RadioError> {
        let reset = Reset::default();
        let result = Receiver::new(chip, Pin(busy), reset.clone(), NoDelay, settings);
        assert_eq!(
            reset.0.get(),
            result.is_ok(),
            "a chip that fails stays in reset"
        );
        result
    }

    fn listening() -> Radio1262 {
        open(Chip::default(), false, &SETTINGS).unwrap()
    }

    #[test]
    fn listens_with_the_settings_of_the_network() {
        let radio = listening();
        let written = &radio.bus.written;
        let position = |command: &[u8]| {
            written
                .iter()
                .position(|w| w == command)
                .unwrap_or_else(|| panic!("{command:02X?} is missing"))
        };
        // 869.618 MHz * 2^25 / 32 MHz = 0x3659_E353
        let frequency = position(&[0x86, 0x36, 0x59, 0xE3, 0x53]);
        let packet_type = position(&[0x8A, 1]);
        let modulation = position(&[0x8B, 8, 3, 1, 0]);
        let packet = position(&[0x8C, 0, 32, 0, 255, 1, 0]);
        assert!(packet_type < frequency && packet_type < modulation && modulation < packet);
        assert!(position(&[0x97, 2, 0, 1, 0x40]) < position(&[0x89, 0x7F]));
        position(&[0x0D, 0x07, 0x36, 0x0D]);
        assert_eq!(written.last().unwrap()[..], [0x82, 0xFF, 0xFF, 0xFF]);
    }

    #[test]
    fn slow_symbols_are_optimised() {
        let settings = Radio {
            spreading_factor: 11,
            bandwidth_hz: 125_000,
            ..SETTINGS
        };
        let radio = open(Chip::default(), false, &settings).unwrap();
        assert!(radio.bus.written.contains(&vec![0x8B, 11, 4, 1, 1]));
    }

    /// SetTx, continuous wave, endless preamble, channel activity detection (it can
    /// go on to transmit), output power, amplifier, and filling the buffer.
    #[test]
    fn never_sends_a_command_for_transmitting() {
        let mut radio = listening();
        radio.bus.irq = RX_DONE;
        radio.receive(&mut [0; MAX_PACKET]).unwrap();
        for command in &radio.bus.written {
            let forbidden = [0x83, 0xD1, 0xD2, 0xC5, 0x8E, 0x95, 0x0E];
            assert!(!forbidden.contains(&command[0]), "{command:02X?}");
        }
    }

    #[test]
    fn takes_a_packet_that_wraps_around_the_memory() {
        let mut radio = listening();
        let mut buffer = [0; MAX_PACKET];
        assert_eq!(radio.receive(&mut buffer), Ok(None));
        let chip = &mut radio.bus;
        chip.irq = RX_DONE;
        chip.packet = [4, 254];
        chip.quality = [181, (-18_i8) as u8, 0];
        (chip.memory[254], chip.memory[255]) = (1, 2);
        (chip.memory[0], chip.memory[1]) = (3, 4);
        let expected = Reception {
            length: 4,
            rssi: -90,
            snr_quarters: -18,
        };
        assert_eq!(radio.receive(&mut buffer), Ok(Some(expected)));
        assert_eq!(buffer[..4], [1, 2, 3, 4]);
        assert_eq!(radio.receive(&mut buffer), Ok(None), "only once");
    }

    #[test]
    fn damaged_packets_are_skipped() {
        let mut radio = listening();
        for irq in [RX_DONE | CRC_ERROR, HEADER_ERROR, RX_DONE | HEADER_ERROR] {
            radio.bus.irq = irq;
            radio.bus.packet = [4, 0];
            assert_eq!(radio.receive(&mut [0; MAX_PACKET]), Ok(None));
            assert_eq!(radio.bus.irq, 0);
        }
    }

    #[test]
    fn a_missing_or_broken_chip_is_an_error() {
        let result = |chip, busy, settings: &Radio| open(chip, busy, settings).err();
        let silent = Chip {
            sync_word: [0xFF; 2],
            ..Chip::default()
        };
        assert_eq!(result(silent, false, &SETTINGS), Some(RadioError::NotFound));
        assert_eq!(
            result(Chip::default(), true, &SETTINGS),
            Some(RadioError::NotFound)
        );
        let american = Radio {
            frequency_hz: 915_000_000,
            ..SETTINGS
        };
        assert_eq!(
            result(Chip::default(), false, &american),
            Some(RadioError::Settings)
        );
    }

    #[test]
    fn a_chip_that_does_not_receive_is_reset_at_once() {
        // Standby, and transmitting.
        for mode in [2, 6] {
            let mut radio = listening();
            assert!(radio.reset.0.get());
            radio.bus.mode = mode;
            radio.bus.irq = RX_DONE;
            let result = radio.receive(&mut [0; MAX_PACKET]);
            assert_eq!(result, Err(RadioError::Stopped(mode << 4 | 2)));
            assert!(!radio.reset.0.get());
        }
    }

    #[test]
    fn the_antenna_is_connected_by_one_output() {
        struct Bus(Vec<(u8, Vec<u8>)>);
        impl i2c::ErrorType for Bus {
            type Error = Infallible;
        }
        impl I2c for Bus {
            fn transaction(
                &mut self,
                address: u8,
                operations: &mut [i2c::Operation<'_>],
            ) -> Result<(), Infallible> {
                for operation in operations {
                    let i2c::Operation::Write(data) = operation else {
                        panic!("nothing is read");
                    };
                    self.0.push((address, data.to_vec()));
                }
                Ok(())
            }
        }
        let mut bus = Bus(Vec::new());
        connect_antenna(&mut bus).unwrap();
        let expected = [[5, 1], [3, 1], [7, 0xFE]].map(|w| (0x43, w.to_vec()));
        assert_eq!(bus.0, expected);
    }
}
