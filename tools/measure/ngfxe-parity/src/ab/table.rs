// SPDX-License-Identifier: MPL-2.0

//! The A/B's report: a table by leg and build; every unit that differs outside the named moves, with each differing
//! file's first difference in step order; what each named move covered, and the `expect`s nothing matched; and the
//! line to read: `parity ab: SAME …`, `parity ab: SAME but for the named moves …` or `parity ab: DIFFERENT …`.

use std::fmt::Write as _;

use ngfxe_scenarios::commas;

use crate::ab::{Leg, Report, UnitReport, Verdict};

fn mib(bytes: u64) -> String {
    format!("{:.1}", bytes as f64 / 1_048_576.0)
}

fn short(s: &str, n: usize) -> String {
    if s.chars().count() > n {
        format!("{}…", s.chars().take(n).collect::<String>())
    } else {
        s.to_owned()
    }
}

/// One row: a leg on a build, its units summed.
struct Row<'a> {
    leg: Leg,
    build: &'a str,
    units: Vec<&'a UnitReport>,
}

impl Row<'_> {
    fn verdict(&self) -> &'static str {
        if self.units.iter().any(|u| matches!(u.verdict, Verdict::Error(_))) {
            "ERROR"
        } else if self.units.iter().any(|u| u.verdict == Verdict::Differ) {
            "DIFFERENT"
        } else if self.units.iter().any(|u| u.verdict == Verdict::Moved) {
            "MOVED"
        } else {
            "SAME"
        }
    }

    /// The first difference outside the moves (else the first moved one).
    fn first(&self) -> String {
        for want_unexpected in [true, false] {
            for u in &self.units {
                if let Verdict::Error(e) = &u.verdict {
                    return format!("{}: {e}", u.name);
                }
                if let Some(d) = u.diffs.iter().find(|d| d.moved_by.is_empty() == want_unexpected) {
                    return format!(
                        "{}{} {}: {}",
                        if want_unexpected { "" } else { "(moved) " },
                        u.name,
                        d.path.display(),
                        d.what
                    );
                }
            }
        }
        String::new()
    }
}

fn rows(r: &Report) -> Vec<Row<'_>> {
    let mut out: Vec<Row<'_>> = Vec::new();
    for leg in Leg::ALL {
        for b in &r.builds {
            let units: Vec<&UnitReport> = r.units.iter().filter(|u| u.leg == leg && u.build == *b).collect();
            if !units.is_empty() {
                out.push(Row { leg, build: b, units });
            }
        }
    }
    out
}

/// The units that count: every unit but a build's empty starts.
fn counted(r: &Report) -> impl Iterator<Item = &UnitReport> {
    r.units.iter().filter(|u| u.name != "starts" || u.files > 0)
}

