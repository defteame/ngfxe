// SPDX-License-Identifier: MPL-2.0

//! The five golden checkers, each run as `ngfxe run` in a new process (`cli_runs`) on the corpus's decrypted 04.08 and
//! 06.34 images and read with the checker's rules. The expectations are [`expect`]'s `const`s; the boot-order check's
//! builds, deciding pcs and K addresses are `ngfxe_emu_instruments::trace::boot_order::PROFILES`.
//!
//! `NGFXE_GOLDEN_TRIALS=1` (set by `cargo xtask validate --tier default`) runs them; unset, they are registered
//! ignored. Without the corpus each is skipped. The scratch checker's self-test needs no firmware.

#![allow(clippy::print_stdout)]

use ngfxe_tests::cli_runs;

use std::collections::BTreeMap;
use std::path::Path;

use cli_runs::{Ran, ngfxe};
use ngfxe_emu_instruments::trace::{Dr4t, boot_order};
use ngfxe_scenarios::report::{self, Rules};
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::{self, Checks, Failed, Trial};
use ngfxe_testkit::{Corpus, Root};
use ngfxe_tests::fail;
use regex::Regex;

/// The checkers' expectations, as code.
mod expect {
    /// The corpus images of the golden builds (`PROFILES` of every checker): the golden's key and the image.
    pub(crate) const PROFILES: [(&str, &str); 2] = [
        ("0408", "2-firmware/decrypted/dec_0408.bin"),
        ("0634", "2-firmware/decrypted/dec_0634.bin"),
    ];

    /// The boot guard's fold points: the first instruction, the early MMIO bring-up, the SRAM probe, the mask writes,
    /// past the timer calibration.
    pub(crate) const GUARD_POINTS: &str = "1,100,1000,10000,100000,500000";
    pub(crate) const GUARD_STEPS: u64 = 600_000;

    /// The boot progress's budget; every component of the tuple is "more is better".
    pub(crate) const PROGRESS_STEPS: u64 = 60_000_000;
    /// The tuple's components, in the checker's order.
    pub(crate) const COMPONENTS: [&str; 9] = [
        "steps",
        "osmo_prints",
        "osmo_ports",
        "blocks_touched",
        "dsp_arms",
        "dsp_replies",
        "mdi_posted",
        "mdi_taken",
        "bootrom_reached",
    ];

    /// The scratch census: the boot-progress golden's budget.
    pub(crate) const SCRATCH_STEPS: u64 = 60_000_000;

    /// Idle, then the menu opened and scrolled; each press held the harness default (3 M steps).
    pub(crate) const KEYS: &str = "800M:lsk,900M:down,1000M:down,1100M:down,1200M:up,1300M:down";
    pub(crate) const KEYS_STEPS: u64 = 1_400_000_000;
}

const BOOT_GUARD: &str = include_str!("../golden/boot-guard.json");
const BOOT_PROGRESS: &str = include_str!("../golden/boot-progress.json");
const BOOT_ORDER_FOLDS: &str = include_str!("../golden/boot-order-trace-fold.json");

const SWITCH: &str = "NGFXE_GOLDEN_TRIALS";

/// A trial's lines, printed together when it ends, even on an early failure, so parallel trials' reports stay whole.
#[derive(Default)]
struct Out(Vec<String>);

impl Out {
    fn say(&mut self, line: String) {
        self.0.push(line);
    }
}

impl Drop for Out {
    fn drop(&mut self) {
        println!("{}", self.0.join("\n"));
    }
}

/// The corpus image of each golden profile, or the reason a trial is absent.
fn images() -> Result<Vec<(&'static str, std::path::PathBuf)>, String> {
    let c = match Corpus::open(Root::Corpus) {
        Ok(Some(c)) => c,
        Ok(None) => return Err(String::from("NGFXE_CORPUS")),
        Err(e) => return Err(e.to_string()),
    };
    let mut out = Vec::new();
    for (p, rel) in expect::PROFILES {
        if !c.has(rel) {
            return Err(format!("NGFXE_CORPUS lacks {rel}"));
        }
        out.push((p, c.path(rel)));
    }
    Ok(out)
}

