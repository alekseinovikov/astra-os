//! The simulated device.

use std::{convert::Infallible, time::Duration};

use app_bundle::Bundle;
use astra_core::{BootError, Compositor, Runtime};
use astra_hal::{
    display::Display,
    input::{KeyCode, KeyEvent, KeyPhase, Modifiers},
    system::{Battery, PlatformInfo, Radio, SystemStatus, TimeOfDay},
    time::Timestamp,
};
use astra_mesh::{Decoder, Signal};
use astra_ui::{embedded_graphics::pixelcolor::Rgb565, framebuffer::FrameBuffer};

use crate::{HostStorage, traffic};

/// Initial state of the simulated hardware.
#[derive(Clone, Copy, Debug)]
pub struct Config {
    /// Simulated battery; `None` simulates a device that cannot measure it.
    pub battery: Option<Battery>,
    /// Wall clock at boot; it advances with virtual time.
    pub clock: Option<TimeOfDay>,
    /// Simulated radio; `None` simulates a device without one.
    pub radio: Option<Radio>,
    /// Whether the packets of [`traffic`] arrive on their own.
    pub traffic: bool,
    /// Reported processor. Defaults to the host architecture, so tests that
    /// compare images have to set it.
    pub cpu: &'static str,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            battery: Some(Battery {
                percent: 87,
                charging: Some(false),
            }),
            clock: Some(TimeOfDay {
                hour: 14,
                minute: 32,
            }),
            radio: Some(traffic::RADIO),
            traffic: false,
            cpu: std::env::consts::ARCH,
        }
    }
}

/// Time between two packets that arrive on their own.
const TRAFFIC_INTERVAL: Duration = Duration::from_secs(12);

/// An in-memory panel that receives only the rows the system sends.
#[derive(Default)]
struct Screen {
    frame: FrameBuffer,
    brightness: u8,
}

impl Display for Screen {
    type Error = Infallible;

    fn write_rows(&mut self, first_row: usize, pixels: &[Rgb565]) -> Result<(), Infallible> {
        self.frame.write_rows(first_row, pixels);
        Ok(())
    }

    fn set_brightness(&mut self, percent: u8) -> Result<(), Infallible> {
        self.brightness = percent;
        Ok(())
    }
}

/// A complete simulated device.
pub struct Machine {
    runtime: Runtime<Bundle, HostStorage>,
    compositor: Compositor,
    screen: Screen,
    config: Config,
    now: Timestamp,
    decoder: Decoder,
    /// Number of the next packet of [`traffic`].
    packet: usize,
    next_packet: Option<Timestamp>,
}

impl Machine {
    /// Boots with empty in-memory storage.
    pub fn boot(config: Config) -> Result<Self, BootError> {
        Self::boot_with(config, HostStorage::memory())
    }

    /// Boots the system at time zero and draws the first frame.
    pub fn boot_with(config: Config, storage: HostStorage) -> Result<Self, BootError> {
        let platform = PlatformInfo {
            name: "Desktop simulator",
            cpu: config.cpu,
            simulated: true,
            version: env!("CARGO_PKG_VERSION"),
        };
        let now = Timestamp::BOOT;
        let mut runtime = Runtime::boot(Bundle::default(), storage, platform, now)?;
        runtime.set_mesh_owner(traffic::OWNER.chars().collect());
        let mut machine = Self {
            runtime,
            compositor: Compositor::new(),
            screen: Screen::default(),
            config,
            now,
            decoder: traffic::decoder(),
            packet: 0,
            next_packet: config.traffic.then_some(now + TRAFFIC_INTERVAL),
        };
        machine.step();
        Ok(machine)
    }

    /// What the panel shows.
    pub fn screen(&self) -> &FrameBuffer {
        &self.screen.frame
    }

    /// Simulated backlight in percent. It does not change the pixels of
    /// [`screen`](Self::screen), like a real backlight.
    pub fn brightness(&self) -> u8 {
        self.screen.brightness
    }

    /// The running system.
    pub fn runtime(&self) -> &Runtime<Bundle, HostStorage> {
        &self.runtime
    }

    /// Sends a raw key transition and lets the system react to it. Returns
    /// whether the screen was redrawn.
    pub fn key(&mut self, code: KeyCode, modifiers: Modifiers, phase: KeyPhase) -> bool {
        let event = KeyEvent {
            code,
            navigation: None,
            modifiers,
            phase,
        };
        // The queue is drained by every step, so there is always room.
        let _ = self.runtime.post_key(event);
        self.step()
    }

    /// Presses and releases a key.
    pub fn tap(&mut self, code: KeyCode) {
        self.key(code, Modifiers::default(), KeyPhase::Pressed);
        self.key(code, Modifiers::default(), KeyPhase::Released);
    }

    /// Types printable text.
    pub fn type_text(&mut self, text: &str) {
        for c in text.chars() {
            self.tap(KeyCode::Char(c));
        }
    }

    /// Advances virtual time, stopping at every deadline of the system.
    /// Returns whether the screen was redrawn.
    pub fn advance(&mut self, duration: Duration) -> bool {
        let target = self.now + duration;
        let mut redrawn = false;
        loop {
            let deadlines = [self.runtime.next_deadline(), self.next_packet];
            let Some(deadline) = deadlines
                .into_iter()
                .flatten()
                .min()
                .filter(|d| *d < target)
            else {
                break;
            };
            self.now = self.now.max(deadline);
            if self.next_packet.is_some_and(|time| time <= self.now) {
                let more = self.receive_next();
                self.next_packet = more.then_some(self.now + TRAFFIC_INTERVAL);
            }
            redrawn |= self.step();
        }
        self.now = target;
        redrawn | self.step()
    }

    /// Receives a frame, if there is a radio.
    pub fn receive(&mut self, frame: &[u8], signal: Signal) {
        if self.config.radio.is_some() {
            let received = self.decoder.decode(frame, signal);
            self.runtime.receive(received, self.now);
            self.step();
        }
    }

    /// Receives the next packet of [`traffic`]. Returns whether there was one.
    pub fn receive_next(&mut self) -> bool {
        let Some((frame, signal)) = traffic::packet(self.packet) else {
            return false;
        };
        self.packet += 1;
        self.receive(&frame, signal);
        true
    }

    /// Cuts the power without a shutdown and returns the storage.
    pub fn power_off(self) -> HostStorage {
        self.runtime.into_storage()
    }

    /// Shuts the system down and saves everything.
    pub fn shutdown(&mut self) {
        self.runtime.shutdown();
    }

    fn step(&mut self) -> bool {
        self.runtime.set_status(SystemStatus {
            battery: self.config.battery,
            clock: self.config.clock.map(|start| clock_at(start, self.now)),
            // The host heap says nothing about the device.
            memory: None,
            radio: self.config.radio,
        });
        self.runtime.tick(self.now);
        let Ok(redrawn) = self.runtime.render(&mut self.compositor, &mut self.screen);
        redrawn
    }
}

fn clock_at(start: TimeOfDay, now: Timestamp) -> TimeOfDay {
    let minutes = u64::from(start.hour) * 60 + u64::from(start.minute) + now.as_millis() / 60_000;
    TimeOfDay {
        hour: (minutes / 60 % 24) as u8,
        minute: (minutes % 60) as u8,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_wraps_at_midnight() {
        let start = TimeOfDay {
            hour: 23,
            minute: 59,
        };
        let at = |ms| {
            let t = clock_at(start, Timestamp::from_millis(ms));
            (t.hour, t.minute)
        };
        assert_eq!(at(59_999), (23, 59));
        assert_eq!(at(60_000), (0, 0));
    }
}
