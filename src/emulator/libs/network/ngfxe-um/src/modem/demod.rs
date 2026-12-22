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
//!    equations solved by Cramer's rule with fraction-free (Bareiss) determinants, all in 64 bits ([`Normal`]).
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
/// A burst's symbols and the [`D`] before and after it: symbol j at `[j + D]`.
type Symbols = [i32; BITS + 2 * D];
/// The channel's taps: each one's numerator (re, im) over [`Normal::det`].
type Taps = [(i64, i64); TAPS];

// **Why 64 bits hold it**, for N ≤ 148 observations (a burst's length) of symbols ±1 and samples of 16 bits:
// - An entry of the normal equations SᵀS is a sum of N products ±1, so at most N. A minor of order n is at most N^n: by
//   Cauchy-Binet and Cauchy-Schwarz at most the root of the product of two principal minors, and those are at most the
//   product of their diagonal (Hadamard). So the adjugate's entries are at most N⁴ < 4.8·10⁸ and the determinant N⁵ <
//   7.2·10¹⁰. Every number of Bareiss's elimination is such a minor, and it multiplies minors of order 4 at most, two
//   products at a time: 2·N⁸ < 4.7·10¹⁷.
// - A filtered sample is at most 2·osr·2¹⁵ ≤ 2²² (osr ≤ 64, the grid of [`IqFormat::step`]), a sum of N of them at most
//   6.3·10⁸ (32 bits hold it), and a tap's numerator, five adjugate entries times such sums, at most 5·N⁵·2²² <
//   1.5·10¹⁸.
// - The channel's output is five of those, at most 7.5·10¹⁸; less a sample times the determinant (3·10¹⁷), still below
//   2⁶³ ≈ 9.2·10¹⁸. The ten parts of the five taps add up to less than 1.5·10¹⁹ < 2⁶⁴.
// Only the squares, and the sums of squares, need 128 bits.

/// `x²`: one widening product on a 64-bit native host; from 32-bit halves elsewhere (in wasm a 128-bit product is a
/// library call).
#[inline]
fn sq(x: i64) -> u128 {
    #[cfg(all(target_pointer_width = "64", not(target_family = "wasm")))]
    {
        (i128::from(x) * i128::from(x)) as u128
    }
    #[cfg(not(all(target_pointer_width = "64", not(target_family = "wasm"))))]
    {
        let a = x.unsigned_abs();
        let (hi, lo) = (a >> 32, a & 0xFFFF_FFFF);
        (u128::from(hi * hi) << 64) + (u128::from(hi * lo) << 33) + u128::from(lo * lo)
    }
}