/// `ngfxe run IMAGE ARGS…` in a new process, on the DSP the golden build `prof` (`0408`) was recorded on: the stand-in,
/// not its default.
fn run(prof: &str, image: &Path, extra: &[&str]) -> Result<Ran, Failed> {
    let mut a = vec![String::from("run"), image.display().to_string()];
    a.extend(extra.iter().map(|s| (*s).to_owned()));
    // the golden builds are the RH-20's: their keys name their versions
    a.extend(ngfxe_tests::recorded_dsp(&format!("rh20-{prof}")));
    ngfxe(&a, None).map_err(fail)
}

// ---------------------------------------------------------------------------------------------------------------
// boot guard

/// The `FOLD step=N h=0x…` lines (`NOT REACHED` as `None`), by step.
fn folds(text: &str) -> BTreeMap<u64, Option<String>> {
    let re = Regex::new(r"(?m)^FOLD step=(\d+) (?:h=0x([0-9A-Fa-f]{16})|NOT REACHED)\s*$").unwrap();
    re.captures_iter(text)
        .map(|m| (m[1].parse().unwrap(), m.get(2).map(|h| h.as_str().to_ascii_lowercase())))
        .collect()
}

/// `golden boot-guard`: the register folds at six steps agree run to run (two processes) and with
/// `tests/golden/boot-guard.json`: 6/6 and 6/6 per build, 12/12 in all.
fn boot_guard(images: &[(&str, std::path::PathBuf)], c: &mut Checks) -> Result<(), Failed> {
    let mut o = Out::default();
    let golden: serde_json::Value = serde_json::from_str(BOOT_GUARD).unwrap();
    let mut failures = 0;
    let (mut hh_total, mut hh_same) = (0, 0);
    let steps = expect::GUARD_STEPS.to_string();
    for (prof, img) in images {
        // two separate processes: the failure modes worth catching are invisible to a loop inside one
        let one = || -> Result<BTreeMap<u64, Option<String>>, Failed> {
            let r = run(
                prof,
                img,
                &["--steps", &steps, "--fold-at", expect::GUARD_POINTS, "--quiet"],
            )?;
            let f = folds(&(r.out.clone() + &r.err));
            if f.is_empty() {
                return Err(fail(format!("no FOLD lines from ngfxe\n{}\n{}", r.out, r.err)));
            }
            Ok(f)
        };
        let (a1, a2) = (one()?, one()?);
        let reached: BTreeMap<u64, String> = a1.iter().filter_map(|(k, v)| v.clone().map(|v| (*k, v))).collect();
        let missed: Vec<u64> = a1.iter().filter(|(_, v)| v.is_none()).map(|(k, _)| *k).collect();
        let same = reached
            .iter()
            .filter(|(k, v)| a2.get(k).cloned().flatten().as_ref() == Some(*v))
            .count();
        o.say(format!("=== {prof} ==="));
        o.say(format!(
            "  run-to-run: {same}/{} folds identical across two separate processes",
            reached.len()
        ));
        c.eq(&format!("{prof}: run-to-run"), same, reached.len())?;
        if !missed.is_empty() {
            o.say(format!("  not reached (prove nothing, excluded): {missed:?}"));
        }
        if reached.is_empty() {
            failures += 1;
        }
        let want = golden[*prof]
            .as_object()
            .ok_or_else(|| fail(format!("{prof}: not in the golden")))?;
        for (step, h) in &reached {
            let Some(w) = want.get(&step.to_string()).and_then(serde_json::Value::as_str) else {
                continue;
            };
            hh_total += 1;
            if w == h {
                hh_same += 1;
            } else {
                o.say(format!(
                    "  {prof}: HOST-TO-HOST MISMATCH at step {step}: golden {w}, here {h}"
                ));
                failures += 1;
            }
        }
    }
    o.say(format!("\nhost-to-host: {hh_same}/{hh_total} folds match the golden"));
    o.say(format!(
        "golden boot-guard: {}",
        if failures == 0 {
            String::from("PASS")
        } else {
            format!("{failures} FAILURE(S)")
        }
    ));
    c.eq("host-to-host folds", hh_same, hh_total)?;
    c.eq("host-to-host folds checked", hh_total, 12)?;
    c.eq("failures", failures, 0)
}

