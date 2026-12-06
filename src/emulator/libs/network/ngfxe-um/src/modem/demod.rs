// SPDX-License-Identifier: MPL-2.0

//! A reference GMSK receiver, for the tests of the modulator and the channel model, and for the network hearing a
//! handset that modulates its own bursts (`ngfxe-bts`'s `uplink`). It models no handset's receiver: that is the
//! handset's DSP code, and 45.005 specifies receivers by performance only.
//!
//! **The linearised signal** \[D\]. Sampled at bit k's instant and derotated by (−j)^k, a GMSK signal is close to a
//! real ±1 sequence s_k = (−1)^(d_k) through a short complex channel: the flips of 45.004's differential encoding
//! telescope, so the phase at bit k holds (−1)^(d_k) times a constant, and the Gaussian pulse's tails leak into the
//! neighbours (Laurent's first pulse; the second, a few percent, is left as noise). Bit k's instant is t' = kT + T/2:
//! 45.004 centres bit k's frequency pulse on kT (§2.5), and the linearised pulse of a bit peaks where its phase
//! change is complete, half a symbol later.
//!
//! **The receiver.**
//! 1. A box filter one symbol long centred on each bit's instant (`osr` + 1 samples, the ends at half weight), then
//!    one sample a symbol: the noise per symbol falls by about `osr`.
//! 2. Timing: for every sample offset within ±`search` symbols of the nominal one, a least-squares estimate of
//!    [`TAPS`] symbol-spaced taps on the burst's [`Kind::training`] span; the offset whose centre tap holds the most
//!    energy wins (all the taps' energy would not tell offsets a symbol apart). The estimate is exact: the normal
//!    equations solved by Cramer's rule with fraction-free (Bareiss) determinants over `i128`.
//! 3. Viterbi MLSE over 2^(TAPS−1) states, with the known bits forced (tail bits, training sequence, the modulator's
//!    dummy 1s outside the burst).
//! 4. Decision-directed: the taps estimated again over the whole burst from step 3's decisions (about 148
//!    observations instead of a normal burst's 22, so the estimate's noise falls from about 0.9 to 0.15 dB \[D: L/N of
//!    the noise for L taps from N observations\]), then the sequence again.
//! 5. The fit: the decided burst's residual against the estimate, as a signal-to-noise ratio ([`Received::snr_cdb`]).
//!
//! **Limits** \[C: this crate's tests and measurements at 4 samples a symbol\]. Hard decisions only. A channel of
//! [`TAPS`] symbol-spaced taps: a second path 4.3 dB down is equalised to three symbols' delay, and loses bits at
//! four. Timing to one sample. No frequency tracking: an offset turns the channel over the burst; a clean burst
//! decodes whole to ±300 Hz, loses up to 3 of its 148 bits at ±400 Hz and a fifth at ±1 kHz (the frequency correction
//! burst is read for its tone instead, [`tone_hz`]). About 0.3 dB from the matched-filter bound at a raw error rate
//! of 3·10⁻⁴, and 0.8 dB (2 samples a symbol) to 1.3 dB (4) at 10⁻¹, better at 2 because the box then spans 1.5
//! symbols.

use core::ops::Range;

use super::gmsk::TAU_PER_SYMBOL;
use crate::burst::{BITS, Kind};
use crate::fixed::{self, Cplx};
use crate::iq::{Iq, IqFormat};

/// The symbol-spaced channel taps the receiver models (odd: centred on the bit).
pub const TAPS: usize = 5;
/// Taps before and after the centre.
const D: usize = TAPS / 2;
/// Trellis states: the last TAPS − 1 symbols.
const STATES: usize = 1 << (TAPS - 1);
/// Half a symbol, in τ: bit 0's instant after t' = 0.
const HALF_SYMBOL: i32 = TAU_PER_SYMBOL / 2;
/// The low 32 bits.
const M32: u64 = 0xFFFF_FFFF;

