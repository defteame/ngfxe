// SPDX-License-Identifier: MPL-2.0

//! A picture's edges near an outline: its luminance, lightly blurred ([`Luma`]), and the strongest edge along an
//! outline's normal ([`Luma::probe`]); an outline's score against them ([`score`]) and its wobbles ([`wobbles`]).
//! The score decides whether `cargo xtask skins check` passes an outline, so its float maths are `libm`'s (the blur's
//! weights, the turns), pure Rust: every build scores alike.

use super::curve::{At, Curve, P, unit};
use crate::geom::{add, cross, dot, mul, norm, ring_distance, seg_distance, sub};
use crate::image::Picture;

/// How far either way along the normal an edge is looked for, outline pixels.
pub const REACH: f64 = 4.0;

/// The blur's standard deviation, picture pixels: enough to steady the gradient of a JPEG's blocks, little enough to
/// keep a groove's two walls apart.
pub const SIGMA: f64 = 1.0;

/// The weakest edge taken, luminance levels a pixel (0–255 a pixel's range): below it the picture shows no edge.
pub const FLOOR: f64 = 3.0;

/// The share of a key's median edge strength a sample's edge must reach to count.
pub const RELATIVE: f64 = 0.3;

/// What an outline must score to pass: the share of its seen samples within [`NEAR`] of their edge, its mean offset
/// (pixels), its longest stretch off the edge (pixels of outline), and no wobble.
pub(crate) const PASS_ON: f64 = 0.85;
/// A pass's mean offset at most, pixels.
pub(crate) const PASS_MEAN: f64 = 0.8;
/// A pass's longest stretch off its edge at most, pixels of outline.
pub(crate) const PASS_WORST: f64 = 12.0;
/// A sample is on its edge within this, pixels.
pub const NEAR: f64 = 1.5;

/// The luminance of a window of a picture, blurred, in its own pixels, read at outline coordinates (a picture `scale`
/// times the outline's pixels: an original larger than its cutout).
#[derive(Clone, Debug)]
pub struct Luma {
    x0: usize,
    y0: usize,
    w: usize,
    h: usize,
    v: Vec<f32>,
    /// The colour's blue and red differences from its grey (`B − Y`, `R − Y`), blurred alike.
    cb: Vec<f32>,
    cr: Vec<f32>,
    scale: f64,
    unit: f64,
}

/// A pixel's luminance and its colour's blue and red differences from it; a transparent pixel the white ground it
/// was cut from (no colour).
fn colour(pic: &Picture, i: usize) -> [f32; 3] {
    let r = f32::from(pic.rgb.get(i * 3).copied().unwrap_or(255));
    let g = f32::from(pic.rgb.get(i * 3 + 1).copied().unwrap_or(255));
    let b = f32::from(pic.rgb.get(i * 3 + 2).copied().unwrap_or(255));
    // Rec. 709's luma weights
    let y = 0.212_6 * r + 0.715_2 * g + 0.072_2 * b;
    let a = pic.alpha.get(i).map_or(1.0, |a| f32::from(*a) / 255.0);
    [a * y + (1.0 - a) * 255.0, a * (b - y), a * (r - y)]
}

impl Luma {
    /// The window of `pic` round `bounds` (`[x0, y0, x1, y1]`, outline pixels) and `margin` more, blurred.
    #[must_use]
    pub fn of(pic: &Picture, scale: f64, bounds: [f64; 4], margin: f64) -> Luma {
        let clampx = |v: f64| (v * scale).floor().clamp(0.0, pic.width as f64);
        let clampy = |v: f64| (v * scale).floor().clamp(0.0, pic.height as f64);
        // in range: within the picture
        let x0 = clampx(bounds[0] - margin) as usize;
        let y0 = clampy(bounds[1] - margin) as usize;
        let x1 = (clampx(bounds[2] + margin) as usize + 1).min(pic.width);
        let y1 = (clampy(bounds[3] + margin) as usize + 1).min(pic.height);
        let (w, h) = (x1.saturating_sub(x0), y1.saturating_sub(y0));
        let mut v = vec![0f32; w * h];
        let mut cb = vec![0f32; w * h];
        let mut cr = vec![0f32; w * h];
        for y in 0..h {
            for x in 0..w {
                let [l, b, r] = colour(pic, (y0 + y) * pic.width + x0 + x);
                v[y * w + x] = l;
                cb[y * w + x] = b;
                cr[y * w + x] = r;
            }
        }
        Luma {
            x0,
            y0,
            w,
            h,
            v: blur(&v, w, h, SIGMA),
            cb: blur(&cb, w, h, SIGMA),
            cr: blur(&cr, w, h, SIGMA),
            scale,
            unit: 1.0,
        }
    }

