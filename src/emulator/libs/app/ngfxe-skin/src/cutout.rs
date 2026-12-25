// SPDX-License-Identifier: MPL-2.0

//! The cutout (`docs/decisions.md#skin-cutouts`): a phone photographed on a plain ground made into a picture with
//! transparency — the ground gone, the silhouette's edge anti-aliased and freed of the ground's colour (no halo of it
//! on a dark backdrop), the screens cut through so the display shows from beneath — from the original's pixels (sRGB,
//! by the decoder the caller passes: `picture::decode` where the feature `picture` is on, a table in the tests) and the
//! picture's recipe ([`crate::v5::Cutout`], followed by [`crate::v5::cutout`]). Integer arithmetic throughout: one
//! original and one recipe give one picture on every machine, so `ngfxe skin check` holds a package's picture — a
//! lossless WebP or a PNG — to its original and its recipe, pixel for pixel, wherever the original is at hand (in the
//! package, or given beside it where the package keeps it outside: [`crate::v5::Folder::with_originals`]).
//!
//! 0. The reduction (`reduce`): an original larger than its cutout may be is first reduced to the recipe's size —
//!    each new pixel the mean of the old pixels it covers, weighted by how much of each ([`reduce`]); every coordinate
//!    of the view is then the reduced picture's.
//! 1. The ground: the pixels within `tolerance` of the ground's colour (their largest channel difference) joined
//!    (4-connected) to the picture's border.
//! 2. The edge: the phone's pixels within `band` pixels of the ground (between pixel centres). An edge pixel `c` is
//!    taken for a mix of the phone's colour there, `F` — the nearest pixel of the phone beyond the edge (else, in a
//!    part thinner than the edge, the one nearby farthest from the ground) — and the ground's, `W`: its opacity is the
//!    mix's share of `F`, `α = ((W − c) · (W − F)) / |W − F|²` clamped to 0–1 (`c` projected onto the line from `W` to
//!    `F`); where `F` is within twice the tolerance of the ground the two cannot be told apart and the pixel stays
//!    opaque. Its colour is freed of the ground ("decontaminated"): `(c − (1 − α) W) / α`, so that over a backdrop `B`
//!    it shows `c − (1 − α)(W − B)` — the photo with its ground replaced by the backdrop.
//! 3. The phone beyond the edge: its pixels as they are, opaque.
//! 4. The holes: each screen's rectangle (where a display is drawn: the frontends draw it beneath the picture)
//!    and each other shape cut through — transparent; a shape's edge pixels keep the share of them the shape does not
//!    cover (a 4 × 4 grid of samples).
//! 5. The shade, where the recipe gives one: what the frame throws on a glass that lies below it, black over each
//!    screen's window by the distance from the window's own edges (`shade_window`). An edge pixel keeps its share of
//!    the photo; the window's share of it takes the shade.
//!
//! A transparent pixel is `(0, 0, 0, 0)`: a PNG compresses the ground to almost nothing.

use crate::geom::Rect;
use crate::image::Picture;
use crate::v5::Shade;

/// An original's RGB pixels (`width × height × 3` bytes) reduced to `nw × nh` (module docs, 0): each new pixel the mean
/// of the old pixels it covers, each weighted by the area of it covered — in integers, rounded once: exact on every
/// machine. Never enlarged.
///
/// # Errors
/// The pixels are not `width × height`, or the new size is not smaller or equal either way.
pub fn reduce(rgb: &[u8], width: usize, height: usize, nw: usize, nh: usize) -> Result<Vec<u8>, String> {
    if width.checked_mul(height).and_then(|n| n.checked_mul(3)) != Some(rgb.len()) {
        return Err(format!("{} bytes are not {width} x {height} RGB pixels", rgb.len()));
    }
    if nw == 0 || nh == 0 || nw > width || nh > height {
        return Err(format!(
            "{width} x {height} pixels are not reduced to {nw} x {nh}: smaller either way, never larger"
        ));
    }
    if (nw, nh) == (width, height) {
        return Ok(rgb.to_vec());
    }
    let (xs, ys) = (covered(width, nw), covered(height, nh));
    let total = (width as u64) * (height as u64);
    let mut out = vec![0u8; nw * nh * 3];
    let mut acc = vec![0u64; nw * 3];
    for (k, (y0, wy)) in ys.iter().enumerate() {
        acc.fill(0);
        for (dy, &fy) in wy.iter().enumerate() {
            let row = &rgb[(y0 + dy) * width * 3..(y0 + dy + 1) * width * 3];
            for (j, (x0, wx)) in xs.iter().enumerate() {
                let mut s = [0u64; 3];
                for (dx, &fx) in wx.iter().enumerate() {
                    let p = (x0 + dx) * 3;
                    for c in 0..3 {
                        s[c] += u64::from(row[p + c]) * fx;
                    }
                }
                for c in 0..3 {
                    acc[j * 3 + c] += s[c] * fy;
                }
            }
        }
        for (o, a) in out[k * nw * 3..(k + 1) * nw * 3].iter_mut().zip(&acc) {
            *o = u8::try_from((a + total / 2) / total).unwrap_or(u8::MAX);
        }
    }
    Ok(out)
}

/// One axis of a reduction: for each new pixel, its first old pixel and how much of each it covers, in units of
/// 1 / `new` of an old pixel (a new pixel spans `old` units: the weights of each sum to it).
fn covered(old: usize, new: usize) -> Vec<(usize, Vec<u64>)> {
    (0..new)
        .map(|j| {
            let (lo, hi) = (j * old / new, ((j + 1) * old - 1) / new);
            let w = (lo..=hi)
                .map(|i| ((i + 1) * new).min((j + 1) * old) - (i * new).max(j * old))
                .map(|n| n as u64)
                .collect();
            (lo, w)
        })
        .collect()
}

