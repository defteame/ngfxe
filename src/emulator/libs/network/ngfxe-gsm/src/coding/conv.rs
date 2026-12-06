// SPDX-License-Identifier: MPL-2.0

//! The convolutional codes of 45.003, their puncturing, and a hard-decision Viterbi decoder.
//!
//! **Codes.** Each has rate 1/n and memory m (constraint length m + 1), in the clauses' notation: Annex B's generators
//! G0…G6, either feed-forward (`c(2k) = u(k) + u(k−3) + u(k−4)`, §3.1.2.2) or AMR's recursive systematic form
//! (`G1/G3`: r(k) = u(k) + r(k−1) + … over the denominator's taps, output G1 taken on r, `G3/G3 = 1` the input itself,
//! §3.9.4.4). A feed-forward code is the recursive form with [`Conv::feedback`] 0: its register holds u.
//!
//! **Termination.** Every block ends in the zero state: m tail bits u(k) = 0 for a feed-forward code (§4.1.2 b), m
//! steps with r(k) = 0 for a recursive one (§3.9.4.4 "for termination of the coder"). Both set the register input to
//! 0, so [`Conv::encode`] takes the information bits only and adds the m steps.
//!
//! **Decoding** is maximum likelihood on hard decisions **\[S\]**: Viterbi over the terminated trellis, the branch
//! metric the number of non-erased received bits that disagree with the branch's output, a tie going to the
//! predecessor whose oldest register bit is 0.

use super::{Soft, mismatches};

/// A generator from its exponents: `g(&[0, 3, 4])` is 1 + D^3 + D^4.
const fn g(exponents: &[u8]) -> u8 {
    let mut p = 0u8;
    let mut i = 0;
    while i < exponents.len() {
        p |= 1 << exponents[i];
        i += 1;
    }
    p
}

/// G0 = 1 + D^3 + D^4 (45.003 Annex B).
pub const G0: u8 = g(&[0, 3, 4]);
/// G1 = 1 + D + D^3 + D^4.
pub const G1: u8 = g(&[0, 1, 3, 4]);
/// G2 = 1 + D^2 + D^4.
pub const G2: u8 = g(&[0, 2, 4]);
/// G3 = 1 + D + D^2 + D^3 + D^4.
pub const G3: u8 = g(&[0, 1, 2, 3, 4]);
/// G4 = 1 + D^2 + D^3 + D^5 + D^6.
pub const G4: u8 = g(&[0, 2, 3, 5, 6]);
/// G5 = 1 + D + D^4 + D^6.
pub const G5: u8 = g(&[0, 1, 4, 6]);
/// G6 = 1 + D + D^2 + D^3 + D^4 + D^6.
pub const G6: u8 = g(&[0, 1, 2, 3, 4, 6]);

/// One output of a convolutional code.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Out {
    /// The input bit u(k) itself: a recursive code's `G/G = 1` output.
    Sys,
    /// The register's parity under a generator (bit i the coefficient of D^i, taken on r(k−i)).
    Gen(u8),
}

/// A binary convolutional code of rate 1/n and memory m.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Conv {
    /// m: 4 or 6 here; at most 6, as the decoder keeps one decision bit per state in a `u64`.
    pub memory: u8,
    /// A recursive code's feedback taps D^1..D^m (bit i−1 for D^i): r(k) = u(k) + Σ r(k−i). 0 for a feed-forward
    /// code.
    pub feedback: u8,
    /// n: outputs per step (at most 5).
    pub rate: u8,
    /// A step's outputs in the clause's order; entries past n are unused.
    pub outs: [Out; 5],
}

impl Conv {
    /// A feed-forward code; output j, c(nk+j), is taken with generator `outs[j]`.
    #[must_use]
    pub const fn forward<const N: usize>(memory: u8, outs: [Out; N]) -> Conv {
        Conv::build(memory, 0, outs)
    }

    /// A recursive systematic code with denominator `den` (its D^0 term must be 1): the clause's `Gj/den` outputs
    /// are `Gen(Gj)`, its `den/den = 1` outputs `Sys`.
    #[must_use]
    pub const fn recursive<const N: usize>(memory: u8, den: u8, outs: [Out; N]) -> Conv {
        Conv::build(memory, den >> 1, outs)
    }

