# ADR 6: One saved document per application, written by the runtime

Status: accepted, flash behaviour to be measured in v0.5. 2026-12-28

## Context

Notes and settings have to survive a restart. Later media are NVS flash and
microSD. Callbacks must not block, flash wears out, power can fail at any time,
and applications must not see each other's data.

## Options

- **Files or key-value access for applications.** Flexible, but every
  application would have to handle blocking, wear, damage and partial writes.
- **One state document per application, managed by the runtime.**

## Decision

The second one. An application implements `save` and `restore` and calls
`AppContext::save_state` after a change. The runtime does the rest:

- **When.** Two seconds after the last change, at most 30 seconds after the
  first, and at once when the application leaves the foreground or the system
  shuts down.
- **Integrity.** Each document carries a layout version, a state version chosen
  by the application, and a CRC-32. The platform must replace documents
  atomically.
- **Damage.** Unreadable or unknown data is set aside, never overwritten, and
  the user is told. If the medium itself fails while reading, saving is disabled
  for that application until the next boot, because the data may be intact.
- **Failed writes** are reported once and retried every 30 seconds.

Settings use the same mechanism as the document `astra.system`.

The encoding is a small reader and writer in `astra_sdk::state` instead of
`serde` with `postcard`. Two users with trivial formats do not justify two
dependencies. An application can still put any encoding into its document.

## Consequences

- A power loss costs up to 30 seconds of continuous typing, usually two.
- A document holds at most 4,608 bytes. The runtime keeps one buffer of that
  size.
- All state is loaded at boot. User files that are larger or shared need a
  separate file interface, which arrives with microSD.
- Writing happens inside `tick`. If flash writes turn out to be noticeable, the
  platform can hand them to a background task behind the `Storage` trait.
- NVS keys are limited to 15 characters, so its adapter shortens longer names to
  a prefix and a hash.