/// The report as text.
#[must_use]
pub fn text(r: &Report) -> String {
    let mut t = String::new();
    let _ = writeln!(t, "A = {}\nB = {}\n", r.a, r.b);
    for leg in &r.legs {
        let _ = writeln!(t, "  {:<9} {}", leg.name(), leg.what());
    }
    let _ = writeln!(
        t,
        "\n| leg | build | units | runs | files | MiB | verdict | first difference |\n|---|---|---:|---:|---:|---:|---|---|"
    );
    for row in rows(r) {
        let _ = writeln!(
            t,
            "| {} | {} | {} | {} | {} | {} | {} | {} |",
            row.leg.name(),
            row.build,
            row.units.iter().filter(|u| u.name != "starts" || u.files > 0).count(),
            row.units.iter().map(|u| u.runs).sum::<usize>(),
            commas(row.units.iter().map(|u| u.files as u64).sum()),
            mib(row.units.iter().map(|u| u.bytes).sum()),
            row.verdict(),
            short(&row.first(), 160)
        );
    }
    let mut bad: Vec<&UnitReport> = r
        .units
        .iter()
        .filter(|u| matches!(u.verdict, Verdict::Differ | Verdict::Error(_)))
        .collect();
    bad.sort_by(|x, y| (x.leg, &x.build, &x.name).cmp(&(y.leg, &y.build, &y.name)));
    for u in &bad {
        let _ = writeln!(
            t,
            "\n{} {} {} ({}):",
            u.leg.name(),
            u.build,
            u.name,
            crate::ab::moves::slash(&u.rel)
        );
        if let Verdict::Error(e) = &u.verdict {
            let _ = writeln!(t, "  ERROR {e}");
        }
        for d in u.diffs.iter().take(12) {
            let _ = writeln!(
                t,
                "  {}{}: {}",
                if d.moved_by.is_empty() { "" } else { "(moved) " },
                d.path.display(),
                d.what
            );
        }
        if u.diffs.len() > 12 {
            let _ = writeln!(t, "  … {} more file(s)", u.diffs.len() - 12);
        }
        for n in &u.notes {
            let _ = writeln!(t, "  note: {n}");
        }
    }
    // what each named move covered
    if !r.moves.is_empty() {
        let _ = writeln!(t, "\nthe named moves:");
        for (i, (m, n)) in r.moves.iter().zip(&r.moved).enumerate() {
            let _ = writeln!(
                t,
                "  {:<60} {} file(s){}",
                m.spelling,
                n,
                if m.must && *n == 0 {
                    "  -- EXPECTED TO MOVE, DID NOT"
                } else {
                    ""
                }
            );
            let mut shown = 0usize;
            for u in &r.units {
                for d in u.diffs.iter().filter(|d| d.moved_by.contains(&i)) {
                    if shown < 8 {
                        let _ = writeln!(
                            t,
                            "      {}: {}",
                            crate::ab::moves::slash(&u.rel.join(&d.path)),
                            short(&d.what, 140)
                        );
                    }
                    shown += 1;
                }
            }
            if shown > 8 {
                let _ = writeln!(t, "      … {} more", shown - 8);
            }
        }
    }
    for u in r
        .units
        .iter()
        .filter(|u| u.attempts > 1 && u.verdict != Verdict::Differ)
    {
        let _ = writeln!(
            t,
            "\n{} {} {}: {} on attempt {} (it takes the host's clock){}",
            u.leg.name(),
            u.build,
            u.name,
            if u.verdict == Verdict::Same { "SAME" } else { "MOVED" },
            u.attempts,
            u.notes.first().map_or_else(String::new, |n| format!("; {n}"))
        );
    }
    let units = counted(r).count();
    let runs: usize = r.units.iter().map(|u| u.runs).sum();
    let files: u64 = r.units.iter().map(|u| u.files as u64).sum();
    let bytes: u64 = r.units.iter().map(|u| u.bytes).sum();
    // each moved file once, however many moves cover it together
    let moved_files = r
        .units
        .iter()
        .flat_map(|u| &u.diffs)
        .filter(|d| !d.moved_by.is_empty())
        .count();
    let moved_units = r.units.iter().filter(|u| u.verdict == Verdict::Moved).count();
    let unmoved = r.unmoved();
    let head = if r.passed() && r.equal() {
        String::from("SAME")
    } else if r.passed() {
        format!(
            "SAME but for the named moves -- {moved_files} file(s) in {moved_units} unit(s) moved as named, nothing \
             else"
        )
    } else {
        let mut h = format!(
            "DIFFERENT -- {} of {units} unit(s) differ outside the named moves or failed",
            bad.len()
        );
        if !unmoved.is_empty() {
            let _ = write!(
                h,
                "; {} expectation(s) did not move: {}",
                unmoved.len(),
                unmoved
                    .iter()
                    .map(|m| m.spelling.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        h
    };
    let _ = writeln!(
        t,
        "\nparity ab: {head}; {} build(s), {} leg(s): {units} unit(s), {} run(s), {} file(s), {:.2} GB compared; A {:.0} \
         s, B {:.0} s, compared in {:.0} s{}",
        r.builds.len(),
        r.legs.len(),
        commas(runs as u64),
        commas(files),
        bytes as f64 / 1e9,
        r.seconds[0],
        r.seconds[1],
        r.seconds[2],
        if r.seconds[3] > 0.0 {
            format!(", bisected in {:.0} s", r.seconds[3])
        } else {
            String::new()
        }
    );
    t
}

/// The report as JSON.
#[must_use]
pub fn json(r: &Report) -> serde_json::Value {
    let units: Vec<serde_json::Value> = r
        .units
        .iter()
        .map(|u| {
            serde_json::json!({
                "leg": u.leg.name(),
                "build": u.build,
                "name": u.name,
                "dir": crate::ab::moves::slash(&u.rel),
                "runs": u.runs,
                "files": u.files,
                "bytes": u.bytes,
                "verdict": match &u.verdict {
                    Verdict::Same => String::from("same"),
                    Verdict::Moved => String::from("moved"),
                    Verdict::Differ => String::from("different"),
                    Verdict::Error(e) => format!("error: {e}"),
                },
                "attempts": u.attempts,
                "diffs": u.diffs.iter().map(|d| serde_json::json!({
                    "file": d.path.display().to_string(),
                    "what": d.what,
                    "moved_by": d.moved_by.iter().filter_map(|&i| r.moves.get(i)).map(|m| m.spelling.clone()).collect::<Vec<_>>(),
                })).collect::<Vec<_>>(),
                "notes": u.notes,
            })
        })
        .collect();
    serde_json::json!({
        "a": r.a,
        "b": r.b,
        "equal": r.equal(),
        "passed": r.passed(),
        "builds": r.builds,
        "legs": r.legs.iter().map(|l| l.name()).collect::<Vec<_>>(),
        "seconds": { "a": r.seconds[0], "b": r.seconds[1], "compare": r.seconds[2], "bisect": r.seconds[3] },
        "moves": r.moves.iter().zip(&r.moved).map(|(m, n)| serde_json::json!({
            "move": m.spelling, "must": m.must, "files": n,
        })).collect::<Vec<_>>(),
        "units": units,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ab::{FileDiff, Move};
    use std::path::PathBuf;

    fn unit(leg: Leg, build: &str, verdict: Verdict, diffs: &[(&str, &str, Option<usize>)]) -> UnitReport {
        UnitReport {
            leg,
            build: build.to_owned(),
            name: leg.name().to_owned(),
            rel: PathBuf::from(leg.name()).join(build),
            runs: 1,
            files: 3,
            bytes: 3 << 20,
            verdict,
            diffs: diffs
                .iter()
                .map(|(p, w, m)| FileDiff {
                    path: PathBuf::from(p),
                    what: (*w).to_owned(),
                    moved_by: m.iter().copied().collect(),
                })
                .collect(),
            attempts: 1,
            notes: Vec::new(),
        }
    }

    fn report(units: Vec<UnitReport>, moves: Vec<Move>, moved: Vec<usize>) -> Report {
        Report {
            a: String::from("base 0123abc"),
            b: String::from("head 0000000"),
            builds: vec![String::from("b1"), String::from("b2")],
            legs: vec![Leg::Boot, Leg::Dsp],
            units,
            seconds: [10.0, 11.0, 1.0, 0.0],
            moves,
            moved,
        }
    }

    #[test]
    fn the_line_to_read_says_same_moved_or_different() {
        let same = || unit(Leg::Boot, "b1", Verdict::Same, &[]);
        let r = report(vec![same(), unit(Leg::Dsp, "b1", Verdict::Same, &[])], vec![], vec![]);
        let t = text(&r);
        assert!(
            t.contains("\nparity ab: SAME; 2 build(s), 2 leg(s): 2 unit(s), 2 run(s), 6 file(s)"),
            "{t}"
        );
        assert!(t.contains("| boot | b1 | 1 | 1 | 3 | 3.0 | SAME |  |"), "{t}");

        // a difference nothing names: DIFFERENT, the file and its first difference
        let snap = "upp.ctsi+6 (byte 99 of the file): A 0xFF, B 0xFE";
        let r = report(
            vec![
                same(),
                unit(Leg::Boot, "b2", Verdict::Differ, &[("s-25000000.snap", snap, None)]),
            ],
            vec![],
            vec![],
        );
        let t = text(&r);
        assert!(
            t.contains("parity ab: DIFFERENT -- 1 of 2 unit(s) differ outside the named moves"),
            "{t}"
        );
        assert!(
            t.contains("| boot | b2 | 1 | 1 | 3 | 3.0 | DIFFERENT | boot s-25000000.snap: upp.ctsi+6"),
            "{t}"
        );
        assert!(!r.passed());

        // the same difference named by an expected move: MOVED, and the move lists it
        let m = Move::parse(true, "boot/*/s-*.snap#upp.ctsi").unwrap();
        let r = report(
            vec![
                same(),
                unit(Leg::Boot, "b2", Verdict::Moved, &[("s-25000000.snap", snap, Some(0))]),
            ],
            vec![m.clone()],
            vec![1],
        );
        let t = text(&r);
        assert!(r.passed() && !r.equal());
        assert!(
            t.contains("parity ab: SAME but for the named moves -- 1 file(s) in 1 unit(s) moved as named"),
            "{t}"
        );
        assert!(t.contains("expect boot/*/s-*.snap#upp.ctsi"), "{t}");
        assert!(t.contains("      boot/b2/s-25000000.snap: upp.ctsi+6"), "{t}");

        // one file two moves cover together: each move lists it, the line counts it once
        let both = Move::parse(true, "boot/*/*.snap#upp.uem").unwrap();
        let mut u = unit(Leg::Boot, "b2", Verdict::Moved, &[("s-25000000.snap", snap, Some(0))]);
        u.diffs[0].moved_by = vec![0, 1];
        let r = report(vec![same(), u], vec![m.clone(), both], vec![1, 1]);
        let t = text(&r);
        assert!(
            t.contains("parity ab: SAME but for the named moves -- 1 file(s) in 1 unit(s) moved as named"),
            "{t}"
        );
        assert_eq!(t.matches("      boot/b2/s-25000000.snap: upp.ctsi+6").count(), 2, "{t}");
        assert_eq!(
            json(&r)["units"][1]["diffs"][0]["moved_by"],
            serde_json::json!(["expect boot/*/s-*.snap#upp.ctsi", "expect boot/*/*.snap#upp.uem"])
        );

        // an expected move that nothing matched: DIFFERENT, named
        let r = report(vec![same()], vec![m], vec![0]);
        let t = text(&r);
        assert!(!r.passed());
        assert!(t.contains("EXPECTED TO MOVE, DID NOT"), "{t}");
        assert!(
            t.contains("1 expectation(s) did not move: expect boot/*/s-*.snap#upp.ctsi"),
            "{t}"
        );
        assert_eq!(json(&r)["passed"], serde_json::Value::Bool(false));
        assert_eq!(commas(1_234_567), "1,234,567");
    }
}
