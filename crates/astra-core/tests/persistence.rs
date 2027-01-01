//! When state is written, and what happens when storage misbehaves.
#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;

use astra_core::{AppRegistry, Runtime};
use astra_hal::{
    input::{KeyCode, KeyEvent, KeyPhase, Modifiers},
    storage::{Storage, StorageError},
    system::PlatformInfo,
    time::Timestamp,
};
use astra_mesh::MeshLog;
use astra_sdk::{
    Action, AppContext, AppId, AppMetadata, Application, Event, EventResult, Icon, SystemView, Ui,
    state::{StateError, StateReader, StateWriter},
};

static ICON: Icon = Icon([0; 16]);

/// Remembers one character. The home application opens the other one.
#[derive(Default)]
struct Letter {
    id: &'static str,
    value: u8,
}

impl Application for Letter {
    fn metadata(&self) -> AppMetadata {
        AppMetadata {
            id: AppId(self.id),
            name: self.id,
            description: "",
            icon: &ICON,
        }
    }

    fn on_event(&mut self, event: Event, ctx: &mut AppContext<'_>) -> EventResult {
        if let Event::Input(input) = event {
            match input.action {
                Action::Confirm => ctx.launch(AppId("app")),
                Action::Text(c) => {
                    self.value = c as u8;
                    ctx.save_state();
                }
                Action::Up => ctx.save_state(),
                _ => return EventResult::Ignored,
            }
        }
        EventResult::Handled
    }

    fn state_version(&self) -> u8 {
        1
    }

    fn save(&self, out: &mut StateWriter<'_>) -> Result<(), StateError> {
        out.u8(self.value)
    }

    fn restore(&mut self, version: u8, data: &mut StateReader<'_>) -> Result<(), StateError> {
        if version != 1 {
            return Err(StateError);
        }
        self.value = data.u8()?;
        Ok(())
    }

    fn render(&self, _: &mut Ui<'_>, _: &SystemView<'_>) {}
}

struct Apps([Letter; 2]);

impl AppRegistry for Apps {
    fn len(&self) -> usize {
        2
    }
    fn get(&self, index: usize) -> Option<&dyn Application> {
        self.0.get(index).map(|a| a as _)
    }
    fn get_mut(&mut self, index: usize) -> Option<&mut dyn Application> {
        self.0.get_mut(index).map(|a| a as _)
    }
}

#[derive(Clone, Default)]
struct Disk {
    documents: BTreeMap<String, Vec<u8>>,
    writes: std::rc::Rc<std::cell::Cell<usize>>,
    fail_reads: bool,
    fail_writes: std::rc::Rc<std::cell::Cell<bool>>,
}

impl Storage for Disk {
    fn is_available(&self) -> bool {
        true
    }
    fn read(&mut self, name: &str, buffer: &mut [u8]) -> Result<Option<usize>, StorageError> {
        if self.fail_reads {
            return Err(StorageError::Io);
        }
        Ok(self.documents.get(name).map(|data| {
            buffer[..data.len()].copy_from_slice(data);
            data.len()
        }))
    }
    fn write(&mut self, name: &str, data: &[u8]) -> Result<(), StorageError> {
        if self.fail_writes.get() {
            return Err(StorageError::Io);
        }
        self.writes.set(self.writes.get() + 1);
        self.documents.insert(name.into(), data.into());
        Ok(())
    }
    fn set_aside(&mut self, name: &str) -> Result<(), StorageError> {
        let data = self.documents.remove(name).unwrap();
        self.documents.insert(format!("{name}.old"), data);
        Ok(())
    }
}

type System = Runtime<Apps, Disk>;

fn boot(disk: Disk) -> System {
    let apps = Apps(["home", "app"].map(|id| Letter { id, value: b'-' }));
    let platform = PlatformInfo {
        name: "test",
        cpu: "test",
        simulated: true,
        version: "0",
    };
    Runtime::boot(apps, disk, MeshLog::default(), platform, Timestamp::BOOT).unwrap()
}

fn tap(system: &mut System, code: KeyCode, ms: u64) {
    for phase in [KeyPhase::Pressed, KeyPhase::Released] {
        let modifiers = Modifiers::default();
        system
            .post_key(KeyEvent {
                code,
                navigation: None,
                modifiers,
                phase,
            })
            .unwrap();
    }
    system.tick(Timestamp::from_millis(ms));
}

