// SPDX-License-Identifier: MPL-2.0

//! The DCT/IDCT extension (codes `001x xxxx`): H.263's 8x8 forward and inverse DCTs, a 1-D 8-point transform at a
//! time, a column pass then a row pass through an intermediate buffer the A-DSP's code keeps (SPRU098 chapter 2).
//!
//! **What the code shows** \[C: SPRU098's `HWE_DCT_8x8` and `HWE_IDCT_8x8`, the A-DSP's at 0x823175 and 0x817DC5\]. A
//! vector takes eight cycles. Four of them load two of its eight values each, `Ymem` the even row's and `Xmem` the odd
//! row's (`x0 x1` at the cycle-1 code, `x2 x3`, `x4 x5`, `x6 x7` at cycle 8's); four give out two of the last
//! transform's eight results each, as a pair in ACy (`y0 y1` at cycle 1, `y2 y3`, `y4 y5`, `y6 y7` at cycle 4), which
//! the next cycle stores beside its own operation. Cycle 8 has two codes, the column pass's and the row pass's; a
//! special code between the passes. Their codes:
//!
//! | Cycle | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 (column, row) | between |
//! |---|---|---|---|---|---|---|---|---|---|
//! | DCT | `24` | `20` | `21` | `33` | `32` | `26` | `27` | `25`, `22` | `23` |
//! | IDCT | `2D` | `2F` | `2E` | `3A` | `3B` | `29` | `28` | `2C`, `2A` | `2B` |
//!
//! **The registers, as far as the code relies on them** \[S\]. A vector loads into [`Dct::load`]. At cycle 8 the
//! vector loaded the cycle 8 before ([`Dct::pending`]) is transformed, in the pass cycle 8's code names, into
//! [`Dct::out`], which the next cycles 1-4 give out, and the one just loaded becomes pending. So a column's results come
//! out one vector after its loads: the first vector's outputs are the buffer's first row, which the code leaves unused
//! ("the first row ... holds temporary results"), the eight columns' its rows 1-8, and the row pass reads that buffer's
//! columns, the transposition implicit. The row pass's first vector is loaded while the last column is transformed, so
//! its last value, that column's first result, is read from the buffer before the code stores it there: the special
//! code between the passes, which nothing else explains, takes it from the results ([`Dct::out`]) into the pending
//! vector. Cycle 5's code gives nothing out (its result is never stored), nor do the load-only cycles 6-8; ACx is not
//! read. The 4x4 transforms' codes (`30`, `3D`, ...) are no code the A-DSP's code uses: a no-operation here, as every
//! other code.
//!
//! **The arithmetic** \[S: TI published none\]. SPRU098 has a recursive 1-D scheme on 16-bit signed data with internal
//! datapaths kept to H.263's accuracy; US 6,930,689 multiplies by 18-bit coefficients `1/(2 cos(k pi/32))` on a 28-bit
//! datapath with rounding adders \[R\]. So the transform here is B. G. Lee's recursive 8-point DCT and its inverse, whose
//! multipliers are exactly those (`k` = 2, 6, 10, 14 at 8 points, 4 and 12 at 4, 8 at 2), each an 18-bit Q15 constant,
//! every product rounded to [`F`] fractional bits. No value needs more than the 28 bits. The scaling is H.263's (each pass
//! `c(u)/2`, `c(0)` = `1/sqrt 2`). The formats: a pass's input is a 16-bit word, its output one too, rounded to nearest
//! and saturated:
//!
//! - the column pass takes [`IN_Q`] fractional bits (the A-DSP's routines scale the block by 8 first, `0x823128` and
//!   `0x817D78`) and gives [`MID_Q`], the row pass takes [`MID_Q`] and gives whole numbers;
//! - [`MID_Q`] = 4 keeps every intermediate value of a block from real pictures in range (under 2048) and its rounding
//!   error small enough for IEEE 1180, which the IDCT's test holds (`tests/hwe.rs`).

use ngfxe_emu_state::Visit;

use super::{Op, Out, pair};

/// The internal values' fractional bits.
pub const F: u32 = 11;
/// The column pass's input's fractional bits: the block as the A-DSP's routines leave it, scaled by 8.
pub const IN_Q: u32 = 3;
/// The intermediate buffer's fractional bits.
pub const MID_Q: u32 = 4;
/// The internal datapath's width, bits \[R: US 6,930,689\].
pub const WIDTH: u32 = 28;

/// The multipliers `1/(2 cos(k pi/32))` as 18-bit Q15 constants \[R: the form; S: the rounding\].
pub mod c {
    /// `k` = 2: `1/(2 cos(pi/16))`.
    pub const K2: i64 = 16_705;
    /// `k` = 6: `1/(2 cos(3 pi/16))`.
    pub const K6: i64 = 19_705;
    /// `k` = 10: `1/(2 cos(5 pi/16))`.
    pub const K10: i64 = 29_490;
    /// `k` = 14: `1/(2 cos(7 pi/16))`.
    pub const K14: i64 = 83_982;
    /// `k` = 4: `1/(2 cos(pi/8))`.
    pub const K4: i64 = 17_734;
    /// `k` = 12: `1/(2 cos(3 pi/8))`.
    pub const K12: i64 = 42_813;
    /// `k` = 8: `1/(2 cos(pi/4))`, which is `cos(pi/4)`.
    pub const K8: i64 = 23_170;
}

