use core::time::Duration;

use astra_ui::theme::ThemeId;

use crate::state::{StateError, StateReader, StateWriter};

/// Display brightness in steps of 10 percent. Never zero, so that the user
/// can always find the way back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Brightness(u8);

impl Brightness {
    /// The darkest setting.
    pub const MIN: Self = Self(10);
    /// The brightest setting.
    pub const MAX: Self = Self(100);
    const STEP: u8 = 10;

    /// Brightness in percent.
    pub const fn percent(self) -> u8 {
        self.0
    }

    /// One step brighter, up to [`Self::MAX`].
    #[must_use]
    pub fn brighter(self) -> Self {
        Self(self.0 + Self::STEP).min(Self::MAX)
    }

    /// One step darker, down to [`Self::MIN`].
    #[must_use]
    pub fn darker(self) -> Self {
        Self(self.0 - Self::STEP).max(Self::MIN)
    }
}

/// How fast a held key repeats.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RepeatSpeed {
    /// About 8 per second.
    Slow,
    /// About 17 per second.
    #[default]
    Normal,
    /// About 33 per second.
    Fast,
}

impl RepeatSpeed {
    /// All speeds, slowest first.
    pub const ALL: [Self; 3] = [Self::Slow, Self::Normal, Self::Fast];

    /// Name shown to the user.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Slow => "Slow",
            Self::Normal => "Normal",
            Self::Fast => "Fast",
        }
    }

    /// How long a key is held before it starts repeating.
    pub const fn delay(self) -> Duration {
        Duration::from_millis(match self {
            Self::Slow => 600,
            Self::Normal => 400,
            Self::Fast => 250,
        })
    }

    /// Time between two repeats.
    pub const fn interval(self) -> Duration {
        Duration::from_millis(match self {
            Self::Slow => 120,
            Self::Normal => 60,
            Self::Fast => 30,
        })
    }
}

/// Settings of the whole system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    /// Colours and fonts.
    pub theme: ThemeId,
    /// Display backlight.
    pub brightness: Brightness,
    /// Whether held keys repeat.
    pub key_repeat: bool,
    /// Repeat speed, kept while repeating is off.
    pub repeat_speed: RepeatSpeed,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: ThemeId::default(),
            brightness: Brightness(80),
            key_repeat: true,
            repeat_speed: RepeatSpeed::default(),
        }
    }
}

// The numbers below are stored. Never reuse one for another meaning.
const THEMES: [(u8, ThemeId); 3] = [
    (0, ThemeId::AstraDark),
    (1, ThemeId::Paper),
    (2, ThemeId::Amber),
];
const SPEEDS: [(u8, RepeatSpeed); 3] = [
    (0, RepeatSpeed::Slow),
    (1, RepeatSpeed::Normal),
    (2, RepeatSpeed::Fast),
];

fn code<T: PartialEq>(table: &[(u8, T)], value: &T) -> Result<u8, StateError> {
    let entry = table.iter().find(|(_, v)| v == value);
    entry.map(|(code, _)| *code).ok_or(StateError)
}

fn value<T: Copy>(table: &[(u8, T)], code: u8) -> Result<T, StateError> {
    let entry = table.iter().find(|(c, _)| *c == code);
    entry.map(|(_, value)| *value).ok_or(StateError)
}

impl Settings {
    /// Version of the format written by [`save`](Self::save).
    pub const VERSION: u8 = 3;

    /// Writes the settings for storage.
    pub fn save(&self, out: &mut StateWriter<'_>) -> Result<(), StateError> {
        out.u8(code(&THEMES, &self.theme)?)?;
        out.u8(self.brightness.0)?;
        out.u8(self.key_repeat.into())?;
        out.u8(code(&SPEEDS, &self.repeat_speed)?)
    }

    /// Reads stored settings. In version 2 another byte follows, which has no meaning
    /// any more. In version 1 nothing follows.
    pub fn load(version: u8, data: &mut StateReader<'_>) -> Result<Self, StateError> {
        if !(1..=Self::VERSION).contains(&version) {
            return Err(StateError);
        }
        let theme = value(&THEMES, data.u8()?)?;
        let brightness = Brightness(data.u8()?);
        let in_range = (Brightness::MIN..=Brightness::MAX).contains(&brightness);
        if !in_range || !brightness.0.is_multiple_of(Brightness::STEP) {
            return Err(StateError);
        }
        let settings = Self {
            theme,
            brightness,
            key_repeat: data.u8()? != 0,
            repeat_speed: value(&SPEEDS, data.u8()?)?,
        };
        if version == 2 {
            data.u8()?;
        }
        Ok(settings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_setting_survives_a_round_trip() {
        for theme in ThemeId::ALL {
            for repeat_speed in RepeatSpeed::ALL {
                let settings = Settings {
                    theme,
                    brightness: Brightness::MIN,
                    key_repeat: false,
                    repeat_speed,
                };
                let mut buffer = [0; 4];
                settings.save(&mut StateWriter::new(&mut buffer)).unwrap();
                let loaded = Settings::load(3, &mut StateReader::new(&buffer));
                assert_eq!(loaded, Ok(settings));
            }
        }
    }

    #[test]
    fn invalid_settings_are_rejected() {
        let load = |version, data: &[u8]| Settings::load(version, &mut StateReader::new(data));
        assert!(load(1, &[0, 80, 1, 1]).is_ok());
        assert!(load(2, &[0, 80, 1, 1, 1]).is_ok());
        for data in [
            [9, 80, 1, 1],
            [0, 0, 1, 1],
            [0, 85, 1, 1],
            [0, 110, 1, 1],
            [0, 80, 1, 9],
        ] {
            assert_eq!(load(1, &data), Err(StateError), "{data:?}");
        }
        assert_eq!(load(1, &[0, 80, 1]), Err(StateError));
        assert_eq!(load(2, &[0, 80, 1, 1]), Err(StateError));
        assert_eq!(load(4, &[0, 80, 1, 1]), Err(StateError));
    }

    #[test]
    fn brightness_stays_visible_and_in_range() {
        let mut value = Settings::default().brightness;
        (0..50).for_each(|_| value = value.darker());
        assert_eq!(value, Brightness::MIN);
        (0..50).for_each(|_| value = value.brighter());
        assert_eq!(value, Brightness::MAX);
    }
}
