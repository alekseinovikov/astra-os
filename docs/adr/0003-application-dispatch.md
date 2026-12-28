# ADR 3: Statically stored applications behind trait objects

Status: accepted. 2026-12-28

## Options

- **Generics only.** The set of applications becomes part of every type and
  still needs a runtime choice.
- **An enum in the core.** Fast, but the core would have to know every
  application, which reverses the dependency.
- **`Box<dyn Application>`.** Memory only for running applications, but it needs
  a heap and can fragment it.
- **`&mut dyn Application` into static storage.**

## Decision

`apps/bundle` stores each application in a struct field and hands the runtime a
`&mut dyn Application` by index through the `AppRegistry` trait. The runtime owns
the registry.

One virtual call per event costs nothing noticeable. There is no allocation, the
memory use is known at compile time, and the core does not know any application.

## Consequences

- All application state is resident, even when stopped. It is 4,560 bytes today, mostly notes. An
  application that needs a large buffer will need shared scratch memory from the
  system, which does not exist yet.
- `render` takes a concrete `Ui`, because the trait must stay object safe.
- Registering an application takes a field and three small edits. A macro or
  generator can wait until the API is stable.
