//! End-to-end behaviour of the real applications in the simulated device.
#![allow(clippy::unwrap_used)]

use std::time::Duration;

use astra_hal::input::{KeyCode, KeyPhase, Modifiers};
use astra_sdk::{AppState, theme::ThemeId};
use simulator::{Config, Machine};

fn boot() -> Machine {
    Machine::boot(Config::default()).unwrap()
}

fn active(machine: &Machine) -> &'static str {
    machine.runtime().active_app().0
}

#[test]
fn every_application_opens_and_closes() {
    let mut machine = boot();
    let home = machine.screen().pixels().to_vec();
    for (downs, id) in [
        (0, "astra.calculator"),
        (1, "astra.notes"),
        (2, "astra.system-info"),
        (3, "astra.settings"),
    ] {
        (0..downs).for_each(|_| machine.tap(KeyCode::Down));
        machine.tap(KeyCode::Enter);
        assert_eq!(active(&machine), id);
        assert!(machine.screen().pixels() != home);
        machine.tap(KeyCode::Escape);
        assert_eq!(active(&machine), "astra.launcher");
        (0..downs).for_each(|_| machine.tap(KeyCode::Up));
        // Let notifications of the application expire.
        machine.advance(Duration::from_secs(5));
        assert!(machine.screen().pixels() == home, "{id} left traces");
    }
}

#[test]
fn launcher_selection_stops_at_the_ends_and_survives_launches() {
    let mut machine = boot();
    machine.tap(KeyCode::Up);
    machine.tap(KeyCode::Enter);
    assert_eq!(active(&machine), "astra.calculator");
    machine.tap(KeyCode::Escape);
    (0..20).for_each(|_| machine.tap(KeyCode::Down));
    for _ in 0..2 {
        machine.tap(KeyCode::Enter);
        assert_eq!(active(&machine), "astra.settings");
        machine.tap(KeyCode::Escape);
    }
}

#[test]
fn home_keeps_the_calculation_and_escape_discards_it() {
    let mut machine = boot();
    machine.tap(KeyCode::Enter);
    let empty = machine.screen().pixels().to_vec();
    machine.type_text("12*3");
    let typed = machine.screen().pixels().to_vec();

    machine.tap(KeyCode::Home);
    assert_eq!(machine.runtime().apps()[1].state, AppState::Suspended);
    machine.tap(KeyCode::Enter);
    assert!(machine.screen().pixels() == typed);

    machine.tap(KeyCode::Escape);
    machine.tap(KeyCode::Enter);
    assert!(machine.screen().pixels() == empty);
}

#[test]
fn switching_a_thousand_times_ends_where_it_started() {
    let mut machine = boot();
    let home = machine.screen().pixels().to_vec();
    for i in 0..1000 {
        machine.tap(KeyCode::Enter);
        machine.type_text("1+1");
        machine.tap(if i % 2 == 0 {
            KeyCode::Home
        } else {
            KeyCode::Escape
        });
    }
    assert!(machine.screen().pixels() == home);
}

#[test]
fn the_launcher_is_idle_and_system_info_updates_once_per_second() {
    let mut machine = boot();
    assert_eq!(machine.runtime().next_deadline(), None);
    assert!(!machine.advance(Duration::from_secs(20)));

    (0..2).for_each(|_| machine.tap(KeyCode::Down));
    machine.tap(KeyCode::Enter);
    let before = machine.screen().pixels().to_vec();
    assert!(!machine.advance(Duration::from_millis(900)));
    assert!(machine.advance(Duration::from_millis(200)));
    assert!(machine.screen().pixels() != before);
}

