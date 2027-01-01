//! Reusable widgets. Each one is a plain function or a small piece of state.

use astra_hal::display::HEIGHT;
use astra_hal::system::{Battery, TimeOfDay};
use embedded_graphics::{
    pixelcolor::Rgb565,
    prelude::*,
    primitives::{PrimitiveStyle, Rectangle},
};

use crate::{
    Action, Ui,
    text::{TextBuffer, wrap},
    ui::text_width,
};

/// Height of the status bar.
pub const STATUS_BAR_HEIGHT: u32 = 13;
/// Height of the action bar.
pub const ACTION_BAR_HEIGHT: u32 = 13;
/// Height left for the content of an application.
pub const CONTENT_HEIGHT: u32 = HEIGHT as u32 - STATUS_BAR_HEIGHT - ACTION_BAR_HEIGHT;

/// A key hint shown in the action bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActionHint {
    /// Key name, for example `ENTER`.
    pub key: &'static str,
    /// What the key does.
    pub label: &'static str,
}

impl ActionHint {
    /// Creates a hint.
    pub const fn new(key: &'static str, label: &'static str) -> Self {
        Self { key, label }
    }
}

/// Splits the screen into status bar, content and action bar.
pub fn screen_layout(screen: Rectangle) -> [Rectangle; 3] {
    let Size { width, height } = screen.size;
    let content = height.saturating_sub(STATUS_BAR_HEIGHT + ACTION_BAR_HEIGHT);
    let band = |y: u32, h: u32| {
        Rectangle::new(
            screen.top_left + Point::new(0, y as i32),
            Size::new(width, h),
        )
    };
    [
        band(0, STATUS_BAR_HEIGHT),
        band(STATUS_BAR_HEIGHT, content),
        band(STATUS_BAR_HEIGHT + content, ACTION_BAR_HEIGHT),
    ]
}

/// Draws the title, battery and clock. Unknown values are left out.
pub fn status_bar(
    ui: &mut Ui<'_>,
    title: &str,
    battery: Option<Battery>,
    clock: Option<TimeOfDay>,
) {
    let (area, colors, font) = (ui.area(), ui.theme().colors, ui.theme().fonts.body);
    ui.fill(area, colors.surface);
    // Keeps the bar apart from content that has the same colour.
    let edge = area.top_left + Point::new(0, area.size.height as i32 - 1);
    ui.fill(
        Rectangle::new(edge, Size::new(area.size.width, 1)),
        colors.background,
    );
    let y = area.top_left.y + 1;
    let mut right = area.top_left.x + area.size.width as i32 - 5;

    if let Some(TimeOfDay { hour, minute }) = clock {
        let digit = |d: u8| b'0' + d % 10;
        let digits = [
            digit(hour / 10),
            digit(hour),
            b':',
            digit(minute / 10),
            digit(minute),
        ];
        ui.text_right(Point::new(right, y), ascii(&digits), font, colors.text);
        right -= 30 + 8;
    }
    if let Some(battery) = battery {
        let percent = battery.percent.min(100);
        let color = match percent {
            _ if battery.charging == Some(true) => colors.accent,
            0..=10 => colors.error,
            11..=20 => colors.warning,
            _ => colors.text,
        };
        battery_glyph(ui, Point::new(right - 15, y + 1), percent, color);
        right -= 15 + 4;
        let digits = [percent / 100, percent / 10 % 10, percent % 10].map(|d| b'0' + d);
        let skip = if percent >= 100 {
            0
        } else if percent >= 10 {
            1
        } else {
            2
        };
        ui.text_right(
            Point::new(right - 6, y),
            ascii(&digits[skip..]),
            font,
            color,
        );
        ui.text_right(Point::new(right, y), "%", font, color);
        right -= 24 + 8;
    }

    let left = area.top_left.x + 6;
    let width = (right - left).max(0) as u32;
    ui.text_ellipsis(Point::new(left, y), title, width, font, colors.accent);
}

