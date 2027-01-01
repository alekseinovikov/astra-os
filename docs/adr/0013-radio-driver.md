# ADR 13: Radio driver and the owner's MeshCore keys

Status: accepted, the files of MeshCore are no longer used in place, see
[ADR 16](0016-own-storage.md). 2026-12-30. Transmitting was added later, see
[ADR 14](0014-sending.md).

## Context

The owner wants to receive MeshCore on the Cardputer, and to read messages sent to
them, with the node they used before. MeshCore left its files in the flash of the
device.

## Decision

- **Own driver** for the SX1262, `radio.rs` in `crates/astra-cardputer`, about 20
  commands. `lora-phy` and `sx126x` had no release for more than two years, and both can
  transmit.
- **It must not transmit** (until ADR 14). The commands for it do not exist in the driver, and a test
  fails if one is ever sent to the chip. This was not enough: on 2026-12-30 the first
  version read answers with `Operation::Read`, which leaves open what is sent meanwhile,
  while the chip expects zeros. On the device the chip then reported the mode for
  transmitting for up to four minutes. What it radiated is unknown. With zeros, and
  without DIO2 as the antenna switch, the chip stays in the receiving mode. Now zeros are sent, the mode is checked at
  every poll, and a chip in any other mode is reset within about 10 ms and stays off
  until the next start. DIO2 does not control the antenna switch any more. Sending needs a decision of its own: the
  rules for 868 MHz, and protection of the module when the antenna is missing.
- The radio has its own thread, which also decodes. Checking a signature must not
  stop the screen. It asks the chip every 10 ms instead of using its interrupt.
- The antenna switch is on the I2C bus of the keyboard. It is set once, before the
  keyboard thread takes the bus. No answer from it means that the Cap is missing, and
  the radio is not touched.
- **The files of MeshCore are used where they are.** The partition `meshcore` has the
  same place as in MeshCore and is marked `readonly`, so ESP-IDF refuses to write to it.
  Keys, contacts and the owner's name are read at every start.
- The private key never leaves `Identity`, which does not show it in `Debug`. The log
  has sizes and counts, no names and no texts.

## Consequences

- The key is unencrypted in flash, as it was with MeshCore. Whoever has the device can
  read it.
- **Nobody is told that a message arrived** (until ADR 14). The sender sees it as not delivered and
  tries again. These copies are recognised by sender, time and text.
- A message can be read only if the sender is a contact or was heard since the start.
  New contacts are forgotten on restart. There is room for 128.
- Flashing MeshCore again finds its files unchanged. Other firmware may erase them, and
  then messages to the owner cannot be read any more.
- Channels that were added in MeshCore are read since [ADR 15](0015-channels.md).
