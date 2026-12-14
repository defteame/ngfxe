// SPDX-License-Identifier: MPL-2.0

//! `--snapshot-check` ([`same_runs`]): a run that starts from a snapshot also boots; the booted run gives the verdict,
//! and the restored one must print the same from its first screen on, line for line, and end each phase in the same
//! machine: the two phases' [`END_STATE`]s the same in the header and every section but the scripted user's
//! ([`machine_states`]). The run statistics ([`STATISTICS`]) are the exception to the lines: each run counts them from
//! its own start, so the restored run's are left out of the line compare and reported beside it.

use std::path::Path;

use regex::Regex;

use super::commas;
use super::job::{self, END_STATE, JobResult};
use super::report::Parsed;
use super::start::Start;

/// A line of the end-of-run report that holds run statistics: counts and steps a node keeps for its report, not in
/// the machine (the DSP core's fields marked "not state", the MDI tap's records, the cell's last uplink). A snapshot
/// does not carry them, so a run restored from one counts them from the restore, and the booted run from its boot.
/// The line is known by its words, so no chip is named here: its first word, the node's own name for it, names it
/// in the note.
#[derive(Clone, Copy, Debug)]
pub struct Statistic {
    /// The whole line: its first group the line's name, each later group one statistic.
    pub pattern: &'static str,
    /// The statistics' names, in the later groups' order.
    pub fields: &'static [&'static str],
    /// The line holds nothing else, and is left out of the compare whole: a run may print it alone (a stall in the
    /// boot, which a restored run never saw). Otherwise the rest of the line is the machine's and is compared.
    pub whole: bool,
}

/// The run statistics `ngfxe run` prints: the DSP core's report (`ngfxe-subsys-lead3`), the MDI tap's line
/// (`ngfxe-node-upp`) and the cell's uplink line (UPP's and TIKU's LLE mode). Those lines and these patterns change
/// together; a line that no longer matches is compared whole, so the check fails rather than passes.
pub const STATISTICS: [Statistic; 6] = [
    Statistic {
        pattern: r"^(\S+) +pc 0x[0-9A-F]+, gate .*\((\d+) rate change\(s\)\); (\d+) release\(s\), (\d+) hold\(s\), (\d+) reset pulse\(s\), (\d+) idle\(s\) \(first at step ([0-9-]+), last at step ([0-9-]+)\), (\d+) wake\(s\), (\d+) stop\(s\)$",
        fields: &[
            "rate changes",
            "releases",
            "holds",
            "reset pulses",
            "idles",
            "first idle at step",
            "last idle at step",
            "wakes",
            "stops",
        ],
        whole: false,
    },
    Statistic {
        pattern: r"^(\S+) +released at step ([0-9-]+); the rings ready \(SSSR bit 0\) at step ([0-9-]+)$",
        fields: &["released at step", "rings ready at step"],
        whole: true,
    },
    Statistic {
        pattern: r"^(\S+) +(\d+) stall\(s\) on the rings' gate: the first at step (\d+) \(pc (0x[0-9A-F]+)\), through at step ([0-9-]+)$",
        fields: &[
            "stalls",
            "first stall at step",
            "first stall at pc",
            "first stall through at step",
        ],
        whole: true,
    },
    Statistic {
        pattern: r"^(\S+) +stopped: (.*)$",
        fields: &["last stop"],
        whole: true,
    },
    Statistic {
        pattern: r"^(\S+) +the DSP took (\d+) m2d record\(s\) and posted (\d+) d2m; (\d+) wipe\(s\), (\d+) desync\(s\)$",
        fields: &["m2d records", "d2m", "wipes", "desyncs"],
        whole: true,
    },
    Statistic {
        pattern: r"^(\S+) +the uplink: .*; the last: (.*)$",
        fields: &["last uplink"],
        whole: false,
    },
];

/// [`STATISTICS`]' patterns, compiled.
fn patterns() -> Vec<Regex> {
    STATISTICS
        .iter()
        .map(|s| Regex::new(s.pattern).unwrap_or_else(|e| panic!("a run statistic's pattern: {e}")))
        .collect()
}

/// One run statistic as a run printed it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Counted {
    /// Its line's name: the line's first word.
    pub name: String,
    /// Its own name ([`Statistic::fields`]).
    pub field: &'static str,
    /// The value, as printed.
    pub value: String,
}

