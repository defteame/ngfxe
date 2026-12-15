// SPDX-License-Identifier: MPL-2.0

//! CMYK to sRGB through an ICC profile's device-to-PCS table: the colours a press photo was separated with, as its own
//! profile says they print, shown on a screen.
//!
//! What is read (ICC.1 v2, the version press photos of the period carry): the header's data colour space (`CMYK`) and
//! connection space (`Lab ` or `XYZ `), and the `A2B0` tag (perceptual; `A2B1` when there is no `A2B0`) of type
//! `mft2` (lut16) or `mft1` (lut8) — per input channel a 1-D table, a 4-D grid of PCS values, per output channel a
//! 1-D table. Evaluated as a colour-management module does: each input through its table (linear between entries),
//! the grid linear in the first input between two tetrahedral interpolations of the other three, each output
//! through its table; then the PCS value to sRGB — Lab to XYZ (D50), the Bradford-adapted sRGB matrix, the sRGB
//! curve — relative colorimetric, no black-point compensation. A profile of another kind (`mAB`, a matrix, another
//! colour space) is refused, and the caller falls back to the naive formula. The sRGB curve's power is `libm`'s, pure
//! Rust: the decoded original, which the cutout is held to pixel for pixel, is the same on every machine.

use std::collections::BTreeMap;

use ngfxe_bytes::endian::{be_u16, be_u32};

/// A PCS white (D50), `X`, `Y`, `Z`.
const D50: [f64; 3] = [0.9642, 1.0, 0.8249];

/// XYZ (D50) to linear sRGB: the sRGB primaries adapted to D50 with the Bradford transform, inverted.
const XYZ_D50_TO_SRGB: [[f64; 3]; 3] = [
    [3.133_856_1, -1.616_866_7, -0.490_614_6],
    [-0.978_768_4, 1.916_141_5, 0.033_454_0],
    [0.071_945_3, -0.228_991_4, 1.405_242_7],
];

/// The connection space a table's outputs are in.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Pcs {
    Lab,
    Xyz,
}

/// A CMYK profile's device-to-PCS table.
#[derive(Clone, Debug)]
pub struct CmykProfile {
    pcs: Pcs,
    /// lut16 (`mft2`) or lut8 (`mft1`): the PCS encoding differs.
    wide: bool,
    grid: usize,
    /// Per input channel, its table, 0..=1.
    input: [Vec<f32>; 4],
    /// The grid: `grid⁴ × 3` values, 0..=1, the first input the slowest.
    clut: Vec<f32>,
    /// Per output channel, its table, 0..=1.
    output: [Vec<f32>; 3],
}

/// A value of a 1-D table at `v` in 0..=1, linear between entries.
fn curve(t: &[f32], v: f32) -> f32 {
    let n = t.len();
    if n < 2 {
        return t.first().copied().unwrap_or(v);
    }
    let p = v.clamp(0.0, 1.0) * (n - 1) as f32;
    let i = (p.floor() as usize).min(n - 2);
    let f = p - i as f32;
    t[i] + (t[i + 1] - t[i]) * f
}

