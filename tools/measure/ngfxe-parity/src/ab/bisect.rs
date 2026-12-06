// SPDX-License-Identifier: MPL-2.0

//! The first differing step of a boot that differs (`ab --bisect`): from the last of the boot's points where the two
//! binaries' snapshots are equal and the first where they are not, rounds of 16 points spread evenly inside the
//! bracket — each side restarted from its own snapshot at the bracket's lower end — until the bracket is one step
//! wide (a 17-way search after a 16-way first round: the 25 M steps between two of the boot's points in seven rounds,
//! 400 M in eight). Whole snapshot files compared, as the boot leg compares them;
//! the difference at the first differing step named as [`super::tree`] names it, and its first differing field by a
//! side's own schema ([`super::fields`]). It uses only `ngfxe run`, `ngfxe snapshot schema`
//! and the A/B's own comparison.
//!
//! The first round takes the bracket's upper end as its last point (15 inside it, since a run takes 16): a difference
//! that does not come back when both sides run again from the lower end is not the machines' — a file planted after
//! the pass, a run that is not deterministic, an input only one pass had — and the search says so instead of
//! narrowing a bracket around nothing ([`Found::reproduced`]).

use std::path::{Path, PathBuf};

use crate::Error;
use crate::ab::{Prog, fields, run_logged, tree};

/// Up to `k` points strictly between `lo` and `hi`, spread evenly; every one of them when there are no more than `k`.
#[must_use]
pub(crate) fn interior(lo: u64, hi: u64, k: u64) -> Vec<u64> {
    if hi <= lo.saturating_add(1) || k == 0 {
        return Vec::new();
    }
    if hi - lo - 1 <= k {
        return (lo + 1..hi).collect();
    }
    let span = u128::from(hi - lo);
    let mut v: Vec<u64> = (1..=u128::from(k))
        .map(|j| lo + u64::try_from(span * j / (u128::from(k) + 1)).unwrap_or(0))
        .filter(|p| *p > lo && *p < hi)
        .collect();
    v.dedup();
    v
}

/// A round's points in the bracket (`lo`, `hi`]: 16 inside it, or — the first round, before the difference is seen to
/// come back — 15 inside it and `hi`.
#[must_use]
pub(crate) fn round_points(lo: u64, hi: u64, confirmed: bool) -> Vec<u64> {
    if confirmed {
        interior(lo, hi, 16)
    } else {
        let mut v = interior(lo, hi, 15);
        v.push(hi);
        v
    }
}

/// The point snapshots a run wrote into `dir` (`s-<step>.snap`), by step.
fn points(dir: &Path) -> Result<Vec<(u64, PathBuf)>, Error> {
    let mut v = Vec::new();
    for e in std::fs::read_dir(dir)
        .map_err(|e| Error::io("list", dir, &e))?
        .flatten()
    {
        let name = e.file_name().to_string_lossy().into_owned();
        if let Some(step) = name
            .strip_prefix("s-")
            .and_then(|r| r.strip_suffix(".snap"))
            .and_then(|n| n.parse::<u64>().ok())
        {
            v.push((step, e.path()));
        }
    }
    v.sort();
    Ok(v)
}

/// What the search found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Found {
    /// The last step at which the two machines are equal.
    pub(crate) last_equal: u64,
    /// The first at which they differ.
    pub(crate) first_differing: u64,
    /// How their snapshots differ there.
    pub(crate) what: String,
    /// The rounds it took.
    pub(crate) rounds: usize,
    /// A round left no snapshot to compare (the run ended before its points): the search stopped short of one step.
    pub(crate) stuck: bool,
    /// The difference came back when both sides ran again from the bracket's lower end; `false`: they agreed at its
    /// upper end, so it is not the machines', and the bracket is the one the search was given.
    pub(crate) reproduced: bool,
}

/// One side's run of a round: from `start` (power-on when `None`) to the last of `pts`, a snapshot at each; the command
/// line ends with `recorded`, the DSP the boot leg's runs name (a snapshot of theirs restores only into a session on the
/// same DSP).
fn run(
    prog: Prog<'_>,
    (die, recorded): (&Path, &[String]),
    start: Option<&(u64, PathBuf)>,
    pts: &[u64],
    dir: &Path,
) -> Result<(), Error> {
    std::fs::create_dir_all(dir).map_err(|e| Error::io("make", dir, &e))?;
    let from = start.map_or(0, |s| s.0);
    let last = pts.last().copied().unwrap_or(from);
    let mut args = vec![String::from("run"), String::from("--flash"), die.display().to_string()];
    if let Some((_, snap)) = start {
        args.extend([String::from("--snapshot-in"), snap.display().to_string()]);
    }
    args.extend([
        String::from("--steps"),
        (last - from + 1).to_string(),
        String::from("--snapshot-at"),
        pts.iter().map(u64::to_string).collect::<Vec<_>>().join(","),
        String::from("--snapshot-out"),
        dir.join("s.snap").display().to_string(),
    ]);
    args.extend(recorded.iter().cloned());
    let ran = run_logged(prog, &args, dir, "run")?;
    if ran.code == 0 {
        Ok(())
    } else {
        Err(Error::Run(format!(
            "a bisection run exited {} (see {})",
            ran.code,
            dir.display()
        )))
    }
}

