# ADR 5: Settings are one value owned by the runtime

Status: accepted. 2026-12-28

## Context

The Settings application has to change things that belong to the system: theme,
backlight and key repeat. Applications must not reach into the runtime.

## Decision

`Settings` in `astra-sdk` is a small `Copy` struct. Applications read it from
`SystemView::settings` and replace it with `AppContext::change_settings`. The
runtime applies it after the callback, like every other request.

- One value instead of one call per setting: it can be compared, tested and
  later stored as a whole.
- Types exclude invalid states. `Brightness` cannot be zero, because a black
  screen would hide the way back.
- The backlight goes through `Display::set_brightness`. The runtime sends it only
  when it changes and retries after an error.

## Consequences

- Any application can change settings. That is acceptable while all of them are
  compiled in, and has to be revisited before loading foreign code.
- Settings are lost on restart. Storage (v0.3, v0.5) can load a value before
  `Runtime::boot` and save `Runtime::settings` when it changes, with a delay to
  spare the flash.
- A setting is added only together with something that obeys it. There is no
  sound setting, because there is no audio yet.