    /// The same, its edges sought `unit` times as far by the fit (a picture of more pixels a millimetre than the
    /// reference's: the reach in the reference's pixels); its score seeks them as near as any picture's.
    #[must_use]
    pub fn with_unit(mut self, unit: f64) -> Luma {
        self.unit = unit.max(1.0);
        self
    }

    /// How many times as far the fit seeks its edges ([`Luma::with_unit`]).
    #[must_use]
    pub fn unit(&self) -> f64 {
        self.unit
    }

    /// The whole picture (tests, small pictures).
    #[must_use]
    pub fn whole(pic: &Picture) -> Luma {
        Luma::of(pic, 1.0, [0.0, 0.0, pic.width as f64, pic.height as f64], 0.0)
    }

    /// The blurred luminance at outline coordinates (bilinear between pixel centres; outside the window, the nearest).
    #[must_use]
    pub fn at(&self, p: P) -> f64 {
        if self.w == 0 || self.h == 0 {
            return 255.0;
        }
        self.read(&self.v, p)
    }

    /// The blurred colour's blue and red differences from its grey at outline coordinates (as [`Luma::at`]).
    #[must_use]
    pub fn tint(&self, p: P) -> P {
        if self.w == 0 || self.h == 0 {
            return [0.0, 0.0];
        }
        [self.read(&self.cb, p), self.read(&self.cr, p)]
    }

    /// One channel at outline coordinates, bilinear (a window of at least a pixel).
    fn read(&self, ch: &[f32], p: P) -> f64 {
        let (u, v) = (
            p[0] * self.scale - 0.5 - self.x0 as f64,
            p[1] * self.scale - 0.5 - self.y0 as f64,
        );
        let (mw, mh) = ((self.w - 1) as f64, (self.h - 1) as f64);
        let (u, v) = (u.clamp(0.0, mw), v.clamp(0.0, mh));
        let (fu, fv) = (u.floor(), v.floor());
        // in range: clamped to the window
        let (i, j) = (fu as usize, fv as usize);
        let (i1, j1) = ((i + 1).min(self.w - 1), (j + 1).min(self.h - 1));
        let (a, b) = (u - fu, v - fv);
        let g = |x: usize, y: usize| f64::from(ch[y * self.w + x]);
        (1.0 - b) * ((1.0 - a) * g(i, j) + a * g(i1, j)) + b * ((1.0 - a) * g(i, j1) + a * g(i1, j1))
    }

    /// The luminance's derivative along `n` (unit) at `p`, levels an outline pixel.
    #[must_use]
    pub fn slope(&self, p: P, n: P) -> f64 {
        let h = 0.5;
        (self.at(add(p, mul(n, h))) - self.at(sub(p, mul(n, h)))) / (2.0 * h)
    }

