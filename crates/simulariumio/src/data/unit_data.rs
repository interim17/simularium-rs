//! Python: `data_objects/unit_data.py`
//!
//! The Python class leans on the `pint` library to parse a unit name and to
//! "compact" a quantity (`0.5 m` becomes `500 mm`). `pint` knows hundreds of
//! units; this port implements the part trajectories actually use: one unit
//! (no compound expressions such as `m/s`), an optional SI prefix, and a small
//! table of base units. An unknown unit is an error, as it is with `pint`.

use crate::error::{Result, SimulariumError};
use crate::util::{is_close, json_to_f64, round_sig};
use serde_json::Value;
use std::fmt;

/// One base unit: the symbol written to files and the names accepted as input.
struct BaseUnit {
    symbol: &'static str,
    aliases: &'static [&'static str],
}

/// The base units this crate understands. A `static` table like this is a
/// compile-time constant array, comparable to a top-level `const` in TS.
static BASE_UNITS: &[BaseUnit] = &[
    BaseUnit {
        symbol: "m",
        aliases: &["m", "meter", "metre"],
    },
    BaseUnit {
        symbol: "s",
        aliases: &["s", "sec", "second"],
    },
    BaseUnit {
        symbol: "Å",
        aliases: &["Å", "\u{212B}", "angstrom", "ångström"],
    },
    BaseUnit {
        symbol: "min",
        aliases: &["min", "minute"],
    },
    BaseUnit {
        symbol: "h",
        aliases: &["h", "hr", "hour"],
    },
    BaseUnit {
        symbol: "d",
        aliases: &["d", "day"],
    },
    BaseUnit {
        symbol: "M",
        aliases: &["M", "molar"],
    },
    BaseUnit {
        symbol: "g",
        aliases: &["g", "gram"],
    },
    BaseUnit {
        symbol: "mol",
        aliases: &["mol", "mole"],
    },
    BaseUnit {
        symbol: "K",
        aliases: &["K", "kelvin"],
    },
    BaseUnit {
        symbol: "Hz",
        aliases: &["Hz", "hertz"],
    },
    BaseUnit {
        symbol: "l",
        aliases: &["l", "L", "liter", "litre"],
    },
    BaseUnit {
        symbol: "count",
        aliases: &["count"],
    },
];

/// SI prefixes as (spelling, power of ten). Long names and symbols share one
/// table; `u`, `µ` (micro sign) and `μ` (Greek mu) all mean micro.
static PREFIXES: &[(&str, i32)] = &[
    ("quecto", -30),
    ("ronto", -27),
    ("yocto", -24),
    ("zepto", -21),
    ("atto", -18),
    ("femto", -15),
    ("pico", -12),
    ("nano", -9),
    ("micro", -6),
    ("milli", -3),
    ("centi", -2),
    ("deci", -1),
    ("deca", 1),
    ("deka", 1),
    ("hecto", 2),
    ("kilo", 3),
    ("mega", 6),
    ("giga", 9),
    ("tera", 12),
    ("peta", 15),
    ("exa", 18),
    ("zetta", 21),
    ("yotta", 24),
    ("ronna", 27),
    ("quetta", 30),
    ("da", 1),
    ("q", -30),
    ("r", -27),
    ("y", -24),
    ("z", -21),
    ("a", -18),
    ("f", -15),
    ("p", -12),
    ("n", -9),
    ("u", -6),
    ("µ", -6),
    ("μ", -6),
    ("m", -3),
    ("c", -2),
    ("d", -1),
    ("h", 2),
    ("k", 3),
    ("M", 6),
    ("G", 9),
    ("T", 12),
    ("P", 15),
    ("E", 18),
    ("Z", 21),
    ("Y", 24),
    ("R", 27),
    ("Q", 30),
];