/// A cutout reduced to `nw × nh`, as [`reduce`] reduces an original: each new pixel's opacity the mean of the old
/// pixels it covers, its colour their mean weighted by how opaque each is, so the phone's edge takes nothing of what
/// lies beside it. An opaque picture is [`reduce`]'s.
///
/// # Errors
/// The new size is not smaller or equal either way.
pub fn reduce_cutout(p: &Picture, nw: usize, nh: usize) -> Result<Picture, String> {
    let of = |rgb, alpha| Picture {
        width: nw,
        height: nh,
        rgb,
        alpha,
    };
    // the colours of an opaque picture, and the size checked for either
    let plain = reduce(&p.rgb, p.width, p.height, nw, nh)?;
    if !p.has_alpha() || (nw, nh) == (p.width, p.height) {
        return Ok(of(plain, p.alpha.clone()));
    }
    let (xs, ys) = (covered(p.width, nw), covered(p.height, nh));
    let total = (p.width as u64) * (p.height as u64);
    let (mut rgb, mut alpha) = (Vec::with_capacity(nw * nh * 3), Vec::with_capacity(nw * nh));
    for (y0, wy) in &ys {
        for (x0, wx) in &xs {
            // the colours by weight and opacity, and the opacity by weight
            let (mut c, mut a) = ([0u64; 3], 0u64);
            for (dy, &fy) in wy.iter().enumerate() {
                for (dx, &fx) in wx.iter().enumerate() {
                    let i = (y0 + dy) * p.width + x0 + dx;
                    let w = u64::from(p.alpha[i]) * fx * fy;
                    a += w;
                    for (s, &v) in c.iter_mut().zip(&p.rgb[i * 3..i * 3 + 3]) {
                        *s += u64::from(v) * w;
                    }
                }
            }
            let near = |n: u64, d: u64| u8::try_from((n + d / 2) / d).unwrap_or(u8::MAX);
            let opacity = near(a, total);
            // a transparent pixel is (0, 0, 0, 0), as a cutout's
            rgb.extend(c.map(|s| if opacity == 0 { 0 } else { near(s, a) }));
            alpha.push(opacity);
        }
    }
    Ok(of(rgb, alpha))
}

/// The largest channel difference between a pixel and a colour.
fn off(p: &[u8], w: [u8; 3]) -> u8 {
    (0..3).map(|c| p[c].abs_diff(w[c])).max().unwrap_or(0)
}

/// A shape a recipe cuts through: the whole pixels round it, and whether a point of the picture lies inside.
pub(crate) struct Hole<'a> {
    /// The whole pixels round it.
    pub(crate) bounds: Rect,
    /// Whether a point lies inside.
    pub(crate) contains: Box<dyn Fn(f64, f64) -> bool + 'a>,
}

/// A picture's recipe as the cutout follows it.
pub(crate) struct Recipe<'a> {
    /// The ground's colour.
    pub(crate) ground: [u8; 3],
    /// How far a pixel of the ground may be from it.
    pub(crate) tolerance: u8,
    /// The edge's width in pixels.
    pub(crate) band: u8,
    /// Other shapes cut through.
    pub(crate) holes: Vec<Hole<'a>>,
    /// The frame's shade on the screens' glass.
    pub(crate) shade: &'a Shade,
}

/// The recipe applied to the original's `rgb` (`width × height × 3` bytes, sRGB), the view's screens' rectangles given
/// for it to cut through: the picture with its transparency (opacity not premultiplied).
///
/// # Errors
/// The pixels are not `width × height`.
pub(crate) fn cut_with(
    rgb: &[u8],
    width: usize,
    height: usize,
    recipe: &Recipe<'_>,
    screens: &[Rect],
) -> Result<Picture, String> {
    let n = width
        .checked_mul(height)
        .filter(|n| n.checked_mul(3) == Some(rgb.len()))
        .ok_or_else(|| format!("{} bytes are not {width} x {height} RGB pixels", rgb.len()))?;
    let w = recipe.ground;
    let px = |i: usize| &rgb[i * 3..i * 3 + 3];
    let ground = find_ground(rgb, width, height, recipe);

    // the edge: within `band` of the ground (a nearest ground pixel always has a neighbour off the ground, so the discs
    // around the ground's own edge find every one)
    let band = i64::from(recipe.band);
    let mut edge = vec![false; n];
    for y in 0..height {
        for x in 0..width {
            let i = y * width + x;
            if !ground[i] || !neighbours4(x, y, width, height).any(|j| !ground[j]) {
                continue;
            }
            for_disc(x, y, width, height, band, |j, _| {
                if !ground[j] {
                    edge[j] = true;
                }
            });
        }
    }

    let mut out = vec![0u8; n * 4];
    let far = 2 * u16::from(recipe.tolerance);
    for y in 0..height {
        for x in 0..width {
            let i = y * width + x;
            if ground[i] {
                continue;
            }
            let c = px(i);
            let o = &mut out[i * 4..i * 4 + 4];
            if !edge[i] {
                o.copy_from_slice(&[c[0], c[1], c[2], 255]);
                continue;
            }
            let f = phone_colour(rgb, &ground, &edge, x, y, width, height, band, w);
            let a = if u16::from(off(&f, w)) <= far {
                255
            } else {
                opacity(c, f, w)
            };
            if a == 0 {
                continue;
            }
            for k in 0..3 {
                o[k] = free(c[k], w[k], a);
            }
            o[3] = a;
        }
    }

    for r in screens {
        let (x1, y1) = (
            (usize::from(r[0]) + usize::from(r[2])).min(width),
            (usize::from(r[1]) + usize::from(r[3])).min(height),
        );
        for y in usize::from(r[1])..y1 {
            for x in usize::from(r[0])..x1 {
                let i = (y * width + x) * 4;
                out[i..i + 4].fill(0);
            }
        }
    }
    let masks: Vec<Mask> = recipe.holes.iter().map(|h| Mask::of(h, width, height)).collect();
    for m in &masks {
        for (n, samples) in m.bits.iter().enumerate() {
            let i = ((m.y + n / m.w) * width + m.x + n % m.w) * 4;
            let cover = samples.count_ones();
            if cover == 16 {
                out[i..i + 4].fill(0);
            } else if cover > 0 {
                let a = (u32::from(out[i + 3]) * (16 - cover) + 8) / 16;
                if a == 0 {
                    out[i..i + 4].fill(0);
                } else {
                    out[i + 3] = u8::try_from(a).unwrap_or(u8::MAX);
                }
            }
        }
    }
    if !recipe.shade.is_empty() {
        for (window, middle) in windows(screens, &recipe.holes, &masks, width, height) {
            shade_window(&mut out, width, &window, middle, recipe.shade);
        }
    }
    Picture::from_rgba(width, height, &out).ok_or_else(|| format!("the cutout's pixels are not {width} x {height}"))
}

