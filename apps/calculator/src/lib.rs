//! A calculator with operator precedence, parentheses and history.
#![cfg_attr(not(test), no_std)]

mod eval;
mod format;

use astra_sdk::{
    Action, AppContext, AppError, AppId, AppMetadata, Application, Event, EventResult, Icon,
    SystemView, Ui,
    embedded_graphics::{prelude::*, primitives::Rectangle},
    heapless::{Deque, String},
    text::TextBuffer,
    text_width,
    widgets::{self, ActionHint},
};
use eval::{ANSWER, EvalError, evaluate};
use format::format_number;

/// Longest expression in characters. Chosen so that it always fits on screen.
const MAX_INPUT: usize = 32;
const HISTORY: usize = 3;

type Input = TextBuffer<MAX_INPUT>;

static ICON: Icon = Icon([
    0x3FFC, 0x7FFE, 0x6006, 0x6006, 0x6006, 0x7FFE, 0x7FFE, 0x6DB6, 0x6DB6, 0x7FFE, 0x6DB6, 0x6DB6,
    0x7FFE, 0x6DB6, 0x6DB6, 0x3FFC,
]);

#[derive(Debug, PartialEq)]
struct Entry {
    expression: String<MAX_INPUT>,
    value: f64,
}

/// The calculator application.
#[derive(Debug, Default)]
pub struct Calculator {
    input: Input,
    /// Result or error of the last confirmed expression.
    outcome: Option<Result<f64, EvalError>>,
    answer: f64,
    history: Deque<Entry, HISTORY>,
}

impl Calculator {
    fn insert(&mut self, c: char) {
        let c = match c {
            '0'..='9' | '.' | '+' | '-' | '*' | '/' | '(' | ')' => c,
            ',' => '.',
            'x' | 'X' => '*',
            _ => return,
        };
        // After a result, an operator continues with it and anything else
        // starts over. After an error the expression stays editable.
        if let Some(Ok(_)) = self.outcome {
            self.input.clear();
            if matches!(c, '+' | '-' | '*' | '/') {
                let _ = self.input.insert(ANSWER);
            }
        }
        self.outcome = None;
        // A full line ignores further characters.
        let _ = self.input.insert(c);
    }

    fn confirm(&mut self) {
        if self.input.is_empty() || matches!(self.outcome, Some(Ok(_))) {
            return;
        }
        let result = evaluate(self.input.text(), self.answer);
        if let Ok(value) = result {
            self.answer = value;
            if self.history.is_full() {
                self.history.pop_front();
            }
            if let Ok(expression) = String::try_from(self.input.text()) {
                let _ = self.history.push_back(Entry { expression, value });
            }
        }
        self.outcome = Some(result);
    }

    fn backspace(&mut self) {
        self.outcome = None;
        self.input.backspace();
    }

    fn delete(&mut self) {
        self.outcome = None;
        self.input.delete();
    }

    /// Moves the cursor. After a result this edits the expression again.
    fn move_cursor(&mut self, step: fn(&mut Input) -> bool) {
        self.outcome = None;
        step(&mut self.input);
    }

    fn clear(&mut self) {
        self.outcome = None;
        self.input.clear();
    }
}

/// Replaces input characters with their display form.
fn pretty(input: &str) -> String<{ 2 * MAX_INPUT + 1 }> {
    let mut out = String::new();
    for c in input.chars() {
        // Cannot fail: operators take two bytes, and `Ans` occurs only once.
        let _ = match c {
            ANSWER => out.push_str("Ans"),
            '*' => out.push('×'),
            '/' => out.push('÷'),
            _ => out.push(c),
        };
    }
    out
}

impl Application for Calculator {
    fn metadata(&self) -> AppMetadata {
        AppMetadata {
            id: AppId("astra.calculator"),
            name: "Calculator",
            description: "Arithmetic with history",
            icon: &ICON,
        }
    }

    fn on_start(&mut self, _ctx: &mut AppContext<'_>) -> Result<(), AppError> {
        *self = Self::default();
        Ok(())
    }

    fn on_event(&mut self, event: Event, _ctx: &mut AppContext<'_>) -> EventResult {
        let Event::Input(input) = event else {
            return EventResult::Ignored;
        };
        match input.action {
            Action::Text('=') | Action::Confirm => self.confirm(),
            Action::Text('c' | 'C') => self.clear(),
            Action::Text(c) => self.insert(c),
            Action::Backspace => self.backspace(),
            Action::Delete => self.delete(),
            Action::Left => self.move_cursor(Input::left),
            Action::Right => self.move_cursor(Input::right),
            _ => return EventResult::Ignored,
        }
        EventResult::Handled
    }

    fn takes_text(&self) -> bool {
        true
    }

    fn actions(&self) -> &[ActionHint] {
        const {
            &[
                ActionHint::new("ENTER", "Equals"),
                ActionHint::new("ARROWS", "Edit"),
                ActionHint::new("C", "Clear"),
                ActionHint::new("ESC", "Close"),
            ]
        }
    }

