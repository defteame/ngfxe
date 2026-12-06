// SPDX-License-Identifier: MPL-2.0

//! `gen ts`'s ring cases: `src/emulator/libs/app/ngfxe-core/src/generated/ring-cases.json`, to which the editor's port
//! of an outline's drawing (`src/emulator/apps/ngfxe-app-ui/src/model/skin/ring.ts`) is held by its contract test
//! (`ring.test.ts` beside it). `the_ring_cases_are_current` runs with the crate's tests; `write_the_ring_cases`,
//! ignored, writes the file; `cargo xtask gen ts [--check]` runs the pair with the others.
//!
//! The cases. Numbers, each with the hundredths `ngfxe_skin::ring` rounds it to as it reads it. Then rings, each as
//! a manifest may write it (either spelling, numbers finer than hundredths among them) with what the crate makes of
//! it: its canonical points (`Ring::to_value`), its pieces with their control points (`Ring::pieces`), its SVG path
//! data (`Ring::d`), its chord ring (`Ring::chords`), and points with whether each lies inside (`Ring::contains`): two
//! near each of some of its chords, half a pixel either side, its extent's middle and points of its extent drawn at
//! random. The rings: the format's own examples; spellings and corners the drawing treats apart (a rounded corner
//! beside a curve or on a straight run, drawn as a corner; roundings that do not fit, drawn as they reach; a circle and
//! a stadium, their straight pieces left out; tiny handles; numbers at the limit; rings of fewer than 3 points, drawn
//! anyway); and rings drawn at random from a fixed seed, mixing the three kinds of point. Valid or not: the port draws
//! every ring as the crate does. Every number is the crate's arithmetic (+ − × ÷ and √ alone, so the same on every
//! host), kept to a billionth of a pixel (within the contract's 10⁻⁹ px, and never a long run of digits), or written
//! here: no picture, no firmware.

use ngfxe_skin::ring::{Piece, Point, Ring};
use ngfxe_testkit::generated::Generator;
use ngfxe_testkit::rng::Rng;
use serde_json::{Value, json};

/// Where the cases go, from the repository's root.
const RING_CASES: &str = "src/emulator/libs/app/ngfxe-core/src/generated/ring-cases.json";

