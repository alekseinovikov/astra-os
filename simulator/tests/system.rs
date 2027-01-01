//! End-to-end behaviour of the real applications in the simulated device.
#![allow(clippy::unwrap_used)]

use std::time::Duration;

use astra_hal::input::{KeyCode, KeyPhase, Modifiers};
use astra_mesh::{Delivery, Way};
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
        (0, "astra.mesh"),
        (1, "astra.calculator"),
        (2, "astra.notes"),
        (3, "astra.clock"),
        (4, "astra.system-info"),
        (5, "astra.settings"),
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
    assert_eq!(active(&machine), "astra.mesh");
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

    (0..4).for_each(|_| machine.tap(KeyCode::Down));
    machine.tap(KeyCode::Enter);
    let before = machine.screen().pixels().to_vec();
    assert!(!machine.advance(Duration::from_millis(900)));
    assert!(machine.advance(Duration::from_millis(200)));
    assert!(machine.screen().pixels() != before);
}

#[test]
fn holding_a_key_repeats_in_virtual_time() {
    let mut machine = boot();
    machine.tap(KeyCode::Down);
    machine.tap(KeyCode::Enter);
    let modifiers = Modifiers::default();
    machine.key(KeyCode::Char('7'), modifiers, KeyPhase::Pressed);
    // One press, then repeats at 400, 460, 520, 580, 640 and 700 ms.
    machine.advance(Duration::from_millis(700));
    machine.key(KeyCode::Char('7'), modifiers, KeyPhase::Released);
    machine.advance(Duration::from_secs(5));
    let held = machine.screen().pixels().to_vec();

    let mut other = boot();
    other.tap(KeyCode::Down);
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
    (0..4).for_each(|_| machine.tap(KeyCode::Down));
    machine.tap(KeyCode::Enter);
    assert_eq!(active(&machine), "astra.system-info");
}

fn open_settings() -> Machine {
    let mut machine = boot();
    (0..5).for_each(|_| machine.tap(KeyCode::Down));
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
    (0..5).for_each(|_| machine.tap(KeyCode::Up));
    machine.tap(KeyCode::Enter);
    assert_eq!(active(&machine), "astra.mesh");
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
    (0..2).for_each(|_| machine.tap(KeyCode::Down));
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
    (0..2).for_each(|_| machine.tap(KeyCode::Down));
    machine.tap(KeyCode::Enter);
    machine.tap(KeyCode::Enter);
    machine.type_text("draft");
    machine.advance(Duration::from_secs(5));
    let editor = machine.screen().pixels().to_vec();
    machine.tap(KeyCode::Home);
    machine.tap(KeyCode::Enter);
    assert!(machine.screen().pixels() == editor);
}

fn open_clock(pages: usize) -> Machine {
    let mut machine = boot();
    (0..3).for_each(|_| machine.tap(KeyCode::Down));
    machine.tap(KeyCode::Enter);
    assert_eq!(active(&machine), "astra.clock");
    (0..pages).for_each(|_| machine.tap(KeyCode::Right));
    machine
}

/// Starts a countdown of ten seconds.
fn start_countdown() -> Machine {
    let mut machine = open_clock(2);
    machine.type_text("0010");
    machine.tap(KeyCode::Enter);
    machine
}

#[test]
fn a_countdown_ends_while_another_application_is_open() {
    for leave in [KeyCode::Home, KeyCode::Escape] {
        let mut machine = start_countdown();
        machine.tap(leave);
        assert_eq!(active(&machine), "astra.launcher");
        assert_eq!(machine.runtime().apps()[4].state, AppState::Suspended);
        (0..2).for_each(|_| machine.tap(KeyCode::Up));
        machine.tap(KeyCode::Enter);
        machine.advance(Duration::from_millis(9999));
        assert_eq!(machine.runtime().notification(), None);
        machine.advance(Duration::from_millis(1));
        assert_eq!(machine.runtime().notification(), Some("Time is up"));
        assert_eq!(active(&machine), "astra.calculator", "is not interrupted");
    }
}

#[test]
fn an_unnoticed_countdown_reminds_for_a_minute() {
    let mut machine = start_countdown();
    machine.tap(KeyCode::Home);
    machine.advance(Duration::from_secs(10));
    let mut reminders = 0;
    for _ in 0..30 {
        reminders += usize::from(machine.runtime().notification().is_some());
        machine.advance(Duration::from_secs(5));
    }
    assert_eq!(reminders, 12);
    assert_eq!(machine.runtime().next_deadline(), None);
}

#[test]
fn opening_the_clock_ends_the_reminders() {
    let mut machine = start_countdown();
    machine.tap(KeyCode::Left);
    machine.tap(KeyCode::Home);
    machine.advance(Duration::from_secs(11));
    machine.tap(KeyCode::Enter);
    machine.advance(Duration::from_secs(5));
    assert_eq!(machine.runtime().notification(), None);
    assert_eq!(machine.runtime().next_deadline(), None);
    // Nothing is running any more, so ESC closes the application.
    machine.tap(KeyCode::Escape);
    assert_eq!(machine.runtime().apps()[4].state, AppState::Stopped);
}

