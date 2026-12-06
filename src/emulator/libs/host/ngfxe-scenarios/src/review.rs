// SPDX-License-Identifier: MPL-2.0

//! Recording for review, and accepting what a person reviewed ([`collect`], [`write_review`], [`accept`]). Every
//! checkpoint's frame is copied beside `index.html`, which shows them side by side per build and marks what differs
//! from the golden, and the hashes go to `proposal.json`. The frames stay in the review directory, outside every git
//! work tree.
//!
//! A scenario with `goldens-from` takes from its source the checkpoints it has no golden for ([`Golden::for_run`]). A
//! recording hashes every checkpoint it meets, the source's too, so `accept` leaves out of the scenario's rows those
//! whose recorded screen the source pins ([`take`]): one row per pinned screen, and a moved hash is listed once.
//!
//! A recording is not the tier: a recording's checkpoint takes the screen at its first rest, the tier's waits for the
//! golden's. So a recorded hash can differ from a golden the tier still meets (a menu hashed before its last item is
//! drawn), and accepting it would move that golden for nothing. `record` therefore runs the differing runs once more
//! against the golden ([`to_check`]) and reports the checkpoints the tier still meets ([`still_met`]) in the run's
//! line, on the page and at the end. The proposal stays what was recorded.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use super::defs::{Defs, consistent};
use super::golden::Golden;
use super::job::{Job, JobResult};
use super::shards::Place;

/// One recorded (scenario, build): what the review page shows of it.
#[derive(Clone, Debug, Default)]
pub struct Row {
    /// The scenario.
    pub scenario: String,
    /// The build.
    pub build: String,
    /// It ran, twice alike.
    pub ok: bool,
    /// Why not.
    pub why: String,
    /// Checkpoints that saw two different screens.
    pub unstable: Vec<String>,
    /// Checkpoints whose recorded hash differs from a golden the tier still meets.
    pub met: Vec<String>,
    /// The frames' labels in the order met (a mark as `(NAME)`).
    pub names: Vec<String>,
    /// Each label's hash.
    pub hashes: BTreeMap<String, String>,
    /// Each label's image, relative to the review directory.
    pub images: BTreeMap<String, String>,
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#x27;")
}