    const fn build<const N: usize>(memory: u8, feedback: u8, outs: [Out; N]) -> Conv {
        let mut all = [Out::Sys; 5];
        let mut i = 0;
        while i < N {
            all[i] = outs[i];
            i += 1;
        }
        Conv {
            memory,
            feedback,
            rate: N as u8,
            outs: all,
        }
    }

    /// The number of coded bits a block of `k` information bits gives: n × (k + m).
    #[must_use]
    pub const fn coded_len(&self, k: usize) -> usize {
        self.rate as usize * (k + self.memory as usize)
    }

    /// One step from state `s` (bit i−1 = r(k−i)) with register input `r` = r(k): the input bit u(k) that gives it,
    /// and the outputs (output j in bit j).
    const fn branch(&self, s: u32, r: u32) -> (u8, u8) {
        let u = (r ^ parity(s & self.feedback as u32)) as u8;
        let reg = r | (s << 1);
        let mut out = 0u8;
        let mut j = 0;
        while j < self.rate as usize {
            let bit = match self.outs[j] {
                Out::Sys => u,
                Out::Gen(g) => parity(reg & g as u32) as u8,
            };
            out |= bit << j;
            j += 1;
        }
        (u, out)
    }

    /// Encodes the information bits `u` and the m termination steps into `c` (n × (u.len() + m) bits): C(nk + j)
    /// is output j of step k.
    ///
    /// # Panics
    ///
    /// If `c` is not [`Conv::coded_len`]`(u.len())` bits long.
    pub fn encode(&self, u: &[u8], c: &mut [u8]) {
        let m = usize::from(self.memory);
        let n = usize::from(self.rate);
        assert_eq!(
            c.len(),
            self.coded_len(u.len()),
            "coded bits of {} information bits",
            u.len()
        );
        let mask = (1u32 << m) - 1;
        let mut s = 0u32;
        for k in 0..u.len() + m {
            let r = match u.get(k) {
                Some(&b) => u32::from(b & 1) ^ parity(s & u32::from(self.feedback)),
                None => 0, // termination: the register input is 0
            };
            let (_, out) = self.branch(s, r);
            for j in 0..n {
                c[k * n + j] = (out >> j) & 1;
            }
            s = (r | (s << 1)) & mask;
        }
    }

    /// Decodes `rx` (n × (u.len() + m) received bits, punctured bits erased) into the information bits `u` by Viterbi
    /// over the trellis from and to state 0. Returns the path metric: how many non-erased received bits disagree with
    /// the decoded codeword.
    ///
    /// # Panics
    ///
    /// If `rx` is not [`Conv::coded_len`]`(u.len())` bits long, or the block is longer than [`MAX_STEPS`] steps.
    pub fn decode(&self, rx: &[Soft], u: &mut [u8]) -> u16 {
        const INF: u32 = u32::MAX / 4;
        let m = usize::from(self.memory);
        let n = usize::from(self.rate);
        let steps = u.len() + m;
        assert!(steps <= MAX_STEPS, "a block of {steps} steps");
        assert_eq!(
            rx.len(),
            self.coded_len(u.len()),
            "received bits of {} information bits",
            u.len()
        );
        let states = 1usize << m;
        let top = m - 1;

        // every branch's outputs, (state, r) at 2·state + r
        let mut outs = [0u8; 128];
        for s in 0..states {
            for r in 0..2 {
                outs[2 * s + r] = self.branch(s as u32, r as u32).1;
            }
        }

        let mut metric = [INF; 64];
        metric[0] = 0;
        let mut decisions = [0u64; MAX_STEPS];
        for (k, dec) in decisions.iter_mut().enumerate().take(steps) {
            // the cost of every output pattern against this step's received bits
            let rxk = &rx[k * n..k * n + n];
            let mut cost = [0u32; 32];
            for (pat, c) in cost.iter_mut().enumerate().take(1 << n) {
                *c = mismatches(rxk, (0..n).map(|j| ((pat >> j) & 1) as u8)) as u32;
            }
            let forced = k >= u.len();
            let mut next = [INF; 64];
            for (s2, nx) in next.iter_mut().enumerate().take(states) {
                let r = s2 & 1;
                if forced && r == 1 {
                    continue; // termination: r(k) = 0
                }
                let p0 = s2 >> 1;
                let p1 = p0 | (1 << top);
                let m0 = metric[p0] + cost[usize::from(outs[2 * p0 + r])];
                let m1 = metric[p1] + cost[usize::from(outs[2 * p1 + r])];
                if m1 < m0 {
                    *nx = m1;
                    *dec |= 1 << s2;
                } else {
                    *nx = m0;
                }
            }
            metric = next;
        }

        // trace back from state 0
        let mut s2 = 0usize;
        for k in (0..steps).rev() {
            let r = (s2 & 1) as u32;
            let p = (s2 >> 1) | ((((decisions[k] >> s2) & 1) as usize) << top);
            if k < u.len() {
                u[k] = self.branch(p as u32, r).0;
            }
            s2 = p;
        }
        metric[0].min(u32::from(u16::MAX)) as u16
    }
}

