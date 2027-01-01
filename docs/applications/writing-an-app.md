# Writing an application

An application is a `no_std` crate that depends on `astra-sdk` and implements
`Application`. Copy [`apps/example`](../../apps/example/src/lib.rs): it is small,
complete, and tested in CI. See it running, as the last entry in the launcher:

```sh
cargo run -p simulator --features example
```

For more, look at `apps/system-info` (timers), `apps/notes` (text input and
dialogs) and `apps/clock` (work in the background).

## 1. Create the crate

Copy `apps/example` to `apps/<name>`. Change `name` and `description` in
`Cargo.toml` and the identifier in `metadata`. The identifier must be unique and
must never change, because saved state is stored under it.

## 2. Fill in the callbacks

| Callback | Purpose |
|---|---|
| `metadata` | Identifier, name, description and icon |
| `on_start` | Reset the view. The value is reused between runs, so saved data must be left alone |
| `on_event` | React to keys, timers and the alarm. Return `Ignored` for everything else; ignoring `Back` closes the application |
| `actions` | Key hints at the bottom of the screen |
| `takes_text` | Return `true` while characters are typed. Otherwise `;` `,` `.` `/` arrive as arrows on the Cardputer |
| `render` | Draw from `self` and the `SystemView` only |
| `save`, `restore`, `state_version` | Only if something must survive a restart |
| `on_suspend`, `on_resume`, `on_stop` | Only if needed, for example to set timers again |

Everything an application wants from the system goes through `AppContext`: open
another application, show a notification, set a timer, save its state. Requests
are carried out after the callback returns.

## 3. Register it

- Add `app-<name> = { path = "apps/<name>" }` to `[workspace.dependencies]` in
  the root `Cargo.toml`.
- Add `app-<name>.workspace = true` to `apps/bundle/Cargo.toml`.
- In `apps/bundle/src/lib.rs`, add a field, a line in `get` and in `get_mut`, and
  raise `len`. A test checks that they agree. The example is behind a feature;
  a normal application needs no `cfg`.

## 4. Test it

`testing::TestHost` runs the callbacks without a system and records what the
application asks for:

```rust
let (mut app, mut host) = (Counters::default(), TestHost::default());
host.press_all(&mut app, [Action::Down, Action::Confirm]);
assert!(host.requests.save);
```

Its fields simulate a missing battery, a later time or the background. For
behaviour in the whole system use `simulator::Machine` as in
`simulator/tests/system.rs`, and add a snapshot of the main screen.

## Saving state

Call `ctx.save_state()` after every change. `save` writes at most
`state::STATE_CAPACITY` bytes, and `restore` reads the values in the same order.

`restore` runs once at boot, before `on_start`. On an error it must leave `self`
unchanged, so read everything first and assign at the end. Raise the version when
the format changes and keep reading the old one. `SystemView::persistent` tells
whether anything will survive a restart.

## Text input

Return `true` from `takes_text` while text is typed. The simulator does not show it
when this is missing, see [ADR 11](../adr/0011-arrows-without-fn.md).

Keep the text in a `text::TextBuffer<N>`; it owns the cursor and returns an error
when it is full. Draw it with `widgets::text_field` for one line that fits, or
`widgets::text_area` for wrapped text. Call `widgets::scroll_to` after every
change to keep the cursor visible. `apps/notes` shows all of it, including
`widgets::dialog` for confirming a deletion.

## Rules of thumb

- Check the main screen in all themes. Never use a fixed colour.
- Return `Handled` when something changed. That triggers the redraw.
- Draw relative to `ui.area()` and take colours and fonts from `ui.theme()`.
- Pass list keys to `ListState::navigate`, so that arrows and Tab work the same
  everywhere.
- End every `match` on `Event` and `Action` with a `_` arm that returns
  `Ignored`. New ones may be added.
- Use `ctx.is_foreground()` when an alarm should behave differently on screen.
- Timers stop when the application is suspended. Set them again in `on_resume`.
  For something that must happen in the background, use the one alarm:
  `ctx.set_alarm(delay)` sends `Event::Alarm`. `apps/clock` shows how.
- `ctx.send_message(to, text)` sends over the mesh, to a person or a channel.
  `ctx.set_region(region)` and `ctx.set_owner_name(name)` set the mesh up.
  `ctx.mark_read(chat)` notes that the user has seen a chat, and `ctx.announce(reach)`
  makes the owner known. `ctx.join_channel(name)` and `ctx.leave_channel(id)` change the
  channels. `apps/mesh` shows how, and what becomes of a message.
- State is resident in SRAM even while the application is stopped. Keep it small.
- Fonts contain Latin-1 and Cyrillic letters. Other characters, such as emoji, are
  drawn as a box.