fn ascii(bytes: &[u8]) -> &str {
    core::str::from_utf8(bytes).unwrap_or("?")
}

fn battery_glyph(ui: &mut Ui<'_>, origin: Point, percent: u8, color: Rgb565) {
    let body = Rectangle::new(origin, Size::new(14, 8));
    let Ok(()) = body
        .into_styled(PrimitiveStyle::with_stroke(color, 1))
        .draw(ui);
    ui.fill(
        Rectangle::new(origin + Point::new(14, 2), Size::new(1, 4)),
        color,
    );
    let level = (u32::from(percent) * 10).div_ceil(100);
    ui.fill(
        Rectangle::new(origin + Point::new(2, 2), Size::new(level, 4)),
        color,
    );
}

/// Draws key hints from left to right. Hints that do not fit are left out.
pub fn action_bar(ui: &mut Ui<'_>, hints: &[ActionHint]) {
    let (area, colors, font) = (ui.area(), ui.theme().colors, ui.theme().fonts.small);
    ui.fill(area, colors.surface);
    let edge = Size::new(area.size.width, 1);
    ui.fill(Rectangle::new(area.top_left, edge), colors.background);
    let right = area.top_left.x + area.size.width as i32;
    let mut at = area.top_left + Point::new(6, 3);
    for hint in hints {
        let key = text_width(font, hint.key) as i32;
        let label = text_width(font, hint.label) as i32;
        if at.x + key + 4 + label > right {
            break;
        }
        ui.text(at, hint.key, font, colors.accent);
        at.x += key + 4;
        ui.text(at, hint.label, font, colors.text_dim);
        at.x += label + 12;
    }
}

/// Draws a transient message over the bottom of the current area.
pub fn toast(ui: &mut Ui<'_>, message: &str) {
    let (area, colors, font) = (ui.area(), ui.theme().colors, ui.theme().fonts.body);
    let max = area.size.width.saturating_sub(16);
    let width = (text_width(font, message) + 12).min(max);
    let height = 18;
    let x = area.top_left.x + (area.size.width - width) as i32 / 2;
    let y = area.top_left.y + area.size.height as i32 - height as i32 - 4;
    let panel = Rectangle::new(Point::new(x, y), Size::new(width, height));
    ui.fill(panel, colors.surface);
    let Ok(()) = panel
        .into_styled(PrimitiveStyle::with_stroke(colors.warning, 1))
        .draw(ui);
    ui.text_ellipsis(
        Point::new(x + 6, y + 4),
        message,
        width.saturating_sub(12),
        font,
        colors.text,
    );
}

/// Width of [`toggle`].
pub const TOGGLE_WIDTH: u32 = 24;

/// Draws a switch, 24x12, with its top-right corner at `position`.
pub fn toggle(ui: &mut Ui<'_>, position: Point, on: bool) {
    let colors = ui.theme().colors;
    let origin = position - Point::new(TOGGLE_WIDTH as i32, 0);
    let color = if on { colors.accent } else { colors.text_dim };
    let body = Rectangle::new(origin, Size::new(TOGGLE_WIDTH, 12));
    // The filled half makes the state visible without relying on colour.
    let Ok(()) = body
        .into_styled(PrimitiveStyle::with_stroke(color, 1))
        .draw(ui);
    let knob = if on { 13 } else { 2 };
    ui.fill(
        Rectangle::new(origin + Point::new(knob, 2), Size::new(9, 8)),
        color,
    );
}

/// Draws `< value >` with its top-right corner at `position`. An arrow is
/// shown only when there is another value in that direction.
pub fn selector(ui: &mut Ui<'_>, position: Point, value: &str, previous: bool, next: bool) {
    let (colors, font) = (ui.theme().colors, ui.theme().fonts.body);
    if next {
        ui.text_right(position, ">", font, colors.accent);
    }
    let right = position - Point::new(10, 0);
    ui.text_right(right, value, font, colors.text);
    if previous {
        let left = right - Point::new(text_width(font, value) as i32 + 4, 0);
        ui.text_right(left, "<", font, colors.accent);
    }
}

