// SPDX-License-Identifier: MPL-2.0

//! The snapshot plans' table and their command lines, shared by the long tier's trial (`tests/tests/snapshot_plans.rs`,
//! which runs and judges them) and the A/B (`ab --long`, which runs them with two `ngfxe` binaries and compares
//! everything they write). Every run either makes of a plan or a rewind case is built here ([`base_args`],
//! [`run_a_args`], [`run_b_args`], [`rewind_args`]), so a change here moves both. The builds come from the trials'
//! build table (`ngfxe_trial_builds::builds`).

use std::path::{Path, PathBuf};

use ngfxe_scenarios::defs::{self, Defs};

/// The builds the plans run on: the `upp` builds whose row says the plans sample them (`ngfxe_trial_builds::upp`,
/// `snapshot_plans`).
pub fn builds() -> Vec<&'static str> {
    ngfxe_trial_builds::builds()
        .trialled()
        .family("upp")
        .upp_where(|f| f.snapshot_plans)
        .ids()
}

/// A scripted user: the main menu, down, down, up, Exit — a menu scroll without goldens, the idle screen told by the
/// phone's soft keys ([`script_on`]).
pub const MENU_SCRIPT: &str = "screen idle region={softkeys} settle=100M timeout=1500M
key lsk
screen menu-1 new
key down
screen menu-2 new
key down
screen menu-3 new
key up
screen menu-2 new
key rsk
screen idle-again region={softkeys} new
end
";

/// One that fails: a screen that never comes.
pub const FAIL_SCRIPT: &str = "screen never expect=1 settle=10M timeout=120M
end
";

/// The `script` of a plan or a rewind case as `build` runs it: each rectangle it names is the scenarios' definitions'
/// (`defs`, `[regions]`), the build's or its menu set's own where they have one.
///
/// # Errors
///
/// A rectangle the definitions do not have.
pub fn script_on(build: &str, script: &str, defs: &Defs) -> Result<String, String> {
    let menus = defs.build(build).map_or("", |b| b.menus.as_str());
    let lines = defs::expand(script, &defs.regions, menus, build)?;
    Ok(lines.into_iter().map(|l| l + "\n").collect())
}

/// A plan (`Plan`): its budget, its options, its points, the events that must fire, run A's ring, its script.
pub struct Plan {
    /// Its name.
    pub name: &'static str,
    /// Run A's budget.
    pub steps: u64,
    /// The options every run of it takes (`@ZERO_PMM@` and `@SCENARIO@` are the plan's files).
    pub args: &'static [&'static str],
    /// Run A's `--snapshot-at`.
    pub at: &'static str,
    /// The event points that must have fired in run A.
    pub need: &'static [&'static str],
    /// Run A's rewind ring (`--rewind`), which the restored runs lack.
    pub ring: &'static str,
    /// Its scenario script (`@SCENARIO@`), or none.
    pub scenario: &'static str,
}

/// The three plans (`PLANS`).
pub const PLANS: [Plan; 3] = [
    Plan {
        name: "life",
        steps: 900_000_000,
        // the power key held at 550 M switches the phone off; the 3220 and the 5140 take some 170 M steps to (their
        // goodbye), so the key that switches it on again waits until 800 M, after the point the switched-off phone
        // is kept at
        args: &[
            "--call-in",
            "300M:+15550123",
            "--keys",
            "420M:send,550M:power:30M,800M:power:30M",
            "--hangup",
            "480M",
            "--fold-at",
            "150M,450M,850M",
            "--shot-every",
            "10M",
        ],
        at: "dma@100M,250M,call,off,780M",
        need: &["dma", "call", "off"],
        ring: "25M:4",
        scenario: "",
    },
    Plan {
        name: "erase",
        steps: 60_000_000,
        args: &["--pmm", "@ZERO_PMM@", "--shot-every", "5M"],
        at: "nor-erase,nor-erase@25M,45M",
        need: &["nor-erase"],
        ring: "5M:4",
        scenario: "",
    },
    Plan {
        name: "scenario",
        steps: 1_500_000_000,
        args: &["--scenario", "@SCENARIO@", "--shot-every", "10M"],
        at: "300M,339M,350M,420M",
        need: &[],
        ring: "25M:4",
        scenario: MENU_SCRIPT,
    },
];

