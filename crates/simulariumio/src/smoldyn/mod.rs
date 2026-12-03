//! Converter for [Smoldyn](http://www.smoldyn.org) output
//! (Python: the `simulariumio.smoldyn` package).
//!
//! This module is the reference for how an engine converter is laid out:
//! `<engine>_data.rs` holds the typed input, `<engine>_converter.rs` the
//! parsing and the [`Converter`](crate::Converter) implementation.

mod smoldyn_converter;
mod smoldyn_data;

pub use smoldyn_converter::SmoldynConverter;
pub use smoldyn_data::SmoldynData;
