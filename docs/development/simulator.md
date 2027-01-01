# Simulator

`simulator::Machine` is a complete device in memory: the runtime, the real
applications, a virtual panel and simulated hardware. The window and the script
runner only feed it keys and time.

- **Time is virtual.** `Machine::advance` stops at every deadline the runtime
  reports, so timers and key repeat behave as they would in real time.
- **The panel is separate from the framebuffer.** It receives only the rows that
  the compositor sends, so an error in change detection becomes visible in
  screenshots and tests.
- **The backlight is simulated** by dimming the window. The pixels returned by
  `Machine::screen`, and so screenshots, do not change.
- **Hardware is configured** with `--battery`, `--charging` and `--clock`.
  Passing `none` simulates missing hardware.

In scripts, `type:` cannot contain spaces. Use the step `space` between words.

## Saved state

The window keeps notes and settings in `simulator-data/` in the current
directory, which git ignores. Delete the directory to start fresh. Scripts use
memory unless `--storage DIR` is given, so they never touch your data.
`--storage none` simulates a device without storage.

Closing the window saves everything. Stopping the process with Ctrl+C is like a
power loss and can cost the last seconds.

## Snapshot tests

`simulator/tests/snapshots.rs` compares screens with
`simulator/tests/snapshots/*.png`. On a mismatch the actual image is saved and
its path printed. After an intended change:

```sh
UPDATE_SNAPSHOTS=1 cargo test -p simulator --test snapshots
```

The images in `docs/screenshots` are for the README and are not compared. Create
them again with `--script "... shot:docs/screenshots/<name>.png"`.

## Mesh

The simulated radio hears an invented MeshCore network, `simulator/src/traffic.rs`. Its
packets are signed and encrypted like real ones, one of them for the owner "Alex". In
the window one arrives every 12 seconds. In a script, `packet` receives the next one
and `packet:HEX` any other. `--radio none` simulates a device without a radio,
and `--new` one that was never set up for the mesh.

Nothing is transmitted for real. Mari confirms messages and Пётр never does.
Whoever writes "test" in the channel #test gets an answer.
Chats are saved like other state.
