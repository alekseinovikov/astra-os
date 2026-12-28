use core::convert::Infallible;

use embedded_graphics::{
    mono_font::{MonoFont, MonoTextStyle},
    pixelcolor::Rgb565,
    prelude::*,
    primitives::Rectangle,
    text::{Baseline, Text},
};

use crate::{framebuffer::FrameBuffer, icon::Icon, theme::Theme};

/// A clipped drawing surface.
///
/// Coordinates are absolute display coordinates; use [`Ui::area`] to lay out
/// content. Nothing can be drawn outside the area. `Ui` is also a
/// [`DrawTarget`], so any `embedded-graphics` drawable works with it.
pub struct Ui<'a> {
    frame: &'a mut FrameBuffer,
    theme: &'a Theme,
    area: Rectangle,
}

impl<'a> Ui<'a> {
    /// Creates a surface covering the whole frame.
    pub fn new(frame: &'a mut FrameBuffer, theme: &'a Theme) -> Self {
        let area = frame.bounding_box();
        Self { frame, theme, area }
    }

    /// Reborrows this surface, clipped further to `area`.
    pub fn clipped(&mut self, area: Rectangle) -> Ui<'_> {
        Ui {
            area: self.area.intersection(&area),
            frame: self.frame,
            theme: self.theme,
        }
    }

    /// The drawable area.
    pub fn area(&self) -> Rectangle {
        self.area
    }

    /// The active theme.
    pub fn theme(&self) -> &'a Theme {
        self.theme
    }

    /// Fills a rectangle.
    pub fn fill(&mut self, area: Rectangle, color: Rgb565) {
        let Ok(()) = self.fill_solid(&area, color);
    }

    /// Draws one line of text with its top-left corner at `position`.
    pub fn text(&mut self, position: Point, text: &str, font: &MonoFont<'_>, color: Rgb565) {
        let style = MonoTextStyle::new(font, color);
        let Ok(_) = Text::with_baseline(text, position, style, Baseline::Top).draw(self);
    }

    /// Draws one line of text whose top-right corner is at `position`.
    pub fn text_right(&mut self, position: Point, text: &str, font: &MonoFont<'_>, color: Rgb565) {
        let left = position.x - text_width(font, text) as i32;
        self.text(Point::new(left, position.y), text, font, color);
    }

    /// Draws one line of text centred horizontally on `position`.
    pub fn text_centered(
        &mut self,
        position: Point,
        text: &str,
        font: &MonoFont<'_>,
        color: Rgb565,
    ) {
        let left = position.x - text_width(font, text) as i32 / 2;
        self.text(Point::new(left, position.y), text, font, color);
    }

    /// Draws text no wider than `max_width`, ending in `..` when it is cut.
    pub fn text_ellipsis(
        &mut self,
        position: Point,
        text: &str,
        max_width: u32,
        font: &MonoFont<'_>,
        color: Rgb565,
    ) {
        if text_width(font, text) <= max_width {
            self.text(position, text, font, color);
            return;
        }
        let capacity = (max_width / advance(font)) as usize;
        let Some(kept) = capacity.checked_sub(2) else {
            return;
        };
        let end = text.char_indices().nth(kept).map_or(text.len(), |(i, _)| i);
        let head = &text[..end];
        self.text(position, head, font, color);
        let dots = position + Point::new(text_width(font, head) as i32, 0);
        self.text(dots, "..", font, color);
    }

    /// Draws a 16x16 icon.
    pub fn icon(&mut self, position: Point, icon: &Icon, color: Rgb565) {
        let pixels = icon.0.iter().enumerate().flat_map(|(y, row)| {
            (0..16)
                .filter(move |x| row & (0x8000 >> x) != 0)
                .map(move |x| Pixel(position + Point::new(x, y as i32), color))
        });
        let Ok(()) = self.draw_iter(pixels);
    }
}

fn advance(font: &MonoFont<'_>) -> u32 {
    font.character_size.width + font.character_spacing
}

/// Width of one line of text in pixels.
pub fn text_width(font: &MonoFont<'_>, text: &str) -> u32 {
    text.chars().count() as u32 * advance(font)
}

impl Dimensions for Ui<'_> {
    fn bounding_box(&self) -> Rectangle {
        self.area
    }
}

impl DrawTarget for Ui<'_> {
    type Color = Rgb565;
    type Error = Infallible;

    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Pixel<Self::Color>>,
    {
        let area = self.area;
        self.frame
            .draw_iter(pixels.into_iter().filter(|p| area.contains(p.0)))
    }

    fn fill_solid(&mut self, area: &Rectangle, color: Self::Color) -> Result<(), Self::Error> {
        self.frame.fill_solid(&area.intersection(&self.area), color)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ASTRA_DARK;
    use embedded_graphics::mono_font::iso_8859_5;

    fn lit(fb: &FrameBuffer) -> Vec<(usize, usize)> {
        (0..135)
            .flat_map(|y| (0..240).map(move |x| (x, y)))
            .filter(|(x, y)| fb.pixel(*x, *y) == Some(Rgb565::WHITE))
            .collect()
    }

    #[test]
    fn nothing_escapes_the_clip_area() {
        let mut fb = FrameBuffer::new();
        let mut ui = Ui::new(&mut fb, &ASTRA_DARK);
        let mut ui = ui.clipped(Rectangle::new(Point::new(20, 30), Size::new(12, 5)));
        ui.fill(
            Rectangle::new(Point::zero(), Size::new(240, 135)),
            Rgb565::WHITE,
        );
        ui.text(
            Point::new(0, 28),
            "clipped text",
            ASTRA_DARK.fonts.large,
            Rgb565::WHITE,
        );
        let lit = lit(&fb);
        assert_eq!(lit.len(), 60);
        assert!(
            lit.iter()
                .all(|(x, y)| (20..32).contains(x) && (30..35).contains(y))
        );
    }

    #[test]
    fn ellipsis_respects_the_width() {
        let mut fb = FrameBuffer::new();
        let mut ui = Ui::new(&mut fb, &ASTRA_DARK);
        let font = ASTRA_DARK.fonts.body;
        ui.text_ellipsis(Point::zero(), "WWWWWWWWWWWWWWWW", 60, font, Rgb565::WHITE);
        let right = lit(&fb).iter().map(|p| p.0).max().unwrap();
        assert!((48..60).contains(&right), "right edge at {right}");
    }

    #[test]
    fn cyrillic_fonts_render_distinct_glyphs() {
        let draw = |text| {
            let mut fb = FrameBuffer::new();
            let mut ui = Ui::new(&mut fb, &ASTRA_DARK);
            ui.text(Point::zero(), text, &iso_8859_5::FONT_6X10, Rgb565::WHITE);
            lit(&fb)
        };
        assert!(!draw("Ж").is_empty());
        assert_ne!(draw("Ж"), draw("Я"));
    }
}