/// The codes, by cycle.
pub mod code {
    /// The forward transform's codes: cycles 1 to 8 (8 the column pass's), the row pass's cycle 8, between the passes.
    pub const DCT: [u8; 10] = [0x24, 0x20, 0x21, 0x33, 0x32, 0x26, 0x27, 0x25, 0x22, 0x23];
    /// The inverse's.
    pub const IDCT: [u8; 10] = [0x2D, 0x2F, 0x2E, 0x3A, 0x3B, 0x29, 0x28, 0x2C, 0x2A, 0x2B];
}

/// What a code does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    /// Loads `x[2i]` from `Ymem` and `x[2i+1]` from `Xmem`, and gives out pair `out`, if any.
    Load { i: usize, out: Option<usize> },
    /// Gives out pair `n` (`y[2n]`, `y[2n+1]`).
    Out(usize),
    /// Cycle 5: nothing given out.
    Idle,
    /// Cycle 8: loads `x6 x7`, transforms the pending vector in the row pass's formats when `row`, and the loaded one
    /// becomes pending.
    Transform { row: bool },
    /// Between the passes: the pending vector's last value is the last result's first.
    Between,
}

/// The step of place `i` in either of [`code`]'s lists.
const fn step(i: usize) -> Step {
    match i {
        0 => Step::Load { i: 0, out: Some(0) },
        1..=3 => Step::Out(i),
        4 => Step::Idle,
        5 => Step::Load { i: 1, out: None },
        6 => Step::Load { i: 2, out: None },
        7 => Step::Transform { row: false },
        8 => Step::Transform { row: true },
        _ => Step::Between,
    }
}

/// Each code's transform (inverse when `true`) and step, by the code's low five bits; `None` for one the extension does
/// not take. A picture's coder runs millions a second.
static STEPS: [Option<(bool, Step)>; 32] = {
    let mut steps = [None; 32];
    let mut i = 0;
    while i < code::DCT.len() {
        steps[code::DCT[i] as usize % 32] = Some((false, step(i)));
        steps[code::IDCT[i] as usize % 32] = Some((true, step(i)));
        i += 1;
    }
    steps
};

/// A code's transform and step ([`STEPS`]).
fn decode(code: u8) -> Option<(bool, Step)> {
    STEPS.get(usize::from(code).wrapping_sub(0x20)).copied().flatten()
}

/// The extension's registers.
#[derive(Visit, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Dct {
    /// The vector being loaded.
    #[state]
    pub load: [i16; 8],
    /// The vector loaded last, which the next cycle 8 transforms.
    #[state]
    pub pending: [i16; 8],
    /// The last transform's results, given out in pairs.
    #[state]
    pub out: [i16; 8],
}

impl Dct {
    /// Runs `op`; `None` for a code the extension does not take.
    pub fn run(&mut self, op: &Op) -> Option<Out> {
        let (inverse, step) = decode(op.code)?;
        let (odd, even) = (op.mem[0] as i16, op.mem[1] as i16);
        let give = |n: usize, out: &[i16; 8]| Out {
            acx: None,
            acy: Some(pair(out[2 * n] as u16, out[2 * n + 1] as u16)),
        };
        Some(match step {
            Step::Load { i, out } => {
                let given = out.map_or(Out::default(), |n| give(n, &self.out));
                self.load[2 * i] = even;
                self.load[2 * i + 1] = odd;
                given
            }
            Step::Out(n) => give(n, &self.out),
            Step::Idle => Out::default(),
            Step::Transform { row } => {
                self.load[6] = even;
                self.load[7] = odd;
                self.out = transform(&self.pending, inverse, row);
                self.pending = self.load;
                Out::default()
            }
            Step::Between => {
                self.pending[7] = self.out[0];
                Out::default()
            }
        })
    }
}

/// One pass of the transform (`inverse`, the `row` pass's formats) on a vector of 16-bit words.
#[must_use]
pub fn transform(x: &[i16; 8], inverse: bool, row: bool) -> [i16; 8] {
    let (q_in, q_out) = if row { (MID_Q, 0) } else { (IN_Q, MID_Q) };
    let v = x.map(|w| held(i64::from(w) << (F - q_in)));
    let y = if inverse { idct8(&v) } else { fdct8(&v) };
    y.map(|w| word(w, F - q_out))
}

/// A value of the datapath's, which has [`WIDTH`] bits. None leaves them: the largest any vector of 16-bit words makes
/// is `9.15 * 2^23`, below `2^27`, so nothing is to be held to them.
const fn held(v: i64) -> i64 {
    debug_assert!(v >> (WIDTH - 1) == 0 || v >> (WIDTH - 1) == -1, "past the datapath");
    v
}

/// `a` times the Q15 constant `k`, rounded to nearest (halves up).
const fn mul(a: i64, k: i64) -> i64 {
    held((a * k + (1 << 14)) >> 15)
}

