//! Compares rendered screens with reviewed images, pixel by pixel.
//!
//! After an intended visual change, run
//! `UPDATE_SNAPSHOTS=1 cargo test -p simulator --test snapshots`
//! and review the changed images before committing them.
#![allow(clippy::unwrap_used)]

use std::{fs, path::Path, time::Duration};

use astra_hal::system::Battery;
use simulator::{Config, HostStorage, Machine, screenshot, script};

fn check(name: &str, config: Config, steps: &str) {
    compare(name, Machine::boot(config).unwrap(), steps);
}

fn compare(name: &str, mut machine: Machine, steps: &str) {
    script::run(&mut machine, &script::parse(steps).unwrap(), 1).unwrap();
    let file = format!("{name}.png");
    let expected = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/snapshots")
        .join(&file);
    if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
        screenshot::save(machine.screen(), 1, &expected).unwrap();
        return;
    }
    let same = fs::exists(&expected).unwrap()
        && screenshot::load(&expected).unwrap() == screenshot::to_rgb(machine.screen(), 1);
    if !same {
        let actual = Path::new(env!("CARGO_TARGET_TMPDIR")).join(&file);
        screenshot::save(machine.screen(), 1, &actual).unwrap();
        panic!("{} differs from {}", actual.display(), expected.display());
    }
}

#[test]
fn launcher() {
    check("launcher", Config::default(), "down");
}

#[test]
fn launcher_with_running_application() {
    let battery = Some(Battery {
        percent: 9,
        charging: Some(false),
    });
    let config = Config {
        battery,
        ..Config::default()
    };
    check("launcher-running", config, "down enter type:1 home");
}

#[test]
fn calculator_typing() {
    let steps = "down enter type:(12+3)*4 enter type:/7 enter type:2*(3+4";
    check("calculator-typing", Config::default(), steps);
}

#[test]
fn calculator_result() {
    let steps = "down enter type:0.1+0.2 enter type:1/3 enter type:*3 enter type:-1/7000 enter";
    check("calculator-result", Config::default(), steps);
}

#[test]
fn calculator_error() {
    check(
        "calculator-error",
        Config::default(),
        "down enter type:8/(2-2) enter",
    );
}

#[test]
fn calculator_longest_input() {
    let steps = "down enter type:9999999999999999999*9999999999999 enter \
                 type:-88888888888888888888888888888888888 enter";
    check("calculator-long", Config::default(), steps);
}

#[test]
fn system_info() {
    let battery = Some(Battery {
        percent: 100,
        charging: Some(true),
    });
    let config = Config {
        battery,
        cpu: "test-cpu",
        ..Config::default()
    };
    check(
        "system-info",
        config,
        "down down down down enter wait:3725000",
    );
}

/// The Cardputer cannot tell whether its battery is charging.
#[test]
fn system_info_with_unknown_charging() {
    let battery = Some(Battery {
        percent: 100,
        charging: None,
    });
    let config = Config {
        battery,
        cpu: "test-cpu",
        ..Config::default()
    };
    check(
        "system-info-charging-unknown",
        config,
        "down down down down enter",
    );
}

#[test]
fn settings() {
    let steps = "down down down down down enter down left left";
    check("settings", Config::default(), steps);
}

#[test]
fn settings_paper_theme() {
    let steps = "down down down down down enter right down down enter down right";
    check("settings-paper", Config::default(), steps);
}

#[test]
fn launcher_amber_theme() {
    let steps = "down down down down down enter right right esc";
    check("launcher-amber", Config::default(), steps);
}

#[test]
fn calculator_editing() {
    let steps = "down enter type:1/3 enter type:*(4+5) left left left";
    check("calculator-editing", Config::default(), steps);
}

const TWO_NOTES: &str = "down down enter enter type:Shopping enter type:milk esc \
                         up enter type:An-exceptionally-long-title-that-cannot-fit esc";

#[test]
fn notes_list() {
    let steps = format!("{TWO_NOTES} wait:3000");
    check("notes-list", Config::default(), &steps);
}

#[test]
fn notes_warn_about_missing_storage() {
    let machine = Machine::boot_with(Config::default(), HostStorage::None).unwrap();
    compare("notes-empty", machine, "down down enter");
}

#[test]
fn notes_editor() {
    let words = "type:Astra space type:wraps space type:long space type:lines space \
                 type:between space type:whole space type:words. enter enter type:Second space \
                 type:paragraph up up left left wait:3000";
    let steps = format!("down down enter enter {words}");
    check("notes-editor", Config::default(), &steps);
}

#[test]
fn notes_editor_scrolls_to_the_cursor() {
    let lines: String = (1..=14).map(|n| format!("type:line{n} enter ")).collect();
    let steps = format!("down down enter enter {lines} wait:3000");
    check("notes-scrolled", Config::default(), &steps);
}

#[test]
fn notes_delete_dialog() {
    let steps = format!("{TWO_NOTES} backspace right wait:3000");
    check("notes-delete", Config::default(), &steps);
}

#[test]
fn simulated_time_is_deterministic() {
    let run = || {
        let mut machine = Machine::boot(Config::default()).unwrap();
        machine.type_text("x");
        machine.advance(Duration::from_secs(90));
        machine.screen().pixels().to_vec()
    };
    assert!(run() == run());
}

const CLOCK: &str = "down down down enter";

#[test]
fn clock() {
    check("clock", Config::default(), CLOCK);
}