impl CmykProfile {
    /// The table of an ICC profile's bytes.
    ///
    /// # Errors
    /// Why the profile is not one this module evaluates.
    pub fn parse(icc: &[u8]) -> Result<CmykProfile, String> {
        if icc.len() < 132 || icc.get(36..40) != Some(b"acsp") {
            return Err("not an ICC profile".to_owned());
        }
        if icc.get(16..20) != Some(b"CMYK") {
            return Err("not a CMYK profile".to_owned());
        }
        let pcs = match icc.get(20..24) {
            Some(b"Lab ") => Pcs::Lab,
            Some(b"XYZ ") => Pcs::Xyz,
            _ => return Err("a profile of an unknown connection space".to_owned()),
        };
        let n = be_u32(icc, 128).ok_or("no tag table")? as usize;
        let mut tags = BTreeMap::new();
        for k in 0..n.min(1024) {
            let e = 132 + 12 * k;
            let (Some(sig), Some(off), Some(len)) = (icc.get(e..e + 4), be_u32(icc, e + 4), be_u32(icc, e + 8)) else {
                return Err("a tag table past the end".to_owned());
            };
            tags.insert(sig.to_vec(), (off as usize, len as usize));
        }
        let (off, len) = tags
            .get(b"A2B0".as_slice())
            .or_else(|| tags.get(b"A2B1".as_slice()))
            .copied()
            .ok_or("no A2B0 table")?;
        let t = icc.get(off..off + len).ok_or("an A2B0 table past the end")?;
        let wide = match t.get(..4) {
            Some(b"mft2") => true,
            Some(b"mft1") => false,
            _ => return Err("an A2B0 table of a type other than lut16 or lut8".to_owned()),
        };
        let (inputs, outputs, grid) = (usize::from(t[8]), usize::from(t[9]), usize::from(t[10]));
        if inputs != 4 || outputs != 3 || grid < 2 {
            return Err(format!(
                "an A2B0 table of {inputs} inputs, {outputs} outputs, grid {grid}"
            ));
        }
        let (in_n, out_n, mut at) = if wide {
            (
                usize::from(be_u16(t, 48).ok_or("cut short")?),
                usize::from(be_u16(t, 50).ok_or("cut short")?),
                52,
            )
        } else {
            (256, 256, 48)
        };
        let unit = if wide { 2 } else { 1 };
        let read = |at: usize, count: usize| -> Result<Vec<f32>, String> {
            let bytes = t.get(at..at + count * unit).ok_or("a table past the end")?;
            Ok(if wide {
                bytes
                    .chunks_exact(2)
                    .map(|c| f32::from(u16::from_be_bytes([c[0], c[1]])) / 65535.0)
                    .collect()
            } else {
                bytes.iter().map(|&v| f32::from(v) / 255.0).collect()
            })
        };
        let mut input: [Vec<f32>; 4] = Default::default();
        for table in &mut input {
            *table = read(at, in_n)?;
            at += in_n * unit;
        }
        let cells = grid.pow(4) * 3;
        let clut = read(at, cells)?;
        at += cells * unit;
        let mut output: [Vec<f32>; 3] = Default::default();
        for table in &mut output {
            *table = read(at, out_n)?;
            at += out_n * unit;
        }
        Ok(CmykProfile {
            pcs,
            wide,
            grid,
            input,
            clut,
            output,
        })
    }

    /// The grid's value `c` at integer coordinates.
    fn cell(&self, i: [usize; 4], c: usize) -> f32 {
        let g = self.grid;
        self.clut[(((i[0] * g + i[1]) * g + i[2]) * g + i[3]) * 3 + c]
    }

    /// The grid at the first input's index `k` and the other three's fractional position, tetrahedrally.
    fn tetra(&self, k: usize, base: [usize; 3], f: [f32; 3], out: &mut [f32; 3]) {
        let g1 = self.grid - 1;
        let (x0, y0, z0) = (base[0], base[1], base[2]);
        let (x1, y1, z1) = ((x0 + 1).min(g1), (y0 + 1).min(g1), (z0 + 1).min(g1));
        let (rx, ry, rz) = (f[0], f[1], f[2]);
        let d = |x: usize, y: usize, z: usize, c: usize| self.cell([k, x, y, z], c);
        for (c, o) in out.iter_mut().enumerate() {
            let c0 = d(x0, y0, z0, c);
            let (c1, c2, c3) = if rx >= ry && ry >= rz {
                (
                    d(x1, y0, z0, c) - c0,
                    d(x1, y1, z0, c) - d(x1, y0, z0, c),
                    d(x1, y1, z1, c) - d(x1, y1, z0, c),
                )
            } else if rx >= rz && rz >= ry {
                (
                    d(x1, y0, z0, c) - c0,
                    d(x1, y1, z1, c) - d(x1, y0, z1, c),
                    d(x1, y0, z1, c) - d(x1, y0, z0, c),
                )
            } else if rz >= rx && rx >= ry {
                (
                    d(x1, y0, z1, c) - d(x0, y0, z1, c),
                    d(x1, y1, z1, c) - d(x1, y0, z1, c),
                    d(x0, y0, z1, c) - c0,
                )
            } else if ry >= rx && rx >= rz {
                (
                    d(x1, y1, z0, c) - d(x0, y1, z0, c),
                    d(x0, y1, z0, c) - c0,
                    d(x1, y1, z1, c) - d(x1, y1, z0, c),
                )
            } else if ry >= rz && rz >= rx {
                (
                    d(x1, y1, z1, c) - d(x0, y1, z1, c),
                    d(x0, y1, z0, c) - c0,
                    d(x0, y1, z1, c) - d(x0, y1, z0, c),
                )
            } else {
                (
                    d(x1, y1, z1, c) - d(x0, y1, z1, c),
                    d(x0, y1, z1, c) - d(x0, y0, z1, c),
                    d(x0, y0, z1, c) - c0,
                )
            };
            *o = c0 + c1 * rx + c2 * ry + c3 * rz;
        }
    }

