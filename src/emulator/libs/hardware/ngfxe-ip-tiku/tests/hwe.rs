// SPDX-License-Identifier: MPL-2.0

//! The A-DSP's hardware extensions (`ngfxe_ip_tiku::hwe`): the DCT/IDCT's transforms against the formulas, the IDCT
//! against IEEE 1180's accuracy test, and each extension's registers through the code sequences of the A-DSP's routines
//! (SPRU098's macros), operand for operand as the core hands them over.

use ngfxe_ip_tiku::hwe::dct::{self, IN_Q, MID_Q};
use ngfxe_ip_tiku::hwe::{Flow, Hwe, Op, Out, pair};

/// `cos(m pi/16)` for `m` 0-8, to `f64`'s precision: the project's floats take no platform's `cos`, whose last bits
/// differ between platforms.
const COS16: [f64; 9] = [
    1.0,
    0.980_785_280_403_230_4,
    0.923_879_532_511_286_7,
    0.831_469_612_302_545_2,
    core::f64::consts::FRAC_1_SQRT_2,
    0.555_570_233_019_602_3,
    0.382_683_432_365_089_84,
    0.195_090_322_016_128_33,
    0.0,
];

/// `cos(m pi/16)` for any `m`.
fn cos16(m: usize) -> f64 {
    let m = m % 32;
    let m = if m > 16 { 32 - m } else { m };
    if m > 8 { -COS16[16 - m] } else { COS16[m] }
}

/// H.263's 8-point DCT in double precision: `X(k) = c(k)/2 sum x(n) cos((2n+1) k pi/16)`.
fn fdct_ref(x: &[f64; 8]) -> [f64; 8] {
    core::array::from_fn(|k| {
        let ck = if k == 0 { core::f64::consts::FRAC_1_SQRT_2 } else { 1.0 };
        ck / 2.0 * (0..8).map(|n| x[n] * cos16((2 * n + 1) * k)).sum::<f64>()
    })
}

/// Its inverse: `x(n) = sum c(k)/2 X(k) cos((2n+1) k pi/16)`.
fn idct_ref(y: &[f64; 8]) -> [f64; 8] {
    core::array::from_fn(|n| {
        (0..8)
            .map(|k| {
                let ck = if k == 0 { core::f64::consts::FRAC_1_SQRT_2 } else { 1.0 };
                ck / 2.0 * y[k] * cos16((2 * n + 1) * k)
            })
            .sum()
    })
}

/// A 2-D transform of the 8x8 `block` (row-major) by `pass`, columns then rows, as the routines run it.
fn two_d(block: &[[f64; 8]; 8], pass: impl Fn(&[f64; 8]) -> [f64; 8]) -> [[f64; 8]; 8] {
    let mut mid = [[0.0; 8]; 8];
    for j in 0..8 {
        let col: [f64; 8] = core::array::from_fn(|i| block[i][j]);
        mid[j] = pass(&col);
    }
    let mut out = [[0.0; 8]; 8];
    for k in 0..8 {
        let v: [f64; 8] = core::array::from_fn(|j| mid[j][k]);
        out[k] = pass(&v);
    }
    out
}

/// The extension's 2-D transform of `block`, its input scaled as the A-DSP's routines scale it (by 8).
fn hwe_2d(block: &[[i32; 8]; 8], inverse: bool) -> [[i16; 8]; 8] {
    let mut mid = [[0i16; 8]; 8];
    for j in 0..8 {
        let col: [i16; 8] = core::array::from_fn(|i| (block[i][j] << IN_Q) as i16);
        mid[j] = dct::transform(&col, inverse, false);
    }
    let mut out = [[0i16; 8]; 8];
    for k in 0..8 {
        let v: [i16; 8] = core::array::from_fn(|j| mid[j][k]);
        out[k] = dct::transform(&v, inverse, true);
    }
    out
}

#[test]
fn the_multipliers_are_one_over_twice_the_cosines_at_18_bits() {
    use dct::c;
    for (k, q) in [
        (2, c::K2),
        (6, c::K6),
        (10, c::K10),
        (14, c::K14),
        (4, c::K4),
        (12, c::K12),
        (8, c::K8),
    ] {
        // cos(k pi/32) for an even k is cos((k/2) pi/16)
        let exact = 32768.0 / (2.0 * cos16(k / 2));
        assert!((q as f64 - exact).abs() <= 0.5, "k = {k}: {q} for {exact}");
        assert!(q < 1 << 17, "k = {k}: 18 bits signed");
    }
}

