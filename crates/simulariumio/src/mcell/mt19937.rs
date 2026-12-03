//! The Mersenne Twister random number generator (MT19937), as used by
//! numpy's legacy `numpy.random.seed()` / `numpy.random.random()`.
//!
//! The Python MCell converter gives surface molecules a random rotation with
//! `numpy.random.random`. A library that must behave the same on every
//! platform (and in WebAssembly, where there is no operating system to ask
//! for randomness) cannot do that, so this is the same generator, started
//! from a seed the caller chooses. The algorithm is public domain (Matsumoto
//! and Nishimura, 1997); the constants below are part of its definition.

/// Size of the generator's state, in 32-bit words.
const N: usize = 624;
/// Offset of the word each new word is mixed with.
const M: usize = 397;

/// A seeded MT19937 generator.
pub(crate) struct Mt19937 {
    state: [u32; N],
    /// Index of the next unused word of `state`; `N` = all used, refill.
    index: usize,
}

impl Mt19937 {
    /// Same starting state as `numpy.random.seed(seed)` for an integer seed.
    pub(crate) fn new(seed: u32) -> Self {
        let mut state = [0u32; N];
        state[0] = seed;
        for i in 1..N {
            let previous = state[i - 1];
            // `wrapping_mul` / `wrapping_add`: arithmetic modulo 2^32. Plain
            // `*` and `+` would panic on overflow in debug builds; the
            // algorithm relies on the overflow being discarded.
            state[i] = 1_812_433_253u32
                .wrapping_mul(previous ^ (previous >> 30))
                .wrapping_add(i as u32);
        }
        Self { state, index: N }
    }

    /// Replaces the whole state with the next 624 words.
    fn refill(&mut self) {
        for i in 0..N {
            // the top bit of this word joined with the low 31 bits of the next
            let joined = (self.state[i] & 0x8000_0000) | (self.state[(i + 1) % N] & 0x7fff_ffff);
            let mut next = self.state[(i + M) % N] ^ (joined >> 1);
            if joined & 1 == 1 {
                next ^= 0x9908_b0df;
            }
            self.state[i] = next;
        }
        self.index = 0;
    }

    /// The next 32 random bits.
    fn next_u32(&mut self) -> u32 {
        if self.index >= N {
            self.refill();
        }
        let mut y = self.state[self.index];
        self.index += 1;
        // "tempering": scrambles the bits of the state word
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c_5680;
        y ^= (y << 15) & 0xefc6_0000;
        y ^ (y >> 18)
    }

    /// A random float in `[0, 1)` with 53 random bits, built from two 32-bit
    /// draws exactly like numpy's `random()`.
    pub(crate) fn next_f64(&mut self) -> f64 {
        let high = f64::from(self.next_u32() >> 5); // 27 bits
        let low = f64::from(self.next_u32() >> 6); // 26 bits
        (high * 67_108_864.0 + low) / 9_007_199_254_740_992.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_the_reference_implementation_and_numpy() {
        // The reference C code's first output for its default seed 5489.
        assert_eq!(Mt19937::new(5489).next_u32(), 3_499_211_612);
        // np.random.seed(0); np.random.random(3)
        let mut generator = Mt19937::new(0);
        assert_eq!(generator.next_f64(), 0.5488135039273248);
        assert_eq!(generator.next_f64(), 0.7151893663724195);
        assert_eq!(generator.next_f64(), 0.6027633760716439);
        // np.random.seed(12345); np.random.random(1000)[-1]
        // (2000 draws of 32 bits: the state was refilled three times)
        let mut generator = Mt19937::new(12345);
        let mut last = 0.0;
        for _ in 0..1000 {
            last = generator.next_f64();
        }
        assert_eq!(last, 0.30860519994571);
    }
}