// The 128-bit arithmetic below is exact and runs on every uplink burst of a call. In wasm a 128-bit product or
// quotient is a library call (`__multi3`, `__divti3`), so when the operands fit 64 bits a product is built from four
// 32 × 32-bit ones and a quotient is a 64-bit division; on a 64-bit native host such a product is one widening
// multiply. The numbers are the same on every path.

/// `x²`, exactly: one widening 64 × 64-bit product when |x| < 2^63 on a 64-bit native host, from 32-bit halves when
/// |x| < 2^64, else the 128-bit product (a square past `i128` wraps as `x * x` does in a release build).
#[inline]
fn sq(x: i128) -> i128 {
    #[cfg(all(target_pointer_width = "64", not(target_family = "wasm")))]
    if let Ok(a) = i64::try_from(x) {
        return i128::from(a) * i128::from(a);
    }
    match u64::try_from(x.unsigned_abs()) {
        Ok(a) => {
            let (hi, lo) = (a >> 32, a & M32);
            ((u128::from(hi * hi) << 64) + (u128::from(hi * lo) << 33) + u128::from(lo * lo)) as i128
        }
        Err(_) => x.wrapping_mul(x),
    }
}

/// `a · b`, exactly: when both fit 64 bits, one widening product on a 64-bit native host and from 32-bit halves
/// elsewhere; else the 128-bit product.
#[inline]
fn mul(a: i128, b: i128) -> i128 {
    match (i64::try_from(a), i64::try_from(b)) {
        #[cfg(all(target_pointer_width = "64", not(target_family = "wasm")))]
        (Ok(x), Ok(y)) => i128::from(x) * i128::from(y),
        #[cfg(not(all(target_pointer_width = "64", not(target_family = "wasm"))))]
        (Ok(x), Ok(y)) => {
            let (p, q) = (x.unsigned_abs(), y.unsigned_abs());
            let (ph, pl, qh, ql) = (p >> 32, p & M32, q >> 32, q & M32);
            let m = ((u128::from(ph * qh) << 64)
                + (u128::from(ph * ql) << 32)
                + (u128::from(pl * qh) << 32)
                + u128::from(pl * ql)) as i128;
            if (x < 0) != (y < 0) { -m } else { m }
        }
        _ => a.wrapping_mul(b),
    }
}

/// `n / d` truncated toward zero, exactly: a 64-bit division when both fit 64 bits.
#[inline]
fn div(n: i128, d: i128) -> i128 {
    match (i64::try_from(n), i64::try_from(d)) {
        (Ok(x), Ok(y)) if y != 0 && !(x == i64::MIN && y == -1) => i128::from(x / y),
        _ => n / d,
    }
}

/// The channel's output for every symbol pattern: entry `i` is Σ_m h_m·s_m with s_m = −1 where bit m of `i` is set
/// (s_0 the newest symbol), +1 elsewhere.
fn outputs(h: &[(i128, i128); TAPS]) -> [(i128, i128); 1 << TAPS] {
    core::array::from_fn(|i| {
        let (mut re, mut im) = (0i128, 0i128);
        for (m, tap) in h.iter().enumerate() {
            if (i >> m) & 1 == 1 {
                re -= tap.0;
                im -= tap.1;
            } else {
                re += tap.0;
                im += tap.1;
            }
        }
        (re, im)
    })
}

/// `s · v` for a symbol `s` (±1, or any value a caller's function gives).
#[inline]
fn signed(s: i128, v: i128) -> i128 {
    match s {
        1 => v,
        -1 => -v,
        _ => mul(s, v),
    }
}