    /// The PCS value of a CMYK sample (each 0..=1), as the table encodes it (0..=1 each).
    fn eval(&self, cmyk: [f32; 4]) -> [f32; 3] {
        let g1 = (self.grid - 1) as f32;
        let mut pos = [0.0f32; 4];
        for (i, p) in pos.iter_mut().enumerate() {
            *p = curve(&self.input[i], cmyk[i]) * g1;
        }
        let base = |p: f32| (p.floor() as usize).min(self.grid - 2);
        let b = [base(pos[0]), base(pos[1]), base(pos[2]), base(pos[3])];
        let f = [
            pos[0] - b[0] as f32,
            pos[1] - b[1] as f32,
            pos[2] - b[2] as f32,
            pos[3] - b[3] as f32,
        ];
        let mut lo = [0.0f32; 3];
        let mut hi = [0.0f32; 3];
        self.tetra(b[0], [b[1], b[2], b[3]], [f[1], f[2], f[3]], &mut lo);
        self.tetra(b[0] + 1, [b[1], b[2], b[3]], [f[1], f[2], f[3]], &mut hi);
        let mut out = [0.0f32; 3];
        for c in 0..3 {
            out[c] = curve(&self.output[c], lo[c] + (hi[c] - lo[c]) * f[0]);
        }
        out
    }

    /// The table's PCS value as XYZ (D50).
    fn xyz(&self, pcs: [f32; 3]) -> [f64; 3] {
        let [u0, u1, u2] = pcs.map(f64::from);
        match self.pcs {
            Pcs::Xyz => {
                // u1Fixed15: 0x8000 is 1.0
                let k = 65535.0 / 32768.0;
                [u0 * k, u1 * k, u2 * k]
            }
            Pcs::Lab => {
                // v2 encodings: lut16's L* 0..100 over 0..0xFF00, a*, b* -128..127.996 over 0..0xFFFF; lut8's over 0..255
                let (l, a, b) = if self.wide {
                    (
                        u0 * 65535.0 / 652.8,
                        u1 * 65535.0 / 256.0 - 128.0,
                        u2 * 65535.0 / 256.0 - 128.0,
                    )
                } else {
                    (u0 * 100.0, u1 * 255.0 - 128.0, u2 * 255.0 - 128.0)
                };
                lab_to_xyz(l, a, b)
            }
        }
    }
}

/// CIELAB (D50) to XYZ (D50).
fn lab_to_xyz(l: f64, a: f64, b: f64) -> [f64; 3] {
    let fy = (l + 16.0) / 116.0;
    let fx = fy + a / 500.0;
    let fz = fy - b / 200.0;
    let eps = 6.0 / 29.0;
    let finv = |t: f64| {
        if t > eps {
            t * t * t
        } else {
            3.0 * eps * eps * (t - 4.0 / 29.0)
        }
    };
    [D50[0] * finv(fx), D50[1] * finv(fy), D50[2] * finv(fz)]
}

/// The sRGB curve (IEC 61966-2-1): a linear value 0..=1 encoded, 0..=1; the power by `libm`.
fn srgb(v: f64) -> f64 {
    if v <= 0.003_130_8 {
        12.92 * v
    } else {
        1.055 * libm::pow(v, 1.0 / 2.4) - 0.055
    }
}

/// The sRGB curve, linear 0..=1 to 8 bits: a table of 4097 steps (linear between them).
struct SrgbCurve {
    table: Vec<f32>,
}

impl SrgbCurve {
    const STEPS: usize = 4096;

    fn new() -> SrgbCurve {
        let table = (0..=SrgbCurve::STEPS)
            .map(|i| (srgb(i as f64 / SrgbCurve::STEPS as f64) * 255.0) as f32)
            .collect();
        SrgbCurve { table }
    }

    fn encode(&self, v: f64) -> u8 {
        let p = v.clamp(0.0, 1.0) as f32 * SrgbCurve::STEPS as f32;
        let i = (p.floor() as usize).min(SrgbCurve::STEPS - 1);
        let f = p - i as f32;
        let e = self.table[i] + (self.table[i + 1] - self.table[i]) * f;
        e.round().clamp(0.0, 255.0) as u8
    }
}

