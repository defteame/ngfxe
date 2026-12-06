// SPDX-License-Identifier: MPL-2.0

//! The frequency-domain block of family A's audio server (the downlink speech block's library): a three-band compressor
//! on the synthesiser's slice, run between the two FIRs ([`super::fir`]) — as the DSP's code computes it, word for word
//! **\[C\]** (every slice of 04.08's start-up tune, 462 of 462, and every intermediate buffer of each routine, against
//! the DSP's code run in LLE mode and in the kernel harness). Addresses are 04.08's (06.34 carries the same routines).
//!
//! Per slice (`0x85DFD0`):
//!
//! 1. **The frame** (`0x425006`): the last 36 samples of the slice before, the slice's 160, 60 zeros — 256 words —
//!    its first and last 24 of the 196 ramped by the analysis window (`0x424F51`, `MPYMR`); the history renewed.
//! 2. **The forward transform** (`0x425079`): the 196 words normalised to one bit of headroom (`0x01F7B7`, the shift
//!    `e` kept), the real FFT of 256 (`0x82732F`: the complex FFT of 128, `0x827274` — a bit-reversed copy, radix-2
//!    butterflies each halving — and the split), the spectrum's real parts at words 0–127, its imaginary at 128–255.
//! 3. **The compressor** (`0x85DF1B`): each of three bands' energy (`0x8299B5`: `2 re² + 2 im²` over its bins, its
//!    edges widened by 5, shifted by `−2e`), smoothed (`0x829A2C`: `s + c (s − fresh)`, `c` 0.951 falling, 0.135
//!    rising); each band's level in centi-dB (`0x861429`: log₂ by repeated squaring; `0x8613EF`), its gain from the
//!    band's curve (`0x861361`: piecewise linear through the curve's points, `0x86133F`; the division `0x867268`), in
//!    linear Q15 as `2^(g − 5)` (`0x8614B3`); the gains across the bins, faded over ten bins at each band's edge
//!    (`0x829DCD`); the spectrum normalised again, the exponent `e − 5 + s₂`.
//! 4. **The inverse transform** (`0x425189`): the spectrum doubled, the inverse real FFT (`0x8273F0`: the recombination,
//!    then the complex FFT with the conjugate twiddles), shifted by `6 − e₂`.
//! 5. **The overlap-add** (`0x4251F7`): the synthesis window (12-word ramps) over 172 words from word 12, the first 12
//!    added to the overlap kept, the next 148 the slice's, the last 12 kept.
//!
//! **The tables** are the DSP image's own, read at run time from the phone's memory ([`super::layout`]): the two
//! windows (24 and 12 words), the sine and cosine tables (128 and 65), the bands' bins (6), the fade (10), the three
//! bands' curves (4 words each, of five sets chosen by the profile `F3/13` sets, `0x85DD8F`). **The constants** are
//! its code's: the smoothing's coefficients `0x1151` and `0x79BF`, the gains' offset of 5 bits, the energy's floor
//! `0x84F3`, the logarithm's and the exponential's constants.

use crate::c55x::{hi16, hi17, mpymr, prod, rnd, sat16, sat32};

/// The FFT's length (`desc + 0x17`).
pub const N: usize = 256;
/// A slice (`desc + 0x18`).
pub const L: usize = 160;
// the descriptor's slice is the one the synthesiser renders (`super::SLICE`)
const _: () = assert!(L == super::SLICE);
/// The analysis window's ramp (`desc + 0x19`).
pub const RAMP: usize = 24;
/// The synthesis window's ramp and the overlap (`desc + 0x1A`).
pub const OVL: usize = 12;
/// The history (`desc + 0x1B`).
pub const HIST: usize = 36;
/// The bands.
pub const BANDS: usize = 3;
/// A band's curve: its words in the table.
pub const CURVE: usize = 4;
/// The fade across a band's edge, in bins.
pub const FADE: usize = 10;
/// The sine table's words (the complex FFT's twiddles).
pub const SIN: usize = 128;
/// The cosine table's words the real FFT's split reads (`cos(2πi/256)`, `i` 0 to 63: the split reads 1 to 63).
pub const COS: usize = 64;
/// The smoothing's coefficients: rising (the energy above the smoothed), falling \[C: `0x85DEE6`\].
pub const ATTACK: i16 = 0x1151;
/// See [`ATTACK`].
pub const RELEASE: i16 = 0x79BF;
/// The gains' offset in bits (`state + 0xD4`) \[C: `0x85DEF2`\].
pub const OFFSET: i16 = 5;
/// The energy's floor \[C: `0x861306`\].
pub const FLOOR: i64 = 0x84F3;