/// Writes `index.html`: per scenario, a row per checkpoint, a column per build.
///
/// # Errors
/// The page cannot be written.
pub fn write_review(out: &Path, rows: &[Row], golden: &Golden) -> Result<PathBuf, String> {
    let mut h = String::new();
    h.push_str("<!doctype html><meta charset=utf-8><title>scenario frames</title>\n");
    h.push_str(
        "<style>body{font:13px sans-serif;margin:16px}table{border-collapse:collapse}\
         td,th{border:1px solid #ccc;padding:4px;vertical-align:top;text-align:center}\
         img{width:192px;image-rendering:pixelated}.chg{background:#fec}.new{background:#def}\
         .bad{background:#fcc}.met{background:#dfd}.mark{background:#eee}code{font-size:11px}</style>\n",
    );
    let _ = writeln!(
        h,
        "<h1>Scenario frames for review</h1><p>Yellow: differs from the golden. Green: differs from the golden, \
         which the tier still meets -- the recording took an earlier screen than the tier waits for; accepting moves \
         the golden without need. Blue: no golden yet. Red: unstable across two runs, or the run failed. Grey, (in \
         brackets): a mark -- a frame for the eye, never checked. Accept with \
         <code>ngfxe scenario accept {}</code>.</p>",
        escape(&out.display().to_string())
    );
    let mut order: Vec<&str> = Vec::new();
    for r in rows {
        if !order.contains(&r.scenario.as_str()) {
            order.push(&r.scenario);
        }
    }
    for sc in order {
        let rs: Vec<&Row> = rows.iter().filter(|r| r.scenario == sc).collect();
        let _ = write!(h, "<h2>{}</h2><table><tr><th></th>", escape(sc));
        for r in &rs {
            let _ = write!(h, "<th>{}</th>", escape(&r.build));
        }
        h.push_str("</tr>\n");
        let mut names: Vec<&str> = Vec::new();
        for r in &rs {
            for n in &r.names {
                if !names.contains(&n.as_str()) {
                    names.push(n);
                }
            }
        }
        for n in names {
            let _ = write!(h, "<tr><th>{}</th>", escape(n));
            for r in &rs {
                let Some(hv) = r.hashes.get(n) else {
                    h.push_str("<td>-</td>");
                    continue;
                };
                let old = golden
                    .hashes
                    .get(sc)
                    .and_then(|p| p.get(&r.build))
                    .and_then(|p| p.get(n));
                let cls = if n.starts_with('(') {
                    "mark"
                } else if r.unstable.iter().any(|u| u == n) {
                    "bad"
                } else if r.met.iter().any(|m| m == n) {
                    "met"
                } else if old.is_none_or(Vec::is_empty) {
                    "new"
                } else if old.is_some_and(|o| o.contains(hv)) {
                    ""
                } else {
                    "chg"
                };
                let _ = write!(h, "<td class='{cls}'>");
                if let Some(img) = r.images.get(n) {
                    let _ = write!(h, "<img src='{}'><br>", escape(img));
                }
                let _ = write!(h, "<code>{hv}</code></td>");
            }
            h.push_str("</tr>\n");
        }
        h.push_str("</table>\n");
        for r in rs.iter().filter(|r| !r.ok) {
            let _ = writeln!(h, "<p class=bad>{}: {}</p>", escape(&r.build), escape(&r.why));
        }
    }
    let p = out.join("index.html");
    std::fs::write(&p, h).map_err(|e| format!("{}: {e}", p.display()))?;
    Ok(p)
}

/// What a recording's rows are made from; results are keyed by the job's index.
pub struct Recording<'a> {
    /// The definitions.
    pub defs: &'a Defs,
    /// The jobs.
    pub jobs: &'a [Job],
    /// The first run's results.
    pub first: &'a BTreeMap<usize, JobResult>,
    /// The second run's, when there was one.
    pub second: Option<&'a BTreeMap<usize, JobResult>>,
    /// The runs against the golden of the jobs whose recording differs from it ([`to_check`]), when they were made.
    pub tier: Option<&'a BTreeMap<usize, JobResult>>,
    /// The review directory.
    pub out: &'a Path,
    /// The golden.
    pub golden: &'a Golden,
    /// Each build's die SHA-256 (the goldens' provenance).
    pub dies: &'a BTreeMap<String, String>,
    /// Each build's machine-behaviour number ([`crate::dies::DieSource::behaviour`]).
    pub behaviour: &'a BTreeMap<String, u32>,
    /// Keep the runs' work.
    pub keep: bool,
}

/// The checkpoints of a job whose recorded hash is none of the hashes the tier holds it to (the job's golden: its
/// own and its `goldens-from`'s); a checkpoint with no golden is not one.
#[must_use]
pub fn differing(j: &Job, recorded: &JobResult) -> Vec<String> {
    let (seen, _) = consistent(&recorded.checkpoints);
    seen.iter()
        .filter(|(n, h)| j.golden.get(*n).is_some_and(|g| !g.is_empty() && !g.contains(h)))
        .map(|(n, _)| n.clone())
        .collect()
}

/// The jobs to run once more against the golden: those that recorded and differ from it somewhere ([`differing`]).
#[must_use]
pub fn to_check(jobs: &[Job], first: &BTreeMap<usize, JobResult>) -> Vec<usize> {
    (0..jobs.len())
        .filter(|i| {
            first
                .get(i)
                .is_some_and(|a| a.ok && !differing(&jobs[*i], a).is_empty())
        })
        .collect()
}

