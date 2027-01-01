# Roadmap

Goals of each milestone are in the [specification](specification.md), section 19.
This file tracks what is done.

## v0.1 Desktop simulator: complete

- [x] Workspace, portable core, SDK, UI crate
- [x] Launcher, calculator, System Info
- [x] Window, scripted headless mode, screenshots
- [x] Unit, lifecycle, end-to-end and snapshot tests
- [x] CI for Linux, macOS and Windows (Linux only since 2026-12-28), and a
      `no_std` build
- [x] Documentation

Done early, from later milestones: notifications, timers, scrolling lists,
application registration.

## v0.2 UI framework: in progress

- [x] Text input with cursor movement: single line and word-wrapped
- [x] Toggle, value selector and progress bar
- [x] Dialog
- [x] Notes application, in memory only; calculator input with a cursor
- [ ] Focus handling between widgets
- [x] More themes (Paper, Amber) and switching at runtime
- [x] Settings application: theme, brightness, key repeat; in memory only

## v0.3 Application SDK: complete

- [x] Application registration, lifecycle, navigation
- [x] Saved state for applications and settings; files in the simulator
- [x] Alarms for suspended applications; Clock with stopwatch and countdown
- [x] Example application in the repository
- [x] API review, see [ADR 8](adr/0008-sdk-review.md)

## v0.4 Physical hardware: started

- [x] Firmware workspace, running in QEMU
- [x] Saved state in NVS flash, tested in QEMU
- [x] Firmware build in CI
- [x] Keyboard driver, checked on the device with `keyboard-test`
- [x] Display driver, checked on the device with `screen-test`
- [x] Firmware for the Cardputer with both drivers, starts on the device
- [x] Battery level, calculation tested, not measured on the device
- [x] Backup of the flash. It holds MeshCore, which the owner had installed.
- [ ] Recovery from the backup
- [ ] First run on the device

## Later

- v0.5 Storage and power
- v0.6 Connectivity
- v0.7 Hardware expansion: GNSS, LoRa, audio, IMU, infrared
  - [x] MeshCore packets and the Mesh application, with an invented network
  - [x] Receiver driver for the SX1262, receives on the device
  - [x] Messages to the owner, with the keys and contacts of MeshCore
  - [x] Channels added in MeshCore or joined by name
  - [x] Sending and confirming messages, in the simulator
  - [x] Transmitting on the device: a node in #test answered
  - [ ] Confirmations on the device, in both directions
  - [x] Chats that survive a restart
  - [x] Keys, contacts and channels in our own format, imported once
  - [x] Announcing the owner, in the simulator
  - [x] Import on the device
  - [x] Announcing on the device: a repeater passed it on
  - [ ] Chats and their history on the device
  - [x] Regions, and setting up a device that never had MeshCore, in the simulator and
        QEMU
  - [ ] The same on a device
  - [ ] Typing Cyrillic
- v0.8 Background services
- v0.9 Reliability
- v1.0 Stable release

If the device arrives early, bring up display and keyboard (v0.4) before v0.3.
The memory and SPI numbers can still change the design.