/// The symbol for each power of ten a compacted quantity can end up with.
/// Like `pint`, compaction only uses steps of 1000 (no centi, deci, ...).
static COMPACT_PREFIXES: &[(i32, &str)] = &[
    (-30, "q"),
    (-27, "r"),
    (-24, "y"),
    (-21, "z"),
    (-18, "a"),
    (-15, "f"),
    (-12, "p"),
    (-9, "n"),
    (-6, "µ"),
    (-3, "m"),
    (0, ""),
    (3, "k"),
    (6, "M"),
    (9, "G"),
    (12, "T"),
    (15, "P"),
    (18, "E"),
    (21, "Z"),
    (24, "Y"),
    (27, "R"),
    (30, "Q"),
];

/// `10^power` as a float. Parsing the text `1e-9` gives the closest possible
/// float, which `10f64.powi(-9)` (repeated multiplication) does not guarantee.
fn pow10(power: i32) -> f64 {
    format!("1e{power}").parse().unwrap_or(f64::NAN)
}

/// Looks up a unit name. Returns the index of its base unit in `BASE_UNITS`
/// and the power of ten of its prefix.
fn parse_unit(name: &str) -> Option<(usize, i32)> {
    // "micron" is a unit of its own in pint (symbol µ); treat it as micrometer.
    if matches!(name, "micron" | "µ" | "μ") {
        return find_base("m").map(|base| (base, -6));
    }
    // 1. the whole name is a base unit ("min" is minutes, not milli-inches)
    if let Some(base) = find_base(name) {
        return Some((base, 0));
    }
    // 2. prefix + base unit ("nm", "nanometer", "us")
    for (prefix, power) in PREFIXES {
        // `strip_prefix` returns the rest of the string if it starts with `prefix`.
        if let Some(rest) = name.strip_prefix(prefix)
            && let Some(base) = find_base(rest)
        {
            return Some((base, *power));
        }
    }
    None
}

fn find_base(name: &str) -> Option<usize> {
    // `position` is `Array.findIndex`; `contains` is `Array.includes`.
    BASE_UNITS
        .iter()
        .position(|unit| unit.aliases.contains(&name))
}

/// A unit of measure with a multiplier, for example "10 µm" or "1 ns".
///
/// The value is always shown *compacted*: the prefix is chosen so that the
/// magnitude lands between 1 and 1000, and the magnitude is rounded to 4
/// significant figures. `UnitData::new("m", 0.5)` reads back as `500 mm`.
///
/// The fields are private (no `pub`) because `magnitude` and `name` are
/// derived from the exact quantity kept underneath; read them through
/// [`UnitData::magnitude`] and [`UnitData::name`].
#[derive(Debug, Clone)]
pub struct UnitData {
    /// The exact quantity expressed in the un-prefixed base unit
    /// (0.5 µm is stored as 5e-7). Keeping it unrounded means repeated
    /// `multiply` calls do not accumulate rounding error.
    quantity: f64,
    /// Index into `BASE_UNITS`, or `None` for a dimensionless number.
    base: Option<usize>,
    magnitude: f64,
    name: String,
}

impl UnitData {
    /// A unit with a multiplier, e.g. `UnitData::new("nm", 1.0)`.
    ///
    /// Accepted names: `m`, `s`, `Å`/`angstrom`, `min`, `h`, `d`, `M`, `g`,
    /// `mol`, `K`, `Hz`, `l`, `count`, their long names (`meter`, `second`,
    /// plurals too), each with any SI prefix (`nm`, `µs`, `us`, `kilometer`),
    /// plus `micron` and the empty string / `dimensionless`.
    pub fn new(name: &str, magnitude: f64) -> Result<Self> {
        let trimmed = name.trim();
        if trimmed.is_empty() || trimmed == "dimensionless" {
            let mut unit = Self {
                quantity: magnitude,
                base: None,
                magnitude,
                name: String::new(),
            };
            unit.update_units();
            return Ok(unit);
        }
        // Try the name as written, then without a plural "s" ("meters").
        let parsed = parse_unit(trimmed).or_else(|| trimmed.strip_suffix('s').and_then(parse_unit));
        let Some((base, prefix_power)) = parsed else {
            return Err(SimulariumError::data(format!(
                "'{name}' is not a unit simulariumio knows"
            )));
        };
        let mut unit = Self {
            quantity: magnitude * pow10(prefix_power),
            base: Some(base),
            magnitude,
            name: String::new(),
        };
        unit.update_units();
        Ok(unit)
    }