/// Draws a horizontal bar filled to `percent`.
pub fn progress_bar(ui: &mut Ui<'_>, area: Rectangle, percent: u8) {
    let colors = ui.theme().colors;
    let Ok(()) = area
        .into_styled(PrimitiveStyle::with_stroke(colors.text_dim, 1))
        .draw(ui);
    let inner = area.size.saturating_sub(Size::new(4, 4));
    let width = inner.width * u32::from(percent.min(100)) / 100;
    ui.fill(
        Rectangle::new(
            area.top_left + Point::new(2, 2),
            Size::new(width, inner.height),
        ),
        colors.accent,
    );
}

/// Height of [`big_digits`].
pub const BIG_DIGIT_HEIGHT: u32 = 36;
const BIG_DIGIT_WIDTH: i32 = 20;
const BIG_DIGIT_GAP: i32 = 5;
const SEGMENT: i32 = 4;

/// Horizontal space for one character of [`big_digits`], without the gap.
fn big_digit_width(c: char) -> i32 {
    if matches!(c, ':' | '.') {
        SEGMENT
    } else {
        BIG_DIGIT_WIDTH
    }
}

/// Width of [`big_digits`] in pixels.
pub fn big_digits_width(text: &str) -> u32 {
    let width: i32 = text
        .chars()
        .map(|c| big_digit_width(c) + BIG_DIGIT_GAP)
        .sum();
    (width - BIG_DIGIT_GAP).max(0) as u32
}

/// Draws large seven-segment digits. Knows `0` to `9`, `:`, `.` and `-`, and
/// leaves a gap for everything else.
pub fn big_digits(ui: &mut Ui<'_>, position: Point, text: &str, color: Rgb565) {
    const HEIGHT: i32 = BIG_DIGIT_HEIGHT as i32;
    const MIDDLE: i32 = (HEIGHT - SEGMENT) / 2;
    const RIGHT: i32 = BIG_DIGIT_WIDTH - SEGMENT;
    const HALF: i32 = HEIGHT - MIDDLE;
    // Offset and size of: top, upper right, lower right, bottom, lower left,
    // upper left, middle.
    const SEGMENTS: [(i32, i32, i32, i32); 7] = [
        (0, 0, BIG_DIGIT_WIDTH, SEGMENT),
        (RIGHT, 0, SEGMENT, HALF),
        (RIGHT, MIDDLE, SEGMENT, HALF),
        (0, HEIGHT - SEGMENT, BIG_DIGIT_WIDTH, SEGMENT),
        (0, MIDDLE, SEGMENT, HALF),
        (0, 0, SEGMENT, HALF),
        (0, MIDDLE, BIG_DIGIT_WIDTH, SEGMENT),
    ];
    // Bit n switches on segment n.
    const DIGITS: [u8; 10] = [0x3F, 0x06, 0x5B, 0x4F, 0x66, 0x6D, 0x7D, 0x07, 0x7F, 0x6F];

    let mut origin = position;
    let mut fill = |origin: Point, (x, y, width, height): (i32, i32, i32, i32)| {
        let size = Size::new(width as u32, height as u32);
        ui.fill(Rectangle::new(origin + Point::new(x, y), size), color);
    };
    for c in text.chars() {
        match c {
            ':' => {
                fill(origin, (0, 10, SEGMENT, SEGMENT));
                fill(origin, (0, HEIGHT - 10 - SEGMENT, SEGMENT, SEGMENT));
            }
            '.' => fill(origin, (0, HEIGHT - SEGMENT, SEGMENT, SEGMENT)),
            '-' => fill(origin, SEGMENTS[6]),
            _ => {
                let bits = c.to_digit(10).map_or(0, |d| DIGITS[d as usize]);
                for (i, segment) in SEGMENTS.into_iter().enumerate() {
                    if bits & (1 << i) != 0 {
                        fill(origin, segment);
                    }
                }
            }
        }
        origin.x += big_digit_width(c) + BIG_DIGIT_GAP;
    }
}

