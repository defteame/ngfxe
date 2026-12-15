// SPDX-License-Identifier: MPL-2.0

//! A keypad's symmetry: the plane its keys lie in, found from the keys that mirror each other ([`frame`]), and how far
//! an outline is from its partner's (or its own) mirror image there ([`gap`]).
//!
//! A phone's keypad is symmetric about its middle: `1` mirrors `3`, the soft keys each other, `2` itself. A photo
//! shows it in a plane seen a little from the side, so the axis is a fitted line — tilted as the phone stands — and
//! the plane's keystone across it makes one half a little larger than the other ([`Axis`]). The frame is that line and
//! keystone found so the pairs' middles mirror each other and the middle column's middles lie on the axis; with fewer
//! than two pairs the plane cannot be settled, and the frame is the line alone. The fit is robust: a middle far off the
//! others' frame (an outline a fit left on another line of the picture) counts less, and where three pairs or more
//! settle it the middle column only steadies it (a photo may show the middle column a little off the pairs' axis).
//!
//! Its parts ([`parts`]): the outlines it is found from, as `cargo xtask skins fit` takes them — each pair's
//! keys and each key of the middle column alone (not placed: neither a side key nor pinned, [`super::placed`]), then
//! the caps, pinned or not, paired by their keys or each its own mirror image. A part's middle ([`middle`]) is the area centroid of its
//! outline's chord ring ([`super::area_centroid`]), so it does not depend on where the outline starts or how its
//! points are laid out. A view's own outlines give its frame as stored ([`view_frame`]), which the skin editor's page
//! ports (`gen ts`'s frames hold the port to it).

use super::curve::{Axis, Curve, P};
use super::{area_centroid, placed, solve, upright_through};
use crate::geom::ring_distance;
use crate::v5::View;

/// The symmetric pairs, by the face's key names: each left key and its right partner.
pub const PAIRS: [(&str, &str); 7] = [
    ("1", "3"),
    ("4", "6"),
    ("7", "9"),
    ("*", "#"),
    ("send", "end"),
    ("lsk", "rsk"),
    ("left", "right"),
];

/// The keys of the middle column, each its own mirror image.
pub const CENTRE: [&str; 7] = ["2", "5", "8", "0", "up", "down", "select"];

/// A key's mirror partner (its own name for a key of the middle column), if it has one.
#[must_use]
pub fn partner(key: &str) -> Option<&'static str> {
    PAIRS
        .iter()
        .find_map(|(a, b)| {
            if *a == key {
                Some(*b)
            } else if *b == key {
                Some(*a)
            } else {
                None
            }
        })
        .or_else(|| CENTRE.iter().copied().find(|c| *c == key))
}

/// The largest keystone a plane is taken with, per pixel: a photo's keypad is seen near square on, and a fit beyond
/// this is the outlines' own asymmetry, not the plane's.
pub const KEYSTONE_MAX: f64 = 2.5e-4;

/// A view's mirror frame: the axis (with its plane's keystone where one was found) and how it was found.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    /// The axis, and the plane's keystone across it.
    pub axis: Axis,
    /// The plane found (else the line alone).
    pub plane: bool,
    /// The pairs it was found from.
    pub pairs: usize,
    /// The middle column's keys it was found from.
    pub centres: usize,
    /// The root mean square of the misfit, pixels: a pair's middles' mirror and a middle key's middle off the axis.
    pub misfit: f64,
}

impl Frame {
    /// The frame, for a view's row.
    #[must_use]
    pub fn words(&self) -> String {
        let tilt = libm::atan(self.axis.dir[0] / self.axis.dir[1]).to_degrees();
        if self.plane {
            format!(
                "the keypad's plane from {} pair(s) and {} middle key(s): axis tilted {tilt:+.2}°, keystone {:+.3} a \
                 thousand pixels, misfit {:.2} px",
                self.pairs,
                self.centres,
                self.axis.keystone * 1000.0,
                self.misfit
            )
        } else {
            format!(
                "the line axis alone (no plane: {}), from {} pair(s) and {} middle key(s): tilted {tilt:+.2}°, misfit \
                 {:.2} px",
                if self.pairs < 2 {
                    "fewer than two pairs"
                } else {
                    "its keystone beyond the most a photo shows"
                },
                self.pairs,
                self.centres,
                self.misfit
            )
        }
    }
}