    /// Along the normal `n` from `p`, within `reach`: where the luminance changes most in the direction `polarity`
    /// (+1 brighter outward, −1 darker outward; 0 either), as its offset (sub-pixel) and the change's strength there.
    #[must_use]
    pub fn probe(&self, p: P, n: P, reach: f64, polarity: f64) -> Option<(f64, f64)> {
        self.peaks(p, n, reach, polarity)
            .into_iter()
            .max_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// Along the normal `n` from `p`, within `reach`: every place the luminance changes most locally in the direction
    /// `polarity` (as [`Luma::probe`]), its offset (sub-pixel) and strength; a peak at the window's ends is left out
    /// (the change goes on beyond the reach).
    #[must_use]
    pub fn peaks(&self, p: P, n: P, reach: f64, polarity: f64) -> Vec<(f64, f64)> {
        let step = 0.25;
        // in range: a few dozen steps
        let k = (reach / step).round() as i32;
        let g: Vec<f64> = (-k..=k)
            .map(|i| {
                let s = f64::from(i) * step;
                let d = self.slope(add(p, mul(n, s)), n);
                if polarity == 0.0 { d.abs() } else { d * polarity }
            })
            .collect();
        let mut out = Vec::new();
        for bi in 1..g.len().saturating_sub(1) {
            let (a, bv, c) = (g[bi - 1], g[bi], g[bi + 1]);
            if bv <= 0.0 || bv < a || bv <= c {
                continue;
            }
            let den = a - 2.0 * bv + c;
            let frac = if den < 0.0 {
                (0.5 * (a - c) / den).clamp(-0.5, 0.5)
            } else {
                0.0
            };
            let s = (bi as f64 - f64::from(k) + frac) * step;
            out.push((s, bv));
        }
        out
    }

    /// Along the normal `n` from `p`, from `inward` inside to `outward` outside: where the cap whose face is `band`
    /// ends ([`Band`]), as its offset (sub-pixel) and the change's strength there; `None` where the profile shows no
    /// gap and leaves the face's colour nowhere.
    #[must_use]
    pub fn cap_edge(&self, p: P, n: P, inward: f64, outward: f64, band: &Band) -> Option<(f64, f64)> {
        let step = 0.25;
        // in range: a few dozen steps each way
        let (k0, k1) = ((inward / step).round() as i32, (outward / step).round() as i32);
        let at = |i: i32| add(p, mul(n, f64::from(i) * step));
        let l: Vec<f64> = (-k0..=k1).map(|i| self.at(at(i))).collect();
        let c: Vec<f64> = (-k0..=k1).map(|i| norm(sub(self.tint(at(i)), band.tint))).collect();
        let m = l.len();
        if m < 3 {
            return None;
        }
        let offset = |i: f64| (i - f64::from(k0)) * step;
        // the gap's edge, and where the gap itself is
        let gap = band.gap(&l).map(|(k, d, iv)| {
            let at = offset(iv as f64);
            (offset(k), d / step, at)
        });
        // the colour's exit: the first place, past the face's own colour, where the profile leaves it and stays out
        // [`GAP_WIDE`]; the cap's edge there where it comes before the gap (a bevel in the face's colour beyond the
        // face, the keymat's body round it)
        // in range: a few steps
        let hold = (GAP_WIDE / step).round() as usize;
        let mut started = false;
        for (t, ct) in c.iter().enumerate() {
            if *ct <= band.tint_reach {
                started = true;
                continue;
            }
            if !started || t + hold > m || c[t..t + hold].iter().any(|v| *v <= band.tint_reach) {
                continue;
            }
            let s = offset(t as f64 - 0.5);
            if gap.is_some_and(|(_, _, at)| at <= s) {
                break;
            }
            // the sharpest change near it, of its luminance (against the face's depth) or of its colour (against
            // its reach)
            let depth = (band.face - band.ground).abs().max(1.0);
            let (lo, hi) = (t.saturating_sub(6), (t + 6).min(m - 1));
            let k = (lo..hi)
                .max_by(|&a, &b| {
                    let v = |k: usize| ((l[k + 1] - l[k]).abs() / depth).max((c[k + 1] - c[k]).abs() / band.tint_reach);
                    v(a).total_cmp(&v(b))
                })
                .unwrap_or(t);
            let edge = offset(k as f64 + 0.5);
            return Some((edge, (l[k + 1] - l[k]).abs() / step));
        }
        gap.map(|(s, d, _)| (s, d))
    }
}

/// How far outside an outline its cap's edge is looked for, reference pixels: far enough to hold the gap beyond a
/// bevel, near enough not to reach a neighbour's far side.
pub const BAND_OUT: f64 = 10.0;

/// The share of a cap's core darker than its face's low edge.
const FACE_SHARE: f64 = 0.2;

/// The share of the ring round an outline darker than its ground.
const GROUND_SHARE: f64 = 0.03;

/// A gap is at least this far below the face's low edge, levels…
pub const GAP_LEAST: f64 = 10.0;

/// …and this share of the way from the face's low edge to the ground.
pub const GAP_DEPTH: f64 = 0.4;

/// A gap is at least this wide below the middle of its descent, pixels; a colour's exit stays out this far.
pub const GAP_WIDE: f64 = 1.0;

/// A colour this far from the face's (its blue and red differences' distance, levels) is no longer the cap's, at the
/// least.
pub const TINT_LEAST: f64 = 40.0;

/// How far the profile may rise back while it is still the one descent into a gap (a JPEG's noise), levels.
const SLACK: f64 = 4.0;

/// A gap lies this share of the way from the ground up to the face's low edge ([`GAP_LEAST`] at the least), or lower:
/// a cap's shaded bevel or side wall above it, a printed figure's stroke too.
const VALLEY_SHARE: f64 = 0.15;

/// A step of a descent into a gap is the cap's edge when it is the outermost this share as tall as the tallest: a
/// bevel's drop into the gap beyond the face's own, not a shadow's soft tail.
const STEP_SHARE: f64 = 0.4;

/// A descent falls no faster than this share of its fastest between its steps (a bevel's flat).
const FLAT_SHARE: f64 = 0.2;

/// A step leaves the face when it ends this share of the way from the face's low edge down to the ground, or further
/// (half [`GAP_LEAST`] at the least).
const EXIT_SHARE: f64 = 0.25;

/// A cap's face, as its own core shows it (`docs/architecture/apps.md#phone-skins`), and the ground round it: where
/// the cap ends along a normal ([`Luma::cap_edge`]).
///
/// - The gap: the first place past the face, outward, as dark as the ground nearly (`VALLEY_SHARE`), down to its
///   lowest, when that lies at least [`GAP_LEAST`] and [`GAP_DEPTH`] of the way from the face's low edge down to the
///   ground, and stays below the middle of its descent for [`GAP_WIDE`]. The
///   edge is the outermost tall step leaving the face (`Band::gap`) of the one descent into it — back from the gap
///   while the profile keeps rising (within `SLACK`): a shading band or a bevel on the cap's face is still the cap,
///   and a lit ridge inside it no edge.
/// - The colour: the first place the profile, once in the face's colour, leaves it (beyond `tint_reach`) for
///   [`GAP_WIDE`]: a cap's bevel takes the face's colour, the keymat's body round it its own. Where that comes before
///   the gap, the edge is there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Band {
    /// The face's low edge: its core's `FACE_SHARE` darkest.
    pub face: f64,
    /// The ground: the darkest `GROUND_SHARE` of the ring round the outline.
    pub ground: f64,
    /// The face's colour: its core's median blue and red differences.
    pub tint: P,
    /// How far from it a colour is still the face's: half again its core's 80th percentile, [`TINT_LEAST`] at least.
    pub tint_reach: f64,
}

