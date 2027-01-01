# ADR 11: Arrows without Fn

Status: accepted. 2026-12-30

## Context

The Cardputer has arrows and Escape only on the `Fn` layer of `;` `,` `.` `/` and
`` ` ``. On the first day with the device, the owner found holding `Fn` for every
step through a menu uncomfortable.

## Decision

- **Arrows** work without `Fn` unless text is being typed. The keyboard driver
  reports both meanings: the character as `KeyEvent::code` and the arrow as
  `KeyEvent::navigation`. The runtime chooses by asking the active application,
  `Application::takes_text`, which is `false` by default. Only the calculator and
  an open note return `true`.
- **Escape** works without `Fn` everywhere, because leaving is needed while typing
  too. `Fn` gives the character `` ` `` instead.
- `Fn` with an arrow works everywhere. Shift, Ctrl and Alt switch the new meaning
  off.

Rejected:

- `Fn` as a toggle. The user has to remember the state.
- Letters such as WASD as arrows. Nothing on the keys says so, and applications
  could no longer use letters as commands.

## Consequences

- The owner tried it on the device and finds it comfortable (2026-12-30).
- An application that takes text must implement `takes_text`. If it forgets, four
  characters cannot be typed on the Cardputer, while everything works in the
  simulator, which has real arrow keys.
- An application that does not take text never receives these four characters from
  the Cardputer, so it must not use them as commands.
- Moving the cursor in a note still needs `Fn`.
