// SPDX-License-Identifier: MPL-2.0

//! `--snapshot-check` ([`same_runs`]): a run that starts from a snapshot also boots; the booted run gives the verdict,
//! and the restored one must print the same from its first screen on, line for line.

use std::path::Path;

use super::job::JobResult;
use super::report::Parsed;
use super::start::Start;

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

/// Whether the restored run matches the booted one from its first screen on, and a note. Phase 1's stdout is compared
/// from its first checkpoint's line to the end (every screen, key, NET line and the end-of-run report), and its stderr
/// must be the tail of the booted run's (what a detector printed during the boot is in the snapshot maker's). Each
/// later phase boots the NOR the first left and is compared whole.
#[must_use]
pub fn same_runs(booted: &JobResult, restored: &JobResult, st: &Start) -> (bool, String) {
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
    let mut n = 0usize;
    for (i, (b, r)) in bp.iter().zip(rp).enumerate() {
        let i = i + 1;
        let f = (i == 1).then_some(first);
        let (tb, tr) = (run_tail(b, f, st), run_tail(r, f, st));
        let (Some(tb), Some(tr)) = (tb.as_ref(), tr.as_ref()) else {
            let who = if tb.is_none() { "booted" } else { "restored" };
            return (false, format!("phase {i}: {first} was not met ({who})"));
        };
        if tb.0 != tr.0 {
            let (k, x, y) = first_difference(&tb.0, &tr.0);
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
        let eb: &[String] = if i == 1 && tr.1.len() <= tb.1.len() {
            &tb.1[tb.1.len() - tr.1.len()..]
        } else {
            &tb.1
        };
        if eb != tr.1.as_slice() {
            let (k, x, y) = first_difference(eb, &tr.1);
            return (
                false,
                format!(
                    "phase {i}, stderr line {}: booted {}, restored {}",
                    k + 1,
                    quoted(&x),
                    quoted(&y)
                ),
            );
        }
        n += tb.0.len() + tr.1.len();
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
    (
        true,
        format!(
            "from step {}: {} line(s) the same, {} phase(s); {tail}",
            super::commas(st.at),
            super::commas(n as u64),
            bp.len()
        ),
    )
}
