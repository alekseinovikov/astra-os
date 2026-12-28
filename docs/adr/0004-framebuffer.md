# ADR 4: One full framebuffer with row hashes

Status: accepted, timing to be measured in v0.4. 2026-12-28

## Options

| Strategy | Memory | Drawback |
|---|---|---|
| Draw directly to the panel | None | Flicker; many small SPI transfers |
| Bands of a few rows | About 5 KB | Every frame is rendered several times |
| One full frame | 64,800 bytes | About an eighth of the SRAM |
| Two full frames | 129,600 bytes | Too much without PSRAM |

## Decision

Keep one full RGB565 frame. Applications redraw everything, which keeps them
simple. The compositor stores a 32-bit hash per row and sends only rows whose
hash changed.

## Consequences

- Typing in an application or a clock tick sends a fraction of the screen.
- Two different rows can have the same hash, with odds of about one in four
  billion. The row would be stale until its next change. That is acceptable for
  a user interface.
- If v0.4 shows that memory is short, bands are possible without changing
  applications, because `render` does not modify them.
- Pixels are stored in native byte order. The panel expects big-endian, so the
  driver has to swap bytes in its DMA buffer or in the SPI peripheral.