/// The samples a shape holds of each pixel of a box: 4 × 4 a pixel, a bit each, in rows, the first the lowest.
struct Mask {
    /// The box's first pixel, its column and its row.
    x: usize,
    y: usize,
    /// Its pixels across and down.
    w: usize,
    h: usize,
    /// Each pixel's samples, in rows.
    bits: Vec<u16>,
}

impl Mask {
    /// A hole's, over its bounds within a picture of `width × height`.
    fn of(hole: &Hole<'_>, width: usize, height: usize) -> Mask {
        let [x, y, w, h] = within(hole.bounds, width, height);
        let mut bits = Vec::with_capacity(w * h);
        for py in y..y + h {
            for px in x..x + w {
                let mut samples = 0u16;
                for sy in 0..4u8 {
                    for sx in 0..4u8 {
                        let (fx, fy) = (
                            px as f64 + f64::from(2 * sx + 1) / 8.0,
                            py as f64 + f64::from(2 * sy + 1) / 8.0,
                        );
                        samples |= u16::from((hole.contains)(fx, fy)) << (4 * sy + sx);
                    }
                }
                bits.push(samples);
            }
        }
        Mask { x, y, w, h, bits }
    }

    /// Whether the shape holds the sample `(sx, sy)`, counted four a pixel from the box's corner.
    fn holds(&self, sx: usize, sy: usize) -> bool {
        (self.bits[sy / 4 * self.w + sx / 4] >> (4 * (sy % 4) + sx % 4)) & 1 != 0
    }
}

/// A box's part within a picture of `width × height`: `[x, y, width, height]`.
fn within(b: Rect, width: usize, height: usize) -> [usize; 4] {
    let [x, y, w, h] = b.map(usize::from);
    let (x0, y0) = (x.min(width), y.min(height));
    [x0, y0, (x + w).min(width) - x0, (y + h).min(height) - y0]
}

