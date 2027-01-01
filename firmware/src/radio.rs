//! Listens to the radio on a thread of its own.

use std::{
    sync::mpsc::{self, SyncSender},
    thread,
    time::{Duration, Instant},
};

use astra_cardputer::{MAX_PACKET, RadioError, Receiver};
use astra_hal::system::Radio;
use astra_mesh::{Decoder, Received, Signal};
use embedded_hal::{
    delay::DelayNs,
    digital::{InputPin, OutputPin},
    spi::SpiDevice,
};
use heapless::String;

use crate::{meshcore, system::unused_stack};

/// The settings of MeshCore in Europe, which are also what the owner used.
pub const SETTINGS: Radio = Radio {
    frequency_hz: 869_618_000,
    bandwidth_hz: 62_500,
    spreading_factor: 8,
};

/// A packet takes at least 100 ms, so none is missed.
const POLL: Duration = Duration::from_millis(10);
const RETRY: Duration = Duration::from_secs(10);
/// Checking a signature needs several kilobytes, and the decoder is about 9 KB.
const STACK: usize = 40 * 1024;
/// Reports between this thread and the system. When they are full, the thread
/// waits, and the chip overwrites packets that nobody has read.
const QUEUE: usize = 8;

/// News from the radio.
#[allow(clippy::large_enum_variant, reason = "nearly all are packets")]
pub enum Report {
    /// Messages to the owner can be read. This is the owner's name.
    Owner(String<32>),
    /// The radio started to listen, or stopped working.
    Listening(Option<Radio>),
    /// A packet was heard.
    Packet(Received),
}

/// Opens the radio. It is called again after an error.
pub trait Open {
    /// Resets the chip and starts to listen.
    fn open(
        &mut self,
    ) -> Result<Receiver<impl SpiDevice, impl InputPin, impl OutputPin, impl DelayNs>, RadioError>;
}

/// Starts to listen. Returns a function that takes the next report.
///
/// Without a radio it only looks for the files of MeshCore.
pub fn radio_thread<R: Open + Send + 'static>(
    radio: Option<R>,
) -> std::io::Result<impl FnMut() -> Option<Report> + Send + 'static> {
    let (sender, receiver) = mpsc::sync_channel(QUEUE);
    thread::Builder::new()
        .name("radio".into())
        .stack_size(STACK)
        .spawn(move || {
            let mut decoder = Box::new(Decoder::new());
            if let Some(name) = meshcore::load(&mut decoder) {
                send(&sender, Report::Owner(name));
            }
            log::info!("radio: {} of {STACK} bytes of stack unused", unused_stack());
            if let Some(radio) = radio {
                listen(radio, &mut decoder, &sender);
            }
        })?;
    Ok(move || receiver.try_recv().ok())
}

fn send(sender: &SyncSender<Report>, report: Report) {
    // Sending fails only after the system has stopped.
    let _ = sender.send(report);
}

/// Listens for ever. After an error it starts the radio again, and logs only the
/// first failure of a series.
///
/// A chip that left the receiving mode stays in reset until the next start of the
/// system. It may have transmitted, and a new attempt could do so again.
fn listen(mut radio: impl Open, decoder: &mut Decoder, sender: &SyncSender<Report>) {
    let mut failing = false;
    loop {
        let result = radio.open().and_then(|mut receiver| {
            log::info!("radio listens on {} Hz", SETTINGS.frequency_hz);
            failing = false;
            send(sender, Report::Listening(Some(SETTINGS)));
            receive(&mut receiver, |frame, signal| {
                let start = Instant::now();
                let received = decoder.decode(frame, signal);
                // Not what it says: that may be private.
                log::info!(
                    "packet: {} bytes, {} dBm, read in {} ms, {} bytes of stack unused",
                    frame.len(),
                    signal.rssi,
                    start.elapsed().as_millis(),
                    unused_stack()
                );
                send(sender, Report::Packet(received));
            })
        });
        let Err::<(), _>(error) = result else { return };
        if !failing {
            log::error!("radio: {error:?}, trying again every {RETRY:?}");
            send(sender, Report::Listening(None));
        }
        if matches!(error, RadioError::Stopped(_)) {
            log::error!("the radio stays off");
            return;
        }
        failing = true;
        thread::sleep(RETRY);
    }
}

fn receive(
    receiver: &mut Receiver<impl SpiDevice, impl InputPin, impl OutputPin, impl DelayNs>,
    mut report: impl FnMut(&[u8], Signal),
) -> Result<(), RadioError> {
    let mut buffer = [0; MAX_PACKET];
    loop {
        if let Some(packet) = receiver.receive(&mut buffer)? {
            let signal = Signal {
                rssi: packet.rssi,
                snr_quarters: packet.snr_quarters,
            };
            report(&buffer[..packet.length], signal);
        }
        thread::sleep(POLL);
    }
}