/// A sorted sample's value at a share of it.
fn share(v: &mut [f64], at: f64) -> f64 {
    v.sort_by(f64::total_cmp);
    // in range: an index of the sample
    let i = ((v.len().saturating_sub(1)) as f64 * at).round() as usize;
    v.get(i).copied().unwrap_or(0.0)
}

impl Band {
    /// A cap's face read from where its outline starts: its core the points 0.5, 0.65 and 0.8 of the way from its
    /// middle to each pixel of the outline, the ring from 2 pixels inside it to [`BAND_OUT`] outside.
    #[must_use]
    pub fn of(luma: &Luma, curve: &Curve) -> Option<Band> {
        let s = curve.samples(1.0);
        if s.len() < 8 {
            return None;
        }
        let mid = mul(s.iter().fold([0.0, 0.0], |a, b| add(a, b.p)), 1.0 / s.len() as f64);
        let core: Vec<P> = s
            .iter()
            .flat_map(|a| [0.5, 0.65, 0.8].map(|f| add(mid, mul(sub(a.p, mid), f))))
            .collect();
        let mut l: Vec<f64> = core.iter().map(|q| luma.at(*q)).collect();
        let tints: Vec<P> = core.iter().map(|q| luma.tint(*q)).collect();
        let tint = [
            share(&mut tints.iter().map(|t| t[0]).collect::<Vec<_>>(), 0.5),
            share(&mut tints.iter().map(|t| t[1]).collect::<Vec<_>>(), 0.5),
        ];
        let mut off: Vec<f64> = tints.iter().map(|t| norm(sub(*t, tint))).collect();
        let cw = curve.area2() > 0.0;
        let out = BAND_OUT * luma.unit();
        let mut ring = Vec::new();
        for a in &s {
            let n = curve.normal(a.seg, a.t, cw);
            let mut d = -2.0;
            while d <= out {
                ring.push(luma.at(add(a.p, mul(n, d))));
                d += 0.5;
            }
        }
        Some(Band {
            face: share(&mut l, FACE_SHARE),
            ground: share(&mut ring, GROUND_SHARE),
            tint,
            tint_reach: (1.5 * share(&mut off, 0.8)).max(TINT_LEAST),
        })
    }