/// Each screen's window, the glass to be seen there: its box and the holes its middle lies in (screens in the same
/// holes are in one window), with the pixel of the first one's middle, counted from the window's corner.
fn windows(
    screens: &[Rect],
    holes: &[Hole<'_>],
    masks: &[Mask],
    width: usize,
    height: usize,
) -> Vec<(Mask, (usize, usize))> {
    let mut groups: Vec<(Vec<usize>, Vec<[usize; 4]>)> = Vec::new();
    for s in screens {
        let part = within(*s, width, height);
        if part[2] == 0 || part[3] == 0 {
            continue;
        }
        let middle = (
            f64::from(s[0]) + f64::from(s[2]) / 2.0,
            f64::from(s[1]) + f64::from(s[3]) / 2.0,
        );
        let of: Vec<usize> = (0..holes.len())
            .filter(|&i| (holes[i].contains)(middle.0, middle.1))
            .collect();
        match groups.iter_mut().find(|(g, _)| !g.is_empty() && *g == of) {
            Some((_, boxes)) => boxes.push(part),
            None => groups.push((of, vec![part])),
        }
    }
    groups
        .into_iter()
        .map(|(of, boxes)| {
            let first = boxes[0];
            let mut round = [first[0], first[1], first[0] + first[2], first[1] + first[3]];
            for [x, y, w, h] in boxes.iter().copied().chain(of.iter().map(|&i| {
                let m = &masks[i];
                [m.x, m.y, m.w, m.h]
            })) {
                round = [
                    round[0].min(x),
                    round[1].min(y),
                    round[2].max(x + w),
                    round[3].max(y + h),
                ];
            }
            let [x, y, x1, y1] = round;
            let (w, h) = (x1 - x, y1 - y);
            let mut bits = vec![0u16; w * h];
            for b in &boxes {
                for py in b[1]..b[1] + b[3] {
                    let row = (py - y) * w + b[0] - x;
                    bits[row..row + b[2]].fill(u16::MAX);
                }
            }
            for &i in &of {
                let m = &masks[i];
                for (n, samples) in m.bits.iter().enumerate() {
                    bits[(m.y + n / m.w - y) * w + m.x + n % m.w - x] |= samples;
                }
            }
            (
                Mask { x, y, w, h, bits },
                (first[0] + first[2] / 2 - x, first[1] + first[3] / 2 - y),
            )
        })
        .collect()
}

/// A whole cover in the shade's arithmetic.
const WHOLE: i64 = 1 << 16;

/// The frame's shade on a window's glass (module docs, 5), black, in integers: a pixel's distance from each side is
/// measured straight in from the window's edge there ([`edge`]), each side's cover keeps its share of the light the
/// others leave, and the pixel's share of the window takes what is kept. The photo's share of an edge pixel stays.
fn shade_window(out: &mut [u8], width: usize, window: &Mask, middle: (usize, usize), shade: &Shade) {
    let (w, h) = (window.w, window.h);
    let top = edge(w, 4 * h, middle.0, |along, deep| window.holds(along, deep));
    let right = edge(h, 4 * w, middle.1, |along, deep| window.holds(4 * w - 1 - deep, along));
    let bottom = edge(w, 4 * h, middle.0, |along, deep| window.holds(along, 4 * h - 1 - deep));
    let left = edge(h, 4 * w, middle.1, |along, deep| window.holds(deep, along));
    for y in 0..h {
        for x in 0..w {
            let share = i64::from(window.bits[y * w + x].count_ones());
            let light = [
                cover(&shade.top, y, top[x]),
                cover(&shade.right, w - 1 - x, right[y]),
                cover(&shade.bottom, h - 1 - y, bottom[x]),
                cover(&shade.left, x, left[y]),
            ]
            .into_iter()
            .fold(WHOLE, |light, c| (light * (WHOLE - c) + WHOLE / 2) / WHOLE);
            let dark = (255 * (WHOLE - light) * share + 8 * WHOLE) / (16 * WHOLE);
            if dark == 0 {
                continue;
            }
            let i = ((window.y + y) * width + window.x + x) * 4;
            let photo = i64::from(out[i + 3]);
            let a = (photo + dark).min(255);
            for c in &mut out[i..i + 3] {
                *c = u8::try_from((2 * i64::from(*c) * photo + a) / (2 * a)).unwrap_or(u8::MAX);
            }
            out[i + 3] = u8::try_from(a).unwrap_or(u8::MAX);
        }
    }
}

/// A window's edge on one side: for each of the `n` pixels along it how deep the window begins there, in sixteenths of
/// a pixel, the mean of the pixel's four lines of samples (`held(along, deep)`: whether the window holds a sample, of
/// `depth`). It is followed from the pixel `middle` both ways while it steps by a pixel at most for a pixel along; from
/// there on (round a corner, along a side that bulges) it goes on level.
fn edge(n: usize, depth: usize, middle: usize, held: impl Fn(usize, usize) -> bool) -> Vec<i64> {
    let begins = |i: usize| -> Option<i64> {
        (4 * i..4 * i + 4)
            .map(|along| (0..depth).find(|&deep| held(along, deep)).map(|deep| deep as i64))
            .sum()
    };
    let start = begins(middle).unwrap_or(0);
    let mut out = vec![start; n];
    let ways: [Vec<usize>; 2] = [(middle + 1..n).collect(), (0..middle).rev().collect()];
    for way in ways {
        let (mut last, mut on) = (start, true);
        for i in way {
            match begins(i).filter(|d| on && d.abs_diff(last) <= 16) {
                Some(d) => last = d,
                None => on = false,
            }
            out[i] = last;
        }
    }
    out
}

/// A side's cover, in parts of [`WHOLE`], on a pixel `px` pixels in from the box's side whose window begins at `edge`
/// (in sixteenths of a pixel): at the pixel's middle, even between two pairs, none past the last.
fn cover(pairs: &[[u16; 2]], px: usize, edge: i64) -> i64 {
    let d = (16 * px as i64 + 8 - edge).max(0);
    let at = |p: [u16; 2]| (16 * i64::from(p[0]), i64::from(p[1].min(100)));
    pairs
        .windows(2)
        .map(|w| (at(w[0]), at(w[1])))
        .find(|((d0, _), (d1, _))| (*d0..*d1).contains(&d))
        .map_or(0, |((d0, c0), (d1, c1))| {
            let n = 100 * (d1 - d0);
            (2 * (c0 * (d1 - d) + c1 * (d - d0)) * WHOLE + n) / (2 * n)
        })
}

/// The ground (module docs, 1): the ground's colour joined to the border.
fn find_ground(rgb: &[u8], width: usize, height: usize, recipe: &Recipe<'_>) -> Vec<bool> {
    let n = width * height;
    if n == 0 {
        return Vec::new();
    }
    let w = recipe.ground;
    let like = |i: usize| off(&rgb[i * 3..i * 3 + 3], w) <= recipe.tolerance;
    let mut ground = vec![false; n];
    let mut stack = Vec::new();
    let seed = |i: usize, ground: &mut Vec<bool>, stack: &mut Vec<usize>| {
        if !ground[i] && like(i) {
            ground[i] = true;
            stack.push(i);
        }
    };
    for x in 0..width {
        seed(x, &mut ground, &mut stack);
        seed((height - 1) * width + x, &mut ground, &mut stack);
    }
    for y in 0..height {
        seed(y * width, &mut ground, &mut stack);
        seed(y * width + width - 1, &mut ground, &mut stack);
    }
    while let Some(i) = stack.pop() {
        let (x, y) = (i % width, i / width);
        for j in neighbours4(x, y, width, height) {
            if !ground[j] && like(j) {
                ground[j] = true;
                stack.push(j);
            }
        }
    }
    ground
}

/// The phone's colour at an edge pixel (module docs, 2): the nearest pixel of the phone beyond the edge within
/// `2 × band + 1` (the first in rows, then columns, of the nearest), else the pixel off the ground there farthest from
/// the ground's colour.
#[allow(
    clippy::too_many_arguments,
    reason = "one pixel's neighbourhood: the picture, its two masks and the pixel"
)]
fn phone_colour(
    rgb: &[u8],
    ground: &[bool],
    edge: &[bool],
    x: usize,
    y: usize,
    width: usize,
    height: usize,
    band: i64,
    w: [u8; 3],
) -> [u8; 3] {
    let mut best: Option<(i64, usize)> = None;
    let mut fallback: Option<(u8, usize)> = None;
    for_disc(x, y, width, height, 2 * band + 1, |j, d2| {
        if ground[j] {
            return;
        }
        if !edge[j] {
            if best.is_none_or(|(b, _)| d2 < b) {
                best = Some((d2, j));
            }
        } else {
            let o = off(&rgb[j * 3..j * 3 + 3], w);
            if fallback.is_none_or(|(f, _)| o > f) {
                fallback = Some((o, j));
            }
        }
    });
    let j = best
        .map(|(_, j)| j)
        .or(fallback.map(|(_, j)| j))
        .unwrap_or(y * width + x);
    [rgb[j * 3], rgb[j * 3 + 1], rgb[j * 3 + 2]]
}

