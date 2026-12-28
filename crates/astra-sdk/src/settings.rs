use core::time::Duration;

use astra_ui::theme::ThemeId;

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brightness_stays_visible_and_in_range() {
        let mut value = Settings::default().brightness;
        (0..50).for_each(|_| value = value.darker());
        assert_eq!(value, Brightness::MIN);
        (0..50).for_each(|_| value = value.brighter());
        assert_eq!(value, Brightness::MAX);
    }
}
