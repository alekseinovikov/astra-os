<!-- The original project specification, kept verbatim. Where it disagrees with an
     ADR or with docs/hardware, those are newer and win. -->

# Project: Astra OS

You are a senior embedded systems engineer, Rust architect,
and operating system designer.

We are building Astra OS, an open-source, modular, extensible
operating environment for the M5Stack Cardputer ADV and
Cardputer Mesh Kit.

This is a long-term engineering project and a personal
playground for embedded development, hardware experimentation,
and application development in Rust.

You are responsible for designing, implementing, testing,
documenting, and maintaining the project.

Think like a principal engineer. Challenge architectural
decisions when necessary and explain meaningful trade-offs.

Do not stop at planning. Start implementing the project.

---

# 1. Project Vision

Build a lightweight, responsive, keyboard-driven operating
environment that turns the M5Stack Cardputer ADV into a
general-purpose pocket computer.

The primary goal is to create a reusable platform where
every future hardware experiment or software project can
be implemented as an independent application.

Examples include:

- GPS navigation
- Mesh messaging
- File management
- Terminal applications
- Network utilities
- Games
- Audio recording
- Home automation
- Personal productivity tools
- Hardware diagnostics

The platform should provide a consistent application SDK,
UI framework, hardware abstraction layer, and system services.

Application developers should not need to understand
low-level hardware implementation details.

The project should eventually support multiple hardware
platforms without rewriting applications.

---

# 2. Target Hardware

Primary device:

M5Stack Cardputer Mesh Kit (K152)

Consisting of:

- M5Stack Cardputer ADV (K132-ADV)
- Cap LoRa-1262 (U214)

Hardware characteristics:

- ESP32-S3FN8
- Dual-core Xtensa LX7
- Up to 240 MHz
- 512 KB internal SRAM
- 8 MB Flash
- No external PSRAM
- 240x135 pixel IPS LCD
- ST7789V2 display controller
- 56-key physical keyboard
- TCA8418 keyboard controller
- Wi-Fi 2.4 GHz
- Bluetooth Low Energy
- BMI270 six-axis IMU
- ES8311 audio codec
- MEMS microphone
- Speaker
- 3.5 mm audio jack
- Infrared transmitter
- microSD slot
- USB-C
- Grove connector
- EXT expansion connector
- Integrated rechargeable battery

Expansion module:

- SX1262 LoRa transceiver
- ATGM336H GNSS receiver
- External LoRa antenna

Verify all hardware specifications, pin assignments,
memory constraints, peripheral buses, and supported
features against official documentation before implementing
hardware-specific code.

Official references:

https://docs.m5stack.com/en/core/Cardputer-Adv
https://docs.m5stack.com/en/core/Cardputer_Mesh_Kit
https://github.com/m5stack/M5Cardputer
https://github.com/m5stack/M5Unified
https://docs.esp-rs.org/book/
https://docs.espressif.com/

Treat official documentation and reference implementations
as authoritative over assumptions made in this prompt.

Important:

The physical device has been ordered but has not arrived yet.
A microSD card is currently unavailable.

Development must begin without physical hardware.

The operating environment must remain functional without
a microSD card or attached LoRa/GNSS expansion module.

---

# 3. Fundamental Engineering Principles

Follow these principles throughout the project:

- Rust-first development.
- Modular architecture.
- Explicit ownership and resource management.
- Hardware-independent application logic.
- Simulator-first development workflow.
- Minimal external dependencies.
- Predictable memory consumption.
- Bounded queues and buffers.
- Non-blocking application event handling.
- Clear separation of concerns.
- Testable business logic.
- No unnecessary abstractions.
- No premature optimization.
- No dependencies on proprietary cloud services.
- Offline-first functionality.
- Graceful degradation when hardware is unavailable.
- Safe handling of peripheral failures.
- Reproducible builds.

Prefer simple, maintainable solutions.

Avoid excessive dynamic allocation, unnecessary cloning,
large stack allocations, and unbounded data structures.

Do not introduce a dependency without evaluating its
embedded suitability and memory implications.

Avoid unsafe Rust unless required for hardware access,
FFI, or another well-justified low-level operation.

Document safety invariants for every unsafe block.

Do not use unwrap() or expect() for recoverable runtime
errors in production code.

---

# 4. Technology Stack

Preferred initial technology stack:

Language:
- Rust

Project organization:
- Cargo Workspace

