// SPDX-License-Identifier: MPL-2.0

//! A run's output read by the scenario checks ([`parse_run`], [`run_problems`]). The patterns ([`Rules`]) match lines
//! `ngfxe run` prints: change both together.
//!
//! What no screen shows is checked on every run: a watchdog starvation, an ASSERT or an unplanned RESET the landmarks
//! intercept, a boot the power log does not account for, the phase's `log` patterns, the scratch census (touching a UPP
//! block [`ALLOWED`] does not name fails the run), an abort the CPU took, and the tripwire. A phone on another chip
//! ([`of_another_chip`]) prints no watchdog line, boot line or scratch census, so its runs are held to the rest.

use std::collections::BTreeMap;
use std::path::Path;

use regex::Regex;

/// Scratch blocks a run may touch, each with why. Empty: every block the firmware touches has a model, and a run that
/// touches one without fails.
pub const ALLOWED: &[(&str, &str)] = &[];

/// The run's note under a RESET it performs: a mode change the firmware makes by resetting, not a fault.
const PLANNED: &str = "a planned reset";

/// The checks' patterns, compiled once.
#[derive(Debug)]
pub struct Rules {
    scn_evt: Regex,
    scn_fail: Regex,
    scn_result: Regex,
    wdog: Regex,
    boot: Regex,
    /// The reset's own line (the two status registers it reads, by name), which every build prints before that one;
    /// a Series 30 build prints it alone.
    reset: Regex,
    panic: Regex,
    power_off: Regex,
    power_on: Regex,
    trip: Regex,
    aborts: Regex,
    header: Regex,
    row: Regex,
    untouched: Regex,
    unmasked: Regex,
    /// `restored  … at step N`: where a run from a snapshot started.
    pub restored: Regex,
    /// `snapshot  step N -> PATH (step)`: a `--snapshot-at` point written.
    pub snap_point: Regex,
}

impl Default for Rules {
    fn default() -> Self {
        Self::new()
    }
}

impl Rules {
    /// The patterns.
    ///
    /// # Panics
    /// Never: the patterns are fixed and compile.
    #[must_use]
    pub fn new() -> Rules {
        let r = |p: &str| Regex::new(p).unwrap();
        Rules {
            scn_evt: r(r"(?m)^SCN (ok|mark)\s+(\S+) step=(\d+)(?: hash=([0-9A-F]{16}) region=(\S+))?"),
            scn_fail: r(r"(?m)^SCN FAIL\s+(\S+) step=(\d+) hash=([0-9A-F]{16}) region=(\S+) (.*)$"),
            scn_result: r(r"(?m)^SCN result (PASS|FAIL) step=(\d+) checkpoints=(\d+)[ \t]*(.*)$"),
            wdog: r(r"(?m)^uem-wdog\s+armed=(\S+).*?starvations=(\d+)"),
            boot: r(r#"text "HW init done, entering main\(\)\.""#),
            reset: r(r#"text "Reset, \w+\.\w+, \w+\.\w+""#),
            panic: r(r"^(ASSERT|RESET)\s+(.*)$"),
            power_off: r(r"(?m)^power\s+OFF at step (\d+): (.*)$"),
            power_on: r(r"(?m)^power\s+ON\s+at step \d+"),
            trip: r(r"(?m)^tripwire\s+(\d+) of \d+ failing form"),
            aborts: r(r"(?m)^aborts\s+(\d+) data, (\d+) prefetch.*?; the first (.*?)(?:; the last|$)"),
            header: r(
                r"(?m)^upp8m: (\d+) block\(s\), (\d+) modelled, (\d+) scratch; (\d+) scratch access\(es\) in (\d+) block\(s\)",
            ),
            row: r(
                r"(?m)^\s+(\S+)\s+0x([0-9A-Fa-f]{8})\s+r=(\d+)\s+w=(\d+)\s+offsets 0x([0-9A-Fa-f]+)\.\.0x([0-9A-Fa-f]+)\s+first ([RW]) \+0x([0-9A-Fa-f]+) pc=0x([0-9A-Fa-f]{8})",
            ),
            untouched: r(r"(?m)^\s+untouched: (.*)$"),
            unmasked: r(r"(?m)^ctsi: unmasked (.*)$"),
            restored: r(r"(?m)^restored\s+\S.* at step (\d+)"),
            snap_point: r(r"(?m)^snapshot\s+step (\d+) -> (.+?) \(step\)"),
        }
    }
}

fn num(s: &str) -> u64 {
    s.parse().unwrap_or(u64::MAX)
}

/// The catalogue's family of the builds on the UPP, whose runs print the chip's own report.
const REPORTING_FAMILY: &str = "upp";

/// `build` is on another chip than the UPP: its runs print no watchdog line, no boot line and no scratch census
/// ([`Parsed::other_chip`]). A build the catalogue does not hold is held to every check.
#[must_use]
pub fn of_another_chip(build: &str) -> bool {
    ngfxe_catalogue::CATALOGUE
        .families
        .iter()
        .find(|f| f.products.iter().flat_map(|p| p.builds.iter()).any(|b| b.id == build))
        .is_some_and(|f| f.name != REPORTING_FAMILY)
}

/// One `SCN ok` or `SCN mark` line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScnEvent {
    /// `ok` (a checkpoint met) or `mark` (a frame for the eye).
    pub kind: String,
    /// The checkpoint's name.
    pub name: String,
    /// The screen's hash (none for `off`).
    pub hash: Option<String>,
    /// The step.
    pub step: u64,
}

/// A checkpoint that failed (`SCN FAIL`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fail {
    /// Its name.
    pub name: String,
    /// The step.
    pub step: u64,
    /// The screen it saw.
    pub hash: String,
    /// Why.
    pub why: String,
}

