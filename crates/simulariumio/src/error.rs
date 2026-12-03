//! The crate's error type (Python: `simulariumio/exceptions.py`).
//!
//! Python signals failure by raising one of four exception classes. Rust has
//! no exceptions: a function that can fail returns `Result<T, E>`, and here
//! `E` is always [`SimulariumError`], one enum with a variant per Python class.

use std::fmt;

/// Everything that can go wrong in this crate.
///
/// A Rust `enum` is a tagged union, like a TypeScript discriminated union
/// (`{ kind: "missingData", fieldName: string } | ...`). Each variant carries a
/// `String` describing the problem; the variant itself says which *kind* of
/// problem it is, so a caller can `match` on it (e.g. show "check your input
/// file" for `InputData` but "this is a bug" for `Data`).
#[derive(Debug, Clone, PartialEq)]
pub enum SimulariumError {
    /// The requested plot type is not one this crate can produce
    /// (Python: `UnsupportedPlotTypeError`).
    UnsupportedPlotType(String),
    /// The data provided is missing a field needed to parse it
    /// (Python: `MissingDataError`).
    MissingData(String),
    /// Something is wrong with the data provided, for example mismatched
    /// array sizes or an invalid color (Python: `DataError`).
    Data(String),
    /// An input file could not be read or parsed (Python: `InputDataError`).
    InputData(String),
}

impl SimulariumError {
    // Small constructor helpers so call sites read `SimulariumError::data("...")`
    // or `SimulariumError::data(format!(...))`.
    //
    // `impl Into<String>` means "any type that can be converted into a String":
    // both a `&str` literal and an owned `String` qualify, so callers don't have
    // to write `.to_string()` everywhere.

    /// Builds a [`SimulariumError::Data`].
    pub fn data(issue: impl Into<String>) -> Self {
        Self::Data(issue.into())
    }

    /// Builds a [`SimulariumError::InputData`].
    pub fn input(issue: impl Into<String>) -> Self {
        Self::InputData(issue.into())
    }

    /// Builds a [`SimulariumError::MissingData`].
    pub fn missing(field_name: impl Into<String>) -> Self {
        Self::MissingData(field_name.into())
    }
}

/// `Display` is the trait behind `{}` formatting and `.to_string()`.
/// The messages are the same as the Python exceptions' `__str__`.
impl fmt::Display for SimulariumError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedPlotType(plot_type) => write!(
                f,
                "simulariumio does not support this plot type: '{plot_type}'."
            ),
            Self::MissingData(field_name) => write!(f, "Missing data: '{field_name}'."),
            Self::Data(issue) => write!(f, "Problem with Data: '{issue}'."),
            Self::InputData(issue) => write!(f, "Problem with input file: {issue}."),
        }
    }
}

/// Marks the type as a standard error so it works with `?`, `Box<dyn Error>`,
/// `anyhow` and friends. The trait has no required methods; `Debug` + `Display`
/// are all it needs.
impl std::error::Error for SimulariumError {}

/// Shorthand used throughout the crate: `Result<T>` means
/// `Result<T, SimulariumError>`. (A type alias with a default, like
/// `type Result<T> = Either<T, SimulariumError>` in TS terms.)
pub type Result<T> = std::result::Result<T, SimulariumError>;
