//! The interactive window.

use std::time::{Duration, Instant};

use astra_hal::{
    display::{HEIGHT, WIDTH},
    input::{KeyCode, KeyPhase, Modifiers},
};
use astra_ui::{
    Ui,
    embedded_graphics::{
        prelude::*,
        primitives::{PrimitiveStyle, Rectangle},
    },
    framebuffer::FrameBuffer,
    theme::Theme,
};
use minifb::{Key, KeyRepeat, Window, WindowOptions};
use simulator::{Machine, screenshot};

const HELP: &[(&str, &str)] = &[
    ("Arrows", "Navigate"),
    ("Enter", "Confirm"),
    ("Esc", "Back / close app"),
    ("Home", "Launcher, keep app"),
    ("Tab", "Move focus"),
    ("Backspace", "Delete character"),
    ("F1", "Toggle this help"),
];

pub fn run(machine: &mut Machine, scale: usize) -> Result<(), minifb::Error> {
    let (width, height) = (WIDTH * scale, HEIGHT * scale);
    let mut window = Window::new(
        "Astra OS simulator - F1 for help",
        width,
        height,
        WindowOptions::default(),
    )?;
    window.set_target_fps(60);

    let mut image = backlit(machine, scale, false);
    let mut help = false;
    let mut last = Instant::now();
    while window.is_open() {
        window.update_with_buffer(&image, width, height)?;

        // Whole milliseconds only, so that no time is lost to rounding.
        let elapsed = Duration::from_millis(last.elapsed().as_millis() as u64);
        last += elapsed;
        let mut redraw = machine.advance(elapsed);

        let modifiers = modifiers(&window);
        for key in window.get_keys_released() {
            if let Some(code) = key_code(key, modifiers.shift) {
                redraw |= machine.key(code, modifiers, KeyPhase::Released);
                // Shift may have changed while the key was held.
                if let Some(other) = key_code(key, !modifiers.shift).filter(|c| *c != code) {
                    redraw |= machine.key(other, modifiers, KeyPhase::Released);
                }
            }
        }
        for key in window.get_keys_pressed(KeyRepeat::No) {
            if key == Key::F1 {
                help = !help;
                redraw = true;
            } else if let Some(code) = key_code(key, modifiers.shift) {
                redraw |= machine.key(code, modifiers, KeyPhase::Pressed);
            }
        }

        if redraw {
            image = backlit(machine, scale, help);
        }
    }
    Ok(())
}

/// Renders the window: the screen dimmed by the simulated backlight, or at
/// full brightness while the help is open.
fn backlit(machine: &Machine, scale: usize, help: bool) -> Vec<u32> {
    if help {
        let theme = machine.runtime().settings().theme.theme();
        scaled(&with_help(machine.screen(), theme), scale, 100)
    } else {
        scaled(machine.screen(), scale, machine.brightness())
    }
}

/// Dims a colour channel. The lower half of the range is left out, because
/// monitors make dark colours unreadable long before a backlight does.
fn dim(channel: u8, percent: u8) -> u8 {
    let level = 50 + u16::from(percent.min(100)) / 2;
    (u16::from(channel) * level / 100) as u8
}

fn scaled(frame: &FrameBuffer, scale: usize, percent: u8) -> Vec<u32> {
    screenshot::to_rgb(frame, scale)
        .as_chunks()
        .0
        .iter()
        .map(|&[r, g, b]| {
            let [r, g, b] = [r, g, b].map(|c| dim(c, percent));
            u32::from_be_bytes([0, r, g, b])
        })
        .collect()
}

/// Draws the help on a copy, because it belongs to the simulator and not to
/// the simulated screen.
fn with_help(screen: &FrameBuffer, theme: &Theme) -> FrameBuffer {
    let mut frame = FrameBuffer::new();
    frame.write_rows(0, screen.pixels());
    let mut ui = Ui::new(&mut frame, theme);
    let (colors, fonts) = (theme.colors, theme.fonts);
    let panel = Rectangle::new(Point::new(24, 10), Size::new(192, 115));
    ui.fill(panel, colors.background);
    let Ok(()) = panel
        .into_styled(PrimitiveStyle::with_stroke(colors.accent, 1))
        .draw(&mut ui);
    let origin = panel.top_left + Point::new(8, 6);
    ui.text(origin, "Simulator keys", fonts.title, colors.accent);
    for (i, (key, effect)) in HELP.iter().enumerate() {
        let line = origin + Point::new(0, 18 + i as i32 * 12);
        ui.text(line, key, fonts.body, colors.text);
        ui.text(
            line + Point::new(62, 0),
            effect,
            fonts.body,
            colors.text_dim,
        );
    }
    frame
}