/// What the receiver made of a burst.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Received {
    /// The burst's bits, BN0..: the known ones as known, the rest decided; past the burst's length 0.
    pub bits: [u8; BITS],
    /// Where bit 0's instant was found, in τ from its nominal place (to one sample).
    pub timing: i32,
    /// The channel estimate: the tap m − 2 symbols from the centre is `taps[m]/det` (both scaled down together).
    pub taps: [Cplx; TAPS],
    /// The estimate's common denominator.
    pub det: i64,
    /// How well the decided burst fits the channel estimate: the channel's output energy per symbol over the mean
    /// squared residual, in hundredths of a decibel (at most 9999). The linear model's error (Laurent's second pulse)
    /// keeps it finite on a clean carrier; a wrong training sequence or a lost burst brings it down.
    pub snr_cdb: i32,
}

/// A channel estimate: each tap's numerator (re, im) over a common determinant.
type Taps = ([(i128, i128); TAPS], i128);

/// The metric's scale, a right shift: the channel's largest output, Σ|re| + |im| over the taps `h`, brought down to
/// about 2^44 so that 150 squared errors fit.
fn metric_scale(h: &[(i128, i128); TAPS]) -> u32 {
    let reach: i128 = h.iter().map(|&(re, im)| re.abs() + im.abs()).sum();
    ((128 - reach.max(1).leading_zeros() as i32) - 44).max(0) as u32
}

/// The symbol of bit `j` of a burst `len` bits long: 1 − 2·`bits[j]` (its low bit); −1 outside the burst (the
/// modulator's dummy 1s).
fn symbol_of(bits: &[u8; BITS], len: usize, j: isize) -> i128 {
    if j < 0 || j >= len as isize {
        -1
    } else {
        1 - 2 * i128::from(bits[j as usize] & 1)
    }
}

/// The derotated, filtered symbol sample of bit `k` when bit 0's instant (t' = T/2) is sample `n0`: a box one symbol
/// long centred on the instant (the `osr` + 1 samples around it, the ends at half weight, all doubled to stay
/// integer), times (−j)^k. Missing samples are 0.
fn symbol(iq: &[Iq], osr: usize, n0: isize, k: isize) -> Cplx {
    let centre = n0 + k * osr as isize;
    let h = (osr / 2) as isize;
    let (mut re, mut im) = (0i32, 0i32);
    for n in centre - h..=centre + h {
        if n >= 0 && (n as usize) < iq.len() {
            let w = if osr > 1 && (n == centre - h || n == centre + h) {
                1
            } else {
                2
            };
            re += w * i32::from(iq[n as usize].i);
            im += w * i32::from(iq[n as usize].q);
        }
    }
    match k.rem_euclid(4) {
        0 => Cplx::new(re, im),
        1 => Cplx::new(im, -re),
        2 => Cplx::new(-re, -im),
        _ => Cplx::new(-im, re),
    }
}

/// The determinant of the leading n×n block, by Bareiss's fraction-free elimination.
fn det(mut a: [[i128; TAPS]; TAPS], n: usize) -> i128 {
    let mut sign = 1;
    let mut prev = 1i128;
    for k in 0..n.saturating_sub(1) {
        if a[k][k] == 0 {
            let Some(r) = (k + 1..n).find(|&r| a[r][k] != 0) else {
                return 0;
            };
            a.swap(k, r);
            sign = -sign;
        }
        for i in k + 1..n {
            for j in k + 1..n {
                a[i][j] = div(mul(a[i][j], a[k][k]) - mul(a[i][k], a[k][j]), prev);
            }
        }
        prev = a[k][k];
    }
    if n == 0 { 1 } else { sign * a[n - 1][n - 1] }
}

/// adj(M) and det(M): M⁻¹ = adj/det.
fn adjugate(m: &[[i128; TAPS]; TAPS]) -> ([[i128; TAPS]; TAPS], i128) {
    let mut adj = [[0i128; TAPS]; TAPS];
    for (p, row) in adj.iter_mut().enumerate() {
        for (q, a) in row.iter_mut().enumerate() {
            // the minor of M without row q and column p
            let mut minor = [[0i128; TAPS]; TAPS];
            for (ri, r) in (0..TAPS).filter(|&r| r != q).enumerate() {
                for (ci, c) in (0..TAPS).filter(|&c| c != p).enumerate() {
                    minor[ri][ci] = m[r][c];
                }
            }
            let d = det(minor, TAPS - 1);
            *a = if (p + q) % 2 == 0 { d } else { -d };
        }
    }
    (adj, det(*m, TAPS))
}

