//! Starts the system and runs its main loop.

use std::{
    iter,
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};

use app_bundle::Bundle;
use astra_core::{Compositor, Runtime};
use astra_hal::{
    display::Display,
    input::KeyEvent,
    system::{Battery, MemoryInfo, PlatformInfo, SystemStatus},
    time::Timestamp,
};
use astra_mesh::{ANNOUNCEMENT, Delivery, MeshLog};
use esp_idf_svc::sys;

use crate::{
    radio::{Command, RadioLink, Report},
    storage::{NvsStorage, Partition},
};

type System = Runtime<Bundle, NvsStorage, Box<MeshLog>>;

/// Booting moves the runtime, about 14 KB, through several stack frames. Before that,
/// the log of the mesh, 33 KB, is built on a stack of this size. Together they do not
/// fit. Both stacks are freed afterwards.
const BOOT_STACK: usize = 96 * 1024;
/// Stack of the thread in which the system runs.
const STACK: usize = 16 * 1024;
/// Pause between two passes of the main loop.
const PAUSE: Duration = Duration::from_millis(10);
/// Keys handled in one pass. More wait for the next one, so that a flood of keys
/// cannot keep the screen from being drawn.
const KEYS_PER_PASS: usize = 32;
const STATUS_INTERVAL: Duration = Duration::from_secs(1);
const REPORT_INTERVAL: Duration = Duration::from_secs(30);

/// Too large for a stack.
static COMPOSITOR: Mutex<Compositor> = Mutex::new(Compositor::new());

/// Runs the system. Returns only if something fails, after logging it.
///
/// `display` is called once, on the thread of the system. `next_key` is called until
/// it returns `None`, and `battery` once a second. None of them may block.
pub fn start<D: Display<Error: core::fmt::Debug>>(
    platform: PlatformInfo,
    storage: Option<Partition>,
    display: impl FnOnce() -> Result<D, String> + Send + 'static,
    next_key: impl FnMut() -> Option<KeyEvent> + Send + 'static,
    battery: impl FnMut() -> Option<Battery> + Send + 'static,
    radio: RadioLink,
) {
    let start = Instant::now();
    let result = on_thread("log", BOOT_STACK, || Ok(Box::<MeshLog>::default()))
        .and_then(|log| {
            on_thread("boot", BOOT_STACK, move || {
                boot(platform, storage, log).map(Box::new)
            })
        })
        .and_then(|runtime| {
            on_thread("astra", STACK, move || {
                run(runtime, display()?, next_key, battery, radio, start)
            })
        });
    if let Err(error) = result {
        log::error!("stopped: {error}");
    }
}

/// Runs `work` on a thread with its own stack size and waits for it.
fn on_thread<T: Send + 'static>(
    name: &'static str,
    stack: usize,
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    thread::Builder::new()
        .name(name.into())
        .stack_size(stack)
        .spawn(move || {
            let result = work();
            log::info!(
                "{name}: {} of {stack} bytes of stack unused",
                unused_stack()
            );
            result
        })
        .map_err(|e| format!("thread {name}: {e}"))?
        .join()
        .map_err(|_| format!("thread {name} panicked"))?
}

fn boot(
    platform: PlatformInfo,
    storage: Option<Partition>,
    log: Box<MeshLog>,
) -> Result<System, String> {
    Runtime::boot(
        Bundle::default(),
        NvsStorage::new(storage),
        log,
        platform,
        Timestamp::BOOT,
    )
    .map_err(|e| format!("boot: {e:?}"))
}

fn run<D: Display<Error: core::fmt::Debug>>(
    mut runtime: Box<System>,
    mut display: D,
    mut next_key: impl FnMut() -> Option<KeyEvent>,
    mut battery: impl FnMut() -> Option<Battery>,
    link: RadioLink,
    start: Instant,
) -> Result<(), String> {
    let now = || Timestamp::from_millis(start.elapsed().as_millis() as u64);
    let mut compositor = COMPOSITOR.lock().map_err(|e| e.to_string())?;
    let mut radio = None;
    let mut joined = None;
    let mut region = None;
    let mut owner = None;
    let mut next_status = start;
    let mut next_figures = start + Duration::from_secs(3);
    loop {
        for event in iter::from_fn(&mut next_key).take(KEYS_PER_PASS) {
            // The queue is emptied after every key, so there is always room.
            let _ = runtime.post_key(event);
            runtime.tick(now());
        }

        // The queue is short, so this ends.
        while let Some(report) = link.next_report() {
            match report {
                Report::Owner(name) => runtime.set_mesh_owner(name),
                Report::Listening(settings) => radio = settings,
                Report::Channel(channel) => {
                    runtime.add_mesh_channel(channel);
                }
                Report::Contact(contact) => runtime.add_mesh_contact(contact),
                Report::Packet(received) => runtime.receive(received, now()),
                Report::Delivery(id, delivery) => runtime.set_delivery(id, delivery),
            }
        }
        // Tried again in the next pass if the queue is full.
        joined = runtime.take_joined().or(joined);
        if let Some(names) = &joined
            && link.command(Command::Join(names.clone()))
        {
            joined = None;
        }
        region = runtime.take_region().or(region);
        if let Some(new) = region
            && link.command(Command::Region(new))
        {
            region = None;
        }
        owner = runtime.take_new_owner().or(owner);
        if let Some(name) = &owner
            && link.command(Command::Owner(name.clone()))
        {
            owner = None;
        }
        if let Some(reach) = runtime.take_announcement()
            && !link.command(Command::Announce(reach))
        {
            runtime.set_delivery(ANNOUNCEMENT, Delivery::Failed);
        }
        while let Some(message) = runtime.take_outgoing() {
            let id = message.id;
            if !link.command(Command::Send(message)) {
                runtime.set_delivery(id, Delivery::Failed);
            }
        }

        if Instant::now() >= next_status {
            next_status = Instant::now() + STATUS_INTERVAL;
            runtime.set_status(SystemStatus {
                battery: battery(),
                // Nothing sets the clock yet.
                clock: None,
                memory: Some(memory()),
                radio,
            });
        }
        runtime.tick(now());
        runtime
            .render(&mut compositor, &mut display)
            .map_err(|e| format!("display: {e:?}"))?;

        if Instant::now() >= next_figures {
            next_figures = Instant::now() + REPORT_INTERVAL;
            report();
        }
        thread::sleep(PAUSE);
    }
}

fn memory() -> MemoryInfo {
    // SAFETY: Both functions only read counters of the allocator.
    let (free, total) = unsafe {
        (
            sys::heap_caps_get_free_size(sys::MALLOC_CAP_8BIT),
            sys::heap_caps_get_total_size(sys::MALLOC_CAP_8BIT),
        )
    };
    MemoryInfo {
        free: free as u32,
        total: total as u32,
    }
}

/// Logs the figures that decide whether the system fits.
fn report() {
    // SAFETY: The function only reads a counter of the allocator.
    let lowest = unsafe { sys::heap_caps_get_minimum_free_size(sys::MALLOC_CAP_8BIT) };
    let MemoryInfo { free, total } = memory();
    log::info!("heap: {free} of {total} bytes free, lowest {lowest}");
    log::info!("stack: {} of {STACK} bytes unused", unused_stack());
}

/// The part of the current thread's stack that was never used.
pub(crate) fn unused_stack() -> u32 {
    // SAFETY: The function only reads. A null handle means the calling task.
    unsafe { sys::uxTaskGetStackHighWaterMark(core::ptr::null_mut()) }
}