/// The block's tables, as the DSP copies them from its image at the synthesiser's open (and a profile's change).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Tables {
    /// The analysis window's ramp.
    pub win: [i16; RAMP],
    /// The synthesis window's ramp.
    pub win2: [i16; OVL],
    /// `sin(2πi/128)`.
    pub sin: [i16; SIN],
    /// `cos(2πi/256)`, `i` to 63.
    pub cos: [i16; COS],
    /// The bands' first and last bins.
    pub bands: [i16; 2 * BANDS],
    /// The fade.
    pub fade: [i16; FADE],
    /// The bands' curves.
    pub curves: [[i16; CURVE]; BANDS],
}

impl Default for Tables {
    fn default() -> Tables {
        Tables {
            win: [0; RAMP],
            win2: [0; OVL],
            sin: [0; SIN],
            cos: [0; COS],
            bands: [0; 2 * BANDS],
            fade: [0; FADE],
            curves: [[0; CURVE]; BANDS],
        }
    }
}

/// The block's state: the history, the overlap, the smoothed energies — and its tables.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Fd {
    /// The last 36 samples of the slice before.
    pub hist: [i16; HIST],
    /// The overlap kept for the next slice.
    pub ovl: [i16; OVL],
    /// The bands' smoothed energies.
    pub smooth: [i32; BANDS],
    /// The tables.
    pub t: Tables,
}

// --- the arithmetic (SATD, FRCT; RDM = 0: `crate::c55x`) ------------------------------------------------------------

/// 16-bit `NEG` or `ABS` with SATA.
#[inline]
fn neg16(v: i16) -> i16 {
    if v == i16::MIN { i16::MAX } else { -v }
}

/// `EXP` of a 40-bit accumulator value: its sign bits less 8 (0 for 0).
fn exp40(v: i64) -> i32 {
    if v == 0 {
        return 0;
    }
    let v40 = v & 0xFF_FFFF_FFFF;
    let sign = (v40 >> 39) & 1;
    let mut n = 0;
    let mut b = 38i32;
    while b >= 0 && ((v40 >> b) & 1) == sign {
        n += 1;
        b -= 1;
    }
    n - 8
}

// --- the frame, the windows, the shifts ----------------------------------------------------------------------------

/// `0x424F51`: `frame'[j] = frame[off + j]` for `j < n`, its first and last `win.len()` words times the ramp.
fn window(frame: &mut [i16; N], n: usize, win: &[i16], off: usize) {
    let r = win.len();
    for i in 0..r {
        frame[i] = mpymr(frame[off + i], win[i]);
    }
    for j in r..n - r {
        frame[j] = frame[off + j];
    }
    for i in 0..r {
        frame[n - r + i] = mpymr(frame[n + off - r + i], win[r - 1 - i]);
    }
}

/// `0x01F7B7`: `x` normalised to `head` bits of headroom in place, the shift returned (15 for a silent block).
fn normalise(x: &mut [i16], head: i32) -> i32 {
    // the first word's |x| into an accumulator (40 bits), the others' through a T register (SATA)
    let mut m = i64::from(x[0]).abs();
    for &v in &x[1..] {
        m = m.max(i64::from(neg16(v).max(v)));
    }
    let a = m << 16;
    let s = if a == 0 { 15 } else { exp40(a) - head };
    shift(x, s);
    s
}

/// `0x01F777`: `x = HI(sat((x << 16 + r) << s))`, `r` half the last bit a right shift drops.
fn shift(x: &mut [i16], s: i32) {
    let r: i64 = if s < 0 { 1 << (15 - s) } else { 0 };
    for v in x.iter_mut() {
        let a = (i64::from(*v) << 16) + r;
        let a = if s >= 0 { sat32(a << s) } else { sat32(a >> (-s)) };
        *v = hi16(a);
    }
}

// --- the transforms -------------------------------------------------------------------------------------------------

