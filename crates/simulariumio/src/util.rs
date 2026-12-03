//! Small numeric and JSON helpers used across the crate.

use crate::error::{Result, SimulariumError};
use serde_json::Value;

/// "Close enough" comparison for floats, with numpy's `np.isclose` defaults:
/// `|a - b| <= 1e-8 + 1e-5 * |b|`.
///
/// Floats that went through arithmetic (or through a 32-bit binary file) are
/// rarely bit-identical, so equality on the data objects uses this instead of
/// `==`, exactly like the Python `__eq__` methods do.
pub fn is_close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-8 + 1e-5 * b.abs()
}

/// [`is_close`] for two slices: same length and every pair close.
pub fn all_close(a: &[f64], b: &[f64]) -> bool {
    // `zip` pairs up the two iterators like lodash `zip`; `all` is `Array.every`.
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| is_close(*x, *y))
}

/// Rounds to `digits` significant figures, like Python's
/// `float("%.4g" % number)` for `digits = 4`.
///
/// Rust has no `%g`, but scientific notation with `digits - 1` decimals
/// (`1.235e0`) rounds to the same number of significant figures, and parsing
/// that text back gives the nearest float.
pub fn round_sig(number: f64, digits: usize) -> f64 {
    if number == 0.0 || !number.is_finite() {
        return number;
    }
    // `{:.*e}` takes the precision from an argument: (precision, value).
    let text = format!("{:.*e}", digits.saturating_sub(1), number);
    // Formatting a finite float always produces parseable text, so the
    // fallback is never used; `unwrap_or` just avoids a panic path.
    text.parse().unwrap_or(number)
}

/// Reads a JSON value as a float. Accepts numbers and numeric strings, because
/// Python's `float(x)` (used on values that come from web forms) does too.
pub fn json_to_f64(value: &Value, field_name: &str) -> Result<f64> {
    // `match` on the shape of the JSON value. `Value` is an enum:
    // Null | Bool | Number | String | Array | Object.
    let parsed = match value {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    };
    // `ok_or_else` turns `Option<T>` into `Result<T, E>`: `Some(x)` -> `Ok(x)`,
    // `None` -> `Err(...)`. The closure only runs in the error case.
    parsed.ok_or_else(|| {
        SimulariumError::data(format!("'{field_name}' should be a number, found {value}"))
    })
}

/// Reads an optional string field of a JSON object, falling back to `default`
/// when the key is absent (Python: `dict.get(key, default)`).
pub fn json_str_or(dict: &Value, key: &str, default: &str) -> Result<String> {
    match dict.get(key) {
        None => Ok(default.to_string()),
        Some(Value::String(s)) => Ok(s.clone()),
        // e.g. a model version written as the number 4.1 instead of "4.1"
        Some(Value::Number(n)) => Ok(n.to_string()),
        Some(other) => Err(SimulariumError::data(format!(
            "'{key}' should be a string, found {other}"
        ))),
    }
}

/// Takes a JSON dict describing x, y, z coordinates and returns the three
/// numbers, using `defaults` for any coordinate that is missing, or for all of
/// them when there is no dict at all (Python: `utils.unpack_position_vector`).
///
/// `Option<&Value>` is "maybe a borrowed JSON value": `None` plays the role of
/// Python's `None` / a missing key.
pub fn unpack_position_vector(vector_dict: Option<&Value>, defaults: [f64; 3]) -> Result<[f64; 3]> {
    let Some(dict) = vector_dict else {
        // `let ... else` = "destructure, or run this block and leave".
        return Ok(defaults);
    };
    if dict.is_null() {
        return Ok(defaults);
    }
    let mut result = defaults;
    for (i, key) in ["x", "y", "z"].into_iter().enumerate() {
        if let Some(value) = dict.get(key) {
            result[i] = json_to_f64(value, key)?;
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rounds_to_four_significant_figures() {
        assert_eq!(round_sig(1.23456789, 4), 1.235);
        assert_eq!(round_sig(999.99999, 4), 1000.0);
        assert_eq!(round_sig(0.000123449, 4), 0.0001234);
        assert_eq!(round_sig(0.0, 4), 0.0);
        assert_eq!(round_sig(-1.00001, 4), -1.0);
    }

    // Python: test_from_dict.py::test_unpack_position_vector
    #[test]
    fn unpacks_position_vectors() {
        let defaults = [0.0, 0.0, 0.0];
        let full = json!({"x": 1.0, "y": 2.0, "z": 3.0});
        assert_eq!(
            unpack_position_vector(Some(&full), defaults).unwrap(),
            [1.0, 2.0, 3.0]
        );
        let partial = json!({"x": 1.0, "z": 3.0});
        assert_eq!(
            unpack_position_vector(Some(&partial), defaults).unwrap(),
            [1.0, 0.0, 3.0]
        );
        assert_eq!(
            unpack_position_vector(None, [4.0, 5.0, 6.0]).unwrap(),
            [4.0, 5.0, 6.0]
        );
        let strings = json!({"x": "1.5"});
        assert_eq!(
            unpack_position_vector(Some(&strings), defaults).unwrap(),
            [1.5, 0.0, 0.0]
        );
        assert!(unpack_position_vector(Some(&json!({"x": "abc"})), defaults).is_err());
    }
}
