# NOTICE

This crate is a Rust port of the Python package
[simularium/simulariumio](https://github.com/simularium/simulariumio)
(Copyright Allen Institute), made from upstream commit `2ba5cbc`.

The upstream project is licensed under the Apache License, Version 2.0; this
port is distributed under the same license (see `LICENSE`, copied unchanged
from upstream). The files under `tests/data/` are copied from, or generated
with, the upstream package and its test data.

The code was translated to Rust and restructured (no numpy/pandas/pint, no file
access); the crate-level documentation in `src/lib.rs` lists the deliberate
behaviour differences.