/// `0x827274`: the complex FFT of `n` points of `inp` (pairs re, im) into `out` after a bit-reversed copy; its
/// twiddle pairs `(ar3[k st], ar4[k st])` built into `inp` (`MOV Xmem, Ymem, ACx`: Xmem the low word), the stride
/// `128 / n`; each stage's outputs halved.
fn cfft(inp: &mut [i16; N], out: &mut [i16; N], ar4: &[i16], ar3: &[i16], n: usize) {
    let bits = n.trailing_zeros();
    for k in 0..n {
        let j = (k.reverse_bits() >> (usize::BITS - bits)) & (n - 1);
        out[2 * j] = inp[2 * k];
        out[2 * j + 1] = inp[2 * k + 1];
    }
    let st = 1usize << (exp40(n as i64) - 23);
    for k in 0..n / 2 {
        inp[2 * k] = ar3[k * st];
        inp[2 * k + 1] = ar4[k * st];
    }
    let w = 2 * n;
    let (mut ar0, mut ar1, mut cdp) = (0usize, 1usize, 0usize);
    let mut ar4 = n / 2;
    let mut t0 = n - 1;
    let mut t2 = 1usize;
    loop {
        let (groups, bf) = (ar4, t2);
        t2 <<= 1;
        for _ in 0..groups {
            let mut ar2 = ar0;
            ar0 = (ar0 + t2) % w;
            ar1 = (ar1 + t2) % w;
            for _ in 0..bf {
                let c = inp[cdp];
                cdp = (cdp + 1) % n;
                let s = inp[cdp];
                cdp = (cdp + t0) % n;
                let (br, bi) = (out[ar0], out[ar1]);
                let ac0 = rnd(prod(br, c) + prod(bi, s));
                let ac1 = rnd(prod(bi, c) - prod(br, s));
                ar1 = (ar1 + 2) % w;
                let (tr, ti) = (ac0 >> 16, ac1 >> 16);
                let (ar_, ai) = (i64::from(out[ar2]), i64::from(out[(ar2 + 1) % w]));
                out[ar2] = sat16(ar_ + tr) >> 1;
                out[(ar2 + 1) % w] = sat16(ai + ti) >> 1;
                ar2 = (ar2 + 2) % w;
                out[ar0] = sat16(ar_ - tr) >> 1;
                out[(ar0 + 1) % w] = sat16(ai - ti) >> 1;
                ar0 = (ar0 + 2) % w;
            }
        }
        t0 = ar4 - 1;
        ar4 >>= 1;
        if ar4 == 0 {
            break;
        }
    }
}

/// `0x82732F`: the real FFT of `inp`'s 256 words: the complex FFT of 128 into `out`, then the split into `inp` —
/// the real parts at 0–127 (word 128 the Nyquist bin's), the imaginary at 128–255 — `out` rewritten.
fn rfft(inp: &mut [i16; N], out: &mut [i16; N], sin: &[i16; SIN], cos: &[i16; COS]) {
    let n = N / 2;
    cfft(inp, out, sin, &sin[32..], n);
    let st = 1usize << (exp40(N as i64) - 22);
    let mut cdp = st;
    let mut t0: i64 = 64;
    let t1 = n;
    let (mut ar3, mut ar1, mut ar0) = (N, 0usize, n);
    let t2 = i64::from(out[0]);
    let o1 = i64::from(out[1]);
    inp[ar1] = sat16(o1 + t2);
    ar1 += 1;
    inp[ar0] = neg16(sat16(o1 - t2));
    ar0 -= 1;
    let mut ar2 = 2usize;
    let mut ar5 = ar3 - 1;
    let mut ar6 = ar2 + 1;
    let (mut a3h, mut a3l) = (i64::from(out[2]), i64::from(out[3]));
    for _ in 0..(N / 4 - 1) {
        ar3 -= 2;
        let (mh, ml) = (i64::from(out[ar3]), i64::from(out[ar3 + 1]));
        let (a2h, a2l) = (sat16(mh + a3h), sat16(ml + a3l));
        let (b3h, b3l) = (sat16(a3h - mh), sat16(a3l - ml));
        t0 -= 2 * st as i64;
        out[ar3] = a2h >> 1;
        out[ar3 + 1] = a2l >> 1;
        out[ar2] = b3h >> 1;
        out[ar2 + 1] = b3l >> 1;
        let c = cos[cdp];
        let ac0 = rnd(prod(out[ar5], c));
        let ac1 = rnd(prod(out[ar2], c));
        let back = cdp + st;
        cdp = (cdp as i64 + t0) as usize;
        let cm = cos[cdp];
        let ac2 = rnd(prod(out[ar5], cm));
        let ac3 = rnd(prod(out[ar2], cm));
        cdp = back;
        ar2 += 2;
        a3h = i64::from(out[ar2]);
        a3l = i64::from(out[ar2 + 1]);
        let t3 = sat32(ac0 - ac3) >> 16;
        let x3 = i64::from(out[ar3]);
        let (c0h, c0l) = (sat16(x3 + t3), sat16(x3 - t3));
        let t3 = sat32(ac1 + ac2) >> 16;
        let x6 = i64::from(out[ar6]);
        let (c1h, c1l) = (sat16(x6 - t3), sat16(x6 + t3));
        ar5 -= 2;
        inp[ar0 + t1] = c1h;
        inp[ar1 + t1] = neg16(c1l);
        ar6 += 2;
        inp[ar1] = c0h;
        ar1 += 1;
        inp[ar0] = c0l;
        ar0 -= 1;
    }
    inp[ar1] = a3h as i16;
    inp[ar1 + t1] = neg16(a3l as i16);
}