/// Of a job's differing checkpoints, those its run against the golden met on a golden hash: the tier still passes
/// there, and the recording took an earlier screen.
#[must_use]
pub fn still_met(j: &Job, recorded: &JobResult, tier: &JobResult) -> Vec<String> {
    let (met, _) = consistent(&tier.checkpoints);
    differing(j, recorded)
        .into_iter()
        .filter(|n| {
            met.get(n)
                .is_some_and(|h| j.golden.get(n).is_some_and(|g| g.contains(h)))
        })
        .collect()
}

/// The recording's rows and its proposal (`record`'s loop); a line per job to `say`.
pub fn collect(rec: &Recording<'_>, say: &mut dyn FnMut(&str)) -> (Vec<Row>, Golden) {
    let mut rows = Vec::new();
    let mut proposal = Golden::default();
    for (i, j) in rec.jobs.iter().enumerate() {
        rows.push(collect_one(rec, i, j, &mut proposal, say));
    }
    (rows, proposal)
}

/// One job of a recording: its frames copied out, its row, its line, its part of the proposal.
#[inline(never)]
fn collect_one(rec: &Recording<'_>, i: usize, j: &Job, proposal: &mut Golden, say: &mut dyn FnMut(&str)) -> Row {
    let empty = JobResult::default();
    let sc = &rec.defs.scenarios[j.scenario].name;
    let a = rec.first.get(&i).unwrap_or(&empty);
    let mut row = Row {
        scenario: sc.clone(),
        build: j.build.clone(),
        ok: a.ok,
        why: a.why.clone(),
        ..Row::default()
    };
    let (seen, mut bad) = consistent(&a.checkpoints);
    if let Some(second) = rec.second {
        let b = second.get(&i).unwrap_or(&empty);
        let (sb, badb) = consistent(&b.checkpoints);
        for n in badb {
            if !bad.contains(&n) {
                bad.push(n);
            }
        }
        for (n, h) in &seen {
            if sb.get(n).is_some_and(|x| x != h) && !bad.contains(n) {
                bad.push(n.clone());
            }
        }
        if !b.ok && a.ok {
            row.ok = false;
            row.why = format!("second run: {}", b.why);
        }
    }
    row.unstable.clone_from(&bad);
    if let Some(t) = rec.tier.and_then(|t| t.get(&i)) {
        row.met = still_met(j, a, t);
    }
    frames(rec.out, sc, j, a, &mut row);
    row.hashes.extend(seen.iter().map(|(n, h)| (n.clone(), h.clone())));
    let old = rec
        .golden
        .hashes
        .get(sc)
        .and_then(|p| p.get(&j.build))
        .cloned()
        .unwrap_or_default();
    let chg: Vec<&str> = seen
        .iter()
        .filter(|(n, h)| old.get(*n).is_some_and(|o| !o.is_empty() && !o.contains(h)))
        .map(|(n, _)| n.as_str())
        .collect();
    let new: Vec<&str> = seen
        .keys()
        .filter(|n| old.get(*n).is_none_or(Vec::is_empty))
        .map(String::as_str)
        .collect();
    let gone: Vec<&str> = old
        .keys()
        .filter(|n| !seen.contains_key(*n))
        .map(String::as_str)
        .collect();
    let good = row.ok && bad.is_empty();
    let mut line = format!(
        "  {:<12} {sc:<18} {:<10} {} checkpoint(s)",
        if good { "ok" } else { "NOT RECORDED" },
        j.build,
        seen.len()
    );
    if !chg.is_empty() {
        let _ = write!(line, "; CHANGED {}", chg.join(", "));
    }
    if !new.is_empty() && !old.is_empty() {
        let _ = write!(line, "; new {}", new.join(", "));
    }
    if !row.met.is_empty() {
        let _ = write!(line, "; the tier still meets the golden's: {}", row.met.join(", "));
    }
    if !bad.is_empty() {
        let _ = write!(line, "; unstable {}", bad.join(", "));
    }
    if !gone.is_empty() && row.ok {
        let _ = write!(line, "; no longer reached {}", gone.join(", "));
    }
    if !row.ok {
        let _ = write!(line, "; {}", row.why);
    }
    say(&line);
    if good {
        proposal.hashes.entry(sc.clone()).or_default().insert(
            j.build.clone(),
            seen.iter().map(|(n, h)| (n.clone(), vec![h.clone()])).collect(),
        );
        if let Some(d) = rec.dies.get(&j.build) {
            proposal.dies.insert(j.build.clone(), d.clone());
        }
        if let Some(&n) = rec.behaviour.get(&j.build) {
            proposal.behaviour.insert(j.build.clone(), n);
        }
        if !rec.keep {
            let _ = std::fs::remove_dir_all(&j.work);
            for twin in ["-b", "-t"] {
                let mut b = j.work.clone().into_os_string();
                b.push(twin);
                let _ = std::fs::remove_dir_all(PathBuf::from(b));
            }
        }
    }
    row
}

