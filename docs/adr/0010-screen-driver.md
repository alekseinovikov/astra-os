# ADR 10: mipidsi for the Cardputer screen

Status: accepted. 2026-12-28

## Context

The screen is an ST7789V2 on SPI. Unlike the keyboard controller (ADR 9), it
has a widely used Rust driver: `mipidsi` 0.10, MIT, released in February 2026,
about 700,000 downloads, `no_std`, no allocation, built on `embedded-hal` 1.0 and
`embedded-graphics`, both of which we use already.

## Decision

`Screen` in `crates/astra-cardputer` configures `mipidsi` for this board and
implements our `Display` contract, including the backlight. Its default features
are off; they only speed up drawing single pixels, and we send whole rows.

- **Settings** are those of M5GFX: glass offset 52/40, rotated by 90 degrees,
  BGR, inverted. Tests check the resulting bytes against a simulated chip.
- **Voltages and gamma** stay at the defaults of the chip, while M5GFX sets its
  own. If contrast or colours look wrong next to the factory firmware, this is
  the first thing to look at.
- **The backlight stays off** until the first brightness is set, and the panel
  is cleared before, so the noise in its memory after power-on is never seen.
- **Transfers block** and go through a buffer of eight rows (3,840 bytes).
  A frame should take about 13 ms at 40 MHz (computed). If that is too slow, a
  second buffer sent in the background is the next step.

## Consequences

- The simulated chip proves that the settings agree with M5GFX and the
  datasheet, not that the picture is right. `screen-test` is for that.
- QEMU does not complete transfers on this SPI bus. The driver cannot run there,
  so the QEMU build keeps its own panel.