/// The rings written by hand: a name, the ring as a manifest may write it.
const NAMED: &[(&str, &str)] = &[
    ("a polygon", "[[376, 32], [446, 40], [452, 54], [444, 65], [372, 54]]"),
    (
        "a tilted rounded key",
        "[[227.05, 490.25, 4.09], [230.59, 557.64, 3.91], [160.86, 547.84, 4.32], [156.49, 480.07, 3.75]]",
    ),
    (
        "a circle, a square rounded at half its side",
        "[[421, 552, 10], [441, 552, 10], [441, 572, 10], [421, 572, 10]]",
    ),
    ("a stadium", "[[0, 0, 10], [60, 0, 10], [60, 20, 10], [0, 20, 10]]"),
    (
        "an arched key with two rounded corners",
        "[{\"at\": [100, 40], \"out\": [26.67, -8]}, {\"at\": [180, 40], \"in\": [-26.67, -8]}, [180, 80, 6], [100, 80, 6]]",
    ),
    (
        "a cap's run and a crease",
        "[{\"at\": [243.43, 499.87], \"out\": [1.69, -1.56]}, \
         {\"at\": [249.43, 496.05], \"in\": [-2.31, 0.99], \"out\": [5.12, -2.2], \"smooth\": true}, \
         {\"at\": [268.61, 492.78], \"in\": [-7.44, 0.28], \"out\": [7.43, -0.28], \"smooth\": true}, \
         {\"at\": [292.75, 492.91], \"in\": [-8.47, -0.16], \"out\": [8.47, 0.16], \"smooth\": true}, \
         {\"at\": [318.38, 493.14], \"in\": [-8.46, 0.01], \"out\": [8.46, -0.01], \"smooth\": true}, \
         {\"at\": [342.47, 493.45], \"in\": [-7.4, -0.41], \"out\": [7.41, 0.41], \"smooth\": true}, \
         {\"at\": [361.54, 497.05], \"in\": [-5.08, -2.28], \"out\": [2.28, 1.02], \"smooth\": true}, \
         {\"at\": [367.46, 500.96], \"in\": [-1.66, -1.58]}, [305.23, 560.68]]",
    ),
    (
        "the other spellings: handles of [0, 0], smooth with no handle, numbers finer than hundredths",
        "[{\"at\": [0, 0], \"in\": [0, 0], \"out\": [0, 0], \"smooth\": true}, [10.004, 0.005], [10, 10, 0.004], \
         {\"at\": [0, 10.015], \"smooth\": false, \"out\": [0.001, 0]}, {\"at\": [-0.005, 5], \"in\": [0, 0.006]}]",
    ),
    (
        "negative numbers and handles off the picture",
        "[{\"at\": [-5.5, -2.25], \"out\": [30, -40]}, {\"at\": [60, 0], \"in\": [-10, 50]}, [40, 30, 5]]",
    ),
    ("sharp roundings", "[[0, 0, 3], [100, 10, 3], [0, 20, 3]]"),
    (
        "a rounded corner beside a curve, drawn as a corner",
        "[{\"at\": [0, 0], \"out\": [5, 0]}, [10, 0, 2], [10, 10]]",
    ),
    (
        "a rounded corner on a straight run, drawn as a corner",
        "[[0, 0], [10, 0, 2], [20, 0], [10, 10]]",
    ),
    (
        "a rounded corner folding straight back, drawn as a corner",
        "[[0, 0], [10, 0, 2], [5, 0], [5, 5]]",
    ),
    (
        "roundings that do not fit, drawn as they reach",
        "[[0, 0, 10], [15, 0, 10], [15, 30], [0, 30]]",
    ),
    (
        "roundings that just fit",
        "[[0, 0, 7.5], [15, 0, 7.5], [15, 30], [0, 30]]",
    ),
    ("a tiny ring", "[[0, 0], [0.01, 0], [0, 0.01]]"),
    (
        "tiny handles",
        "[{\"at\": [0, 0], \"out\": [0.01, 0.02]}, {\"at\": [10, 0], \"in\": [-0.01, 0.01]}, [5, 8]]",
    ),
    (
        "numbers at the limit",
        "[[65535.99, 65535.99], [65000, 65535.99, 100], [65000, 65000], {\"at\": [65535.99, 65000], \"in\": [-65535.99, 65535.99]}]",
    ),
    ("a point repeated", "[[0, 0], [0, 0], [10, 10], [0, 10, 2]]"),
    (
        "a curve round a whole circle's quarter, its handles long",
        "[{\"at\": [0, 0], \"out\": [55.23, 0]}, {\"at\": [100, 100], \"in\": [0, -55.23]}, [0, 100]]",
    ),
];

/// The numbers whose hundredths are cases.
const NUMBERS: &[f64] = &[
    0.0, 0.004, 0.005, 0.015, 0.125, -0.125, 2.255, -2.255, 10.001, 436.285, 436.29, 65_535.99, -65_535.99, 1e-9,
    0.994_999, -0.004,
];

/// How many rings are drawn at random.
const RANDOM: usize = 28;

/// The seed they are drawn from (fixed: the file is the same on every run).
const SEED: u64 = 0x5_2196_5EED;

/// A number the crate's arithmetic makes, kept to a billionth of a pixel: within the contract's 10⁻⁹ px of the crate's
/// own, and never a long run of digits.
fn fine(x: f64) -> f64 {
    (x * 1e9).round() / 1e9 + 0.0
}

fn fine2(p: [f64; 2]) -> [f64; 2] {
    [fine(p[0]), fine(p[1])]
}

