//! JSON text formatted exactly the way Python's `json.dumps` formats it.
//!
//! Any JSON writer would produce files the viewer reads identically. This one
//! goes further and reproduces Python's *spelling* (`", "` and `": "`
//! separators, floats like `1e-05`, non-ASCII characters as `µ`), so that
//! the output of this crate can be compared byte for byte with the output of
//! the Python package, and so that the block lengths inside binary files come
//! out the same.
//!
//! `serde_json` splits its work in two: the *serializer* walks the data, and a
//! [`Formatter`] decides how each token is written. The trait has a default
//! implementation for every method (compact JSON); we override only the ones
//! where Python differs. This is the Rust version of subclassing and
//! overriding a few methods.

use crate::error::{Result, SimulariumError};
use serde::Serialize;
use serde_json::ser::Formatter;
use std::io::{self, Write};

struct PythonFormatter;

impl Formatter for PythonFormatter {
    // `W: ?Sized + io::Write` = "any writer", including ones only known
    // through a reference. serde_json calls these as it walks the data.

    /// Python writes `[1, 2]`, not `[1,2]`.
    fn begin_array_value<W: ?Sized + Write>(
        &mut self,
        writer: &mut W,
        first: bool,
    ) -> io::Result<()> {
        if first {
            Ok(())
        } else {
            writer.write_all(b", ")
        }
    }

    /// Python writes `{"a": 1, "b": 2}`.
    fn begin_object_key<W: ?Sized + Write>(
        &mut self,
        writer: &mut W,
        first: bool,
    ) -> io::Result<()> {
        if first {
            Ok(())
        } else {
            writer.write_all(b", ")
        }
    }

    fn begin_object_value<W: ?Sized + Write>(&mut self, writer: &mut W) -> io::Result<()> {
        writer.write_all(b": ")
    }

    fn write_f64<W: ?Sized + Write>(&mut self, writer: &mut W, value: f64) -> io::Result<()> {
        writer.write_all(python_float_repr(value).as_bytes())
    }

    fn write_f32<W: ?Sized + Write>(&mut self, writer: &mut W, value: f32) -> io::Result<()> {
        writer.write_all(python_float_repr(f64::from(value)).as_bytes())
    }

    /// Called with the stretches of a string that need no JSON escaping.
    /// Python (`ensure_ascii=True`) additionally writes every non-ASCII
    /// character as `\uXXXX`, using two of them (a surrogate pair) for
    /// characters beyond U+FFFF.
    fn write_string_fragment<W: ?Sized + Write>(
        &mut self,
        writer: &mut W,
        fragment: &str,
    ) -> io::Result<()> {
        for character in fragment.chars() {
            if character.is_ascii() {
                writer.write_all(&[character as u8])?;
            } else {
                // `encode_utf16` yields one or two 16-bit units per character
                let mut units = [0u16; 2];
                for unit in character.encode_utf16(&mut units) {
                    write!(writer, "\\u{unit:04x}")?;
                }
            }
        }
        Ok(())
    }
}

/// A float written like Python's `repr`: the shortest text that reads back as
/// the same number, plain for exponents from -4 to 15 (`0.0001`, `1000.0`) and
/// scientific with a sign and two exponent digits otherwise (`1e-05`, `1e+16`).
pub fn python_float_repr(value: f64) -> String {
    if value.is_nan() {
        return "NaN".to_string();
    }
    if value.is_infinite() {
        return if value > 0.0 { "Infinity" } else { "-Infinity" }.to_string();
    }
    // Rust's `{:e}` already produces the shortest round-trip digits, as
    // "<digit>[.<digits>]e<exponent>", e.g. "1.2345e-7". Take it apart and
    // lay the same digits out Python's way.
    let scientific = format!("{:e}", value.abs());
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let digits: String = mantissa.chars().filter(|c| c.is_ascii_digit()).collect();
    let digits = round_tie_like_python(value.abs(), digits);
    let sign = if value.is_sign_negative() { "-" } else { "" };

    if !(-4..16).contains(&exponent) {
        let (first, rest) = digits.split_at(1);
        let point = if rest.is_empty() { "" } else { "." };
        let exponent_sign = if exponent < 0 { '-' } else { '+' };
        return format!(
            "{sign}{first}{point}{rest}e{exponent_sign}{:02}",
            exponent.abs()
        );
    }
    if exponent < 0 {
        // 1.5e-3 -> 0.0015
        let zeros = "0".repeat((-exponent - 1) as usize);
        return format!("{sign}0.{zeros}{digits}");
    }
    let integer_len = exponent as usize + 1;
    if digits.len() <= integer_len {
        // 1.5e3 -> 1500.0
        let zeros = "0".repeat(integer_len - digits.len());
        format!("{sign}{digits}{zeros}.0")
    } else {
        // 1.2345e2 -> 123.45
        let (integer, fraction) = digits.split_at(integer_len);
        format!("{sign}{integer}.{fraction}")
    }
}