    fn render(&self, ui: &mut Ui<'_>, _view: &SystemView<'_>) {
        const LINE: i32 = 12;
        const MARGIN: i32 = 8;
        let area = ui.area();
        let (colors, fonts) = (ui.theme().colors, ui.theme().fonts);
        let left = area.top_left.x + MARGIN;
        let right = area.top_left.x + area.size.width as i32 - MARGIN;
        let panel_top = area.top_left.y + HISTORY as i32 * LINE + 6;

        // History grows upwards from the panel.
        for (row, entry) in self.history.iter().rev().enumerate() {
            let y = panel_top - 1 - (row as i32 + 1) * LINE;
            let value = format_number(entry.value);
            let value_width = text_width(fonts.body, &value) as i32;
            ui.text_right(Point::new(right, y), &value, fonts.body, colors.text_dim);
            let room = (right - left - value_width - 8).max(0) as u32;
            ui.text_ellipsis(
                Point::new(left, y),
                &pretty(&entry.expression),
                room,
                fonts.body,
                colors.text_dim,
            );
        }

        let bottom = area.top_left.y + area.size.height as i32;
        ui.fill(
            Rectangle::new(
                Point::new(area.top_left.x, panel_top),
                Size::new(area.size.width, (bottom - panel_top) as u32),
            ),
            colors.surface,
        );
        ui.fill(
            Rectangle::new(
                Point::new(area.top_left.x, panel_top),
                Size::new(area.size.width, 1),
            ),
            colors.background,
        );

        let expression = pretty(self.input.text());
        let input_y = panel_top + 10;
        let editing = !matches!(self.outcome, Some(Ok(_)));
        // `Ans` is wider on screen than in the buffer.
        let cursor = pretty(self.input.before_cursor()).chars().count();
        widgets::text_field(
            ui,
            Point::new(left, input_y),
            &expression,
            editing.then_some(cursor),
        );

        let result_y = panel_top + 32;
        match &self.outcome {
            Some(Ok(value)) => ui.text_right(
                Point::new(right, result_y),
                &format_number(*value),
                fonts.large,
                colors.accent_alt,
            ),
            Some(Err(error)) => ui.text_right(
                Point::new(right, result_y + 4),
                error.message(),
                fonts.title,
                colors.error,
            ),
            // Preview while typing; incomplete input simply shows nothing.
            None => {
                if self.input.is_empty() {
                    ui.text_right(
                        Point::new(right, result_y),
                        "0",
                        fonts.large,
                        colors.text_dim,
                    );
                } else if let Ok(value) = evaluate(self.input.text(), self.answer) {
                    ui.text_right(
                        Point::new(right, result_y),
                        &format_number(value),
                        fonts.large,
                        colors.text_dim,
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(keys: &str) -> Calculator {
        let mut calc = Calculator::default();
        press(&mut calc, keys);
        calc
    }

    fn press(calc: &mut Calculator, keys: &str) {
        for c in keys.chars() {
            match c {
                '=' => calc.confirm(),
                '<' => calc.backspace(),
                '[' => calc.move_cursor(Input::left),
                ']' => calc.move_cursor(Input::right),
                'c' => calc.clear(),
                _ => calc.insert(c),
            }
        }
    }

    #[test]
    fn evaluates_typed_input() {
        assert_eq!(typed("12+3x4=").outcome, Some(Ok(24.0)));
        assert_eq!(typed("1,5*2=").outcome, Some(Ok(3.0)));
    }

    #[test]
    fn operators_continue_with_full_precision() {
        let mut calc = typed("1/3=");
        press(&mut calc, "*3");
        assert_eq!(pretty(calc.input.text()), "Ans×3");
        press(&mut calc, "=");
        assert_eq!(calc.outcome, Some(Ok(1.0)));
    }

    #[test]
    fn digits_start_a_new_expression_after_a_result() {
        let calc = typed("1+1=7");
        assert_eq!(calc.input.text(), "7");
        assert_eq!(calc.outcome, None);
    }

    #[test]
    fn errors_keep_the_expression_editable() {
        let mut calc = typed("5/0=");
        assert_eq!(calc.outcome, Some(Err(EvalError::DivisionByZero)));
        press(&mut calc, "<2=");
        assert_eq!(calc.outcome, Some(Ok(2.5)));
    }

    #[test]
    fn the_middle_of_an_expression_can_be_edited() {
        let mut calc = typed("12+4[[3");
        assert_eq!(calc.input.text(), "123+4");
        calc.delete();
        press(&mut calc, "*=");
        assert_eq!(calc.outcome, Some(Ok(492.0)));
        // Moving after a result returns to the expression.
        press(&mut calc, "]<5=");
        assert_eq!(calc.outcome, Some(Ok(615.0)));
    }

    #[test]
    fn clear_and_backspace() {
        let mut calc = typed("12<");
        assert_eq!(calc.input.text(), "1");
        press(&mut calc, "c");
        assert!(calc.input.is_empty());
        press(&mut calc, "<=");
        assert_eq!(calc.outcome, None);
    }

    #[test]
    fn input_and_history_are_bounded() {
        let mut calc = typed(&"9".repeat(100));
        assert_eq!(calc.input.text().len(), MAX_INPUT);
        for _ in 0..10 {
            press(&mut calc, "c1+1=");
        }
        assert_eq!(calc.history.len(), HISTORY);
    }

    #[test]
    fn the_longest_expression_is_displayed_completely() {
        let mut calc = typed("1=");
        press(&mut calc, &"/".repeat(100));
        assert_eq!(pretty(calc.input.text()).chars().count(), MAX_INPUT + 2);
    }

    #[test]
    fn asks_for_characters_because_of_the_point_and_the_slash() {
        assert!(Calculator::default().takes_text());
    }

    #[test]
    fn ignores_letters() {
        assert_eq!(typed("1a2zq").input.text(), "12");
    }
}