    /// The gap of a profile (`l`, every quarter pixel, inside out): where the step of its descent that is the cap's
    /// edge falls fastest (between samples: `k + 0.5` is between `l[k]` and `l[k + 1]`), the drop there, and where
    /// the gap is.
    ///
    /// The descent is cut into its steps — runs of samples falling faster than [`FLAT_SHARE`] of its fastest — and a
    /// step counts only where it leaves the face: it ends [`EXIT_SHARE`] of the way from the face's low edge down to
    /// the ground or further (a lit ridge's far flank falls back to the face, no further). The edge is the outermost
    /// such step at least [`STEP_SHARE`] as tall as the tallest: the bevel's drop into the gap beyond the face's own,
    /// not a shadow's soft tail.
    fn gap(&self, l: &[f64]) -> Option<(f64, f64, usize)> {
        let depth = self.face - self.ground;
        // the first place, past the cap, near the ground's level: down to its lowest (a groove beyond it, a body's dark
        // edge further out, is another's)
        let near_ground = self.ground + (VALLEY_SHARE * depth).max(GAP_LEAST);
        let mut above = false;
        let mut at = None;
        for (i, v) in l.iter().enumerate() {
            if *v > near_ground + GAP_LEAST {
                above = true;
            } else if above && *v <= near_ground {
                at = Some(i);
                break;
            }
        }
        let mut iv = at?;
        while iv + 1 < l.len() && l[iv + 1] <= l[iv] {
            iv += 1;
        }
        let low = l[iv];
        if self.face - low < GAP_LEAST.max(GAP_DEPTH * depth) {
            return None;
        }
        // the descent into it: back while the profile keeps rising, within the slack
        let (mut a, mut top) = (iv, low);
        while a > 0 && l[a - 1] >= top - SLACK {
            top = top.max(l[a - 1]);
            a -= 1;
        }
        // wide: below its descent's middle a pixel or more (a quarter pixel a sample)
        let middle = f64::midpoint(l[a], low);
        let (mut b, mut j) = (iv, iv);
        while b > a && l[b - 1] < middle {
            b -= 1;
        }
        while j + 1 < l.len() && l[j + 1] < middle {
            j += 1;
        }
        let wide = ((j - b) as f64) * 0.25 >= GAP_WIDE;
        if !wide || a == iv {
            return None;
        }
        let drop = |k: usize| l[k] - l[k + 1];
        let fastest = (a..iv).map(drop).fold(0.0, f64::max);
        let flat = FLAT_SHARE * fastest;
        let exit = self.face - (EXIT_SHARE * depth).max(GAP_LEAST / 2.0);
        // the steps: (where each falls fastest, how fast, its height), each leaving the face
        let mut steps: Vec<(f64, f64, f64)> = Vec::new();
        let mut k = a;
        while k < iv {
            if drop(k) <= flat {
                k += 1;
                continue;
            }
            let from = k;
            while k < iv && drop(k) > flat {
                k += 1;
            }
            if l[k] <= exit {
                // the middle of its fastest samples (a picture read between pixel centres falls evenly across one)
                let most = (from..k).map(drop).fold(0.0, f64::max);
                let fast: Vec<usize> = (from..k).filter(|&x| drop(x) >= 0.9 * most).collect();
                let at = fast.iter().sum::<usize>() as f64 / fast.len().max(1) as f64 + 0.5;
                steps.push((at, most, l[from] - l[k]));
            }
        }
        let tallest = steps.iter().map(|s| s.2).fold(0.0, f64::max);
        let (at, most, _) = steps.iter().rev().find(|s| s.2 >= STEP_SHARE * tallest).copied()?;
        Some((at, most, iv))
    }
}

/// Each sample of `curve` (every `step` pixels) against the picture: its normal and its cap's edge ([`Band`]) from
/// `inward` inside to `outward` outside.
#[must_use]
pub fn probes_band(luma: &Luma, curve: &Curve, step: f64, inward: f64, outward: f64, band: &Band) -> Vec<Probe> {
    let cw = curve.area2() > 0.0;
    curve
        .samples(step)
        .into_iter()
        .map(|a| {
            let n = curve.normal(a.seg, a.t, cw);
            Probe {
                at: a,
                n,
                edge: luma.cap_edge(a.p, n, inward, outward, band),
            }
        })
        .collect()
}

/// A separable Gaussian blur, edges clamped.
fn blur(v: &[f32], w: usize, h: usize, sigma: f64) -> Vec<f32> {
    if w == 0 || h == 0 {
        return v.to_vec();
    }
    // in range: a small kernel
    let r = (sigma * 3.0).ceil() as usize;
    let mut k: Vec<f32> = (0..=2 * r)
        .map(|i| {
            let x = i as f64 - r as f64;
            libm::exp(-(x * x) / (2.0 * sigma * sigma)) as f32
        })
        .collect();
    let s: f32 = k.iter().sum();
    for x in &mut k {
        *x /= s;
    }
    let mut t = vec![0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut a = 0f32;
            for (i, kv) in k.iter().enumerate() {
                let xx = (x + i).saturating_sub(r).min(w - 1);
                a += kv * v[y * w + xx];
            }
            t[y * w + x] = a;
        }
    }
    let mut o = vec![0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut a = 0f32;
            for (i, kv) in k.iter().enumerate() {
                let yy = (y + i).saturating_sub(r).min(h - 1);
                a += kv * t[yy * w + x];
            }
            o[y * w + x] = a;
        }
    }
    o
}

/// One sample of an outline against the picture: where it is, its outward normal, and the edge found (its offset along
/// the normal and its strength), if any.
#[derive(Clone, Copy, Debug)]
pub struct Probe {
    /// The sample.
    pub at: At,
    /// Its outward normal.
    pub n: P,
    /// The edge's offset along the normal (positive outward) and strength; `None`: no visible edge here.
    pub edge: Option<(f64, f64)>,
}

/// An outline's score against its picture's edges.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Score {
    /// Samples taken (every half pixel of outline).
    pub samples: usize,
    /// The share of them with a visible edge.
    pub seen: f64,
    /// The share of those within [`NEAR`] of it.
    pub on: f64,
    /// Their mean distance to it, pixels.
    pub mean: f64,
    /// The longest stretch of outline more than [`NEAR`] off its edge, pixels.
    pub worst: f64,
    /// The longest stretch of outline with no visible edge at all, pixels (reported, not held: a dim picture's caps
    /// show their edges in places only).
    pub blind: f64,
    /// Wobbles ([`wobbles`]).
    pub wobbles: usize,
    /// The edge's direction: +1 the picture brighter outward, −1 darker.
    pub polarity: f64,
    /// How many of a reference picture's pixels one of this picture's is worth, 1 or more (its pixels a millimetre
    /// over 12): the worst stretch is held in the reference's pixels, so a larger picture's is longer in its own.
    pub per: f64,
}