#[test]
fn clock_without_time() {
    let config = Config {
        clock: None,
        ..Config::default()
    };
    check("clock-unset", config, CLOCK);
}

#[test]
fn stopwatch() {
    let steps = format!("{CLOCK} right enter wait:83460");
    check("clock-stopwatch", Config::default(), &steps);
}

#[test]
fn stopwatch_after_an_hour() {
    let steps = format!("{CLOCK} right enter wait:44525000 enter");
    check("clock-stopwatch-hours", Config::default(), &steps);
}

#[test]
fn timer_setup() {
    let steps = format!("{CLOCK} right right type:0730");
    check("clock-timer-setup", Config::default(), &steps);
}

#[test]
fn timer_running() {
    let steps = format!("{CLOCK} right right enter wait:100000");
    check("clock-timer", Config::default(), &steps);
}

#[test]
fn timer_ringing() {
    let steps = format!("{CLOCK} right right enter wait:300000");
    check("clock-timer-ringing", Config::default(), &steps);
}

#[test]
fn timer_ends_in_the_background() {
    let steps = format!("{CLOCK} right right enter home wait:300000");
    check("clock-timer-background", Config::default(), &steps);
}

const MESH: &str = "enter";
const ALL_PACKETS: &str = "packet packet packet packet packet packet packet packet packet packet \
                           packet packet";

#[test]
fn mesh_chats() {
    let steps = format!("{MESH} packet packet wait:180000 {ALL_PACKETS} down");
    check("mesh-chats", Config::default(), &steps);
}

#[test]
fn mesh_chat() {
    let steps = format!("{MESH} {ALL_PACKETS} enter wait:180000");
    check("mesh-chat", Config::default(), &steps);
}

#[test]
fn mesh_chat_scrolled() {
    let steps = format!("{MESH} {ALL_PACKETS} enter up up up up up up");
    check("mesh-chat-scrolled", Config::default(), &steps);
}

#[test]
fn mesh_nodes() {
    let steps = format!("{MESH} right right right {ALL_PACKETS} wait:3000 down down");
    check("mesh-nodes", Config::default(), &steps);
}

#[test]
fn mesh_node() {
    let steps = format!("{MESH} right right right packet enter wait:120000");
    check("mesh-node", Config::default(), &steps);
}

#[test]
fn mesh_radio() {
    let steps = format!("{MESH} {ALL_PACKETS} right right right right");
    check("mesh-radio", Config::default(), &steps);
}

#[test]
fn mesh_without_a_radio() {
    let config = Config {
        radio: false,
        ..Config::default()
    };
    // The packet is lost.
    check("mesh-no-radio", config, &format!("{MESH} packet packet"));
}

#[test]
fn mesh_notification() {
    let steps = "packet packet packet packet packet";
    check("mesh-notification", Config::default(), steps);
}

#[test]
fn mesh_message_in_cyrillic_with_an_emoji() {
    let steps = format!("{MESH} packet packet packet packet packet enter");
    check("mesh-cyrillic", Config::default(), &steps);
}

const DRAFT: &str = "type:On space type:my space type:way!";

#[test]
fn mesh_channels() {
    let steps = format!("{MESH} {ALL_PACKETS} right down");
    check("mesh-channels", Config::default(), &steps);
}

#[test]
fn mesh_people() {
    let steps = format!("{MESH} {ALL_PACKETS} right right down");
    check("mesh-people", Config::default(), &steps);
}

#[test]
fn mesh_draft() {
    let steps = format!("{MESH} {ALL_PACKETS} right right down enter {DRAFT}");
    check("mesh-draft", Config::default(), &steps);
}

#[test]
fn mesh_join() {
    let steps = format!("{MESH} right down down enter type:harbour");
    check("mesh-join", Config::default(), &steps);
}

#[test]
fn mesh_test_channel() {
    let steps = format!("{MESH} {ALL_PACKETS} right down enter type:test enter wait:10000");
    check("mesh-test-channel", Config::default(), &steps);
}

#[test]
fn mesh_chat_with_a_person() {
    let steps = format!("{MESH} {ALL_PACKETS} down enter enter {DRAFT} enter wait:3000");
    check("mesh-person", Config::default(), &steps);
}

#[test]
fn mesh_message_that_nobody_confirmed() {
    let steps = format!(
        "{MESH} {ALL_PACKETS} right right down enter {DRAFT} enter wait:60000 esc left left"
    );
    check("mesh-failed", Config::default(), &steps);
}

#[test]
fn mesh_announce() {
    let steps = format!("{MESH} {ALL_PACKETS} right right right right enter right");
    check("mesh-announce", Config::default(), &steps);
}

fn new() -> Config {
    Config {
        new: true,
        ..Config::default()
    }
}

#[test]
fn mesh_regions() {
    let steps = format!("{MESH} down down down down down down down down down down");
    check("mesh-regions", new(), &steps);
}

#[test]
fn mesh_name() {
    check("mesh-name", new(), &format!("{MESH} enter type:Alex"));
}

#[test]
fn mesh_listen_only() {
    let steps = format!(
        "{MESH} {} enter type:Alex enter right right right right down down packet packet",
        ["down"; 12].join(" ")
    );
    check("mesh-listen-only", new(), &steps);
}

#[test]
fn mesh_without_a_region() {
    check("mesh-no-region", new(), &format!("{MESH} esc"));
}