/// A run's stdout lines as the check compares them, and the run statistics in them ([`STATISTICS`]): on each line of
/// statistics they are blanked to `#`, and a line of nothing else is left out.
#[must_use]
pub fn without_statistics(lines: &[String]) -> (Vec<String>, Vec<Counted>) {
    let (mut kept, mut read) = (Vec::with_capacity(lines.len()), Vec::new());
    let patterns = patterns();
    for l in lines {
        let found = STATISTICS
            .iter()
            .zip(patterns.iter())
            .find_map(|(s, re)| re.captures(l).map(|c| (s, c)));
        let Some((s, caps)) = found else {
            kept.push(l.clone());
            continue;
        };
        let name = caps.get(1).map_or("", |m| m.as_str());
        let (mut blank, mut at) = (String::with_capacity(l.len()), 0);
        for (k, field) in s.fields.iter().enumerate() {
            if let Some(m) = caps.get(k + 2) {
                read.push(Counted {
                    name: name.to_owned(),
                    field,
                    value: m.as_str().to_owned(),
                });
                blank.push_str(&l[at..m.start()]);
                blank.push('#');
                at = m.end();
            }
        }
        if !s.whole {
            blank.push_str(&l[at..]);
            kept.push(blank);
        }
    }
    (kept, read)
}

/// The statistics two runs printed differently, as `<field> <booted>/<restored>` (`(none)` where a run did not print
/// it), grouped by line name in the booted run's order, then those the restored run alone printed: `<name> rate
/// changes 2/1, idles 9/3; <name> m2d records 85/21`. Empty when every one is the same.
#[must_use]
pub fn statistics_beside(booted: &[Counted], restored: &[Counted]) -> String {
    /// A value as the note quotes it: up to 40 characters.
    fn short(v: Option<&Counted>) -> String {
        match v {
            None => String::from("(none)"),
            Some(r) if r.value.chars().count() > 40 => format!("{}…", r.value.chars().take(40).collect::<String>()),
            Some(r) => r.value.clone(),
        }
    }
    let same = |x: &Counted, y: &Counted| x.name == y.name && x.field == y.field;
    // the k-th of a (name, field) in a run's statistics
    let nth = |v: &[Counted], r: &Counted, k: usize| -> Option<usize> {
        v.iter().enumerate().filter(|(_, x)| same(x, r)).nth(k).map(|(i, _)| i)
    };
    let mut pairs: Vec<(&str, String)> = Vec::new();
    for (i, b) in booted.iter().enumerate() {
        let k = booted[..i].iter().filter(|x| same(x, b)).count();
        let r = nth(restored, b, k).map(|j| &restored[j]);
        if r.map(|r| &r.value) != Some(&b.value) {
            pairs.push((&b.name, format!("{} {}/{}", b.field, short(Some(b)), short(r))));
        }
    }
    for (i, r) in restored.iter().enumerate() {
        let k = restored[..i].iter().filter(|x| same(x, r)).count();
        if nth(booted, r, k).is_none() {
            pairs.push((&r.name, format!("{} {}/{}", r.field, short(None), short(Some(r)))));
        }
    }
    let mut out = String::new();
    let mut last: Option<&str> = None;
    for (name, p) in pairs {
        if last == Some(name) {
            out.push_str(", ");
        } else {
            if last.is_some() {
                out.push_str("; ");
            }
            out.push_str(name);
            out.push(' ');
            last = Some(name);
        }
        out.push_str(&p);
    }
    out
}
/// A run's output as the check compares it: stdout from its first checkpoint's line on (all of it when `first` is
/// `None`), and stderr. The job's directory and the camera scene's path become placeholders, and `waited=` is dropped
/// (it counts from the script's start, which a restored run moves). `None` if the first checkpoint is not there.
#[must_use]
pub fn run_tail(pr: &Parsed, first: Option<&str>, st: &Start) -> Option<(Vec<String>, Vec<String>)> {
    let dir = Path::new(&pr.dir);
    let work = dir.parent().unwrap_or(dir);
    let text = std::fs::read_to_string(dir.join("run.txt")).unwrap_or_default();
    let lines: Vec<&str> = text.lines().skip(1).collect();
    let split = pr.stdout_lines.min(lines.len());
    let (mut out, err) = (&lines[..split], &lines[split..]);
    if let Some(f) = first {
        let at = out.iter().position(|l| {
            l.strip_prefix("SCN ok").is_some_and(|r| {
                r.starts_with(char::is_whitespace) && r.trim_start().starts_with(&format!("{f} step="))
            })
        })?;
        out = &out[at..];
    }
    let subs = [
        (work.join("scene.ppm").display().to_string(), "{scene}"),
        (st.scene.display().to_string(), "{scene}"),
        (work.display().to_string(), "{work}"),
    ];
    let norm = |ls: &[&str]| -> Vec<String> {
        ls.iter()
            .map(|l| {
                let mut s = (*l).to_owned();
                for (a, b) in &subs {
                    s = s.replace(a.as_str(), b);
                }
                strip_waited(&s)
            })
            .collect()
    };
    Some((norm(out), norm(err)))
}

