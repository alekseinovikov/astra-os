# ADR 16: Own storage for keys, contacts, channels and chats

Status: accepted. 2027-01-01. Replaces the use of MeshCore's files in
[ADR 13](0013-radio-driver.md) and [ADR 15](0015-channels.md).

## Context

The firmware read the files of MeshCore at every start. They kept 1.5 MB of flash
occupied, in a format that is not ours. Messages were lost on every restart.

## Decision

- **The files of MeshCore are imported once**: the keys and the name of the owner, the
  contacts and the channels. Then the partition is erased and belongs to Astra OS. It is
  called `data`, and nothing uses it yet.
- **Order:** copy into our format, read back and compare, note "copied", erase, note
  "done". Whenever the power fails, the next start goes on. If there are no such files,
  or they cannot be read, nothing is erased.
- **Keys, contacts and channels** are documents with a version in the NVS partition
  `storage`, see `crates/astra-mesh/src/book.rs`. The firmware reads them, and the rest
  of the system never sees the private key.
- **The latest 30 messages of every chat are stored**, 64 in all. When there are more,
  the oldest one of the longest chat makes room, so a busy channel does not push out
  what a person wrote. Every message is a document of its own, so a new one does not
  rewrite the others. Like other state, it is saved about two seconds later.
- **After a restart** a stored message shows "old" instead of its age, because the
  device does not know how long it was off. What was not confirmed by then is shown as
  not delivered, since nobody waits for the confirmation any longer. A packet that
  arrives again is recognised by sender, time and text.

## Consequences

- MeshCore can no longer be started with its old data. Restoring the backup of the
  flash brings back both.
- The private key and the messages are not encrypted in the flash, as with MeshCore.
  Whoever has the device can read them.
- Contacts heard later are stored as well since [ADR 18](0018-regions.md).
- The log takes 33 KB of heap. Building it together with the runtime overflowed the
  stack for booting, so it has a thread of its own for that.