#[test]
fn a_paused_countdown_does_not_ring() {
    let mut machine = start_countdown();
    machine.advance(Duration::from_secs(4));
    machine.tap(KeyCode::Enter);
    machine.tap(KeyCode::Home);
    machine.advance(Duration::from_secs(60));
    assert_eq!(machine.runtime().notification(), None);
    machine.tap(KeyCode::Enter);
    machine.tap(KeyCode::Enter);
    machine.tap(KeyCode::Home);
    machine.advance(Duration::from_millis(5999));
    assert_eq!(machine.runtime().notification(), None);
    machine.advance(Duration::from_millis(1));
    assert_eq!(machine.runtime().notification(), Some("Time is up"));
}

#[test]
fn the_stopwatch_runs_in_the_background_without_waking_the_system() {
    let run = |leave: bool| {
        let mut machine = open_clock(1);
        machine.tap(KeyCode::Enter);
        if leave {
            machine.tap(KeyCode::Escape);
            assert_eq!(machine.runtime().next_deadline(), None);
        }
        machine.advance(Duration::from_millis(75_300));
        if leave {
            machine.tap(KeyCode::Enter);
        }
        machine.screen().pixels().to_vec()
    };
    assert!(run(true) == run(false));
}

#[test]
fn the_countdown_wakes_the_system_once_per_second() {
    let mut machine = start_countdown();
    // Lets the changed duration be saved.
    machine.advance(Duration::from_millis(2500));
    assert!(!machine.advance(Duration::from_millis(499)));
    assert!(machine.advance(Duration::from_millis(1)));
    assert!(!machine.advance(Duration::from_millis(999)));
}

#[test]
fn a_mesh_message_is_announced_once_and_kept() {
    let mut machine = boot();
    machine.receive_next();
    assert_eq!(machine.runtime().notification(), None, "a node is not news");
    machine.receive_next();
    let expected = "Mari: Hello, is anybody here?";
    assert_eq!(machine.runtime().notification(), Some(expected));
    machine.advance(Duration::from_secs(5));
    // The same packet, passed on by another node.
    let (mut copy, signal) = simulator::traffic::packet(1).unwrap();
    copy[2] ^= 0xFF;
    machine.receive(&copy, signal);
    assert_eq!(machine.runtime().notification(), None);
    let mesh = machine.runtime().mesh();
    assert_eq!((mesh.packets(), mesh.messages().len()), (3, 1));
}

#[test]
fn packets_arrive_on_their_own_only_if_asked_to() {
    let packets = |traffic| {
        let config = Config {
            traffic,
            ..Config::default()
        };
        let mut machine = Machine::boot(config).unwrap();
        machine.advance(Duration::from_secs(600));
        machine.runtime().mesh().packets()
    };
    assert_eq!(packets(false), 0);
    assert_eq!(packets(true), 12);
}

/// Opens Mesh at the page with the channels, after everybody was heard.
fn mesh_to_write() -> Machine {
    let mut machine = boot();
    while machine.receive_next() {}
    machine.tap(KeyCode::Enter);
    assert_eq!(active(&machine), "astra.mesh");
    machine.tap(KeyCode::Right);
    // One of the messages was for the owner, and is confirmed.
    machine.advance(Duration::from_secs(5));
    assert_eq!(machine.transmitted().len(), 1);
    machine
}

/// How far the latest message got.
fn delivery(machine: &Machine) -> Delivery {
    match machine.runtime().mesh().messages()[0].way {
        Way::Sent { delivery, .. } => delivery,
        ref way => panic!("{way:?}"),
    }
}

#[test]
fn a_message_reaches_whoever_is_there() {
    // Mari answers and Peter does not.
    for (row, attempts, end) in [(0, 1, Delivery::Delivered), (1, 3, Delivery::Failed)] {
        let mut machine = mesh_to_write();
        let before = machine.transmitted().len();
        machine.tap(KeyCode::Right);
        (0..row).for_each(|_| machine.tap(KeyCode::Down));
        machine.tap(KeyCode::Enter);
        if row == 0 {
            // There is a chat with Mari already.
            machine.tap(KeyCode::Enter);
        }
        machine.type_text("On my way");
        machine.tap(KeyCode::Enter);
        assert_eq!(delivery(&machine), Delivery::Sent);
        assert_eq!(machine.runtime().mesh().messages()[0].text, "On my way");
        machine.advance(Duration::from_secs(120));
        assert_eq!(delivery(&machine), end);
        assert_eq!(machine.transmitted().len() - before, attempts);
    }
}