/// A pixel `c`'s share of the phone's colour `f` in a mix with the ground's `w`, 0–255 (module docs, 2).
fn opacity(c: &[u8], f: [u8; 3], w: [u8; 3]) -> u8 {
    let (mut num, mut den) = (0i64, 0i64);
    for k in 0..3 {
        let wc = i64::from(w[k]) - i64::from(c[k]);
        let wf = i64::from(w[k]) - i64::from(f[k]);
        num += wc * wf;
        den += wf * wf;
    }
    if den == 0 {
        return 255;
    }
    if num <= 0 {
        return 0;
    }
    u8::try_from(((510 * num + den) / (2 * den)).min(255)).unwrap_or(u8::MAX)
}

/// One channel freed of the ground at opacity `a` (1–255): `(255 c − (255 − a) w) / a`, rounded, within 0–255.
fn free(c: u8, w: u8, a: u8) -> u8 {
    let a = i64::from(a);
    let v = 255 * i64::from(c) - (255 - a) * i64::from(w);
    if v <= 0 {
        return 0;
    }
    u8::try_from(((2 * v + a) / (2 * a)).min(255)).unwrap_or(u8::MAX)
}

fn neighbours4(x: usize, y: usize, width: usize, height: usize) -> impl Iterator<Item = usize> {
    let left = (x > 0).then(|| y * width + x - 1);
    let right = (x + 1 < width).then(|| y * width + x + 1);
    let up = (y > 0).then(|| (y - 1) * width + x);
    let down = (y + 1 < height).then(|| (y + 1) * width + x);
    [left, right, up, down].into_iter().flatten()
}

/// Calls `f(index, squared distance)` for every pixel within `r` of `(x, y)` (pixel centres), in rows, then columns.
fn for_disc(x: usize, y: usize, width: usize, height: usize, r: i64, mut f: impl FnMut(usize, i64)) {
    for dy in -r..=r {
        let ny = y as i64 + dy;
        if !(0..height as i64).contains(&ny) {
            continue;
        }
        for dx in -r..=r {
            let nx = x as i64 + dx;
            let d2 = dx * dx + dy * dy;
            if d2 > r * r || !(0..width as i64).contains(&nx) {
                continue;
            }
            f(
                usize::try_from(ny).unwrap_or(0) * width + usize::try_from(nx).unwrap_or(0),
                d2,
            );
        }
    }
}

