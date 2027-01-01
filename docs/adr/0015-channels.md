# ADR 15: Channels

Status: accepted, the channels of MeshCore are now imported, see
[ADR 16](0016-own-storage.md). 2027-01-01.

## Context

Only the public channel could be used. MeshCore has others: with a secret key, or with
a name that starts with `#`, whose key is made from the name. In `#test`, other nodes
answer "test" and tell the number of hops. That shows whether the device can be heard,
without needing a person at the other end.

## Decision

- **The key of a `#` channel** is the first 16 bytes of the SHA-256 of its name with the
  `#`. Upper and lower case are different channels.
- **The channels of MeshCore are read** from its file `channels2`, like the contacts:
  entries of 68 bytes with the name at byte 4 and the key at byte 36. Nothing is written
  there. The key never appears in the log.
- **The system keeps the channels**, not the application, because the radio needs them
  while Mesh is closed. An application asks with `join_channel` and `leave_channel`.
  The names are saved with the settings. The keys are not, since they follow from them.
- **At most 24 channels, 8 of them joined here.** A further one is refused, or left out
  when it comes from MeshCore.
- `#test` is joined from the start and can be left. Channels of MeshCore cannot be left
  here, since they would be back after a restart.
- A packet names its channel with one byte. All channels with that byte are tried, and
  the code of two bytes decides.

## Consequences

- Everybody who knows the name of a `#` channel can read and write there. Mesh says so.
- Channels with a secret key can only be added in MeshCore.
- Every channel has a chat of its own.
