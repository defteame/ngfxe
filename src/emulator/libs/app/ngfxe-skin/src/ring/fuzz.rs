// SPDX-License-Identifier: MPL-2.0

//! The ring's validity fuzzed near touching: rings drawn at random from a seed (`NGFXE_TEST_SEED` replays a run; the
//! seed is said when a case fails), built to lie just apart, just touching and just crossing.
//!
//! - Straight-sided rings against exact arithmetic. A ring of corners alone is its own chord ring, every point a
//!   whole number of hundredths, so whether it is valid has an exact answer: in whole numbers, its points apart in a
//!   row, whether two of its sides cross, touch or fold back, and its area. [`Ring::fault`] must give that answer, and
//!   say the fault exact arithmetic finds first (a crossing before too small an area, as a bow-tie's), for
//!   rings on a coarse grid (collinear sides, shared corners and corners on sides at every turn), for notched rings
//!   whose notch stops a hundredth short of the far side, reaches it or crosses it, and again with each ring turned to
//!   start elsewhere, run the other way and moved.
//! - The crossing search against a brute force. On the chord rings of rings with curves and roundings (notches
//!   whose curved tip passes within hundredths of the far side, stars with long handles), the sorted sweep of
//!   `chords_fault` must find a fault exactly when testing every pair of chords does.
//! - Roundings at the edge of fitting. On rectangles, upright and tilted by a (3, 4) step, two roundings whose
//!   reaches add up to a side's length less a hundredth, the length itself, and a hundredth more: valid, valid, not.
//! - Anything at all is drawn, cut into chords, hit-tested and tested for validity without a panic.

use ngfxe_testkit::rng::Rng;

use super::*;

/// The run's seed when `NGFXE_TEST_SEED` is not set.
const SEED: u64 = 0x0052_1C65_F022;

fn rng(salt: u64) -> Rng {
    Rng::salted(SEED, salt)
}

/// The seed to replay a failure with.
fn seed() -> String {
    format!("NGFXE_TEST_SEED={:#x}", Rng::seed_from_env(SEED))
}

/// A whole number in `lo..=hi`.
fn int(rng: &mut Rng, lo: i64, hi: i64) -> i64 {
    lo + rng.below((hi - lo + 1).unsigned_abs()) as i64
}

fn hund(v: i64) -> Hundredths {
    Hundredths::try_from(v).expect("a fuzzed number fits")
}

fn polygon(pts: &[[i64; 2]]) -> Ring {
    Ring::new(pts.iter().map(|p| Point::corner([hund(p[0]), hund(p[1])])).collect())
}

fn cross_i(o: [i64; 2], a: [i64; 2], b: [i64; 2]) -> i128 {
    i128::from(a[0] - o[0]) * i128::from(b[1] - o[1]) - i128::from(a[1] - o[1]) * i128::from(b[0] - o[0])
}

fn within_i(p: [i64; 2], q: [i64; 2], r: [i64; 2]) -> bool {
    r[0] >= p[0].min(q[0]) && r[0] <= p[0].max(q[0]) && r[1] >= p[1].min(q[1]) && r[1] <= p[1].max(q[1])
}

/// Whether the closed sides `a`–`b` and `c`–`d` meet, exactly.
fn meet_i(a: [i64; 2], b: [i64; 2], c: [i64; 2], d: [i64; 2]) -> bool {
    let (d1, d2, d3, d4) = (cross_i(c, d, a), cross_i(c, d, b), cross_i(a, b, c), cross_i(a, b, d));
    if d1.signum() * d2.signum() < 0 && d3.signum() * d4.signum() < 0 {
        return true;
    }
    (d1 == 0 && within_i(c, d, a))
        || (d2 == 0 && within_i(c, d, b))
        || (d3 == 0 && within_i(a, b, c))
        || (d4 == 0 && within_i(a, b, d))
}

/// What makes a ring not valid, by kind: the order [`Ring::fault`] says them in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fault {
    /// Fewer than 3 or more than 256 points.
    Count,
    /// Two points in a row the same.
    Repeated,
    /// Two sides cross or touch, or a side folds back over its neighbour.
    Crossing,
    /// Simple, but less than 1 px².
    Small,
}

/// The kind of fault [`Ring::fault`]'s words say.
fn kind(words: &str) -> Fault {
    if words.starts_with("an outline of") {
        Fault::Count
    } else if words.contains("are one point") {
        Fault::Repeated
    } else if words.starts_with("it crosses or touches itself") || words.starts_with("it folds back") {
        Fault::Crossing
    } else if words.starts_with("it encloses") {
        Fault::Small
    } else {
        panic!("words of no kind: {words}")
    }
}