/// The misfit of an axis of parameters `[a, b, k, d]` (the line `x = a + b y`, its keystone `k` a thousand pixels
/// centred `d` hundred pixels along it from the height `y0`): each pair's middles mirrored onto each other, each
/// middle key's on the axis — in the plane's upright frame.
struct Fit<'a> {
    pairs: &'a [(P, P)],
    centres: &'a [P],
    y0: f64,
    keystone: bool,
    /// Each pair's weight, then each middle key's (robust: an outline's middle far off the others' frame counts less).
    weights: Vec<f64>,
}

impl Fit<'_> {
    fn axis(&self, x: &[f64]) -> Axis {
        let (a, b) = (x[0], x[1]);
        let mut axis = Axis::upright(a, b);
        // anchored across from the middles' mean height; the keystone's centre, as far along the axis from there as
        // the plane puts it (a keypad seen from above or below as well), is carried as the skew its offset makes
        axis.at = [a + b * self.y0, self.y0];
        if self.keystone {
            axis.keystone = x.get(2).copied().unwrap_or(0.0) / 1000.0;
            let back = x.get(3).copied().unwrap_or(0.0) * 100.0 * (1.0 + b * b).sqrt();
            axis.skew = -2.0 * axis.keystone * back;
        }
        axis
    }
}

impl solve::Problem for Fit<'_> {
    fn residuals(&self, x: &[f64]) -> Vec<f64> {
        let w = |i: usize| self.weights.get(i).copied().unwrap_or(1.0);
        self.misfits(x)
            .into_iter()
            .enumerate()
            .flat_map(|(i, m)| m.into_iter().map(move |v| v * w(i)))
            .collect()
    }
}

impl Fit<'_> {
    /// Each pair's misfit (its middles' mirror apart, across and along) and each middle key's (off the axis),
    /// unweighted.
    fn misfits(&self, x: &[f64]) -> Vec<Vec<f64>> {
        let axis = self.axis(x);
        let mut r = Vec::new();
        for (l, rt) in self.pairs {
            let (a, b) = (axis.rectified(*l), axis.rectified(*rt));
            r.push(vec![a[0] + b[0], a[1] - b[1]]);
        }
        for c in self.centres {
            r.push(vec![axis.rectified(*c)[0]]);
        }
        r
    }

    /// Fitted from `x`, then fitted again three times with each entry weighted by how far it is off (Huber's: past
    /// [`ROBUST`] pixels, the less the further), so an outline whose middle its fit put off its cap (a side on another
    /// line of the picture) bends the frame little; the parameters found.
    fn robust(&mut self, x: &[f64]) -> Vec<f64> {
        // where the pairs settle the frame (three or more), the middle column only steadies it: a photo may show its
        // keys a little off the pairs' axis ([`middle_axis`])
        let centre = if self.pairs.len() >= 3 { CENTRE_WEIGHT } else { 1.0 };
        let base: Vec<f64> = (0..self.pairs.len() + self.centres.len())
            .map(|i| if i < self.pairs.len() { 1.0 } else { centre })
            .collect();
        self.weights.clone_from(&base);
        let mut x = solve::minimise(self, x, 100);
        for _ in 0..3 {
            self.weights = self
                .misfits(&x)
                .iter()
                .zip(&base)
                .map(|(m, b)| {
                    let r = m.iter().map(|v| v * v).sum::<f64>().sqrt();
                    b * if r <= ROBUST { 1.0 } else { (ROBUST / r).sqrt() }
                })
                .collect();
            x = solve::minimise(self, &x, 100);
        }
        x
    }
}