/// Whether a picture is the recipe's: its size, then its pixels equal wherever either is not wholly transparent (a
/// transparent pixel's colour is nothing's). Nothing when it is; else where not: the two sizes, or how many
/// pixels differ and the first.
#[must_use]
pub fn same(want: &Picture, got: &Picture) -> Option<String> {
    if (got.width, got.height) != (want.width, want.height) {
        return Some(format!(
            "the picture is {} x {} pixels, the recipe makes {} x {}",
            got.width, got.height, want.width, want.height
        ));
    }
    let (want_px, got_px) = (want.rgba(), got.rgba());
    if got_px.len() != want_px.len() {
        return Some(format!(
            "the picture holds {} bytes of pixels, the recipe makes {}",
            got_px.len(),
            want_px.len()
        ));
    }
    let mut count = 0usize;
    let mut first: Option<(usize, [u8; 4], [u8; 4])> = None;
    for (i, (a, b)) in want_px.chunks_exact(4).zip(got_px.chunks_exact(4)).enumerate() {
        let alike = a == b || (a[3] == 0 && b[3] == 0);
        if !alike {
            count += 1;
            if first.is_none() {
                first = Some((i, [a[0], a[1], a[2], a[3]], [b[0], b[1], b[2], b[3]]));
            }
        }
    }
    let (i, a, b) = first?;
    Some(format!(
        "{count} pixel(s) are not the recipe's: the first at ({}, {}), the recipe's {a:?}, the picture's {b:?}",
        i % want.width.max(1),
        i / want.width.max(1)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No shade.
    static NONE: Shade = Shade {
        top: Vec::new(),
        right: Vec::new(),
        bottom: Vec::new(),
        left: Vec::new(),
    };

    /// A recipe of a white ground, its tolerance and band the defaults, cutting `holes`.
    fn recipe(holes: Vec<Hole<'static>>) -> Recipe<'static> {
        Recipe {
            ground: [255; 3],
            tolerance: 8,
            band: 3,
            holes,
            shade: &NONE,
        }
    }

    /// [`recipe`] with a shade.
    fn shaded<'a>(holes: Vec<Hole<'static>>, shade: &'a Shade) -> Recipe<'a> {
        Recipe { shade, ..recipe(holes) }
    }

    /// The box `x0..x1`, `y0..y1` as a hole.
    fn boxed(x0: f64, y0: f64, x1: f64, y1: f64) -> Hole<'static> {
        let px = |v: f64| v as u16;
        let (l, t) = (px(x0.floor()), px(y0.floor()));
        Hole {
            bounds: [l, t, px(x1.ceil()) - l, px(y1.ceil()) - t],
            contains: Box::new(move |x, y| (x0..x1).contains(&x) && (y0..y1).contains(&y)),
        }
    }

    /// A `w × h` white ground with a dark grey square `[x0, x1) × [y0, y1)` whose one-pixel rim is half white.
    fn square(w: usize, h: usize, x0: usize, x1: usize, y0: usize, y1: usize) -> Vec<u8> {
        let mut rgb = vec![255u8; w * h * 3];
        for y in y0 - 1..=y1 {
            for x in x0 - 1..=x1 {
                let inside = (x0..x1).contains(&x) && (y0..y1).contains(&y);
                let v = if inside { 40 } else { 148 }; // the rim: (40 + 255) / 2, rounded up
                rgb[(y * w + x) * 3..(y * w + x) * 3 + 3].fill(v);
            }
        }
        rgb
    }

    fn at(p: &Picture, x: usize, y: usize) -> [u8; 4] {
        let [r, g, b] = p.pixel(x, y);
        [r, g, b, p.alpha_at(x, y)]
    }

    #[test]
    fn the_ground_goes_the_edge_is_freed_of_it_and_the_phone_stays() {
        let rgb = square(40, 40, 10, 30, 10, 30);
        let p = cut_with(&rgb, 40, 40, &recipe(Vec::new()), &[]).unwrap();
        assert_eq!(at(&p, 0, 0), [0, 0, 0, 0], "the ground is transparent black");
        assert_eq!(at(&p, 20, 20), [40, 40, 40, 255], "the phone as it was");
        // the rim, half white: half opaque, its colour the phone's
        let rim = at(&p, 9, 20);
        assert_eq!(rim[..3], [40, 40, 40], "{rim:?}");
        assert!((126..=129).contains(&rim[3]), "{rim:?}");
        // over black it is no lighter than the phone: no halo
        assert!(u16::from(rim[0]) * u16::from(rim[3]) / 255 <= 40);
        // one recipe, one picture
        assert_eq!(cut_with(&rgb, 40, 40, &recipe(Vec::new()), &[]).unwrap(), p);
    }

    #[test]
    fn the_screens_and_the_holes_are_cut_through() {
        let rgb = square(40, 40, 10, 30, 10, 30);
        // a circle of radius 2 about (14, 26)
        let circle = Hole {
            bounds: [12, 24, 4, 4],
            contains: Box::new(|x: f64, y: f64| (x - 14.0) * (x - 14.0) + (y - 26.0) * (y - 26.0) < 4.0),
        };
        let p = cut_with(&rgb, 40, 40, &recipe(vec![circle]), &[[14, 14, 8, 6]]).unwrap();
        assert_eq!(at(&p, 14, 14), [0, 0, 0, 0]);
        assert_eq!(at(&p, 21, 19), [0, 0, 0, 0]);
        assert_eq!(at(&p, 22, 19)[3], 255, "beside the screen");
        assert_eq!(at(&p, 13, 25), [0, 0, 0, 0], "inside the circle");
        let e = at(&p, 12, 24);
        assert!(e[3] > 0 && e[3] < 255, "the circle's edge partly covered: {e:?}");
    }

    #[test]
    fn a_shade_lies_on_the_screens_window_by_the_distance_from_its_edges() {
        let rgb = square(60, 60, 5, 55, 5, 55);
        let screen = [20, 20, 20, 20];
        let clear = cut_with(&rgb, 60, 60, &recipe(Vec::new()), &[screen]).unwrap();
        let shade = Shade {
            top: vec![[0, 50], [10, 0]],
            left: vec![[0, 20], [4, 20], [5, 0]],
            ..Shade::default()
        };
        let p = cut_with(&rgb, 60, 60, &shaded(Vec::new(), &shade), &[screen]).unwrap();
        // past the left edge's reach, down from the top: half a pixel in 47.5 % of 255, then 22.5 %, 2.5 % and nothing
        let down = [20, 25, 29, 30, 39].map(|y| at(&p, 30, y));
        assert_eq!(down, [[0, 0, 0, 121], [0, 0, 0, 57], [0, 0, 0, 6], [0; 4], [0; 4]]);
        // past the top's, in from the left: 20 %, and halfway from there to nothing
        let across = [20, 23, 24, 25].map(|x| at(&p, x, 35));
        assert_eq!(across, [[0, 0, 0, 51], [0, 0, 0, 51], [0, 0, 0, 26], [0; 4]]);
        // in the corner each takes its share of the light the other leaves: 1 - 0.525 * 0.8
        assert_eq!(at(&p, 20, 20), [0, 0, 0, 148]);
        // the photo round the window is as it was
        for (x, y) in (0..60).flat_map(|y| (0..60).map(move |x| (x, y))) {
            if !((20..40).contains(&x) && (20..40).contains(&y)) {
                assert_eq!(at(&p, x, y), at(&clear, x, y), "({x}, {y})");
            }
        }
        // from the right and the bottom the same, the other way round
        let turned = Shade {
            bottom: shade.top.clone(),
            right: shade.left.clone(),
            ..Shade::default()
        };
        let q = cut_with(&rgb, 60, 60, &shaded(Vec::new(), &turned), &[screen]).unwrap();
        for (x, y) in (20..40).flat_map(|y| (20..40).map(move |x| (x, y))) {
            assert_eq!(at(&q, 59 - x, 59 - y), at(&p, x, y), "({x}, {y})");
        }
    }

    #[test]
    fn an_edge_pixel_keeps_its_share_of_the_photo_under_a_shade() {
        let rgb = square(60, 60, 5, 55, 5, 55);
        let screen = [24, 24, 12, 12];
        // the window covers half of each pixel of its first column
        let hole = || vec![boxed(20.5, 20.0, 40.0, 40.0)];
        let clear = cut_with(&rgb, 60, 60, &recipe(hole()), &[screen]).unwrap();
        assert_eq!(at(&clear, 20, 30), [40, 40, 40, 128]);
        let shade = Shade {
            left: vec![[0, 50], [1, 50], [2, 0]],
            ..Shade::default()
        };
        let p = cut_with(&rgb, 60, 60, &shaded(hole(), &shade), &[screen]).unwrap();
        // the other half takes half the shade's black: 128 + 64 of 255, the photo's light its 128 as before
        assert_eq!(at(&p, 20, 30), [27, 27, 27, 192]);
        assert_eq!(at(&p, 21, 30), [0, 0, 0, 128], "half a pixel in: the whole cover");
        assert_eq!(at(&p, 19, 30), at(&clear, 19, 30));
    }

    #[test]
    fn a_shades_edge_is_followed_where_it_is_flat_and_goes_on_level_past_that() {
        let rgb = square(60, 60, 5, 55, 5, 55);
        let shade = Shade {
            top: vec![[0, 40], [20, 0]],
            ..Shade::default()
        };
        // a side that bulges: two columns whose window begins eight pixels lower are shaded as their neighbours are
        let bulging = Hole {
            bounds: [18, 20, 22, 20],
            contains: Box::new(|x: f64, y: f64| {
                (20.0..40.0).contains(&y) && (20.0..40.0).contains(&x)
                    || (28.0..34.0).contains(&y) && (18.0..20.0).contains(&x)
            }),
        };
        let p = cut_with(&rgb, 60, 60, &shaded(vec![bulging], &shade), &[[24, 24, 12, 12]]).unwrap();
        assert!(at(&p, 20, 28)[3] > 0);
        assert_eq!(at(&p, 19, 28), at(&p, 20, 28));
        // a top that falls a pixel in four is followed: the same distance under it, the same cover
        let sloping = Hole {
            bounds: [20, 20, 20, 20],
            contains: Box::new(|x: f64, y: f64| (20.0..40.0).contains(&x) && y < 40.0 && y >= 20.0 + (x - 20.0) / 4.0),
        };
        let p = cut_with(&rgb, 60, 60, &shaded(vec![sloping], &shade), &[[24, 26, 12, 12]]).unwrap();
        assert!(at(&p, 20, 21)[3] > at(&p, 20, 25)[3]);
        assert_eq!(at(&p, 36, 25), at(&p, 20, 21));
        assert_eq!(at(&p, 36, 39), at(&p, 20, 35));
    }

    #[test]
    fn two_screens_of_one_hole_are_one_window_and_a_hole_of_none_stays_clear() {
        let rgb = square(60, 60, 5, 55, 5, 55);
        let shade = Shade {
            top: vec![[0, 50], [4, 50], [5, 0]],
            ..Shade::default()
        };
        let holes = vec![boxed(10.0, 10.0, 50.0, 30.0), boxed(10.0, 40.0, 20.0, 50.0)];
        let screens = [[12, 12, 10, 10], [30, 12, 10, 10]];
        let p = cut_with(&rgb, 60, 60, &shaded(holes, &shade), &screens).unwrap();
        assert_eq!(at(&p, 15, 10), [0, 0, 0, 128], "half the light, once");
        assert_eq!(at(&p, 35, 10), [0, 0, 0, 128]);
        assert_eq!(at(&p, 15, 40), [0; 4]);
    }

    #[test]
    fn ground_the_phone_encloses_stays_and_a_wrong_size_is_said() {
        // a ring of phone around a pocket of ground
        let (w, h) = (30, 30);
        let mut rgb = vec![255u8; w * h * 3];
        for y in 5..25 {
            for x in 5..25 {
                let ring = !(10..20).contains(&x) || !(10..20).contains(&y);
                if ring {
                    rgb[(y * w + x) * 3..(y * w + x) * 3 + 3].fill(30);
                }
            }
        }
        let p = cut_with(&rgb, w, h, &recipe(Vec::new()), &[]).unwrap();
        assert_eq!(at(&p, 15, 15)[3], 255, "an enclosed pocket is not the ground");
        assert_eq!(at(&p, 7, 7)[3], 255);
        assert!(
            cut_with(&rgb, w, h + 1, &recipe(Vec::new()), &[])
                .unwrap_err()
                .contains("not 30 x 31")
        );
        assert_eq!(
            cut_with(&[], 5, 0, &recipe(Vec::new()), &[]).unwrap().rgba(),
            Vec::<u8>::new(),
            "an empty picture"
        );
    }

    #[test]
    fn opacity_and_colour_are_exact_in_integers() {
        let w = [255; 3];
        assert_eq!(opacity(&[255; 3], [0; 3], w), 0);
        assert_eq!(opacity(&[0; 3], [0; 3], w), 255);
        assert_eq!(opacity(&[128; 3], [0; 3], w), 127);
        assert_eq!(opacity(&[10; 3], [100; 3], w), 255, "darker than the phone: opaque");
        assert_eq!(free(128, 255, 127), 0);
        assert_eq!(free(200, 255, 255), 200);
        assert_eq!(
            free(255, 255, 1),
            255,
            "the ground's own colour at any opacity is the ground's"
        );
        // a mix of blue and white freed of the white is the blue again
        let f = [20u8, 40, 160];
        let a = 100u8;
        let mix: Vec<u8> = (0..3)
            .map(|k| ((u16::from(f[k]) * u16::from(a) + 255 * (255 - u16::from(a)) + 127) / 255) as u8)
            .collect();
        let got = opacity(&mix, f, w);
        assert!(got.abs_diff(a) <= 1, "{got}");
        for k in 0..3 {
            assert!(
                free(mix[k], 255, got).abs_diff(f[k]) <= 3,
                "{k}: {}",
                free(mix[k], 255, got)
            );
        }
    }

    #[test]
    fn a_reduction_averages_what_each_new_pixel_covers() {
        // 4 x 2 to 2 x 1: each new pixel the mean of a 2 x 2 block
        let rgb: Vec<u8> = [0u8, 10, 20, 30, 40, 50, 60, 70]
            .iter()
            .flat_map(|&v| [v, v, v])
            .collect();
        assert_eq!(reduce(&rgb, 4, 2, 2, 1).unwrap(), vec![25, 25, 25, 45, 45, 45]);
        // 3 x 1 to 2 x 1: the middle pixel shared, half each — (2 * 0 + 1 * 90) / 3 = 30, (1 * 90 + 2 * 180) / 3 = 150
        let row: Vec<u8> = [0u8, 90, 180].iter().flat_map(|&v| [v, v, v]).collect();
        assert_eq!(reduce(&row, 3, 1, 2, 1).unwrap(), vec![30, 30, 30, 150, 150, 150]);
        // a white ground stays white; the same size is the picture itself; never larger
        let white = vec![255u8; 7 * 5 * 3];
        assert!(reduce(&white, 7, 5, 4, 3).unwrap().iter().all(|&v| v == 255));
        assert_eq!(reduce(&row, 3, 1, 3, 1).unwrap(), row);
        assert!(reduce(&row, 3, 1, 4, 1).unwrap_err().contains("never larger"));
        assert!(reduce(&row, 3, 2, 2, 1).unwrap_err().contains("not 3 x 2"));
    }

    #[test]
    fn a_reduced_cutout_takes_no_colour_from_what_is_cut_away() {
        // 4 x 1 to 2 x 1: opaque 200 beside a transparent pixel holding white, then two half opaque ones, 100 and 50
        let px = [
            [200, 200, 200, 255],
            [255, 255, 255, 0],
            [100, 100, 100, 128],
            [50, 50, 50, 128],
        ];
        let p = Picture::from_rgba(4, 1, px.as_flattened()).unwrap();
        let small = reduce_cutout(&p, 2, 1).unwrap();
        assert_eq!(
            small.rgb,
            vec![200, 200, 200, 75, 75, 75],
            "the white beside the edge is left out"
        );
        assert_eq!(small.alpha, vec![128, 128]);
        // nothing opaque: nothing at all; the same size is the picture itself; an opaque one as `reduce` has it
        let none = Picture::from_rgba(2, 1, &[9, 9, 9, 0, 8, 8, 8, 0]).unwrap();
        assert_eq!(reduce_cutout(&none, 1, 1).unwrap().rgba(), vec![0; 4]);
        assert_eq!(reduce_cutout(&p, 4, 1).unwrap(), p);
        let grey = Picture::new(2, 1, vec![10, 10, 10, 30, 30, 30]).unwrap();
        assert_eq!(
            reduce_cutout(&grey, 1, 1).unwrap(),
            Picture::new(1, 1, vec![20; 3]).unwrap()
        );
        assert!(reduce_cutout(&p, 5, 1).unwrap_err().contains("never larger"));
    }

    #[test]
    fn a_picture_is_the_recipes_or_says_where_not() {
        let rgba = |px: &[u8]| Picture::from_rgba(px.len() / 4, 1, px).unwrap();
        let want = rgba(&[0, 0, 0, 0, 9, 9, 9, 255]);
        assert_eq!(
            same(&want, &rgba(&[7, 7, 7, 0, 9, 9, 9, 255])),
            None,
            "transparent is transparent"
        );
        let e = same(&want, &rgba(&[0, 0, 0, 0, 9, 9, 8, 255])).unwrap();
        assert!(e.contains("1 pixel") && e.contains("(1, 0)"), "{e}");
        let e = same(&want, &rgba(&[0; 4])).unwrap();
        assert!(e.contains("1 x 1 pixels, the recipe makes 2 x 1"), "{e}");
        // a picture whose colours are fewer than its size says
        let short = Picture {
            width: 2,
            height: 1,
            rgb: vec![0; 3],
            alpha: Vec::new(),
        };
        assert!(same(&want, &short).unwrap().contains("bytes"));
        // an opaque picture is the recipe's opaque one
        let opaque = rgba(&[1, 2, 3, 255, 4, 5, 6, 255]);
        assert!(!opaque.has_alpha());
        assert_eq!(
            same(&opaque, &Picture::new(2, 1, vec![1, 2, 3, 4, 5, 6]).unwrap()),
            None
        );
    }
}
