# Working on Astra OS

Shared rules for people and coding agents. Start with
[docs/project-status.md](docs/project-status.md): it says what works and what to
do next. The full product vision is in
[docs/specification.md](docs/specification.md).

## Commands

```sh
cargo run -p simulator                      # window
cargo run -p simulator -- --script "..."    # headless, see --help
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo test -p simulator --features example --test example
cargo build -p app-bundle -p astra-cardputer --target thumbv7em-none-eabihf   # proves no_std
UPDATE_SNAPSHOTS=1 cargo test -p simulator --test snapshots
```

The firmware has its own toolchain. Run these in `firmware/` after changing it or
an interface it uses, see [emulator](docs/development/emulator.md):

```sh
cargo clippy -- -D warnings
cargo run                                   # QEMU, never a real device
```

Run formatting, clippy and tests after every meaningful change. Look at changed
snapshot images before committing them.

## Where things go

| Change | Place |
|---|---|
| New application | `apps/<name>`, copied from `apps/example`, registered in `apps/bundle` |
| New widget, icon or colour | `crates/astra-ui` |
| Something applications ask the system for | `crates/astra-sdk`, carried out in `crates/astra-core` |
| Mesh packets, what was heard, and what is sent when | `crates/astra-mesh` |
| New kind of hardware value or driver contract | `crates/astra-hal` |
| Simulated hardware | `simulator/src/machine.rs` |
| ESP32-S3 platform, start-up and main loop | `firmware/`, a workspace of its own |
| Portable drivers for the Cardputer | `crates/astra-cardputer` |
| Input from a serial terminal | `crates/astra-terminal` |

## Architectural rules

- Dependencies point one way: `apps -> sdk -> ui, mesh -> hal`, and
  `core -> sdk, ui, mesh, hal`. Applications depend on `astra-sdk` only.
- Everything in `crates/` and `apps/` is `no_std` and does not allocate. Use
  `heapless` with a stated capacity.
- The runtime has no clock, threads or I/O. Time comes in through `tick`.
- Callbacks never block. Long work belongs in a service that reports back with
  an event or a status update.
- `render` depends only on `self` and the `SystemView`.
- Unknown values are `None` and are shown as unknown. Never invent a reading.
  Simulated hardware is labelled as simulated.
- Every queue and buffer has a bound and a documented overflow behaviour.
- `unsafe` is forbidden in this workspace. When a driver needs it, allow it for
  that crate only and write a `SAFETY` comment for each block.
- No `unwrap` or `expect` outside tests; clippy enforces it.
- Do not add a cargo `build.target` or toolchain file at the root. Both would
  break host development.
- Before adding a dependency, check its maintenance, licence, `no_std` support
  and memory use. Record notable choices in an ADR.

## Working style

- Prefer working software to speculative structure. Do not create empty crates.
- Behaviour changes come with a test, visible changes with a snapshot.
- Significant decisions get a short record in `docs/adr/`.
- Update `docs/project-status.md` and `docs/roadmap.md` in the same change.
- Code, comments, documentation and commit messages are in English.
- Never claim that something works on hardware after testing in the simulator.
- Do not flash a device, enable radio transmission or publish anything without
  explicit permission from the owner.
- Check hardware facts against `docs/hardware/` and its sources, not memory.