/// A middle key's weight in the frame's fit where three pairs or more settle it ([`Fit::robust`]).
const CENTRE_WEIGHT: f64 = 0.2;

/// Past this misfit an entry of the frame's fit counts less, pixels ([`Fit::robust`]).
const ROBUST: f64 = 1.0;

/// The frame of a view's keys: `pairs` the middles of each pair's left and right outline, `centres` those of the middle
/// column's; `None` with no pair and fewer than two middle keys.
#[must_use]
pub fn frame(pairs: &[(P, P)], centres: &[P]) -> Option<Frame> {
    let mids: Vec<P> = pairs
        .iter()
        .map(|(l, r)| [f64::midpoint(l[0], r[0]), f64::midpoint(l[1], r[1])])
        .chain(centres.iter().copied())
        .collect();
    if mids.len() < 2 || pairs.is_empty() {
        return None;
    }
    let start = upright_through(&mids);
    let b0 = start.dir[0] / start.dir[1];
    let y0 = mids.iter().map(|p| p[1]).sum::<f64>() / mids.len() as f64;
    let mut line = Fit {
        pairs,
        centres,
        y0,
        keystone: false,
        weights: Vec::new(),
    };
    let x = line.robust(&[start.at[0], b0]);
    // the misfit as it is, every entry counted alike
    let misfit = |p: &Fit<'_>, x: &[f64]| {
        let r: Vec<f64> = p.misfits(x).into_iter().flatten().collect();
        let n = r.len().max(1) as f64;
        (r.iter().map(|v| v * v).sum::<f64>() / n).sqrt()
    };
    let lined = Frame {
        axis: line.axis(&x),
        plane: false,
        pairs: pairs.len(),
        centres: centres.len(),
        misfit: misfit(&line, &x),
    };
    if pairs.len() < 2 {
        return Some(lined);
    }
    let mut plane = Fit {
        keystone: true,
        weights: Vec::new(),
        ..line
    };
    let xp = plane.robust(&[x[0], x[1], 0.0, 0.0]);
    let axis = plane.axis(&xp);
    if axis.keystone.abs() > KEYSTONE_MAX {
        return Some(lined);
    }
    Some(Frame {
        axis,
        plane: true,
        misfit: misfit(&plane, &xp),
        ..lined
    })
}

/// How far a key of the middle column may stand off the pairs' axis and still be mirrored about it, a reference
/// picture's pixels: further, the photo shows the middle column off the pairs' axis (a keypad not quite
/// mirror-symmetric as photographed), and the key is its own mirror image about its own axis instead
/// ([`middle_axis`]).
pub const MIDDLE_OFF: f64 = 3.0;

/// The axis a key of the middle column is its own mirror image about: the frame's, or — where the key's middle stands
/// more than [`MIDDLE_OFF`] (times `per`, the picture's pixels a reference pixel) off it — the axis parallel to it
/// through the key's middle, with no keystone.
#[must_use]
pub fn middle_axis(axis: &Axis, middle: P, per: f64) -> Axis {
    if axis.side(middle).abs() <= MIDDLE_OFF * per {
        return *axis;
    }
    Axis {
        at: middle,
        dir: axis.dir,
        keystone: 0.0,
        skew: 0.0,
    }
}

/// How far outline `a` is from `b`'s mirror image about `axis` (`b` itself for a key of the middle column), measured in
/// the plane's upright frame: the mean and the worst distance of each point of either to the other, both ways, pixels.
#[must_use]
pub fn gap(a: &Curve, b: &Curve, axis: &Axis) -> (f64, f64) {
    let pa: Vec<P> = a.samples(0.5).iter().map(|s| axis.rectified(s.p)).collect();
    let pb: Vec<P> = b
        .samples(0.5)
        .iter()
        .map(|s| {
            let r = axis.rectified(s.p);
            [-r[0], r[1]]
        })
        .collect();
    if pa.is_empty() || pb.is_empty() {
        return (f64::INFINITY, f64::INFINITY);
    }
    let d: Vec<f64> = pa
        .iter()
        .step_by(2)
        .map(|p| ring_distance(&pb, *p))
        .chain(pb.iter().step_by(2).map(|p| ring_distance(&pa, *p)))
        .collect();
    let mean = d.iter().sum::<f64>() / d.len().max(1) as f64;
    (mean, d.iter().copied().fold(0.0, f64::max))
}