#[test]
fn one_pass_follows_the_formulas() {
    // a column pass of whole numbers scaled by 8 gives the transform with MID_Q fractional bits; a row pass of MID_Q
    // gives whole numbers
    let mut seed = 0x1234_5678u32;
    let mut rnd = |span: i32| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (seed >> 8) as i32 % (2 * span + 1) - span
    };
    for _ in 0..2000 {
        let x: [i32; 8] = core::array::from_fn(|_| rnd(255));
        let xf = x.map(f64::from);
        let words = x.map(|v| (v << IN_Q) as i16);
        let col = dct::transform(&words, false, false);
        let want = fdct_ref(&xf);
        for k in 0..8 {
            let got = f64::from(col[k]) / f64::from(1 << MID_Q);
            assert!(
                (got - want[k]).abs() <= 1.0 / 16.0,
                "forward {x:?}: {k} {got} {}",
                want[k]
            );
        }
        let y: [i32; 8] = core::array::from_fn(|_| rnd(1000));
        let yf = y.map(f64::from);
        let words = y.map(|v| (v << MID_Q) as i16);
        let row = dct::transform(&words, true, true);
        let want = idct_ref(&yf);
        for n in 0..8 {
            // the rounding to whole numbers, and the 18-bit multipliers' error at these magnitudes near a half
            assert!(
                (f64::from(row[n]) - want[n]).abs() <= 0.5 + 0.05,
                "inverse {y:?}: {n} {} {}",
                row[n],
                want[n]
            );
        }
    }
}

#[test]
fn the_forward_2d_transform_is_h263s_to_within_one() {
    let mut seed = 99u32;
    let mut rnd = |lo: i32, hi: i32| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        lo + (seed >> 8) as i32 % (hi - lo + 1)
    };
    let (mut sq, mut n) = (0.0, 0.0);
    for b in 0..2000 {
        // pictures (0..255) and residuals (-255..255)
        let lo = if b % 2 == 0 { 0 } else { -255 };
        let block: [[i32; 8]; 8] = core::array::from_fn(|_| core::array::from_fn(|_| rnd(lo, 255)));
        let got = hwe_2d(&block, false);
        let want = two_d(&block.map(|r| r.map(f64::from)), fdct_ref);
        for k in 0..8 {
            for u in 0..8 {
                let e = f64::from(got[k][u]) - want[k][u];
                assert!(e.abs() <= 1.0, "block {b}: ({k}, {u}) {} for {}", got[k][u], want[k][u]);
                sq += e * e;
                n += 1.0;
            }
        }
    }
    assert!(sq / n < 0.1, "mean square error {}", sq / n);
}

/// IEEE 1180-1990's random generator (its annex): an integer in `[-l, h]`.
struct Ieee1180Rng(i64);

impl Ieee1180Rng {
    fn next(&mut self, l: i64, h: i64) -> i64 {
        self.0 = (self.0.wrapping_mul(1_103_515_245).wrapping_add(12_345)) & 0xFFFF_FFFF;
        let i = self.0 & 0x7FFF_FFFE;
        let x = (i as f64) / f64::from(0x7FFF_FFFFu32) * (l + h + 1) as f64;
        x as i64 - l
    }
}

/// IEEE 1180's test of the extension's inverse 2-D transform: for each range (and its sign reversed), 10,000 random
/// blocks of pixels, their forward DCT in double precision rounded and clipped to 12 bits, then the inverse here (its
/// input scaled by 8, as the A-DSP's routine scales it) against the inverse in double precision, both rounded and
/// clipped to [-256, 255]: the peak error at most 1, the mean square error at most 0.06 a pixel and 0.02 overall, the
/// mean error at most 0.015 a pixel and 0.0015 overall.
#[test]
fn the_inverse_meets_ieee_1180() {
    let clip = |v: f64, lo: f64, hi: f64| v.round().clamp(lo, hi);
    for (l, h) in [(256, 255), (5, 5), (300, 300)] {
        for sign in [1.0, -1.0] {
            let mut rng = Ieee1180Rng(1);
            let mut err_sum = [[0.0f64; 8]; 8];
            let mut sq_sum = [[0.0f64; 8]; 8];
            let mut peak = 0.0f64;
            let blocks = 10_000;
            for _ in 0..blocks {
                let pixels: [[f64; 8]; 8] = core::array::from_fn(|_| core::array::from_fn(|_| rng.next(l, h) as f64));
                let coefs = two_d(&pixels, fdct_ref).map(|r| r.map(|v| clip(sign * v, -2048.0, 2047.0)));
                let want = two_d(&coefs, idct_ref).map(|r| r.map(|v| clip(v, -256.0, 255.0)));
                let got = hwe_2d(&coefs.map(|r| r.map(|v| v as i32)), true);
                for i in 0..8 {
                    for j in 0..8 {
                        let g = f64::from(got[i][j]).clamp(-256.0, 255.0);
                        let e = g - want[i][j];
                        peak = peak.max(e.abs());
                        err_sum[i][j] += e;
                        sq_sum[i][j] += e * e;
                    }
                }
            }
            let n = f64::from(blocks);
            let what = format!("range [-{l}, {h}], sign {sign}");
            assert!(peak <= 1.0, "{what}: peak error {peak}");
            let (mut all_err, mut all_sq) = (0.0, 0.0);
            for i in 0..8 {
                for j in 0..8 {
                    assert!((err_sum[i][j] / n).abs() <= 0.015, "{what}: mean error at ({i}, {j})");
                    assert!(sq_sum[i][j] / n <= 0.06, "{what}: mean square error at ({i}, {j})");
                    all_err += err_sum[i][j];
                    all_sq += sq_sum[i][j];
                }
            }
            assert!(
                (all_err / (64.0 * n)).abs() <= 0.0015,
                "{what}: overall mean error {}",
                all_err / (64.0 * n)
            );
            assert!(
                all_sq / (64.0 * n) <= 0.02,
                "{what}: overall mean square error {}",
                all_sq / (64.0 * n)
            );
        }
    }
    // a block of zeros gives zeros
    assert_eq!(hwe_2d(&[[0; 8]; 8], true), [[0; 8]; 8]);
}

