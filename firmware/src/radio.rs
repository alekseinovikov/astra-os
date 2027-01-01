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
    ANNOUNCEMENT, Channel, Contact, Decoder, Delivery, Identity, Joined, Outgoing, OwnerRecord,
    Reach, Received, Region, Signal, Station, Task, airtime,
};
use embedded_hal::{
    delay::DelayNs,
    digital::{InputPin, OutputPin},
    spi::SpiDevice,
};
use esp_idf_svc::sys;
use heapless::String;

use crate::{book::Book, meshcore, storage::Partition, system::unused_stack};

/// A packet takes at least 100 ms, so none is missed while listening.
const POLL: Duration = Duration::from_millis(10);
const RETRY: Duration = Duration::from_secs(10);
/// New contacts are stored at most this often, to spare the flash.
const SAVE_INTERVAL: Duration = Duration::from_secs(60);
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
    /// A channel that was not joined by name.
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
    /// The owner is in these channels now, besides those in the book.
    Join(Joined),
    /// The region was chosen. Until then the radio stays off.
    Region(&'static Region),
    /// The owner chose a name. Without keys, this creates them.
    Owner(String<32>),
    /// Announces the owner.
    Announce(Reach),
    /// Sends a message.
    Send(Outgoing),
}

/// Opens the radio. It is called again after an error.
pub trait Open {
    /// Resets the chip and starts to listen.
    fn open(
        &mut self,
        settings: &Radio,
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

/// Starts to listen. Without a radio it only keeps who the owner is. The first time,
/// it takes that over from MeshCore.
///
/// Call this before anything uses the ADC, see [`random_seed`].
pub fn radio_thread<R: Open + Send + 'static>(
    radio: Option<R>,
    storage: Option<Partition>,
) -> std::io::Result<RadioLink> {
    let (sender, reports) = mpsc::sync_channel(QUEUE);
    let (commands, receiver) = mpsc::sync_channel(QUEUE);
    let book = storage.and_then(Book::new);
    // Files of MeshCore may still bring an owner. Then the seed is not used.
    let seed = match &book {
        Some(book) if book.has_owner() => None,
        _ => random_seed(),
    };
    thread::Builder::new()
        .name("radio".into())
        .stack_size(STACK)
        .spawn(move || {
            let mut station = new_station();
            if let Some(book) = &book {
                meshcore::import_once(book);
            }
            if let Some(name) = book.as_ref().and_then(|book| book.load(&mut station)) {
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
            let link = Link {
                station,
                book,
                seed,
                contacts_due: None,
                reports: sender,
                commands: receiver,
                start: Instant::now(),
            };
            link.run(radio);
        })?;
    Ok(RadioLink { reports, commands })
}

/// A function of its own, so that the 12 KB on the way to the heap do not stay on the
/// stack of the thread.
#[inline(never)]
fn new_station() -> Box<Station> {
    Box::new(Station::new(Decoder::new()))
}

/// Random bytes for new keys.
///
/// Without Wi-Fi and Bluetooth, the generator of the chip is only truly random while the
/// ADC feeds it with noise. Nothing else may use the ADC meanwhile.
fn random_seed() -> Option<[u8; 32]> {
    let mut seed = [0_u8; 32];
    // SAFETY: The ADC is not in use yet, as `radio_thread` demands. The buffer is valid
    // for the given length.
    // ESP-IDF fills it from the generator of the chip.
    let result = unsafe {
        sys::bootloader_random_enable();
        let result = sys::getentropy(seed.as_mut_ptr().cast(), seed.len());
        sys::bootloader_random_disable();
        result
    };
    if result != 0 {
        log::error!("no random numbers, so no keys can be created");
    }
    (result == 0).then_some(seed)
}

fn send(sender: &SyncSender<Report>, report: Report) {
    // Sending fails only after the system has stopped.
    let _ = sender.send(report);
}

/// This end of the queues.
struct Link {
    station: Box<Station>,
    /// To remember when the owner was announced.
    book: Option<Book>,
    /// For creating keys, if there was no owner at the start. Used once.
    seed: Option<[u8; 32]>,
    /// When to store the contacts.
    contacts_due: Option<Instant>,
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
    fn run(mut self, radio: Option<impl Open>) {
        let mut failing = false;
        if let Some(mut radio) = radio {
            loop {
                let Some(region) = self.station.region() else {
                    self.take_commands();
                    thread::sleep(POLL);
                    continue;
                };
                let result = radio.open(&region.radio).and_then(|mut radio| {
                    log::info!("radio listens on {} Hz", region.radio.frequency_hz);
                    failing = false;
                    self.station.set_radio(true);
                    send(&self.reports, Report::Listening(Some(region.radio)));
                    self.work(&mut radio, region)
                });
                // Otherwise the region has changed.
                let Err(error) = result else { continue };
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
        }
        // Nothing can be sent any more, and the system should know.
        self.station.set_radio(false);
        loop {
            self.take_commands();
            while let Some(Task::Report(id, delivery)) = self.station.poll(self.now()) {
                send(&self.reports, Report::Delivery(id, delivery));
            }
            thread::sleep(POLL);
        }
    }

    /// Carries out what the system wants.
    fn take_commands(&mut self) {
        while let Ok(command) = self.commands.try_recv() {
            match command {
                Command::Join(names) => self.station.decoder.channels.set_joined(&names),
                Command::Region(region) => self.station.set_region(region),
                Command::Owner(name) => self.set_owner(name),
                Command::Announce(reach) => self.station.announce(reach),
                Command::Send(message) => {
                    let id = message.id;
                    if !self.station.send(message, self.now()) {
                        send(&self.reports, Report::Delivery(id, Delivery::Failed));
                    }
                }
            }
        }
    }

    /// Changes the name of the owner, and creates the keys if there are none. Nothing
    /// changes if that cannot be stored.
    #[inline(never)]
    fn set_owner(&mut self, name: String<32>) {
        let decoder = &mut self.station.decoder;
        let stored = if decoder.has_identity() {
            self.book.as_ref().map(|book| book.rename(name.clone()))
        } else if let Some(mut seed) = self.seed.take() {
            let identity = Identity::generate(&seed);
            let owner = OwnerRecord {
                identity: identity.clone(),
                name: name.clone(),
                past: 0,
            };
            let stored = self.book.as_ref().map(|book| book.create(&owner));
            match stored {
                Some(Ok(())) => {
                    seed.fill(0);
                    decoder.set_identity(identity, name.clone());
                    log::info!("new keys created, {} bytes of stack unused", unused_stack());
                }
                // For another attempt.
                _ => self.seed = Some(seed),
            }
            stored
        } else {
            log::error!("no keys created: the owner cannot be read, or nothing is random");
            return;
        };
        match stored {
            Some(Ok(())) => {
                self.station.decoder.set_name(name.clone());
                send(&self.reports, Report::Owner(name));
            }
            Some(Err(error)) => log::error!("the owner was not stored: {error}"),
            None => log::error!("the owner was not stored: there is no storage"),
        }
    }

    /// Stores contacts that were heard.
    fn keep_contacts(&mut self) {
        if self.station.decoder.take_contacts_changed() && self.contacts_due.is_none() {
            self.contacts_due = Some(Instant::now() + SAVE_INTERVAL);
        }
        if self.contacts_due.is_some_and(|due| due <= Instant::now()) {
            self.contacts_due = None;
            if let Some(book) = &self.book {
                match book.save_contacts(self.station.decoder.contacts()) {
                    Ok(()) => log::info!("contacts stored"),
                    Err(error) => log::error!("contacts not stored: {error}"),
                }
            }
        }
    }

    /// Returns when the region has changed.
    fn work(
        &mut self,
        radio: &mut Transceiver<impl SpiDevice, impl InputPin, impl OutputPin, impl DelayNs>,
        region: &'static Region,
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
            if self.station.region() != Some(region) {
                return Ok(());
            }
            self.keep_contacts();
            while let Some(task) = self.station.poll(self.now()) {
                let report = match task {
                    Task::Report(id, delivery) => Some((id, delivery)),
                    Task::Transmit(frame) => {
                        // The station asks for this only where the limits are known.
                        let Some(limits) = region.limits else {
                            continue;
                        };
                        let time = airtime(&region.radio, frame.len());
                        let start = Instant::now();
                        let sent = radio.transmit(&frame, time, limits.power_dbm)?;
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
                    if (id, delivery) == (ANNOUNCEMENT, Delivery::Sent)
                        && let Some(book) = &self.book
                    {
                        book.set_announced(self.station.announced());
                    }
                    send(&self.reports, Report::Delivery(id, delivery));
                }
            }
            thread::sleep(POLL);
        }
    }
}