/// CMYK samples to sRGB: through a profile's table, or without one the naive `(1 - c)(1 - k)`; the
/// last conversions kept, a press photo repeating its colours (its white ground, above all).
pub struct CmykToSrgb {
    profile: Option<CmykProfile>,
    curve: SrgbCurve,
    cache: Vec<(u32, [u8; 3])>,
}

impl CmykToSrgb {
    const CACHE: usize = 1 << 14;

    /// A converter through `profile` (none: the naive formula).
    #[must_use]
    pub fn new(profile: Option<CmykProfile>) -> CmykToSrgb {
        CmykToSrgb {
            profile,
            curve: SrgbCurve::new(),
            cache: vec![(u32::MAX, [0; 3]); CmykToSrgb::CACHE],
        }
    }

    /// One pixel's CMYK (8 bits each, 255 = full ink) as sRGB.
    pub fn convert(&mut self, cmyk: [u8; 4]) -> [u8; 3] {
        let key = u32::from_be_bytes(cmyk);
        // a multiplicative hash of the four inks into the cache's slots (u32::MAX, all inks full, is never a key: it
        // is converted every time)
        let slot = (key.wrapping_mul(0x9E37_79B1) >> 18) as usize % CmykToSrgb::CACHE;
        if key != u32::MAX && self.cache[slot].0 == key {
            return self.cache[slot].1;
        }
        let rgb = self.compute(cmyk);
        self.cache[slot] = (key, rgb);
        rgb
    }

    fn compute(&self, cmyk: [u8; 4]) -> [u8; 3] {
        let Some(p) = &self.profile else {
            let [c, m, y, k] = cmyk.map(u32::from);
            let ch = |x: u32| u8::try_from((255 - x) * (255 - k) / 255).unwrap_or(0);
            return [ch(c), ch(m), ch(y)];
        };
        let pcs = p.eval(cmyk.map(|v| f32::from(v) / 255.0));
        let xyz = p.xyz(pcs);
        let m = &XYZ_D50_TO_SRGB;
        let lin = |r: usize| m[r][0] * xyz[0] + m[r][1] * xyz[1] + m[r][2] * xyz[2];
        [
            self.curve.encode(lin(0)),
            self.curve.encode(lin(1)),
            self.curve.encode(lin(2)),
        ]
    }
}

/// A synthetic CMYK profile (the tests' fixture): a lut16 `A2B0` over Lab whose grid holds `f(c, m, y, k)` at each
/// of its `grid⁴` points, identity curves of `entries` entries.
#[cfg(test)]
#[must_use]
pub(crate) fn synthesize(grid: u8, entries: u16, f: impl Fn([f32; 4]) -> [f32; 3]) -> Vec<u8> {
    let g = usize::from(grid);
    let n = usize::from(entries);
    let mut t = Vec::new();
    t.extend_from_slice(b"mft2");
    t.extend_from_slice(&[0; 4]);
    t.extend_from_slice(&[4, 3, grid, 0]);
    for i in 0..9 {
        // the identity matrix, s15Fixed16 (unused for a CMYK input)
        let v: u32 = if i % 4 == 0 { 0x0001_0000 } else { 0 };
        t.extend_from_slice(&v.to_be_bytes());
    }
    t.extend_from_slice(&entries.to_be_bytes());
    t.extend_from_slice(&entries.to_be_bytes());
    let ramp = |t: &mut Vec<u8>| {
        for i in 0..n {
            let v = u16::try_from(i * 65535 / (n - 1).max(1)).unwrap_or(u16::MAX);
            t.extend_from_slice(&v.to_be_bytes());
        }
    };
    for _ in 0..4 {
        ramp(&mut t);
    }
    let q = |v: f32| (v.clamp(0.0, 1.0) * 65535.0).round() as u16;
    for i0 in 0..g {
        for i1 in 0..g {
            for i2 in 0..g {
                for i3 in 0..g {
                    let at = |i: usize| i as f32 / (g - 1) as f32;
                    for v in f([at(i0), at(i1), at(i2), at(i3)]) {
                        t.extend_from_slice(&q(v).to_be_bytes());
                    }
                }
            }
        }
    }
    for _ in 0..3 {
        ramp(&mut t);
    }
    let tag_at = 128 + 4 + 12;
    let size = tag_at + t.len();
    let mut p = vec![0u8; 128];
    p[0..4].copy_from_slice(&u32::try_from(size).unwrap_or(0).to_be_bytes());
    p[12..16].copy_from_slice(b"prtr");
    p[16..20].copy_from_slice(b"CMYK");
    p[20..24].copy_from_slice(b"Lab ");
    p[36..40].copy_from_slice(b"acsp");
    p.extend_from_slice(&1u32.to_be_bytes());
    p.extend_from_slice(b"A2B0");
    p.extend_from_slice(&u32::try_from(tag_at).unwrap_or(0).to_be_bytes());
    p.extend_from_slice(&u32::try_from(t.len()).unwrap_or(0).to_be_bytes());
    p.extend_from_slice(&t);
    p
}