/// A memory of 16-bit words and the pointers the routines run on: AR0-AR7, T0, T1, two accumulators.
struct Machine {
    m: Vec<i16>,
    ar: [usize; 8],
    t0: usize,
    t1: usize,
    ac: [u64; 2],
}

/// A pointer's modification after an access.
#[derive(Clone, Copy)]
enum Md {
    /// `*ARn+` (by 1, a long word's by 2).
    Inc,
    /// `*(ARn + T0)`.
    PlusT0,
    /// `*(ARn - T1)`.
    MinusT1,
}

/// One extension instruction: its code, its `Xmem`/`Ymem` loads, the accumulator it writes and the long store beside it
/// (the accumulator stored, through which pointer).
#[derive(Clone, Copy)]
struct Ins {
    code: u8,
    xy: Option<((usize, Md), (usize, Md))>,
    acy: usize,
    store: Option<(usize, usize)>,
}

impl Machine {
    fn at(&mut self, (r, md): (usize, Md), long: bool) -> usize {
        let a = self.ar[r];
        self.ar[r] = match md {
            Md::Inc => a + if long { 2 } else { 1 },
            Md::PlusT0 => a + self.t0,
            Md::MinusT1 => a - self.t1,
        };
        a
    }

    /// Runs `ins` on `hwe` as the core runs a `copr()` bundle: the store's accumulator as the bundle began, the loads,
    /// the operation, its result to ACy.
    fn run(&mut self, hwe: &mut Hwe, ins: &Ins) {
        let stored = ins.store.map(|(acc, r)| (self.ac[acc], r));
        let mem = match ins.xy {
            Some((x, y)) => {
                let (xa, ya) = (self.at(x, false), self.at(y, false));
                [self.m[xa] as u16, self.m[ya] as u16, 0]
            }
            None => [0; 3],
        };
        let other = self.ac[1 - ins.acy];
        let o = hwe.run(&Op {
            code: ins.code,
            flow: if ins.xy.is_some() { Flow::Xy } else { Flow::Acc },
            acx: other,
            acy: self.ac[ins.acy],
            mem,
        });
        if let Some((v, r)) = stored {
            let a = self.at((r, Md::Inc), true);
            self.m[a] = (v >> 16) as u16 as i16;
            self.m[a + 1] = v as u16 as i16;
        }
        if let Some(v) = o.acy {
            self.ac[ins.acy] = v;
        }
    }
}