// ---------------------------------------------------------------------------------------------------------------
// boot progress

/// The boot-progress tuple of a run's output; a component is 0 when its line is absent, so a lost line reads as a
/// decrease.
fn measure(out: &str) -> BTreeMap<&'static str, u64> {
    let mut t: BTreeMap<&'static str, u64> = expect::COMPONENTS.iter().map(|k| (*k, 0)).collect();
    let num = |s: &str| s.parse::<u64>().unwrap_or(0);
    if let Some(m) = Regex::new(r"(?m)^steps\s+(\d+)").unwrap().captures(out) {
        t.insert("steps", num(&m[1]));
    }
    // only traffic before the guest's own fault report counts; prints, not the two-byte event markers
    let osmo = Regex::new(r"(?m)^OSMO\s+.*?port=0x([0-9A-Fa-f]+)(.*)$").unwrap();
    let bin2 = Regex::new(r"\bbin len=2\b").unwrap();
    let (mut ports, mut prints) = (Vec::new(), 0u64);
    for m in osmo.captures_iter(out) {
        let (port, rest) = (m[1].to_ascii_uppercase(), &m[2]);
        if port == "EC" || rest.contains("\"hw_reset_generate\"") {
            break;
        }
        if !ports.contains(&port) {
            ports.push(port);
        }
        if !bin2.is_match(rest) {
            prints += 1;
        }
    }
    t.insert("osmo_prints", prints);
    t.insert("osmo_ports", ports.len() as u64);
    if let Some(m) = Regex::new(r"(?m)^upp8m: (\d+) block\(s\)").unwrap().captures(out) {
        let total = num(&m[1]);
        let untouched = Regex::new(r"(?m)^\s+untouched: (.*)$")
            .unwrap()
            .captures(out)
            .map_or(0, |u| u[1].split_whitespace().count() as u64);
        t.insert("blocks_touched", total.saturating_sub(untouched));
    }
    if let Some(m) = Regex::new(r"(?m)^dsp-(?:l1|stub): arms=(\d+) replies=(\d+)")
        .unwrap()
        .captures(out)
    {
        t.insert("dsp_arms", num(&m[1]));
        t.insert("dsp_replies", num(&m[2]));
    }
    if let Some(m) = Regex::new(r"(?m)^MDI\s+sent=\d+ drained=\d+ posted=(\d+) taken=(\d+)")
        .unwrap()
        .captures(out)
    {
        t.insert("mdi_posted", num(&m[1]));
        t.insert("mdi_taken", num(&m[2]));
    }
    if let Some(m) = Regex::new(r"(?m)^bootrom: \d+ declared entries, (\d+) undeclared reached")
        .unwrap()
        .captures(out)
    {
        let called = Regex::new(r"calls=[1-9]").unwrap().find_iter(out).count() as u64;
        t.insert("bootrom_reached", called + num(&m[1]));
    }
    t
}

