# Astra OS

A small, keyboard-driven operating environment for the
[M5Stack Cardputer ADV](https://docs.m5stack.com/en/core/Cardputer-Adv), written
in Rust. Every experiment becomes an independent application on top of a common
SDK, and everything runs in a desktop simulator first.

| | |
|---|---|
| ![Chats](docs/screenshots/mesh-chats.png) | ![Chat](docs/screenshots/mesh-chat.png) |
| ![Launcher](docs/screenshots/launcher.png) | ![Calculator](docs/screenshots/calculator.png) |
| ![Notes](docs/screenshots/notes.png) | ![Dialog](docs/screenshots/notes-delete.png) |
| ![Clock](docs/screenshots/clock.png) | ![Timer](docs/screenshots/clock-timer.png) |
| ![System Info](docs/screenshots/system-info.png) | ![Settings](docs/screenshots/settings.png) |
| ![Paper theme](docs/screenshots/settings-paper.png) | ![Amber theme](docs/screenshots/launcher-amber.png) |

## Status

**v0.1 and v0.3 complete, v0.2 in progress, no hardware yet.** The firmware runs
in an [emulator](docs/development/emulator.md) only, and nothing has been tested
on a physical device. See [project status](docs/project-status.md) and the
[roadmap](docs/roadmap.md).

Working today: launcher, calculator, Notes, Clock, System Info, Settings with
three themes, saved state, application lifecycle, timers, key repeat, notifications,
scripted headless runs, screenshot tests.

## Quick start

You need [Rust](https://rustup.rs) 1.90 or newer. No ESP32 toolchain, device or
SDL is required.

```sh
cargo run -p simulator
```

macOS also needs the Xcode command line tools. Linux needs an X11 or XWayland
session for the window; headless runs work without one.

| Key | Effect |
|---|---|
| Arrows | Navigate |
| Enter | Confirm |
| Esc | Back; closes the application |
| Home | Launcher; keeps the application running |
| Tab | Move focus |
| F1 | Simulator help |

On Mac laptops, Home is `Fn`+`Left`. Keys follow the US layout, like the keys
printed on the Cardputer, whatever layout the host uses.

### Headless runs and screenshots

```sh
cargo run -p simulator -- --script "down enter type:12*3 enter shot:target/calc.png"
cargo run -p simulator -- --battery 5 --clock 23:59 --scale 2
cargo run -p simulator -- --help
```

Scripts use virtual time, so `wait:60000` takes no time and every run gives the
same pixels.

## Development

```sh
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
```

| Path | Contents |
|---|---|
| `crates/astra-hal` | Contracts with the platform: display, keys, time, status |
| `crates/astra-ui` | Framebuffer, theme, widgets |
| `crates/astra-sdk` | What applications are written against |
| `crates/astra-core` | Runtime: application manager, events, compositor |
| `apps/*` | Applications; `apps/bundle` lists those that are built in |
| `simulator` | Simulated device, window, scripting |

Further reading:

- [Architecture](docs/architecture/overview.md)
- [Writing an application](docs/applications/writing-an-app.md)
- [Hardware reference](docs/hardware/cardputer-adv.md)
- [Decision records](docs/adr/)
- [Original specification](docs/specification.md)
- [Rules for contributors and coding agents](AGENTS.md)

## Supported platforms

| Platform | State |
|---|---|
| macOS (Apple silicon) | Developed and run here |
| Linux | Built and tested by CI; the window has not been checked by hand |
| Windows | Tests last passed on 2026-12-28, no longer checked by CI |
| Cardputer ADV | Planned for v0.4 |

## License

[MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE), at your option.
