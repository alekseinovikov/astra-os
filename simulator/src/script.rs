//! Scripted input for headless runs.
//!
//! A script is a list of steps separated by spaces, for example
//! `enter type:1/0 enter shot:error.png`.

use std::{io, path::PathBuf, time::Duration};

use astra_hal::input::KeyCode;

use astra_mesh::{MAX_FRAME, Signal};

use crate::{Machine, screenshot};

/// One scripted step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Press and release a key.
    Tap(KeyCode),
    /// Type text. Cannot contain spaces.
    Type(String),
    /// Advance virtual time.
    Wait(Duration),
    /// Receive the next packet of the invented network.
    NextPacket,
    /// Receive this packet.
    Packet(Vec<u8>),
    /// Save a screenshot.
    Shot(PathBuf),
}

/// Parses a script.
pub fn parse(script: &str) -> Result<Vec<Step>, String> {
    script.split_whitespace().map(parse_step).collect()
}

fn parse_step(word: &str) -> Result<Step, String> {
    let step = match word.split_once(':') {
        Some(("type", text)) => Step::Type(text.to_owned()),
        Some(("shot", path)) if !path.is_empty() => Step::Shot(path.into()),
        Some(("wait", ms)) => {
            let ms = ms
                .parse()
                .map_err(|_| format!("invalid milliseconds in `{word}`"))?;
            Step::Wait(Duration::from_millis(ms))
        }
        Some(("packet", hex)) => {
            Step::Packet(bytes(hex).ok_or(format!("invalid hex in `{word}`"))?)
        }
        None if word == "packet" => Step::NextPacket,
        _ => Step::Tap(match word {
            "up" => KeyCode::Up,
            "down" => KeyCode::Down,
            "left" => KeyCode::Left,
            "right" => KeyCode::Right,
            "enter" => KeyCode::Enter,
            "esc" => KeyCode::Escape,
            "home" => KeyCode::Home,
            "menu" => KeyCode::Menu,
            "tab" => KeyCode::Tab,
            "backspace" => KeyCode::Backspace,
            "delete" => KeyCode::Delete,
            "space" => KeyCode::Char(' '),
            _ => return Err(format!("unknown script step `{word}`")),
        }),
    };
    Ok(step)
}

fn bytes(hex: &str) -> Option<Vec<u8>> {
    let (pairs, rest) = hex.as_bytes().as_chunks::<2>();
    let digit = |c: u8| char::from(c).to_digit(16).map(|d| d as u8);
    let byte = |[high, low]: &[u8; 2]| Some(digit(*high)? << 4 | digit(*low)?);
    let bytes = pairs.iter().map(byte).collect::<Option<Vec<_>>>()?;
    (rest.is_empty() && (1..=MAX_FRAME).contains(&bytes.len())).then_some(bytes)
}

/// Runs a script. Screenshots are saved at the given scale.
pub fn run(machine: &mut Machine, steps: &[Step], scale: usize) -> io::Result<()> {
    for step in steps {
        match step {
            Step::Tap(code) => machine.tap(*code),
            Step::Type(text) => machine.type_text(text),
            Step::Wait(duration) => {
                machine.advance(*duration);
            }
            Step::NextPacket => {
                machine.receive_next();
            }
            Step::Packet(frame) => {
                // A radio would measure these.
                let signal = Signal {
                    rssi: -100,
                    snr_quarters: 0,
                };
                machine.receive(frame, signal);
            }
            Step::Shot(path) => {
                screenshot::save(machine.screen(), scale, path)?;
                println!("saved {}", path.display());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_every_kind_of_step() {
        assert_eq!(
            parse("down type:1+2:3 wait:50\n shot:a/b.png packet packet:0Dff").unwrap(),
            [
                Step::Tap(KeyCode::Down),
                Step::Type("1+2:3".into()),
                Step::Wait(Duration::from_millis(50)),
                Step::Shot("a/b.png".into()),
                Step::NextPacket,
                Step::Packet(vec![0x0D, 0xFF]),
            ]
        );
    }

    #[test]
    fn rejects_mistakes() {
        for script in [
            "dwon",
            "wait:soon",
            "shot:",
            "wait",
            "packet:0",
            "packet:xy",
            "packet:",
        ] {
            assert!(parse(script).is_err(), "{script}");
        }
    }
}