/// The channel's output for every symbol pattern: entry `i` is Σ_m h_m·s_m with s_m = −1 where bit m of `i` is set
/// (s_0 the newest symbol), +1 elsewhere.
fn outputs(h: &Taps) -> [(i64, i64); 1 << TAPS] {
    core::array::from_fn(|i| {
        let (mut re, mut im) = (0i64, 0i64);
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

/// The metric's scale, a right shift: the channel's largest output, Σ|re| + |im| over the taps `h`, brought down to
/// about 2^44 so that 150 squared errors fit.
fn metric_scale(h: &Taps) -> u32 {
    let reach: u64 = h.iter().map(|&(re, im)| re.unsigned_abs() + im.unsigned_abs()).sum();
    (64 - reach.max(1).leading_zeros()).saturating_sub(44)
}

/// The symbols of the burst `bits` of `len` bits: 1 − 2·`bits[j]` (its low bit); −1 outside the burst (the
/// modulator's dummy 1s).
fn symbols_of(bits: &[u8; BITS], len: usize) -> Symbols {
    let mut s = [-1; BITS + 2 * D];
    for (s, b) in s[D..].iter_mut().zip(&bits[..len]) {
        *s = 1 - 2 * i32::from(b & 1);
    }
    s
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
    derotated(Cplx::new(re, im), k)
}

/// `y` times (−j)^k.
#[inline]
fn derotated(y: Cplx, k: isize) -> Cplx {
    match k.rem_euclid(4) {
        0 => y,
        1 => Cplx::new(y.im, -y.re),
        2 => Cplx::new(-y.re, -y.im),
        _ => Cplx::new(-y.im, y.re),
    }
}

/// [`symbol`]'s box alone, not turned, centred on each sample from `at` on: each is the one before it with the box
/// moved one sample on.
fn boxes(iq: &[Iq], osr: usize, at: isize, out: &mut [Cplx]) {
    let x = |n: isize| {
        usize::try_from(n)
            .ok()
            .and_then(|n| iq.get(n))
            .map_or((0, 0), |s| (i32::from(s.i), i32::from(s.q)))
    };
    // bit 0's place is not turned
    let mut y = symbol(iq, osr, at, 0);
    let h = (osr / 2) as isize;
    for (n, o) in (at..).zip(out) {
        *o = y;
        y = if h == 0 {
            symbol(iq, osr, n + 1, 0)
        } else {
            let (a, b, c, d) = (x(n + h), x(n + h + 1), x(n - h), x(n - h + 1));
            Cplx::new(y.re + a.0 + b.0 - c.0 - d.0, y.im + a.1 + b.1 - c.1 - d.1)
        };
    }
}

/// The determinant of the leading n×n block, by Bareiss's fraction-free elimination.
fn det(mut a: [[i64; TAPS]; TAPS], n: usize) -> i64 {
    let mut sign = 1;
    let mut prev = 1i64;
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
                a[i][j] = (a[i][j] * a[k][k] - a[i][k] * a[k][j]) / prev;
            }
        }
        prev = a[k][k];
    }
    if n == 0 { 1 } else { sign * a[n - 1][n - 1] }
}

/// The least-squares fit's side that the symbols alone give: for y_k = Σ_m h_m·s(k + D − m) over the observations k in
/// `rows`, the normal equations' adjugate and determinant (M⁻¹ = adj/det).
struct Normal {
    rows: Range<usize>,
    adj: [[i64; TAPS]; TAPS],
    det: i64,
}

impl Normal {
    fn new(s: &Symbols, rows: Range<usize>) -> Normal {
        // M and its adjugate are symmetric: the upper halves, copied down
        let upper = || (0..TAPS).flat_map(|p| (p..TAPS).map(move |q| (p, q)));
        let mut m = [[0i64; TAPS]; TAPS];
        for (p, q) in upper() {
            let sum: i32 = rows.clone().map(|k| s[k + 2 * D - p] * s[k + 2 * D - q]).sum();
            m[p][q] = i64::from(sum);
            m[q][p] = m[p][q];
        }
        let mut adj = [[0i64; TAPS]; TAPS];
        for (p, q) in upper() {
            // the minor of M without row q and column p
            let mut minor = [[0i64; TAPS]; TAPS];
            for (ri, r) in (0..TAPS).filter(|&r| r != q).enumerate() {
                for (ci, c) in (0..TAPS).filter(|&c| c != p).enumerate() {
                    minor[ri][ci] = m[r][c];
                }
            }
            let d = det(minor, TAPS - 1);
            adj[p][q] = if (p + q) % 2 == 0 { d } else { -d };
            adj[q][p] = adj[p][q];
        }
        Normal {
            rows,
            adj,
            det: det(m, TAPS),
        }
    }

    /// The taps from the burst's symbol samples `y`, `s` the symbols the equations were made from: the adjugate
    /// applied to Σ s·y.
    fn taps(&self, s: &Symbols, y: &[Cplx; BITS]) -> Taps {
        // at most 148 · 2^22 a sum
        let v: [(i64, i64); TAPS] = core::array::from_fn(|q| {
            let (mut re, mut im) = (0i32, 0i32);
            for (y, s) in y[self.rows.clone()].iter().zip(&s[self.rows.start + 2 * D - q..]) {
                re += s * y.re;
                im += s * y.im;
            }
            (i64::from(re), i64::from(im))
        });
        self.adj.map(|row| {
            row.iter()
                .zip(&v)
                .fold((0, 0), |t, (a, v)| (t.0 + a * v.0, t.1 + a * v.1))
        })
    }