/// Settles the one case where Rust's and Python's shortest digits differ.
///
/// When the exact decimal expansion of a number is its shortest digits
/// followed by a single 5, there are two equally close candidates for those
/// shortest digits. Rust rounds such a tie up, Python to the even digit:
/// 739.53106689453125 is `739.5310668945313` in Rust and
/// `739.5310668945312` in Python. Rare for arbitrary numbers, but about one
/// in thirty for 32-bit floats widened to 64 bits (coordinates read by
/// MDAnalysis), whose expansions are short.
///
/// `shortest` holds the digits Rust chose; the result is the digits Python
/// chooses.
fn round_tie_like_python(value: f64, shortest: String) -> String {
    // Any decimal of up to 15 digits survives the trip through an f64, so a
    // number whose exact expansion is that short IS its shortest form: ties
    // need at least 15 shortest digits plus the 5.
    const FEWEST_DIGITS_OF_A_TIE: usize = 15;
    let n_digits = shortest.len();
    if n_digits < FEWEST_DIGITS_OF_A_TIE {
        return shortest;
    }
    // `{:.*e}` takes the precision (digits after the point) as an argument.
    // With a precision, Rust prints the exact value correctly rounded.
    let digits_at = |precision: usize| -> String {
        format!("{value:.precision$e}")
            .chars()
            .take_while(|c| *c != 'e')
            .filter(char::is_ascii_digit)
            .collect()
    };
    let all_zeros_after_tie = |digits: &str| digits.bytes().skip(n_digits + 1).all(|b| b == b'0');
    // Is the expansion exactly one digit longer, that digit a 5? Checked
    // with increasingly long (and slow) expansions, so that nearly all
    // numbers are ruled out by the first, cheap one. 800 digits is more
    // than any f64 has.
    let with_one_more_digit = digits_at(n_digits);
    let is_tie = with_one_more_digit.ends_with('5')
        && all_zeros_after_tie(&digits_at(n_digits + 8))
        && all_zeros_after_tie(&digits_at(800));
    if !is_tie {
        return shortest;
    }
    let truncated = &with_one_more_digit[..n_digits];
    let last_digit_is_even = truncated.bytes().last().is_some_and(|b| b % 2 == 0);
    if last_digit_is_even {
        truncated.to_string()
    } else {
        // rounding up gives the even digit, which is what Rust did
        shortest
    }
}

/// Serializes any `Serialize` value to JSON text in Python's formatting.
///
/// `T: Serialize + ?Sized` is a generic bound: this one function works for
/// every type that knows how to serialize itself (our file structs, raw
/// `serde_json::Value`s, ...).
pub fn to_python_json<T: Serialize + ?Sized>(value: &T) -> Result<String> {
    let mut buffer = Vec::new();
    let mut serializer = serde_json::Serializer::with_formatter(&mut buffer, PythonFormatter);
    value
        .serialize(&mut serializer)
        .map_err(|error| SimulariumError::data(format!("could not write JSON: {error}")))?;
    // The formatter only ever writes ASCII, so this cannot fail in practice.
    String::from_utf8(buffer).map_err(|error| SimulariumError::data(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Expected strings are what `repr(float)` prints in Python 3.
    #[test]
    fn floats_match_python_repr() {
        let cases: &[(f64, &str)] = &[
            (0.0, "0.0"),
            (-0.0, "-0.0"),
            (1.0, "1.0"),
            (1000.0, "1000.0"),
            (0.5, "0.5"),
            (-43.37181102, "-43.37181102"),
            (24.169999999999998, "24.169999999999998"),
            (0.0001, "0.0001"),
            (0.00001, "1e-05"),
            (1.5e-7, "1.5e-07"),
            (1e15, "1000000000000000.0"),
            (1e16, "1e+16"),
            (1.2345e22, "1.2345e+22"),
            (123456789012345680.0, "1.2345678901234568e+17"),
            (1e-100, "1e-100"),
            (0.1 + 0.2, "0.30000000000000004"),
            (120.0, "120.0"),
            (1.00001, "1.00001"),
        ];
        for (value, expected) in cases {
            assert_eq!(python_float_repr(*value), *expected);
        }
    }

    /// 32-bit floats widened to 64 bits whose exact value lies halfway
    /// between two shortest candidates, e.g. 835.09356689453125: Python
    /// picks the candidate with the even last digit.
    #[test]
    fn ties_round_to_even_like_python() {
        let cases: &[(f32, &str)] = &[
            (835.09357, "835.0935668945312"),  // ...3125: down to 2
            (721.04144, "721.0414428710938"),  // ...9375: up to 8
            (231.40482, "231.40481567382812"), // ...28125: down to 2
            (219.34348, "219.34347534179688"), // ...96875: up to 8
            (-129.168, "-129.16799926757812"),
        ];
        for (value, expected) in cases {
            assert_eq!(python_float_repr(f64::from(*value)), *expected);
        }
    }

    #[test]
    fn separators_and_escapes_match_python() {
        let value = json!({"name": "µm", "list": [1, 2.5, "a\"b"], "nested": {"ok": true, "none": null}, "emoji": "😀"});
        assert_eq!(
            to_python_json(&value).unwrap(),
            "{\"name\": \"\\u00b5m\", \"list\": [1, 2.5, \"a\\\"b\"], \"nested\": {\"ok\": true, \"none\": null}, \"emoji\": \"\\ud83d\\ude00\"}"
        );
        assert_eq!(to_python_json(&json!({})).unwrap(), "{}");
        assert_eq!(to_python_json(&json!([])).unwrap(), "[]");
    }

    #[test]
    fn output_parses_back() {
        let value = json!({"unit": "µm", "x": [1e-7, 3.0e20, -0.25]});
        let text = to_python_json(&value).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(parsed, value);
    }
}
