//! Astra OS in Espressif's QEMU, with its virtual panel for output and the serial
//! port for keys. The program for the Cardputer is `cardputer`.

mod panel;

use std::{
    collections::VecDeque,
    io::Read,
    time::{Duration, Instant},
};

use astra_firmware::{cardputer::CardputerRadio, radio::radio_thread, storage};
use astra_hal::{
    input::{KeyCode, KeyEvent, KeyPhase, Modifiers},
    system::PlatformInfo,
};
use astra_terminal::Decoder;

use crate::panel::QemuPanel;

/// Silence after which ESC is a key and not the start of a sequence.
const ESCAPE_TIMEOUT: Duration = Duration::from_millis(50);

fn main() {
    esp_idf_svc::sys::link_patches();
    esp_idf_svc::log::EspLogger::initialize_default();

    let platform = PlatformInfo {
        name: "ESP32-S3 in QEMU",
        cpu: "Xtensa LX7",
        simulated: true,
        version: env!("CARGO_PKG_VERSION"),
    };
    let mut keys = SerialKeys::new();
    let storage = storage::open();
    // Imports the files of MeshCore, if there are any. QEMU has no radio.
    let radio_link = match radio_thread(None::<CardputerRadio>, storage.clone()) {
        Ok(radio_link) => radio_link,
        Err(error) => return log::error!("radio thread: {error}"),
    };
    astra_firmware::start(
        platform,
        storage,
        || QemuPanel::new().map_err(|e| format!("display: {e}")),
        move || keys.next(),
        // QEMU has none.
        || None,
        radio_link,
    );
}

/// Keys typed in the terminal.
struct SerialKeys {
    decoder: Decoder,
    last_byte: Instant,
    /// At most two events for each byte of one read.
    waiting: VecDeque<KeyEvent>,
}

impl SerialKeys {
    fn new() -> Self {
        Self {
            decoder: Decoder::new(),
            last_byte: Instant::now(),
            waiting: VecDeque::new(),
        }
    }

    fn next(&mut self) -> Option<KeyEvent> {
        if self.waiting.is_empty() {
            self.read();
        }
        self.waiting.pop_front()
    }

    fn read(&mut self) {
        let mut bytes = [0; 16];
        // Without input this radio_link an error instead of waiting.
        let length = std::io::stdin().read(&mut bytes).unwrap_or(0);
        for byte in &bytes[..length] {
            self.last_byte = Instant::now();
            if let Some(code) = self.decoder.push(*byte) {
                self.tap(code);
            }
        }
        if self.last_byte.elapsed() >= ESCAPE_TIMEOUT
            && let Some(code) = self.decoder.idle()
        {
            self.tap(code);
        }
    }

    /// Presses and releases a key, since a terminal does not report releases.
    fn tap(&mut self, code: KeyCode) {
        for phase in [KeyPhase::Pressed, KeyPhase::Released] {
            self.waiting.push_back(KeyEvent {
                code,
                navigation: None,
                modifiers: Modifiers::default(),
                phase,
            });
        }
    }
}