#[test]
fn a_message_to_everybody_is_transmitted_once() {
    let mut machine = mesh_to_write();
    let before = machine.transmitted().len();
    // The chat, and then a draft.
    (0..2).for_each(|_| machine.tap(KeyCode::Enter));
    machine.type_text("Hi");
    machine.tap(KeyCode::Enter);
    machine.advance(Duration::from_secs(120));
    assert_eq!(delivery(&machine), Delivery::Sent);
    assert_eq!(machine.transmitted().len() - before, 1);
}

#[test]
fn a_message_to_the_owner_is_confirmed_without_asking() {
    let mut machine = mesh_to_write();
    let before = machine.transmitted().len();
    let (frame, signal) = simulator::traffic::to_owner(2, "Are you there?");
    machine.receive(&frame, signal);
    machine.advance(Duration::from_secs(5));
    assert_eq!(machine.transmitted().len() - before, 1);
}

#[test]
fn the_test_channel_answers() {
    let mut machine = mesh_to_write();
    machine.tap(KeyCode::Down);
    machine.tap(KeyCode::Enter);
    machine.type_text("test");
    machine.tap(KeyCode::Enter);
    machine.advance(Duration::from_secs(10));
    let answer = &machine.runtime().mesh().messages()[0];
    assert!(answer.text.contains("pong"), "{answer:?}");
}

#[test]
fn the_owner_is_announced_on_request_only() {
    let mut machine = mesh_to_write();
    let before = machine.transmitted().len();
    machine.advance(Duration::from_secs(3600));
    assert_eq!(machine.transmitted().len(), before);
    (0..3).for_each(|_| machine.tap(KeyCode::Right));
    for key in [KeyCode::Enter, KeyCode::Right, KeyCode::Enter] {
        machine.tap(key);
    }
    machine.advance(Duration::from_secs(1));
    assert_eq!(machine.transmitted().len() - before, 1);
    let (_, delivery) = machine.runtime().mesh().announced().unwrap();
    assert_eq!(delivery, Delivery::Sent);
}

fn new_device() -> Machine {
    let config = Config {
        new: true,
        ..Config::default()
    };
    let mut machine = Machine::boot(config).unwrap();
    machine.tap(KeyCode::Enter);
    machine
}

#[test]
fn a_new_device_is_set_up_in_mesh() {
    let mut machine = new_device();
    assert!(machine.receive_next());
    assert_eq!(machine.runtime().mesh().packets(), 0, "not tuned yet");
    machine.tap(KeyCode::Enter);
    machine.type_text("Robin");
    machine.tap(KeyCode::Enter);
    assert_eq!(machine.runtime().mesh().owner(), Some("Robin"));
    assert!(machine.transmitted().is_empty(), "only when asked");
    // Agree to be announced.
    machine.tap(KeyCode::Enter);
    machine.advance(Duration::from_secs(1));
    assert_eq!(machine.transmitted().len(), 1);
    // Now messages can be read and sent.
    while machine.receive_next() {}
    let messages = machine.runtime().mesh().messages();
    assert!(
        messages
            .iter()
            .any(|m| m.text.starts_with("Coming for tea"))
    );
    machine.advance(Duration::from_secs(5));
    assert_eq!(machine.transmitted().len(), 2, "confirmed");
}

#[test]
fn a_device_without_rules_for_its_region_never_transmits() {
    let mut machine = new_device();
    // Brazil.
    (0..12).for_each(|_| machine.tap(KeyCode::Down));
    machine.tap(KeyCode::Enter);
    let region = machine.runtime().mesh().region().unwrap();
    assert_eq!((region.name, region.limits), ("Brazil", None));
    machine.type_text("Robin");
    machine.tap(KeyCode::Enter);
    while machine.receive_next() {}
    assert!(!machine.runtime().mesh().messages().is_empty());
    (0..4).for_each(|_| machine.tap(KeyCode::Right));
    for key in [KeyCode::Enter, KeyCode::Right, KeyCode::Enter] {
        machine.tap(key);
    }
    machine.advance(Duration::from_secs(60));
    assert!(machine.transmitted().is_empty());
}

#[test]
fn the_name_can_be_changed_later() {
    let mut machine = mesh_to_write();
    (0..3).for_each(|_| machine.tap(KeyCode::Right));
    machine.tap(KeyCode::Down);
    machine.tap(KeyCode::Enter);
    (0..4).for_each(|_| machine.tap(KeyCode::Backspace));
    machine.type_text("Robin");
    machine.tap(KeyCode::Enter);
    machine.tap(KeyCode::Escape);
    assert_eq!(machine.runtime().mesh().owner(), Some("Robin"));
    // The keys are still the same.
    let (frame, signal) = simulator::traffic::to_owner(2, "Still you?");
    machine.receive(&frame, signal);
    assert_eq!(machine.runtime().mesh().messages()[0].text, "Still you?");
}