/// `0x8273F0`: the inverse real FFT: the split spectrum in `inp` recombined into `out` as 128 complex points, then
/// the complex FFT of `out` into `inp` with the conjugate twiddles (`sin + 64`, `sin + 32`).
fn irfft(inp: &mut [i16; N], out: &mut [i16; N], sin: &[i16; SIN], cos: &[i16; COS]) {
    let m = |i: i64| -> usize { i.rem_euclid(N as i64) as usize };
    let st: i64 = 1 << (exp40(N as i64) - 22);
    let mut cdp: i64 = st;
    let ar5: i64 = st << 1;
    let (mut ar1, mut ar2): (i64, i64) = (0, 0);
    let mut ar0: i64 = N as i64;
    let mut t0: i64 = (N / 2) as i64;
    let mut t2: i64 = 64;
    let mut ar3: i64 = t0;
    let t3 = i64::from(inp[m(ar3)]);
    ar3 -= 1;
    let x = i64::from(inp[m(ar2)]);
    ar2 += 1;
    out[m(ar1)] = sat16(x + t3) >> 1;
    out[m(ar1 + 1)] = sat16(x - t3) >> 1;
    ar1 += 2;
    ar2 += t0;
    let mut sc = (inp[m(ar2 + t0)], inp[m(ar3 + t0)]);
    ar0 -= 2;
    let (mut a3h, mut a3l) = (i64::from(inp[m(ar3)]), i64::from(inp[m(ar2)]));
    ar2 += 1;
    ar3 -= 1;
    core::mem::swap(&mut t0, &mut t2);
    for _ in 0..(N / 4 - 1) {
        let (s0, s1) = (i64::from(sc.0), i64::from(sc.1));
        let (a2h, a2l) = (sat16(s0 + a3h), sat16(s1 + a3l));
        let (b3h, b3l) = (sat16(s0 - a3h), sat16(s1 - a3l));
        t0 -= ar5;
        let back = cdp + st;
        out[m(ar0)] = a2h >> 1;
        out[m(ar0 + 1)] = a2l >> 1;
        out[m(ar1)] = b3h >> 1;
        out[m(ar1 + 1)] = b3l >> 1;
        ar0 += 1;
        let c = cos[cdp as usize];
        let ac0 = rnd(prod(out[m(ar0)], c));
        let ac1 = rnd(prod(out[m(ar1)], c));
        cdp += t0;
        core::mem::swap(&mut t0, &mut t2);
        let cm = cos[cdp as usize];
        let ac2 = rnd(prod(out[m(ar0)], cm));
        let ac3 = rnd(prod(out[m(ar1)], cm));
        ar0 -= 1;
        ar1 += 1;
        cdp = back;
        sc = (inp[m(ar2 + t0)], inp[m(ar3 + t0)]);
        let ac0 = sat32(ac0 + ac3);
        let ac1 = sat32(ac1 - ac2);
        a3h = i64::from(inp[m(ar3)]);
        a3l = i64::from(inp[m(ar2)]);
        ar2 += 1;
        ar3 -= 1;
        let t3 = ac1 >> 16;
        let o1 = i64::from(out[m(ar1)]);
        let (c1h, c1l) = (sat16(o1 + t3), sat16(o1 - t3));
        ar1 -= 1;
        let t3 = ac0 >> 16;
        let o0 = i64::from(out[m(ar0)]);
        let (c0h, c0l) = (sat16(o0 - t3), sat16(o0 + t3));
        out[m(ar1)] = c0h;
        out[m(ar1 + 1)] = c1h;
        ar1 += 2;
        out[m(ar0)] = c0l;
        out[m(ar0 + 1)] = neg16(c1l);
        ar0 -= 2;
        core::mem::swap(&mut t0, &mut t2);
    }
    out[m(ar1)] = a3h as i16;
    ar1 += 1;
    out[m(ar1)] = neg16(a3l as i16);
    cfft(out, inp, &sin[64..], &sin[32..], N / 2);
}

