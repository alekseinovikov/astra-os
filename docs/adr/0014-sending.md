# ADR 14: Sending over MeshCore

Status: accepted. 2026-12-30. Replaces "It must not transmit" in
[ADR 13](0013-radio-driver.md).

## Context

The owner wants to write messages, and senders should see that theirs arrived.
Transmitting needs the right rules, an antenna, and care not to block the frequency.

## Rules

869.618 MHz with 62.5 kHz lies inside 869.4 to 869.65 MHz. In Estonia, devices there
need no frequency permit with at most 500 mW e.r.p. and a duty cycle of 10 %, unless
they use other means to share the spectrum. Source: regulation 96 of 2011-10-07, annex
4, section 4.22, as published on 2024-05-17
([PDF](https://www.riigiteataja.ee/aktilisa/1170/5202/4017/MKM_m15_Lisa4.pdf), read on
2026-12-30). [ERC/DEC/(01)04](https://docdb.cept.org/download/2369) has the same limits
for Europe. Not every country follows it. Other regions have
limits of their own, see [ADR 18](0018-regions.md).

## Decision

- **Always on**, since 2027-01-01. At first the user had to turn it on and was asked
  about the antenna. The owner found the switch unnecessary. The hardware cannot tell
  whether an antenna is attached and may break without one, so **never start the device
  without it**.
- **100 mW**, the default of MeshCore. The rules would allow more.
- **At most 60 s of transmitting at once and 5 % after that**, which is 240 s in the
  busiest hour, of the 360 s permitted. What has to wait for more than a minute is
  given up.
- **`Station` in `astra-mesh` decides** what is sent and when. It has no radio, so the
  simulator and the firmware run the same code, and two stations can be tested against
  each other. The invented network in the simulator confirms messages with code of its
  own.
- **The driver transmits only in one function.** It does not start while a packet
  arrives. The amplifier and DIO2 as the antenna switch are set up only there. The
  chip stops after the expected time plus 200 ms. If it does not, or is in an
  unexpected mode, it is reset and stays off until the next start.
- **Everything is flooded**, as in MeshCore when no route is known. A message to a
  person is sent up to three times, until it is confirmed, each time waiting as long
  as MeshCore does. Channels have no confirmations, so such a message is sent
  once.
- **Messages to the owner are confirmed 200 ms later**, also repeated ones, since then
  the first confirmation was lost. A confirmation contains the route of the message, so
  the sender can use it next time.
- **The time in a message is an estimate**, because the device has no clock: the middle
  of the last five times that others sent, and never before the last change of a
  contact in MeshCore.
- The platform owns the `MeshLog`. It is large, and copying it with the runtime
  overflowed the stack for booting.

## Consequences

- The device answers on its own, as soon as it has started. Whoever sends a message
  learns that it is in range.
- Routes learned from confirmations are not used. This costs others more airtime.
- With a wrong estimate, a message shows a wrong time at the recipient.
- Only people can be written to, no rooms. Contacts heard since the start are
  forgotten on restart.
- Neighbours that only pass on packets of a certain region ignore these.