/// The least-squares taps for y_k = Σ_m h_m·s(k + D − m) over the observations k in `rows`, with bit 0's instant at
/// sample `n0`: the normal equations' adjugate and determinant (from the symbols alone) applied to Σ s·y.
struct Estimator<'a, S: Fn(isize) -> i128> {
    iq: &'a [Iq],
    osr: usize,
    rows: Range<isize>,
    sym: S,
    adj: [[i128; TAPS]; TAPS],
    det: i128,
}

impl<'a, S: Fn(isize) -> i128> Estimator<'a, S> {
    fn new(iq: &'a [Iq], osr: usize, rows: Range<isize>, sym: S) -> Self {
        let mut m = [[0i128; TAPS]; TAPS];
        for k in rows.clone() {
            let s: [i128; TAPS] = core::array::from_fn(|p| sym(k + D as isize - p as isize));
            for (row, &sp) in m.iter_mut().zip(&s) {
                for (a, &sq) in row.iter_mut().zip(&s) {
                    *a += signed(sp, sq);
                }
            }
        }
        let (adj, det) = adjugate(&m);
        Estimator {
            iq,
            osr,
            rows,
            sym,
            adj,
            det,
        }
    }

    /// Σ s·y over the rows for each tap, bit 0's instant at sample `n0`.
    fn correlations(&self, n0: isize) -> [(i128, i128); TAPS] {
        let mut v = [(0i128, 0i128); TAPS];
        for k in self.rows.clone() {
            let y = symbol(self.iq, self.osr, n0, k);
            for (p, vp) in v.iter_mut().enumerate() {
                let s = (self.sym)(k + D as isize - p as isize);
                vp.0 += signed(s, i128::from(y.re));
                vp.1 += signed(s, i128::from(y.im));
            }
        }
        v
    }

    /// Tap `p`'s numerator from the correlations `v`.
    fn tap(&self, v: &[(i128, i128); TAPS], p: usize) -> (i128, i128) {
        let (mut re, mut im) = (0i128, 0i128);
        for (q, vq) in v.iter().enumerate() {
            re += mul(self.adj[p][q], vq.0);
            im += mul(self.adj[p][q], vq.1);
        }
        (re, im)
    }

    fn taps(&self, n0: isize) -> Taps {
        let v = self.correlations(n0);
        (core::array::from_fn(|p| self.tap(&v, p)), self.det)
    }

    /// The centre tap's numerator alone: the timing search's measure ([`receive`]).
    fn centre(&self, n0: isize) -> (i128, i128) {
        self.tap(&self.correlations(n0), D)
    }
}

