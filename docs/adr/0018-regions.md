# ADR 18: Regions, and setting up a new device

Status: accepted. 2027-01-01. Extends [ADR 14](0014-sending.md), which knew only Europe,
and [ADR 16](0016-own-storage.md), which knew only owners from MeshCore.

## Context

A device that never had MeshCore had no keys and no name, and the radio was fixed to the
settings of Europe. Networks elsewhere use other frequencies, and the rules for sending
differ. The firmware has to know both before it transmits.

## Decision

- **Mesh asks when it is opened**: first for the region, then for a name. After that it
  offers to announce the owner. Both can be changed on the page Radio.
- **Without a region the radio stays off.** An owner without a region comes from MeshCore
  or from an earlier version of Astra OS, which knew only Europe. Then it is Europe.
- **The regions are the settings that MeshCore suggests**
  ([list](https://api.meshcore.nz/api/v1/config), read on 2027-01-01), without the
  deprecated ones and without those outside 868 to 923 MHz, which the radio module of
  the Cardputer is made for. So there is no 433 MHz.
- **Each region has its own limits** for power and time. They are in
  `crates/astra-mesh/src/region.rs`, and the values below leave 2 to 3 dB for the antenna.
- **Where the rules could not be read, the device only listens.** It does not send,
  confirm or announce anything there, and the list says so.

| Region | Rule | Used |
|---|---|---|
| Europe | 500 mW e.r.p., 10 % of the time in 869.4 to 869.65 MHz, see ADR 14 | 20 dBm, 60 s at once, then 5 % |
| USA, Canada | 50 mV/m at 3 m, about -1.2 dBm e.i.r.p. | -4 dBm, same time |
| Australia | 3 mW e.i.r.p. | 2 dBm, same time |
| Thailand | 50 mW e.i.r.p., 1 % of an hour | 14 dBm, 18 s at once, then 0.5 % |
| New Zealand, Brazil, Costa Rica, Vietnam | not read | listens only |

- **USA:** the well-known 1 W needs frequency hopping or a bandwidth of at least 500 kHz
  ([47 CFR 15.247](https://www.law.cornell.edu/cfr/text/47/15.247)), and MeshCore has
  neither. What remains is [15.249](https://www.law.cornell.edu/cfr/text/47/15.249).
  Canada has the same in RSS-247 and RSS-210, annex B.
- **Australia:** the
  [LIPD Class Licence 2025](https://www.legislation.gov.au/F2025L01047/asmade/text)
  permits 1 W for digital modulation. It is not clear whether LoRa counts, so this uses
  the item for any transmitter.
- **Thailand:** [NBTC standard 1033-2560](https://www.tct.or.th/images/article/member/25601204/no--RFID--920-925.PDF).
- **Changing the region does not refill the time for sending.**
- **New keys** are made like those of MeshCore: 32 random bytes, hashed with SHA-512.
  Without Wi-Fi the generator of the ESP32-S3 is random only while the ADC feeds it, so
  the bytes are taken at the start, before the battery is measured.
- **Keys are never replaced.** If an owner is stored but cannot be read, no new keys are
  created.
- **Contacts that are heard are stored** together with the others, at most once a minute.

## Consequences

- This is a reading of the rules by engineers, not legal advice. The user is responsible
  for choosing the region where the device is.
- With less than 1 mW in North America the range is short. MeshCore sends with more there.
- There is no way yet to take keys to another device or to replace them on purpose.
- Only Europe was transmitted with on a device.