fn piece(p: &Piece) -> Value {
    match p {
        Piece::Line { side, a, b } => json!({ "kind": "line", "side": side, "a": fine2(*a), "b": fine2(*b) }),
        Piece::Cubic { side, p } => json!({ "kind": "cubic", "side": side, "p": p.map(fine2) }),
        Piece::Corner { point, p } => json!({ "kind": "corner", "point": point, "p": p.map(fine2) }),
    }
}

/// Points near the ring and whether each is inside: two half a pixel either side of each of some of its chords (at the
/// chord's middle, along its normal), its extent's middle, and points of its extent (2 px round it) at random.
fn taps(ring: &Ring, rng: &mut Rng) -> Vec<Value> {
    let c = ring.chords();
    let mut pts: Vec<[f64; 2]> = Vec::new();
    let n = c.len();
    if n >= 2 {
        let step = (n / 12).max(1);
        for i in (0..n).step_by(step) {
            let (a, b) = (c[i], c[(i + 1) % n]);
            let d = [b[0] - a[0], b[1] - a[1]];
            let l = (d[0] * d[0] + d[1] * d[1]).sqrt();
            if l < 1e-3 {
                continue;
            }
            let m = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
            let nn = [-d[1] / l * 0.5, d[0] / l * 0.5];
            pts.push([m[0] + nn[0], m[1] + nn[1]]);
            pts.push([m[0] - nn[0], m[1] - nn[1]]);
        }
    }
    if let Some([x0, y0, x1, y1]) = ring.bounds() {
        pts.push([(x0 + x1) / 2.0, (y0 + y1) / 2.0]);
        for _ in 0..6 {
            let fx = rng.below(10_001) as f64 / 10_000.0;
            let fy = rng.below(10_001) as f64 / 10_000.0;
            pts.push([x0 - 2.0 + (x1 - x0 + 4.0) * fx, y0 - 2.0 + (y1 - y0 + 4.0) * fy]);
        }
    }
    pts.iter()
        .map(|p| {
            let p = fine2(*p);
            json!([p[0], p[1], ring.contains(p[0], p[1])])
        })
        .collect()
}

/// One case: the ring as written and what the crate makes of it.
fn case(name: &str, written: &Value, ring: &Ring, rng: &mut Rng) -> String {
    let v = json!({
        "name": name,
        "ring": written,
        "canonical": ring.to_value(),
        "pieces": ring.pieces().iter().map(piece).collect::<Vec<_>>(),
        "d": ring.d(),
        "chords": ring.chords().into_iter().map(fine2).collect::<Vec<_>>(),
        "taps": taps(ring, rng),
    });
    serde_json::to_string(&v).unwrap_or_default()
}

/// A number written to `places` decimals (the nearest double to that decimal: its shortest form is it).
fn to_places(x: f64, places: u32) -> Value {
    let k = f64::from(10_u32.pow(places));
    json!((x * k).round() / k)
}

/// Whether `a` comes before `b` round the circle from the x axis (y down), exactly: by half-plane, then by turn.
fn angle_order(a: [i64; 2], b: [i64; 2]) -> std::cmp::Ordering {
    let half = |p: [i64; 2]| p[1] < 0 || (p[1] == 0 && p[0] < 0);
    half(a).cmp(&half(b)).then_with(|| 0.cmp(&(a[0] * b[1] - a[1] * b[0])))
}