/// The Viterbi MLSE over bits 0..`len` with the channel `taps`, bit 0's instant at sample `n0`; `forced(j)` is the
/// symbol of a bit known in advance. Returns the bits (1 where the symbol is −1).
fn equalise(
    iq: &[Iq],
    osr: usize,
    n0: isize,
    taps: &Taps,
    len: usize,
    forced: &dyn Fn(isize) -> Option<i128>,
) -> [u8; BITS] {
    let (h, det) = taps;
    let sc = metric_scale(h);
    // state bit i is 1 when s(j − 1 − i) = −1; the states before the first step and after the last are all known
    let known_state = |j: isize| {
        (0..TAPS - 1).fold(0usize, |st, i| {
            if forced(j - 1 - i as isize) == Some(-1) {
                st | (1 << i)
            } else {
                st
            }
        })
    };
    let first = D as isize;
    let last = (len - 1 + D) as isize;
    const INF: i128 = i128::MAX / 4;
    let mut metric = [INF; STATES];
    metric[known_state(first)] = 0;
    let mut decisions = [0u32; BITS + TAPS];
    // the channel's output for each transition: the newest symbol and the predecessor's four ([`outputs`]' bits)
    let out = outputs(h);
    for j in first..=last {
        let y = symbol(iq, osr, n0, j - D as isize);
        let (yr, yi) = (mul(i128::from(y.re), *det), mul(i128::from(y.im), *det));
        let mut next = [INF; STATES];
        let mut dec = 0u32;
        let fj = forced(j);
        for (ns, nx) in next.iter_mut().enumerate() {
            let new = if ns & 1 == 1 { -1 } else { 1 };
            if fj.is_some_and(|f| f != new) {
                continue;
            }
            // predecessors differ in their oldest symbol, s(j − TAPS + 1)
            for oldest in 0..2usize {
                let ps = (ns >> 1) | (oldest << (TAPS - 2));
                if metric[ps] == INF {
                    continue;
                }
                let o = out[(ns & 1) | (ps << 1)];
                let (er, ei) = (yr - o.0, yi - o.1);
                let cost = metric[ps] + (sq(er >> sc) + sq(ei >> sc));
                if cost < *nx {
                    *nx = cost;
                    if oldest == 1 {
                        dec |= 1 << ns;
                    } else {
                        dec &= !(1 << ns);
                    }
                }
            }
        }
        metric = next;
        decisions[(j - first) as usize] = dec;
    }
    let mut bits = [0u8; BITS];
    for (j, b) in bits.iter_mut().enumerate().take(first as usize) {
        *b = u8::from(forced(j as isize) == Some(-1));
    }
    let mut state = known_state(last + 1);
    for j in (first..=last).rev() {
        if j < len as isize {
            bits[j as usize] = (state & 1) as u8;
        }
        let oldest = ((decisions[(j - first) as usize] >> state) & 1) as usize;
        state = (state >> 1) | (oldest << (TAPS - 2));
    }
    bits
}

/// Receives a burst of `kind` from the window `iq` (format `fmt`, first sample at `start` τ), looking for it
/// within ±`search` symbols of its nominal timing. `None` for a frequency correction burst (read it with
/// [`tone_hz`]), or when the training span's normal equations are singular.
#[must_use]
pub fn receive(iq: &[Iq], fmt: &IqFormat, start: i32, kind: Kind, search: i32) -> Option<Received> {
    let (ta, tb) = kind.training()?;
    let osr = usize::from(fmt.osr);
    let step = fmt.step();
    let len = kind.len();
    let template = kind.template();
    // a symbol known in advance: the template's, and the modulator's dummy 1s outside the burst
    let known = |j: isize| symbol_of(&template, len, j);
    let forced =
        |j: isize| -> Option<i128> { (j < 0 || j >= len as isize || kind.is_known(j as usize)).then(|| known(j)) };

    // 2. timing and the first estimate, on the training span: the observations whose symbols all lie in it
    let training = Estimator::new(iq, osr, (ta + D) as isize..(tb - D) as isize, known);
    if training.det == 0 {
        return None;
    }
    let nominal = (HALF_SYMBOL - start).div_euclid(step) as isize;
    let reach = search as isize * osr as isize;
    let mut best = (nominal, i128::MIN);
    for n0 in nominal - reach..=nominal + reach {
        let c = training.centre(n0);
        let e = sq(c.0) + sq(c.1);
        if e > best.1 {
            best = (n0, e);
        }
    }
    let n0 = best.0;
    let first = equalise(iq, osr, n0, &training.taps(n0), len, &forced);

    // 4. decision-directed: every observation of the burst, its symbols the decisions and the dummy 1s around them
    let decided = |j: isize| symbol_of(&first, len, j);
    let whole = Estimator::new(iq, osr, 0..len as isize, decided);
    let taps = if whole.det == 0 {
        training.taps(n0)
    } else {
        whole.taps(n0)
    };
    let bits = equalise(iq, osr, n0, &taps, len, &forced);

    let snr_cdb = fit(iq, osr, n0, &taps, len, &bits);
    let (h, det) = taps;
    let scale = |v: i128| (v >> 16).clamp(i128::from(i32::MIN), i128::from(i32::MAX)) as i32;
    Some(Received {
        bits,
        timing: start + n0 as i32 * step - HALF_SYMBOL,
        taps: core::array::from_fn(|p| Cplx::new(scale(h[p].0), scale(h[p].1))),
        det: (det >> 16).clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64,
        snr_cdb,
    })
}