/// The frames (checkpoints and marks) copied out of the work directory in the order the script met them, and the
/// failed checkpoints' frames; the row's names, marks and images.
fn frames(out: &Path, sc: &str, j: &Job, a: &JobResult, row: &mut Row) {
    let dest = out.join(sc).join(&j.build);
    let _ = std::fs::create_dir_all(&dest);
    let mut occ: BTreeMap<(usize, String, String), usize> = BTreeMap::new();
    for (k, (ph, kind, n, hv)) in a.events.iter().enumerate() {
        let o = occ.entry((*ph, kind.clone(), n.clone())).or_insert(0);
        *o += 1;
        let suf = if *o == 1 { String::new() } else { format!("~{o}") };
        let label = if kind == "ok" { n.clone() } else { format!("({n})") };
        if kind == "mark" {
            row.hashes.insert(label.clone(), hv.clone());
        }
        if !row.names.contains(&label) {
            row.names.push(label.clone());
        }
        let Some(phase) = a.phases.get(ph.saturating_sub(1)) else {
            continue;
        };
        let src = Path::new(&phase.dir).join(format!("{n}{suf}.png"));
        if src.is_file() {
            let name = format!("{k:02}-{}{n}{suf}.png", if kind == "ok" { "" } else { "mark-" });
            if std::fs::copy(&src, dest.join(&name)).is_ok() {
                row.images
                    .entry(label)
                    .or_insert_with(|| format!("{sc}/{}/{name}", j.build));
            }
        }
    }
    for ph in &a.phases {
        let Ok(rd) = std::fs::read_dir(&ph.dir) else { continue };
        for e in rd.flatten() {
            let f = e.file_name().to_string_lossy().into_owned();
            if let Some(stem) = f.strip_suffix(".png").filter(|s| s.ends_with(".FAIL"))
                && std::fs::copy(e.path(), dest.join(&f)).is_ok()
            {
                row.images
                    .entry(stem.to_owned())
                    .or_insert_with(|| format!("{sc}/{}/{f}", j.build));
            }
        }
    }
}

/// Takes `dir/proposal.json` into the golden at `golden` (a file or the shard tree); progress lines go to `say`.
/// `sources`: each scenario with `goldens-from`, and its source ([`Defs::golden_sources`]).
///
/// # Errors
/// No proposal, or a file that does not read or write.
pub fn accept(
    dir: &Path,
    golden: &Place,
    sources: &BTreeMap<String, String>,
    say: &mut dyn FnMut(&str),
) -> Result<(), String> {
    let p = dir.join("proposal.json");
    let text = std::fs::read_to_string(&p).map_err(|_| format!("no {}", p.display()))?;
    let prop = Golden::parse(&text)?;
    let mut g = golden.load()?;
    take(&prop, &mut g, sources, say);
    golden.save(&g, say)
}

