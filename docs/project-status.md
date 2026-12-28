# Project status

Updated: 2026-12-28

- **Last completed milestone:** v0.1, desktop simulator
- **Current milestone:** v0.2, UI framework. Settings, Notes, themes, text input,
  dialog, toggle, selector and progress bar are done; focus handling is open.
- **Hardware validation:** none. The device has not arrived.

## Works

Launcher, calculator, Notes, System Info and Settings in the simulator, as a window and headless.
Behaviour is described in [architecture/overview.md](architecture/overview.md).

## Known limitations

- No firmware. Latency, frame rate and memory on the device are unknown.
- No persistent storage: settings return to their defaults and notes are lost on
  restart. Notes says so when it is opened.
- Notes holds 8 notes of 512 bytes. There is no selection, copy or undo.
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

Storage for applications (v0.3), with Notes and Settings as its first users:
both already lose data that the user cares about. It needs an interface that
covers memory, host files and later NVS or microSD, versioned formats and few
flash writes.

General focus handling between widgets, the last open item of v0.2, has no user
yet. Every screen so far is a list, an editor or a dialog. Build it when an
application needs a form.
