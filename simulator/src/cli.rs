use astra_hal::system::{Battery, TimeOfDay};
use chrono::Timelike;
use simulator::{
    Config, HostStorage,
    script::{self, Step},
};

pub const USAGE: &str = "\
Astra OS simulator

Usage: cargo run -p simulator -- [OPTIONS]

Options:
  --script STEPS     Run without a window, using virtual time. STEPS are
                     separated by spaces:
                       up down left right enter esc home menu tab
                       backspace delete space
                                           press a key
                       type:TEXT           type text
                       wait:MS             advance virtual time
                       packet              receive a packet of an invented mesh
                       packet:HEX          receive this packet
                       shot:PATH           save a PNG screenshot
  --scale N          Integer pixel scale, 1 to 8 (default 4)
  --battery N        Simulated charge in percent (default 87), or `none`
  --charging         Simulate a connected charger
  --clock HH:MM      Simulated time at boot, or `none`
                     (default: host time in a window, 14:32 in a script)
  --radio none       Simulate a device without a radio
  --new              Simulate a device that was never set up for the mesh. Its
                     name is forgotten at the end
  --storage WHERE    Where saved state is kept: a directory, `memory` or
                     `none` (default: ./simulator-data in a window,
                     memory in a script)
  --help             Show this help
";

pub enum Command {
    Help,
    Run(Options),
}

pub struct Options {
    pub config: Config,
    pub storage: HostStorage,
    pub scale: usize,
    pub script: Option<Vec<Step>>,
}

pub fn parse(args: impl Iterator<Item = String>) -> Result<Command, String> {
    let mut args = args;
    let mut config = Config::default();
    let mut scale = 4;
    let mut script = None;
    let mut storage = None;
    let mut charging = false;
    let mut clock_given = false;

    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(format!("{arg} needs a value"));
        match arg.as_str() {
            "--help" | "-h" => return Ok(Command::Help),
            "--charging" => charging = true,
            "--script" => script = Some(script::parse(&value()?)?),
            "--scale" => {
                scale = parse_in(&value()?, 1, 8)
                    .ok_or("--scale must be 1 to 8")?
                    .into();
            }
            "--storage" => {
                storage = Some(match value()?.as_str() {
                    "none" => HostStorage::None,
                    "memory" => HostStorage::memory(),
                    directory => HostStorage::Files(directory.into()),
                });
            }
            "--battery" => {
                config.battery = optional(&value()?, |v| {
                    Some(Battery {
                        percent: parse_in(v, 0, 100)?,
                        charging: Some(false),
                    })
                })
                .ok_or("--battery must be 0 to 100 or `none`")?;
            }
            "--radio" => {
                if value()? != "none" {
                    return Err("--radio must be `none`".into());
                }
                config.radio = false;
            }
            "--new" => config.new = true,
            "--clock" => {
                clock_given = true;
                config.clock = optional(&value()?, |v| {
                    let (hour, minute) = v.split_once(':')?;
                    Some(TimeOfDay {
                        hour: parse_in(hour, 0, 23)?,
                        minute: parse_in(minute, 0, 59)?,
                    })
                })
                .ok_or("--clock must be HH:MM or `none`")?;
            }
            _ => return Err(format!("unknown option `{arg}`")),
        }
    }

    if charging {
        match &mut config.battery {
            Some(battery) => battery.charging = Some(true),
            None => return Err("--charging needs a battery".into()),
        }
    }
    config.traffic = script.is_none();
    if script.is_none() && !clock_given {
        let now = chrono::Local::now();
        config.clock = Some(TimeOfDay {
            hour: now.hour() as u8,
            minute: now.minute() as u8,
        });
    }
    let storage = storage.unwrap_or_else(|| {
        if script.is_some() {
            HostStorage::memory()
        } else {
            HostStorage::Files("simulator-data".into())
        }
    });
    Ok(Command::Run(Options {
        config,
        storage,
        scale,
        script,
    }))
}

/// Parses `none` as an absent value. The outer `None` is a parse error.
fn optional<T>(value: &str, parse: impl FnOnce(&str) -> Option<T>) -> Option<Option<T>> {
    if value == "none" {
        Some(None)
    } else {
        parse(value).map(Some)
    }
}

fn parse_in(value: &str, min: u8, max: u8) -> Option<u8> {
    value.parse().ok().filter(|n| (min..=max).contains(n))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(args: &str) -> Result<Options, String> {
        match parse(args.split_whitespace().map(str::to_owned))? {
            Command::Run(options) => Ok(options),
            Command::Help => Err("help".into()),
        }
    }

    #[test]
    fn hardware_can_be_configured() {
        let o = options("--battery 9 --charging --clock 07:05 --scale 2").unwrap();
        let battery = o.config.battery.unwrap();
        assert_eq!((battery.percent, battery.charging), (9, Some(true)));
        assert_eq!(o.config.clock.unwrap().hour, 7);
        assert_eq!(o.scale, 2);
        assert!(options("--battery none").unwrap().config.battery.is_none());
    }

    #[test]
    fn scripts_use_a_fixed_clock() {
        let o = options("--script enter").unwrap();
        assert_eq!(o.config.clock, Config::default().clock);
    }

    #[test]
    fn scripts_do_not_touch_saved_data_by_default() {
        let storage = |args| options(args).unwrap().storage;
        assert_eq!(storage("--script enter"), HostStorage::memory());
        assert_eq!(storage(""), HostStorage::Files("simulator-data".into()));
        assert_eq!(storage("--storage none"), HostStorage::None);
    }

    #[test]
    fn mistakes_are_reported() {
        for args in [
            "--scale 0",
            "--scale",
            "--battery 101",
            "--clock 24:00",
            "--clock 12",
            "--script typo",
            "--battery none --charging",
            "--radio 868",
            "--nope",
        ] {
            assert!(options(args).is_err(), "{args}");
        }
    }
}