/// What makes a ring of corners not valid by the rules, in whole hundredths, `None` when it is valid: 3 to 256
/// points, apart in a row, no two sides meeting but neighbours at their shared corner, no neighbour folding back over
/// the other (every pair of sides tested), and at least 1 px² (2 × 10⁴ hundredths² in twice the area); a crossing said
/// before too small an area, as a bow-tie's is.
fn exact_fault(p: &[[i64; 2]]) -> Option<Fault> {
    let n = p.len();
    if !(MIN_POINTS..=MAX_POINTS).contains(&n) {
        return Some(Fault::Count);
    }
    let at = |i: usize| p[i % n];
    if (0..n).any(|i| at(i) == at(i + 1)) {
        return Some(Fault::Repeated);
    }
    for i in 0..n {
        for j in i + 1..n {
            let (a, b, c, d) = (at(i), at(i + 1), at(j), at(j + 1));
            let shared = if j == i + 1 {
                Some((b, a, d))
            } else if i == 0 && j == n - 1 {
                Some((a, b, c))
            } else {
                None
            };
            match shared {
                Some((o, x, y)) => {
                    let dot = i128::from(x[0] - o[0]) * i128::from(y[0] - o[0])
                        + i128::from(x[1] - o[1]) * i128::from(y[1] - o[1]);
                    if cross_i(o, x, y) == 0 && dot > 0 {
                        return Some(Fault::Crossing);
                    }
                }
                None => {
                    if meet_i(a, b, c, d) {
                        return Some(Fault::Crossing);
                    }
                }
            }
        }
    }
    let area2: i128 = (0..n).map(|i| cross_i(at(0), at(i), at(i + 1))).sum();
    (area2.abs() < 20_000).then_some(Fault::Small)
}

