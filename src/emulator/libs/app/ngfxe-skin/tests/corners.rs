// SPDX-License-Identifier: MPL-2.0

//! Every built-in key's and cap's outline (and a cap's hole) clean at its points: none dented, where the outline turns
//! back against its way round by more than [`DENT_DEG`] at a point, as a step at a key's corner or a notch beside its
//! rounding does. A point's turn is the angle from the way the outline arrives at it to the way it leaves, each read
//! from the handle on that side, else from the neighbour's handle tip or the neighbour; a rounded corner is tangent to
//! both its sides and is no dent, however it turns, nor is a curve's own bending between its points. Each outline also
//! goes round once. The 5140 keeps its four soft-key limits ([`soft_key_limit`]).

use ngfxe_skin::ring::{Ring, Xy, px2};
use ngfxe_skin::v5::View;

mod support;

/// The most an outline may turn back at a point, degrees: a dent past it is seen at a key's size, a key's edge being
/// straight or bowed out.
const DENT_DEG: f64 = 5.0;

/// The turns on the four soft keys of the 5140, as drawn on the two press photographs.
fn soft_key_limit(view: &str, what: &str) -> f64 {
    match (view, what) {
        ("npl-5/blue/front", "key lsk") => 20.4,
        ("npl-5/blue/front", "key rsk") => 20.1,
        ("npl-5/red/front", "key lsk") => 20.2,
        ("npl-5/red/front", "key rsk") => 20.0,
        _ => DENT_DEG,
    }
}

/// A view's outlines held: its keys', its caps' and its caps' holes', each with its words (`key 0`, `cap up+down`,
/// `hole of cap up+right+down+left`).
fn outlines(v: &View) -> Vec<(String, &Ring)> {
    let mut out: Vec<(String, &Ring)> = v.keys.iter().map(|k| (format!("key {}", k.key), &k.outline)).collect();
    for c in &v.caps {
        out.push((format!("cap {}", c.keys.join("+")), &c.outline));
        if let Some(h) = &c.hole {
            out.push((format!("hole of cap {}", c.keys.join("+")), h));
        }
    }
    out
}

/// How a ring turns: its points' turns, degrees, positive the way it goes round (no turn at a rounded corner), each
/// with its point's number from 1 and position; and its chord ring's whole turn, degrees (±360 where it goes round
/// once).
fn turns(ring: &Ring) -> (Vec<(usize, f64, [f64; 2])>, f64) {
    let c = ring.chords();
    let m = c.len();
    let turn = |u: [f64; 2], v: [f64; 2]| libm::atan2(u[0] * v[1] - u[1] * v[0], u[0] * v[0] + u[1] * v[1]);
    let sub = |a: [f64; 2], b: [f64; 2]| [a[0] - b[0], a[1] - b[1]];
    let whole: f64 = (0..m)
        .map(|i| {
            let (a, b, d) = (c[(i + m - 1) % m], c[i], c[(i + 1) % m]);
            turn(sub(b, a), sub(d, b))
        })
        .sum();
    let way = whole.signum();
    let p = ring.points();
    let n = p.len();
    let at = |i: usize| px2(p[i].at());
    let tip = |i: usize, h: Xy| {
        let (q, d) = (at(i), px2(h));
        [q[0] + d[0], q[1] + d[1]]
    };
    let mut out = Vec::new();
    for i in (0..n).filter(|&i| n >= 3 && p[i].r() == 0) {
        let (before, after) = ((i + n - 1) % n, (i + 1) % n);
        let arrives = if p[i].has_in() {
            sub(at(i), tip(i, p[i].handle_in()))
        } else if p[before].has_out() {
            sub(at(i), tip(before, p[before].handle_out()))
        } else {
            sub(at(i), at(before))
        };
        let leaves = if p[i].has_out() {
            sub(tip(i, p[i].handle_out()), at(i))
        } else if p[after].has_in() {
            sub(tip(after, p[after].handle_in()), at(i))
        } else {
            sub(at(after), at(i))
        };
        out.push((i + 1, (way * turn(arrives, leaves)).to_degrees(), at(i)));
    }
    (out, whole.to_degrees())
}

