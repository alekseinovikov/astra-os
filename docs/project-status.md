# Project status

Updated: 2026-12-28

- **Last completed milestone:** v0.1, desktop simulator
- **Current milestone:** v0.2, UI framework. Settings, themes, toggle, selector and
  progress bar are done; text input, dialog and focus handling are open.
- **Hardware validation:** none. The device has not arrived.

## Works

Launcher, calculator, System Info and Settings in the simulator, as a window and headless.
Behaviour is described in [architecture/overview.md](architecture/overview.md).

## Known limitations

- No firmware. Latency, frame rate and memory on the device are unknown.
- No persistent storage: settings return to their defaults on restart.
- Brightness is simulated by dimming the window. Screenshots ignore it, and the
  real backlight curve is unknown.
- Interface text is Latin-1. Cyrillic fonts render, but the theme does not use
  them.
- The font draws `×` almost like the letter `x`.
- The calculator uses binary floating point, rounded to 12 digits for display.
- System Info cannot report the heap in the simulator and says so.
- The window was opened on macOS only, and its keyboard handling is covered by
  unit tests of the key map, not by an automated window test.

## Next task

Add a text input widget with a cursor, and a dialog. Let a small Notes or timer
application, or a reset confirmation in Settings, be their first user, so that
the design follows a real need.