/// `HWE_DCT_8x8` or `HWE_IDCT_8x8` (SPRU098 appendix A; the A-DSP's at 0x823175 and 0x817DC5), as a list of
/// instructions over the registers SPRU098's example 2-2 sets: AR1, AR2 the block's even and odd rows, AR3 the 9x8
/// intermediate buffer, AR4, AR5 its rows 1 and 2, AR6 the output, T0 = 16, T1 = 47.
fn macro_8x8(inverse: bool) -> Vec<Ins> {
    let c = if inverse { dct::code::IDCT } else { dct::code::DCT };
    let ld = |code, (e, o): (usize, usize), md, acy| Ins {
        code,
        xy: Some(((o, md), (e, md))),
        acy,
        store: None,
    };
    let out = |code, acy, store| Ins {
        code,
        xy: None,
        acy,
        store: Some(store),
    };
    let mut v = Vec::new();
    let col = (1, 2);
    let row = (4, 5);
    // load column 0
    v.push(ld(c[0], col, Md::PlusT0, 0));
    v.push(ld(c[5], col, Md::PlusT0, 1));
    v.push(ld(c[6], col, Md::PlusT0, 0));
    v.push(ld(c[7], col, Md::MinusT1, 1));
    // seven times: load column i+1, execute column i, store column i-1
    let window = |v: &mut Vec<Ins>, from: (usize, usize), into: usize, cycle8: u8| {
        v.push(ld(c[0], from, Md::PlusT0, 0));
        v.push(out(c[1], 1, (0, into)));
        v.push(out(c[2], 0, (1, into)));
        v.push(out(c[3], 1, (0, into)));
        v.push(out(c[4], 0, (1, into)));
        v.push(ld(c[5], from, Md::PlusT0, 1));
        v.push(ld(c[6], from, Md::PlusT0, 0));
        v.push(ld(cycle8, from, Md::MinusT1, 1));
    };
    for _ in 0..7 {
        window(&mut v, col, 3, c[7]);
    }
    // load row 0, execute column 7, store column 6; between the passes
    window(&mut v, row, 3, c[7]);
    v.push(Ins {
        code: c[9],
        xy: None,
        acy: 1,
        store: None,
    });
    // load row 1, execute row 0, store column 7
    v.push(ld(c[0], row, Md::PlusT0, 0));
    v.push(out(c[1], 1, (0, 3)));
    v.push(out(c[2], 0, (1, 3)));
    v.push(out(c[3], 1, (0, 3)));
    v.push(out(c[4], 0, (1, 3)));
    // eight times: load row i+1, execute row i, store row i-1 (the output)
    for _ in 0..8 {
        v.push(ld(c[5], row, Md::PlusT0, 1));
        v.push(ld(c[6], row, Md::PlusT0, 0));
        v.push(ld(c[8], row, Md::MinusT1, 1));
        v.push(ld(c[0], row, Md::PlusT0, 0));
        v.push(out(c[1], 1, (0, 6)));
        v.push(out(c[2], 0, (1, 6)));
        v.push(out(c[3], 1, (0, 6)));
        v.push(out(c[4], 0, (1, 6)));
    }
    v
}

/// The routine on `block` (row-major, whole numbers, scaled by 8 as the A-DSP's routines scale it), its buffers'
/// garbage seeded: the output, row by row.
fn routine(hwe: &mut Hwe, block: &[[i32; 8]; 8], inverse: bool) -> [[i16; 8]; 8] {
    const INPUT: usize = 0x000;
    const INTERIM: usize = 0x100;
    const OUTPUT: usize = 0x200;
    let mut m = vec![0x5A5Ai16; 0x300];
    for i in 0..8 {
        for j in 0..8 {
            m[INPUT + 8 * i + j] = (block[i][j] << IN_Q) as i16;
        }
    }
    let mut x = Machine {
        m,
        ar: [0, INPUT, INPUT + 8, INTERIM, INTERIM + 8, INTERIM + 16, OUTPUT, 0],
        t0: 16,
        t1: 47,
        ac: [0x12_3456_789A, 0x0F_EDCB_A987],
    };
    for ins in macro_8x8(inverse) {
        x.run(hwe, &ins);
    }
    core::array::from_fn(|i| core::array::from_fn(|j| x.m[OUTPUT + 8 * i + j]))
}

#[test]
fn the_routines_cycles_give_the_2d_transforms() {
    // the code's own sequence through the registers gives what the passes give, for either transform, a block after
    // another (the first vector's garbage, the stale value the special code replaces)
    let mut hwe = Hwe::new();
    let mut seed = 7u32;
    let mut rnd = |lo: i32, hi: i32| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        lo + (seed >> 8) as i32 % (hi - lo + 1)
    };
    for b in 0..200 {
        let inverse = b % 2 == 1;
        let (lo, hi) = if inverse { (-300, 300) } else { (-255, 255) };
        let block: [[i32; 8]; 8] = core::array::from_fn(|_| core::array::from_fn(|_| rnd(lo, hi)));
        assert_eq!(
            routine(&mut hwe, &block, inverse),
            hwe_2d(&block, inverse),
            "block {b} ({})",
            if inverse { "IDCT" } else { "DCT" }
        );
    }
    assert_eq!(hwe.n_nops, 0);
}

#[test]
fn codes_the_extension_does_not_take_write_nothing() {
    let mut hwe = Hwe::new();
    for code in [0x30u8, 0x3D, 0x31, 0x60, 0x80, 0xE5] {
        let o = hwe.run(&Op {
            code,
            flow: Flow::Acc,
            acx: 1,
            acy: 2,
            mem: [3, 4, 5],
        });
        assert_eq!(o, Out::default(), "{code:02X}");
    }
    assert_eq!(hwe.n_nops, 6);
    assert_eq!(pair(0x8000, 0x0001), 0xFF_8000_0001);
    assert_eq!(pair(0x7FFF, 0xFFFF), 0x00_7FFF_FFFF);
}