/// The deepest dent of a ring (the most it turns back at a point, degrees, 0 for none), with its point's number and
/// position.
fn deepest(ring: &Ring) -> (f64, usize, [f64; 2]) {
    turns(ring)
        .0
        .into_iter()
        .map(|(i, t, at)| (-t, i, at))
        .fold((0.0, 0, [0.0, 0.0]), |a, b| if b.0 > a.0 { b } else { a })
}

#[test]
fn every_built_in_outline_turns_cleanly_at_its_points() {
    let mut off = Vec::new();
    for f in support::built_in() {
        for look in &f.package.looks {
            for v in look.views() {
                let view = format!("{}/{}/{}", f.package.id, look.id, v.name());
                for (what, ring) in outlines(v) {
                    let (_, whole) = turns(ring);
                    if (whole.abs() - 360.0).abs() > 1.0 {
                        off.push(format!("{view} {what}: turns {whole:.1}° in all, not once round"));
                    }
                    let (dent, i, at) = deepest(ring);
                    let words = format!("dented {dent:.1}° at its point {i} ([{:.1}, {:.1}])", at[0], at[1]);
                    let limit = soft_key_limit(&view, &what);
                    if dent > limit {
                        off.push(format!("{view} {what}: {words}, at most {limit}°"));
                    } else if limit > DENT_DEG && dent <= DENT_DEG {
                        off.push(format!("{view} {what}: remove its soft-key limit"));
                    }
                }
            }
        }
    }
    assert!(off.is_empty(), "outlines dented at a point:\n{}", off.join("\n"));
}

/// A corner can project below the keymat even when both joins are tangent. The lower edge on
/// each front of the 6220 rises to the sides of zero [C], as seen on the two press photographs.
#[test]
fn the_star_and_hash_buttons_round_off_above_the_foot_of_zero() {
    let f = support::built_in()
        .into_iter()
        .find(|f| f.package.id == "rh-20")
        .expect("6220");
    for look in &f.package.looks {
        let v = look
            .views()
            .iter()
            .find(|v| v.side == ngfxe_skin::v5::Side::Front)
            .expect("front");
        let foot = |name: &str| {
            v.keys
                .iter()
                .find(|k| k.key == name)
                .expect("key")
                .outline
                .chords()
                .iter()
                .map(|p| p[1])
                .fold(f64::NEG_INFINITY, f64::max)
        };
        for name in ["*", "#"] {
            assert!(foot(name) < foot("0"), "{} {name} extends below zero", look.id);
        }
    }
}

#[test]
fn a_step_or_a_notch_is_a_dent_and_a_rounding_or_a_bow_is_not() {
    let ring = |text: &str| Ring::read(&serde_json::from_str(text).expect("JSON")).expect("a ring");
    // a key whose right side steps out near its foot (the turn back where it steps) and one with a notch beside its
    // rounded corner
    let step = ring("[[0, 0], [60, 0], [56, 80], [66, 100, 8], [0, 100]]");
    let (dent, i, _) = deepest(&step);
    assert!(i == 3 && (dent - 29.4).abs() < 0.1, "{dent} at {i}");
    let notch = ring(r#"[[0, 0], [60, 0], [60, 100, 6], {"at": [48, 97], "out": [-8, -0.3]}, [0, 95]]"#);
    let (dent, i, _) = deepest(&notch);
    assert!(i == 4 && dent > DENT_DEG, "{dent} at {i}");
    // a box with rounded corners, one whose sides bow out, and a smooth curve: none
    for clean in [
        ring("[[0, 0, 6], [60, 0, 6], [60, 100, 6], [0, 100, 6]]"),
        ring("[[0, 0], [30, -4, 200], [60, 0], [64, 50, 500], [60, 100], [0, 100]]"),
        ring(
            r#"[{"at": [0, 50], "in": [0, 20], "out": [0, -20], "smooth": true}, {"at": [50, 0], "in": [-20, 0], "out": [20, 0], "smooth": true}, {"at": [100, 50], "in": [0, -20], "out": [0, 20], "smooth": true}, {"at": [50, 100], "in": [20, 0], "out": [-20, 0], "smooth": true}]"#,
        ),
    ] {
        assert!(deepest(&clean).0 <= 1e-9, "{}", clean.text());
        assert!((turns(&clean).1.abs() - 360.0).abs() < 1e-6);
    }
    // a key going round the other way turns back as much where it steps
    let mut back = step.clone();
    back.points.reverse();
    assert!((deepest(&back).0 - 29.4).abs() < 0.1);
}