/// The lut16 Lab encoding of `L*`, `a*`, `b*` (the synthetic profiles' grid values).
#[cfg(test)]
#[must_use]
pub(crate) fn lab16(l: f32, a: f32, b: f32) -> [f32; 3] {
    [
        l * 652.8 / 65535.0,
        (a + 128.0) * 256.0 / 65535.0,
        (b + 128.0) * 256.0 / 65535.0,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A profile that prints "white less the inks": L* falls with the sum of the inks, no colour.
    fn grey_profile() -> Vec<u8> {
        synthesize(5, 256, |[c, m, y, k]| {
            let ink = ((c + m + y) / 3.0 + k).min(1.0);
            lab16(100.0 * (1.0 - ink), 0.0, 0.0)
        })
    }

    #[test]
    fn a_profile_reads_and_converts() {
        let p = CmykProfile::parse(&grey_profile()).unwrap();
        let mut conv = CmykToSrgb::new(Some(p));
        assert_eq!(
            conv.convert([0, 0, 0, 0]),
            [255, 255, 255],
            "no ink: the PCS white is sRGB white"
        );
        assert_eq!(conv.convert([0, 0, 0, 255]), [0, 0, 0], "full black: L* 0");
        // half black: L* 50 is sRGB 119 (the curve's), grey
        let g = conv.convert([0, 0, 0, 128]);
        assert!(g[0] == g[1] && g[1] == g[2], "{g:?}");
        assert!((117..=121).contains(&g[0]), "{g:?}");
        // the cache answers the same
        assert_eq!(conv.convert([0, 0, 0, 128]), g);
    }

    #[test]
    fn the_srgb_curve_is_the_same_on_every_machine() {
        // libm's power, where MSVC's `powf` gave 0.04689209830182856 (its last bit up two)
        let e = srgb(15.0 / 4096.0);
        assert_eq!(e.to_bits(), 0x3fa8_023d_b94b_59f7, "{e:?}");
        assert_eq!(srgb(0.0), 0.0);
        assert_eq!(srgb(0.003_130_8), 12.92 * 0.003_130_8, "the linear part");
        assert!((srgb(1.0) - 1.0).abs() < 1e-15);
    }

    #[test]
    fn the_grid_interpolates_between_its_points() {
        // L* linear in the black ink on a coarse grid: between points too
        let p = CmykProfile::parse(&synthesize(3, 2, |[_, _, _, k]| lab16(100.0 - 60.0 * k, 10.0, -20.0))).unwrap();
        for k in [0.0f32, 0.1, 0.25, 0.5, 0.8, 1.0] {
            let [l, a, b] = p.eval([0.0, 0.0, 0.0, k]);
            let l = l * 65535.0 / 652.8;
            assert!((l - (100.0 - 60.0 * k)).abs() < 0.02, "k {k}: L* {l}");
            assert!((a * 65535.0 / 256.0 - 128.0 - 10.0).abs() < 0.02);
            assert!((b * 65535.0 / 256.0 - 128.0 + 20.0).abs() < 0.02);
        }
    }

    #[test]
    fn what_is_not_a_cmyk_lut_is_refused() {
        assert!(CmykProfile::parse(b"short").is_err());
        let mut p = grey_profile();
        p[16..20].copy_from_slice(b"RGB ");
        assert!(CmykProfile::parse(&p).is_err());
        let mut p = grey_profile();
        p[144..148].copy_from_slice(b"mAB ");
        assert!(CmykProfile::parse(&p).is_err());
    }

    #[test]
    fn lab_white_and_black() {
        let w = lab_to_xyz(100.0, 0.0, 0.0);
        assert!((w[0] - D50[0]).abs() < 1e-9 && (w[1] - 1.0).abs() < 1e-9 && (w[2] - D50[2]).abs() < 1e-9);
        assert_eq!(lab_to_xyz(0.0, 0.0, 0.0), [0.0, 0.0, 0.0]);
    }
}
