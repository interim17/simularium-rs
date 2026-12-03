//! This crate's error type.

use simulariumio::SimulariumError;
use std::fmt;

/// What can go wrong at this layer: either the request itself was malformed,
/// or the conversion library reported a problem.
#[derive(Debug, Clone, PartialEq)]
pub enum CoreError {
    /// The request named an engine that is not registered.
    UnknownEngine(String),
    /// Something else about the request is wrong (the message says what).
    BadRequest(String),
    /// The conversion library failed. Wrapping the original error (instead of
    /// copying its text) keeps its variant available to callers.
    Conversion(SimulariumError),
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CoreError::UnknownEngine(id) => write!(f, "unknown engine '{id}'"),
            CoreError::BadRequest(message) => write!(f, "{message}"),
            // `{error}` uses the inner error's own Display implementation.
            CoreError::Conversion(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for CoreError {}

/// `From` is the conversion trait behind the `?` operator. With this in place,
/// a function returning `Result<_, CoreError>` can use `?` on any
/// `Result<_, SimulariumError>`: the error is wrapped automatically.
impl From<SimulariumError> for CoreError {
    fn from(error: SimulariumError) -> Self {
        CoreError::Conversion(error)
    }
}