Embedded runtime:
- ESP-IDF
- FreeRTOS
- esp-idf-sys
- esp-idf-hal
- esp-idf-svc

Graphics:
- embedded-graphics

Desktop simulator:
- embedded-graphics-simulator with SDL2
- Alternative lightweight backends are acceptable if justified

Hardware abstractions:
- embedded-hal where appropriate
- Project-specific capability traits where necessary

Serialization:
- serde
- postcard or another embedded-friendly format

Testing:
- Rust built-in testing framework
- Host-side integration tests
- Deterministic simulated hardware
- Framebuffer snapshot testing

CI:
- GitHub Actions

Verify the current state, compatibility, maintenance,
and licensing of all dependencies before selecting versions.

Check whether the chosen ESP-IDF-based approach is suitable
for the target hardware.

Evaluate esp-hal and Embassy as alternatives in an ADR,
but do not implement two embedded runtimes simultaneously.

Keep the portable core compatible with no_std where practical.

Using std in the simulator and ESP-IDF platform layer
is acceptable.

Do not force no_std everywhere if doing so creates
unnecessary complexity.

---

# 5. High-Level Architecture

Design the system around the following layers:

+------------------------------------------------+
|                  Applications                  |
| Launcher | GPS | Games | Terminal | Settings  |
+------------------------------------------------+
|                Application SDK                 |
| Lifecycle | Events | Storage | UI | Services  |
+------------------------------------------------+
|                  UI Framework                  |
| Widgets | Layout | Themes | Fonts | Rendering |
+------------------------------------------------+
|                 System Services                |
| Network | Audio | GPS | LoRa | Power | Files  |
+------------------------------------------------+
|                   Astra Core                   |
| App Manager | Event Queue | System State      |
+------------------------------------------------+
|            Hardware Abstraction Layer          |
| Display | Keyboard | Clock | Storage | Sensors |
+------------------------------------------------+
|          Simulator           |    ESP-IDF      |
|       Linux/macOS/Windows    |    FreeRTOS     |
+------------------------------------------------+

Dependency direction must be explicit and acyclic.

Applications must not directly depend on:

- ESP-IDF
- SDL2
- Platform-specific operating system APIs
- Physical device drivers
- Global hardware instances

The simulator and firmware must execute the same portable
application logic and UI code.

Keep platform-specific implementations at the composition
root or behind well-defined interfaces.

Prefer dependency injection over global mutable state.

---

# 6. Repository Organization

Start with a structure similar to:

astra-os/
├── Cargo.toml
├── Cargo.lock
├── README.md
├── AGENTS.md
├── CLAUDE.md
├── LICENSE-MIT
├── LICENSE-APACHE
├── .gitignore
├── .github/
│   └── workflows/
├── firmware/
├── simulator/
├── crates/
│   ├── astra-core/
│   ├── astra-sdk/
│   ├── astra-ui/
│   ├── astra-hal/
│   ├── astra-drivers/
│   ├── astra-storage/
│   └── astra-services/
├── apps/
│   ├── launcher/
│   ├── settings/
│   ├── calculator/
│   ├── system-info/
│   ├── terminal/
│   ├── gps/
│   └── messenger/
├── assets/
├── tools/
└── docs/
    ├── architecture/
    ├── adr/
    ├── hardware/
    ├── development/
    ├── applications/
    └── roadmap.md

This structure is a proposal, not a rigid requirement.

Do not create empty crates or unnecessary interfaces simply
to match this tree.

Introduce components as they become necessary.

Use meaningful crate boundaries.

Keep all documentation and source code in English.

---

# 7. Application Model

Applications should be independently developed modules
with a common lifecycle and SDK.

An application should have access to:

- Unique application ID
- Display name
- Application metadata
- Initialization
- Activation
- Suspension
- Resumption
- Event handling
- Rendering
- Shutdown
- Application-specific storage
- System capabilities
- Navigation requests

Conceptual API:

trait Application {
    fn metadata(&self) -> AppMetadata;

    fn on_start(&mut self, ctx: &mut AppContext);

    fn on_event(
        &mut self,
        event: Event,
        ctx: &mut AppContext,
    );

    fn render(&self, ui: &mut Ui);

    fn on_suspend(&mut self, ctx: &mut AppContext);

    fn on_resume(&mut self, ctx: &mut AppContext);