/// The most trellis steps [`Conv::decode`] takes. The longest block here is CS-3's: 334 information bits and 4 tail
/// steps (§5.1.3.2).
pub const MAX_STEPS: usize = 400;

/// The parity of a word.
const fn parity(x: u32) -> u32 {
    x.count_ones() & 1
}

/// The rate-1/2 code of TCH/FS, TCH/EFS, the control channels, SCH, RACH and PDTCH CS-1…CS-3: G0, G1
/// (§3.1.2.2, §4.1.3, §4.6.1, §4.7, §5.1.2.3).
pub const HALF: Conv = Conv::forward(4, [Out::Gen(G0), Out::Gen(G1)]);

/// TCH/AFS12.2: G0/G0 = 1, G1/G0 (§3.9.4.4).
pub const AFS12_2: Conv = Conv::recursive(4, G0, [Out::Sys, Out::Gen(G1)]);
/// TCH/AFS10.2 and TCH/AFS7.4: G1/G3, G2/G3, G3/G3 = 1 (§3.9.4.4).
pub const AFS10_2: Conv = Conv::recursive(4, G3, [Out::Gen(G1), Out::Gen(G2), Out::Sys]);
/// TCH/AFS7.95: G4/G4 = 1, G5/G4, G6/G4 (§3.9.4.4).
pub const AFS7_95: Conv = Conv::recursive(6, G4, [Out::Sys, Out::Gen(G5), Out::Gen(G6)]);
/// TCH/AFS7.4: G1/G3, G2/G3, G3/G3 = 1, the code of [`AFS10_2`] (§3.9.4.4).
pub const AFS7_4: Conv = AFS10_2;
/// TCH/AFS6.7, and the SID_UPDATE and RATSCCH frames: G1/G3, G2/G3, G3/G3, G3/G3 (§3.9.4.4, §3.9.1.2 b,
/// §3.9.5.2 b).
pub const AFS6_7: Conv = Conv::recursive(4, G3, [Out::Gen(G1), Out::Gen(G2), Out::Sys, Out::Sys]);
/// TCH/AFS5.9: G4/G6, G5/G6, G6/G6, G6/G6 (§3.9.4.4).
pub const AFS5_9: Conv = Conv::recursive(6, G6, [Out::Gen(G4), Out::Gen(G5), Out::Sys, Out::Sys]);
/// TCH/AFS5.15: G1/G3, G1/G3, G2/G3, G3/G3, G3/G3 (§3.9.4.4).
pub const AFS5_15: Conv = Conv::recursive(4, G3, [Out::Gen(G1), Out::Gen(G1), Out::Gen(G2), Out::Sys, Out::Sys]);
/// TCH/AFS4.75: G4/G6, G4/G6, G5/G6, G6/G6, G6/G6 (§3.9.4.4).
pub const AFS4_75: Conv = Conv::recursive(6, G6, [Out::Gen(G4), Out::Gen(G4), Out::Gen(G5), Out::Sys, Out::Sys]);