/// A rewind case (`RewindCase`): a failure, a ring deep enough to evict before it. `rc` is `ngfxe run`'s exit for
/// the failing run (a failed scenario exits 1).
pub struct RewindCase {
    /// Its name.
    pub name: &'static str,
    /// The options every run of it takes.
    pub args: &'static [&'static str],
    /// Run A's ring.
    pub ring: &'static str,
    /// Run A's budget.
    pub steps: u64,
    /// The failing run's exit code.
    pub rc: i32,
    /// What the ring must name (empty: anything).
    pub what: &'static str,
    /// Its scenario script (`@SCENARIO@`), or none.
    pub scenario: &'static str,
}

/// The two rewind cases (`REWIND`).
pub const REWIND: [RewindCase; 2] = [
    RewindCase {
        name: "rewind",
        args: &["--bootrom-legacy"],
        ring: "100K:4",
        steps: 10_000_000,
        rc: 0,
        what: "",
        scenario: "",
    },
    RewindCase {
        name: "rewind-scenario",
        args: &["--scenario", "@SCENARIO@"],
        ring: "20M:4",
        steps: 1_500_000_000,
        rc: 1,
        what: "scenario failed",
        scenario: FAIL_SCRIPT,
    },
];

/// A snapshot point run A took, as its line says: `snapshot  step N -> PATH (WHY)  audio-samples K`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    /// The step.
    pub step: u64,
    /// The file.
    pub path: PathBuf,
    /// Why it was taken (`step`, `dma`, `call`, `off`, `end`, …).
    pub why: String,
}

/// The ring's capture a rewind case's run A wrote at its failure, as its line says: `rewind    WHAT at step N: the
/// ring's oldest capture, step C (D steps before), -> PATH`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Capture {
    /// The failure's step (`N`).
    pub at: u64,
    /// The capture's step (`C`).
    pub cap: u64,
    /// The capture's file.
    pub path: PathBuf,
}

/// A rewind case's run: its name ([`RewindRun::name`]) is its directory's.
#[derive(Copy, Clone, Debug)]
pub enum RewindRun<'a> {
    /// `A`: with the ring, to the failure.
    A,
    /// `C`: without the ring, the same run.
    C,
    /// `B`: the ring's capture, restored in a new process, to the failure.
    B(&'a Capture),
    /// `B2`: as `B`, with a probe armed (`--pc-hist`).
    B2(&'a Capture),
}

impl RewindRun<'_> {
    /// Its name: `A`, `C`, `B`, `B2`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            RewindRun::A => "A",
            RewindRun::C => "C",
            RewindRun::B(_) => "B",
            RewindRun::B2(_) => "B2",
        }
    }
}

fn s(v: &str) -> String {
    v.to_owned()
}

fn p(x: &Path) -> String {
    x.display().to_string()
}

/// `--pmm`'s default base, the RH-20 layout's: where a die with no stamp takes the zeroed PMM.
const PMM_BASE: u32 = 0x01A0_0000;
/// The most of a PMM a plan zeroes.
const ZERO_PMM: usize = 1 << 20;
/// Where the trialled phones' NOR starts.
const NOR_BASE: u32 = 0x0100_0000;

/// Where a plan zeroes a die's PMM.
#[derive(Debug, PartialEq, Eq)]
enum ZeroPmm {
    /// A zeroed PMM laid on the die (`--pmm`): its base (`None`: the default) and its size.
    Laid(Option<u32>, usize),
    /// A copy of the die with these bytes zeroed.
    Copied(std::ops::Range<usize>),
}

