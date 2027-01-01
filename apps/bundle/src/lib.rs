//! The applications compiled into Astra OS.
//!
//! The simulator and the firmware use this same set. To add an application,
//! add a field and extend `get` and `get_mut`.
#![cfg_attr(not(test), no_std)]

use app_calculator::Calculator;
use app_clock::Clock;
use app_launcher::Launcher;
use app_mesh::Mesh;
use app_notes::Notes;
use app_settings::SettingsApp;
use app_system_info::SystemInfo;
use astra_core::AppRegistry;
use astra_sdk::Application;

/// All applications. Their state is stored inline, without a heap.
#[derive(Debug, Default)]
pub struct Bundle {
    launcher: Launcher,
    calculator: Calculator,
    notes: Notes,
    clock: Clock,
    mesh: Mesh,
    system_info: SystemInfo,
    settings: SettingsApp,
    #[cfg(feature = "example")]
    example: app_example::Counters,
}

impl AppRegistry for Bundle {
    fn len(&self) -> usize {
        7 + usize::from(cfg!(feature = "example"))
    }

    fn get(&self, index: usize) -> Option<&dyn Application> {
        Some(match index {
            0 => &self.launcher,
            1 => &self.calculator,
            2 => &self.notes,
            3 => &self.clock,
            4 => &self.mesh,
            5 => &self.system_info,
            6 => &self.settings,
            #[cfg(feature = "example")]
            7 => &self.example,
            _ => return None,
        })
    }

    fn get_mut(&mut self, index: usize) -> Option<&mut dyn Application> {
        Some(match index {
            0 => &mut self.launcher,
            1 => &mut self.calculator,
            2 => &mut self.notes,
            3 => &mut self.clock,
            4 => &mut self.mesh,
            5 => &mut self.system_info,
            6 => &mut self.settings,
            #[cfg(feature = "example")]
            7 => &mut self.example,
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn len_matches_the_accessors() {
        let mut bundle = Bundle::default();
        for i in 0..bundle.len() {
            let id = bundle.get(i).unwrap().metadata().id;
            assert_eq!(bundle.get_mut(i).unwrap().metadata().id, id);
        }
        assert!(bundle.get(bundle.len()).is_none());
    }

    #[test]
    fn application_state_stays_small() {
        // All applications are resident, so this is permanent SRAM usage.
        // Most of it is the text of the notes.
        assert!(size_of::<Bundle>() <= 5 * 1024, "{}", size_of::<Bundle>());
    }
}