/// The `aborts` line: aborts the CPU took (each ran the guest's handler, and the run went on).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Aborts {
    /// Data aborts.
    pub data: u64,
    /// Prefetch aborts.
    pub prefetch: u64,
    /// The first, as printed.
    pub first: String,
}

/// A touched scratch block's census row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// Its base address.
    pub base: u32,
    /// Reads.
    pub r: u64,
    /// Writes.
    pub w: u64,
    /// The lowest offset touched.
    pub lo: u32,
    /// The highest.
    pub hi: u32,
    /// The first access: `R +0x000 pc=0x…`.
    pub first: String,
}

/// The scratch census of one run (`upp8m: …` and the rows under it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Census {
    /// Blocks.
    pub blocks: u64,
    /// Modelled blocks.
    pub modelled: u64,
    /// Scratch blocks.
    pub scratch: u64,
    /// Scratch accesses.
    pub accesses: u64,
    /// Scratch blocks touched, as the header says.
    pub touched_blocks: u64,
    /// The touched blocks' rows.
    pub rows: BTreeMap<String, Row>,
    /// The scratch blocks nobody touched.
    pub untouched: Vec<String>,
}

/// The scratch census of a run's output, or `None` when the report is absent.
#[must_use]
pub fn census(rules: &Rules, out: &str) -> Option<Census> {
    let h = rules.header.captures(out)?;
    let u = rules.untouched.captures(out)?;
    let end = h.get(0).map_or(0, |m| m.end());
    let mut rows = BTreeMap::new();
    for m in rules.row.captures_iter(&out[end..]) {
        let hex = |i: usize| u32::from_str_radix(&m[i], 16).unwrap_or(0);
        rows.insert(
            m[1].to_owned(),
            Row {
                base: hex(2),
                r: num(&m[3]),
                w: num(&m[4]),
                lo: hex(5),
                hi: hex(6),
                first: format!(
                    "{} +0x{} pc=0x{}",
                    &m[7],
                    m[8].to_ascii_uppercase(),
                    m[9].to_ascii_uppercase()
                ),
            },
        );
    }
    let list = u[1].trim();
    let untouched = if list == "(none)" {
        Vec::new()
    } else {
        u[1].split_whitespace().map(str::to_owned).collect()
    };
    Some(Census {
        blocks: num(&h[1]),
        modelled: num(&h[2]),
        scratch: num(&h[3]),
        accesses: num(&h[4]),
        touched_blocks: num(&h[5]),
        rows,
        untouched,
    })
}

