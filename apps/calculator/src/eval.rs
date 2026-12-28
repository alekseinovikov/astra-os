/// Placeholder for the previous result inside an expression.
pub(crate) const ANSWER: char = 'A';

/// Limits recursion, and with it stack usage.
const MAX_DEPTH: u8 = 12;

/// Why an expression has no value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EvalError {
    Syntax,
    DivisionByZero,
    Overflow,
    TooDeep,
}

impl EvalError {
    pub fn message(self) -> &'static str {
        match self {
            Self::Syntax => "Check expression",
            Self::DivisionByZero => "Division by zero",
            Self::Overflow => "Number too large",
            Self::TooDeep => "Nested too deeply",
        }
    }
}

/// Evaluates an expression.
///
/// ```text
/// sum     = product { ("+" | "-") product }
/// product = factor { ("*" | "/") factor }
/// factor  = ("+" | "-") factor | "(" sum ")" | "A" | number
/// ```
pub(crate) fn evaluate(input: &str, answer: f64) -> Result<f64, EvalError> {
    let mut parser = Parser {
        input,
        position: 0,
        depth: 0,
        answer,
    };
    let value = parser.sum()?;
    if parser.position != input.len() {
        return Err(EvalError::Syntax);
    }
    // Adding zero turns negative zero into zero.
    Ok(value + 0.0)
}

struct Parser<'a> {
    input: &'a str,
    position: usize,
    depth: u8,
    answer: f64,
}

impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.input.as_bytes().get(self.position).copied()
    }

    fn accept(&mut self, options: &[u8]) -> Option<u8> {
        let byte = self.peek().filter(|b| options.contains(b))?;
        self.position += 1;
        Some(byte)
    }

    fn sum(&mut self) -> Result<f64, EvalError> {
        let mut left = self.product()?;
        while let Some(operator) = self.accept(b"+-") {
            let right = self.product()?;
            let right = if operator == b'-' { -right } else { right };
            left = finite(add(left, right))?;
        }
        Ok(left)
    }

    fn product(&mut self) -> Result<f64, EvalError> {
        let mut left = self.factor()?;
        while let Some(operator) = self.accept(b"*/") {
            let right = self.factor()?;
            left = finite(match operator {
                b'/' if right == 0.0 => return Err(EvalError::DivisionByZero),
                b'/' => left / right,
                _ => left * right,
            })?;
        }
        Ok(left)
    }

    fn factor(&mut self) -> Result<f64, EvalError> {
        if self.depth == MAX_DEPTH {
            return Err(EvalError::TooDeep);
        }
        self.depth += 1;
        let value = match self.accept(b"+-(A") {
            Some(b'+') => self.factor(),
            Some(b'-') => self.factor().map(|v| -v),
            Some(b'(') => {
                let value = self.sum()?;
                self.accept(b")").ok_or(EvalError::Syntax)?;
                Ok(value)
            }
            Some(_) => Ok(self.answer),
            None => self.number(),
        };
        self.depth -= 1;
        value
    }

    fn number(&mut self) -> Result<f64, EvalError> {
        let start = self.position;
        while self.accept(b"0123456789.").is_some() {}
        let digits = &self.input[start..self.position];
        digits
            .parse()
            .map_err(|_| EvalError::Syntax)
            .and_then(finite)
    }
}

fn finite(value: f64) -> Result<f64, EvalError> {
    value
        .is_finite()
        .then_some(value)
        .ok_or(EvalError::Overflow)
}

/// Adds two numbers, treating a difference within rounding error as zero.
/// Otherwise `1-0.9-0.1` would show `-2.77555756156e-17`.
fn add(a: f64, b: f64) -> f64 {
    let sum = a + b;
    let tolerance = 4.0 * f64::EPSILON * a.abs().max(b.abs());
    if sum.abs() < tolerance { 0.0 } else { sum }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eval(input: &str) -> Result<f64, EvalError> {
        evaluate(input, 42.0)
    }

    #[test]
    fn arithmetic_and_precedence() {
        for (input, expected) in [
            ("1+2*3", 7.0),
            ("(1+2)*3", 9.0),
            ("8/4/2", 1.0),
            ("10-3-2", 5.0),
            ("-2*-3", 6.0),
            ("--5", 5.0),
            ("2*(3+(4-1))/4", 3.0),
            (".5+5.", 5.5),
            ("A/2", 21.0),
            ("1-0.9-0.1", 0.0),
        ] {
            assert_eq!(eval(input), Ok(expected), "{input}");
        }
    }

    #[test]
    fn malformed_input_is_a_syntax_error() {
        for input in ["", "1+", "*2", "(1", "1)", "()", "1..2", ".", "2(3)", "2A"] {
            assert_eq!(eval(input), Err(EvalError::Syntax), "{input}");
        }
    }

    #[test]
    fn division_by_zero_and_overflow() {
        assert_eq!(eval("1/0"), Err(EvalError::DivisionByZero));
        assert_eq!(eval("0/(2-2)"), Err(EvalError::DivisionByZero));
        assert_eq!(evaluate("A*A", 1e200), Err(EvalError::Overflow));
    }

    #[test]
    fn recursion_is_limited() {
        assert_eq!(eval(&"(".repeat(10_000)), Err(EvalError::TooDeep));
        assert_eq!(eval(&"-".repeat(10_000)), Err(EvalError::TooDeep));
        assert_eq!(eval("((((((1))))))+((((((1))))))"), Ok(2.0));
    }

    #[test]
    fn zero_is_never_negative() {
        assert!(eval("-0").unwrap().is_sign_positive());
        assert!(eval("0*-5").unwrap().is_sign_positive());
    }
}
