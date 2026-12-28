//! TCA8418 keypad controller. Section numbers refer to the datasheet SCPS215G.

use embedded_hal::i2c::I2c;

/// Section 8.6.1.
pub const ADDRESS: u8 = 0x34;
/// Events the chip stores (8.3.1.3).
pub const FIFO: usize = 10;

const CFG: u8 = 0x01;
const INT_STAT: u8 = 0x02;
const KEY_LCK_EC: u8 = 0x03;
const KEY_EVENT_A: u8 = 0x04;
const KP_GPIO1: u8 = 0x1D;

/// Interrupt line on key events.
const KE_IEN: u8 = 1 << 0;
/// Overflow is reported only if both bits are set (8.6.4, errata). The oldest
/// event is dropped then instead of the newest.
const OVR_FLOW_IEN: u8 = 1 << 3;
const OVR_FLOW_M: u8 = 1 << 5;

/// In `INT_STAT`.
const OVR_FLOW_INT: u8 = 1 << 3;

/// The chip may still be configured by a program that ran before a restart, so
/// everything that matters is written, even if it is the default.
const SETUP: [(u8, u8); 14] = [
    // No interrupts during the setup.
    (CFG, 0),
    // Not locked.
    (KEY_LCK_EC, 0),
    // Rows 0 to 6 and columns 0 to 7 form the matrix.
    (KP_GPIO1, 0x7F),
    (KP_GPIO1 + 1, 0xFF),
    (KP_GPIO1 + 2, 0x00),
    // The unused pins report neither events nor interrupts: GPI_EM, GPIO_INT_EN.
    (0x20, 0),
    (0x21, 0),
    (0x22, 0),
    (0x1A, 0),
    (0x1B, 0),
    (0x1C, 0),
    // Debouncing on.
    (0x29, 0),
    (0x2A, 0),
    (0x2B, 0),
];

/// A key that went down or up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RawKey {
    pub row: u8,
    pub column: u8,
    pub pressed: bool,
}

/// What one poll found.
#[derive(Clone, Copy, Debug, Default)]
pub struct Events {
    /// Events were lost before the ones in `keys`.
    pub overflow: bool,
    keys: [u8; FIFO],
}

impl Events {
    /// The events in the order in which they happened.
    pub fn keys(&self) -> impl Iterator<Item = RawKey> {
        self.keys.into_iter().filter_map(decode)
    }
}

/// Table 1 and section 8.3.1.3. Zero means that there is no event, and numbers
/// above 80 belong to pins outside the matrix.
fn decode(raw: u8) -> Option<RawKey> {
    let number = (raw & 0x7F).checked_sub(1).filter(|n| *n < 80)?;
    Some(RawKey {
        row: number / 10,
        column: number % 10,
        pressed: raw & 0x80 != 0,
    })
}

#[derive(Debug)]
pub struct Tca8418<I>(I);

impl<I: I2c> Tca8418<I> {
    /// Configures the chip and drops events from before.
    pub fn new(bus: I) -> Result<Self, I::Error> {
        let mut chip = Self(bus);
        for (register, value) in SETUP {
            chip.write(register, value)?;
        }
        chip.poll()?;
        chip.write(CFG, KE_IEN | OVR_FLOW_IEN | OVR_FLOW_M)?;
        Ok(chip)
    }

    /// Reads all stored events. Costs one register read if there are none.
    pub fn poll(&mut self) -> Result<Events, I::Error> {
        let mut events = Events::default();
        let status = self.read(INT_STAT)?;
        if status == 0 {
            return Ok(events);
        }
        events.overflow = status & OVR_FLOW_INT != 0;
        for slot in &mut events.keys {
            *slot = self.read(KEY_EVENT_A)?;
            if *slot == 0 {
                break;
            }
        }
        // Only what was seen is cleared. The chip keeps the key flag while there
        // are unread events, so events that arrive now are not lost (8.6.2.2).
        self.write(INT_STAT, status)?;
        Ok(events)
    }

    fn read(&mut self, register: u8) -> Result<u8, I::Error> {
        let mut value = [0];
        self.0.write_read(ADDRESS, &[register], &mut value)?;
        Ok(value[0])
    }

    fn write(&mut self, register: u8, value: u8) -> Result<(), I::Error> {
        self.0.write(ADDRESS, &[register, value])
    }
}