// --- the compressor ----------------------------------------------------------------------------------------------

/// `0x861429`: log₂ of a 32-bit energy by repeated squaring, in 1/64 bit, negated.
fn log2q(v: i64) -> i64 {
    if v <= 0 {
        return -0x8000;
    }
    let sq = |t: i16| -> i64 { sat32(2 * i64::from(t) * i64::from(t)) };
    let t2 = exp40(v);
    let t1 = hi16(rnd(sat32(v << t2)));
    let t1 = hi16(sq(t1));
    let a = sq(t1);
    let t3 = exp40(i64::from(hi16(a)) << 16);
    let t1 = hi16(sat32((a & !0xFFFF) << t3));
    let t1 = hi16(sq(t1));
    let t1 = hi16(sq(t1));
    let t0 = exp40(i64::from(t1) << 16);
    let t1 = hi16(sat32((i64::from(t1) << 16) << t0));
    let t1 = hi16(sq(t1));
    let t1 = hi16(sq(t1));
    let t1l = exp40(sat32(2 * i64::from(t1) * 0x5A82));
    -(i64::from(t2) * 64) - i64::from(t3) * 16 - i64::from(t0) * 4 - i64::from(t1l)
}

/// `0x867268`: `num / den` in 15 quotient bits (0 for 0; `0x7FFF` for equal).
fn div15(num: i16, den: i16) -> i16 {
    if num == 0 {
        return 0;
    }
    if num == den {
        return 0x7FFF;
    }
    let (mut a, b) = (i64::from(num), i64::from(den));
    let mut q: i16 = 0;
    for _ in 0..15 {
        a <<= 1;
        q = q.wrapping_shl(1);
        if a >= b {
            a -= b;
            q = q.wrapping_add(1);
        }
    }
    q
}

/// `0x8614B3`: `2^(x/64 − off)` in Q15 (a quadratic of the fraction; the integer part a shift).
fn exp2q(x: i16, off: i16) -> i16 {
    let a0 = (i64::from(off) << 6) as i16;
    let ar1 = sat16(i64::from(neg16(x)) + i64::from(a0));
    let f = i64::from(ar1) & 0x3F;
    let ar2 = hi16(sat32(f << 25));
    let t1 = neg16(ar2);
    let ar2 = sat16(i64::from(hi16(sat32(2 * i64::from(t1) * 0x15EE))) + 0x556C);
    let ar2 = hi16(sat32(2 * i64::from(t1) * i64::from(ar2)));
    let t1 = sat16(i64::from(ar2) + 0x7FBC);
    let n = hi16((i64::from(ar1) << 16) >> 6);
    let t2 = neg16(n);
    let a = 0x7FFF_0000i64;
    let a = if t2 >= 0 { sat32(a << t2) } else { a >> (-i64::from(t2)) };
    hi16(sat32(2 * i64::from(t1) * hi17(a)))
}

/// `0x86133F`: a curve's points (centi-dB) from its words — each negated, its low then its high byte × −100 — until
/// the word whose negation's low byte is 0; at most `2 CURVE` points (the parse's end in the table).
fn curve_points(words: &[i16; CURVE]) -> ([i16; 2 * CURVE], usize) {
    let mut out = [0i16; 2 * CURVE];
    let mut n = 0;
    for &w in words {
        let v = -i64::from(w);
        let b0 = v & 0xFF;
        out[n] = (b0 * -100) as i16;
        out[n + 1] = (((v >> 8) & 0xFF) * -100) as i16;
        n += 2;
        if b0 == 0 {
            break;
        }
    }
    (out, n)
}