/// The fit of the decided `bits` to the channel `taps`: 10·log10 of len·Σ|h|² over Σ|y·det − Σ h·s|², in
/// hundredths of a decibel, at most 9999 (the logarithm by [`fixed::ln`]).
fn fit(iq: &[Iq], osr: usize, n0: isize, taps: &Taps, len: usize, bits: &[u8; BITS]) -> i32 {
    let (h, det) = taps;
    let sc = metric_scale(h);
    let s = |j: isize| symbol_of(bits, len, j);
    let out = outputs(h);
    let mut err = 0i128;
    for k in 0..len as isize {
        let y = symbol(iq, osr, n0, k);
        let (yr, yi) = (mul(i128::from(y.re), *det), mul(i128::from(y.im), *det));
        let i = (0..TAPS).fold(0usize, |i, m| {
            if s(k + D as isize - m as isize) < 0 {
                i | (1 << m)
            } else {
                i
            }
        });
        let (er, ei) = (yr - out[i].0, yi - out[i].1);
        err += sq(er >> sc) + sq(ei >> sc);
    }
    let energy: i128 = h.iter().map(|&(re, im)| sq(re >> sc) + sq(im >> sc)).sum::<i128>() * len as i128;
    if err == 0 {
        return 9999;
    }
    // log10(energy/err) = ln(energy/err)/ln 10, the ratio in Q32
    let ratio = ((energy << 32) / err).clamp(1, i128::from(u64::MAX)) as u64;
    let db100 = i128::from(fixed::ln(ratio, 32)) * 1000 / (fixed::LN10_Q60 >> 28);
    db100.clamp(-9999, 9999) as i32
}

/// The frequency, in Hz from the carrier, of a frequency correction burst's tone in the window `iq` (format `fmt`,
/// first sample at `start` τ, the burst `timing` τ late): the mean phase advance per sample over the burst without
/// its first and last four symbols, read by [`fixed::atan2`]. An FCCH on frequency reads 1625/24 kHz (45.002 §5.2.4).
#[must_use]
pub fn tone_hz(iq: &[Iq], fmt: &IqFormat, start: i32, timing: i32) -> i32 {
    let step = fmt.step();
    let (from, to) = (timing + 4 * TAU_PER_SYMBOL, timing + 144 * TAU_PER_SYMBOL);
    let (mut re, mut im) = (0i64, 0i64);
    for (n, w) in iq.windows(2).enumerate() {
        let t = start + n as i32 * step;
        if t < from || t + step > to {
            continue;
        }
        let (a, b) = (w[0], w[1]);
        // b · conj(a)
        re += i64::from(b.i) * i64::from(a.i) + i64::from(b.q) * i64::from(a.q);
        im += i64::from(b.q) * i64::from(a.i) - i64::from(b.i) * i64::from(a.q);
    }
    let turns = fixed::atan2(im, re) as i32; // per sample, signed
    // Hz = turns/2^32 · osr/T, T = 6/1625000 s
    let hz = i128::from(turns) * i128::from(fmt.osr) * 1_625_000;
    ((hz + (3i128 << 32)).div_euclid(6i128 << 32)) as i32
}
