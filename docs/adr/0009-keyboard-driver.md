# ADR 9: Own driver for the Cardputer keyboard

Status: accepted. 2026-12-28

## Context

The keyboard of the Cardputer ADV is read by a TCA8418 over I2C. The device has
not arrived, so the driver has to be testable without it.

## Decision

`crates/astra-cardputer` holds the driver and the layout. It is `no_std`, uses the
bus traits of `embedded-hal` 1.0 (MIT or Apache-2.0, already part of the firmware
through `esp-idf-svc`), and is tested against a simulated chip that follows the
datasheet.

Crates for the chip exist: `tca8418` 0.2.2 and `cardputer-adv-keyboard` 0.2.6,
both young and with a few hundred downloads. We need about 100 lines for the
chip, and the difficult part, not getting keys stuck, concerns the layout as well.

- **Lost events.** The chip stores ten. If more happen, for example while the
  system is busy, a release may be lost and the key would repeat for ever. The
  driver detects this and releases all keys. According to the errata the chip
  reports an overflow only if two configuration bits are set together.
- **Releases** report the key that was pressed, even if `Fn` or `Shift` was
  released in between.
- **Polling.** One register is read per poll. The interrupt line on GPIO 11 is
  enabled but not used yet; it will matter for sleeping.

## Consequences

- The simulated chip proves that the driver follows our reading of the
  datasheet, not that the device behaves this way. `keyboard-test` is for that.
- Arrows and Escape: see [ADR 11](0011-arrows-without-fn.md).
- Home on `Opt` and Menu on `Fn`+`Enter` are guesses until somebody types on it.
- With no keyboard on the bus, each transfer takes about a second to fail in
  QEMU. The system must not be blocked by that, so a failing keyboard has to be
  retried rarely or on another thread.