/// A sum.
const fn add(a: i64, b: i64) -> i64 {
    held(a + b)
}

/// A difference.
const fn sub(a: i64, b: i64) -> i64 {
    held(a - b)
}

/// Half a value, rounded to nearest (halves up).
const fn half(a: i64) -> i64 {
    (a + 1) >> 1
}

/// `c(0)/2` = `1/(2 sqrt 2)`, Q15.
const C0_HALF: i64 = 11_585;

/// An internal value as a 16-bit word with `shift` fractional bits dropped: rounded to nearest (halves up), saturated.
const fn word(v: i64, shift: u32) -> i16 {
    let r = (v + (1 << (shift - 1))) >> shift;
    if r > i16::MAX as i64 {
        i16::MAX
    } else if r < i16::MIN as i64 {
        i16::MIN
    } else {
        r as i16
    }
}

/// Lee's 2-point DCT, unnormalised: `Y(k) = sum x(n) cos((2n+1) k pi/4)`.
const fn fdct2(x: [i64; 2]) -> [i64; 2] {
    [add(x[0], x[1]), mul(sub(x[0], x[1]), c::K8)]
}

/// Lee's 4-point DCT, unnormalised.
const fn fdct4(x: [i64; 4]) -> [i64; 4] {
    let g = fdct2([add(x[0], x[3]), add(x[1], x[2])]);
    let h = fdct2([mul(sub(x[0], x[3]), c::K4), mul(sub(x[1], x[2]), c::K12)]);
    [g[0], add(h[0], h[1]), g[1], h[1]]
}

/// H.263's 8-point DCT (`X(k) = c(k)/2 sum x(n) cos((2n+1) k pi/16)`) by Lee's recursion, then the scaling.
const fn fdct8(x: &[i64; 8]) -> [i64; 8] {
    let g = fdct4([add(x[0], x[7]), add(x[1], x[6]), add(x[2], x[5]), add(x[3], x[4])]);
    let h = fdct4([
        mul(sub(x[0], x[7]), c::K2),
        mul(sub(x[1], x[6]), c::K6),
        mul(sub(x[2], x[5]), c::K10),
        mul(sub(x[3], x[4]), c::K14),
    ]);
    let y = [
        g[0],
        add(h[0], h[1]),
        g[1],
        add(h[1], h[2]),
        g[2],
        add(h[2], h[3]),
        g[3],
        h[3],
    ];
    // c(0)/2 = 1/(2 sqrt 2), c(k)/2 = 1/2
    [
        mul(y[0], C0_HALF),
        half(y[1]),
        half(y[2]),
        half(y[3]),
        half(y[4]),
        half(y[5]),
        half(y[6]),
        half(y[7]),
    ]
}

/// Lee's 2-point inverse, unnormalised: `x(n) = sum Y(k) cos((2n+1) k pi/4)`.
const fn idct2(y: [i64; 2]) -> [i64; 2] {
    let h = mul(y[1], c::K8);
    [add(y[0], h), sub(y[0], h)]
}

/// Lee's 4-point inverse, unnormalised.
const fn idct4(y: [i64; 4]) -> [i64; 4] {
    let g = idct2([y[0], y[2]]);
    let h = idct2([y[1], add(y[3], y[1])]);
    let (h0, h1) = (mul(h[0], c::K4), mul(h[1], c::K12));
    [add(g[0], h0), add(g[1], h1), sub(g[1], h1), sub(g[0], h0)]
}

/// H.263's 8-point inverse (`x(n) = sum c(k)/2 X(k) cos((2n+1) k pi/16)`): the scaling, then Lee's recursion.
const fn idct8(x: &[i64; 8]) -> [i64; 8] {
    let y = [
        mul(x[0], C0_HALF),
        half(x[1]),
        half(x[2]),
        half(x[3]),
        half(x[4]),
        half(x[5]),
        half(x[6]),
        half(x[7]),
    ];
    let g = idct4([y[0], y[2], y[4], y[6]]);
    let h = idct4([y[1], add(y[3], y[1]), add(y[5], y[3]), add(y[7], y[5])]);
    let h = [mul(h[0], c::K2), mul(h[1], c::K6), mul(h[2], c::K10), mul(h[3], c::K14)];
    [
        add(g[0], h[0]),
        add(g[1], h[1]),
        add(g[2], h[2]),
        add(g[3], h[3]),
        sub(g[3], h[3]),
        sub(g[2], h[2]),
        sub(g[1], h[1]),
        sub(g[0], h[0]),
    ]
}

#[cfg(test)]
mod tests {
    use super::transform;

    /// No vector takes a value past the datapath ([`super::held`] asserts it): a pass's values are sums of its inputs
    /// with fixed factors, so each is largest where every input is an end of its range.
    #[test]
    fn no_vector_leaves_the_datapath() {
        for ends in 0..256u32 {
            let x = core::array::from_fn(|k| if ends >> k & 1 == 0 { i16::MIN } else { i16::MAX });
            for (inverse, row) in [(false, false), (false, true), (true, false), (true, true)] {
                let _ = transform(&x, inverse, row);
            }
        }
    }
}
