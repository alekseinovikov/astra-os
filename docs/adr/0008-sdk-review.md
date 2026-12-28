# ADR 8: Review of the application SDK

Status: accepted. 2026-12-28

## Context

Six applications use the SDK. Before calling it stable, we checked what they
work around, what they repeat and what none of them needs.

## Decision

The structure stays: one trait, requests through `AppContext` that are carried
out after the callback, and rendering from `self` and the `SystemView`. No
application had to work against it. These details changed:

| Found | Change |
|---|---|
| Text widths were computed as `length * 6` | `text_width`, `Ui::text_centered` |
| Four applications repeated list navigation; one forgot Tab | `ListState::navigate` |
| Clock tracked by itself whether it is on screen | `AppContext::is_foreground` |
| Numbers were saved byte by byte | `u16` and `u32` in `StateWriter` and `StateReader` |
| Tests built their own context | `testing::TestHost` |
| A new event broke applications that do not use it | `Event` and `Action` are `non_exhaustive` |
| Nothing used `request_redraw` | Removed; return `Handled` instead |

`Action` moved to `astra-ui`, because widgets interpret it. Applications still
import it from `astra_sdk`.

## What stable means

From now on, a change that breaks applications needs a reason in an ADR and moves
all applications in the same commit. The format of saved state stays readable.
This is no promise to outside users: the version is still 0.x, and the first run
on the device may show that something has to change.

## Left out

- A macro or generator for the boilerplate. `metadata` and the registration are
  about 20 lines, and a test finds mistakes in the registration.
- An associated type for the state. Applications are used as `dyn Application`,
  which rules it out.