/// The findings for one run's census; none is a pass. `allowed` is [`ALLOWED`] unless a test
/// passes its own.
#[must_use]
pub fn judge(name: &str, c: Option<&Census>, allowed: &[(&str, &str)]) -> Vec<String> {
    let Some(c) = c else {
        return vec![format!(
            "{name}: no scratch census in the output (report missing or reshaped -- see ngfxe-node-upp's \
             `write_chipset_report`)"
        )];
    };
    let mut bad = Vec::new();
    let (nr, nu) = (c.rows.len() as u64, c.untouched.len() as u64);
    if nr + nu != c.scratch {
        bad.push(format!(
            "{name}: census does not add up: {nr} touched + {nu} untouched != {} scratch",
            c.scratch
        ));
    }
    if nr != c.touched_blocks {
        bad.push(format!(
            "{name}: {nr} touched row(s) but the header says {}",
            c.touched_blocks
        ));
    }
    for (blk, r) in &c.rows {
        if !allowed.iter().any(|(a, _)| a == blk) {
            bad.push(format!(
                "{name}: UNMODELLED block {blk} (0x{:08X}) touched: r={} w={} offsets 0x{:03X}..0x{:03X}, first {}",
                r.base, r.r, r.w, r.lo, r.hi, r.first
            ));
        }
    }
    let mut allowed_sorted: Vec<&(&str, &str)> = allowed.iter().collect();
    allowed_sorted.sort_unstable();
    for (blk, why) in allowed_sorted {
        if !c.rows.contains_key(*blk) && !c.untouched.iter().any(|u| u == blk) {
            bad.push(format!(
                "{name}: ALLOWED entry {blk} is no longer a scratch block -- remove it from ALLOWED ({why})"
            ));
        }
    }
    bad
}

/// `{source: raised?}` for every CTSI source the firmware unmasked (`*` never raised, `~` a level-high software
/// interrupt), in the line's order; `None` when the line is absent.
#[must_use]
pub fn ctsi_census(rules: &Rules, out: &str) -> Option<Vec<(String, bool)>> {
    let m = rules.unmasked.captures(out)?;
    Some(
        m[1].split_whitespace()
            .map(|t| (t.trim_end_matches(['*', '~']).to_owned(), !t.ends_with('*')))
            .collect(),
    )
}

/// One run's output read ([`parse_run`]), and what the checks fill in after.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Parsed {
    /// The `SCN ok` and `SCN mark` lines.
    pub events: Vec<ScnEvent>,
    /// The checkpoints met: name, hash (none for `off`), step.
    pub checkpoints: Vec<(String, Option<String>, u64)>,
    /// The checkpoint that failed.
    pub fail: Option<Fail>,
    /// `PASS` or `FAIL`.
    pub result: Option<String>,
    /// The result line's reason.
    pub why: String,
    /// The watchdog's starvations.
    pub starvations: Option<u64>,
    /// `HW init done` lines, or the reset's lines of a build that prints no such line: boots.
    pub boots: usize,
    /// ASSERT and unplanned RESET lines.
    pub panics: Vec<String>,
    /// Resets the firmware planned (a mode change).
    pub planned_resets: usize,
    /// Power-ups the run reports.
    pub power_ons: usize,
    /// The switch-off's reason.
    pub power_off: Option<String>,
    /// The tripwire's count.
    pub trip: Option<u64>,
    /// The aborts line.
    pub aborts: Option<Aborts>,
    /// The scratch census (`run_problems` fills it).
    pub scratch: Option<Census>,
    /// The CTSI census (`run_problems` fills it).
    pub ctsi: Option<Vec<(String, bool)>>,
    /// The exit code.
    pub rc: i32,
    /// The phase's directory (its screenshots, `run.txt`).
    pub dir: String,
    /// stdout's lines in `run.txt` (the rest is stderr).
    pub stdout_lines: usize,
    /// The run is a phone's on another chip than the UPP ([`of_another_chip`], set by who knows the build): no
    /// watchdog line, boot line or scratch census is asked for.
    pub other_chip: bool,
}

