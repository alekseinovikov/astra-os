# ADR 2: minifb for the simulator window

Status: accepted. 2026-12-28

## Context

The specification prefers `embedded-graphics-simulator`, which needs the SDL2
library on every development machine. The simulator needs very little: show a
pixel buffer and report physical keys.

## Decision

Use `minifb` for the window and `png` for screenshots.

- Nothing has to be installed on macOS and Windows. On Linux, X11 is loaded at
  runtime, so headless CI needs no display libraries.
- It reports physical keys, so the simulator behaves like the US keyboard of the
  device whatever layout the host uses.
- Scaling and rendering are our own code, so window, screenshots and tests show
  the same pixels.

## Consequences

- Wayland works through XWayland. The native feature can be enabled later.
- minifb has no audio. A simulated speaker will need another crate.
- Only `simulator/src/window.rs` knows minifb, so it is cheap to replace.
