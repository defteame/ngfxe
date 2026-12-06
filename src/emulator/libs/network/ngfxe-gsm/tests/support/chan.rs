// SPDX-License-Identifier: MPL-2.0

//! A test channel: seeded random blocks (`ngfxe-testkit`; `NGFXE_TEST_SEED` replays a run), error patterns of a
//! chosen weight on chosen positions, and the exact minimum distance of a terminated, punctured convolutional code,
//! which sets what each channel's code guarantees.

#![allow(dead_code)]

use ngfxe_gsm::coding::Soft;
use ngfxe_gsm::coding::conv::{Conv, Out};
use ngfxe_testkit::Rng;

/// `n` random bits.
pub(crate) fn random_bits(rng: &mut Rng, n: usize) -> Vec<u8> {
    (0..n).map(|_| (rng.u64() & 1) as u8).collect()
}

/// A random block of `bits` bits as octets (the last octet's bits past the block 0).
pub(crate) fn random_block(rng: &mut Rng, bits: usize) -> Vec<u8> {
    let mut o = rng.bytes(bits.div_ceil(8));
    if !bits.is_multiple_of(8) {
        let last = o.len() - 1;
        o[last] &= (1u8 << (bits % 8)) - 1;
    }
    o
}

/// `weight` distinct positions drawn from `allowed`.
pub(crate) fn pick(rng: &mut Rng, allowed: &[usize], weight: usize) -> Vec<usize> {
    assert!(weight <= allowed.len());
    let mut pool = allowed.to_vec();
    let mut out = Vec::with_capacity(weight);
    for _ in 0..weight {
        let i = rng.below(pool.len() as u64) as usize;
        out.push(pool.swap_remove(i));
    }
    out
}

/// A contiguous run of `weight` positions of `allowed`, from a random start.
pub(crate) fn pick_burst(rng: &mut Rng, allowed: &[usize], weight: usize) -> Vec<usize> {
    let start = rng.below((allowed.len() - weight + 1) as u64) as usize;
    allowed[start..start + weight].to_vec()
}

/// Hard bits as certain soft bits.
pub(crate) fn soft(bits: &[u8]) -> Vec<Soft> {
    bits.iter().map(|&b| Soft::from_bit(b)).collect()
}

/// Flips the received bits at `at` (a certain bit becomes the certain opposite).
pub(crate) fn flip(rx: &mut [Soft], at: &[usize]) {
    for &i in at {
        rx[i] = Soft(-rx[i].0);
    }
}

/// The outputs of one step of `code` from state `s` with register input `r`, output j in bit j.
fn branch(code: &Conv, s: usize, r: usize) -> u32 {
    let fb = (s & usize::from(code.feedback)).count_ones() & 1;
    let u = (r as u32) ^ fb;
    let reg = r | (s << 1);
    let mut out = 0u32;
    for (j, o) in code.outs[..usize::from(code.rate)].iter().enumerate() {
        let bit = match *o {
            Out::Sys => u,
            Out::Gen(g) => (reg & usize::from(g)).count_ones() & 1,
        };
        out |= bit << j;
    }
    out
}

/// The minimum distance of the block code a terminated convolutional code makes of `k` information bits, not
/// counting the coded positions in `punctured`: the least weight of a path that leaves state 0 and returns (a
/// codeword with two detours weighs their sum, so one detour is enough). Dynamic programming over every start,
/// pruned at the best weight found.
pub(crate) fn dmin(code: &Conv, k: usize, punctured: &[u16]) -> usize {
    let m = usize::from(code.memory);
    let n = usize::from(code.rate);
    let steps = k + m;
    let states = 1usize << m;
    let mask = states - 1;
    let outs: Vec<u32> = (0..2 * states).map(|i| branch(code, i / 2, i % 2)).collect();
    let mut tx = vec![(1u32 << n) - 1; steps];
    for &p in punctured {
        let p = usize::from(p);
        tx[p / n] &= !(1 << (p % n));
    }
    let weigh = |s: usize, r: usize, step: usize| (outs[2 * s + r] & tx[step]).count_ones() as usize;
    let mut best = usize::MAX;
    for t in 0..k {
        let mut cur = vec![usize::MAX; states];
        cur[1] = weigh(0, 1, t);
        for step in t + 1..steps {
            let mut next = vec![usize::MAX; states];
            let mut alive = false;
            for (s, &w) in cur.iter().enumerate() {
                if w >= best {
                    continue;
                }
                for r in 0..(if step >= k { 1 } else { 2 }) {
                    let ns = ((s << 1) | r) & mask;
                    let ww = w + weigh(s, r, step);
                    if ww >= best {
                        continue;
                    }
                    if ns == 0 {
                        best = ww;
                    } else if ww < next[ns] {
                        next[ns] = ww;
                        alive = true;
                    }
                }
            }
            if !alive {
                break;
            }
            cur = next;
        }
    }
    best
}