    /// What each observation counts for in the centre tap's numerator: the tap is Σ_k w_k·y_k over the rows, w_k the
    /// adjugate's middle row applied to the row's five symbols (at most 5 · 64^4 on a training span's rows).
    fn centre(&self, s: &Symbols) -> [i32; BITS] {
        let mut w = [0i32; BITS];
        for (w, k) in w.iter_mut().zip(self.rows.clone()) {
            let sum: i64 = (0..TAPS).map(|q| self.adj[D][q] * i64::from(s[k + 2 * D - q])).sum();
            *w = sum as i32;
        }
        w
    }
}

/// The samples the timing search filters once ([`boxes`]): enough for every training span at four samples a symbol,
/// eight symbols either side. A longer search filters each symbol as it reads it.
const SPAN: usize = 320;

/// The timing search: of the offsets `from..=to`, bit 0's instant whose centre tap holds the most energy, the first of
/// equals; `None` for none. `w` is [`Normal::centre`]'s for the observations `rows`.
fn search_timing(
    iq: &[Iq],
    osr: usize,
    offsets: core::ops::RangeInclusive<isize>,
    rows: Range<usize>,
    w: &[i32; BITS],
) -> Option<isize> {
    let at = offsets.start() + (rows.start * osr) as isize;
    let span = offsets.clone().count() + rows.len().saturating_sub(1) * osr;
    let mut table = [Cplx::default(); SPAN];
    let once = span <= SPAN;
    if once {
        boxes(iq, osr, at, &mut table[..span]);
    }
    let mut best: Option<(isize, u128)> = None;
    for (i, n0) in offsets.enumerate() {
        let (mut re, mut im) = (0i64, 0i64);
        for (r, (k, &w)) in rows.clone().zip(w).enumerate() {
            let y = if once {
                derotated(table[i + r * osr], k as isize)
            } else {
                symbol(iq, osr, n0, k as isize)
            };
            re += i64::from(w) * i64::from(y.re);
            im += i64::from(w) * i64::from(y.im);
        }
        let e = sq(re) + sq(im);
        if best.is_none_or(|b| e > b.1) {
            best = Some((n0, e));
        }
    }
    best.map(|b| b.0)
}

