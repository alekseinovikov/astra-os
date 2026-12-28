//! Compares rendered screens with reviewed images, pixel by pixel.
//!
//! After an intended visual change, run
//! `UPDATE_SNAPSHOTS=1 cargo test -p simulator --test snapshots`
//! and review the changed images before committing them.
#![allow(clippy::unwrap_used)]

use std::{fs, path::Path, time::Duration};

use astra_hal::system::Battery;
use simulator::{Config, Machine, screenshot, script};

fn check(name: &str, config: Config, steps: &str) {
    let mut machine = Machine::boot(config).unwrap();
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
        charging: false,
    });
    let config = Config {
        battery,
        ..Config::default()
    };
    check("launcher-running", config, "enter type:1 home");
}

#[test]
fn calculator_typing() {
    let steps = "enter type:(12+3)*4 enter type:/7 enter type:2*(3+4";
    check("calculator-typing", Config::default(), steps);
}

#[test]
fn calculator_result() {
    let steps = "enter type:0.1+0.2 enter type:1/3 enter type:*3 enter type:-1/7000 enter";
    check("calculator-result", Config::default(), steps);
}

#[test]
fn calculator_error() {
    check(
        "calculator-error",
        Config::default(),
        "enter type:8/(2-2) enter",
    );
}

#[test]
fn calculator_longest_input() {
    let steps = "enter type:9999999999999999999*9999999999999 enter \
                 type:-88888888888888888888888888888888888 enter";
    check("calculator-long", Config::default(), steps);
}

#[test]
fn system_info() {
    let battery = Some(Battery {
        percent: 100,
        charging: true,
    });
    let config = Config {
        battery,
        cpu: "test-cpu",
        ..Config::default()
    };
    check("system-info", config, "down enter wait:3725000");
}

#[test]
fn settings() {
    let steps = "down down enter down left left";
    check("settings", Config::default(), steps);
}

#[test]
fn settings_paper_theme() {
    let steps = "down down enter right down down enter down right";
    check("settings-paper", Config::default(), steps);
}

#[test]
fn launcher_amber_theme() {
    let steps = "down down enter right right esc";
    check("launcher-amber", Config::default(), steps);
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