impl Score {
    /// Whether it passes (module constants); an outline with no edge seen passes nothing.
    #[must_use]
    pub fn passes(&self) -> bool {
        self.seen > 0.0
            && self.on >= PASS_ON
            && self.mean <= PASS_MEAN
            && self.worst <= PASS_WORST * self.per
            && self.wobbles == 0
    }

    /// What fails (empty when it passes).
    #[must_use]
    pub fn faults(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.seen == 0.0 {
            out.push("no visible edge".to_owned());
            return out;
        }
        if self.on < PASS_ON {
            out.push(format!(
                "{:.0} % on its edge ({:.0} % wanted)",
                self.on * 100.0,
                PASS_ON * 100.0
            ));
        }
        if self.mean > PASS_MEAN {
            out.push(format!("{:.2} px off on average ({PASS_MEAN} at most)", self.mean));
        }
        if self.worst > PASS_WORST * self.per {
            out.push(format!(
                "{:.1} px of outline off its edge in one stretch ({:.1} at most)",
                self.worst,
                PASS_WORST * self.per
            ));
        }
        if self.wobbles > 0 {
            out.push(format!("{} wobble(s) along a side", self.wobbles));
        }
        out
    }
}

/// The polarity an outline's edges have: the sign of the median of each sample's strongest change.
#[must_use]
pub fn polarity(luma: &Luma, probes: &[(At, P)], reach: f64) -> f64 {
    let mut v: Vec<f64> = probes
        .iter()
        .filter_map(|(a, n)| {
            let (s, _) = luma.probe(a.p, *n, reach, 0.0)?;
            Some(luma.slope(add(a.p, mul(*n, s)), *n))
        })
        .collect();
    if v.is_empty() {
        return -1.0;
    }
    v.sort_by(f64::total_cmp);
    if v[v.len() / 2] >= 0.0 { 1.0 } else { -1.0 }
}

/// Each sample of `curve` (every `step` pixels) against the picture: its normal and its edge within `reach`, of the
/// outline's polarity (`None`: found from the samples), strong enough to count (at least [`FLOOR`] and [`RELATIVE`]
/// of the samples' median).
#[must_use]
pub fn probes(luma: &Luma, curve: &Curve, step: f64, reach: f64, polarity_of: Option<f64>) -> (Vec<Probe>, f64) {
    probes_as(luma, curve, step, reach, polarity_of, false)
}

/// [`probes`], taking at each sample the outermost edge strong enough to count rather than the strongest (`outer`):
/// a hole's edge is the groove's outer wall, beyond a bevel inside it.
#[must_use]
pub(crate) fn probes_as(
    luma: &Luma,
    curve: &Curve,
    step: f64,
    reach: f64,
    polarity_of: Option<f64>,
    outer: bool,
) -> (Vec<Probe>, f64) {
    let cw = curve.area2() > 0.0;
    let at: Vec<(At, P)> = curve
        .samples(step)
        .into_iter()
        .map(|a| (a, curve.normal(a.seg, a.t, cw)))
        .collect();
    let pol = polarity_of.unwrap_or_else(|| polarity(luma, &at, reach));
    let raw: Vec<Vec<(f64, f64)>> = at.iter().map(|(a, n)| luma.peaks(a.p, *n, reach, pol)).collect();
    let mut strengths: Vec<f64> = raw
        .iter()
        .filter_map(|e| {
            e.iter()
                .map(|x| x.1)
                .fold(None, |m: Option<f64>, v| Some(m.map_or(v, |m| m.max(v))))
        })
        .collect();
    strengths.sort_by(f64::total_cmp);
    let median = strengths.get(strengths.len() / 2).copied().unwrap_or(0.0);
    let floor = FLOOR.max(RELATIVE * median);
    let out = at
        .into_iter()
        .zip(raw)
        .map(|((a, n), e)| {
            let ok = e.into_iter().filter(|(_, s)| *s >= floor);
            let edge = if outer {
                ok.max_by(|x, y| x.0.total_cmp(&y.0))
            } else {
                ok.max_by(|x, y| x.1.total_cmp(&y.1))
            };
            Probe { at: a, n, edge }
        })
        .collect();
    (out, pol)
}

/// An outline's score (half-pixel samples, the full reach).
#[must_use]
pub fn score(luma: &Luma, curve: &Curve) -> (Score, Vec<Probe>) {
    score_as(luma, curve, None, false)
}