/// ` waited=N` at the end of a line removed.
fn strip_waited(s: &str) -> String {
    if let Some(at) = s.rfind(" waited=") {
        let n = &s[at + 8..];
        if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) {
            return s[..at].to_owned();
        }
    }
    s.to_owned()
}

/// Where two line lists first part: the index and both lines (`(end)` past one's end).
#[must_use]
pub fn first_difference(a: &[String], b: &[String]) -> (usize, String, String) {
    let n = a.len().min(b.len());
    let k = (0..n).find(|&x| a[x] != b[x]).unwrap_or(n);
    let get = |v: &[String]| v.get(k).cloned().unwrap_or_else(|| String::from("(end)"));
    (k, get(a), get(b))
}

/// A line quoted as Rust's `Debug` quotes it: in double quotes, its quotes, backslashes and control characters escaped.
fn quoted(s: &str) -> String {
    format!("{s:?}")
}

/// The sections of a snapshot that are not the machine: the scripted user's (`scenario`), which a restored run resumes
/// with its first line met at once (`start::resume_line`), so its own state is not the booted run's. What it did, every
/// checkpoint and key at its step, is in the runs' lines, which are compared.
pub const NOT_MACHINE: [&str; 1] = ["scenario"];

/// The verdict on `ngfxe snapshot diff --json`'s line for two end states: `Ok` when they agree in the header and in
/// every section but [`NOT_MACHINE`]'s; else the parts of the machine that differ, the first one's difference quoted.
///
/// # Errors
///
/// The machine's parts that differ, or a line that is not the command's verdict.
pub fn machine_verdict(json: &str) -> Result<(), String> {
    let v: serde_json::Value =
        serde_json::from_str(json.trim()).map_err(|e| format!("`ngfxe snapshot diff` printed no verdict: {e}"))?;
    if v["equal"] == serde_json::Value::Bool(true) {
        return Ok(());
    }
    let ds = v["differences"]
        .as_array()
        .ok_or("`ngfxe snapshot diff` named no differences")?;
    // a header field has no section: it is the machine's
    let machine: Vec<(&str, &str)> = ds
        .iter()
        .map(|d| {
            (
                d["section"].as_str().unwrap_or("the header"),
                d["text"].as_str().unwrap_or("?"),
            )
        })
        .filter(|(s, _)| !NOT_MACHINE.contains(s))
        .collect();
    let Some((_, first)) = machine.first() else {
        return Ok(());
    };
    let mut parts: Vec<&str> = machine.iter().map(|(s, _)| *s).collect();
    parts.dedup();
    Err(format!(
        "the end states differ in {} part(s) of the machine ({}), the first: {first}",
        parts.len(),
        parts.join(", ")
    ))
}

/// Whether two phases ended in the same machine, as `exe`'s `ngfxe snapshot diff` compares their [`END_STATE`]s
/// ([`machine_verdict`]): the booted run's size when they did.
///
/// # Errors
///
/// Why the machines are not the same, or could not be compared (a run that kept none).
pub fn machine_states(exe: &Path, booted: &Path, restored: &Path) -> Result<u64, String> {
    for (p, who) in [(booted, "booted"), (restored, "restored")] {
        if !p.is_file() {
            return Err(format!("no end state ({who}): {}", p.display()));
        }
    }
    let mut args = vec![String::from("snapshot"), String::from("diff")];
    args.extend([booted, restored].map(|p| p.display().to_string()));
    args.push(String::from("--json"));
    let r = job::run_process(exe, &args)?;
    machine_verdict(r.out.lines().last().unwrap_or_default()).map_err(|why| match r.err.trim().lines().last() {
        Some(last) => format!("{why} ({last})"),
        None => why,
    })?;
    std::fs::metadata(booted)
        .map(|m| m.len())
        .map_err(|e| format!("{}: {e}", booted.display()))
}

/// A run's stderr in two: the notes `ngfxe run` prints on its options before the machine runs (its leading
/// `ngfxe run: ` lines, as `--dsp not given: …`), which a restored run prints too, and what the run printed after.
fn notes_and_rest(err: &[String]) -> (&[String], &[String]) {
    err.split_at(err.iter().take_while(|l| l.starts_with("ngfxe run: ")).count())
}

