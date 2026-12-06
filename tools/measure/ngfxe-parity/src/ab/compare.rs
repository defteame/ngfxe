// SPDX-License-Identifier: MPL-2.0

//! The comparison: the A/B's verdict (`impl Report`); one unit's two trees compared file for file, each
//! differing file judged against the moves, in step order; a boot that differs taken to its first
//! differing step ([`bisect`]).

use super::*;

impl Report {
    /// Every unit the same: nothing moved at all.
    #[must_use]
    pub fn equal(&self) -> bool {
        self.units.iter().all(|u| u.verdict == Verdict::Same)
    }

    /// The `expect` moves that covered nothing: a golden move's claimed effect that did not happen.
    #[must_use]
    pub fn unmoved(&self) -> Vec<&Move> {
        self.moves
            .iter()
            .zip(&self.moved)
            .filter(|(m, n)| m.must && **n == 0)
            .map(|(m, _)| m)
            .collect()
    }

    /// The proof holds: no unit differs outside the named moves or failed, and every `expect` moved.
    #[must_use]
    pub fn passed(&self) -> bool {
        self.units
            .iter()
            .all(|u| matches!(u.verdict, Verdict::Same | Verdict::Moved))
            && self.unmoved().is_empty()
    }
}

/// A path's key in step order: its numbers compared as numbers (`s-25000000.snap` before `s-100000000.snap`).
pub(super) fn natural(p: &Path) -> Vec<(u64, String)> {
    let text = p.to_string_lossy();
    let mut out = Vec::new();
    let mut digits = String::new();
    let mut other = String::new();
    for c in text.chars() {
        if c.is_ascii_digit() {
            if !other.is_empty() {
                out.push((0, std::mem::take(&mut other)));
            }
            digits.push(c);
        } else {
            if !digits.is_empty() {
                out.push((digits.parse().unwrap_or(u64::MAX), String::new()));
                digits.clear();
            }
            other.push(c);
        }
    }
    if !digits.is_empty() {
        out.push((digits.parse().unwrap_or(u64::MAX), String::new()));
    }
    if !other.is_empty() {
        out.push((0, other));
    }
    out
}

/// Compares one unit's two trees, each differing file judged against the moves; the first differing snapshot's field
/// named by `namer` when there is one ([`fields`]).
pub(super) fn compare_unit(
    u: &Unit,
    (a, b): (&Path, &Path),
    errors: [Option<&String>; 2],
    moves: &[Move],
    namer: Option<&fields::Namer<'_>>,
) -> UnitReport {
    let mut r = UnitReport {
        leg: u.leg,
        build: u.build.clone(),
        name: u.name.clone(),
        rel: u.rel.clone(),
        runs: 0,
        files: 0,
        bytes: 0,
        verdict: Verdict::Same,
        diffs: Vec::new(),
        attempts: 1,
        notes: Vec::new(),
    };
    if let [Some(e), _] | [None, Some(e)] = errors {
        r.verdict = Verdict::Error(e.clone());
        return r;
    }
    let (da, db) = (a.join(&u.rel), b.join(&u.rel));
    if !da.is_dir() && !db.is_dir() {
        // a build's starts when none served enough runs: nothing on either side
        return r;
    }
    for d in [&da, &db] {
        if !d.is_dir() {
            let _ = std::fs::create_dir_all(d);
        }
    }
    match tree::compare_trees(&da, &db) {
        Err(e) => r.verdict = Verdict::Error(e.to_string()),
        Ok(t) => {
            r.files = t.files;
            r.bytes = t.bytes;
            r.runs = tree::files(&da)
                .map(|f| f.iter().filter(|p| p.extension().is_some_and(|x| x == "exit")).count())
                .unwrap_or(0);
            let mut diffs: Vec<FileDiff> = Vec::new();
            for d in t.diffs {
                let cover = moves::cover(moves, &u.rel.join(&d.path), &da.join(&d.path), &db.join(&d.path));
                let moved_by = match cover {
                    Ok(moves::Cover::By(by)) => by,
                    Ok(moves::Cover::None(beyond)) => {
                        r.notes.extend(beyond);
                        Vec::new()
                    }
                    Err(e) => {
                        r.notes.push(e.to_string());
                        Vec::new()
                    }
                };
                diffs.push(FileDiff {
                    path: d.path,
                    what: d.what,
                    moved_by,
                });
            }
            diffs.sort_by_key(|d| natural(&d.path));
            // the first snapshot that differs in a section's payload: its field, by a side's own schema
            if let Some(n) = namer
                && let Some(d) = diffs.iter_mut().find(|d| {
                    tree::kind_of(&d.path) == tree::Kind::Snapshot
                        && !d.what.starts_with("header ")
                        && !d.what.starts_with("only ")
                })
                && let Some((field, who)) = n.name(&u.rel, &d.path, (a, b))
            {
                d.what = format!("{}; the field, by {who}'s schema: {field}", d.what);
            }
            r.verdict = if diffs.iter().any(|d| d.moved_by.is_empty()) {
                Verdict::Differ
            } else if diffs.is_empty() {
                Verdict::Same
            } else {
                Verdict::Moved
            };
            r.diffs = diffs;
        }
    }
    r
}