/// An outline a view's frame is found from: a key's, by its index in the view's keys, or a cap's, by its index in its
/// caps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// A key's outline (`keys[i]`).
    Key(usize),
    /// A cap's outline (`caps[i]`).
    Cap(usize),
}

/// The outlines a view's frame is found from ([`parts`]): each pair's left and right, and the middle column's, in the
/// order [`frame`] takes their middles.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Parts {
    /// Each pair's left outline and its right.
    pub pairs: Vec<(Part, Part)>,
    /// The middle column's outlines, each its own mirror image.
    pub centres: Vec<Part>,
}

/// A key alone by its name: the first of the view's keys of that name neither placed ([`super::placed`]: a side key,
/// or pinned) nor a cap's key.
fn alone(view: &View, name: &str) -> Option<usize> {
    if view.caps.iter().any(|c| c.keys.iter().any(|k| k == name)) {
        return None;
    }
    view.keys.iter().position(|k| k.key == name && !placed(name, k.pinned))
}

/// A cap's mirror partner among the caps `among` takes: the first other whose keys are its keys' partners (a key with
/// none its own).
#[must_use]
pub fn cap_partner(view: &View, ci: usize, among: impl Fn(usize) -> bool) -> Option<usize> {
    let sorted = |k: Vec<String>| {
        let mut k = k;
        k.sort();
        k
    };
    let mine = sorted(
        view.caps
            .get(ci)?
            .keys
            .iter()
            .map(|k| partner(k).unwrap_or(k).to_owned())
            .collect(),
    );
    (0..view.caps.len())
        .filter(|&cj| among(cj))
        .find(|&cj| cj != ci && sorted(view.caps[cj].keys.clone()) == mine)
}

/// Whether a cap is its own mirror image: each of its keys' partners is one of its keys (a four-way, a rocker of the
/// middle column).
#[must_use]
pub fn self_cap(view: &View, ci: usize) -> bool {
    view.caps.get(ci).is_some_and(|c| {
        c.keys
            .iter()
            .all(|k| partner(k).is_some_and(|p| c.keys.iter().any(|x| x == p)))
    })
}

/// The outlines a view's frame is found from, as `cargo xtask skins fit` takes them: each pair's keys and each key of
/// the middle column alone ([`PAIRS`]' and [`CENTRE`]'s, in their order: the first key of its name that is neither
/// placed nor a cap's key: a pinned key is left out); then, cap by cap, each cap of two keys or more of the view's that
/// `outlined` takes (the fit: a cap it fits), pinned or not (a cap set by hand is one symmetric shape, its middle as
/// sure as a fitted one's) — a pair's where its partner ([`cap_partner`]) comes after it, else the middle column's
/// where it is its own mirror image ([`self_cap`]).
#[must_use]
pub fn parts(view: &View, outlined: impl Fn(usize) -> bool) -> Parts {
    let placed_here = |n: &str| view.keys.iter().any(|k| k.key == n);
    let takes = |ci: usize| {
        view.caps
            .get(ci)
            .is_some_and(|c| c.keys.iter().filter(|n| placed_here(n)).count() >= 2)
            && outlined(ci)
    };
    let mut pairs: Vec<(Part, Part)> = PAIRS
        .iter()
        .filter_map(|(a, b)| Some((Part::Key(alone(view, a)?), Part::Key(alone(view, b)?))))
        .collect();
    let mut centres: Vec<Part> = CENTRE.iter().filter_map(|n| alone(view, n).map(Part::Key)).collect();
    for ci in (0..view.caps.len()).filter(|&ci| takes(ci)) {
        match cap_partner(view, ci, takes) {
            Some(cj) if cj > ci => pairs.push((Part::Cap(ci), Part::Cap(cj))),
            _ if self_cap(view, ci) => centres.push(Part::Cap(ci)),
            _ => {}
        }
    }
    Parts { pairs, centres }
}

