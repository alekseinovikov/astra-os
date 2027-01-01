# Project status

Updated: 2026-12-30

- **Last completed milestone:** v0.3, application SDK, reviewed on six
  applications and with an example. v0.1 is complete as well.
- **Current milestone:** v0.2, UI framework. Settings, Notes, themes, text input,
  dialog, toggle, selector and progress bar are done; focus handling is open.
- **Hardware validation:** started on 2026-12-30. The drivers for screen and
  keyboard work on the device. The system starts there, and notes and
  settings survive a restart. The battery level looks plausible, but was not
  compared with a measurement.

## Works

Launcher, calculator, Notes, Clock, Mesh, System Info and Settings in the simulator, as
a window and headless. Clock has a stopwatch and a countdown that also ends in the
background. Mesh shows messages and nodes of a MeshCore network, in the simulator an invented one.
On the device the radio received its first three packets on 2026-12-30, at -93 and
-94 dBm. How they look in Mesh has not been checked there yet. The firmware also reads the keys
and contacts that MeshCore left in the flash, on the device too. See [ADR 12](adr/0012-mesh-receiver.md) and
[ADR 13](adr/0013-radio-driver.md).
Behaviour is described in [architecture/overview.md](architecture/overview.md).

The same system runs as ESP32-S3 firmware in QEMU, with a virtual panel, keys
from the serial port and saved state in emulated flash. See
[emulator](development/emulator.md).

The program `cardputer` in `firmware/` is the same system with the drivers for the
screen and keyboard of the Cardputer. It starts on the device. `screen-test` and `keyboard-test`
check the drivers one at a time.

## Known limitations

- `cardputer` does not start in QEMU, because QEMU has no ADC for the battery.
- The battery level is a rough estimate from the voltage. The Cardputer cannot
  tell whether it is charging, and the level is too high while it does.
  A full frame takes 23.6 ms on the device. The latency was not measured.
- CI builds the firmware but does not start it, not even in QEMU.
- CI tests on Linux only. The simulator is meant to work on macOS and Windows
  too, but Windows was last tested on 2026-12-28.
- The clock cannot be set, and there are no alarms at a time of day. A running
  countdown or stopwatch is lost on restart. There is no sound.
- Notes holds 8 notes of 512 bytes. There is no selection, copy or undo.
- Brightness is simulated by dimming the window. Screenshots ignore it, and the
  real backlight curve is unknown.
- Mesh can only listen, so senders see messages to the owner as not delivered. It
  reads no channel but the public one, and forgets everything heard on restart.
- The font draws `×` almost like the letter `x`.
- The calculator uses binary floating point, rounded to 12 digits for display.
- System Info cannot report the heap in the simulator and says so.
- The window was opened on macOS only, and its keyboard handling is covered by
  unit tests of the key map, not by an automated window test.

## Next task

Listen with the device, with the antenna attached.
Also open: focus handling between widgets, the last item of v0.2.