/// The proposal's scenarios, each after its `goldens-from` source when the proposal holds both (a cycle keeps the
/// order found).
fn sources_first<'a>(prop: &'a Golden, sources: &BTreeMap<String, String>) -> Vec<&'a String> {
    let mut order: Vec<&String> = Vec::new();
    let mut waiting: Vec<&String> = prop.hashes.keys().collect();
    while !waiting.is_empty() {
        let (ready, rest): (Vec<&String>, Vec<&String>) = waiting.iter().partition(|sc| {
            sources
                .get(**sc)
                .is_none_or(|from| from == **sc || !waiting.contains(&from))
        });
        if ready.is_empty() {
            order.extend(rest);
            break;
        }
        order.extend(ready);
        waiting = rest;
    }
    order
}

/// Takes the proposal into the golden ([`accept`] without the files); progress lines go to `say`.
///
/// A scenario with `goldens-from` (in `sources`) keeps as its own rows only what it does not take from its source. A
/// proposed checkpoint it has no golden for, whose hash its source pins on that build (as accepted, so the proposal's
/// row when it holds the source too), is left out: the run takes it from the source ([`Golden::for_run`]). A
/// checkpoint it already pins stays its own, moved or not; one its source does not pin, or pins on another screen,
/// becomes its own.
pub fn take(prop: &Golden, g: &mut Golden, sources: &BTreeMap<String, String>, say: &mut dyn FnMut(&str)) {
    for (b, n) in &prop.behaviour {
        if let Some(was) = g.behaviour.get(b)
            && was != n
        {
            say(&format!("  {b}: accepted at machine behaviour {n} (was {was})"));
        }
        g.behaviour.insert(b.clone(), *n);
    }
    for (b, sha) in &prop.dies {
        if let Some(was) = g.dies.get(b)
            && was != sha
        {
            say(&format!(
                "  {b}: recorded on a different die than before ({} -> {})",
                &was[..12.min(was.len())],
                &sha[..12.min(sha.len())]
            ));
        }
        g.dies.insert(b.clone(), sha.clone());
    }
    for sc in sources_first(prop, sources) {
        let from = sources.get(sc);
        for (b, cps) in &prop.hashes[sc] {
            let old = g.hashes.get(sc).and_then(|p| p.get(b)).cloned().unwrap_or_default();
            // what the scenario's source pins on this build, as accepted so far
            let theirs = from
                .and_then(|f| g.hashes.get(f))
                .and_then(|p| p.get(b))
                .cloned()
                .unwrap_or_default();
            let (taken, own): (BTreeMap<String, Vec<String>>, BTreeMap<String, Vec<String>>) =
                cps.iter().map(|(n, h)| (n.clone(), h.clone())).partition(|(n, h)| {
                    old.get(n).is_none_or(Vec::is_empty)
                        && !h.is_empty()
                        && theirs.get(n).is_some_and(|t| h.iter().all(|x| t.contains(x)))
                });
            let moved: Vec<&str> = own
                .iter()
                .filter(|(n, h)| old.get(*n).is_some_and(|o| !o.is_empty() && o != *h))
                .map(|(n, _)| n.as_str())
                .collect();
            let mut line = format!("  {sc:<18} {b:<10} {} checkpoint(s)", cps.len());
            if !moved.is_empty() {
                let _ = write!(line, "; moved: {}", moved.join(", "));
            }
            if old.is_empty() && !own.is_empty() {
                line.push_str("; new");
            }
            if let Some(from) = from.filter(|_| !taken.is_empty()) {
                let _ = write!(line, "; {} taken from {from}'s, no row of its own", taken.len());
            }
            say(&line);
            if own.is_empty() {
                // nothing of its own on this build: no row (and none left empty)
                if let Some(per) = g.hashes.get_mut(sc) {
                    per.remove(b);
                    if per.is_empty() {
                        g.hashes.remove(sc);
                    }
                }
            } else {
                g.hashes.entry(sc.clone()).or_default().insert(b.clone(), own);
            }
        }
    }
}