/// Reads a run's stdout.
#[must_use]
pub fn parse_run(rules: &Rules, out: &str) -> Parsed {
    let mut r = Parsed::default();
    for m in rules.scn_evt.captures_iter(out) {
        r.events.push(ScnEvent {
            kind: m[1].to_owned(),
            name: m[2].to_owned(),
            hash: m.get(4).map(|h| h.as_str().to_owned()),
            step: num(&m[3]),
        });
    }
    r.checkpoints = r
        .events
        .iter()
        .filter(|e| e.kind == "ok")
        .map(|e| (e.name.clone(), e.hash.clone(), e.step))
        .collect();
    let lines: Vec<&str> = out.split('\n').collect();
    for (k, ln) in lines.iter().enumerate() {
        let Some(m) = rules.panic.captures(ln) else { continue };
        let planned = &m[1] == "RESET" && lines.iter().skip(k + 1).take(5).any(|x| x.contains(PLANNED));
        if planned {
            r.planned_resets += 1;
        } else {
            r.panics.push((*ln).to_owned());
        }
    }
    r.boots = match rules.boot.find_iter(out).count() {
        0 => rules.reset.find_iter(out).count(),
        n => n,
    };
    r.power_ons = rules.power_on.find_iter(out).count();
    if let Some(m) = rules.scn_fail.captures(out) {
        r.fail = Some(Fail {
            name: m[1].to_owned(),
            step: num(&m[2]),
            hash: m[3].to_owned(),
            why: m[5].to_owned(),
        });
    }
    if let Some(m) = rules.scn_result.captures(out) {
        r.result = Some(m[1].to_owned());
        r.why = m[4].trim().to_owned();
    }
    if let Some(m) = rules.wdog.captures(out) {
        r.starvations = Some(num(&m[2]));
    }
    if let Some(m) = rules.power_off.captures(out) {
        r.power_off = Some(m[2].trim().to_owned());
    }
    if let Some(m) = rules.trip.captures(out) {
        r.trip = Some(num(&m[1]));
    }
    if let Some(m) = rules.aborts.captures(out) {
        r.aborts = Some(Aborts {
            data: num(&m[1]),
            prefetch: num(&m[2]),
            first: m[3].to_owned(),
        });
    }
    r
}

/// The boots a run should print: the first, one per power-up it reports and one per planned reset. A restored run's
/// first boot was in the run that made the snapshot.
#[must_use]
pub fn expected_boots(pr: &Parsed, restored: bool) -> usize {
    usize::from(!restored) + pr.power_ons + pr.planned_resets
}

/// The exit codes a scenario run may end with: 0, and `ngfxe run`'s failure (a failed scenario; its result line says
/// why).
pub(crate) const RUN_EXITS: [i32; 2] = [0, 1];

/// What is wrong with one run: its exit, its result, and the module's checks of what no screen shows. Fills
/// `pr.scratch` and `pr.ctsi`.
#[must_use]
#[allow(clippy::too_many_arguments)] // every input the checks read, an argument each
pub fn run_problems(
    rules: &Rules,
    label: &str,
    out: &str,
    err: &str,
    pr: &mut Parsed,
    logs: &[Regex],
    pw: &Path,
    restored: bool,
) -> Vec<String> {
    let mut why = Vec::new();
    if !RUN_EXITS.contains(&pr.rc) {
        let last = err.trim().lines().last().unwrap_or("");
        why.push(format!("ngfxe exit {}: {last}", pr.rc));
    }
    if pr.result.as_deref() != Some("PASS") {
        why.push(if pr.why.is_empty() {
            String::from("no scenario result")
        } else {
            pr.why.clone()
        });
        if let Some(f) = &pr.fail {
            why.push(format!(
                "at {}: screen {} ({}); see {}",
                f.name,
                f.hash,
                f.why,
                pw.join(format!("{}.FAIL.png", f.name)).display()
            ));
        }
    }
    match pr.starvations {
        None if pr.other_chip => {}
        None => why.push(String::from("no watchdog report")),
        Some(0) => {}
        Some(n) => why.push(format!("{n} watchdog starvation(s)")),
    }
    if !pr.panics.is_empty() {
        why.push(pr.panics.iter().take(3).cloned().collect::<Vec<_>>().join("; "));
    }
    let want = expected_boots(pr, restored);
    if pr.boots != want && !pr.other_chip {
        why.push(format!(
            "{} boots where the power log accounts for {want} (an unplanned reset?)",
            pr.boots
        ));
    }
    for rx in logs {
        if !rx.is_match(out) {
            let shown = rx.as_str().strip_prefix("(?m)").unwrap_or(rx.as_str());
            why.push(format!("no output line matches '{shown}'"));
        }
    }
    let both = format!("{out}{err}");
    let c = census(rules, &both);
    if c.is_some() || !pr.other_chip {
        why.extend(judge(label, c.as_ref(), ALLOWED));
    }
    pr.scratch = c;
    pr.ctsi = ctsi_census(rules, &both);
    if let Some(a) = &pr.aborts {
        why.push(format!(
            "{} data and {} prefetch abort(s) taken, the first {}; the abort lines are in {}",
            a.data,
            a.prefetch,
            a.first,
            pw.join("run.txt").display()
        ));
    }
    if let Some(t) = pr.trip.filter(|t| *t != 0) {
        why.push(format!(
            "tripwire: {t} CPU form(s) the core fails SingleStepTests on were executed; the TRIPWIRE lines are in {}",
            pw.join("run.txt").display()
        ));
    }
    why
}

