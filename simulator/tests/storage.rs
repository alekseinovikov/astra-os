//! Notes and settings across reboots, with real files and in memory.
#![allow(clippy::unwrap_used)]

use std::{fs, path::Path, time::Duration};

use astra_hal::input::KeyCode;
use astra_sdk::theme::ThemeId;
use simulator::{Config, HostStorage, Machine, script};

fn boot(storage: HostStorage) -> Machine {
    Machine::boot_with(Config::default(), storage).unwrap()
}

fn run(machine: &mut Machine, steps: &str) {
    script::run(machine, &script::parse(steps).unwrap(), 1).unwrap();
}

/// Opens Notes with the first note selected, after notifications are gone.
fn notes_screen(machine: &mut Machine) -> Vec<impl PartialEq + use<>> {
    run(machine, "home up up up up down down enter wait:5000");
    machine.screen().pixels().to_vec()
}

#[test]
fn notes_and_settings_survive_a_restart_in_files() {
    let directory = Path::new(env!("CARGO_TARGET_TMPDIR")).join("storage-restart");
    let _ = fs::remove_dir_all(&directory);
    let files = HostStorage::Files(directory.clone());

    let mut machine = boot(files.clone());
    run(
        &mut machine,
        "down down down down down enter right esc up up up up up",
    );
    run(
        &mut machine,
        "down down enter enter type:Milk enter type:bread esc esc",
    );
    let expected = notes_screen(&mut machine);
    machine.shutdown();

    let mut machine = boot(files);
    assert_eq!(machine.runtime().settings().theme, ThemeId::Paper);
    assert_eq!(machine.runtime().notification(), None);
    assert!(notes_screen(&mut machine) == expected);

    let mut names: Vec<_> = fs::read_dir(&directory)
        .unwrap()
        .map(|f| f.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, ["astra.notes.bin", "astra.system.bin"]);
}

#[test]
fn a_power_loss_costs_only_the_last_seconds() {
    let mut machine = boot(HostStorage::memory());
    run(&mut machine, "down down enter enter type:saved");
    machine.advance(Duration::from_secs(3));
    machine.type_text("-lost");
    let HostStorage::Memory(documents) = machine.power_off() else {
        panic!("storage kind changed");
    };
    assert!(documents["astra.notes"].ends_with(b"saved"));
}

#[test]
fn damaged_files_do_not_prevent_booting() {
    let directory = Path::new(env!("CARGO_TARGET_TMPDIR")).join("storage-damaged");
    let _ = fs::remove_dir_all(&directory);
    fs::create_dir_all(&directory).unwrap();
    fs::write(directory.join("astra.system.bin"), b"garbage").unwrap();
    // Larger than any valid document.
    fs::write(directory.join("astra.notes.bin"), vec![0; 100_000]).unwrap();

    let mut machine = boot(HostStorage::Files(directory.clone()));
    assert!(machine.runtime().notification().is_some());
    (0..2).for_each(|_| machine.tap(KeyCode::Down));
    machine.tap(KeyCode::Enter);
    assert_eq!(machine.runtime().active_app().0, "astra.notes");
    let kept = fs::read(directory.join("astra.system.damaged")).unwrap();
    assert_eq!(kept, b"garbage");
    assert!(directory.join("astra.notes.damaged").exists());
}

#[test]
fn joined_channels_survive_a_restart() {
    let directory = Path::new(env!("CARGO_TARGET_TMPDIR")).join("storage-channels");
    let _ = fs::remove_dir_all(&directory);
    let files = HostStorage::Files(directory);
    let names = |machine: &Machine| -> Vec<String> {
        let channels = machine.runtime().mesh().channels.all();
        channels.iter().map(|c| c.name().to_owned()).collect()
    };
    let mut machine = boot(files.clone());
    assert_eq!(names(&machine), ["Public", "#test"]);
    run(&mut machine, "enter right down backspace");
    assert_eq!(names(&machine), ["Public"]);
    run(&mut machine, "enter type:harbour enter");
    assert_eq!(names(&machine), ["Public", "#harbour"]);
    machine.shutdown();
    assert_eq!(names(&boot(files)), ["Public", "#harbour"]);
}

#[test]
fn chats_survive_a_restart() {
    let texts = |machine: &Machine| -> Vec<(String, bool)> {
        let messages = machine.runtime().mesh().messages().iter();
        messages.map(|m| (m.text.to_string(), m.unread)).collect()
    };
    let mut machine = boot(HostStorage::memory());
    while machine.receive_next() {}
    // Write in #test, and see the answer.
    run(
        &mut machine,
        "enter right down enter type:test enter wait:60000",
    );
    let expected = texts(&machine);
    assert!(expected[0].0.contains("pong") && !expected[0].1);
    assert!(expected.iter().any(|(_, unread)| *unread));

    // Without a shutdown, as when the battery is taken out.
    let mut machine = boot(machine.power_off());
    assert_eq!(texts(&machine), expected);
    // The simulated network says the same again.
    while machine.receive_next() {}
    assert_eq!(texts(&machine), expected);
}

#[test]
fn the_region_survives_a_restart() {
    let config = Config {
        new: true,
        ..Config::default()
    };
    let mut machine = Machine::boot_with(config, HostStorage::memory()).unwrap();
    assert_eq!(machine.runtime().mesh().region(), None);
    run(&mut machine, "enter down down enter wait:5000");
    let region = machine.runtime().mesh().region();
    assert!(region.is_some());
    // An owner that is already known does not change it.
    let machine = boot(machine.power_off());
    assert_eq!(machine.runtime().mesh().region(), region);
}