/// Whether the restored run matches the booted one from its first screen on, and a note. Phase 1's stdout is compared
/// from its first checkpoint's line to the end (every screen, key, NET line and the end-of-run report), its run
/// statistics aside ([`without_statistics`]; the note gives those that differ, [`statistics_beside`]); its stderr's
/// notes on the options must be the booted run's, and the rest the tail of the booted run's (what a detector printed
/// during the boot is in the snapshot maker's). Each later phase boots the NOR the first left and is compared whole,
/// its statistics too. Every phase must end in the same machine: `machine` compares the two runs' [`END_STATE`]s
/// ([`machine_states`] with the `ngfxe` that ran them).
#[must_use]
pub fn same_runs(
    booted: &JobResult,
    restored: &JobResult,
    st: &Start,
    machine: &dyn Fn(&Path, &Path) -> Result<u64, String>,
) -> (bool, String) {
    let (bp, rp) = (&booted.phases, &restored.phases);
    if restored.start.is_none() {
        let why = if restored.why.is_empty() { "?" } else { &restored.why };
        return (
            false,
            format!("the restored run did not start from the snapshot: {why}"),
        );
    }
    if bp.len() != rp.len() || bp.is_empty() {
        return (false, format!("{} phase(s) booted, {} restored", bp.len(), rp.len()));
    }
    let first = st.line.split_whitespace().nth(1).unwrap_or("");
    let (mut n, mut bytes) = (0usize, 0u64);
    let mut beside = String::new();
    for (i, (b, r)) in bp.iter().zip(rp).enumerate() {
        let i = i + 1;
        let f = (i == 1).then_some(first);
        let (tb, tr) = match (run_tail(b, f, st), run_tail(r, f, st)) {
            (Some(tb), Some(tr)) => (tb, tr),
            (tb, _) => {
                let who = if tb.is_none() { "booted" } else { "restored" };
                return (false, format!("phase {i}: {first} was not met ({who})"));
            }
        };
        // phase 1's run statistics count from each run's own start; a later phase's from the same boot
        let ((kb, sb), (kr, sr)) = if i == 1 {
            (without_statistics(&tb.0), without_statistics(&tr.0))
        } else {
            ((tb.0, Vec::new()), (tr.0, Vec::new()))
        };
        if kb != kr {
            let (k, x, y) = first_difference(&kb, &kr);
            return (
                false,
                format!(
                    "phase {i}, stdout line {} from {}: booted {}, restored {}",
                    k + 1,
                    f.unwrap_or("the start"),
                    quoted(&x),
                    quoted(&y)
                ),
            );
        }
        // stderr: the notes on the options alike, then phase 1's the booted run's tail (its boot is the maker's)
        let ((nb, rb), (nr, rr)) = (notes_and_rest(&tb.1), notes_and_rest(&tr.1));
        if nb != nr {
            let (k, x, y) = first_difference(nb, nr);
            return (
                false,
                format!(
                    "phase {i}, stderr's note {} on the options: booted {}, restored {}",
                    k + 1,
                    quoted(&x),
                    quoted(&y)
                ),
            );
        }
        let eb: &[String] = if i == 1 && rr.len() <= rb.len() {
            &rb[rb.len() - rr.len()..]
        } else {
            rb
        };
        if eb != rr {
            let (k, x, y) = first_difference(eb, rr);
            return (
                false,
                format!(
                    "phase {i}, stderr line {}: booted {}, restored {}",
                    nr.len() + k + 1,
                    quoted(&x),
                    quoted(&y)
                ),
            );
        }
        let state = |p: &Parsed| Path::new(&p.dir).join(END_STATE);
        match machine(&state(b), &state(r)) {
            Ok(len) => bytes += len,
            Err(why) => return (false, format!("phase {i}: {why}")),
        }
        if i == 1 {
            beside = statistics_beside(&sb, &sr);
        }
        n += kb.len() + tr.1.len();
    }
    let tail = match (booted.ok, restored.ok) {
        (true, true) => String::from("both pass"),
        (false, false) => format!("both: {}", booted.why.chars().take(70).collect::<String>()),
        (b, r) => format!(
            "booted {}, restored {}",
            if b { "ok" } else { "fails" },
            if r { "ok" } else { "fails" }
        ),
    };
    let mut note = format!(
        "from step {}: {} line(s) the same, {} phase(s) ending in the same machine ({} byte(s)); {tail}",
        commas(st.at),
        commas(n as u64),
        bp.len(),
        commas(bytes)
    );
    if !beside.is_empty() {
        note.push_str(&format!(
            "\nrun statistics, each counted from its run's own start (booted/restored): {beside}"
        ));
    }
    (true, note)
}