/// Where a plan zeroes `die`'s PMM, and how much of it, at most [`ZERO_PMM`] bytes, as the die's stamp (`stamp.json`
/// beside it) says: over the PMM the factory laid (the RH-20 layout's 6 MB PMM at [`PMM_BASE`], the 3220's 16 KB at the
/// top of its flash); where it laid none and left the area to the phone, as on the 8310, in a copy of the die, since
/// `--pmm` lays nothing on an image whose enciphered header names no end. A die with no stamp at [`PMM_BASE`].
fn zero_pmm_for(die: &Path) -> ZeroPmm {
    let hex = |t: &str| u32::from_str_radix(t.strip_prefix("0x")?, 16).ok();
    let stamp = std::fs::read_to_string(die.with_file_name("stamp.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok());
    let laid = stamp.as_ref().and_then(|v| {
        let l = &v["laid"];
        let size = usize::try_from(l["pmm"]["size"].as_u64()?).ok()?;
        Some((hex(l["pmm_base"].as_str()?)?, size))
    });
    // `0x01670000 + 1572864 (containers)`
    let left = stamp.as_ref().and_then(|v| {
        let mut w = v["lay"]["pmm_area"].as_str()?.split(' ');
        let at = usize::try_from(hex(w.next()?)?.checked_sub(NOR_BASE)?).ok()?;
        let size: usize = w.nth(1)?.parse().ok()?;
        Some(at..at + size.min(ZERO_PMM))
    });
    match (laid, left) {
        (Some((base, size)), _) => ZeroPmm::Laid((base != PMM_BASE).then_some(base), size.min(ZERO_PMM)),
        (None, Some(area)) => ZeroPmm::Copied(area),
        (None, None) => ZeroPmm::Laid(None, ZERO_PMM),
    }
}

/// What every run of a plan or a rewind case starts with: `run --flash DIE`, its options `args` with its files written
/// into `dir` and spelled there (`@ZERO_PMM@`: a zeroed PMM, `zero-pmm.bin`, laid as `zero_pmm_for` says, its
/// `--pmm-base` after it where that is not the default, or no `--pmm` and the zeroed copy of the die, `zeroed.nor`, in
/// the die's place; `@SCENARIO@`: its `scenario`, `scenario.scn`), then `recorded` (the DSP the build was recorded on).
///
/// # Errors
///
/// A file that cannot be read or written (the error names it), a die that ends before its stamp's area.
pub fn base_args(
    die: &Path,
    args: &[&str],
    scenario: &str,
    recorded: &[String],
    dir: &Path,
) -> std::io::Result<Vec<String>> {
    let write = |f: &Path, bytes: &[u8]| {
        std::fs::write(f, bytes)
            .map_err(|e| std::io::Error::new(e.kind(), format!("cannot write {}: {e}", f.display())))
    };
    let zero = dir.join("zero-pmm.bin");
    let scn = dir.join("scenario.scn");
    let zeroed = args.contains(&"@ZERO_PMM@").then(|| zero_pmm_for(die));
    let mut flash = die.to_path_buf();
    match &zeroed {
        Some(ZeroPmm::Laid(_, len)) => write(&zero, &vec![0u8; *len])?,
        Some(ZeroPmm::Copied(area)) => {
            let named = |e: &dyn std::fmt::Display| format!("cannot zero the PMM of {}: {e}", die.display());
            let mut image = std::fs::read(die).map_err(|e| std::io::Error::new(e.kind(), named(&e)))?;
            image
                .get_mut(area.clone())
                .ok_or_else(|| std::io::Error::other(named(&"it ends before its area")))?
                .fill(0);
            flash = dir.join("zeroed.nor");
            write(&flash, &image)?;
        }
        None => {}
    }
    if !scenario.is_empty() {
        write(&scn, scenario.as_bytes())?;
    }
    let mut v = vec![s("run"), s("--flash"), p(&flash)];
    for a in args {
        match (*a, &zeroed) {
            ("--pmm" | "@ZERO_PMM@", Some(ZeroPmm::Copied(_))) => {}
            ("@ZERO_PMM@", Some(ZeroPmm::Laid(base, _))) => {
                v.push(p(&zero));
                if let Some(b) = base {
                    v.extend([s("--pmm-base"), format!("0x{b:08X}")]);
                }
            }
            ("@SCENARIO@", _) => v.push(p(&scn)),
            (a, _) => v.push(s(a)),
        }
    }
    v.extend(recorded.iter().cloned());
    Ok(v)
}

/// A plan's run A, its files in `da`: the whole way from `base` ([`base_args`]), a snapshot at each of its points,
/// with a rewind ring the restored runs lack, its screenshots and its sound.
#[must_use]
pub fn run_a_args(plan: &Plan, base: &[String], da: &Path) -> Vec<String> {
    let mut a = base.to_vec();
    if !plan.ring.is_empty() {
        a.extend([s("--rewind"), s(plan.ring), s("--rewind-out"), p(&da.join("rw.snap"))]);
    }
    a.extend([
        s("--steps"),
        plan.steps.to_string(),
        s("--snapshot-at"),
        s(plan.at),
        s("--snapshot-out"),
        p(&da.join("A.snap")),
        s("--screenshot"),
        p(&da.join("s")),
        s("--audio-out"),
        p(&da.join("A.wav")),
    ]);
    a
}

/// A plan's run `B<k>`, its files in `db`: from `base` ([`base_args`]), point `k` of run A's `marks` (its `end` left
/// out) restored in a new process and run to the next point, where it takes a snapshot; the last to the end of run A.
/// A stretch that ends with the phone switching off runs on to the point after (the power-off line says what will
/// switch the phone on again within `--steps`), or to the end.
#[must_use]
pub fn run_b_args(plan: &Plan, base: &[String], marks: &[Mark], k: usize, db: &Path) -> Vec<String> {
    let m = &marks[k];
    let mut cmd = base.to_vec();
    cmd.extend([
        s("--snapshot-in"),
        p(&m.path),
        s("--snapshot-out"),
        p(&db.join("B.snap")),
        s("--screenshot"),
        p(&db.join("s")),
        s("--audio-out"),
        p(&db.join("B.wav")),
    ]);
    match marks.get(k + 1) {
        None => cmd.extend([s("--steps"), (plan.steps - m.step).to_string()]),
        Some(next) => {
            let upto = if next.why == "off" {
                marks.get(k + 2).map_or(plan.steps, |x| x.step + 1)
            } else {
                next.step + 1
            };
            cmd.extend([
                s("--steps"),
                (upto - m.step).to_string(),
                s("--snapshot-at"),
                next.step.to_string(),
            ]);
        }
    }
    cmd
}

/// A rewind case's run `run`, its files in `d`: from `base` ([`base_args`]), `A` and `C` to the case's budget, `B` and
/// `B2` from the capture to the failure; each writes the machine it ends in (`end.snap`).
#[must_use]
pub fn rewind_args(case: &RewindCase, base: &[String], run: RewindRun<'_>, d: &Path) -> Vec<String> {
    let mut v = base.to_vec();
    match run {
        RewindRun::A => v.extend([
            s("--steps"),
            case.steps.to_string(),
            s("--rewind"),
            s(case.ring),
            s("--rewind-out"),
            p(&d.join("rw.snap")),
        ]),
        RewindRun::C => v.extend([s("--steps"), case.steps.to_string()]),
        RewindRun::B(c) | RewindRun::B2(c) => {
            if matches!(run, RewindRun::B2(_)) {
                v.push(s("--pc-hist"));
            }
            v.extend([
                s("--snapshot-in"),
                p(&c.path),
                s("--steps"),
                (c.at.saturating_sub(c.cap) + 1).to_string(),
            ]);
        }
    }
    v.extend([s("--snapshot-out"), p(&d.join("end.snap"))]);
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_testkit::scratch::TempDir;

    /// A command line as one line: `dir` spelled `<dir>`, `/` for the separator.
    fn said(argv: &[String], dir: &Path) -> String {
        let d = p(dir);
        argv.iter()
            .map(|a| a.replace(&d, "<dir>").replace('\\', "/"))
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn plan(name: &str) -> &'static Plan {
        PLANS.iter().find(|x| x.name == name).unwrap()
    }

    fn case(name: &str) -> &'static RewindCase {
        REWIND.iter().find(|x| x.name == name).unwrap()
    }

    /// Run A's points, each with its file in `<dir>/A`.
    fn marks(dir: &Path, points: &[(u64, &str)]) -> Vec<Mark> {
        points
            .iter()
            .map(|&(step, why)| Mark {
                step,
                path: dir.join("A").join(format!("A-{step}.snap")),
                why: s(why),
            })
            .collect()
    }

    /// A restored run's line: `head`, point `from`'s snapshot in, `B<k>`'s files out, then its `stretch`.
    fn restored(head: &str, k: usize, from: u64, stretch: &str) -> String {
        format!(
            "{head} --snapshot-in <dir>/A/A-{from}.snap --snapshot-out <dir>/B{k}/B.snap --screenshot <dir>/B{k}/s \
             --audio-out <dir>/B{k}/B.wav {stretch}"
        )
    }

    /// Every run of every plan and rewind case, as the trial and the A/B have run them: the plans' points, the ring,
    /// the restored runs' stretches (the one that ends in `off` runs on to the point after, or to the end) and the
    /// rewind cases' four runs.
    #[test]
    fn the_runs_command_lines_are_pinned() {
        let t = TempDir::new("plans-argv").unwrap();
        let dir = t.path();
        let die = dir.join("die.img");
        let dsp = [s("--dsp"), s("hle")];
        let da = dir.join("A");
        let b = |k: usize| dir.join(format!("B{k}"));

        // life: a call, the phone off and on again
        let life = plan("life");
        let base = base_args(&die, life.args, life.scenario, &dsp, dir).unwrap();
        let head = "run --flash <dir>/die.img --call-in 300M:+15550123 --keys 420M:send,550M:power:30M,800M:power:30M \
                    --hangup 480M --fold-at 150M,450M,850M --shot-every 10M --dsp hle";
        assert_eq!(said(&base, dir), head);
        assert_eq!(
            said(&run_a_args(life, &base, &da), dir),
            format!(
                "{head} --rewind 25M:4 --rewind-out <dir>/A/rw.snap --steps 900000000 --snapshot-at \
                 dma@100M,250M,call,off,780M --snapshot-out <dir>/A/A.snap --screenshot <dir>/A/s --audio-out \
                 <dir>/A/A.wav"
            )
        );
        let m = marks(
            dir,
            &[
                (100_000_123, "dma"),
                (250_000_000, "step"),
                (300_123_456, "call"),
                (560_000_000, "off"),
                (780_000_000, "step"),
            ],
        );
        for (k, from, stretch) in [
            (0, 100_000_123, "--steps 149999878 --snapshot-at 250000000"),
            (1, 250_000_000, "--steps 50123457 --snapshot-at 300123456"),
            (2, 300_123_456, "--steps 479876545 --snapshot-at 560000000"),
            (3, 560_000_000, "--steps 220000001 --snapshot-at 780000000"),
            (4, 780_000_000, "--steps 120000000"),
        ] {
            assert_eq!(
                said(&run_b_args(life, &base, &m, k, &b(k)), dir),
                restored(head, k, from, stretch),
                "life B{k}"
            );
        }

        // erase: the zeroed PMM written; a stretch to the phone off with no point after runs to the end
        let erase = plan("erase");
        let base = base_args(&die, erase.args, erase.scenario, &dsp, dir).unwrap();
        assert_eq!(std::fs::read(dir.join("zero-pmm.bin")).unwrap(), vec![0u8; 1 << 20]);
        let head = "run --flash <dir>/die.img --pmm <dir>/zero-pmm.bin --shot-every 5M --dsp hle";
        assert_eq!(said(&base, dir), head);
        assert_eq!(
            said(&run_a_args(erase, &base, &da), dir),
            format!(
                "{head} --rewind 5M:4 --rewind-out <dir>/A/rw.snap --steps 60000000 --snapshot-at \
                 nor-erase,nor-erase@25M,45M --snapshot-out <dir>/A/A.snap --screenshot <dir>/A/s --audio-out \
                 <dir>/A/A.wav"
            )
        );
        let m = marks(dir, &[(12_000_000, "nor-erase"), (30_000_000, "off")]);
        assert_eq!(
            said(&run_b_args(erase, &base, &m, 0, &b(0)), dir),
            restored(head, 0, 12_000_000, "--steps 48000000 --snapshot-at 30000000")
        );

        // scenario: the script written, and carried by every run
        let scenario = plan("scenario");
        let base = base_args(&die, scenario.args, scenario.scenario, &[], dir).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("scenario.scn")).unwrap(), MENU_SCRIPT);
        let head = "run --flash <dir>/die.img --scenario <dir>/scenario.scn --shot-every 10M";
        assert_eq!(said(&base, dir), head);
        assert_eq!(
            said(&run_a_args(scenario, &base, &da), dir),
            format!(
                "{head} --rewind 25M:4 --rewind-out <dir>/A/rw.snap --steps 1500000000 --snapshot-at \
                 300M,339M,350M,420M --snapshot-out <dir>/A/A.snap --screenshot <dir>/A/s --audio-out <dir>/A/A.wav"
            )
        );
        let m = marks(dir, &[(300_000_000, "step"), (339_000_000, "step")]);
        assert_eq!(
            said(&run_b_args(scenario, &base, &m, 1, &b(1)), dir),
            restored(head, 1, 339_000_000, "--steps 1161000000")
        );

        // the rewind cases: A with the ring, C without, B and B2 from the capture to the failure
        for (name, head, steps, ring) in [
            (
                "rewind",
                "run --flash <dir>/die.img --bootrom-legacy --dsp hle",
                10_000_000,
                "100K:4",
            ),
            (
                "rewind-scenario",
                "run --flash <dir>/die.img --scenario <dir>/scenario.scn --dsp hle",
                1_500_000_000,
                "20M:4",
            ),
        ] {
            let c = case(name);
            let base = base_args(&die, c.args, c.scenario, &dsp, dir).unwrap();
            assert_eq!(said(&base, dir), head, "{name}");
            let cap = Capture {
                at: 4_200_000,
                cap: 3_900_000,
                path: dir.join("A").join("rw-3900000.snap"),
            };
            let run = |r: RewindRun<'_>| said(&rewind_args(c, &base, r, &dir.join(r.name())), dir);
            assert_eq!(
                run(RewindRun::A),
                format!(
                    "{head} --steps {steps} --rewind {ring} --rewind-out <dir>/A/rw.snap --snapshot-out \
                     <dir>/A/end.snap"
                ),
                "{name} A"
            );
            assert_eq!(
                run(RewindRun::C),
                format!("{head} --steps {steps} --snapshot-out <dir>/C/end.snap"),
                "{name} C"
            );
            assert_eq!(
                run(RewindRun::B(&cap)),
                format!("{head} --snapshot-in <dir>/A/rw-3900000.snap --steps 300001 --snapshot-out <dir>/B/end.snap"),
                "{name} B"
            );
            assert_eq!(
                run(RewindRun::B2(&cap)),
                format!(
                    "{head} --pc-hist --snapshot-in <dir>/A/rw-3900000.snap --steps 300001 --snapshot-out \
                     <dir>/B2/end.snap"
                ),
                "{name} B2"
            );
        }
        assert_eq!(std::fs::read_to_string(dir.join("scenario.scn")).unwrap(), FAIL_SCRIPT);
    }

    /// The menu script looks at each phone's own soft keys: its menu set's rectangle where the set has one (the 8310's 48
    /// rows end higher), else the 128-pixel screens'.
    #[test]
    fn the_menu_script_looks_at_the_phone_s_soft_keys() {
        let d = defs::load_dir(&ngfxe_testkit::corpus::repo_root().join("tests").join("scenarios")).unwrap();
        let mut rects = std::collections::BTreeSet::new();
        for b in builds() {
            let own = format!("softkeys-{}", d.build(b).unwrap().menus);
            let keys = d.regions.get(&own).unwrap_or(&d.regions["softkeys"]);
            rects.insert(keys);
            assert_eq!(
                script_on(b, MENU_SCRIPT, &d).unwrap(),
                MENU_SCRIPT.replace("{softkeys}", keys),
                "{b}"
            );
            assert_eq!(script_on(b, FAIL_SCRIPT, &d).unwrap(), FAIL_SCRIPT, "{b}");
            assert!(script_on(b, "screen a region={nowhere}\n", &d).is_err(), "{b}");
        }
        assert_eq!(rects.len(), 2, "the builds' soft keys: {rects:?}");
    }

    /// The zeroed PMM goes over the PMM a die's stamp says the factory laid, at most 1 MiB of it; the default base is
    /// left unsaid, and a die with no stamp takes the default.
    #[test]
    fn the_zeroed_pmm_goes_over_the_die_s_own() {
        let t = TempDir::new("plans-pmm").unwrap();
        let dir = t.path();
        let erase = plan("erase");
        let die = |name: &str, len: u64, laid: Option<(&str, u64)>| {
            let d = dir.join(name);
            std::fs::create_dir_all(&d).unwrap();
            let f = d.join("final.nor");
            std::fs::File::create(&f).unwrap().set_len(len).unwrap();
            if let Some((base, size)) = laid {
                let stamp = format!(r#"{{"laid": {{"pmm_base": "{base}", "pmm": {{"size": {size}}}}}}}"#);
                std::fs::write(d.join("stamp.json"), stamp).unwrap();
            }
            f
        };
        for (name, len, laid, base, zeroed) in [
            ("default-base", 16 << 20, Some(("0x01A00000", 6_291_456)), None, 1 << 20),
            (
                "top-16k",
                16 << 20,
                Some(("0x01FFC000", 16_384)),
                Some("0x01FFC000"),
                16_384,
            ),
            (
                "top-64k",
                16 << 20,
                Some(("0x01FF0000", 65_536)),
                Some("0x01FF0000"),
                65_536,
            ),
            (
                "small-1536k",
                8 << 20,
                Some(("0x01680000", 1_572_864)),
                Some("0x01680000"),
                1 << 20,
            ),
            (
                "small-16k",
                8 << 20,
                Some(("0x017FC000", 16_384)),
                Some("0x017FC000"),
                16_384,
            ),
            ("unstamped", 8 << 20, None, None, 1 << 20),
        ] {
            let work = dir.join(format!("{name}-work"));
            std::fs::create_dir_all(&work).unwrap();
            let f = die(name, len, laid);
            let argv = base_args(&f, erase.args, erase.scenario, &[], &work).unwrap();
            let at = argv.iter().position(|a| a == "--pmm-base");
            assert_eq!(at.map(|i| argv[i + 1].as_str()), base, "{name}");
            let file = std::fs::metadata(work.join("zero-pmm.bin")).unwrap().len();
            assert_eq!(file, zeroed, "{name}");
        }
    }

    /// Where the factory laid no PMM and left its area to the phone, the plan runs on a copy of the die with the area's
    /// first 1 MiB zeroed and nothing else changed, and lays nothing.
    #[test]
    fn a_pmm_left_to_the_phone_is_zeroed_in_a_copy_of_the_die() {
        let t = TempDir::new("plans-left").unwrap();
        let dir = t.path();
        let die = dir.join("final.nor");
        std::fs::write(&die, vec![0xFF_u8; 8 << 20]).unwrap();
        let stamp = |area: &str| {
            let text = format!(r#"{{"laid": {{"ppm": {{"size": 916772}}}}, "lay": {{"pmm_area": "{area}"}}}}"#);
            std::fs::write(dir.join("stamp.json"), text).unwrap();
        };
        stamp("0x01670000 + 1572864 (containers)");
        let erase = plan("erase");
        let argv = base_args(&die, erase.args, erase.scenario, &[], dir).unwrap();
        assert_eq!(said(&argv, dir), "run --flash <dir>/zeroed.nor --shot-every 5M");
        let copy = std::fs::read(dir.join("zeroed.nor")).unwrap();
        let zeroed: Vec<usize> = (0..copy.len()).filter(|&i| copy[i] != 0xFF).collect();
        assert_eq!((zeroed.first(), zeroed.last()), (Some(&0x67_0000), Some(&0x76_FFFF)));
        assert_eq!((copy.len(), zeroed.len()), (8 << 20, 1 << 20));
        // the other plans run on the die itself
        let life = plan("life");
        let argv = base_args(&die, life.args, life.scenario, &[], dir).unwrap();
        assert!(said(&argv, dir).starts_with("run --flash <dir>/final.nor "));
        // an area past the die's end is an error, not a panic
        stamp("0x017F0000 + 1572864 (containers)");
        assert!(base_args(&die, erase.args, erase.scenario, &[], dir).is_err());
    }
}
