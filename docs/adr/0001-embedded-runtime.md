# ADR 1: ESP-IDF as the embedded runtime

Status: accepted, not yet validated on hardware. 2026-12-28

## Context

The firmware will need Wi-Fi, BLE, TLS, HTTP, MQTT, FAT on microSD, NVS, audio
and OTA updates on an ESP32-S3 without PSRAM.

| | ESP-IDF (`esp-idf-svc` 0.54) | `esp-hal` 1.3 with Embassy |
|---|---|---|
| Services | Mature C stack for everything above | Assembled from separate crates |
| Rust support | Community effort; Espressif contributes little paid time | Official, with paid developers |
| Model | `std`, FreeRTOS tasks | `no_std`, async |
| Build | ESP-IDF, CMake, Python and the Xtensa Rust fork | Cargo and the Xtensa Rust fork |
| Baseline memory | Higher | Lower |

## Decision

Use ESP-IDF through `esp-idf-svc`, `esp-idf-hal` and `esp-idf-sys`. All three now
live in the <https://github.com/esp-rs/esp-idf> monorepo.

The planned features are mostly protocol stacks, and that is where ESP-IDF saves
the most work. The price is that the Rust bindings are maintained by the
community and may lag behind ESP-IDF.

## Consequences

- `firmware/` will be its own workspace with its own toolchain file.
- Portable crates stay `no_std`, so changing to `esp-hal` would only replace the
  platform layer. Reconsider at the end of v0.4 if the bindings block us or the
  memory baseline is too high.
