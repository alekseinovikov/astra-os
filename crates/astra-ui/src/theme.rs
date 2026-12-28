//! Colours and fonts.

use embedded_graphics::{
    mono_font::{MonoFont, iso_8859_1},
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

/// Fonts by role. All of them are fixed-width bitmaps.
#[derive(Clone, Copy, Debug)]
pub struct Fonts {
    /// Dense secondary text, 5x8.
    pub small: &'static MonoFont<'static>,
    /// Default text, 6x10.
    pub body: &'static MonoFont<'static>,
    /// Headings and list titles, 7x13 bold.
    pub title: &'static MonoFont<'static>,
    /// Prominent values, 10x20.
    pub large: &'static MonoFont<'static>,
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
    fonts: Fonts {
        small: &iso_8859_1::FONT_5X8,
        body: &iso_8859_1::FONT_6X10,
        title: &iso_8859_1::FONT_7X13_BOLD,
        large: &iso_8859_1::FONT_10X20,
    },
};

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
}
