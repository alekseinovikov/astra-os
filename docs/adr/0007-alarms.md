# ADR 7: One alarm per application for work in the background

Status: accepted. 2026-12-28

## Context

Timers belong to the active application and are cancelled when it leaves the
foreground. A countdown has to end while another application is open.

## Options

- **Let timers run on in the background.** Every suspended application could wake
  the processor as often as it likes, and forgotten refresh timers would drain
  the battery.
- **Background services now.** They are planned for v0.8 and need more than this
  one case to be designed well.
- **One alarm per application**, separate from timers.

## Decision

The third one. `AppContext::set_alarm` sends `Event::Alarm` once, also to a
suspended application. In the background it may show a notification, save its
state and set the next alarm. Navigation, changed settings and timers are
dropped, so an application cannot take over the screen.

A stopped application receives nothing: closing it cancels the alarm. Clock
therefore stays suspended when the user presses ESC while something is running.

## Consequences

- Refreshing the screen stops in the background without any effort by the
  application, and the system can sleep until the next alarm.
- Alarms count from boot and are lost on restart. An alarm at a time of day needs
  a clock that keeps running.
- An application with several deadlines has to keep track of the earliest one.
- There is no sound yet, so Clock repeats its notification for a minute.
