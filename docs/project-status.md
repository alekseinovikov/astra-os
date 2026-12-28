# Project status

Updated: 2026-12-28

- **Last completed milestone:** v0.1, desktop simulator
- **Current milestone:** none started; v0.2 is next
- **Hardware validation:** none. The device has not arrived.

## Works

Launcher, calculator and System Info in the simulator, as a window and headless.
Behaviour is described in [architecture/overview.md](architecture/overview.md).

## Known limitations

- No firmware. Latency, frame rate and memory on the device are unknown.
- No settings and no persistent storage. The only theme is the dark one.
- Interface text is Latin-1. Cyrillic fonts render, but the theme does not use
  them.
- The font draws `×` almost like the letter `x`.
- The calculator uses binary floating point, rounded to 12 digits for display.
- System Info cannot report the heap in the simulator and says so.
- The window was opened on macOS only, and its keyboard handling is covered by
  unit tests of the key map, not by an automated window test.

## Next task

Start v0.2 with a Settings application that switches themes. It needs toggles, a
value selector and a way for an application to change a system setting, and so
drives the design of all three.