/// Bisects between `lo` (equal there; the two sides' snapshots at it in `start`, power-on when `None`) and `hi`
/// (different; `at_hi` how), running `a` and `b` on `die` in `dir`, every run naming `recorded` as the
/// boot leg's runs did (the `--dsp` the build was recorded on, where its default is another).
///
/// # Errors
///
/// A run that fails or leaves no snapshot.
#[allow(clippy::too_many_arguments)]
pub(crate) fn bisect(
    a: Prog<'_>,
    b: Prog<'_>,
    die: &Path,
    recorded: &[String],
    (mut lo, mut hi): (u64, u64),
    mut start: Option<((u64, PathBuf), (u64, PathBuf))>,
    at_hi: String,
    dir: &Path,
) -> Result<Found, Error> {
    let mut what = at_hi;
    // the snapshots of the last differing point: its field named once the search is done
    let mut last_diff: Option<[PathBuf; 2]> = None;
    let mut rounds = 0usize;
    let mut stuck = false;
    let mut confirmed = false;
    while !confirmed || hi - lo > 1 {
        let pts = round_points(lo, hi, confirmed);
        rounds += 1;
        let (da, db) = (dir.join(format!("r{rounds}-a")), dir.join(format!("r{rounds}-b")));
        run(a, (die, recorded), start.as_ref().map(|s| &s.0), &pts, &da)?;
        run(b, (die, recorded), start.as_ref().map(|s| &s.1), &pts, &db)?;
        let (pa, pb) = (points(&da)?, points(&db)?);
        let mut next = (lo, hi);
        let mut next_start = None;
        let (mut differed, mut equal_at_hi) = (false, false);
        for ((sa, fa), (sb, fb)) in pa.iter().zip(&pb) {
            let ba = std::fs::read(fa).map_err(|e| Error::io("read", fa, &e))?;
            let bb = std::fs::read(fb).map_err(|e| Error::io("read", fb, &e))?;
            if ba == bb && sa == sb {
                equal_at_hi |= *sa == hi;
                next.0 = *sa;
                next_start = Some(((*sa, fa.clone()), (*sb, fb.clone())));
            } else {
                differed = true;
                next.1 = (*sa).min(*sb).min(hi);
                what = tree::first_snapshot_difference(&ba, &bb)
                    .unwrap_or_else(|| format!("they were taken at steps {sa} and {sb}"));
                last_diff = (sa == sb).then(|| [fa.clone(), fb.clone()]);
                break;
            }
        }
        if !confirmed && !differed && equal_at_hi {
            return Ok(Found {
                last_equal: lo,
                first_differing: hi,
                what,
                rounds,
                stuck: false,
                reproduced: false,
            });
        }
        confirmed = true;
        if next == (lo, hi) && hi - lo > 1 {
            stuck = true;
            break;
        }
        if next_start.is_some() {
            start = next_start;
        }
        (lo, hi) = next;
    }
    if let Some([fa, fb]) = last_diff {
        let side = |who, prog, f: &PathBuf| -> fields::Side<'_> {
            let dir = f.parent().unwrap_or(dir);
            let snap = f
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            (who, prog, f.clone(), fields::run_args(dir, &snap, (dir, dir)))
        };
        if let Some((field, who)) = fields::name_pair(&[side("B", b, &fb), side("A", a, &fa)], &dir.join("field.tsv")) {
            what = format!("{what}; the field, by {who}'s schema: {field}");
        }
    }
    Ok(Found {
        last_equal: lo,
        first_differing: hi,
        what,
        rounds,
        stuck,
        reproduced: true,
    })
}

#[cfg(test)]
mod tests {
    use super::{interior, round_points};

    #[test]
    fn interior_points() {
        assert!(interior(0, 1, 16).is_empty());
        assert_eq!(interior(0, 5, 16), [1, 2, 3, 4]);
        let v = interior(0, 400_000_000, 16);
        assert_eq!(v.len(), 16);
        assert!(v.windows(2).all(|w| w[0] < w[1]) && *v.last().unwrap() < 400_000_000);
    }

    /// The search over a synthetic machine that first differs at `x` (from power-on, or never: `None`) reaches it in
    /// the rounds the docs count — seven across the 25 M between two of the boot's points, eight across all 400 M —
    /// and never runs more points than a run takes; one that does not differ again is caught in the first round.
    #[test]
    fn the_search_converges_and_checks_its_bracket_first() {
        let search = |(mut lo, mut hi): (u64, u64), x: Option<u64>| {
            let (mut rounds, mut confirmed) = (0, false);
            while !confirmed || hi - lo > 1 {
                let pts = round_points(lo, hi, confirmed);
                assert!(pts.len() <= 16 && pts.iter().all(|p| *p > lo && *p <= hi));
                rounds += 1;
                let differs = |p: u64| x.is_some_and(|x| p >= x);
                if !confirmed && !pts.iter().any(|p| differs(*p)) {
                    return (None, rounds);
                }
                confirmed = true;
                let first = pts.iter().copied().find(|p| differs(*p));
                lo = pts.iter().copied().filter(|p| !differs(*p)).max().unwrap_or(lo);
                hi = first.unwrap_or(hi);
            }
            (Some((lo, hi)), rounds)
        };
        for x in [1u64, 2, 17, 1_234_567, 24_999_999, 25_000_000] {
            let (found, rounds) = search((0, 25_000_000), Some(x));
            assert_eq!(found, Some((x - 1, x)));
            assert!(rounds <= 7, "{rounds} rounds for {x} in 25 M");
        }
        for x in [1u64, 399_999_999, 400_000_000] {
            let (found, rounds) = search((0, 400_000_000), Some(x));
            assert_eq!(found, Some((x - 1, x)));
            assert!(rounds <= 8, "{rounds} rounds for {x} in 400 M");
        }
        assert_eq!(
            search((0, 1), Some(1)),
            (Some((0, 1)), 1),
            "a one-step bracket is checked, once"
        );
        assert_eq!(search((1_000_000, 2_000_000), None), (None, 1), "not the machines'");
    }
}