/// Line height of [`text_area`].
pub const TEXT_LINE_HEIGHT: u32 = 11;
/// Space around the text in [`text_area`].
const TEXT_MARGIN: u32 = 6;

/// How many characters fit into one line of a [`text_area`] this wide.
pub const fn text_columns(width: u32) -> usize {
    // The body font is 6 pixels wide in every theme.
    (width.saturating_sub(2 * TEXT_MARGIN) / 6) as usize
}

/// Draws a cursor in front of the character at `position`.
fn text_cursor(ui: &mut Ui<'_>, position: Point) {
    let color = ui.theme().colors.accent;
    ui.fill(Rectangle::new(position, Size::new(2, 10)), color);
}

/// Draws one line of editable text that is known to fit. `cursor` is a column,
/// or `None` while the text is not being edited.
pub fn text_field(ui: &mut Ui<'_>, position: Point, text: &str, cursor: Option<usize>) {
    let (color, font) = (ui.theme().colors.text, ui.theme().fonts.body);
    ui.text(position, text, font, color);
    if let Some(column) = cursor {
        let advance = text_width(font, " ") as i32;
        text_cursor(ui, position + Point::new(column as i32 * advance - 1, 0));
    }
}

/// Draws word-wrapped, editable text starting at wrapped line `scroll`.
/// Use [`scroll_to`] to keep the cursor visible.
pub fn text_area<const N: usize>(ui: &mut Ui<'_>, buffer: &TextBuffer<N>, scroll: usize) {
    let (area, color, font) = (ui.area(), ui.theme().colors.text, ui.theme().fonts.body);
    let columns = text_columns(area.size.width);
    let rows = visible_rows(area.size.height, TEXT_LINE_HEIGHT);
    let origin = area.top_left + Point::new(TEXT_MARGIN as i32, 2);
    let text = buffer.text();
    for (row, line) in wrap(text, columns).skip(scroll).take(rows).enumerate() {
        let position = origin + Point::new(0, row as i32 * TEXT_LINE_HEIGHT as i32);
        ui.text(position, &text[line.start..line.end], font, color);
    }
    let (row, column) = buffer.position(columns);
    if (scroll..scroll + rows).contains(&row) {
        let x = column as i32 * text_width(font, " ") as i32 - 1;
        let y = (row - scroll) as i32 * TEXT_LINE_HEIGHT as i32;
        text_cursor(ui, origin + Point::new(x, y));
    }
}

/// The scroll position closest to `scroll` that shows `row`.
pub fn scroll_to(row: usize, scroll: usize, visible: usize) -> usize {
    scroll.clamp((row + 1).saturating_sub(visible.max(1)), row)
}

/// Draws a question with two answers over the current area.
pub fn dialog(ui: &mut Ui<'_>, title: &str, message: &str, answers: [&str; 2], selected: usize) {
    let (area, colors, fonts) = (ui.area(), ui.theme().colors, ui.theme().fonts);
    let size = Size::new(200, 70);
    let panel = Rectangle::with_center(area.center(), size);
    ui.fill(panel, colors.background);
    let Ok(()) = panel
        .into_styled(PrimitiveStyle::with_stroke(colors.accent, 1))
        .draw(ui);
    let origin = panel.top_left + Point::new(10, 7);
    ui.text(origin, title, fonts.title, colors.text);
    ui.text_ellipsis(
        origin + Point::new(0, 17),
        message,
        size.width - 20,
        fonts.body,
        colors.text_dim,
    );
    for (index, answer) in answers.into_iter().enumerate() {
        let button = Rectangle::new(
            origin + Point::new(index as i32 * 92, 36),
            Size::new(88, 18),
        );
        let color = if index == selected {
            ui.fill(button, colors.accent);
            colors.background
        } else {
            let Ok(()) = button
                .into_styled(PrimitiveStyle::with_stroke(colors.text_dim, 1))
                .draw(ui);
            colors.text
        };
        let indent = (88 - text_width(fonts.body, answer) as i32) / 2;
        ui.text(
            button.top_left + Point::new(indent, 4),
            answer,
            fonts.body,
            color,
        );
    }
}

