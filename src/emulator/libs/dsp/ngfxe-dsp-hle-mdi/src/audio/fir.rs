// SPDX-License-Identifier: MPL-2.0

//! Family A's audio server's two FIRs around the frequency-domain block: stage 1 (`0x866B9B` on 04.08), 23 taps, and
//! stage 2 (`0x866CE9`), 16 taps — each product doubled and every sum saturated to 32 bits (`SATD`, `FRCT`, M40 clear),
//! `c[k]` against `x[n − k]`; stage 1 stores `HI(AC << shift)`, stage 2 `rnd(HI(saturate(AC << 1)))` **\[C\]**: bit for
//! bit (67,200 of 67,200 words each on both builds), and the whole chain (462 of 462 slices). Their coefficients are
//! the DSP image's own, copied at their set-ups (stage 1's by the audio mode, with the shift `15 − c[23]` from its 24th
//! word, `0x8468AB`; stage 2's at the synthesiser's open, `0x833BFB`), their histories cleared there.

use crate::c55x::{hi16, rnd, sat32};

/// Stage 1's taps.
pub const TAPS1: usize = 23;
/// The words stage 1's set-up copies: the taps and the shift's word.
pub const WORDS1: usize = 24;
/// Stage 2's taps.
pub const TAPS2: usize = 16;

/// A FIR stage: its coefficients and the last `taps − 1` inputs before the slice, oldest first.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Fir<const T: usize, const H: usize> {
    /// The coefficients.
    pub c: [i16; T],
    /// The history.
    pub hist: [i16; H],
    /// Stage 1's shift (its store `HI(AC << shift)`); stage 2 stores `rnd(HI(sat(AC << 1)))`.
    pub shift: u8,
    /// Stage 2's store.
    pub round: bool,
}

/// Stage 1.
pub type Stage1 = Fir<TAPS1, { TAPS1 - 1 }>;
/// Stage 2.
pub type Stage2 = Fir<TAPS2, { TAPS2 - 1 }>;

impl<const T: usize, const H: usize> Default for Fir<T, H> {
    fn default() -> Fir<T, H> {
        Fir {
            c: [0; T],
            hist: [0; H],
            shift: 0,
            round: false,
        }
    }
}

impl<const T: usize, const H: usize> Fir<T, H> {
    /// The stage on a slice, in place.
    pub fn run(&mut self, x: &mut [i16]) {
        let n = x.len();
        let mut all = [0i16; 256];
        all[..H].copy_from_slice(&self.hist);
        all[H..H + n].copy_from_slice(x);
        for (i, y) in x.iter_mut().enumerate() {
            let mut acc = 0i64;
            for (k, &ck) in self.c.iter().enumerate() {
                let v = all[H + i - k];
                acc = sat32(acc + 2 * i64::from(ck) * i64::from(v));
            }
            *y = if self.round {
                hi16(rnd(sat32(acc << 1)))
            } else {
                hi16(sat32(acc << (self.shift & 0xF)))
            };
        }
        self.hist.copy_from_slice(&all[n..n + H]);
    }
}
