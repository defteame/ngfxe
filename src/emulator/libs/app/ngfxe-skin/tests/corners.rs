// SPDX-License-Identifier: MPL-2.0

//! Every built-in key's and cap's outline (and a cap's hole) clean at its points: none dented, where the outline turns
//! back against its way round by more than [`DENT_DEG`] at a point, as a step at a key's corner or a notch beside its
//! rounding does. A point's turn is the angle from the way the outline arrives at it to the way it leaves, each read
//! from the handle on that side, else from the neighbour's handle tip or the neighbour; a rounded corner is tangent to
//! both its sides and is no dent, however it turns, nor is a curve's own bending between its points. Each outline also
//! goes round once. The packages drawn before this was held ([`EARLIER`]) keep the dents they had, each at what it
//! measured ([`CEILINGS`]).

use ngfxe_skin::ring::{Ring, Xy, px2};
use ngfxe_skin::v5::View;

mod support;

/// The most an outline may turn back at a point, degrees: a dent past it is seen at a key's size, a key's edge being
/// straight or bowed out.
const DENT_DEG: f64 = 5.0;

/// The packages drawn before their outlines' dents were held: those past [`DENT_DEG`] are held at what they measured
/// ([`CEILINGS`]).
const EARLIER: [&str; 5] = ["nhl-4jx", "npl-5", "rh-20", "rh-37", "rm-37"];

/// The [`EARLIER`] packages' outlines dented past [`DENT_DEG`], each held a little above its deepest dent as measured
/// (within a tenth), degrees: `(view, outline, ceiling)`. A row may only be lowered or taken off, and one within the bound
/// again fails until it is.
const CEILINGS: [(&str, &str, f64); 8] = [
    ("nhl-4jx/green/front", "key 1", 8.7),
    ("nhl-4jx/green/front", "key 3", 9.8),
    ("nhl-4jx/green/front", "key 4", 9.1),
    ("nhl-4jx/green/front", "key 6", 9.0),
    ("npl-5/blue/front", "key lsk", 20.4),
    ("npl-5/blue/front", "key rsk", 20.1),
    ("npl-5/red/front", "key lsk", 20.2),
    ("npl-5/red/front", "key rsk", 20.0),
];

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
    let mut rows = Vec::new();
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
                    let row = CEILINGS.iter().position(|(w, o, _)| *w == view && *o == what);
                    match row {
                        Some(r) => {
                            rows.push(r);
                            if dent <= DENT_DEG {
                                off.push(format!(
                                    "{view} {what}: {words}, within {DENT_DEG}° now: take its ceiling off"
                                ));
                            } else if dent > CEILINGS[r].2 {
                                off.push(format!("{view} {what}: {words}, its ceiling {:.1}°", CEILINGS[r].2));
                            }
                        }
                        None if dent > DENT_DEG => off.push(format!("{view} {what}: {words}, at most {DENT_DEG}°")),
                        None => {}
                    }
                }
            }
        }
    }
    for (r, (view, what, _)) in CEILINGS.iter().enumerate() {
        if !EARLIER.iter().any(|p| view.starts_with(&format!("{p}/"))) {
            off.push(format!("{view} {what}: a ceiling for a package held without one"));
        } else if !rows.contains(&r) {
            off.push(format!(
                "{view} {what}: a ceiling for no outline of the built-in packages"
            ));
        }
    }
    assert!(off.is_empty(), "outlines dented at a point:\n{}", off.join("\n"));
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