/// `0x861306`: a band's gain word from its smoothed energy and its curve.
fn band_gain(energy: i32, curve: &[i16; CURVE]) -> i16 {
    let e = i64::from(energy).max(FLOOR);
    let (pts, n) = curve_points(curve);
    // 0x8613EF: the level in centi-dB
    let lg = log2q(e) as i16;
    let l = hi16(rnd(sat32(sat32(2 * i64::from(lg) * 0x4B42) << 3)));
    // the segment: the first whose end is at or above the level (the last one past it)
    let mut i = 0;
    while i + 4 < n && pts[i + 2] < l {
        i += 2;
    }
    let (x0, y0, x1, y1) = (pts[i], pts[i + 1], pts[i + 2], pts[i + 3]);
    let g0 = sat16(i64::from(y0) - i64::from(x0));
    let g1 = sat16(i64::from(y1) - i64::from(x1));
    let t0 = sat16(i64::from(g1) - i64::from(g0)) >> 1;
    let dx = sat16(i64::from(x1) - i64::from(x0));
    let t1 = hi16(sat32((i64::from(dx) << 16) << 2));
    let q = if t0 >= 0 {
        div15(t0, t1)
    } else {
        neg16(div15(neg16(t0), t1))
    };
    let d = sat16(i64::from(l) - i64::from(x0));
    let a = rnd(sat32(sat32(2 * i64::from(d) * i64::from(q)) << 3));
    let g = sat16(i64::from(hi16(a)) + i64::from(g0));
    // 0x861410: centi-dB to 1/64 bit, then 2^x
    let x = hi16(rnd(sat32(2 * i64::from(g) * 0x0D9B)));
    exp2q(x, OFFSET)
}

impl Default for Fd {
    fn default() -> Fd {
        Fd {
            hist: [0; HIST],
            ovl: [0; OVL],
            smooth: [0; BANDS],
            t: Tables::default(),
        }
    }
}

impl Fd {
    /// A block opened (`0x859872`, `0x85DD8F`): the history, the overlap and the smoothed energies cleared.
    pub fn clear(&mut self) {
        self.hist = [0; HIST];
        self.ovl = [0; OVL];
        self.smooth = [0; BANDS];
    }

    /// `0x8299B5` and `0x829A2C`: the bands' energies of the spectrum, smoothed into [`Fd::smooth`].
    fn energies(&mut self, spec: &[i16; N], e: i32) {
        let half = (N / 2) as i64;
        let sh = -(2 * (e - 7) + 10 + 4);
        for b in 0..BANDS {
            let (lo, hi) = (self.t.bands[2 * b], self.t.bands[2 * b + 1]);
            let first = (i64::from(lo) - 5).max(1);
            let last = (i64::from(hi) + 5).min(half);
            let mut acc: i64 = 0;
            let mut k = first;
            while k <= last {
                let (re, im) = (spec[k as usize], spec[(N as i64 - k) as usize]);
                acc = sat32(acc + 2 * i64::from(re) * i64::from(re));
                acc = sat32(acc + 2 * i64::from(im) * i64::from(im));
                k += 1;
            }
            let fresh = if sh >= 0 { sat32(acc << sh) } else { acc >> (-sh) };
            // the smoothing, FRCT off: s = fresh + c (s − fresh)
            let d = sat32(i64::from(self.smooth[b]) - fresh);
            let c = i64::from(if d > 0 { RELEASE } else { ATTACK });
            let s = sat32((((d & 0xFFFF) * c) >> 15) + sat32((hi17(d) * c) << 1));
            self.smooth[b] = sat32(s + fresh) as i32;
        }
    }