/// A ring drawn at random: 3 to 16 points round a centre (its directions sorted round it, exactly; each its own
/// distance), each a corner, a rounded corner or a curve point whose handles lie along its neighbours' chord (one of
/// them, both, or one written `[0, 0]`), its numbers to hundredths or now and then to thousandths.
fn random_ring(rng: &mut Rng) -> Value {
    let n = 3 + rng.below(14) as usize;
    let centre = [
        rng.below(160_000) as f64 / 100.0 - 200.0,
        rng.below(160_000) as f64 / 100.0 - 200.0,
    ];
    let size = 5.0 + rng.below(12_000) as f64 / 100.0;
    let mut dirs: Vec<[i64; 2]> = (0..n)
        .map(|_| {
            loop {
                let d = [rng.below(2001) as i64 - 1000, rng.below(2001) as i64 - 1000];
                if d != [0, 0] {
                    break d;
                }
            }
        })
        .collect();
    dirs.sort_by(|a, b| angle_order(*a, *b));
    let pts: Vec<[f64; 2]> = dirs
        .iter()
        .map(|d| {
            let (dx, dy) = (d[0] as f64, d[1] as f64);
            let l = (dx * dx + dy * dy).sqrt();
            let r = size * (0.6 + rng.below(41) as f64 / 100.0);
            [centre[0] + dx * r / l, centre[1] + dy * r / l]
        })
        .collect();
    // a point's kind by its roll: under 40 a corner, under 65 a rounded corner, else a curve point; in most rings a
    // curve point has no handle toward a rounded neighbour (which would draw it as a corner)
    let rolls: Vec<u64> = (0..n).map(|_| rng.below(100)).collect();
    let rounded = |j: usize| (40..65).contains(&rolls[j]);
    let strict = !rng.chance(25);
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let p = pts[i];
        let places = if rng.chance(20) { 3 } else { 2 };
        let xy = |q: [f64; 2]| json!([to_places(q[0], places), to_places(q[1], places)]);
        let roll = rolls[i];
        if roll < 40 {
            out.push(xy(p));
        } else if roll < 65 {
            let r = 0.5 + rng.below((size * 10.0) as u64 + 1) as f64 / 100.0;
            out.push(json!([
                to_places(p[0], places),
                to_places(p[1], places),
                to_places(r, places)
            ]));
        } else {
            let (a, b) = (pts[(i + n - 1) % n], pts[(i + 1) % n]);
            let t = [b[0] - a[0], b[1] - a[1]];
            let (fi, fo) = (rng.below(31) as f64 / 100.0, rng.below(31) as f64 / 100.0);
            let mut o = serde_json::Map::new();
            o.insert("at".into(), xy(p));
            match rng.below(4) {
                0 => {
                    o.insert("in".into(), xy([-t[0] * fi, -t[1] * fi]));
                }
                1 => {
                    o.insert("out".into(), xy([t[0] * fo, t[1] * fo]));
                }
                2 => {
                    o.insert("in".into(), json!([0, 0]));
                    o.insert("out".into(), xy([t[0] * fo, t[1] * fo]));
                }
                _ => {
                    o.insert("in".into(), xy([-t[0] * fi, -t[1] * fi]));
                    o.insert("out".into(), xy([t[0] * fo, t[1] * fo]));
                }
            }
            if strict && rounded((i + n - 1) % n) {
                o.remove("in");
            }
            if strict && rounded((i + 1) % n) {
                o.remove("out");
            }
            if rng.chance(50) {
                o.insert("smooth".into(), json!(rng.chance(80)));
            }
            out.push(Value::Object(o));
        }
    }
    Value::Array(out)
}

/// The rings of fewer than 3 points, which a manifest may not hold (the reader refuses them) and the port draws anyway:
/// a name and the ring, built here.
fn short_rings() -> Vec<(&'static str, Ring)> {
    vec![
        ("no point", Ring::new(vec![])),
        ("one point", Ring::new(vec![Point::corner([300, 400])])),
        (
            "two points, one rounded",
            Ring::new(vec![Point::corner([100, 100]), Point::rounded([500, 500], 200)]),
        ),
        (
            "two curve points",
            Ring::new(vec![
                Point::curve([0, 0], [0, 0], [1000, -500], false),
                Point::curve([2000, 0], [-1000, 500], [0, 0], false),
            ]),
        ),
    ]
}

