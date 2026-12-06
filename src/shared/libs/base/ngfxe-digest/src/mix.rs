// SPDX-License-Identifier: MPL-2.0

//! SplitMix64 (Steele, Lea and Flood, 2014): [`splitmix64`], the output for a state, a `const fn` so that a
//! counter-keyed draw can be a constant expression; and [`SplitMix64`], the generator that steps its state by the Weyl
//! constant γ and gives that output each step. Not cryptographic: the seeded randomness of the emulator's far ends
//! (the IrDA peer's addresses, the radio channel's noise and bit errors) and the test fixtures, the same on every host.

/// The Weyl constant the state steps by: 2⁶⁴ over the golden ratio, made odd.
const GAMMA: u64 = 0x9E37_79B9_7F4A_7C15;

/// SplitMix64's output for the state `x`: the finaliser's two multiply-xorshift rounds over `x + γ`. A counter-keyed
/// draw is `splitmix64(key)`; [`SplitMix64`] gives `splitmix64(s)` from the state `s` and steps to `s + γ`.
#[must_use]
pub const fn splitmix64(x: u64) -> u64 {
    let mut z = x.wrapping_add(GAMMA);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// The SplitMix64 generator: a 64-bit state, a full period, one output a step. The state is the field, so a machine's
/// saved state holds it as a plain `u64`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct SplitMix64(pub u64);

impl SplitMix64 {
    /// The next 64 bits.
    pub const fn next_u64(&mut self) -> u64 {
        let z = splitmix64(self.0);
        self.0 = self.0.wrapping_add(GAMMA);
        z
    }

    /// The next 32 bits: the high half of the next 64.
    pub const fn next_u32(&mut self) -> u32 {
        (self.next_u64() >> 32) as u32
    }
}

#[cfg(test)]
mod tests {
    use super::{SplitMix64, splitmix64};

    /// The algorithm's first outputs for the seeds 0 and 1234567, the published reference values.
    #[test]
    fn the_reference_sequences() {
        let mut g = SplitMix64(0);
        let got: [u64; 4] = core::array::from_fn(|_| g.next_u64());
        assert_eq!(
            got,
            [
                0xE220_A839_7B1D_CDAF,
                0x6E78_9E6A_A1B9_65F4,
                0x06C4_5D18_8009_454F,
                0xF88B_B8A8_724C_81EC
            ]
        );
        let mut g = SplitMix64(1_234_567);
        let got: [u64; 3] = core::array::from_fn(|_| g.next_u64());
        assert_eq!(
            got,
            [
                6_457_827_717_110_365_317,
                3_203_168_211_198_807_973,
                9_817_491_932_198_370_423
            ]
        );
    }

    /// The generator's output from state `s` is `splitmix64(s)`, and the high half is the 32-bit draw.
    #[test]
    fn the_generator_steps_the_finaliser() {
        const AT_7: u64 = splitmix64(7);
        let mut g = SplitMix64(7);
        assert_eq!(g.next_u64(), AT_7);
        assert_eq!(g, SplitMix64(7u64.wrapping_add(super::GAMMA)));
        let next = splitmix64(g.0);
        assert_eq!(g.next_u32(), (next >> 32) as u32);
    }
}