fn modifiers(window: &Window) -> Modifiers {
    let down = |keys: [Key; 2]| keys.iter().any(|k| window.is_key_down(*k));
    Modifiers {
        shift: down([Key::LeftShift, Key::RightShift]),
        ctrl: down([Key::LeftCtrl, Key::RightCtrl]),
        alt: down([Key::LeftAlt, Key::RightAlt]),
    }
}

/// Maps physical keys with the US layout, like the printed keys of the
/// Cardputer. The host keyboard layout is deliberately ignored.
fn key_code(key: Key, shift: bool) -> Option<KeyCode> {
    let special = match key {
        Key::Enter | Key::NumPadEnter => KeyCode::Enter,
        Key::Escape => KeyCode::Escape,
        Key::Backspace => KeyCode::Backspace,
        Key::Delete => KeyCode::Delete,
        Key::Tab => KeyCode::Tab,
        Key::Up => KeyCode::Up,
        Key::Down => KeyCode::Down,
        Key::Left => KeyCode::Left,
        Key::Right => KeyCode::Right,
        Key::Home => KeyCode::Home,
        Key::Menu => KeyCode::Menu,
        _ => return character(key, shift).map(KeyCode::Char),
    };
    Some(special)
}

#[rustfmt::skip]
fn character(key: Key, shift: bool) -> Option<char> {
    let (plain, shifted) = match key {
        Key::Key0 => ('0', ')'), Key::Key1 => ('1', '!'), Key::Key2 => ('2', '@'),
        Key::Key3 => ('3', '#'), Key::Key4 => ('4', '$'), Key::Key5 => ('5', '%'),
        Key::Key6 => ('6', '^'), Key::Key7 => ('7', '&'), Key::Key8 => ('8', '*'),
        Key::Key9 => ('9', '('),
        Key::A => ('a', 'A'), Key::B => ('b', 'B'), Key::C => ('c', 'C'), Key::D => ('d', 'D'),
        Key::E => ('e', 'E'), Key::F => ('f', 'F'), Key::G => ('g', 'G'), Key::H => ('h', 'H'),
        Key::I => ('i', 'I'), Key::J => ('j', 'J'), Key::K => ('k', 'K'), Key::L => ('l', 'L'),
        Key::M => ('m', 'M'), Key::N => ('n', 'N'), Key::O => ('o', 'O'), Key::P => ('p', 'P'),
        Key::Q => ('q', 'Q'), Key::R => ('r', 'R'), Key::S => ('s', 'S'), Key::T => ('t', 'T'),
        Key::U => ('u', 'U'), Key::V => ('v', 'V'), Key::W => ('w', 'W'), Key::X => ('x', 'X'),
        Key::Y => ('y', 'Y'), Key::Z => ('z', 'Z'),
        Key::Space => (' ', ' '), Key::Backquote => ('`', '~'), Key::Minus => ('-', '_'),
        Key::Equal => ('=', '+'), Key::LeftBracket => ('[', '{'), Key::RightBracket => (']', '}'),
        Key::Backslash => ('\\', '|'), Key::Semicolon => (';', ':'), Key::Apostrophe => ('\'', '"'),
        Key::Comma => (',', '<'), Key::Period => ('.', '>'), Key::Slash => ('/', '?'),
        Key::NumPad0 => ('0', '0'), Key::NumPad1 => ('1', '1'), Key::NumPad2 => ('2', '2'),
        Key::NumPad3 => ('3', '3'), Key::NumPad4 => ('4', '4'), Key::NumPad5 => ('5', '5'),
        Key::NumPad6 => ('6', '6'), Key::NumPad7 => ('7', '7'), Key::NumPad8 => ('8', '8'),
        Key::NumPad9 => ('9', '9'), Key::NumPadDot => ('.', '.'), Key::NumPadPlus => ('+', '+'),
        Key::NumPadMinus => ('-', '-'), Key::NumPadAsterisk => ('*', '*'),
        Key::NumPadSlash => ('/', '/'),
        _ => return None,
    };
    Some(if shift { shifted } else { plain })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dimming_keeps_the_screen_readable() {
        assert_eq!(dim(200, 100), 200);
        assert_eq!(dim(200, 10), 110);
        assert_eq!(dim(0, 50), 0);
    }

    #[test]
    fn shift_selects_the_second_legend() {
        assert_eq!(key_code(Key::Key8, false), Some(KeyCode::Char('8')));
        assert_eq!(key_code(Key::Key8, true), Some(KeyCode::Char('*')));
        assert_eq!(key_code(Key::Equal, true), Some(KeyCode::Char('+')));
        assert_eq!(key_code(Key::Enter, true), Some(KeyCode::Enter));
        assert_eq!(key_code(Key::F5, false), None);
    }
}