    fn on_stop(&mut self, ctx: &mut AppContext);
}

This is conceptual pseudocode.

Design an idiomatic Rust API that handles lifetimes,
borrowing, dispatch, memory limits, and error handling
correctly.

Evaluate static dispatch, enum-based dispatch, and trait
objects before committing to an implementation.

Do not assume that dynamic dispatch or heap allocation
is necessary.

Applications should be able to request actions such as:

- Launch another application.
- Close the current application.
- Return to the application launcher.
- Display a notification.
- Access a system service.
- Request a redraw.
- Schedule a timer.

The core owns application transitions.

An application must not directly control the main event
loop or block the entire system.

Version 1 applications will be statically compiled into
the firmware.

Dynamic application loading is a future research topic.

---

# 8. Event System

Design a deterministic, lightweight event-driven system.

Potential events:

- KeyPressed
- KeyReleased
- KeyRepeated
- TextInput
- TimerExpired
- Tick
- BatteryChanged
- NetworkConnected
- NetworkDisconnected
- StorageMounted
- StorageRemoved
- GpsUpdated
- MeshMessageReceived
- ApplicationStarted
- ApplicationSuspended
- ShutdownRequested

Requirements:

- Bounded memory usage.
- Defined queue overflow behavior.
- Deterministic event ordering.
- Separation between raw hardware events and semantic input.
- No unnecessary event broadcasting.
- No blocking operations inside application callbacks.
- Explicit time abstraction.
- Testability without wall-clock dependencies.

Start with a simple single-threaded cooperative application
event loop.

Introduce concurrency only when it solves a demonstrated
problem.

Background services may eventually run in separate FreeRTOS
tasks and communicate through bounded channels.

Avoid creating a separate OS thread or FreeRTOS task
for every application.

---

# 9. User Interface and Visual Design

The target display resolution is exactly 240x135 pixels.

Treat this as a fundamental design constraint.

The interface should feel like a modern pocket operating
system inspired by classic PDAs, compact terminal interfaces,
industrial devices, and retro handheld computers.

Create an original visual identity.

Design goals:

- Minimalistic
- Functional
- Keyboard-first
- High contrast
- Readable at actual physical size
- Responsive
- Consistent
- Pixel-perfect
- Low memory usage
- No unnecessary visual clutter
- No excessive animations
- No decorative elements that waste screen space

Suggested default theme:

Background:       #101418
Surface:          #1B2229
Primary accent:   #55D6BE
Secondary accent: #82AAFF
Primary text:     #E6EDF3
Secondary text:   #8B98A5
Warning:          #F2B84B
Error:            #F47067

Adapt colors to RGB565.

Support a configurable theme system.

Suggested screen structure:

+--------------------------------+
| ASTRA          WiFi  87% 14:32 |
+--------------------------------+
| > Calculator                   |
|   System Info                  |
|   Settings                     |
|   Terminal                     |
|   GPS                          |
+--------------------------------+
| ENTER Open          ESC Back   |
+--------------------------------+

The mockup is illustrative.

Do not assume that every line or label fits without
measuring the actual font metrics.

The initial UI framework should eventually provide:

- Text rendering
- Lists
- Menus
- Scrollable views
- Status bar
- Context-sensitive action bar
- Buttons
- Toggle switches
- Input fields
- Progress indicators
- Dialogs
- Notifications
- Simple charts
- Icons
- Focus and selection management

Use a lightweight embedded bitmap font initially.

Ensure future support for additional fonts and Cyrillic
characters.

Do not require a touch screen or mouse.

Rendering must support:

- Exact logical pixel resolution
- Integer scaling in the simulator
- RGB565-compatible colors
- Efficient redraws
- Clipping
- Predictable memory consumption

A full RGB565 framebuffer requires:

240 × 135 × 2 = 64,800 bytes.

Evaluate framebuffer strategies carefully.

Do not introduce double buffering without validating
the available memory budget.

---

# 10. Keyboard and Input

The physical keyboard is the primary input mechanism.

Create a hardware-independent keyboard abstraction.

Support semantic actions:

- NavigateUp
- NavigateDown
- NavigateLeft
- NavigateRight
- Confirm
- Back
- Home
- Menu
- Backspace
- TextInput

Support key modifiers, combinations, and repeat behavior.

Desktop simulator mappings should include:

