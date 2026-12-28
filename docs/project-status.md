# Project status

Updated: 2026-12-28

- **Last completed milestone:** v0.3, application SDK, reviewed on six
  applications and with an example. v0.1 is complete as well.
- **Current milestone:** v0.2, UI framework. Settings, Notes, themes, text input,
  dialog, toggle, selector and progress bar are done; focus handling is open.
- **Hardware validation:** none. The device has not arrived.

## Works

Launcher, calculator, Notes, Clock, System Info and Settings in the simulator, as
a window and headless. Clock has a stopwatch and a countdown that also ends in the
background.
Behaviour is described in [architecture/overview.md](architecture/overview.md).

The same system runs as ESP32-S3 firmware in QEMU, with a virtual panel, keys
from the serial port and saved state in emulated flash. See
[emulator](development/emulator.md).

The driver for the Cardputer keyboard is written and tested with a simulated
chip. `keyboard-test` in `firmware/` is ready for checking it on the device.

## Known limitations

- The firmware has no display driver, does not use the keyboard driver yet, and
  has never run on a chip.
  Latency and frame rate on the device are unknown.
- CI builds the firmware but does not start it, not even in QEMU.
- CI tests on Linux only. The simulator is meant to work on macOS and Windows
  too, but Windows was last tested on 2026-12-28.
- Storage in NVS flash was tested in QEMU only.
- The clock cannot be set, and there are no alarms at a time of day. A running
  countdown or stopwatch is lost on restart. There is no sound.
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

If the device has arrived: v0.4. Back up the factory flash first, then
run `keyboard-test`, then write the display driver.

Otherwise: focus handling between widgets, the last open item of v0.2.
