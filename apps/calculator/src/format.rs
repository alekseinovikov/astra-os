use core::fmt::Write;

use astra_sdk::heapless::{String, Vec};

/// Digits shown. `f64` holds 15 to 17; dropping the last ones hides binary
/// rounding, so that `0.1+0.2` is shown as `0.3`.
const SIGNIFICANT_DIGITS: usize = 12;

/// Longest result, for example `-1.23456789012e-308`.
pub(crate) const MAX_LENGTH: usize = 20;

/// Formats a finite number, switching to scientific notation when the plain
/// form would be too long.
pub(crate) fn format_number(value: f64) -> String<MAX_LENGTH> {
    // `{:e}` does the rounding, including carries such as 9.99 -> 10.
    let mut scientific = String::<32>::new();
    let precision = SIGNIFICANT_DIGITS - 1;
    let _ = write!(scientific, "{:.*e}", precision, value.abs());
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);

    let mut digits: Vec<char, SIGNIFICANT_DIGITS> =
        mantissa.chars().filter(char::is_ascii_digit).collect();
    while digits.len() > 1 && digits.last() == Some(&'0') {
        digits.pop();
    }

    let mut out = String::new();
    // Writes below stay within MAX_LENGTH; see the length test.
    let _ = write_number(&mut out, value < 0.0, &digits, exponent);
    out
}

fn write_number(
    out: &mut String<MAX_LENGTH>,
    negative: bool,
    digits: &[char],
    exponent: i32,
) -> core::fmt::Result {
    if negative {
        out.write_char('-')?;
    }
    let plain = -5..SIGNIFICANT_DIGITS as i32;
    // Number of digits before the decimal point.
    let whole = if plain.contains(&exponent) {
        exponent + 1
    } else {
        1
    };
    if whole <= 0 {
        out.write_str("0.")?;
        for _ in whole..0 {
            out.write_char('0')?;
        }
    }
    for (i, digit) in digits.iter().enumerate() {
        if i > 0 && i as i32 == whole {
            out.write_char('.')?;
        }
        out.write_char(*digit)?;
    }
    for _ in digits.len() as i32..whole {
        out.write_char('0')?;
    }
    if !plain.contains(&exponent) {
        write!(out, "e{exponent}")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_numbers() {
        for (value, expected) in [
            (0.0, "0"),
            (7.0, "7"),
            (-1.5, "-1.5"),
            (0.1 + 0.2, "0.3"),
            (100.0, "100"),
            (1234567.891, "1234567.891"),
            (1.0 / 3.0, "0.333333333333"),
            (2.0 / 3.0, "0.666666666667"),
            (0.999_999_999_999_9, "1"),
            (0.00001, "0.00001"),
            (0.000001, "1e-6"),
            (999_999_999_999.0, "999999999999"),
            (1e12, "1e12"),
            (-1.25e20, "-1.25e20"),
        ] {
            assert_eq!(format_number(value), expected);
        }
    }

    #[test]
    fn the_longest_results_fit() {
        for value in [-1.234_567_890_123e-308, -0.000_012_345_678_901_2, f64::MIN] {
            let text = format_number(value);
            let parsed: f64 = text.parse().unwrap();
            assert!((parsed / value - 1.0).abs() < 1e-11, "{text} for {value}");
        }
    }
}