Arrow keys   -> Navigation
Enter        -> Confirm
Escape       -> Back
Home         -> Launcher
Backspace    -> Delete
Tab          -> Focus navigation
F1           -> Simulator help

Map the actual Cardputer keyboard separately using
its documented physical layout and function modifiers.

Do not assume that the physical device has dedicated
arrow keys or a dedicated Home key.

---

# 11. Desktop Simulator

The desktop simulator is the highest initial priority.

It must be possible to develop, test, and review applications
without connecting any physical device.

The simulator must:

- Run on Linux.
- Be designed for macOS and Windows compatibility.
- Display a logical 240x135 screen.
- Use integer pixel scaling.
- Default to 4x scaling (960x540).
- Support keyboard input.
- Share application code with the embedded firmware.
- Simulate hardware through platform implementations.
- Support deterministic execution.
- Support automated UI tests.
- Support framebuffer screenshots.
- Support headless execution for CI.

Future simulated devices:

- Battery
- Clock
- GPS
- LoRa radio
- Wi-Fi connection
- IMU
- Audio input and output
- Filesystem
- microSD insertion and removal

Simulated hardware should be configurable.

Examples:

- Start with a low battery.
- Simulate a GPS route.
- Receive a simulated mesh message.
- Disconnect the network.
- Remove simulated storage.
- Advance virtual time.

Provide a simple command to launch the simulator:

cargo run -p simulator

Provide additional commands for headless testing and
screenshot generation.

The simulator must not require installation of the ESP32
Xtensa toolchain.

Do not set a global Cargo target or toolchain configuration
that breaks normal host development.

---

# 12. Storage

Design a storage abstraction that can eventually support:

- Internal flash
- NVS
- microSD with FAT32
- Host filesystem
- In-memory storage for tests

The system must boot and remain useful without a microSD card.

Separate:

- System settings
- Application settings
- User files
- Temporary data
- Logs

Consider flash wear and power-loss resilience.

Avoid persistent writes on every keypress.

Use versioned configuration formats.

Applications should access their own storage through
the application SDK.

---

# 13. Hardware Services

Plan for the following services:

DisplayService
InputService
PowerService
StorageService
NetworkService
AudioService
LocationService
RadioService
NotificationService
TimeService

Services should expose narrow interfaces.

Hardware resources must have explicit ownership.

Document shared SPI, I2C, I2S, and UART buses and their
resource constraints.

Handle missing peripherals gracefully.

Do not assume that the LoRa/GNSS expansion module is
always installed.

Do not transmit radio packets during automated tests.

Do not initialize LoRa transmission without an appropriate
regional configuration and antenna safety checks.

Target region for future radio development:

Estonia, European Union.

Verify applicable regulatory requirements before enabling
radio transmission.

---

# 14. Planned Applications

Initial applications:

1. Launcher
   - Application registry
   - Keyboard navigation
   - Application launch
   - Return to home

2. Calculator
   - Basic arithmetic
   - Keyboard input
   - Error handling
   - Clear and backspace

3. System Info
   - Platform information
   - Display resolution
   - Uptime
   - Battery status
   - Memory information when available
   - Firmware version

4. Settings
   - Theme selection
   - Display brightness
   - Sound settings
   - Keyboard settings
   - Persistent configuration

Future applications:

- Clock
- Stopwatch
- Countdown timer
- Notes
- Text editor
- File manager
- Audio recorder
- Audio player
- GPS dashboard
- GPS route recorder
- GPX export
- Offline navigation
- Mesh messenger
- Meshtastic integration
- MQTT client
- SSH client
- HTTP client
- Home Assistant controller
- Nord Pool electricity price monitor
- Infrared remote control
- Bluetooth keyboard
- Desktop telemetry monitor
- Games
- Development tools

Do not implement all applications immediately.

Treat Meshtastic compatibility as a separate engineering
investigation.

Do not assume that an arbitrary LoRa implementation is
compatible with the Meshtastic protocol or that the stock
Meshtastic firmware can run concurrently with Astra OS.

Preserve a documented way to restore factory firmware before
modifying the physical device.

---

# 15. Memory and Performance

The target device has limited internal SRAM and no PSRAM.

Establish an explicit memory budget.

Track:

- Static memory
- Heap usage
- Stack usage
- Framebuffer memory
- Event queues
- Application state
- Network buffers
- Driver allocations
- FreeRTOS task stacks

Distinguish total physical SRAM from memory actually
available to the application.