fn ring_cases() -> String {
    let mut rng = Rng::seeded(SEED);
    let mut lines: Vec<String> = Vec::new();
    for (name, text) in NAMED {
        let written: Value = serde_json::from_str(text).unwrap_or_else(|e| panic!("{name}: {e}"));
        let ring = Ring::read(&written).unwrap_or_else(|e| panic!("{name}: {e}"));
        lines.push(case(name, &written, &ring, &mut rng));
    }
    for (name, ring) in short_rings() {
        lines.push(case(name, &ring.to_value(), &ring, &mut rng));
    }
    for k in 0..RANDOM {
        let written = random_ring(&mut rng);
        let ring = Ring::read(&written).unwrap_or_else(|e| panic!("random ring {k}: {e}"));
        lines.push(case(&format!("random ring {k}"), &written, &ring, &mut rng));
    }
    let numbers: Vec<String> = NUMBERS
        .iter()
        .map(|x| serde_json::to_string(&json!([x, ngfxe_skin::ring::hundredths(*x)])).unwrap_or_default())
        .collect();
    let note = "@generated by cargo xtask gen ts from ngfxe-skin's tests/ring_cases.rs; do not edit. Numbers with \
                the hundredths ngfxe_skin::ring rounds each to as it reads it; then rings as a manifest may write \
                them, valid or not, each with what the crate makes of it (its canonical points, its pieces and their \
                control points, its SVG path data, its chord ring, points with whether each is inside). The editor's \
                port (ring.ts) must make the same: control points and chords within 1e-9 px, the same path \
                data, the same answers.";
    let mut s = String::from("{\n");
    s.push_str(&format!(
        "  \"note\": {},\n",
        serde_json::to_string(note).unwrap_or_default()
    ));
    s.push_str(&format!("  \"hundredths\": [{}],\n", numbers.join(", ")));
    s.push_str("  \"rings\": [\n");
    for (i, l) in lines.iter().enumerate() {
        s.push_str("    ");
        s.push_str(l);
        s.push_str(if i + 1 < lines.len() { ",\n" } else { "\n" });
    }
    s.push_str("  ]\n}\n");
    s
}

fn run(mut g: Generator) {
    g.keep(RING_CASES, &ring_cases(), "ngfxe_skin's ring makes");
    g.finish();
}

#[test]
fn the_ring_cases_are_current() {
    run(Generator::check("ts"));
}

#[test]
#[ignore = "writes src/emulator/libs/app/ngfxe-core/src/generated/ring-cases.json"]
fn write_the_ring_cases() {
    run(Generator::write("ts"));
}

/// The cases hold what they say: each kind of piece, rings the crate finds valid and not, rings read from other
/// spellings than their canonical text, points inside and outside, and a few hundred chords in all at the least.
#[test]
fn the_cases_cover_each_piece_each_answer_and_rings_not_valid() {
    let v: Value = serde_json::from_str(&ring_cases()).expect("the cases are JSON");
    let rings = v["rings"].as_array().expect("rings");
    assert_eq!(rings.len(), NAMED.len() + short_rings().len() + RANDOM);
    let kinds: Vec<&str> = rings
        .iter()
        .flat_map(|r| r["pieces"].as_array().into_iter().flatten())
        .filter_map(|p| p["kind"].as_str())
        .collect();
    for k in ["line", "cubic", "corner"] {
        assert!(kinds.contains(&k), "{k}");
    }
    let answers: Vec<bool> = rings
        .iter()
        .flat_map(|r| r["taps"].as_array().into_iter().flatten())
        .filter_map(|t| t[2].as_bool())
        .collect();
    assert!(answers.iter().filter(|a| **a).count() > 100);
    assert!(answers.iter().filter(|a| !**a).count() > 100);
    let (mut valid, mut not) = (0, 0);
    let mut respelled = 0;
    for r in rings {
        if let Ok(ring) = Ring::read(&r["ring"]) {
            if ring.fault().is_some() {
                not += 1;
            } else {
                valid += 1;
            }
            if r["ring"] != r["canonical"] {
                respelled += 1;
            }
        }
    }
    assert!(valid >= 20 && not >= 5, "{valid} valid, {not} not");
    assert!(respelled >= 10, "{respelled}");
    let chords: usize = rings.iter().filter_map(|r| r["chords"].as_array()).map(Vec::len).sum();
    assert!(chords > 500, "{chords}");
}
