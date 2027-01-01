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
be read there with the keys and contacts of MeshCore. See
[ADR 12](adr/0012-mesh-receiver.md) and [ADR 13](adr/0013-radio-driver.md).

Mesh can also write to people and in channels, and confirms messages to the owner.
Channels are joined by name, see [ADR 15](adr/0015-channels.md).

Messages are grouped into chats, and the latest 30 of each survive a restart. Keys,
contacts and channels are imported from MeshCore once, and its files are then erased, see
[ADR 16](adr/0016-own-storage.md). The owner can announce the device, see
[ADR 17](adr/0017-announcing.md). The import was done on
the device on 2027-01-01, and after a restart it read its own data. An announcement
was transmitted there as well, and 2.4 s later a repeater passed it on. Chats and their
history were tested in the simulator only.

**The device can be heard:** on 2027-01-01 it wrote "test" in the channel #test, and
another node answered with "pong". Confirmations were tested in the simulator only. One
message to a person was transmitted three times and not confirmed, and it is not known
whether the other device was on.
See [ADR 14](adr/0014-sending.md).

A device that never had MeshCore is set up in Mesh: region, name, and new keys, see
[ADR 18](adr/0018-regions.md). This was tested in the simulator and in QEMU, which has no
radio, and not on a device. A device that was already in use started with this version on
2027-01-01, and it still receives and transmits there. Other regions than Europe were never transmitted with.

Behaviour is described in [architecture/overview.md](architecture/overview.md).

The same system runs as ESP32-S3 firmware in QEMU, with a virtual panel, keys
from the serial port and saved state in emulated flash. See
[emulator](development/emulator.md).

The program `cardputer` in `firmware/` is the same system with the drivers for the
screen and keyboard of the Cardputer. It starts on the device. `screen-test` and `keyboard-test`
check the drivers one at a time.

## Known limitations

- In New Zealand, Brazil, Costa Rica and Vietnam Mesh only listens, because the rules
  there could not be read. 433 MHz is not possible with this radio module.
- `cardputer` does not start in QEMU, because QEMU has no ADC for the battery.
- The battery level is a rough estimate from the voltage. The Cardputer cannot
  tell whether it is charging, and the level is too high while it does.
  A full frame takes 23.6 ms on the device. The latency was not measured.
- Right after flashing on 2027-01-01 the device was silent on USB and could not be
  connected to. After switching it off and on it worked. The cause is not known.
- CI builds the firmware but does not start it, not even in QEMU.
- CI tests on Linux only. The simulator is meant to work on macOS and Windows
  too, but Windows was last tested on 2026-12-28.
- The clock cannot be set, and there are no alarms at a time of day. A running
  countdown or stopwatch is lost on restart. There is no sound.
- Notes holds 8 notes of 512 bytes. There is no selection, copy or undo.
- Brightness is simulated by dimming the window. Screenshots ignore it, and the
  real backlight curve is unknown.
- Mesh keeps 64 messages in all. Nodes heard since the start are forgotten on restart,
  and contacts heard less than a minute before it. The time in sent messages is estimated.
- Cyrillic can be read but not typed.
- The font draws `×` almost like the letter `x`.
- The calculator uses binary floating point, rounded to 12 digits for display.
- System Info cannot report the heap in the simulator and says so.
- The window was opened on macOS only, and its keyboard handling is covered by
  unit tests of the key map, not by an automated window test.

## Next task

Check on the device: the chats and their history, and that contacts heard there are
stored. When somebody is there to help, check on the device
that messages in both directions are confirmed.
Also open: focus handling between widgets, the last item of v0.2.
