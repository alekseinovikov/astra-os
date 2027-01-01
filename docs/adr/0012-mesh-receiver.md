# ADR 12: Receiver for MeshCore

Status: accepted. 2026-12-30

## Context

The owner uses the LoRa module with MeshCore and wants Astra OS to receive. The
specification names Meshtastic, but its code is GPL-3.0 and its network is a
different one. MeshCore is MIT and documents its packets.

## Decision

- **Listening only.** Nothing in the portable crates can create a packet. The
  invented network that does is part of the simulator. Sending needs research into
  the rules for 868 MHz first.
- `crates/astra-mesh` reads packets and holds the log. `Decoder` does the slow
  cryptography and belongs on the thread that reads the radio. `MeshLog` is part of
  the runtime, so messages are kept while the application is closed.
- **What is read:** adverts of nodes, with their signature checked, texts in the
  public channel, and texts to the owner if their keys are there, see
  [ADR 13](0013-radio-driver.md). Everything else is counted.
- Applications see the log as `SystemView::mesh`. `Event::MeshMessage` goes to the
  active application; if that ignores it, the system shows a notification.
- **Limits:** 32 nodes and 20 messages, about 8 KB. The node not heard for longest
  and the oldest message make room. Copies of a packet are recognised among the
  latest 64. Everything is lost on restart.
- **Cryptography** comes from RustCrypto (`aes`, `sha2`, `hmac`; MIT or Apache-2.0)
  and `ed25519-dalek` (BSD-3-Clause). All are maintained, `no_std`, widely used and
  work without a heap.
- **Fonts:** a `Font` combines the Latin-1 and the Cyrillic bitmaps of
  `embedded-graphics`. Other characters are drawn as a box.

## Consequences

- The reader is tested with four packets recorded from real networks, published by
  another decoder, and with invented ones.
- The name of a sender in a channel can be forged. Names of nodes can be chosen
  freely, but the key behind a node cannot be forged.
- MeshCore protects a channel message with a code of two bytes. One in 65,536
  damaged or foreign messages with the right channel number passes and shows
  nonsense.
- Reading a packet took up to 65 ms on the ESP32-S3, a repeated one 2 ms.
- Other channels came later, see [ADR 15](0015-channels.md).