/// The outlines a view's frame is found from, of those it stores ([`parts`], every cap of the view taken).
#[must_use]
pub fn view_parts(view: &View) -> Parts {
    parts(view, |_| true)
}

/// A part's middle: the area centroid ([`super::area_centroid`]) of its stored outline's chord ring (the ring the app
/// hit-tests, [`Ring::chords`](crate::ring::Ring::chords)); `None` where the view holds no such part.
#[must_use]
pub fn middle(view: &View, part: Part) -> Option<P> {
    let ring = match part {
        Part::Key(i) => &view.keys.get(i)?.outline,
        Part::Cap(i) => &view.caps.get(i)?.outline,
    };
    Some(area_centroid(&ring.chords()))
}

/// A view's frame from the outlines it stores: [`frame`] of its [`view_parts`]' middles — the frame `cargo xtask skins
/// fit --score` finds, every outline held as it is.
#[must_use]
pub fn view_frame(view: &View) -> Option<Frame> {
    let parts = view_parts(view);
    let pairs: Vec<(P, P)> = parts
        .pairs
        .iter()
        .filter_map(|(a, b)| Some((middle(view, *a)?, middle(view, *b)?)))
        .collect();
    let centres: Vec<P> = parts.centres.iter().filter_map(|c| middle(view, *c)).collect();
    frame(&pairs, &centres)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fit::curve::unit;
    use crate::geom::{norm, sub};

    #[test]
    fn a_plane_is_found_from_the_pairs_that_mirror_in_it() {
        // a keypad in a plane of keystone 0.1 a thousand pixels, its axis tilted: the pairs' middles mirrored about it
        let truth = Axis {
            at: [300.0, 500.0],
            dir: unit([0.03, 1.0]),
            keystone: 1e-4,
            skew: 0.0,
        };
        let lefts = [[220.0, 400.0], [215.0, 470.0], [212.0, 540.0], [210.0, 610.0]];
        let pairs: Vec<(P, P)> = lefts.iter().map(|l| (*l, truth.mirror(*l))).collect();
        let centres: Vec<P> = [400.0, 470.0, 540.0].map(|y| truth.unframe([0.0, y - 500.0])).to_vec();
        let f = frame(&pairs, &centres).expect("a frame");
        assert!(f.plane, "{f:?}");
        assert!((f.axis.keystone - truth.keystone).abs() < 1e-6, "{f:?}");
        assert!(f.misfit < 1e-3, "{f:?}");
        for (l, r) in &pairs {
            assert!(norm(sub(f.axis.mirror(*l), *r)) < 0.01, "{l:?} {r:?} {f:?}");
        }
        // a keypad seen square on: its line exactly, no keystone to speak of
        let square = Axis { keystone: 0.0, ..truth };
        let pairs: Vec<(P, P)> = lefts.iter().map(|l| (*l, square.mirror(*l))).collect();
        let f = frame(&pairs, &centres).expect("a frame");
        assert!(f.axis.keystone.abs() < 1e-7 && f.misfit < 1e-3, "{f:?}");
        for (l, r) in &pairs {
            assert!(norm(sub(f.axis.mirror(*l), *r)) < 0.01, "{f:?}");
        }
        // one pair: the line alone, and said so
        let one = frame(&pairs[..1], &centres).expect("a frame");
        assert!(
            !one.plane && one.words().contains("fewer than two pairs"),
            "{}",
            one.words()
        );
    }
}
