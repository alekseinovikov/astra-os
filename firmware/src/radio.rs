//! Listens and transmits on a thread of its own.
//!
//! It transmits without asking, as soon as a radio answers: messages of the owner and
//! confirmations. See `docs/adr/0014-sending.md`.

use std::{
    sync::mpsc::{self, Receiver, SyncSender},
    thread,
    time::{Duration, Instant},
};

use astra_cardputer::{MAX_PACKET, RadioError, Transceiver};
use astra_hal::{system::Radio, time::Timestamp};
use astra_mesh::{
    Channel, Contact, Decoder, Delivery, Joined, Outgoing, Received, Signal, Station, Task, airtime,
};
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

/// A packet takes at least 100 ms, so none is missed while listening.
const POLL: Duration = Duration::from_millis(10);
const RETRY: Duration = Duration::from_secs(10);
/// Checking a signature needs several kilobytes, and the station is about 14 KB, on the heap.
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
    /// A channel of MeshCore.
    Channel(Channel),
    /// Somebody the owner can write to.
    Contact(Contact),
    /// A packet was heard.
    Packet(Received),
    /// How far the message with this identifier got.
    Delivery(u32, Delivery),
}

/// What the system wants from the radio.
#[allow(clippy::large_enum_variant, reason = "they are rare")]
pub enum Command {
    /// The owner is in these channels now, besides those of MeshCore.
    Join(Joined),
    /// Sends a message.
    Send(Outgoing),
}

/// Opens the radio. It is called again after an error.
pub trait Open {
    /// Resets the chip and starts to listen.
    fn open(
        &mut self,
    ) -> Result<Transceiver<impl SpiDevice, impl InputPin, impl OutputPin, impl DelayNs>, RadioError>;
}

/// The ends of the queues for the system.
pub struct RadioLink {
    reports: Receiver<Report>,
    commands: SyncSender<Command>,
}

impl RadioLink {
    /// Takes the next report.
    pub fn next_report(&self) -> Option<Report> {
        self.reports.try_recv().ok()
    }

    /// Asks for something. Returns `false` if there is no radio, or if it is busy and
    /// too much is waiting already.
    #[must_use]
    pub fn command(&self, command: Command) -> bool {
        self.commands.try_send(command).is_ok()
    }
}

/// Starts to listen. Without a radio it only looks for the files of MeshCore.
pub fn radio_thread<R: Open + Send + 'static>(radio: Option<R>) -> std::io::Result<RadioLink> {
    let (sender, reports) = mpsc::sync_channel(QUEUE);
    let (commands, receiver) = mpsc::sync_channel(QUEUE);
    thread::Builder::new()
        .name("radio".into())
        .stack_size(STACK)
        .spawn(move || {
            let mut station = new_station();
            if let Some(name) = meshcore::load(&mut station) {
                send(&sender, Report::Owner(name));
                for channel in station.decoder.channels.all() {
                    if !channel.is_joined() {
                        send(&sender, Report::Channel(channel.clone()));
                    }
                }
                let mut contacts = station.decoder.contacts().to_vec();
                contacts.sort_by(|a, b| a.name.cmp(&b.name));
                for contact in contacts {
                    send(&sender, Report::Contact(contact));
                }
            }
            log::info!("radio: {} of {STACK} bytes of stack unused", unused_stack());
            if let Some(radio) = radio {
                let link = Link {
                    station,
                    reports: sender,
                    commands: receiver,
                    start: Instant::now(),
                };
                link.run(radio);
            }
        })?;
    Ok(RadioLink { reports, commands })
}

/// A function of its own, so that the 12 KB on the way to the heap do not stay on the
/// stack of the thread.
#[inline(never)]
fn new_station() -> Box<Station> {
    Box::new(Station::new(Decoder::new(), SETTINGS))
}

fn send(sender: &SyncSender<Report>, report: Report) {
    // Sending fails only after the system has stopped.
    let _ = sender.send(report);
}

/// This end of the queues.
struct Link {
    station: Box<Station>,
    reports: SyncSender<Report>,
    commands: Receiver<Command>,
    start: Instant,
}

impl Link {
    fn now(&self) -> Timestamp {
        Timestamp::from_millis(self.start.elapsed().as_millis() as u64)
    }

    /// Works for ever. After an error it starts the radio again, and logs only the
    /// first failure of a series.
    ///
    /// A chip that was in a wrong mode stays in reset until the next start of the
    /// system. It may have transmitted, and a new attempt could do so again.
    fn run(mut self, mut radio: impl Open) {
        let mut failing = false;
        loop {
            let result = radio.open().and_then(|mut radio| {
                log::info!("radio listens on {} Hz", SETTINGS.frequency_hz);
                failing = false;
                self.station.set_radio(true);
                send(&self.reports, Report::Listening(Some(SETTINGS)));
                self.work(&mut radio)
            });
            let Err::<(), _>(error) = result else { return };
            if !failing {
                log::error!("radio: {error:?}, trying again every {RETRY:?}");
                self.station.set_radio(false);
                send(&self.reports, Report::Listening(None));
            }
            if matches!(error, RadioError::Stopped(_)) {
                log::error!("the radio stays off");
                break;
            }
            failing = true;
            thread::sleep(RETRY);
        }
        // Nothing can be sent any more, and the system should know.
        self.station.set_radio(false);
        loop {
            self.take_commands();
            while let Some(Task::Report(id, delivery)) = self.station.poll(self.now()) {
                send(&self.reports, Report::Delivery(id, delivery));
            }
            thread::sleep(RETRY / 10);
        }
    }

    /// Carries out what the system wants.
    fn take_commands(&mut self) {
        while let Ok(command) = self.commands.try_recv() {
            match command {
                Command::Join(names) => self.station.decoder.channels.set_joined(&names),
                Command::Send(message) => {
                    let id = message.id;
                    if !self.station.send(message, self.now()) {
                        send(&self.reports, Report::Delivery(id, Delivery::Failed));
                    }
                }
            }
        }
    }

    fn work(
        &mut self,
        radio: &mut Transceiver<impl SpiDevice, impl InputPin, impl OutputPin, impl DelayNs>,
    ) -> Result<(), RadioError> {
        let mut buffer = [0; MAX_PACKET];
        loop {
            if let Some(packet) = radio.receive(&mut buffer)? {
                let signal = Signal {
                    rssi: packet.rssi,
                    snr_quarters: packet.snr_quarters,
                };
                let start = Instant::now();
                let frame = &buffer[..packet.length];
                let received = self.station.receive(frame, signal, self.now());
                // Not what it says: that may be private.
                log::info!(
                    "packet: {} bytes, {} dBm, read in {} ms, {} bytes of stack unused",
                    frame.len(),
                    signal.rssi,
                    start.elapsed().as_millis(),
                    unused_stack()
                );
                send(&self.reports, Report::Packet(received));
            }
            self.take_commands();
            while let Some(task) = self.station.poll(self.now()) {
                let report = match task {
                    Task::Report(id, delivery) => Some((id, delivery)),
                    Task::Transmit(frame) => {
                        let time = airtime(&SETTINGS, frame.len());
                        let start = Instant::now();
                        let sent = radio.transmit(&frame, time)?;
                        if sent {
                            log::info!(
                                "transmitted {} bytes in {} ms, expected {} ms",
                                frame.len(),
                                start.elapsed().as_millis(),
                                time.as_millis()
                            );
                        }
                        self.station.transmitted(sent, self.now())
                    }
                };
                if let Some((id, delivery)) = report {
                    send(&self.reports, Report::Delivery(id, delivery));
                }
            }
            thread::sleep(POLL);
        }
    }
}