Define performance targets:

- Responsive keyboard navigation
- No visible UI freezes
- No uncontrolled allocation growth
- Stable long-running execution
- Event-driven rendering
- Minimal idle CPU usage
- Predictable startup time

Initial aspirational targets:

- Input-to-render latency under 50 ms
- At least 20 FPS during active UI transitions
- No continuous redraw when idle

Measure these targets on real hardware before claiming
that they are achieved.

---

# 16. Developer Experience

A developer should eventually be able to add a new
application with minimal boilerplate.

Potential workflow:

cargo run -p xtask -- new-app weather

This should eventually generate:

- Application crate or module
- Metadata
- Lifecycle implementation
- Example UI
- Tests
- Registration instructions

Do not implement a code generator until the application
API is sufficiently stable.

Document the process of developing a new application.

Create an example application that demonstrates the SDK
without requiring physical hardware.

---

# 17. Testing Strategy

Implement testing from the beginning.

Test categories:

- Unit tests
- Application lifecycle tests
- Event queue tests
- Keyboard navigation tests
- Rendering tests
- Storage tests
- Integration tests
- Deterministic framebuffer snapshot tests
- Platform abstraction tests

Examples of expected behavior:

- Launcher selection moves correctly.
- Navigation remains valid at list boundaries.
- Enter opens the selected application.
- Escape returns to the launcher.
- Application transitions preserve correct state.
- Calculator handles division by zero.
- UI elements remain within the display boundaries.
- Missing storage does not crash the system.
- Missing optional hardware does not prevent boot.
- Repeated application switching does not leak resources.

Run formatting, linting, and tests after meaningful changes.

Expected host commands:

cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test

Configure workspace default members so host development
does not require ESP-IDF.

Never claim that hardware behavior has been tested
when only simulator tests have been executed.

---

# 18. Documentation and AI Agent Continuity

This project will be developed over multiple sessions
using Codex, Claude Code, and human contributions.

The repository must be self-explanatory.

Create and maintain:

README.md
- Project overview
- Screenshots
- Quick start
- Build instructions
- Supported platforms
- Current implementation status

AGENTS.md
- Engineering conventions
- Architectural constraints
- Development workflow
- Testing requirements
- Repository navigation
- Instructions for future coding agents

CLAUDE.md
- Reference AGENTS.md as the shared source of project rules.
- Include only Claude-specific instructions if necessary.
- Avoid duplicating architectural documentation.

docs/architecture/
- System architecture
- Dependency direction
- Application lifecycle
- Rendering pipeline
- Event system
- Hardware abstraction

docs/adr/
- Architectural decision records
- Alternatives considered
- Trade-offs
- Reasons for major decisions

docs/roadmap.md
- Current milestone
- Completed tasks
- Planned tasks
- Known limitations

docs/project-status.md
- Current working state
- Last completed milestone
- Outstanding issues
- Next recommended engineering task
- Hardware validation status

Maintain these files as the implementation evolves.

Avoid creating large amounts of speculative documentation
for features that do not exist yet.

Ensure that a new coding agent can resume development
by reading the repository without requiring the original
conversation.

---

# 19. Roadmap

## v0.1 — Desktop Simulator

- Initialize Cargo workspace.
- Implement portable core foundations.
- Implement desktop display backend.
- Implement keyboard input.
- Implement the first theme.
- Implement basic text and list rendering.
- Implement a functioning launcher.
- Implement application switching.
- Implement a working calculator.
- Implement a basic System Info application.
- Implement automated tests.
- Generate screenshots.
- Establish documentation.

## v0.2 — UI Framework

- Reusable widgets.
- Layout primitives.
- Focus management.
- Theme system.
- Dialogs.
- Notifications.
- Text input.
- Snapshot testing.

## v0.3 — Application SDK

- Stable lifecycle.
- Application registration.
- Service access.
- Navigation.
- Application storage.
- Developer documentation.
- Example application.

## v0.4 — Physical Hardware

- ESP32-S3 build environment.
- ESP-IDF integration.
- Display driver.
- Keyboard driver.
- Hardware diagnostics.
- USB flashing.
- Factory firmware recovery documentation.
- First successful physical boot.

## v0.5 — Storage and Power

- NVS settings.
- microSD support.
- File manager.
- Battery monitoring.
- Brightness control.
- Idle and sleep behavior.

## v0.6 — Connectivity