/// A boot that differs, taken to its first differing step ([`bisect`]): from the last of its points where the two
/// sides' snapshots are equal (power-on when none is) to the first where they differ, both binaries run by
/// themselves.
pub(super) fn explain(
    o: &Opts,
    builds: &[(String, PathBuf)],
    all: &[Unit],
    reports: &mut [UnitReport],
    (tree_a, tree_b): (&Path, &Path),
    scratch: &Scratch,
    log: &(dyn Fn(&str) + Sync),
) {
    let step_of = |q: &Path| -> Option<u64> { q.file_stem()?.to_str()?.strip_prefix("s-")?.parse().ok() };
    for (u, r) in all.iter().zip(reports.iter_mut()) {
        if u.leg != Leg::Boot || !matches!(r.verdict, Verdict::Differ | Verdict::Moved) {
            continue;
        }
        let Some(die) = builds.iter().find(|(b, _)| *b == u.build).map(|(_, d)| d) else {
            continue;
        };
        let Some((hi, what)) = r
            .diffs
            .iter()
            .find_map(|d| step_of(&d.path).map(|s| (s, d.what.clone())))
        else {
            continue;
        };
        let lo = boot_points(o.boot_steps)
            .into_iter()
            .filter(|x| *x < hi)
            .max()
            .unwrap_or(0);
        let snap = |t: &Path| t.join(&u.rel).join(format!("s-{lo}.snap"));
        let start = (lo > 0).then(|| ((lo, snap(tree_a)), (lo, snap(tree_b))));
        log(&format!("  bisect {}: between steps {lo} and {hi}", u.build));
        let found = scratch.dir(&format!("bisect-{}", u.build)).and_then(|dir| {
            let recorded = ngfxe_trial_builds::recorded_dsp(&u.build);
            let f = bisect::bisect(o.side_a(), o.side_b(), die, &recorded, (lo, hi), start, what, &dir);
            scratch.drop_dir(&dir);
            f
        });
        r.notes.push(match found {
            Ok(f) if !f.reproduced => format!(
                "the difference at step {hi} is not the machines': run again from step {lo}, both sides agree at \
                 {hi} (a file planted after the pass, a run that is not deterministic, or an input only one pass had)"
            ),
            Ok(f) => format!(
                "the first differing step: {} (equal at {}, {} round(s){}): {}",
                f.first_differing,
                f.last_equal,
                f.rounds,
                if f.stuck {
                    "; no point split the last bracket"
                } else {
                    ""
                },
                f.what
            ),
            Err(e) => format!("bisection: {e}"),
        });
    }
}