#[test]
fn holding_a_key_repeats_in_virtual_time() {
    let mut machine = boot();
    machine.tap(KeyCode::Enter);
    let modifiers = Modifiers::default();
    machine.key(KeyCode::Char('7'), modifiers, KeyPhase::Pressed);
    // One press, then repeats at 400, 460, 520, 580, 640 and 700 ms.
    machine.advance(Duration::from_millis(700));
    machine.key(KeyCode::Char('7'), modifiers, KeyPhase::Released);
    machine.advance(Duration::from_secs(5));
    let held = machine.screen().pixels().to_vec();

    let mut other = boot();
    other.tap(KeyCode::Enter);
    other.type_text("7777777");
    assert!(other.screen().pixels() == held);
}

#[test]
fn missing_hardware_does_not_prevent_boot() {
    let config = Config {
        battery: None,
        clock: None,
        ..Config::default()
    };
    let mut machine = Machine::boot(config).unwrap();
    (0..2).for_each(|_| machine.tap(KeyCode::Down));
    machine.tap(KeyCode::Enter);
    assert_eq!(active(&machine), "astra.system-info");
}

fn open_settings() -> Machine {
    let mut machine = boot();
    (0..3).for_each(|_| machine.tap(KeyCode::Down));
    machine.tap(KeyCode::Enter);
    assert_eq!(active(&machine), "astra.settings");
    machine
}

#[test]
fn a_theme_chosen_in_settings_applies_to_every_application() {
    let mut machine = open_settings();
    machine.tap(KeyCode::Right);
    machine.tap(KeyCode::Escape);
    let paper = ThemeId::Paper.theme().colors;
    assert_eq!(machine.screen().pixel(230, 121), Some(paper.background));
    (0..3).for_each(|_| machine.tap(KeyCode::Up));
    machine.tap(KeyCode::Enter);
    assert_eq!(active(&machine), "astra.calculator");
    assert_eq!(machine.screen().pixel(230, 20), Some(paper.background));
}

#[test]
fn brightness_reaches_the_display_and_stays_visible() {
    let mut machine = open_settings();
    assert_eq!(machine.brightness(), 80);
    machine.tap(KeyCode::Down);
    machine.tap(KeyCode::Right);
    assert_eq!(machine.brightness(), 90);
    (0..30).for_each(|_| machine.tap(KeyCode::Left));
    assert_eq!(machine.brightness(), 10);
}

#[test]
fn key_repeat_can_be_turned_off() {
    let mut machine = open_settings();
    (0..2).for_each(|_| machine.tap(KeyCode::Down));
    machine.tap(KeyCode::Enter);
    // Lets the settings be saved.
    machine.advance(Duration::from_secs(5));
    machine.key(KeyCode::Up, Modifiers::default(), KeyPhase::Pressed);
    assert_eq!(machine.runtime().next_deadline(), None);
}

#[test]
fn notes_survive_closing_the_application() {
    let mut machine = boot();
    machine.tap(KeyCode::Down);
    machine.tap(KeyCode::Enter);
    assert_eq!(active(&machine), "astra.notes");
    machine.tap(KeyCode::Enter);
    machine.type_text("Buy milk");
    machine.tap(KeyCode::Escape);
    assert_eq!(active(&machine), "astra.notes", "leaves the editor only");
    machine.advance(Duration::from_secs(5));
    let list = machine.screen().pixels().to_vec();

    machine.tap(KeyCode::Escape);
    assert_eq!(active(&machine), "astra.launcher");
    machine.tap(KeyCode::Enter);
    machine.tap(KeyCode::Down);
    machine.advance(Duration::from_secs(5));
    assert!(machine.screen().pixels() == list);
}

#[test]
fn going_home_keeps_the_editor_open() {
    let mut machine = boot();
    machine.tap(KeyCode::Down);
    machine.tap(KeyCode::Enter);
    machine.tap(KeyCode::Enter);
    machine.type_text("draft");
    machine.advance(Duration::from_secs(5));
    let editor = machine.screen().pixels().to_vec();
    machine.tap(KeyCode::Home);
    machine.tap(KeyCode::Enter);
    assert!(machine.screen().pixels() == editor);
}
