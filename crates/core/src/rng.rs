//! A tiny deterministic pseudo-random number generator (xorshift32).
//!
//! Why hand-roll this instead of using the popular `rand` crate? Two reasons:
//! 1. The same seed must give the same trajectory on every target, so the CLI,
//!    the desktop app and the browser can be compared against each other.
//! 2. `rand` asks the operating system for entropy, and a browser's WASM
//!    sandbox has no operating system. It can be made to work, but a hello
//!    world should not start with that detour.

/// A struct is a plain record of fields, like a TS interface plus its data.
/// This field is private (no `pub`), so only code in this file can touch it.
pub struct Rng {
    state: u32, // unsigned 32-bit integer. Rust has no generic "number" type.
}

/// `impl` blocks attach functions to a type; this is where "methods" live.
impl Rng {
    /// By convention the constructor is an associated function called `new`
    /// (Rust has no `constructor` keyword). `Self` is an alias for `Rng`.
    pub fn new(seed: u32) -> Self {
        // Scramble the seed so that small seeds (1, 2, 3...) still start far
        // apart. `wrapping_mul` multiplies and lets the result overflow
        // silently; plain `*` would panic on overflow in debug builds.
        let scrambled = seed.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
        // xorshift must never have an all-zero state, or it stays zero forever.
        // `if` is an expression in Rust: it produces a value, like a ternary.
        let state = if scrambled == 0 {
            0xDEAD_BEEF
        } else {
            scrambled
        };
        Self { state } // last expression without `;` is the return value
    }

    /// `&mut self` means "this method needs exclusive, mutable access to the
    /// value". Rust makes mutation explicit in the signature; a method taking
    /// `&self` is guaranteed not to change the struct.
    pub fn next_u32(&mut self) -> u32 {
        let mut x = self.state; // variables are immutable unless marked `mut`
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.state = x;
        x
    }

    /// A float in the half-open range `[0, 1)`.
    pub fn next_f32(&mut self) -> f32 {
        // `as` converts between number types. Conversions are never implicit.
        // Keep the top 24 bits: that is all the precision an f32 can hold.
        (self.next_u32() >> 8) as f32 / (1u32 << 24) as f32
    }

    /// A float in `[low, high)`.
    pub fn range(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.next_f32()
    }
}

// Unit tests live next to the code they test. `#[cfg(test)]` means "only
// compile this module when running `cargo test`", so tests add nothing to the
// shipped binary.
#[cfg(test)]
mod tests {
    use super::*; // bring everything from the parent module into scope

    #[test]
    fn same_seed_gives_same_sequence() {
        let mut a = Rng::new(42);
        let mut b = Rng::new(42);
        for _ in 0..100 {
            assert_eq!(a.next_u32(), b.next_u32());
        }
    }

    #[test]
    fn floats_stay_in_range() {
        let mut rng = Rng::new(7);
        for _ in 0..10_000 {
            let value = rng.range(-5.0, 5.0);
            assert!((-5.0..5.0).contains(&value), "{value} escaped the range");
        }
    }
}
