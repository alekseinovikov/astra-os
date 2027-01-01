# Emulator

`firmware/` builds Astra OS for the ESP32-S3. So far it has run only in
Espressif's fork of QEMU, which emulates the processor, memory, flash, timers and
serial port. **This is not a test on hardware.**

| Program | For |
|---|---|
| `astra-firmware`, started by `cargo run` | QEMU |
| `cardputer` | the device; does not start in QEMU, which has no ADC |
| `screen-test`, `keyboard-test` | the first run on the device |

The first two differ only in their screen, keys and battery. The main loop, storage
and start-up are shared in `src/system.rs`.

**Keep the ADC out of the QEMU program.** Every program that links the ADC driver of
ESP-IDF calibrates the ADC before `main`, and QEMU waits there for ever, without a
message. This is why the battery code is in `src/bin/cardputer/` and why
`Cargo.toml` builds `esp-idf-hal` in small parts. CI checks it.

| | [Simulator](simulator.md) | Emulator |
|---|---|---|
| Runs | core and applications as a desktop program | the real firmware with ESP-IDF |
| Use it for | applications, layout, automated tests | memory, stacks, flash storage, start-up |
| Input | window | serial terminal |

QEMU has no ST7789 display, TCA8418 keyboard, battery, ADC, audio or radio. Its
panel is a virtual device. Emulated time says nothing about the speed of the
chip.

## Setup

Written for macOS and tried on Apple Silicon only.

```sh
brew install libgcrypt glib pixman sdl2 libslirp
cargo install --locked espup ldproxy espflash
espup install --targets esp32s3 --std
cd firmware && cargo build
```

The first build downloads ESP-IDF 5.5.5 and its compilers to `~/.espressif`.
Together with the Rust toolchain this takes about 5 GB. Then install QEMU:

```sh
export IDF_PATH=~/.espressif/esp-idf/v5.5.5
~/.espressif/python_env/idf5.5_*/bin/python $IDF_PATH/tools/idf_tools.py install qemu-xtensa
```

## Build in CI

`.github/workflows/firmware.yml` checks formatting and clippy and links the
firmware when the firmware, a crate or an application changes. It can also be
started by hand. The version of the Rust toolchain is set there; the version of
ESP-IDF comes from `firmware/.cargo/config.toml`. The firmware is not started.

## Running

```sh
cd firmware && cargo run
```

This opens a window with the screen. **Type in the terminal, not in the window:**
arrows, Enter, Esc, Backspace and text. Ctrl+L goes to the launcher, and Ctrl+A
followed by X quits. The window can be enlarged with the mouse.

`cargo run` never touches a real device. The emulated flash is
`firmware/target/qemu/flash.bin` and keeps notes and settings. Delete it to start
with an empty flash. Quitting is like a power loss, so wait two seconds after the
last change.

Without a window, with the steps of the simulator:

```sh
cargo build
./qemu-script.py target/xtensa-esp32s3-espidf/debug/astra-firmware \
    down down enter shot:notes.png
```

## Measured in QEMU

Debug build, 2026-12-28. Heap and stack sizes should carry over to the chip, but
Wi-Fi, drivers and DMA buffers are not included.

| Item | Bytes |
|---|---|
| Heap in total | 341,812 |
| Free while running | 280,440 |
| Lowest free, while booting | 231,156 |
| Stack used while booting, 64 KB reserved and then freed | up to 52,268 |
| Stack used by the running system, 16 KB reserved | 4,320 |

The framebuffer is a static variable and not part of the heap.

## Findings

- `Runtime::boot` returns 13 KB by value, and the copies overflowed a stack of
  40 KB. The firmware therefore boots on a temporary thread and moves the runtime
  to the heap. The mesh log, 33 KB, is built before that on another
  temporary thread, because both together overflowed 96 KB. The reported unused stack
  was not zero then, so look for restarts as well.
- `EspNvsPartition::take` erases a partition that is full or was written by a
  newer version. `storage.rs` opens the partition itself first, so that such a
  partition is left alone.
- The Wi-Fi component links the ADC start-up code, which never ends in QEMU.
  `esp_idf_components` in `Cargo.toml` lists only what is used.
- After changing that list, run `cargo clean -p esp-idf-sys --target
  xtensa-esp32s3-espidf`. Version 0.39.0 does not notice the change.
- `libc` is pinned to 0.2.191 until esp-idf-sys supports 0.2.192.