/// The letter in the stored document of the application.
fn stored(disk: Disk) -> Option<u8> {
    let document = disk.documents.get("app")?;
    document.last().copied()
}

#[test]
fn changes_are_combined_into_one_write() {
    let disk = Disk::default();
    let writes = disk.writes.clone();
    let mut system = boot(disk);
    tap(&mut system, KeyCode::Enter, 0);
    for i in 0..10 {
        tap(&mut system, KeyCode::Char('a'), i * 1000);
    }
    assert_eq!(writes.get(), 0);
    assert_eq!(system.next_deadline(), Some(Timestamp::from_millis(11_000)));
    system.tick(Timestamp::from_millis(11_000));
    assert_eq!(writes.get(), 1);
    assert_eq!(system.next_deadline(), None);
}

#[test]
fn constant_changes_are_saved_twice_a_minute() {
    let disk = Disk::default();
    let writes = disk.writes.clone();
    let mut system = boot(disk);
    tap(&mut system, KeyCode::Enter, 0);
    (0..=60).for_each(|i| tap(&mut system, KeyCode::Char('a'), i * 1000));
    assert!((1..=2).contains(&writes.get()), "{}", writes.get());
}

#[test]
fn leaving_an_application_saves_at_once() {
    for leave in [KeyCode::Home, KeyCode::Escape] {
        let mut system = boot(Disk::default());
        tap(&mut system, KeyCode::Enter, 0);
        tap(&mut system, KeyCode::Char('z'), 0);
        tap(&mut system, leave, 1);
        assert_eq!(stored(system.into_storage()), Some(b'z'));
    }
}

#[test]
fn state_survives_a_shutdown_and_reboot() {
    let mut system = boot(Disk::default());
    tap(&mut system, KeyCode::Enter, 0);
    tap(&mut system, KeyCode::Char('z'), 0);
    system.shutdown();
    let disk = system.into_storage();

    // Saving again without a change shows that the value was restored.
    let writes = disk.writes.clone();
    let mut system = boot(disk);
    assert_eq!(system.notification(), None);
    tap(&mut system, KeyCode::Enter, 0);
    tap(&mut system, KeyCode::Up, 0);
    system.shutdown();
    assert_eq!(writes.get(), 2);
    assert_eq!(stored(system.into_storage()), Some(b'z'));
}

#[test]
fn damaged_state_is_set_aside_and_reported() {
    let mut disk = Disk::default();
    let damaged = vec![1, 2, 3];
    disk.documents.insert("app".into(), damaged.clone());
    let mut system = boot(disk);
    assert_eq!(system.notification(), Some("app: data could not be read"));
    tap(&mut system, KeyCode::Enter, 0);
    tap(&mut system, KeyCode::Char('n'), 0);
    system.shutdown();
    let disk = system.into_storage();
    assert_eq!(disk.documents["app.old"], damaged);
    assert_eq!(stored(disk), Some(b'n'));
}

#[test]
fn unreadable_storage_is_never_overwritten() {
    let mut disk = Disk::default();
    disk.documents.insert("app".into(), vec![9]);
    disk.fail_reads = true;
    let mut system = boot(disk);
    tap(&mut system, KeyCode::Enter, 0);
    tap(&mut system, KeyCode::Char('n'), 0);
    system.shutdown();
    assert_eq!(stored(system.into_storage()), Some(9));
}

#[test]
fn failed_writes_are_reported_once_and_retried() {
    let disk = Disk::default();
    let fail = disk.fail_writes.clone();
    fail.set(true);
    let mut system = boot(disk);
    tap(&mut system, KeyCode::Enter, 0);
    tap(&mut system, KeyCode::Char('z'), 0);
    system.tick(Timestamp::from_millis(2000));
    assert_eq!(system.notification(), Some("app: could not be saved"));
    system.tick(Timestamp::from_millis(10_000));
    assert_eq!(system.notification(), None);
    system.tick(Timestamp::from_millis(32_000));
    assert_eq!(system.notification(), None, "reported once");
    fail.set(false);
    system.tick(Timestamp::from_millis(62_000));
    assert_eq!(system.next_deadline(), None);
    assert_eq!(stored(system.into_storage()), Some(b'z'));
}

#[test]
fn shutdown_ends_even_if_nothing_can_be_saved() {
    let disk = Disk::default();
    disk.fail_writes.set(true);
    let mut system = boot(disk);
    tap(&mut system, KeyCode::Enter, 0);
    tap(&mut system, KeyCode::Char('z'), 0);
    system.shutdown();
}
