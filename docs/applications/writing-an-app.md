# Writing an application

An application is a `no_std` crate that depends on `astra-sdk` and implements
`Application`. `apps/launcher` is the smallest real example, and
`apps/system-info` shows timers and scrolling.

## 1. Create the crate

`apps/counter/Cargo.toml`:

```toml
[package]
name = "app-counter"
description = "Counts key presses"
version.workspace = true
edition.workspace = true
rust-version.workspace = true
license.workspace = true
publish.workspace = true

[lints]
workspace = true

[dependencies]
astra-sdk.workspace = true
```

`apps/counter/src/lib.rs`:

```rust
//! Counts key presses.
#![cfg_attr(not(test), no_std)]

use astra_sdk::{
    Action, AppContext, AppError, AppId, AppMetadata, Application, Event, EventResult, Icon,
    SystemView, Ui,
    embedded_graphics::prelude::*,
    heapless,
    widgets::ActionHint,
};

static ICON: Icon = Icon([0xFFFF; 16]);

/// The counter application.
#[derive(Debug, Default)]
pub struct Counter {
    count: u32,
}

impl Application for Counter {
    fn metadata(&self) -> AppMetadata {
        AppMetadata {
            id: AppId("example.counter"),
            name: "Counter",
            description: "Counts key presses",
            icon: &ICON,
        }
    }

    fn on_start(&mut self, _ctx: &mut AppContext<'_>) -> Result<(), AppError> {
        // The value is reused between runs, so reset it here.
        *self = Self::default();
        Ok(())
    }

    fn on_event(&mut self, event: Event, ctx: &mut AppContext<'_>) -> EventResult {
        match event {
            Event::Input(input) if input.action == Action::Confirm => {
                self.count += 1;
                if self.count == 10 {
                    ctx.notify("Ten!");
                }
                EventResult::Handled
            }
            // Ignoring Back lets the system close the application.
            _ => EventResult::Ignored,
        }
    }

    fn actions(&self) -> &[ActionHint] {
        const { &[ActionHint::new("ENTER", "Count"), ActionHint::new("ESC", "Close")] }
    }

    fn render(&self, ui: &mut Ui<'_>, _view: &SystemView<'_>) {
        let origin = ui.area().top_left + Point::new(8, 8);
        let theme = ui.theme();
        if let Ok(text) = heapless::format!(16; "{}", self.count) {
            ui.text(origin, &text, theme.fonts.large, theme.colors.text);
        }
    }
}
```

## 2. Register it

- Add `app-counter = { path = "apps/counter" }` to `[workspace.dependencies]` in
  the root `Cargo.toml`.
- Add `app-counter.workspace = true` to `apps/bundle/Cargo.toml`.
- In `apps/bundle/src/lib.rs`, add a field, a line in `get` and in `get_mut`, and
  raise `len`. A test checks that they agree.

## 3. Test it

Put logic into plain methods and test them directly. For behaviour in the
system, use `simulator::Machine` as in `simulator/tests/system.rs`, and add a
snapshot for the main screen.

## Saving state

Call `ctx.save_state()` after every change and implement three methods:

```rust
fn state_version(&self) -> u8 {
    1
}

fn save(&self, out: &mut StateWriter<'_>) -> Result<(), StateError> {
    out.bytes(&self.count.to_le_bytes())
}

fn restore(&mut self, version: u8, data: &mut StateReader<'_>) -> Result<(), StateError> {
    if version != 1 {
        return Err(StateError);
    }
    let bytes = data.bytes(4)?.try_into().map_err(|_| StateError)?;
    self.count = u32::from_le_bytes(bytes);
    Ok(())
}
```

`restore` runs once at boot, before `on_start`, so `on_start` must not reset what
it restored. Raise the version when the format changes and keep reading the old
one. `SystemView::persistent` tells whether anything will survive a restart.

## Text input

Keep the text in a `text::TextBuffer<N>`; it owns the cursor and returns an error
when it is full. Draw it with `widgets::text_field` for one line that fits, or
`widgets::text_area` for wrapped text. Call `widgets::scroll_to` after every
change to keep the cursor visible. `apps/notes` shows all of it, including
`widgets::dialog` for confirming a deletion.

## Rules of thumb

- Check the main screen in all themes. Never use a fixed colour.
- Return `Handled` when something changed. That triggers the redraw.
- Draw relative to `ui.area()` and take colours and fonts from `ui.theme()`.
- Timers stop when the application is suspended. Set them again in `on_resume`.
  For something that must happen in the background, use the one alarm:
  `ctx.set_alarm(delay)` sends `Event::Alarm`. `apps/clock` shows how.
- State is resident in SRAM even while the application is stopped. Keep it small.
- Text uses Latin-1 fonts for now. `iso_8859_5` fonts from `embedded-graphics`
  render Cyrillic and can be passed to `ui.text` directly.