/// An outline's score with its edge's direction known (a hole's, a key's in a hole) and, with `outer`, the outermost
/// edge taken (`probes_as`).
#[must_use]
pub fn score_as(luma: &Luma, curve: &Curve, polarity: Option<f64>, outer: bool) -> (Score, Vec<Probe>) {
    score_with(luma, curve, polarity, outer, None)
}

/// [`score_as`], or — with a cap's `band` — against its cap's edges ([`Band`]): from [`REACH`] inside the outline to
/// [`BAND_OUT`] outside (in the reference's pixels), so a gap beyond a bevel is seen from the bevel's inner edge.
#[must_use]
pub fn score_with(
    luma: &Luma,
    curve: &Curve,
    polarity: Option<f64>,
    outer: bool,
    band: Option<&Band>,
) -> (Score, Vec<Probe>) {
    let step = 0.5;
    let (p, pol) = match band {
        Some(b) => (
            probes_band(luma, curve, step, REACH * luma.unit(), BAND_OUT * luma.unit(), b),
            -1.0,
        ),
        None => probes_as(luma, curve, step, REACH, polarity, outer),
    };
    (score_of(&p, step, wobbles(curve), pol), p)
}

/// The score of probes taken every `step` pixels.
#[must_use]
pub(crate) fn score_of(p: &[Probe], step: f64, wobbles: usize, polarity: f64) -> Score {
    let seen: Vec<f64> = p.iter().filter_map(|q| q.edge.map(|(s, _)| s.abs())).collect();
    let (n, k) = (p.len() as f64, seen.len() as f64);
    let on = if k > 0.0 {
        let c = seen.iter().filter(|s| **s <= NEAR).count() as f64;
        c / k
    } else {
        0.0
    };
    let mean = if k > 0.0 { seen.iter().sum::<f64>() / k } else { 0.0 };
    // the longest run of samples off their edge (a sample with no edge neither breaks a run nor adds to it), round the
    // closed outline
    let flags: Vec<Option<bool>> = p.iter().map(|q| q.edge.map(|(s, _)| s.abs() > NEAR)).collect();
    let mut worst = 0usize;
    let len = flags.len();
    if len > 0 && flags.contains(&Some(false)) {
        // start after a sample on its edge, so a run across the outline's start is counted whole
        let first = flags.iter().position(|f| *f == Some(false)).unwrap_or(0);
        let mut run = 0usize;
        for i in 1..=len {
            match flags[(first + i) % len] {
                Some(true) => {
                    run += 1;
                    worst = worst.max(run);
                }
                Some(false) => run = 0,
                None => {}
            }
        }
    } else if flags.contains(&Some(true)) {
        worst = len;
    }
    let worst = worst as f64 * step;
    // the longest run with no edge, round the closed outline
    let mut blind = 0usize;
    if let Some(first) = flags.iter().position(Option::is_some) {
        let mut run = 0usize;
        for i in 1..=len {
            if flags[(first + i) % len].is_none() {
                run += 1;
                blind = blind.max(run);
            } else {
                run = 0;
            }
        }
    } else {
        blind = len;
    }
    let blind = blind as f64 * step;
    Score {
        samples: p.len(),
        seen: if n > 0.0 { k / n } else { 0.0 },
        on,
        mean,
        worst,
        blind,
        wobbles,
        polarity,
        per: 1.0,
    }
}

/// The shortest a concave side's own curve is, pixels of outline: a shorter concave stretch is a wobble or a kink.
pub(crate) const WOBBLE_LONG: f64 = 40.0;

/// The most a concave side's own curve bends, degrees a pixel (a radius of 230 px or more): one bending more is a
/// dent.
pub(crate) const WOBBLE_BEND: f64 = 0.25;

/// The least a stretch turns to be a wobble at all, degrees.
pub(crate) const WOBBLE_LEAST: f64 = 1.0;

/// The most a convex bump beside a concave stretch turns and still makes it a wave, degrees: more is a corner.
pub(crate) const WOBBLE_BUMP: f64 = 15.0;

/// The least a wobble bows in from the chord between its ends, pixels: less is no bend an eye sees.
pub(crate) const WOBBLE_DEPTH: f64 = 0.3;

/// How far the direction `u` turns to reach `v`, degrees (−180 to 180; positive clockwise as the picture shows it),
/// by `libm`'s arctangent: the same on every build.
fn turn(u: P, v: P) -> f64 {
    libm::atan2(cross(u, v), dot(u, v)).to_degrees()
}