/// The Viterbi MLSE over the bits of a burst `len` bits long from its symbol samples `y`, with the channel's taps `h`
/// over `det`; `forced` holds the symbol of a bit known in advance, 0 for any other. Returns the bits (1 where the
/// symbol is −1).
fn equalise(y: &[Cplx; BITS], h: &Taps, det: i64, len: usize, forced: &Symbols) -> [u8; BITS] {
    let sc = metric_scale(h);
    // state bit i is 1 when s(j − 1 − i) = −1; the states before the first step (j = D) and after the last
    // (j = len − 1 + D) are all known
    let known_state = |j: usize| (0..TAPS - 1).fold(0usize, |st, i| st | usize::from(forced[j + D - 1 - i] == -1) << i);
    // a state no sequence reaches: above every sum of squares (148 of at most 2^118), and with one added still in range
    const NONE: u128 = 1 << 126;
    let mut metric = [NONE; STATES];
    metric[known_state(D)] = 0;
    let mut decisions = [0u16; BITS];
    // the channel's output for each transition: the newest symbol and the predecessor's four ([`outputs`]' bits)
    let out = outputs(h);
    for (k, (y, dec)) in y[..len].iter().zip(&mut decisions).enumerate() {
        let (yr, yi) = (i64::from(y.re) * det, i64::from(y.im) * det);
        let cost = |i: usize| sq((yr - out[i].0) >> sc) + sq((yi - out[i].1) >> sc);
        let mut next = [NONE; STATES];
        // the states whose newest symbol is the known one, or all
        let (from, by) = match forced[k + 2 * D] {
            0 => (0, 1),
            1 => (0, 2),
            _ => (1, 2),
        };
        for ns in (from..STATES).step_by(by) {
            // the two predecessors differ in their oldest symbol, s(j − TAPS + 1); of equals the one with +1
            let plus = metric[ns >> 1] + cost(ns);
            let minus = metric[(ns >> 1) | (STATES / 2)] + cost(ns | STATES);
            if minus < plus {
                next[ns] = minus;
                *dec |= 1 << ns;
            } else {
                next[ns] = plus;
            }
        }
        metric = next;
    }
    let mut bits = [0u8; BITS];
    for (b, f) in bits.iter_mut().zip(&forced[D..]).take(D) {
        *b = u8::from(*f == -1);
    }
    let mut state = known_state(len + D);
    for (k, dec) in decisions[..len].iter().enumerate().rev() {
        if k + D < len {
            bits[k + D] = (state & 1) as u8;
        }
        let oldest = usize::from(dec >> state & 1);
        state = state >> 1 | oldest << (TAPS - 2);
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
    // the symbols known in advance: the template's, and the modulator's dummy 1s outside the burst
    let known = symbols_of(&kind.template(), len);
    let mut forced = known;
    for (j, f) in forced[D..D + len].iter_mut().enumerate() {
        if !kind.is_known(j) {
            *f = 0;
        }
    }

    // 2. timing and the first estimate, on the training span: the observations whose symbols all lie in it
    let training = Normal::new(&known, ta + D..tb - D);
    if training.det == 0 {
        return None;
    }
    let nominal = (HALF_SYMBOL - start).div_euclid(step) as isize;
    let reach = search as isize * osr as isize;
    let w = training.centre(&known);
    let n0 = search_timing(iq, osr, nominal - reach..=nominal + reach, training.rows.clone(), &w).unwrap_or(nominal);
    // the burst's symbol samples there, for every step that follows
    let mut y = [Cplx::default(); BITS];
    for (k, y) in y[..len].iter_mut().enumerate() {
        *y = symbol(iq, osr, n0, k as isize);
    }
    let h = training.taps(&known, &y);
    let first = equalise(&y, &h, training.det, len, &forced);

    // 4. decision-directed: every observation of the burst, its symbols the decisions and the dummy 1s around them
    let decided = symbols_of(&first, len);
    let whole = Normal::new(&decided, 0..len);
    let (h, det) = if whole.det == 0 {
        (h, training.det)
    } else {
        (whole.taps(&decided, &y), whole.det)
    };
    let bits = equalise(&y, &h, det, len, &forced);

    let snr_cdb = fit(&y, &h, det, len, &bits);
    let scale = |v: i64| (v >> 16).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
    Some(Received {
        bits,
        timing: start + n0 as i32 * step - HALF_SYMBOL,
        taps: h.map(|(re, im)| Cplx::new(scale(re), scale(im))),
        det: det >> 16,
        snr_cdb,
    })
}

/// The fit of the decided `bits` to the channel's taps `h` over `det`: 10·log10 of len·Σ|h|² over Σ|y·det − Σ h·s|²,
/// in hundredths of a decibel, at most 9999 (the logarithm by [`fixed::ln`]).
fn fit(y: &[Cplx; BITS], h: &Taps, det: i64, len: usize, bits: &[u8; BITS]) -> i32 {
    let sc = metric_scale(h);
    let s = symbols_of(bits, len);
    let out = outputs(h);
    let mut err = 0u128;
    for (y, s) in y[..len].iter().zip(s.windows(TAPS)) {
        let i = (0..TAPS).fold(0usize, |i, m| i | usize::from(s[2 * D - m] < 0) << m);
        let (er, ei) = (i64::from(y.re) * det - out[i].0, i64::from(y.im) * det - out[i].1);
        err += sq(er >> sc) + sq(ei >> sc);
    }
    if err == 0 {
        return 9999;
    }
    let energy = h.iter().map(|&(re, im)| sq(re >> sc) + sq(im >> sc)).sum::<u128>() * len as u128;
    // log10(energy/err) = ln(energy/err)/ln 10, the ratio in Q32
    let ratio = (((energy << 32) as i128) / err as i128).clamp(1, i128::from(u64::MAX)) as u64;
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