/// A job's key, the order results are sorted in: (scenario, build, a `--snapshot-check` twin).
pub type JobKey = (String, String, bool);

/// What every run reached, together: the scratch blocks touched (with the first access) and the unmasked CTSI sources
/// no run raised. `runs`: per job its phases, taken in [`JobKey`] order.
#[must_use]
pub fn census_summary<'a>(runs: impl IntoIterator<Item = (JobKey, &'a [Parsed])>) -> [String; 2] {
    let mut touched: BTreeMap<String, (String, String)> = BTreeMap::new();
    let mut unmasked: BTreeMap<String, usize> = BTreeMap::new();
    let mut raised: Vec<String> = Vec::new();
    let mut n = 0usize;
    let mut all: Vec<(JobKey, &[Parsed])> = runs.into_iter().collect();
    all.sort_by(|a, b| a.0.cmp(&b.0));
    for ((sc, b, _), phases) in all {
        let who = format!("{sc}/{b}");
        for ph in phases {
            n += 1;
            if let Some(c) = &ph.scratch {
                for (blk, row) in &c.rows {
                    touched
                        .entry(blk.clone())
                        .or_insert_with(|| (who.clone(), row.first.clone()));
                }
            }
            for (src, up) in ph.ctsi.iter().flatten() {
                *unmasked.entry(src.clone()).or_insert(0) += 1;
                if *up && !raised.contains(src) {
                    raised.push(src.clone());
                }
            }
        }
    }
    let blocks: Vec<String> = touched
        .iter()
        .map(|(k, (who, first))| {
            let allowed = if ALLOWED.iter().any(|(a, _)| a == k) {
                "allowed"
            } else {
                "NOT ALLOWED"
            };
            format!("{k} ({allowed}; first in {who}, {first})")
        })
        .collect();
    let never: Vec<&str> = unmasked
        .keys()
        .filter(|s| !raised.contains(s))
        .map(String::as_str)
        .collect();
    [
        format!(
            "census   {n} run(s): scratch blocks touched: {}",
            if blocks.is_empty() {
                String::from("none")
            } else {
                blocks.join(", ")
            }
        ),
        format!(
            "census   CTSI: {} source(s) unmasked; never raised in any run: {}",
            unmasked.len(),
            if never.is_empty() {
                String::from("none")
            } else {
                never.join(" ")
            }
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A run that passes and prints none of the UPP's own lines is at fault on a UPP phone and clean on another chip's;
    /// what any run shows is asked of both. No build of the UPP, and none the catalogue does not hold, is on another.
    #[test]
    fn a_run_on_another_chip_owes_none_of_the_upps_lines() {
        let rules = Rules::new();
        let problems = |other_chip: bool, out: &str| {
            let mut pr = parse_run(&rules, out);
            pr.other_chip = other_chip;
            run_problems(&rules, "r", out, "", &mut pr, &[], Path::new("W"), false)
        };
        let passed = "SCN result PASS step=1 checkpoints=0\n";
        let held = problems(false, passed);
        assert!(held.iter().any(|w| w == "no watchdog report"), "{held:?}");
        assert!(held.iter().any(|w| w.starts_with("0 boots")), "{held:?}");
        assert_eq!(problems(true, passed), Vec::<String>::new());
        assert_eq!(problems(true, ""), ["no scenario result"]);
        let starved = format!("{passed}uem-wdog  armed=yes timeout=32s reloads=4 starvations=2  (strict)\n");
        assert_eq!(problems(true, &starved), ["2 watchdog starvation(s)"]);
        let families = ngfxe_catalogue::CATALOGUE.families.iter();
        let mut builds = families
            .filter(|f| f.name == REPORTING_FAMILY)
            .flat_map(|f| f.products.iter())
            .flat_map(|p| p.builds.iter())
            .peekable();
        assert!(builds.peek().is_some() && !builds.any(|b| of_another_chip(b.id)));
        assert!(!of_another_chip("no-such-build"));
    }
}