/// The wobbles of an outline: where a side that should run smoothly bends back and forth. The outline resampled
/// every pixel, its turning at each point smoothed over three; the turning's runs of one sign (a turn under 0.2° a
/// pixel counts as straight); a concave run (turning against the outline's way round) that turns at least
/// `WOBBLE_LEAST` degrees and bows in at least `WOBBLE_DEPTH` is a wobble where it is shorter than `WOBBLE_LONG`
/// (a dent, a kink) or, bending more than `WOBBLE_BEND` degrees a pixel, has a small convex bump beside it (turning
/// less than `WOBBLE_BUMP`: a wave); a long concave run between two corners is a side's own curve.
#[must_use]
pub fn wobbles(curve: &Curve) -> usize {
    let s = curve.samples(1.0);
    let n = s.len();
    if n < 8 {
        return 0;
    }
    let way = if curve.area2() > 0.0 { 1.0 } else { -1.0 };
    let turn: Vec<f64> = (0..n)
        .map(|i| {
            let a = s[(i + n - 1) % n].p;
            let b = s[i].p;
            let c = s[(i + 1) % n].p;
            way * turn(unit(sub(b, a)), unit(sub(c, b)))
        })
        .collect();
    let smooth: Vec<f64> = (0..n)
        .map(|i| (turn[(i + n - 1) % n] + turn[i] + turn[(i + 1) % n]) / 3.0)
        .collect();
    // runs of one sign (a turn under 0.2° a pixel joins the run it is in), starting after a convex point so no run is
    // split at the start: each its sign, its turn, its length, where it starts and ends
    let Some(first) = smooth.iter().position(|t| *t > 0.2) else {
        return 0;
    };
    let mut lobes: Vec<(bool, f64, usize, usize)> = Vec::new();
    let mut i = 0;
    while i < n {
        let concave = smooth[(first + i) % n] < -0.2;
        let from = i;
        let mut sum = 0.0;
        while i < n {
            let t = smooth[(first + i) % n];
            if (concave && t > 0.2) || (!concave && t < -0.2) {
                break;
            }
            sum += turn[(first + i) % n];
            i += 1;
        }
        lobes.push((concave, sum, from, i));
    }
    let m = lobes.len();
    let mut count = 0;
    for (k, &(concave, sum, from, to)) in lobes.iter().enumerate() {
        if !concave {
            continue;
        }
        let l = (to - from) as f64;
        // how far the stretch bows in from the chord between its ends
        let (a, b) = (s[(first + from + n - 1) % n].p, s[(first + to) % n].p);
        let depth = (from..to)
            .map(|j| seg_distance(s[(first + j) % n].p, a, b))
            .fold(0.0, f64::max);
        if (-sum) < WOBBLE_LEAST || depth < WOBBLE_DEPTH {
            continue;
        }
        // a short one is a dent; a long one bending more than a side's gentle curve is a wave where a small convex
        // bump (not a corner) stands beside it on its side
        let small = |j: usize| lobes.get(j % m).is_some_and(|x| !x.0 && x.1 < WOBBLE_BUMP);
        let wave = (-sum) / l > WOBBLE_BEND && (small(k + m - 1) || small(k + 1));
        if l < WOBBLE_LONG || wave {
            count += 1;
        }
    }
    count
}

/// The mean distance between two outlines' rings, each point of `a` to the nearest of `b`'s chords (pixels).
#[must_use]
pub fn mean_distance(a: &Curve, b: &Curve) -> f64 {
    let pa = a.samples(2.0);
    let pb: Vec<P> = b.samples(1.0).iter().map(|s| s.p).collect();
    if pa.is_empty() || pb.is_empty() {
        return f64::INFINITY;
    }
    let total: f64 = pa.iter().map(|s| ring_distance(&pb, s.p)).sum();
    let k = pa.len() as f64;
    total / k
}

/// The farthest any point of `a` is from `b`'s ring (pixels).
#[must_use]
pub fn max_distance(a: &Curve, b: &Curve) -> f64 {
    let pb: Vec<P> = b.samples(1.0).iter().map(|s| s.p).collect();
    if pb.is_empty() {
        return f64::INFINITY;
    }
    a.samples(2.0)
        .iter()
        .map(|s| ring_distance(&pb, s.p))
        .fold(0.0, f64::max)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turn_is_the_same_on_every_build() {
        // a turn of 0.002 rad, its sine and cosine as an outline's chords give them: libm's arctangent, where MSVC's
        // `atan2` gave 0.11459155902616465° (its last bit up)
        let t = turn([1.0, 0.0], [0.999_998_000_000_666_6, 0.001_999_998_666_666_933_3]);
        assert_eq!(t.to_bits(), 0x3fbd_55df_566a_3f73, "{t:?}");
        assert!(
            (turn([1.0, 0.0], [0.0, 1.0]) - 90.0).abs() < 1e-12,
            "a quarter turn clockwise, y down"
        );
        assert!((turn([0.0, 1.0], [1.0, 0.0]) + 90.0).abs() < 1e-12);
    }
}