/// Copies `full` without the positions `gone` (ascending, as the clauses list them) into `out`: the transmitted
/// block P(0..).
///
/// # Panics
///
/// If `out` is not `full.len() − gone.len()` bits long.
pub fn puncture(full: &[u8], gone: &[u16], out: &mut [u8]) {
    assert_eq!(out.len() + gone.len(), full.len(), "a punctured block's length");
    debug_assert!(gone.windows(2).all(|w| w[0] < w[1]), "puncturing positions must ascend");
    let mut next = gone.iter().peekable();
    let mut o = 0;
    for (k, &b) in full.iter().enumerate() {
        if next.peek().is_some_and(|&&x| usize::from(x) == k) {
            next.next();
            continue;
        }
        out[o] = b;
        o += 1;
    }
}

/// The inverse of [`puncture`] for received bits: `rx` into `full`, with an erasure at every position in `gone`.
///
/// # Panics
///
/// If `rx` is not `full.len() − gone.len()` bits long.
pub fn depuncture(rx: &[Soft], gone: &[u16], full: &mut [Soft]) {
    assert_eq!(rx.len() + gone.len(), full.len(), "a punctured block's length");
    let mut next = gone.iter().peekable();
    let mut it = rx.iter();
    for (k, f) in full.iter_mut().enumerate() {
        if next.peek().is_some_and(|&&x| usize::from(x) == k) {
            next.next();
            *f = Soft::ERASED;
        } else {
            *f = it.next().copied().unwrap_or(Soft::ERASED);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::soft;
    use super::*;

    /// §3.1.2.2 written out: c(2k) = u(k) + u(k−3) + u(k−4), c(2k+1) = u(k) + u(k−1) + u(k−3) + u(k−4).
    #[test]
    fn the_half_rate_code_is_the_clause() {
        let u = [1u8, 0, 1, 1, 0, 0, 1, 0, 1, 1, 1, 0];
        let mut c = [0u8; 32];
        HALF.encode(&u, &mut c);
        let at = |k: isize| {
            if k < 0 || k as usize >= u.len() {
                0
            } else {
                u[k as usize]
            }
        };
        for k in 0..16isize {
            assert_eq!(c[2 * k as usize], at(k) ^ at(k - 3) ^ at(k - 4), "c({})", 2 * k);
            assert_eq!(
                c[2 * k as usize + 1],
                at(k) ^ at(k - 1) ^ at(k - 3) ^ at(k - 4),
                "c({})",
                2 * k + 1
            );
        }
    }

    #[test]
    fn a_clean_block_decodes_at_distance_zero() {
        for code in [HALF, AFS12_2, AFS10_2, AFS7_95, AFS6_7, AFS5_9, AFS5_15, AFS4_75] {
            let u: [u8; 40] = core::array::from_fn(|k| ((k * 7 + k / 3) % 3 == 0) as u8);
            let mut c = [0u8; 230];
            let c = &mut c[..code.coded_len(u.len())];
            code.encode(&u, c);
            let mut rx = [Soft::ERASED; 230];
            for (r, &b) in rx.iter_mut().zip(c.iter()) {
                *r = Soft::from_bit(b);
            }
            let mut back = [0u8; 40];
            assert_eq!(code.decode(&rx[..c.len()], &mut back), 0);
            assert_eq!(back, u);
        }
    }

    #[test]
    fn puncturing_round_trips() {
        let full: [u8; 12] = core::array::from_fn(|k| (k % 3 == 1) as u8);
        let gone = [0u16, 4, 5, 11];
        let mut out = [0u8; 8];
        puncture(&full, &gone, &mut out);
        // full is 0,1,0,0,1,0,0,1,0,0,1,0; positions 1, 2, 3, 6, 7, 8, 9, 10 remain
        assert_eq!(out, [1, 0, 0, 0, 1, 0, 0, 1]);
        let mut back = [Soft::ONE; 12];
        depuncture(&soft(&out), &gone, &mut back);
        for (k, b) in back.iter().enumerate() {
            if gone.contains(&(k as u16)) {
                assert_eq!(*b, Soft::ERASED);
            } else {
                assert_eq!(b.hard(), Some(full[k]));
            }
        }
    }
}