/// The six-way taxonomy (`classify`), most specific first; `prev` the golden tuple.
fn classify(out: &str, tup: &BTreeMap<&str, u64>, prev: Option<&BTreeMap<String, u64>>) -> (String, String) {
    let re = |p: &str| Regex::new(p).unwrap();
    if let Some(m) = re(r"(?m)^(pabt|abort)\s+step (\d+)").captures(out) {
        return (String::from("abort"), format!("cpu {} at step {}", &m[1], &m[2]));
    }
    if let Some(m) = re(r"(?m)^cpu\s+.*\bundef=(\d+)").captures(out)
        && m[1].parse::<u64>().unwrap_or(0) > 0
    {
        return (
            String::from("abort"),
            format!("{} undefined instruction(s) taken", &m[1]),
        );
    }
    if re(r"(?m)^reset\s+step \d+").is_match(out)
        || re(r"(?m)^RESET\s").is_match(out)
        || out.contains("\"hw_reset_generate\"")
    {
        let m = re(r#""\* Error: ([^"]+)""#).captures(out).map(|m| m[1].to_owned());
        let r = re(r"(?m)^reset\s+step \d+: (.*?)(?: --|$)")
            .captures(out)
            .map(|m| m[1].to_owned());
        return (
            String::from("assert"),
            format!(
                "guest reset itself: {}",
                m.or(r).unwrap_or_else(|| String::from("no handler message"))
            ),
        );
    }
    if re(r"(?m)^ASSERT\s|^\s*(?:OSMO.*)?\bassert\b|\bassert\b.*\.c:\d+").is_match(out) {
        let m = re(r"([A-Za-z_0-9]+\.c:\d+)")
            .captures(out)
            .map(|m| format!(" at {}", &m[1]));
        return (String::from("assert"), format!("guest assert{}", m.unwrap_or_default()));
    }
    if let Some(m) = re(r"starvations=(\d+)").captures(out)
        && m[1].parse::<u64>().unwrap_or(0) > 0
    {
        return (String::from("starve"), format!("{} watchdog starvation(s)", &m[1]));
    }
    if re(r"(?m)^flash check .*MISMATCH").is_match(out) || re(r"\bcorrupt").is_match(out) {
        return (String::from("corrupt"), String::from("the flash check's digest moved"));
    }
    // `^unmapped\s+(?!none)(\S.*)$`: the first such line that does not say none
    for m in re(r"(?m)^unmapped\s+(\S.*)$").captures_iter(out) {
        if !m[1].starts_with("none") {
            return (
                String::from("corrupt"),
                format!("unmapped access: {}", m[1].chars().take(60).collect::<String>()),
            );
        }
    }
    if re(r"\[D2[,\]]").is_match(out) {
        let m = re(r"(?m)^POLL (pc=\S+ addr=\S+).*\[D2")
            .captures(out)
            .map(|m| m[1].to_owned());
        return (
            String::from("spin"),
            format!("D2 poll site {}", m.unwrap_or_default()).trim().to_owned(),
        );
    }
    let Some(prev) = prev else {
        return (
            String::from("ok"),
            String::from("no baseline yet -- this run IS the baseline"),
        );
    };
    if expect::COMPONENTS
        .iter()
        .all(|k| tup[k] <= prev.get(*k).copied().unwrap_or(0))
    {
        return (
            String::from("silent-wrong"),
            String::from("budget completed, nothing complained, tuple did not advance"),
        );
    }
    (String::from("ok"), String::from("progress advanced"))
}

/// `golden boot-progress`: the boot-progress tuple of a 60 M-step run never falls below
/// `tests/golden/boot-progress.json` (monotone), and every stop is classified in the six-way taxonomy.
fn boot_progress(images: &[(&str, std::path::PathBuf)], c: &mut Checks) -> Result<(), Failed> {
    let mut o = Out::default();
    let golden: BTreeMap<String, BTreeMap<String, u64>> = serde_json::from_str(BOOT_PROGRESS).unwrap();
    let steps = expect::PROGRESS_STEPS.to_string();
    let mut failures = 0;
    for (prof, img) in images {
        let r = run(prof, img, &["--steps", &steps, "--no-landmarks"])?;
        let out = r.out.clone() + &r.err;
        let prev = golden.get(*prof);
        o.say(format!("=== {prof} ==="));
        // a run that did not finish is not measured
        if r.code != 0 {
            let tail = out
                .trim()
                .lines()
                .last()
                .unwrap_or("(no output)")
                .chars()
                .take(80)
                .collect::<String>();
            o.say(format!(
                "  ngfxe exit {}: the run did not finish -- not measured ({tail})",
                r.code
            ));
            failures += 1;
            continue;
        }
        let tup = measure(&out);
        let (kind, why) = classify(&out, &tup, prev);
        o.say(format!("  stop: {kind:<13} {why}"));
        o.say(format!(
            "  {}",
            expect::COMPONENTS
                .iter()
                .map(|k| format!("{k}={}", tup[k]))
                .collect::<Vec<_>>()
                .join("  ")
        ));
        let Some(prev) = prev else {
            o.say(String::from("  no baseline in the golden"));
            failures += 1;
            continue;
        };
        let drops: Vec<(&str, u64, u64)> = expect::COMPONENTS
            .iter()
            .filter(|k| tup[*k] < prev.get(**k).copied().unwrap_or(0))
            .map(|k| (*k, prev.get(*k).copied().unwrap_or(0), tup[k]))
            .collect();
        c.eq(&format!("{prof}: components that fell"), drops.len(), 0)?;
        if drops.is_empty() {
            let gains: Vec<(&str, u64, u64)> = expect::COMPONENTS
                .iter()
                .filter(|k| tup[*k] > prev.get(**k).copied().unwrap_or(0))
                .map(|k| (*k, prev.get(*k).copied().unwrap_or(0), tup[k]))
                .collect();
            for (k, was, now) in &gains {
                o.say(format!("  advanced    {k}: {was} -> {now}"));
            }
            if gains.is_empty() {
                o.say(String::from("  unchanged"));
            }
        } else {
            failures += 1;
            for (k, was, now) in &drops {
                o.say(format!("  REGRESSION  {k}: {was} -> {now}"));
            }
        }
    }
    o.say(format!(
        "\ngolden boot-progress: {}",
        if failures == 0 { "PASS" } else { "REGRESSION" }
    ));
    c.eq("failures", failures, 0)
}

// ---------------------------------------------------------------------------------------------------------------
// the boot-order check

/// A big-endian guest word of the snapshot's RAM (the `space` section, version 1).
fn snapshot_word(bytes: &[u8], addr: u32) -> Result<Option<u32>, String> {
    let snap = ngfxe_emu_state::d4sn::File::parse(bytes, "the end snapshot").map_err(|e| e.why)?;
    let Some(sec) = snap.section("space") else {
        return Ok(None);
    };
    if sec.version != 1 {
        return Err(format!("space section version {}; this reader knows 1", sec.version));
    }
    let b = snap.payload(sec);
    let take = |off: &mut usize, n: usize| -> Result<u64, String> {
        let s = b.get(*off..*off + n).ok_or("the space section ends early")?;
        *off += n;
        Ok(s.iter().rev().fold(0u64, |a, x| (a << 8) | u64::from(*x)))
    };
    let mut off = 0usize;
    let nreg = take(&mut off, 8)?;
    let addr = u64::from(addr);
    for _ in 0..nreg {
        let (base, size) = (take(&mut off, 8)?, take(&mut off, 8)?);
        let kind = take(&mut off, 1)?;
        // widths, exec_ok (facts), writable, the wait states, the alias offset (a fact)
        for n in [8, 8, 1, 4, 8] {
            take(&mut off, n)?;
        }
        let has = take(&mut off, 1)?;
        if has != 0 {
            let size_n = usize::try_from(size).map_err(|e| e.to_string())?;
            if kind == 1 && base <= addr && addr + 4 <= base + size {
                let p = off + usize::try_from(addr - base).map_err(|e| e.to_string())?;
                let w = b.get(p..p + 4).ok_or("the region ends early")?;
                return Ok(Some(u32::from_be_bytes([w[0], w[1], w[2], w[3]])));
            }
            off += size_n;
        }
    }
    Ok(None)
}

/// `golden boot-order`: the ordered boot trace (12/12 expectations) folds to `tests/golden/boot-order-trace-fold.json`,
/// no decoded assert up to the check's budget, K neither 0, 1 nor 0x20. Runs in a scratch directory, kept when a check
/// fails.
fn boot_order(c: &mut Checks) -> Result<(), Failed> {
    let dir = TempDir::new("trial-boot-order").map_err(fail)?;
    let r = boot_order_in(c, dir.path());
    dir.finish(r)
}

fn boot_order_in(c: &mut Checks, dir: &Path) -> Result<(), Failed> {
    let mut o = Out::default();
    let corpus = Corpus::open(Root::Corpus)
        .map_err(fail)?
        .ok_or_else(|| fail("no corpus"))?;
    let golden: BTreeMap<String, String> = serde_json::from_str(BOOT_ORDER_FOLDS).unwrap();
    let steps = boot_order::STEPS.to_string();
    let assert_line = Regex::new(r"(?m)^ASSERT ").unwrap();
    let mut failures = 0;
    for p in &boot_order::PROFILES {
        let img = corpus.path(p.image);
        let trace = dir.join(format!("boot-order-{}.trace", p.name));
        let snap = dir.join(format!("boot-order-{}.snap", p.name));
        let (t, s) = (trace.display().to_string(), snap.display().to_string());
        let r = run(p.name, &img, &["--steps", &steps, "--trace", &t, "--snapshot-out", &s])?;
        let out = r.out.clone() + &r.err;
        o.say(format!("=== {} ===", p.name));
        // 1. the ordered trace, and its fold
        let bytes = std::fs::read(&trace).map_err(|e| fail(format!("{t}: {e}")))?;
        let tr = Dr4t::read(&bytes).map_err(|e| fail(format!("{t}: {e}")))?;
        let walk = boot_order::check(&tr, p.deciding_pc);
        let [_, summary] = walk.lines(p.name);
        o.say(format!("  {summary}"));
        c.eq(&format!("{}: the ordered expectations met", p.name), walk.failures, 0)?;
        let fold = format!("{:016x}", walk.fold);
        match golden.get(p.name) {
            Some(want) if *want == fold => o.say(format!("  trace fold {fold}  matches the golden")),
            Some(want) => {
                o.say(format!("  FAIL trace fold: {fold}, golden {want}"));
                failures += 1;
            }
            None => {
                o.say(format!("  trace fold {fold}  (no golden recorded)"));
                failures += 1;
            }
        }
        c.eq(&format!("{}: the trace fold", p.name), Some(&fold), golden.get(p.name))?;
        // 2. zero decoded asserts up to the check's budget
        let n_assert = assert_line.find_iter(&out).count();
        o.say(format!("  decoded asserts up to the budget: {n_assert}"));
        c.eq(&format!("{}: decoded asserts", p.name), n_assert, 0)?;
        // 3. K
        let snap_bytes = std::fs::read(&snap).map_err(|e| fail(format!("{s}: {e}")))?;
        match snapshot_word(&snap_bytes, p.k_addr).map_err(fail)? {
            None => {
                o.say(format!("  FAIL: no PDRAM section covering 0x{:08X}", p.k_addr));
                failures += 1;
            }
            Some(k) => {
                let bad = boot_order::K_REFUSED.contains(&k);
                o.say(format!(
                    "  K at 0x{:08X} = {k} (0x{k:X}){}",
                    p.k_addr,
                    if bad {
                        "   FAIL: 0/1/0x20 are the three failure values"
                    } else {
                        ""
                    }
                ));
                c.ok(&format!("{}: K is not 0, 1 or 0x20", p.name), !bad)?;
            }
        }
        if r.code != 0 {
            o.say(format!("  ngfxe exit {}", r.code));
            failures += 1;
        }
    }
    o.say(format!(
        "\ngolden boot-order: {}  (bounded at {} steps)",
        if failures == 0 {
            String::from("PASS")
        } else {
            format!("{failures} FAILURE(S)")
        },
        ngfxe_scenarios::commas(boot_order::STEPS)
    ));
    c.eq("failures", failures, 0)
}

// ---------------------------------------------------------------------------------------------------------------
// scratch

/// `golden scratch`: no golden run touches a scratch block `report::ALLOWED` does not name, and the census adds up.
fn scratch_trial(images: &[(&str, std::path::PathBuf)], c: &mut Checks) -> Result<(), Failed> {
    let mut o = Out::default();
    let rules = Rules::new();
    let steps = expect::SCRATCH_STEPS.to_string();
    let mut failures = 0;
    for (prof, img) in images {
        let r = run(prof, img, &["--steps", &steps, "--no-landmarks"])?;
        let out = r.out.clone() + &r.err;
        let census = report::census(&rules, &out);
        let bad = report::judge(prof, census.as_ref(), report::ALLOWED);
        o.say(format!("=== {prof} ==="));
        if let Some(cs) = &census {
            let touched: Vec<&str> = cs.rows.keys().map(String::as_str).collect();
            o.say(format!(
                "  {} scratch block(s); touched: {}",
                cs.scratch,
                if touched.is_empty() {
                    String::from("none")
                } else {
                    touched.join(", ")
                }
            ));
        }
        for b in &bad {
            o.say(format!("  FAIL {b}"));
        }
        failures += usize::from(!bad.is_empty());
        c.eq(&format!("{prof}: findings"), bad, Vec::<String>::new())?;
    }
    o.say(format!(
        "\ngolden scratch: {}",
        if failures == 0 { "PASS" } else { "FAIL" }
    ));
    c.eq("failures", failures, 0)
}

/// The scratch checker's self-test: each verdict driven once on fixed text, with an allowance of the test's own.
fn scratch_selftest() -> Result<(), Failed> {
    let rules = Rules::new();
    let one: &[(&str, &str)] = &[("DSPMIF", "selftest")];
    let ok_text = "upp8m: 22 block(s), 13 modelled, 9 scratch; 257 scratch access(es) in 1 block(s)\n  DSPMIF    \
                   0x0600B000  r=253    w=4       offsets 0x000..0x004  first R +0x000 pc=0x0134D948\n  untouched: \
                   RHEA CODER SCU RxM MFI BIF GPRSCIP CDMA\n";
    let coder = ok_text
        .replace(
            "  untouched: RHEA CODER",
            "  CODER     0x06010300  r=1      w=0       offsets 0x004..0x004  first R +0x004 pc=0x01234568\n  \
             untouched: RHEA",
        )
        .replace("in 1 block(s)", "in 2 block(s)");
    let clean = "upp8m: 22 block(s), 14 modelled, 8 scratch; 0 scratch access(es) in 0 block(s)\n  untouched: RHEA \
                 CODER SCU RxM MFI BIF GPRSCIP CDMA\n";
    // (what, the census text, the allowance, whether it passes)
    type Case<'a> = (&'a str, String, &'a [(&'a str, &'a str)], bool);
    let cases: [Case<'_>; 7] = [
        ("allowed block only", ok_text.to_owned(), one, true),
        ("an unmodelled block touched", coder, one, false),
        ("allowance gone stale", clean.to_owned(), one, false),
        ("nothing touched, nothing allowed", clean.to_owned(), &[], true),
        ("a block touched, nothing allowed", ok_text.to_owned(), &[], false),
        ("report missing", String::from("steps 60000000\n"), one, false),
        (
            "census does not add up",
            ok_text.replace("9 scratch", "10 scratch"),
            one,
            false,
        ),
    ];
    let mut c = Checks::new("golden scratch: the census rules");
    for (what, text, allowed, pass) in cases {
        let got = report::judge("selftest", report::census(&rules, &text).as_ref(), allowed);
        c.eq(what, got.is_empty(), pass)?;
    }
    c.finish()
}

// ---------------------------------------------------------------------------------------------------------------
// keys

/// `golden keys`: menu scrolling against the idle task's sleep: 6 presses seen, none missed, no starvation, the whole
/// budget run.
fn keys(images: &[(&str, std::path::PathBuf)], c: &mut Checks) -> Result<(), Failed> {
    let mut o = Out::default();
    let want = expect::KEYS.split(',').filter(|k| !k.trim().is_empty()).count() as i64;
    let steps = expect::KEYS_STEPS.to_string();
    let mut failures = 0;
    for (prof, img) in images {
        let r = run(
            prof,
            img,
            &["--steps", &steps, "--keys", expect::KEYS, "--no-landmarks"],
        )?;
        let out = r.out.clone() + &r.err;
        let grab = |p: &str| {
            Regex::new(p).unwrap().captures(&out).map(|m| {
                (1..m.len())
                    .map(|i| m[i].parse::<i64>().unwrap_or(-1))
                    .collect::<Vec<_>>()
            })
        };
        let (seen, missed) = grab(r"(?m)^uif\s+keys seen=(\d+) missed=(\d+)").map_or((-1, -1), |v| (v[0], v[1]));
        let starv = grab(r"starvations=(\d+)").map_or(-1, |v| v[0]);
        let ran = grab(r"(?m)^steps\s+(\d+)").map_or(-1, |v| v[0]);
        let mut bad = Vec::new();
        if r.code != 0 {
            bad.push(format!("exit {}", r.code));
        } else {
            if ran != expect::KEYS_STEPS as i64 {
                bad.push(format!("ran {ran} of {} steps", expect::KEYS_STEPS));
            }
            if seen != want || missed != 0 {
                bad.push(format!("keys seen={seen} missed={missed}, want seen={want} missed=0"));
            }
            if starv != 0 {
                bad.push(format!("watchdog starvations={starv}"));
            }
        }
        o.say(format!(
            "=== {prof} ===  keys seen={seen} missed={missed} of {want}  starvations={starv}"
        ));
        for b in &bad {
            o.say(format!("  FAIL  {b}"));
        }
        failures += usize::from(!bad.is_empty());
        c.eq(&format!("{prof}: findings"), bad, Vec::<String>::new())?;
    }
    o.say(format!("golden keys: {}", if failures == 0 { "ok" } else { "FAILED" }));
    c.eq("failures", failures, 0)
}

// ---------------------------------------------------------------------------------------------------------------

type Body = fn(&[(&str, std::path::PathBuf)], &mut Checks) -> Result<(), Failed>;

fn boot_order_body(_: &[(&str, std::path::PathBuf)], c: &mut Checks) -> Result<(), Failed> {
    boot_order(c)
}

fn main() {
    cli_runs::serve();
    // outside the default tier the firmware trials are registered ignored, their switch in their names
    let on = trial::archive_tier(SWITCH);
    let label = |name: &str| {
        if on {
            name.to_owned()
        } else {
            format!("{name} [default tier: {SWITCH}=1 or --include-ignored]")
        }
    };
    let mut trials = vec![Trial::test("golden scratch: the census rules", scratch_selftest)];
    let found = images();
    let bodies: [(&str, Body); 5] = [
        ("golden boot-guard", boot_guard),
        ("golden boot-progress", boot_progress),
        ("golden boot-order", boot_order_body),
        ("golden scratch", scratch_trial),
        ("golden keys", keys),
    ];
    for (name, body) in bodies {
        trials.push(match &found {
            Err(why) => trial::absent(&label(name), why),
            Ok(imgs) => {
                let imgs = imgs.clone();
                let n = label(name);
                Trial::test(n.clone(), move || {
                    let mut c = Checks::new(&n);
                    body(&imgs, &mut c)?;
                    c.finish()
                })
                .with_kind("NGFXE_CORPUS")
                .with_ignored_flag(!on)
            }
        });
    }
    trial::run(trials);
}
