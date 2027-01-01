//! Colours and fonts.

use embedded_graphics::{
    mono_font::{MonoFont, iso_8859_1, iso_8859_5},
    pixelcolor::Rgb565,
};

/// The palette. Names describe the role of a colour, not its appearance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colors {
    /// Screen background.
    pub background: Rgb565,
    /// Bars, panels and the selected row.
    pub surface: Rgb565,
    /// Focus, selection and key names.
    pub accent: Rgb565,
    /// Secondary highlights, such as results.
    pub accent_alt: Rgb565,
    /// Primary text.
    pub text: Rgb565,
    /// Labels and hints.
    pub text_dim: Rgb565,
    /// Warnings.
    pub warning: Rgb565,
    /// Errors.
    pub error: Rgb565,
}

/// A fixed-width bitmap font for Western European and Cyrillic text.
#[derive(Clone, Copy, Debug)]
pub struct Font {
    pub(crate) latin: &'static MonoFont<'static>,
    /// Has the same size.
    pub(crate) cyrillic: &'static MonoFont<'static>,
}

/// Fonts by role. All of them are fixed-width bitmaps.
#[derive(Clone, Copy, Debug)]
pub struct Fonts {
    /// Dense secondary text, 5x8.
    pub small: &'static Font,
    /// Default text, 6x10.
    pub body: &'static Font,
    /// Headings and list titles, 7x13 bold.
    pub title: &'static Font,
    /// Prominent values, 10x20.
    pub large: &'static Font,
}

/// A complete visual theme.
#[derive(Clone, Copy, Debug)]
pub struct Theme {
    /// Palette.
    pub colors: Colors,
    /// Fonts.
    pub fonts: Fonts,
}

/// Converts a `0xRRGGBB` colour to RGB565, rounding to the nearest level.
pub const fn rgb(hex: u32) -> Rgb565 {
    const fn scale(channel: u32, max: u32) -> u8 {
        ((channel * max + 127) / 255) as u8
    }
    Rgb565::new(
        scale((hex >> 16) & 0xFF, 31),
        scale((hex >> 8) & 0xFF, 63),
        scale(hex & 0xFF, 31),
    )
}

const FONTS: Fonts = Fonts {
    small: &Font {
        latin: &iso_8859_1::FONT_5X8,
        cyrillic: &iso_8859_5::FONT_5X8,
    },
    body: &Font {
        latin: &iso_8859_1::FONT_6X10,
        cyrillic: &iso_8859_5::FONT_6X10,
    },
    title: &Font {
        latin: &iso_8859_1::FONT_7X13_BOLD,
        cyrillic: &iso_8859_5::FONT_7X13_BOLD,
    },
    large: &Font {
        latin: &iso_8859_1::FONT_10X20,
        cyrillic: &iso_8859_5::FONT_10X20,
    },
};

/// The default dark theme.
pub const ASTRA_DARK: Theme = Theme {
    colors: Colors {
        background: rgb(0x101418),
        surface: rgb(0x1B2229),
        accent: rgb(0x55D6BE),
        accent_alt: rgb(0x82AAFF),
        text: rgb(0xE6EDF3),
        text_dim: rgb(0x8B98A5),
        warning: rgb(0xF2B84B),
        error: rgb(0xF47067),
    },
    fonts: FONTS,
};

/// A light theme for bright surroundings.
pub const PAPER: Theme = Theme {
    colors: Colors {
        background: rgb(0xF4F1E8),
        surface: rgb(0xDDD8C8),
        accent: rgb(0x00655A),
        accent_alt: rgb(0x2447A8),
        text: rgb(0x1C1F22),
        text_dim: rgb(0x55595C),
        warning: rgb(0x7A4A00),
        error: rgb(0xA8201A),
    },
    fonts: FONTS,
};

/// A monochrome theme in the style of amber terminals.
pub const AMBER: Theme = Theme {
    colors: Colors {
        background: rgb(0x0C0800),
        surface: rgb(0x2A1C00),
        accent: rgb(0xFFB000),
        accent_alt: rgb(0xFFD060),
        text: rgb(0xFFC84A),
        text_dim: rgb(0xB88418),
        warning: rgb(0xFFE08A),
        error: rgb(0xFF7A50),
    },
    fonts: FONTS,
};

/// Selects one of the built-in themes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThemeId {
    /// [`ASTRA_DARK`].
    #[default]
    AstraDark,
    /// [`PAPER`].
    Paper,
    /// [`AMBER`].
    Amber,
}

impl ThemeId {
    /// All themes in display order.
    pub const ALL: [Self; 3] = [Self::AstraDark, Self::Paper, Self::Amber];

    /// Name shown to the user.
    pub const fn name(self) -> &'static str {
        match self {
            Self::AstraDark => "Astra Dark",
            Self::Paper => "Paper",
            Self::Amber => "Amber",
        }
    }

    /// The theme itself.
    pub const fn theme(self) -> &'static Theme {
        match self {
            Self::AstraDark => &ASTRA_DARK,
            Self::Paper => &PAPER,
            Self::Amber => &AMBER,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use embedded_graphics::prelude::*;

    #[test]
    fn colour_conversion_covers_the_full_range() {
        assert_eq!(rgb(0x000000), Rgb565::BLACK);
        assert_eq!(rgb(0xFFFFFF), Rgb565::WHITE);
        assert_eq!(rgb(0xFF0000), Rgb565::RED);
    }

    /// WCAG contrast ratio, calculated from the displayed RGB565 colours.
    fn contrast(a: Rgb565, b: Rgb565) -> f64 {
        let luminance = |c: Rgb565| {
            let linear = |v: u8, max: u8| {
                let v = f64::from(v) / f64::from(max);
                if v <= 0.04045 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * linear(c.r(), 31) + 0.7152 * linear(c.g(), 63) + 0.0722 * linear(c.b(), 31)
        };
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn every_theme_is_readable() {
        for id in ThemeId::ALL {
            let c = id.theme().colors;
            for back in [c.background, c.surface] {
                for front in [
                    c.text,
                    c.text_dim,
                    c.accent,
                    c.accent_alt,
                    c.warning,
                    c.error,
                ] {
                    let ratio = contrast(front, back);
                    assert!(
                        ratio >= 4.5,
                        "{}: {front:?} on {back:?}: {ratio:.2}",
                        id.name()
                    );
                }
            }
        }
    }
}