/// Selection and scroll position of a list with fixed-height rows.
///
/// The selection stops at both ends instead of wrapping around.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ListState {
    selected: usize,
    offset: usize,
}

impl ListState {
    /// Index of the selected item.
    pub fn selected(&self) -> usize {
        self.selected
    }

    /// Index of the first visible item.
    pub fn offset(&self) -> usize {
        self.offset
    }

    /// Selects an item and scrolls it into view.
    ///
    /// `len` is the number of items and `visible` how many rows fit.
    pub fn select(&mut self, index: usize, len: usize, visible: usize) {
        let visible = visible.max(1);
        self.selected = index.min(len.saturating_sub(1));
        if self.selected < self.offset {
            self.offset = self.selected;
        } else if self.selected >= self.offset + visible {
            self.offset = self.selected + 1 - visible;
        }
        self.offset = self.offset.min(len.saturating_sub(visible));
    }

    /// Moves to the next item.
    pub fn next(&mut self, len: usize, visible: usize) {
        self.select(self.selected.saturating_add(1), len, visible);
    }

    /// Moves to the previous item.
    pub fn previous(&mut self, len: usize, visible: usize) {
        self.select(self.selected.saturating_sub(1), len, visible);
    }

    /// Moves the selection if the action asks for it, and returns whether it
    /// did. Arrows and Tab work the same in every list this way.
    pub fn navigate(&mut self, action: Action, len: usize, visible: usize) -> bool {
        match action {
            Action::Up | Action::FocusPrevious => self.previous(len, visible),
            Action::Down | Action::FocusNext => self.next(len, visible),
            _ => return false,
        }
        true
    }
}

/// How many rows of `row_height` fit into an area of the given height.
pub const fn visible_rows(height: u32, row_height: u32) -> usize {
    (height / row_height) as usize
}

