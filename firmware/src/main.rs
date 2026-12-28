//! Astra OS for the ESP32-S3.
//!
//! So far this runs in Espressif's QEMU only, with its virtual panel for output
//! and the serial port for keys. Drivers for the Cardputer will replace both.

mod panel;
mod storage;

use std::{
    io::Read,
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};

use app_bundle::Bundle;
use astra_core::{Compositor, Runtime};
use astra_hal::{
    input::{KeyCode, KeyEvent, KeyPhase, Modifiers},
    system::{MemoryInfo, PlatformInfo, SystemStatus},
    time::Timestamp,
};
use astra_terminal::Decoder;
use esp_idf_svc::sys;

use crate::{panel::QemuPanel, storage::NvsStorage};

type System = Runtime<Bundle, NvsStorage>;

/// Booting moves the runtime, about 13 KB, through several stack frames. This
/// stack is freed afterwards.
const BOOT_STACK: usize = 64 * 1024;
/// Stack of the thread in which the system runs.
const STACK: usize = 16 * 1024;
/// How often the serial port is checked.
const POLL: Duration = Duration::from_millis(10);
/// Silence after which ESC is a key and not the start of a sequence.
const ESCAPE_TIMEOUT: Duration = Duration::from_millis(50);
const STATUS_INTERVAL: Duration = Duration::from_secs(1);
const REPORT_INTERVAL: Duration = Duration::from_secs(30);

/// Too large for a stack.
static COMPOSITOR: Mutex<Compositor> = Mutex::new(Compositor::new());

fn main() {
    sys::link_patches();
    esp_idf_svc::log::EspLogger::initialize_default();

    let start = Instant::now();
    let result = on_thread("boot", BOOT_STACK, || boot().map(Box::new))
        .and_then(|runtime| on_thread("astra", STACK, move || run(runtime, start)));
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

fn boot() -> Result<System, String> {
    let platform = PlatformInfo {
        name: "ESP32-S3 in QEMU",
        cpu: "Xtensa LX7",
        simulated: true,
        version: env!("CARGO_PKG_VERSION"),
    };
    Runtime::boot(
        Bundle::default(),
        NvsStorage::open(),
        platform,
        Timestamp::BOOT,
    )
    .map_err(|e| format!("boot: {e:?}"))
}

fn run(mut runtime: Box<System>, start: Instant) -> Result<(), String> {
    let now = || Timestamp::from_millis(start.elapsed().as_millis() as u64);
    let mut panel = QemuPanel::new().map_err(|e| format!("display: {e}"))?;
    let mut compositor = COMPOSITOR.lock().map_err(|e| e.to_string())?;

    let mut decoder = Decoder::new();
    let mut last_byte = start;
    let mut next_status = start;
    let mut next_report = start + Duration::from_secs(3);
    loop {
        let mut bytes = [0; 16];
        // Without input this reports an error instead of waiting.
        let length = std::io::stdin().read(&mut bytes).unwrap_or(0);
        for byte in &bytes[..length] {
            last_byte = Instant::now();
            if let Some(code) = decoder.push(*byte) {
                tap(&mut runtime, code, now());
            }
        }
        if last_byte.elapsed() >= ESCAPE_TIMEOUT
            && let Some(code) = decoder.idle()
        {
            tap(&mut runtime, code, now());
        }

        if Instant::now() >= next_status {
            next_status = Instant::now() + STATUS_INTERVAL;
            runtime.set_status(SystemStatus {
                // QEMU has neither a battery nor a clock that was set.
                battery: None,
                clock: None,
                memory: Some(memory()),
            });
        }
        runtime.tick(now());
        runtime
            .render(&mut compositor, &mut panel)
            .map_err(|e| format!("display: {e}"))?;

        if Instant::now() >= next_report {
            next_report = Instant::now() + REPORT_INTERVAL;
            report();
        }
        thread::sleep(POLL);
    }
}

/// Presses and releases a key, since a terminal does not report releases.
fn tap(runtime: &mut System, code: KeyCode, now: Timestamp) {
    for phase in [KeyPhase::Pressed, KeyPhase::Released] {
        // The queue is emptied after every key, so there is always room.
        let _ = runtime.post_key(KeyEvent {
            code,
            modifiers: Modifiers::default(),
            phase,
        });
    }
    runtime.tick(now);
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
fn unused_stack() -> u32 {
    // SAFETY: The function only reads. A null handle means the calling task.
    unsafe { sys::uxTaskGetStackHighWaterMark(core::ptr::null_mut()) }
}