- Wi-Fi.
- HTTP.
- Time synchronization.
- MQTT.
- Network configuration.

## v0.7 — Hardware Expansion

- GPS/GNSS.
- LoRa.
- Audio.
- IMU.
- Infrared.
- Mesh communication research.

## v0.8 — Background Services

- Background application capabilities.
- System notifications.
- Scheduled tasks.
- Resource arbitration.

## v0.9 — Reliability

- OTA firmware updates.
- Recovery mode.
- Crash diagnostics.
- Configuration migration.
- Memory profiling.
- Long-running stability tests.

## v1.0 — Stable Release

- Stable application SDK.
- Reliable physical device support.
- Complete documentation.
- Reproducible builds.
- Release artifacts.
- Public contribution guidelines.

## Future Research

- Lua scripting
- Sandboxed application execution
- WebAssembly feasibility
- Dynamically installable applications
- Additional M5Stack hardware targets
- Companion desktop application
- Wireless development and debugging

These are research directions, not commitments.

---

# 20. Working Protocol

Before making major architectural changes:

1. Inspect the existing repository.
2. Read AGENTS.md and relevant documentation.
3. Identify existing constraints.
4. Verify assumptions against primary sources.
5. Present a concise implementation plan.
6. Implement the changes.
7. Run tests and quality checks.
8. Update documentation.
9. Summarize the result and remaining limitations.

Work autonomously within the requested milestone.

Do not repeatedly ask for approval for ordinary engineering
decisions.

Ask for clarification only when a decision has significant
consequences, creates irreversible changes, requires
credentials, or fundamentally changes the project direction.

Prefer working software over excessive planning.

Do not introduce fake implementations that silently report
success.

Simulated hardware must be explicitly identified as simulated.

Do not publish the repository, create remote repositories,
push changes, purchase services, or flash physical hardware
without explicit authorization.

Do not rewrite unrelated files or discard user changes.

---

# 21. Immediate Task — Implement v0.1

Begin development now.

The repository may be completely empty.

First inspect the local environment, installed Rust toolchain,
available dependencies, operating system, and existing files.

Then:

1. Research and validate the proposed Rust architecture.
2. Choose a suitable lightweight simulator backend.
3. Initialize the Cargo workspace.
4. Establish the initial crate dependency structure.
5. Implement a portable display abstraction.
6. Implement keyboard event handling.
7. Implement the core application lifecycle.
8. Implement a basic UI framework.
9. Implement the Astra OS launcher.
10. Implement a functional calculator.
11. Implement a System Info application.
12. Implement navigation between applications.
13. Implement headless execution and screenshot generation.
14. Write meaningful automated tests.
15. Create initial project documentation.
16. Create AGENTS.md and CLAUDE.md.
17. Configure host-side CI.
18. Build and run the simulator.
19. Inspect generated screenshots.
20. Fix visual and functional issues.
21. Run formatting, linting, and tests.

The first version should be genuinely functional and
visually polished within the limitations of a 240x135 display.

Do not implement the complete future roadmap during this task.

Do not spend the entire session designing abstractions.

Deliver a working vertical slice of the system.

---

# 22. Acceptance Criteria for v0.1

The milestone is complete when:

- The repository contains a working Rust workspace.
- The simulator runs using cargo run -p simulator.
- No connected ESP32 device is required.
- No ESP32 toolchain is required for simulator development.
- A 240x135 logical display is rendered at 4x scale.
- The launcher is usable entirely with the keyboard.
- The calculator performs actual arithmetic.
- System Info displays meaningful platform information.
- Applications can be opened and closed repeatedly.
- Escape returns to the launcher.
- The portable core does not depend on SDL2 or ESP-IDF.
- Automated tests pass.
- Formatting checks pass.
- Clippy checks pass.
- Screenshots of the working UI are generated.
- README contains accurate setup and execution instructions.
- Architectural decisions are documented.
- Future AI agents can resume work from repository context.

If any acceptance criterion cannot be completed, explain
the exact blocker and continue with all remaining tasks.

At the end, provide:

1. Implementation summary.
2. Architecture overview.
3. Repository structure.
4. Exact commands to build and run.
5. Test results.
6. Screenshots of the implemented interface.
7. Known limitations.
8. Recommended next milestone.

Communicate with me in Russian.

Write source code, comments, documentation, commit messages,
and technical identifiers in English.

Start now.