    /// Seconds: the default time unit.
    pub fn seconds() -> Self {
        Self {
            quantity: 1.0,
            base: find_base("s"),
            magnitude: 1.0,
            name: "s".to_string(),
        }
    }

    /// Meters: the default spatial unit.
    pub fn meters() -> Self {
        Self {
            quantity: 1.0,
            base: find_base("m"),
            magnitude: 1.0,
            name: "m".to_string(),
        }
    }

    /// The multiplier, between 1 and 1000 and rounded to 4 significant figures.
    pub fn magnitude(&self) -> f64 {
        self.magnitude
    }

    /// The abbreviated unit name including its prefix, e.g. `"µm"`.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Multiplies the quantity and re-compacts it: 1 nm × 2500 = 2.5 µm.
    pub fn multiply(&mut self, multiplier: f64) {
        self.quantity *= multiplier;
        self.update_units();
    }

    /// Recomputes `magnitude` and `name` from `quantity`
    /// (Python: `_update_units`, i.e. pint's `to_compact`).
    fn update_units(&mut self) {
        let Some(base) = self.base else {
            // dimensionless numbers have no prefix to choose
            self.magnitude = round_sig(self.quantity, 4);
            self.name = String::new();
            return;
        };
        let symbol = BASE_UNITS[base].symbol;
        if self.quantity == 0.0 || !self.quantity.is_finite() {
            self.magnitude = self.quantity;
            self.name = symbol.to_string();
            return;
        }
        // The largest multiple of 3 that is <= log10(|quantity|), kept inside
        // the range of prefixes that exist.
        let size = self.quantity.abs();
        let mut power = ((size.log10() / 3.0).floor() as i32 * 3).clamp(-30, 30);
        // `log10` can be off by a hair right at a power of 1000; nudge if so.
        // The tiny tolerance treats a value within rounding noise of the next
        // prefix (999.9999999999999 pm after a few multiplications) as having
        // reached it, so the result does not depend on float luck.
        if power < 30 && size * (1.0 + 1e-12) >= pow10(power + 3) {
            power += 3;
        } else if power > -30 && size * (1.0 + 1e-12) < pow10(power) {
            power -= 3;
        }
        let prefix = COMPACT_PREFIXES
            .iter()
            .find(|(prefix_power, _)| *prefix_power == power)
            .map_or("", |(_, prefix_symbol)| *prefix_symbol);
        self.magnitude = round_sig(self.quantity / pow10(power), 4);
        self.name = format!("{prefix}{symbol}");
    }

    /// Creates `UnitData` from a JSON dict with optional `name` and
    /// `magnitude` keys (Python: `UnitData.from_dict`). `default_name` is used
    /// when the dict (or its `name`) is missing; with no default either, that
    /// is a `MissingData` error.
    pub fn from_dict(
        unit_data: Option<&Value>,
        default_name: Option<&str>,
        default_mag: f64,
    ) -> Result<Self> {
        let name = match unit_data.and_then(|dict| dict.get("name")) {
            Some(Value::String(name)) => Some(name.as_str()),
            Some(other) => {
                return Err(SimulariumError::data(format!(
                    "unit 'name' should be a string, found {other}"
                )));
            }
            None => default_name,
        };
        let name = name.ok_or_else(|| SimulariumError::missing("name"))?;
        let magnitude = match unit_data.and_then(|dict| dict.get("magnitude")) {
            Some(value) => json_to_f64(value, "magnitude")?,
            None => default_mag,
        };
        Self::new(name, magnitude)
    }
}

