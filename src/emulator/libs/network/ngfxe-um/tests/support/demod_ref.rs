// SPDX-License-Identifier: MPL-2.0

//! The plain reference receiver: `ngfxe_um::modem::demod` without its cheaper forms (a table of the channel's outputs
//! in the Viterbi, 64-bit products, the timing search's centre tap alone), all arithmetic in 128 bits but the fit's
//! logarithm (`fixed::ln`). The differential test holds the library's receiver to it, field for field.

#![allow(dead_code, clippy::all)]

use core::ops::Range;

use ngfxe_um::burst::{BITS, Kind};
use ngfxe_um::fixed::{self, Cplx};
use ngfxe_um::iq::{Iq, IqFormat};
pub(crate) use ngfxe_um::modem::demod::Received;
use ngfxe_um::modem::gmsk::TAU_PER_SYMBOL;

/// The symbol-spaced channel taps the receiver models (odd: centred on the bit).
pub(crate) const TAPS: usize = 5;
/// Taps before and after the centre.
const D: usize = TAPS / 2;
/// Trellis states: the last TAPS − 1 symbols.
const STATES: usize = 1 << (TAPS - 1);
/// Half a symbol, in τ: bit 0's instant after t' = 0.
const HALF_SYMBOL: i32 = TAU_PER_SYMBOL / 2;

/// A channel estimate: each tap's numerator (re, im) over a common determinant.
type Taps = ([(i128, i128); TAPS], i128);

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
                a[i][j] = (a[i][j] * a[k][k] - a[i][k] * a[k][j]) / prev;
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
                    *a += sp * sq;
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

    fn taps(&self, n0: isize) -> Taps {
        let mut v = [(0i128, 0i128); TAPS];
        for k in self.rows.clone() {
            let y = symbol(self.iq, self.osr, n0, k);
            for (p, vp) in v.iter_mut().enumerate() {
                let s = (self.sym)(k + D as isize - p as isize);
                vp.0 += s * i128::from(y.re);
                vp.1 += s * i128::from(y.im);
            }
        }
        let h = core::array::from_fn(|p| {
            let (mut re, mut im) = (0i128, 0i128);
            for (q, vq) in v.iter().enumerate() {
                re += self.adj[p][q] * vq.0;
                im += self.adj[p][q] * vq.1;
            }
            (re, im)
        });
        (h, self.det)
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
    // the metric's scale: the channel's largest output brought down to about 2^44, so 150 squared errors fit
    let reach: i128 = h.iter().map(|&(re, im)| re.abs() + im.abs()).sum();
    let sc = ((128 - reach.max(1).leading_zeros() as i32) - 44).max(0) as u32;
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
    for j in first..=last {
        let y = symbol(iq, osr, n0, j - D as isize);
        let (yr, yi) = (i128::from(y.re) * det, i128::from(y.im) * det);
        let mut next = [INF; STATES];
        let mut dec = 0u32;
        for (ns, nx) in next.iter_mut().enumerate() {
            let new = if ns & 1 == 1 { -1 } else { 1 };
            if forced(j).is_some_and(|f| f != new) {
                continue;
            }
            // predecessors differ in their oldest symbol, s(j − TAPS + 1)
            for oldest in 0..2usize {
                let ps = (ns >> 1) | (oldest << (TAPS - 2));
                if metric[ps] == INF {
                    continue;
                }
                let (mut er, mut ei) = (yr, yi);
                for (m, tap) in h.iter().enumerate() {
                    let s = if m == 0 {
                        new
                    } else if (ps >> (m - 1)) & 1 == 1 {
                        -1
                    } else {
                        1
                    };
                    er -= tap.0 * s;
                    ei -= tap.1 * s;
                }
                let cost = metric[ps] + ((er >> sc).pow(2) + (ei >> sc).pow(2));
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
pub(crate) fn receive(iq: &[Iq], fmt: &IqFormat, start: i32, kind: Kind, search: i32) -> Option<Received> {
    let (ta, tb) = kind.training()?;
    let osr = usize::from(fmt.osr);
    let step = fmt.step();
    let len = kind.len();
    let template = kind.template();
    // a symbol known in advance: the template's, and the modulator's dummy 1s outside the burst (s = −1)
    let known = |j: isize| -> i128 {
        if j < 0 || j >= len as isize {
            -1
        } else {
            1 - 2 * i128::from(template[j as usize] & 1)
        }
    };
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
        let (h, _) = training.taps(n0);
        let e = h[D].0 * h[D].0 + h[D].1 * h[D].1;
        if e > best.1 {
            best = (n0, e);
        }
    }
    let n0 = best.0;
    let first = equalise(iq, osr, n0, &training.taps(n0), len, &forced);

    // 4. decision-directed: every observation of the burst, its symbols the decisions and the dummy 1s around them
    let decided = |j: isize| -> i128 {
        if j < 0 || j >= len as isize {
            -1
        } else {
            1 - 2 * i128::from(first[j as usize])
        }
    };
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
    let reach: i128 = h.iter().map(|&(re, im)| re.abs() + im.abs()).sum();
    let sc = ((128 - reach.max(1).leading_zeros() as i32) - 44).max(0) as u32;
    let s = |j: isize| -> i128 {
        if j < 0 || j >= len as isize {
            -1
        } else {
            1 - 2 * i128::from(bits[j as usize])
        }
    };
    let mut err = 0i128;
    for k in 0..len as isize {
        let y = symbol(iq, osr, n0, k);
        let (mut er, mut ei) = (i128::from(y.re) * det, i128::from(y.im) * det);
        for (m, tap) in h.iter().enumerate() {
            let sv = s(k + D as isize - m as isize);
            er -= tap.0 * sv;
            ei -= tap.1 * sv;
        }
        err += (er >> sc).pow(2) + (ei >> sc).pow(2);
    }
    let energy: i128 = h
        .iter()
        .map(|&(re, im)| (re >> sc).pow(2) + (im >> sc).pow(2))
        .sum::<i128>()
        * len as i128;
    if err == 0 {
        return 9999;
    }
    // log10(energy/err) = ln(energy/err)/ln 10, the ratio in Q32
    let ratio = ((energy << 32) / err).clamp(1, i128::from(u64::MAX)) as u64;
    let db100 = i128::from(fixed::ln(ratio, 32)) * 1000 / (fixed::LN10_Q60 >> 28);
    db100.clamp(-9999, 9999) as i32
}
