# Project status

Updated: 2027-01-01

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
On the device it receives real packets since 2026-12-30, and messages to the owner can
be read there with the keys and contacts that MeshCore left in the flash. See
[ADR 12](adr/0012-mesh-receiver.md) and [ADR 13](adr/0013-radio-driver.md).

Mesh can also write to people and in channels, and confirms messages to the owner.
Channels are joined by name, and those of MeshCore are read from the flash, see
[ADR 15](adr/0015-channels.md).
**The device can be heard:** on 2027-01-01 it wrote "test" in the channel #test, and
another node answered with "pong". Confirmations were tested in the simulator only. One
message to a person was transmitted three times and not confirmed, and it is not known
whether the other device was on.
See [ADR 14](adr/0014-sending.md).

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
- Mesh shows all messages in one list, and
  forgets everything heard and sent on restart. The time in sent messages is estimated.
- Cyrillic can be read but not typed.
- The font draws `×` almost like the letter `x`.
- The calculator uses binary floating point, rounded to 12 digits for display.
- System Info cannot report the heap in the simulator and says so.
- The window was opened on macOS only, and its keyboard handling is covered by
  unit tests of the key map, not by an automated window test.

## Next task

A chat for each person and channel. When somebody is there to help, check on the device
that messages in both directions are confirmed.
Also open: focus handling between widgets, the last item of v0.2.