/// Text for axis labels: `"ns"` when the magnitude is 1, else `"2.0 s"`.
impl fmt::Display for UnitData {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if (self.magnitude - 1.0).abs() > f64::EPSILON {
            // `{:?}` prints a float the way Python does: always with a
            // decimal point ("2.0"), where `{}` would print "2".
            write!(f, "{:?} ", self.magnitude)?;
        }
        f.write_str(&self.name)
    }
}

impl PartialEq for UnitData {
    fn eq(&self, other: &Self) -> bool {
        is_close(self.magnitude, other.magnitude) && self.name == other.name
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// (input name, input magnitude, expected magnitude, expected name,
    /// expected magnitude and name after multiplying by 1/3).
    /// Every row was produced by the Python package (pint 0.24).
    #[test]
    fn matches_pint() {
        let cases: &[(&str, f64, f64, &str, f64, &str)] = &[
            ("m", 1.0, 1.0, "m", 333.3, "mm"),
            ("m", 10.0, 10.0, "m", 3.333, "m"),
            ("m", 1000.0, 1.0, "km", 333.3, "m"),
            ("m", 0.5, 500.0, "mm", 166.7, "mm"),
            ("m", 1e-10, 100.0, "pm", 33.33, "pm"),
            ("nm", 1.0, 1.0, "nm", 333.3, "pm"),
            ("nm", 0.5, 500.0, "pm", 166.7, "pm"),
            ("nm", 2500.0, 2.5, "µm", 833.3, "nm"),
            ("um", 1.0, 1.0, "µm", 333.3, "nm"),
            ("µm", 3.0, 3.0, "µm", 1.0, "µm"),
            ("micrometer", 1.0, 1.0, "µm", 333.3, "nm"),
            ("cm", 1.0, 10.0, "mm", 3.333, "mm"),
            ("mm", 25.0, 25.0, "mm", 8.333, "mm"),
            ("angstrom", 1.0, 1.0, "Å", 333.3, "mÅ"),
            ("angstrom", 1000.0, 1.0, "kÅ", 333.3, "Å"),
            ("Å", 1.0, 1.0, "Å", 333.3, "mÅ"),
            ("s", 2.0, 2.0, "s", 666.7, "ms"),
            ("ns", 1.0, 1.0, "ns", 333.3, "ps"),
            ("us", 1.0, 1.0, "µs", 333.3, "ns"),
            ("ms", 0.25, 250.0, "µs", 83.33, "µs"),
            ("ps", 1e4, 10.0, "ns", 3.333, "ns"),
            ("fs", 2.0, 2.0, "fs", 666.7, "as"),
            ("second", 1.0, 1.0, "s", 333.3, "ms"),
            ("meter", 1.0, 1.0, "m", 333.3, "mm"),
            ("sec", 1.0, 1.0, "s", 333.3, "ms"),
            ("min", 1.0, 1.0, "min", 333.3, "mmin"),
            ("minute", 90.0, 90.0, "min", 30.0, "min"),
            ("hour", 1.0, 1.0, "h", 333.3, "mh"),
            ("hr", 0.001, 1.0, "mh", 333.3, "µh"),
            ("day", 1.0, 1.0, "d", 333.3, "md"),
            ("km", 1.0, 1.0, "km", 333.3, "m"),
            ("m", 0.0, 0.0, "m", 0.0, "m"),
            ("m", 1e30, 1.0, "Qm", 333.3, "Rm"),
            ("m", 1e-30, 1.0, "qm", 0.3333, "qm"),
            ("m", 1.23456789, 1.235, "m", 411.5, "mm"),
            ("m", 0.000999, 999.0, "µm", 333.0, "µm"),
            ("nanometers", 1.0, 1.0, "nm", 333.3, "pm"),
            ("seconds", 1.0, 1.0, "s", 333.3, "ms"),
            ("m", -5.0, -5.0, "m", -1.667, "m"),
            ("dm", 1.0, 100.0, "mm", 33.33, "mm"),
            ("m", 999.99999, 1000.0, "m", 333.3, "m"),
            ("pm", 1.0, 1.0, "pm", 333.3, "fm"),
            ("M", 1.0, 1.0, "M", 333.3, "mM"),
            ("uM", 1.0, 1.0, "µM", 333.3, "nM"),
            ("count", 1.0, 1.0, "count", 333.3, "mcount"),
            ("", 1.0, 1.0, "", 0.3333, ""),
            ("kg", 1.0, 1.0, "kg", 333.3, "g"),
            ("microsecond", 2.0, 2.0, "µs", 666.7, "ns"),
            ("millimeter", 0.1, 100.0, "µm", 33.33, "µm"),
        ];
        for (name, magnitude, expected_mag, expected_name, third_mag, third_name) in cases {
            let mut unit = UnitData::new(name, *magnitude).unwrap();
            assert_eq!(
                unit.magnitude(),
                *expected_mag,
                "magnitude of {magnitude} {name}"
            );
            assert_eq!(unit.name(), *expected_name, "name of {magnitude} {name}");
            unit.multiply(1.0 / 3.0);
            assert_eq!(
                unit.magnitude(),
                *third_mag,
                "magnitude of {magnitude} {name} / 3"
            );
            assert_eq!(unit.name(), *third_name, "name of {magnitude} {name} / 3");
        }
    }

    #[test]
    fn micron_is_micrometer() {
        // pint keeps "micron" as its own unit and prints 1/3 of it as "mµ";
        // this port deliberately treats it as a micrometer.
        let mut unit = UnitData::new("micron", 1.0).unwrap();
        assert_eq!((unit.magnitude(), unit.name()), (1.0, "µm"));
        unit.multiply(1.0 / 3.0);
        assert_eq!((unit.magnitude(), unit.name()), (333.3, "nm"));
        assert_eq!(UnitData::new("microns", 1.0).unwrap().name(), "µm");
    }

    #[test]
    fn unknown_units_are_errors() {
        assert!(matches!(
            UnitData::new("frame", 1.0),
            Err(SimulariumError::Data(_))
        ));
        assert!(UnitData::new("m/s", 1.0).is_err());
    }

    #[test]
    fn multiplying_keeps_full_precision() {
        let mut unit = UnitData::new("nm", 1.0).unwrap();
        unit.multiply(1.0 / 3.0);
        unit.multiply(3.0);
        assert_eq!((unit.magnitude(), unit.name()), (1.0, "nm"));
    }

    #[test]
    fn displays_like_python() {
        assert_eq!(UnitData::new("ns", 1.0).unwrap().to_string(), "ns");
        assert_eq!(UnitData::new("s", 2.0).unwrap().to_string(), "2.0 s");
        assert_eq!(UnitData::new("m", 0.5).unwrap().to_string(), "500.0 mm");
        assert_eq!(UnitData::seconds(), UnitData::new("s", 1.0).unwrap());
        assert_eq!(UnitData::meters(), UnitData::new("meter", 1.0).unwrap());
    }

    // Python: test_from_dict.py::test_unit_data_from_dict
    #[test]
    fn unit_data_from_dict() {
        let from = |dict: Value| UnitData::from_dict(Some(&dict), Some("second"), 3.5).unwrap();
        assert_eq!(
            from(json!({"magnitude": 2.0, "name": "microsecond"})),
            UnitData::new("microsecond", 2.0).unwrap()
        );
        assert_eq!(
            from(json!({"magnitude": 0.1, "name": "millimeter"})),
            UnitData::new("millimeter", 0.1).unwrap()
        );
        assert_eq!(
            from(json!({"name": "microsecond"})),
            UnitData::new("microsecond", 3.5).unwrap()
        );
        assert_eq!(from(json!({})), UnitData::new("second", 3.5).unwrap());
        assert_eq!(
            UnitData::from_dict(None, Some("second"), 3.5).unwrap(),
            UnitData::new("second", 3.5).unwrap()
        );
        assert!(matches!(
            UnitData::from_dict(Some(&json!({})), None, 1.0),
            Err(SimulariumError::MissingData(_))
        ));
    }
}