/// Draws the visible rows of a list, calling `row(ui, area, index, selected)`
/// for each one after painting its background, plus a scrollbar when needed.
pub fn list(
    ui: &mut Ui<'_>,
    state: &ListState,
    len: usize,
    row_height: u32,
    mut row: impl FnMut(&mut Ui<'_>, Rectangle, usize, bool),
) {
    let (area, colors) = (ui.area(), ui.theme().colors);
    let visible = visible_rows(area.size.height, row_height);
    for (slot, index) in (state.offset..len).take(visible).enumerate() {
        let origin = area.top_left + Point::new(0, slot as i32 * row_height as i32);
        let bounds = Rectangle::new(origin, Size::new(area.size.width, row_height));
        let selected = index == state.selected;
        if selected {
            ui.fill(bounds, colors.surface);
            ui.fill(
                Rectangle::new(origin, Size::new(2, row_height)),
                colors.accent,
            );
        }
        row(&mut ui.clipped(bounds), bounds, index, selected);
    }

    scrollbar(ui, state.offset, visible, len);
}

/// Draws a scrollbar at the right edge if not everything is visible. `first` is the
/// first visible one of `len` rows.
pub fn scrollbar(ui: &mut Ui<'_>, first: usize, visible: usize, len: usize) {
    let (area, colors) = (ui.area(), ui.theme().colors);
    if len <= visible || visible == 0 {
        return;
    }
    let height = area.size.height;
    let thumb = (height * visible as u32 / len as u32).max(6);
    let travel = height - thumb;
    let y = travel * first as u32 / (len - visible) as u32;
    let x = area.top_left.x + area.size.width as i32 - 2;
    let corner = Point::new(x, area.top_left.y + y as i32);
    ui.fill(Rectangle::new(corner, Size::new(2, thumb)), colors.text_dim);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{framebuffer::FrameBuffer, theme::ASTRA_DARK};

    #[test]
    fn layout_covers_the_screen_without_gaps() {
        let screen = Rectangle::new(Point::zero(), Size::new(240, 135));
        let [status, content, action] = screen_layout(screen);
        assert_eq!(content.top_left.y as u32, status.size.height);
        assert_eq!(
            action.top_left.y as u32,
            status.size.height + content.size.height
        );
        assert_eq!(content.size.height, CONTENT_HEIGHT);
        assert_eq!(action.top_left.y as u32 + action.size.height, 135);
    }

    #[test]
    fn lists_react_to_arrows_and_tab_only() {
        let mut list = ListState::default();
        assert!(list.navigate(Action::Down, 3, 2));
        assert!(list.navigate(Action::FocusNext, 3, 2));
        assert_eq!(list.selected(), 2);
        assert!(list.navigate(Action::Up, 3, 2));
        assert!(list.navigate(Action::FocusPrevious, 3, 2));
        assert_eq!(list.selected(), 0);
        assert!(!list.navigate(Action::Confirm, 3, 2));
    }

    #[test]
    fn selection_stops_at_both_ends() {
        let mut list = ListState::default();
        list.previous(3, 2);
        assert_eq!((list.selected(), list.offset()), (0, 0));
        for _ in 0..10 {
            list.next(3, 2);
        }
        assert_eq!((list.selected(), list.offset()), (2, 1));
    }

    #[test]
    fn selection_is_always_visible() {
        let mut list = ListState::default();
        for index in [0, 7, 3, 9, 0, 5] {
            list.select(index, 10, 4);
            assert!((list.offset()..list.offset() + 4).contains(&list.selected()));
        }
    }

    #[test]
    fn empty_and_shrinking_lists_are_safe() {
        let mut list = ListState::default();
        list.next(0, 4);
        assert_eq!((list.selected(), list.offset()), (0, 0));
        list.select(9, 10, 4);
        list.select(9, 2, 4);
        assert_eq!((list.selected(), list.offset()), (1, 0));
    }

    #[test]
    fn list_draws_only_visible_rows() {
        let mut fb = FrameBuffer::new();
        let mut ui = Ui::new(&mut fb, &ASTRA_DARK);
        let mut ui = ui.clipped(Rectangle::new(Point::new(0, 13), Size::new(240, 109)));
        let mut state = ListState::default();
        state.select(6, 10, 4);
        let mut drawn = Vec::new();
        list(&mut ui, &state, 10, 26, |_, _, index, selected| {
            drawn.push((index, selected));
        });
        assert_eq!(drawn, [(3, false), (4, false), (5, false), (6, true)]);
    }

    #[test]
    fn scrolling_moves_only_as_far_as_needed() {
        assert_eq!(scroll_to(3, 0, 5), 0);
        assert_eq!(scroll_to(5, 0, 5), 1);
        assert_eq!(scroll_to(2, 4, 5), 2);
        assert_eq!(scroll_to(6, 4, 5), 4);
        assert_eq!(scroll_to(3, 0, 0), 3);
    }

    #[test]
    fn progress_bar_fills_proportionally() {
        let filled = |percent| {
            let mut fb = FrameBuffer::new();
            let mut ui = Ui::new(&mut fb, &ASTRA_DARK);
            progress_bar(
                &mut ui,
                Rectangle::new(Point::new(10, 10), Size::new(104, 8)),
                percent,
            );
            let accent = ASTRA_DARK.colors.accent;
            fb.pixels().iter().filter(|p| **p == accent).count()
        };
        assert_eq!([0, 50, 100, 255].map(filled), [0, 200, 400, 400]);
    }

    #[test]
    fn status_bar_handles_missing_and_extreme_values() {
        let mut fb = FrameBuffer::new();
        let mut ui = Ui::new(&mut fb, &ASTRA_DARK);
        for percent in [0, 9, 10, 99, 100, 255] {
            let battery = Battery {
                percent,
                charging: Some(false),
            };
            status_bar(
                &mut ui,
                "A very long title that cannot possibly fit",
                Some(battery),
                None,
            );
        }
        status_bar(&mut ui, "", None, None);
    }
}