    /// `0x829DCD`: the gains across the bins.
    fn spread(&self, spec: &mut [i16; N], g: &[i16; BANDS]) {
        spec[0] = mpymr(spec[0], g[0]);
        spec[N / 2] = mpymr(spec[N / 2], g[BANDS - 1]);
        let mut t0 = i64::from(self.t.bands[2]) - 5;
        if t0 >= 2 {
            for k in 1..t0 as usize {
                spec[k] = mpymr(spec[k], g[0]);
                spec[N - k] = mpymr(spec[N - k], g[0]);
            }
        }
        for b in 1..BANDS {
            let t1 = t0 as usize;
            for i in 0..FADE {
                let a = rnd(prod(self.t.fade[i], g[b - 1]));
                let w = hi16(sat32(a + prod(self.t.fade[FADE - 1 - i], g[b])));
                spec[t1 + i] = mpymr(spec[t1 + i], w);
                spec[N - t1 - i] = mpymr(spec[N - t1 - i], w);
            }
            t0 = if b + 1 < BANDS {
                i64::from(self.t.bands[2 * (b + 1)]) - 5
            } else {
                (N / 2) as i64
            };
            for k in (t1 + FADE)..(t0.max(0) as usize) {
                spec[k] = mpymr(spec[k], g[b]);
                spec[N - k] = mpymr(spec[N - k], g[b]);
            }
        }
    }

    /// The block on a slice, in place (`0x85DFD0` up to its stage 2).
    pub fn run(&mut self, slice: &mut [i16; L]) {
        let mut work = [0i16; N];
        let mut out = [0i16; N];
        // the frame
        work[..HIST].copy_from_slice(&self.hist);
        work[HIST..HIST + L].copy_from_slice(slice);
        self.hist.copy_from_slice(&slice[L - HIST..]);
        window(&mut work, HIST + L, &self.t.win, 0);
        // the forward transform
        let e = normalise(&mut work[..HIST + L], 1);
        rfft(&mut work, &mut out, &self.t.sin, &self.t.cos);
        // the compressor
        self.energies(&work, e);
        let g: [i16; BANDS] = core::array::from_fn(|b| band_gain(self.smooth[b], &self.t.curves[b]));
        self.spread(&mut work, &g);
        let e2 = e - i32::from(OFFSET) + normalise(&mut work, 1);
        // the inverse
        shift(&mut work, 1);
        irfft(&mut work, &mut out, &self.t.sin, &self.t.cos);
        shift(&mut work, 6 - e2);
        // the overlap-add
        window(&mut work, L + OVL, &self.t.win2, OVL);
        for i in 0..OVL {
            slice[i] = sat16(i64::from(self.ovl[i]) + i64::from(work[i]));
        }
        slice[OVL..].copy_from_slice(&work[OVL..L]);
        self.ovl.copy_from_slice(&work[L..L + OVL]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_division_is_fifteen_quotient_bits() {
        assert_eq!(div15(0, 7), 0);
        assert_eq!(div15(5, 5), 0x7FFF);
        assert_eq!(div15(1, 2), 0x4000);
        assert_eq!(div15(1, 4), 0x2000);
        assert_eq!(div15(3, 4), 0x6000);
    }

    #[test]
    fn exp_is_the_accumulators_sign_bits_less_eight() {
        assert_eq!(exp40(0x4000_0000), 0);
        assert_eq!(exp40(0x2000_0000), 1);
        assert_eq!(exp40(128), 23);
        assert_eq!(exp40(256), 22);
        assert_eq!(exp40(-1), 31);
    }

    #[test]
    fn a_curve_ends_at_the_word_whose_low_byte_is_zero() {
        // points (−48, −42), (−30, −26) dB, then (0, 0): the words −(0x2A30), −(0x1A1E), 0
        let (p, n) = curve_points(&[-0x2A30, -0x1A1E, 0, 0x55]);
        assert_eq!(n, 6);
        assert_eq!(&p[..6], &[-4800, -4200, -3000, -2600, 0, 0]);
    }

    #[test]
    fn the_exponential_of_zero_is_the_offset() {
        // 2^(0 − 5) in Q15: 1024, within the polynomial's error
        let g = exp2q(0, OFFSET);
        assert!((1020..=1024).contains(&g), "{g}");
    }

    #[test]
    fn silence_stays_silence() {
        let mut fd = Fd::default();
        fd.t.win = [0x4000; RAMP];
        fd.t.win2 = [0x4000; OVL];
        fd.t.bands = [1, 16, 17, 48, 49, 127];
        let mut s = [0i16; L];
        fd.run(&mut s);
        assert_eq!(s, [0; L]);
    }
}
