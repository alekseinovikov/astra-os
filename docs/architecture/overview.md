# Architecture

## Layers

```text
 simulator            firmware             platform: I/O, clock, drivers
     |                    |
     +------> app-bundle <+                the applications that are built in
                |      |
                |      +--> apps/* ----+
                v                      v
            astra-core ----------> astra-sdk --> astra-ui --> astra-hal
                                            |                      ^
                                            +-----> astra-mesh ----+
```

Arrows are cargo dependencies. The platform also uses `astra-core`, `astra-ui`
and `astra-hal` directly. Nothing in `crates/` or `apps/` knows which platform
it runs on. `cargo tree -p app-bundle` must never list a windowing, OS or
ESP-IDF crate, and CI builds it for a bare-metal target to prove that it is
`no_std`.

The specification draws Core below the SDK. Here Core sits *above* it, because
the application manager calls the `Application` trait that the SDK defines.
Applications therefore cannot reach runtime internals.

## Platform contract

A platform does six things in a loop:

1. `Runtime::post_key` for every raw key transition, without auto-repeat.
2. `Runtime::set_status` with the latest battery, clock and memory values.
3. `Runtime::receive` for every packet from the radio, decoded by
   `astra_mesh::Station`.
4. `Runtime::take_region` and `Runtime::take_new_owner` for the set-up of the mesh, and
   `Runtime::take_outgoing` and `Runtime::take_announcement` for what to send with the
   station, and
   `Runtime::set_delivery` for what became of them. `Runtime::take_joined` for the
   channels the station has to know.
5. `Runtime::tick(now)` with monotonic time.
6. `Runtime::render(compositor, display)`.

`Runtime::next_deadline` says how long it may sleep. `None` means until the next
input. `simulator/src/machine.rs` is the reference implementation.

## Events

Raw keys enter a queue of 32 events. If it is full, the newest event is dropped,
and the runtime cancels key repeat because the lost event may have been a
release. Status is a value and not an event, so frequent updates only replace
each other.

`tick` always works in this order: queued keys, key repeat, timers by deadline,
alarms, saving, notification expiry. At most one repeat is generated per tick,
and missed timer periods are skipped, so a slow moment never causes a burst.

A mesh packet is added to the log at once. If it is a message, the active
application gets an event, and the system shows a notification if that is ignored. The
system stores the messages, see [ADR 16](../adr/0016-own-storage.md).

Only the active application receives events, except for alarms. The system keeps `Home` for itself.
`Back` goes to the application first; if it is ignored, the application is
closed.

## Application lifecycle

```text
 Stopped --on_start--> Active --on_suspend--> Suspended
                       Active <--on_resume--- Suspended
 Active or Suspended --on_stop--> Stopped
```

- `Home` or launching another application suspends. `Back` closes.
- The home application is registry entry 0. It is never stopped before shutdown.
- An application that fails to start goes back to Stopped, and the launcher
  shows its error.
- Timers belong to the active application and are cancelled when it leaves the
  foreground. An alarm also reaches a suspended application, see
  [ADR 7](../adr/0007-alarms.md).
- Requests made in a callback are carried out after it returns. At most four
  transitions can follow one event, which stops launch loops.

## Settings

`Settings` holds the theme, brightness and key repeat. Applications read it from
the `SystemView` and replace it with `AppContext::change_settings`; the runtime
applies it after the callback. See [ADR 5](../adr/0005-system-settings.md).

## Saved state

Each application can have one saved document, and the system settings are one
more. The runtime decides when to write, checks integrity and keeps damaged data
for recovery. The platform implements the `Storage` trait: files in the
simulator, `NoStorage` where there is none. See
[ADR 6](../adr/0006-persistent-state.md).

## Rendering

The runtime draws the status bar, the application's content area, the action bar
and an optional notification into one framebuffer. `Ui` clips each part, so an
application cannot draw over the system bars.

A frame is drawn only when an event was handled, the status changed or a redraw
was requested. The compositor then compares a hash of each row with the last
frame and sends only changed rows. See [ADR 4](../adr/0004-framebuffer.md).

Layout: status bar 13 px, content 109 px, action bar 13 px.

## Memory

Sizes on a 64-bit host; the 32-bit target is slightly smaller.

| Item | Bytes |
|---|---|
| Framebuffer | 64,800 |
| Row hashes | 1,080 |
| Runtime, including the state of all applications | 13,576 |
| of which application state, mostly notes | 4,616 |
| of which buffer for saving | 4,616 |

The portable system does not use the heap. The budget for the device cannot be
settled before v0.4: the ESP32-S3 has 512 KB of SRAM, but ESP-IDF, Wi-Fi, task
stacks and DMA buffers take a share that must be measured. Until then, treat
100 KB for the portable system, framebuffer included, as the ceiling.
