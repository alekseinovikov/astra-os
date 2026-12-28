//! The example application in the simulated device. Run it with
//! `cargo test -p simulator --features example --test example`.
#![cfg(feature = "example")]
#![allow(clippy::unwrap_used)]

use astra_hal::input::KeyCode;
use simulator::{Config, Machine};

#[test]
fn counts_survive_a_restart() {
    let mut machine = Machine::boot(Config::default()).unwrap();
    let open = |machine: &mut Machine| {
        (0..20).for_each(|_| machine.tap(KeyCode::Down));
        machine.tap(KeyCode::Enter);
        assert_eq!(machine.runtime().active_app().0, "example.counters");
    };
    open(&mut machine);
    let empty = machine.screen().pixels().to_vec();
    (0..3).for_each(|_| machine.tap(KeyCode::Enter));
    let counted = machine.screen().pixels().to_vec();
    assert!(counted != empty);

    machine.shutdown();
    let storage = machine.power_off();
    let mut machine = Machine::boot_with(Config::default(), storage).unwrap();
    open(&mut machine);
    assert!(machine.screen().pixels() == counted);
}