/// [`chords_fault`]'s answer found by testing every pair of chords (the same predicates, no sweep): whether the chord
/// ring is at fault.
fn brute_fault(p: &[[f64; 2]]) -> bool {
    let n = p.len();
    if n < 3 {
        return true;
    }
    let at = |i: usize| p[i % n];
    let o = at(0);
    let area2: f64 = (0..n).map(|i| orient(o, at(i), at(i + 1))).sum();
    if area2.abs() < 2.0 * 100.0 * 100.0 {
        return true;
    }
    for i in 0..n {
        for j in i + 1..n {
            let (a, b, c, d) = (at(i), at(i + 1), at(j), at(j + 1));
            let shared = if j == i + 1 {
                Some((b, a, d))
            } else if i == 0 && j == n - 1 {
                Some((a, b, c))
            } else {
                None
            };
            match shared {
                Some((o, x, y)) => {
                    let dot = (x[0] - o[0]) * (y[0] - o[0]) + (x[1] - o[1]) * (y[1] - o[1]);
                    if orient(o, x, y) == 0.0 && dot > 0.0 {
                        return true;
                    }
                }
                None => {
                    if chords_meet(a, b, c, d).is_some() {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// The ring turned to start at `k`, run the other way when `back`, moved by `by`.
fn moved(p: &[[i64; 2]], k: usize, back: bool, by: [i64; 2]) -> Vec<[i64; 2]> {
    let n = p.len();
    let mut q: Vec<[i64; 2]> = (0..n)
        .map(|i| p[(i + k) % n])
        .map(|a| [a[0] + by[0], a[1] + by[1]])
        .collect();
    if back {
        q.reverse();
    }
    q
}

/// A ring of corners on a coarse grid: few places, so sides run along each other, corners land on sides and on each
/// other, and rings fold back, now and then a hundredth off the grid.
fn grid_ring(rng: &mut Rng) -> Vec<[i64; 2]> {
    let n = int(rng, 3, 14) as usize;
    let step = int(rng, 100, 900);
    let side = int(rng, 2, 6);
    (0..n)
        .map(|_| {
            let nudge = |rng: &mut Rng| if rng.chance(15) { int(rng, -1, 1) } else { 0 };
            [
                int(rng, 0, side) * step + nudge(rng),
                int(rng, 0, side) * step + nudge(rng),
            ]
        })
        .collect()
}

/// A notched ring: a rectangle whose top dips in a V to `gap` hundredths above its bottom (under 0: through it), its
/// corners sheared by a whole step, and turned a quarter now and then.
fn notched_ring(rng: &mut Rng, gap: i64) -> Vec<[i64; 2]> {
    let (w, h) = (int(rng, 2_000, 40_000), int(rng, 2_000, 40_000));
    let x1 = int(rng, w / 4, w / 2);
    let (x0, x2) = (x1 - int(rng, 10, w / 4 - 10), x1 + int(rng, 10, w / 4));
    let pts = [[0, 0], [w, 0], [w, h], [x2, h], [x1, gap], [x0, h], [0, h]];
    let shear = int(rng, -3, 3);
    let quarter = rng.chance(50);
    pts.iter()
        .map(|p| {
            let q = [p[0] + shear * p[1], p[1]];
            if quarter { [-q[1], q[0]] } else { q }
        })
        .collect()
}

#[test]
fn rings_of_corners_are_found_valid_as_exact_arithmetic_finds_them() {
    let mut r = rng(1);
    let (mut valid, mut not, mut crossing) = (0, 0, 0);
    for case in 0..3_000 {
        let p = grid_ring(&mut r);
        let want = exact_fault(&p);
        let ring = polygon(&p);
        // valid or not, and the fault of the kind exact arithmetic finds first
        let found = ring.fault();
        assert_eq!(
            found.as_deref().map(kind),
            want,
            "{} case {case}: {} {found:?}",
            seed(),
            ring.text()
        );
        // turned, run the other way and moved, it is found the same
        let n = p.len();
        let q = moved(
            &p,
            int(&mut r, 0, n as i64 - 1) as usize,
            r.chance(50),
            [int(&mut r, -50_000, 50_000), int(&mut r, -50_000, 50_000)],
        );
        assert_eq!(
            polygon(&q).fault().as_deref().map(kind),
            want,
            "{} case {case}: {}",
            seed(),
            polygon(&q).text()
        );
        match want {
            None => valid += 1,
            Some(Fault::Crossing) => {
                not += 1;
                crossing += 1;
            }
            Some(_) => not += 1,
        }
    }
    assert!(
        valid > 300 && not > 300 && crossing > 300,
        "{valid} valid, {not} not, {crossing} crossing"
    );
}

#[test]
fn a_notch_a_hundredth_short_of_the_far_side_is_valid_and_one_touching_it_is_not() {
    let mut r = rng(2);
    for case in 0..1_000 {
        let gap = int(&mut r, -2, 2);
        let p = notched_ring(&mut r, gap);
        let want = exact_fault(&p);
        assert_eq!(
            want,
            (gap <= 0).then_some(Fault::Crossing),
            "{} case {case}: {p:?}",
            seed()
        );
        let ring = polygon(&p);
        let found = ring.fault();
        assert_eq!(
            found.as_deref().map(kind),
            want,
            "{} case {case}: {} {found:?}",
            seed(),
            ring.text()
        );
        let q = moved(
            &p,
            int(&mut r, 0, 6) as usize,
            r.chance(50),
            [int(&mut r, -9_000, 9_000), 0],
        );
        assert_eq!(
            polygon(&q).fault().as_deref().map(kind),
            want,
            "{} case {case}: {}",
            seed(),
            polygon(&q).text()
        );
    }
}

/// A notched ring with curves: its V's tip a curve point whose handles pull along the far side at `gap` hundredths
/// from it, its outer corners rounded.
fn curved_notch(rng: &mut Rng, gap: i64) -> Ring {
    let (w, h) = (int(rng, 2_000, 30_000), int(rng, 2_000, 30_000));
    let x1 = int(rng, w / 4, w / 2);
    let (x0, x2) = (x1 - int(rng, 50, w / 8), x1 + int(rng, 50, w / 8));
    let r = int(rng, 1, 400.min(w / 8).min(h / 8));
    let handle = int(rng, 1, (x1 - x0).min(x2 - x1));
    let tip = Point::curve(
        [hund(x1), hund(gap)],
        [hund(handle), 0],
        [hund(-handle), 0],
        rng.chance(50),
    );
    Ring::new(vec![
        Point::rounded([0, 0], hund(r)),
        Point::rounded([hund(w), 0], hund(r)),
        Point::rounded([hund(w), hund(h)], hund(r)),
        Point::corner([hund(x2), hund(h)]),
        tip,
        Point::corner([hund(x0), hund(h)]),
        Point::rounded([0, hund(h)], hund(r)),
    ])
}

/// A star of curve points with long handles: it crosses itself often, and often only just.
fn curved_star(rng: &mut Rng) -> Ring {
    let n = int(rng, 3, 12) as usize;
    let size = int(rng, 500, 20_000);
    let points = (0..n)
        .map(|i| {
            // whole-number directions round the centre, each its own reach
            let dirs = [
                [1000, 0],
                [707, 707],
                [0, 1000],
                [-707, 707],
                [-1000, 0],
                [-707, -707],
                [0, -1000],
                [707, -707],
            ];
            let d = dirs[(i * 8 / n) % 8];
            let reach = int(rng, size / 3, size);
            let at = [hund(d[0] * reach / 1000), hund(d[1] * reach / 1000)];
            let h = [hund(int(rng, -size, size) / 2), hund(int(rng, -size, size) / 2)];
            match rng.below(4) {
                0 => Point::corner(at),
                1 => Point::rounded(at, hund(int(rng, 1, size / 4))),
                _ => Point::curve(at, [-h[0], -h[1]], h, true),
            }
        })
        .collect();
    Ring::new(points)
}

#[test]
fn the_sorted_sweep_finds_what_testing_every_pair_finds() {
    let mut r = rng(3);
    let (mut faults, mut fine) = (0, 0);
    for case in 0..1_500 {
        // curved notches and stars, and rings of corners on a grid, whose chords share ends and lie along each other
        let ring = match case % 3 {
            0 => {
                let gap = int(&mut r, -5, 5);
                curved_notch(&mut r, gap)
            }
            1 => curved_star(&mut r),
            _ => polygon(&grid_ring(&mut r)),
        };
        let c = ring.chords_h();
        let sweep = chords_fault(&c).is_some();
        assert_eq!(
            sweep,
            brute_fault(&c),
            "{} case {case}: {} {:?}",
            seed(),
            ring.text(),
            chords_fault(&c)
        );
        if sweep {
            faults += 1;
        } else {
            fine += 1;
        }
    }
    assert!(faults > 300 && fine > 300, "{faults} at fault, {fine} not");
}

#[test]
fn a_curved_notch_a_hundredth_off_the_far_side_is_valid_and_one_through_it_is_not() {
    let mut r = rng(4);
    for case in 0..1_000 {
        // the tip's curve is flat along the side: at 1 or more hundredths above it, apart; at 0, on it; under, through
        let gap = int(&mut r, -3, 3);
        let ring = curved_notch(&mut r, gap);
        let f = ring.fault();
        assert_eq!(f.is_none(), gap > 0, "{} case {case}: {} {f:?}", seed(), ring.text());
    }
}

#[test]
fn roundings_fit_up_to_the_sides_length_and_not_a_hundredth_beyond() {
    let mut r = rng(5);
    let mut held = 0;
    for case in 0..1_000 {
        // a rectangle along (3, 4)·k and (−4, 3)·k, or upright: its corners turn a right angle exactly
        let tilted = r.chance(50);
        let (k, m) = (int(&mut r, 20, 2_000), int(&mut r, 20, 2_000));
        let (u, v) = if tilted {
            ([3 * k, 4 * k], [-4 * m, 3 * m])
        } else {
            ([5 * k, 0], [0, 5 * m])
        };
        let len = 5 * k;
        let short = 5 * m;
        let over = int(&mut r, -1, 1);
        // the two roundings along the first side reach len + over between them; the others fit the short sides
        let ra = int(&mut r, 1, (len - 1).min(short / 2));
        let rb = len + over - ra;
        if rb <= 0 || rb > short / 2 {
            continue;
        }
        let c = [[0, 0], u, [u[0] + v[0], u[1] + v[1]], v];
        let rs = [ra, rb, 1, 1];
        let ring = Ring::new(
            c.iter()
                .zip(rs)
                .map(|(p, rr)| Point::rounded([hund(p[0]), hund(p[1])], hund(rr)))
                .collect(),
        );
        let f = ring.fault();
        assert_eq!(f.is_none(), over <= 0, "{} case {case}: {} {f:?}", seed(), ring.text());
        held += 1;
    }
    assert!(held > 300, "{held}");
}

#[test]
fn anything_at_all_is_drawn_and_tested_without_a_panic() {
    let mut r = rng(6);
    for _ in 0..400 {
        let n = int(&mut r, 0, 12) as usize;
        let big = if r.chance(20) { LIMIT - 1 } else { 5_000 };
        let any = |r: &mut Rng| hund(int(r, -i64::from(big), i64::from(big)));
        let points = (0..n)
            .map(|_| match r.below(3) {
                0 => Point::corner([any(&mut r), any(&mut r)]),
                1 => Point::rounded([any(&mut r), any(&mut r)], any(&mut r).abs()),
                _ => Point::curve(
                    [any(&mut r), any(&mut r)],
                    [any(&mut r), any(&mut r)],
                    [any(&mut r), any(&mut r)],
                    r.chance(50),
                ),
            })
            .collect();
        let ring = Ring::new(points);
        let _ = ring.fault();
        let d = ring.d();
        let pieces = ring.pieces();
        // the path data has a command a piece but a last straight one, and closes
        if n > 0 {
            let commands = d.split(' ').filter(|w| matches!(*w, "L" | "C")).count();
            let last_line = matches!(pieces.last(), Some(Piece::Line { .. }));
            assert_eq!(commands, pieces.len() - usize::from(last_line), "{d}");
            assert!(d.starts_with("M ") && d.ends_with(" Z"), "{d}");
        }
        let c = ring.chords();
        assert!(
            c.iter().all(|p| p[0].is_finite() && p[1].is_finite()),
            "{}",
            ring.text()
        );
        let _ = ring.contains(0.0, 0.0);
        let _ = ring.bounds();
    }
}
