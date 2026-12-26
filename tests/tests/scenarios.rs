// SPDX-License-Identifier: MPL-2.0

//! `ngfxe scenario` without firmware: the runner's own logic and the committed definitions, so a typo in a script fails
//! here, not as a scenario timing out on the phone:
//!
//! - the conveniences (`{region}`, `key*N`, `type`, `repeat`, `use`), and `expect=` on `screen` lines only;
//! - the run report's parse: checkpoints, result, watchdog, boots, panics, aborts, the tripwire, the censuses;
//! - every script parses (`Scenario::parse`, with the board's keys) for each build its scenario names, every phase ends
//!   with `end` or `off`, and every golden hash names a reachable checkpoint;
//! - which runs start from a snapshot of the booted phone, and what `--snapshot-check` compares;
//! - the `--rtc` offset, the camera scene and the recorded word;
//! - each committed shard (`tests/golden/scenarios/`) renders back byte for byte.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ngfxe_emu_script::scenario::{Board, Scenario, ScnView};
use ngfxe_scenarios::defs::{self, Defs, Phase, Status};
use ngfxe_scenarios::golden::Golden;
use ngfxe_scenarios::job::{self, Job, JobResult};
use ngfxe_scenarios::report::{self, Parsed, Rules};
use ngfxe_scenarios::{review, same, shards, start};
use ngfxe_testkit::corpus::repo_root;
use ngfxe_testkit::scratch::TempDir;

/// The committed golden, from its shards.
fn golden() -> Golden {
    shards::load_repo(&repo_root()).unwrap()
}

/// The committed definitions in `tests/scenarios/`.
fn loaded() -> (Defs, Golden) {
    (ngfxe_tests::scn::definitions().unwrap(), golden())
}

/// Every committed definition: `tests/scenarios/`'s and each family's own (`tests/scenarios/<family>/`).
fn every_defs() -> Vec<Defs> {
    let own = ngfxe_tests::scn::families().unwrap().into_iter().map(|(_, d)| d);
    std::iter::once(loaded().0).chain(own).collect()
}

fn regions(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
}

fn strs(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| (*s).to_owned()).collect()
}

// ---------------------------------------------------------------------------------------------------------------
// the conveniences

#[test]
fn the_conveniences_expand_exactly() {
    let r = regions(&[("softkeys", "0,112,128,16")]);
    let got = defs::expand(
        "\n screen idle region={softkeys}   # a comment\n key down*3 hold=3M\n type 2309\n repeat 2\n key lsk\n \
         screen m new\n endrepeat\n end\n",
        &r,
        "",
        "",
    )
    .unwrap();
    assert_eq!(
        got,
        [
            "screen idle region=0,112,128,16",
            "key down hold=3M",
            "key down hold=3M",
            "key down hold=3M",
            "key 2",
            "key 3",
            "key 0",
            "key 9",
            "key lsk",
            "screen m new",
            "key lsk",
            "screen m new",
            "end"
        ]
    );
    // the star and hash keys are spelled out; `type` spells a star
    assert_eq!(
        defs::expand("key star\nkey star*2\ntype 1*2\nkey hash", &r, "", "").unwrap(),
        [
            "key star", "key star", "key star", "key 1", "key star", "key 2", "key hash"
        ]
    );
}

#[test]
fn the_conveniences_refuse_what_the_checker_refuses() {
    let r = regions(&[("softkeys", "0,112,128,16")]);
    for bad in [
        "screen x region={nope}",
        "repeat 2\nrepeat 3\nendrepeat",
        "endrepeat",
        "repeat 2\nkey lsk",
        "type 12a",
        "repeat x",
        "use nothing",
        "use",
    ] {
        assert!(defs::expand(bad, &r, "", "").is_err(), "{bad}");
    }
}

#[test]
fn macros_resolve_by_build_then_ui_then_name() {
    let d = regions(&[
        ("softkeys", "0,112,128,16"),
        ("@clock", "key lsk\nscreen clock region={softkeys}\n"),
        ("@clock-rm37", "key rsk\nuse inner\n"),
        ("@clock-rm37-0310", "key 1\n"),
        ("@inner", "type 12\n"),
        ("@loop", "use loop\n"),
    ]);
    assert_eq!(
        defs::expand("use clock\nend", &d, "rh20", "rh20-0634").unwrap(),
        ["key lsk", "screen clock region=0,112,128,16", "end"]
    );
    assert_eq!(
        defs::expand("use clock", &d, "rm37", "rm37-0410").unwrap(),
        ["key rsk", "key 1", "key 2"]
    );
    assert_eq!(defs::expand("use clock", &d, "rm37", "rm37-0310").unwrap(), ["key 1"]);
    assert!(defs::expand("use loop", &d, "", "").is_err(), "no endless recursion");
}

#[test]
fn expect_goes_on_screens_only() {
    let lines = strs(&[
        "screen a",
        "mark a",
        "key lsk",
        "screen b new",
        "screen a",
        "screen _c new",
    ]);
    let golden = BTreeMap::from([
        (String::from("a"), strs(&["00000000000000AA", "00000000000000BB"])),
        (String::from("_c"), strs(&["00000000000000CC"])),
    ]);
    let (got, missing) = defs::with_expect(&lines, &golden);
    assert_eq!(got[0], "screen a expect=00000000000000AA,00000000000000BB");
    assert_eq!(got[1], "mark a");
    assert_eq!(got[3], "screen b new");
    assert_eq!(got[4], got[0]);
    assert_eq!(got[5], "screen _c new", "unpinned: never an expect");
    assert_eq!(missing, ["b"]);
    let (seen, bad) = defs::consistent(&[
        (1, String::from("_c"), String::from("1")),
        (1, String::from("_c"), String::from("2")),
    ]);
    assert!(seen.is_empty() && bad.is_empty());
}

#[test]
fn a_run_names_a_screen_once() {
    let cps: Vec<(usize, String, String)> = [(1, "a", "1"), (1, "b", "2"), (2, "a", "1"), (2, "b", "3")]
        .iter()
        .map(|(p, n, h)| (*p, (*n).to_owned(), (*h).to_owned()))
        .collect();
    let (seen, bad) = defs::consistent(&cps);
    assert_eq!(
        seen,
        BTreeMap::from([
            (String::from("a"), String::from("1")),
            (String::from("b"), String::from("2"))
        ])
    );
    assert_eq!(bad, ["b"]);
}

// ---------------------------------------------------------------------------------------------------------------
// the report

const OUT: &str = "watchdog  strict -- a starvation latches power off
OSMO ts=337346 port=0xEF ch=(unbound)(0) text \"HW init done, entering main().\"
SCN ok     idle step=338952192 hash=5E0FDF4BCF8F7741 region=0,112,128,16 waited=338690048
SCN key    lsk step=338952192 down
SCN mark   playing step=400000000 hash=0123456789ABCDEF region=0,0,128,128
SCN ok     menu-1 step=371195904 hash=94C388DD971C6659 region=0,0,128,128 waited=26214400
SCN FAIL   menu-2 step=971195904 hash=94C388DD971C6659 region=0,0,128,128 timeout: the screen never settled on a new view
SCN result FAIL step=971195904 checkpoints=2  checkpoint menu-2 timed out
power     OFF at step 1148034301: the firmware wrote WDR = 0 (hw_uem_poweroff) -- the run ends here
SCN ok     off step=1148034301
steps     971195904
uem-wdog  armed=yes timeout=32s reloads=4 starvations=0  (strict)
ASSERT   foo.c:12: bad
";

#[test]
fn the_report_is_read_as_the_checker_reads_it() {
    let rules = Rules::new();
    let r = report::parse_run(&rules, OUT);
    let cps: Vec<(&str, Option<&str>)> = r.checkpoints.iter().map(|c| (c.0.as_str(), c.1.as_deref())).collect();
    assert_eq!(
        cps,
        [
            ("idle", Some("5E0FDF4BCF8F7741")),
            ("menu-1", Some("94C388DD971C6659")),
            ("off", None)
        ]
    );
    assert_eq!(
        (r.events[1].kind.as_str(), r.events[1].name.as_str()),
        ("mark", "playing")
    );
    assert_eq!(r.result.as_deref(), Some("FAIL"));
    assert!(r.why.contains("menu-2 timed out"));
    assert_eq!(r.fail.as_ref().unwrap().name, "menu-2");
    assert_eq!(r.starvations, Some(0));
    assert_eq!(r.boots, 1);
    assert_eq!(r.panics, ["ASSERT   foo.c:12: bad"]);
    assert!(r.power_off.as_deref().unwrap().contains("hw_uem_poweroff"));
    assert_eq!(r.trip, None, "a report without the line: not known");
}

#[test]
fn the_tripwire_and_the_aborts() {
    let rules = Rules::new();
    let clean = "tripwire  0 of 14 failing form(s) executed  (checked 9 ARM, 3 Thumb; 1 Thumb MUL, the C flag it left \
                 read 0 time(s))\n";
    assert_eq!(report::parse_run(&rules, &format!("{OUT}{clean}")).trip, Some(0));
    let hit = clean.replace("  0 of", "  2 of") + "  TRIPWIRE swp x1  first at pc=0x00001000 0xE1001091 step 5\n";
    assert_eq!(report::parse_run(&rules, &format!("{OUT}{hit}")).trip, Some(2));
    assert!(report::parse_run(&rules, OUT).aborts.is_none());
    let one = "aborts    1 data, 0 prefetch, each taken into the guest's vector; the first at step 50000000: read \
               0x0138D008 at pc 0x0138CF34 (injected by --abort-at [debug])\n";
    let a = report::parse_run(&rules, &format!("{OUT}{one}")).aborts.unwrap();
    assert_eq!((a.data, a.prefetch), (1, 0));
    assert!(a.first.contains("at step 50000000: read 0x0138D008"));
    let many = "aborts    19418 data, 2 prefetch, each taken into the guest's vector; the first at step 5: read \
                0x0A000000 at pc 0x01000000 (no memory or chip select decodes it (MIf source [U])); the last at step \
                9: write 0xFFFFFFF8 at pc 0x013E64B0 (no memory or chip select decodes it (MIf source [U]))\n";
    let a = report::parse_run(&rules, &format!("{OUT}{many}")).aborts.unwrap();
    assert_eq!((a.data, a.prefetch), (19418, 2));
    assert!(a.first.starts_with("at step 5: read 0x0A000000"));
    assert!(!a.first.contains("the last"));
}

#[test]
fn the_result_line_keeps_to_its_line() {
    let rules = Rules::new();
    let r = report::parse_run(
        &rules,
        "SCN result PASS step=5 checkpoints=2\noutputs   display light on\n",
    );
    assert_eq!((r.result.as_deref(), r.why.as_str()), (Some("PASS"), ""));
    let r = report::parse_run(
        &rules,
        "SCN result FAIL step=5 checkpoints=2  checkpoint x timed out\nnext\n",
    );
    assert_eq!(r.why, "checkpoint x timed out");
}

#[test]
fn planned_resets_and_boots() {
    let rules = Rules::new();
    let out = "OSMO ts=337493 port=0xEF ch=(unbound)(0) text \"HW init done, entering main().\"
power     OFF at step 884506295: the firmware wrote WDR = 0 (hw_uem_poweroff) -- off until the RTC alarm at step 2158000000
power     ON  at step 2164253000: the RTC alarm -- PURX released after the 240.5 ms power-up sequence; the phone boots
OSMO ts=2164590493 port=0xEF ch=(unbound)(0) text \"HW init done, entering main().\"
RESET    reason 0x0C PRODUCTION_RESET (the MTC's restart into a saved mode)
         step 3622279615  pc 0x0134CF3C  lr 0x0138D095  sp 0x000A4624  cpsr 0x0000003F
         r0 0x0000000C  r1 0x00063E64  r2 0x00063D9C
         a planned reset (a mode change the firmware makes by resetting): the machine performs it and the run goes on
OSMO ts=3622749319 port=0xEF ch=(unbound)(0) text \"HW init done, entering main().\"
RESET    reason 0x0D PANIC
         step 1  pc 0x0134CF3C  lr 0x0  sp 0x0  cpsr 0x0
";
    let r = report::parse_run(&rules, out);
    assert_eq!(r.planned_resets, 1);
    assert_eq!(r.panics, ["RESET    reason 0x0D PANIC"], "unplanned");
    assert_eq!(r.power_ons, 1);
    assert_eq!(r.boots, 3);
    assert_eq!(report::expected_boots(&r, false), 3);
    let r2 = report::parse_run(&rules, &format!("{out}OSMO text \"HW init done, entering main().\"\n"));
    assert_ne!(r2.boots, report::expected_boots(&r2, false), "one too many");
    // the reset's line comes before each of them; a Series 30 build prints it alone
    let reset = "OSMO ts=2218 port=0xEF ch=(unbound)(0) text \"Reset, ctsi.CTSIARR, uem.UEMStatusR\"\n";
    assert_eq!(report::parse_run(&rules, &format!("{reset}{out}")).boots, 3);
    assert_eq!(report::parse_run(&rules, &reset.repeat(2)).boots, 2);
    // the first boot happened in the run that made the snapshot
    let pr = Parsed {
        power_ons: 1,
        planned_resets: 1,
        ..Parsed::default()
    };
    assert_eq!(report::expected_boots(&pr, false), 3);
    assert_eq!(report::expected_boots(&pr, true), 2);
}

#[test]
fn the_ctsi_and_scratch_censuses() {
    let rules = Rules::new();
    let out = "ctsi: unmasked fiq:0x009 fiq:0x00B* 0x402~ 0x407 0x42F*
upp8m: 22 block(s), 13 modelled, 9 scratch; 418 scratch access(es) in 1 block(s)
  DSPMIF    0x0600B000  r=412    w=6       offsets 0x000..0x004  first R +0x000 pc=0x0134D948
  untouched: RHEA CODER SCU RxM MFI BIF GPRSCIP CDMA
";
    let c = report::ctsi_census(&rules, out).unwrap();
    assert_eq!(
        c,
        [
            (String::from("fiq:0x009"), true),
            (String::from("fiq:0x00B"), false),
            (String::from("0x402"), true),
            (String::from("0x407"), true),
            (String::from("0x42F"), false)
        ]
    );
    assert!(report::ctsi_census(&rules, "nothing").is_none());
    let census = report::census(&rules, out);
    let a = Parsed {
        ctsi: Some(c),
        scratch: census.clone(),
        ..Parsed::default()
    };
    let b = Parsed {
        ctsi: Some(vec![(String::from("0x42F"), true), (String::from("fiq:0x00B"), false)]),
        ..Parsed::default()
    };
    let twin = Parsed::default();
    let runs: Vec<(report::JobKey, &[Parsed])> = vec![
        (
            (String::from("call-mt"), String::from("b1"), false),
            std::slice::from_ref(&a),
        ),
        (
            (String::from("sms-in"), String::from("b1"), false),
            std::slice::from_ref(&b),
        ),
        (
            (String::from("sms-in"), String::from("b1"), true),
            std::slice::from_ref(&twin),
        ),
    ];
    // DSPMIF is modelled and ALLOWED is empty: a touched scratch block fails
    let lines = report::census_summary(runs);
    assert!(
        lines[0].contains("DSPMIF (NOT ALLOWED; first in call-mt/b1, R +0x000 pc=0x0134D948)"),
        "{}",
        lines[0]
    );
    assert!(
        report::judge("x", census.as_ref(), report::ALLOWED)
            .iter()
            .any(|f| f.contains("UNMODELLED block DSPMIF"))
    );
    assert!(report::judge("x", census.as_ref(), &[("DSPMIF", "the test's allowance")]).is_empty());
    assert!(lines[1].ends_with("never raised in any run: fiq:0x00B"), "{}", lines[1]);
}

// ---------------------------------------------------------------------------------------------------------------
// the starts

/// A start reads a world event's step with the parser `ngfxe run` uses, which reads nine fraction digits.
#[test]
fn step_counts_are_read_as_ngfxe_run_reads_them() {
    let step = |s: &str| start::split(&strs(&["--hangup", s])).map(|(_, times)| times);
    for (s, v) in [
        ("800M", 800_000_000),
        ("1.5G", 1_500_000_000),
        ("40K", 40_000),
        ("0x100", 256),
        ("421080000", 421_080_000),
        ("0.25K", 250),
        // the tenth fraction digit is not read
        ("1.0000000009G", 1_000_000_000),
    ] {
        assert_eq!(step(s), Some(vec![v]), "{s}");
        assert_eq!(
            ngfxe_emu_spec::count::parse_count_all(s),
            Some(v),
            "{s}: as `ngfxe run` reads it"
        );
    }
    for s in ["8OOM", "", "M", "1.5.2G", "-5"] {
        assert_eq!(step(s), None, "{s}");
    }
}

#[test]
fn a_starts_options() {
    assert_eq!(start::split(&[]), Some((vec![], vec![])));
    // world events: their steps, for the check that they come after the start
    assert_eq!(
        start::split(&strs(&["--call-in", "800M:+15551234", "--hangup", "1300M"])),
        Some((vec![], vec![800_000_000, 1_300_000_000]))
    );
    assert_eq!(
        start::split(&strs(&["--sms-in", "800M:+15551234:Hello from the host"])),
        Some((vec![], vec![800_000_000]))
    );
    // what the machine is built with: part of the start's key
    assert_eq!(
        start::split(&strs(&["--camera", "{scene}"])),
        Some((strs(&["--camera", "{scene}"]), vec![]))
    );
    assert_eq!(
        start::split(&strs(&["--sim", "pin:1234", "--no-osmo"])),
        Some((strs(&["--sim", "pin:1234", "--no-osmo"]), vec![]))
    );
    // what the run writes is not the machine
    assert_eq!(
        start::split(&strs(&["--nor-out", "{work}/nor.bin"])),
        Some((vec![], vec![]))
    );
    // what the boot reads, the job's own files, an unknown option: boot
    for bad in [
        strs(&["--rtc", "{work}/rtc.txt"]),
        strs(&["--keys", "250M:lsk"]),
        strs(&["--sim", "{work}/s"]),
        strs(&["--call-in"]),
        strs(&["--call-in", "soon:+1"]),
        strs(&["--frobnicate", "1"]),
    ] {
        assert_eq!(start::split(&bad), None, "{bad:?}");
    }
}

#[test]
fn the_first_line_resumed() {
    assert_eq!(
        start::resume_line("screen idle region=0,112,128,16 settle=100M timeout=1500M expect=AB"),
        "screen idle region=0,112,128,16 timeout=1500M expect=AB settle=0"
    );
    assert_eq!(start::resume_line("screen x"), "screen x settle=0");
}

fn job(d: &Defs, g: &Golden, name: &str, build: &str, record: bool, boot: bool) -> Job {
    let si = d.scenarios.iter().position(|s| s.name == name).unwrap();
    Job {
        scenario: si,
        build: build.to_owned(),
        status: Status::Passing,
        why: String::new(),
        work: PathBuf::from("w"),
        record,
        golden: g.for_run(&d.scenarios[si], build),
        boot,
        end_state: false,
    }
}

#[test]
fn which_runs_start_from_the_booted_phone() {
    let (d, g) = loaded();
    let ident = start::Ident {
        ngfxe: "e".repeat(64),
        die: "d".repeat(64),
    };
    let at = |name: &str, b: &str, record: bool, boot: bool, root: &str| {
        start::start_of(&d, &job(&d, &g, name, b, record, boot), Path::new(root), &ident)
    };
    let (a, b) = (
        at("menu-scroll", "rh20-0408", false, false, "starts").unwrap(),
        at("power-off", "rh20-0408", false, false, "starts").unwrap(),
    );
    assert_eq!(a.key, b.key, "the same first line, the same machine");
    assert!(a.line.starts_with("screen idle ") && a.line.contains("expect="));
    assert_ne!(
        at("menu-scroll", "rm37-0310", false, false, "starts").unwrap().key,
        a.key,
        "another build"
    );
    assert_ne!(
        at("menu-scroll", "rh20-0408", true, false, "starts").unwrap().key,
        a.key,
        "no expect="
    );
    assert!(
        at("call-in", "rh20-0408", false, false, "starts").is_some(),
        "its call comes after the idle"
    );
    assert!(
        at("settings-persist", "rh20-0408", false, false, "starts").is_some(),
        "phase 1; phase 2 boots its NOR"
    );
    for name in ["boot-idle", "pin-at-boot", "rtc-clock"] {
        assert!(
            at(name, "rh20-0408", false, false, "starts").is_none(),
            "{name}: plain; boot = true; --rtc"
        );
    }
    assert!(at("menu-scroll", "rh20-0408", false, true, "starts").is_none());
    // a camera run's machine is another machine, and the scene's path is part of it
    let cam = at("camera", "rh20-0408", false, false, "starts").unwrap();
    assert_ne!(cam.key, a.key);
    assert_eq!(cam.scene, Path::new("starts").join("scene.ppm"));
    assert_ne!(
        at("camera", "rh20-0408", false, false, "elsewhere").unwrap().key,
        cam.key
    );
    assert_eq!(
        at("menu-scroll", "rh20-0408", false, false, "elsewhere").unwrap().key,
        a.key,
        "no scene: the path is not in it"
    );
}

/// A run of a `--snapshot-check` pair in `d/<name>`, from its phases' stdout, stderr and end state (the machine it
/// ended in, when it kept one): its `run.txt` files as a job writes them. A name starting with `r` is the run restored
/// at step 337.
fn pair_run(d: &Path, name: &str, phases: &[(&str, &str, Option<&[u8]>)]) -> JobResult {
    let phases = phases
        .iter()
        .enumerate()
        .map(|(i, (out, err, state))| {
            let pw = d.join(name).join(format!("phase{}", i + 1));
            std::fs::create_dir_all(&pw).unwrap();
            std::fs::write(pw.join("run.txt"), format!("ngfxe ...\n{out}{err}")).unwrap();
            if let Some(state) = state {
                std::fs::write(pw.join(job::END_STATE), state).unwrap();
            }
            Parsed {
                dir: pw.display().to_string(),
                stdout_lines: out.lines().count(),
                ..Parsed::default()
            }
        })
        .collect();
    JobResult {
        phases,
        ok: true,
        start: name.starts_with('r').then_some(337),
        ..JobResult::default()
    }
}

/// The tests' stand-in for the end states' compare (`same::machine_states`, which runs `ngfxe snapshot diff`): the two
/// files byte for byte, the booted run's size when they agree.
fn by_bytes(booted: &Path, restored: &Path) -> Result<u64, String> {
    let read = |p: &Path, who: &str| std::fs::read(p).map_err(|e| format!("no end state ({who}): {e}"));
    let (b, r) = (read(booted, "booted")?, read(restored, "restored")?);
    if b == r {
        Ok(b.len() as u64)
    } else {
        Err(String::from("the end states differ"))
    }
}

/// The start a pair's restored run took: the idle screen, met at step 338.
fn pair_start(d: &Path) -> start::Start {
    start::Start {
        key: String::from("k"),
        build: String::from("b"),
        line: String::from("screen idle"),
        dir: d.to_path_buf(),
        scene: d.join("scene.ppm"),
        at: 338,
        step: 337,
        ..start::Start::default()
    }
}

#[test]
fn a_restored_run_is_the_booted_one() {
    let boot_out = "OSMO boot\nSCN ok     idle step=338 hash=AB region=0,0,1,1 waited=300\nSCN key    lsk step=338 \
                    down\nSCN result PASS step=400 checkpoints=1\nsteps     400\n";
    let rest_out = "restored  s.snap at step 337\nSCN ok     idle step=338 hash=AB region=0,0,1,1 waited=0\nSCN key    \
                    lsk step=338 down\nSCN result PASS step=400 checkpoints=1\nsteps     400\n";
    let scratch = TempDir::new("scenarios-same").expect("a scratch directory");
    let d = scratch.path();
    let st = pair_start(d);
    let phone: Option<&[u8]> = Some(b"phone");
    let booted = pair_run(d, "b", &[(boot_out, "POLL boot-time\nlate line\n", phone)]);
    let (same_run, note) = same::same_runs(
        &booted,
        &pair_run(d, "r1", &[(rest_out, "late line\n", phone)]),
        &st,
        &by_bytes,
    );
    assert!(same_run, "{note}");
    let (same_run, note) = same::same_runs(
        &booted,
        &pair_run(
            d,
            "r2",
            &[(rest_out.replace("400\n", "401\n").as_str(), "late line\n", phone)],
        ),
        &st,
        &by_bytes,
    );
    assert!(!same_run);
    assert!(note.contains("stdout line"), "{note}");
    let (same_run, note) = same::same_runs(
        &booted,
        &pair_run(d, "r3", &[(rest_out, "other line\n", phone)]),
        &st,
        &by_bytes,
    );
    assert!(!same_run);
    assert!(note.contains("stderr line"), "{note}");
    let unstarted = JobResult {
        start: None,
        ..pair_run(d, "r4", &[(rest_out, "", phone)])
    };
    assert!(!same::same_runs(&booted, &unstarted, &st, &by_bytes).0);
}

/// The end of a run's report in LLE mode: the Lead3's line with `rates` rate changes, `idles` idles (and wakes), the
/// first at step `first`, its release's and the rings' steps (`-`: none in the run; one release where there is a
/// step), the MDI tap's records and the cell's last uplink: the run statistics, each counted from the run's start.
/// The rest is the machine's: the Lead3's pc, gate, instructions, cycles and rate, the uplink's counts.
fn lle_report(rates: u32, idles: u32, first: &str, (released, rings): (&str, &str), m2d: u32, last: &str) -> String {
    format!(
        "lead3     pc 0x425139, gate GateReasons(idle); 100834172 instruction(s), 156282651 cycle(s) at 18/1 master \
         tick(s) a cycle ({rates} rate change(s)); {} release(s), 0 hold(s), 0 reset pulse(s), {idles} idle(s) (first \
         at step {first}, last at step 399), {idles} wake(s), 0 stop(s)\n\
         lead3     released at step {released}; the rings ready (SSSR bit 0) at step {rings}\n\
         mdi.tap   the DSP took {m2d} m2d record(s) and posted {m2d} d2m; 0 wipe(s), 0 desync(s)\n\
         mfi.cell  the uplink: 41 burst(s) to the network's receiver; 41 heard, 0 lost; 1 access burst(s) to the RACH \
         (0 of 11 bits, 0 of another colour), 10 block(s) taken, 0 failed their check; the last: {last}\n",
        u32::from(released != "-")
    )
}

#[test]
fn a_restored_run_counts_its_statistics_from_the_restore() {
    let scratch = TempDir::new("scenarios-statistics").expect("a scratch directory");
    let d = scratch.path();
    let st = pair_start(d);
    let screens = |waited: u32| {
        format!(
            "SCN ok     idle step=338 hash=AB region=0,0,1,1 waited={waited}\nSCN result PASS step=400 \
             checkpoints=1\nsteps     400\n"
        )
    };
    let boot_out = format!(
        "OSMO boot\n{}{}",
        screens(300),
        lle_report(4, 1000, "20", ("12", "12"), 85, "Some(Heard { frame: 1650 })")
    );
    let rest_out = format!(
        "restored  s.snap at step 337\n{}{}",
        screens(0),
        lle_report(1, 90, "338", ("-", "338"), 21, "None")
    );
    // stderr: the note on the options each run prints first, a detector's line in the boot alone, then the same line
    let lle = "ngfxe run: --dsp not given: upp.dsp runs lle (the rule for every RH-19 build that states no default of \
               its own)\n";
    let (boot_err, rest_err) = (
        format!("{lle}[L1c] in the boot\n[L1c] late\n"),
        format!("{lle}[L1c] late\n"),
    );
    let phone: Option<&[u8]> = Some(b"phone");
    let booted = pair_run(d, "b", &[(boot_out.as_str(), boot_err.as_str(), phone)]);
    // the same machine: the statistics are left out of the compare, and reported beside
    let (same_run, note) = same::same_runs(
        &booted,
        &pair_run(d, "r1", &[(rest_out.as_str(), rest_err.as_str(), phone)]),
        &st,
        &by_bytes,
    );
    assert!(same_run, "{note}");
    for beside in [
        "lead3 rate changes 4/1, releases 1/0, idles 1000/90, first idle at step 20/338, wakes 1000/90, released at \
         step 12/-, rings ready at step 12/338; mdi.tap m2d records 85/21, d2m 85/21; mfi.cell last uplink",
        "1 phase(s) ending in the same machine (5 byte(s))",
    ] {
        assert!(note.contains(beside), "{note}");
    }
    // another note on the options
    let hle = rest_err.replace("runs lle", "runs hle");
    let (same_run, note) = same::same_runs(
        &booted,
        &pair_run(d, "r0", &[(rest_out.as_str(), hle.as_str(), phone)]),
        &st,
        &by_bytes,
    );
    assert!(!same_run);
    assert!(note.contains("phase 1, stderr's note 1 on the options"), "{note}");
    // the same lines, another machine at the end
    let (same_run, note) = same::same_runs(
        &booted,
        &pair_run(
            d,
            "r2",
            &[(rest_out.as_str(), rest_err.as_str(), Some(b"phonf".as_slice()))],
        ),
        &st,
        &by_bytes,
    );
    assert!(!same_run);
    assert!(note.contains("phase 1: the end states differ"), "{note}");
    // no end state kept
    let r3 = pair_run(d, "r3", &[(rest_out.as_str(), rest_err.as_str(), None)]);
    let (same_run, note) = same::same_runs(&booted, &r3, &st, &by_bytes);
    assert!(!same_run);
    assert!(note.contains("phase 1: no end state (restored)"), "{note}");
    let state = |r: &JobResult| Path::new(&r.phases[0].dir).join(job::END_STATE);
    let why = same::machine_states(Path::new("no-ngfxe-here"), &state(&booted), &state(&r3)).unwrap_err();
    assert!(why.starts_with("no end state (restored): "), "{why}");
    // the machine's fields on a line of statistics are compared
    let other = rest_out.replace("100834172 instruction(s)", "100834173 instruction(s)");
    let (same_run, note) = same::same_runs(
        &booted,
        &pair_run(d, "r4", &[(other.as_str(), rest_err.as_str(), phone)]),
        &st,
        &by_bytes,
    );
    assert!(!same_run);
    assert!(
        note.contains("stdout line 4 from idle") && note.contains("100834173"),
        "{note}"
    );
    // a line of statistics alone that the booted run printed and the restored one did not: a stall in the boot
    let stalled = boot_out.replace(
        "lead3     released",
        "lead3     1 stall(s) on the rings' gate: the first at step 30 (pc 0x0123AB), through at step 31\nlead3     \
         released",
    );
    let (same_run, note) = same::same_runs(
        &pair_run(d, "b2", &[(stalled.as_str(), boot_err.as_str(), phone)]),
        &pair_run(d, "r5", &[(rest_out.as_str(), rest_err.as_str(), phone)]),
        &st,
        &by_bytes,
    );
    assert!(same_run, "{note}");
    assert!(note.contains("stalls 1/(none)"), "{note}");
    // a later phase boots in both runs: its statistics count from the same start and are compared
    let later = |rates: u32| {
        format!(
            "OSMO boot\nSCN ok     menu step=900 hash=CD region=0,0,1,1\nSCN result PASS step=950 \
             checkpoints=1\nsteps     950\n{}",
            lle_report(rates, 300, "20", ("12", "12"), 40, "None")
        )
    };
    let two = |name: &str, rates: u32| {
        let (first, err) = if name.starts_with('r') {
            (&rest_out, &rest_err)
        } else {
            (&boot_out, &boot_err)
        };
        pair_run(
            d,
            name,
            &[
                (first.as_str(), err.as_str(), phone),
                (later(rates).as_str(), lle, Some(b"phone, later".as_slice())),
            ],
        )
    };
    let (same_run, note) = same::same_runs(&two("b3", 4), &two("r6", 4), &st, &by_bytes);
    assert!(same_run, "{note}");
    let (same_run, note) = same::same_runs(&two("b4", 4), &two("r7", 5), &st, &by_bytes);
    assert!(!same_run);
    assert!(note.contains("phase 2, stdout line 5 from the start"), "{note}");
}

#[test]
fn the_end_states_hold_the_machine_alone() {
    // `ngfxe snapshot diff --json`'s line
    let line = |ds: &str, equal: bool| {
        format!(r#"{{"a":"A","b":"B","differences":[{ds}],"equal":{equal},"schema":null,"sections_differing":1}}"#)
    };
    assert_eq!(same::machine_verdict(&line("", true)), Ok(()));
    // the scripted user's section alone: the restored run resumed its script with its first line met at once
    let user = r#"{"section":"scenario","text":"scenario+0: no row -- 49428 bytes in A, 49428 bytes in B"}"#;
    assert_eq!(same::machine_verdict(&line(user, false)), Ok(()));
    // a part of the machine, beside the scripted user's
    let dsp = r#"{"section":"upp.lead3","text":"upp.lead3+12: no row -- 900 bytes in A, 900 bytes in B"}"#;
    let why = same::machine_verdict(&line(&format!("{user},{dsp}"), false)).unwrap_err();
    assert!(
        why.contains("1 part(s) of the machine (upp.lead3)") && why.contains("upp.lead3+12"),
        "{why}"
    );
    // a header field: no section
    let steps = r#"{"section":null,"text":"header steps: A 900 (0x384), B 901 (0x385)"}"#;
    let why = same::machine_verdict(&line(steps, false)).unwrap_err();
    assert!(why.contains("(the header)"), "{why}");
    // not the command's verdict
    assert!(same::machine_verdict("error: cannot read A").is_err());
}

// ---------------------------------------------------------------------------------------------------------------
// the committed definitions

/// The reference set's build ids: the pinned counts below count only these, so adding a phone edits no trial.
fn reference() -> Vec<&'static str> {
    ngfxe_catalogue::CATALOGUE
        .reference()
        .builds()
        .map(|(_, b)| b.id)
        .collect()
}

#[test]
fn the_builds() {
    let (d, _) = loaded();
    // the reference set's six among them; every build registered
    let reference = reference();
    assert_eq!(
        d.builds.iter().filter(|b| reference.contains(&b.name.as_str())).count(),
        reference.len()
    );
    for b in &d.builds {
        assert!(
            ngfxe_catalogue::CATALOGUE.build(&b.name).is_some(),
            "{}: no registered build",
            b.name
        );
        for k in ["menus", "signatures"] {
            assert!(b.fields.contains_key(k), "{}: {k}", b.name);
        }
        // no recipe fields
        for k in [
            "title",
            "installer",
            "dpc",
            "mcu",
            "corpus-mcu",
            "ucp",
            "ppm",
            "pm",
            "sw-type",
        ] {
            assert!(
                !b.fields.contains_key(k),
                "{}: `{k}`, a recipe field (the catalogue's pins and the library index hold them)",
                b.name
            );
        }
        assert!(b.landmarks, "{}: its runs intercept an ASSERT or a RESET", b.name);
        // each build is a factory recipe: its die can be made in process
        assert!(
            ngfxe_emu_factory::find(&b.name).is_some(),
            "{}: no factory recipe",
            b.name
        );
    }
}

/// A family's own definitions run on its builds alone, none of them a build of `tests/scenarios/builds.toml`; the
/// folder has the family's name. What the catalogue says of a build is checked where this program has the family.
#[test]
fn the_own_builds_of_a_family() {
    let (main, _) = loaded();
    let own = ngfxe_tests::scn::families().unwrap();
    for family in ["tiku", "wd2"] {
        assert!(own.iter().any(|(f, _)| f == family), "tests/scenarios/{family}/");
    }
    for (family, d) in &own {
        for b in &d.builds {
            assert!(main.build(&b.name).is_none(), "{}: in both", b.name);
            assert!(!b.menus.is_empty(), "{}: menus", b.name);
        }
        if let Some(f) = ngfxe_catalogue::CATALOGUE.families.iter().find(|f| f.name == family) {
            for b in &d.builds {
                assert!(
                    f.products.iter().flat_map(|p| p.builds).any(|x| x.id == b.name),
                    "{}: no build of the family {family}",
                    b.name
                );
            }
        } else {
            assert!(cfg!(not(feature = "tiku")) || family != "tiku", "{family}: no family");
            assert!(cfg!(not(feature = "wd2")) || family != "wd2", "{family}: no family");
        }
        for s in &d.scenarios {
            assert!(!s.title.is_empty(), "{family}/{}: no title", s.name);
            assert_eq!(s.row, None, "{family}/{}: no gate row runs it alone", s.name);
        }
    }
}

/// The keys and connectors a script is parsed against (`scenario::Board`), from the board the build's die is laid on,
/// so a build with other keys than the 6220 (the 3220's `select`) parses with its own; and the view it is read
/// against, as a session reads it: the board's screen, with the firmware's frame in it (its regions' origin).
fn board(id: &str) -> (Board<'static>, ScnView) {
    let b = ngfxe_catalogue::CATALOGUE
        .board(id)
        .unwrap_or_else(|| panic!("{id}: no registered board"));
    let view = ngfxe_tests::scn::view_of(b).unwrap_or_else(|| panic!("{id}: no display's view"));
    (
        Board {
            pad: b.keys,
            connectors: b.connectors,
        },
        view,
    )
}

#[test]
fn every_script_parses_with_the_boards_keys() {
    let mut n = 0;
    for (k, d) in every_defs().iter().enumerate() {
        for (s, b) in d.scenarios.iter().flat_map(|s| s.builds.iter().map(move |b| (s, b))) {
            // a family's own build this program does not know: the tests with the family's feature parse it
            if k > 0 && ngfxe_catalogue::CATALOGUE.build(b).is_none() {
                continue;
            }
            let menus = &d.build(b).unwrap().menus;
            let mut names = Vec::new();
            for (i, ph) in s.phases.iter().enumerate() {
                let lines = defs::expand(defs::script_for(ph, menus, b).unwrap(), &d.regions, menus, b).unwrap();
                assert!(!lines.is_empty(), "{}/{b} phase {}: empty", s.name, i + 1);
                let text = lines.join("\n") + "\n";
                // the board the build's die is laid on (its pins'), else the 6220's
                let on = ngfxe_catalogue::CATALOGUE
                    .build(b)
                    .and_then(|(_, x)| x.pins)
                    .map_or("rh20-0901", |p| p.board.id);
                let (keys, view) = board(on);
                if let Err(e) = Scenario::parse_in(text.as_bytes(), view, &keys, "") {
                    panic!("{}/{b} phase {}: {e}", s.name, i + 1);
                }
                n += 1;
                names.extend(defs::checkpoint_names(&lines));
                let last = lines.last().unwrap().split_whitespace().next().unwrap();
                assert!(
                    ["end", "off"].contains(&last),
                    "{}/{b} phase {} ends with {last}",
                    s.name,
                    i + 1
                );
                if i + 1 < s.phases.len() {
                    assert_eq!(
                        last, "off",
                        "{}/{b}: a phase before another must end with the phone off",
                        s.name
                    );
                }
            }
            assert!(!names.is_empty(), "{}/{b}: no checkpoint", s.name);
        }
    }
    assert!(n >= 239, "{n} scripts");
}

#[test]
fn the_statuses() {
    for s in every_defs().iter().flat_map(|d| &d.scenarios) {
        for b in &s.builds {
            let (st, why) = s.status_for(b);
            if st != Status::Passing {
                assert!(!why.is_empty(), "{}/{b}: {} without a why", s.name, st.as_str());
            }
        }
    }
    let (d, _) = loaded();
    assert!(d.scenario("boot-idle").unwrap().plain);
    assert!(d.scenarios.iter().filter(|s| s.name != "boot-idle").all(|s| !s.plain));
    assert!(d.scenario("soak").unwrap().long, "the long tier");
    assert!(!d.scenario("boot-idle").unwrap().long);
    // runs per tier on the reference set's builds (a gate row's own scenarios run in no tier)
    let reference = reference();
    let runs = |long: bool| {
        d.scenarios
            .iter()
            .filter(|s| s.long == long && s.row.is_none())
            .flat_map(|s| {
                s.builds
                    .iter()
                    .filter(|b| reference.contains(&b.as_str()))
                    .map(move |b| s.status_for(b).0)
            })
            .filter(|st| *st != Status::Pending)
            .count()
    };
    assert_eq!((runs(false), runs(true)), (164, 175));
}

#[test]
fn every_golden_names_a_reachable_checkpoint() {
    let (all, g) = (every_defs(), golden());
    let reference = reference();
    let mut n = 0;
    for (sc, per) in &g.hashes {
        for (b, cps) in per {
            let d = all
                .iter()
                .find(|d| d.build(b).is_some())
                .unwrap_or_else(|| panic!("{sc}: golden for unknown build {b}"));
            let s = d
                .scenario(sc)
                .unwrap_or_else(|| panic!("golden for unknown scenario {sc} of {b}"));
            assert!(s.builds.contains(b), "{sc}: golden for a build it does not run");
            let menus = &d.build(b).unwrap().menus;
            let mut names = Vec::new();
            for ph in &s.phases {
                names.extend(defs::checkpoint_names(
                    &defs::expand(defs::script_for(ph, menus, b).unwrap(), &d.regions, menus, b).unwrap(),
                ));
            }
            for (c, hs) in cps {
                assert!(names.contains(c), "{sc}/{b}: golden {c} is no checkpoint");
                for h in hs {
                    assert!(
                        h.len() == 16 && h.bytes().all(|x| x.is_ascii_digit() || (b'A'..=b'F').contains(&x)),
                        "{h}"
                    );
                }
                // only the reference set's builds count
                if reference.contains(&b.as_str()) {
                    n += 1;
                }
            }
        }
    }
    // the 4,597: the first scenarios' 2,841; gallery-tones 96; voice-tag and voice-tag-silent 6; settings-in and
    // settings-oma-refused 119; browser-home 123; browser-gateway 200; internet-page 45; internet-late and
    // internet-late-short 90; internet-content and internet-served 24 (their own); settings-cp 61; camera-portrait 6
    // (its own); radio-search 22; mms-in and mms-out 94; car-kit and loopset 38; in-call-echo and in-call-hold 12;
    // accessory-plug 8; internet-deck, internet-deck-served, internet-ota, internet-app and internet-app-served 437
    // (the internet row's); internet-jnet 163 (the internet row's, the 5140's pending); service-codes 42;
    // network-time 24 and network-time-ask 48; camera-quality 80 and camera-night 18
    assert_eq!(
        n, 4597,
        "the pinned screen hashes (the first scenarios' 2,841 and the later ones' 1,756, each listed above)"
    );
}

#[test]
fn every_run_scenario_has_its_goldens() {
    let (all, g) = (every_defs(), golden());
    // a gate row's own scenario has its goldens on the builds its row picks (internet_row holds them)
    let run = all
        .iter()
        .flat_map(|d| d.scenarios.iter().filter(|s| s.row.is_none()).map(move |s| (d, s)));
    for (d, s) in run {
        for b in &s.builds {
            if s.status_for(b).0 == Status::Pending {
                continue;
            }
            let gold = g.for_run(s, b);
            let menus = &d.build(b).unwrap().menus;
            for ph in &s.phases {
                let lines = defs::expand(defs::script_for(ph, menus, b).unwrap(), &d.regions, menus, b).unwrap();
                let (_, missing) = defs::with_expect(&lines, &gold);
                assert!(missing.is_empty(), "{}/{b}: no golden for {missing:?}", s.name);
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// the refusals

fn load(text: &str) -> Result<Defs, String> {
    defs::load_scenarios(
        text,
        defs::load_builds("[b1]\nmenus = \"x\"\n[b2]\nmenus = \"y\"\n").unwrap(),
    )
}

#[test]
fn a_definition_error_is_refused() {
    let d = load("[scenario.x]\ntitle = \"t\"\nscript = \"end\"\nfailing = { b2 = \"because\" }\n").unwrap();
    let x = d.scenario("x").unwrap();
    assert_eq!(x.builds, ["b1", "b2"]);
    assert_eq!(x.status_for("b2"), (Status::Failing, "because"));
    assert_eq!(x.status_for("b1").0, Status::Passing);
    for t in [
        "[scenario.x]\ntitle = \"t\"\nscript = \"end\"\nbuilds = [\"b9\"]\n",
        "[scenario.x]\ntitle = \"t\"\nscript = \"end\"\nstatus = \"maybe\"\n",
        "[scenario.x]\ntitle = \"t\"\nscript = \"end\"\nstatus = \"pending\"\n",
        "[scenario.x]\nscript = \"end\"\n",
        "[scenario.x]\ntitle = \"t\"\n",
        "[scenario.x]\ntitle = \"t\"\nscript = \"end\"\ngoldens-from = \"y\"\n",
    ] {
        assert!(load(t).is_err(), "{t}");
    }
}

#[test]
fn the_script_for_a_build() {
    let ph = Phase {
        scripts: BTreeMap::from([
            (String::new(), String::from("a")),
            (String::from("rh20"), String::from("b")),
            (String::from("rm37-0310"), String::from("c")),
        ]),
        args: vec![],
        args_by: BTreeMap::new(),
        flash: String::from("{die}"),
        steps: defs::DEFAULT_STEPS,
        rtc_offset: None,
        log: vec![],
        log_by: BTreeMap::new(),
    };
    assert_eq!(defs::script_for(&ph, "rh20", "rh20-0408").unwrap(), "b");
    assert_eq!(defs::script_for(&ph, "rm37", "rm37-0310").unwrap(), "c");
    assert_eq!(defs::script_for(&ph, "rm37", "rm37-0410").unwrap(), "a");
    let only = Phase {
        scripts: BTreeMap::from([(String::from("rh20"), String::from("b"))]),
        ..ph
    };
    assert!(defs::script_for(&only, "rm37", "rm37-0410").is_err());
}

// ---------------------------------------------------------------------------------------------------------------
// what a run is given

#[test]
fn the_rtc_offset_moves_saved_unix_only() {
    let scratch = TempDir::new("scenarios-rtc").expect("a scratch directory");
    let d = scratch.path();
    let p = d.join("rtc.txt");
    std::fs::write(&p, "# x\nseconds=36011\nrtchar=0x1E\nsaved_unix=1790151678\n").unwrap();
    assert!(job::set_rtc_offset(&p, 3600, 2_000_000_000));
    let t = std::fs::read_to_string(&p).unwrap();
    assert!(t.contains("saved_unix=1999996400"));
    assert!(t.contains("seconds=36011"));
    assert!(!job::set_rtc_offset(&d.join("none.txt"), 1, 0));
}

#[test]
fn the_scene_and_the_word_are_the_checkers() {
    let scene = job::scene_ppm(176, 144);
    assert!(scene.starts_with(b"P6\n176 144\n255\n"));
    assert_eq!(scene.len(), b"P6\n176 144\n255\n".len() + 176 * 144 * 3);
    // the SHA-256s of the scene and the word, as recorded
    assert_eq!(
        ngfxe_digest::sha256_hex(&scene).to_string(),
        "ce0640c2154c13ee53034da5efe2d52c8c0f93403a24162efc7e8f1f6e1d4c78"
    );
    let word = job::word_wav();
    assert_eq!(word.len(), 40_044);
    assert_eq!(
        ngfxe_digest::sha256_hex(&word).to_string(),
        "de49434b69a4d5bf13e712cdd6d7e38fe5ec7f9e5726b026a90d65ed8b21c45b"
    );
    // the word after half a second of quiet, twice: 0.7 s, 60 ms between them, three seconds after
    let twice = job::word_twice_wav();
    assert_eq!(twice.len(), 44 + 16 * (500 + 700 + 60 + 700 + 3000));
    assert!(twice[44..][..8_000].iter().all(|b| *b == 0));
    for at in [8_000, 8_000 + 12_160] {
        assert_eq!(twice[44 + at..][..11_200], word[44 + 8_000..][..11_200]);
    }
}

// ---------------------------------------------------------------------------------------------------------------
// the golden

#[test]
fn the_golden_is_written_as_the_checker_writes_it() {
    // every shard renders back byte for byte and is the one its builds' catalogue rows name
    let dir = shards::at(&repo_root(), shards::TREE);
    let mut all: Vec<String> = Vec::new();
    for family in std::fs::read_dir(&dir).unwrap().flatten().filter(|e| e.path().is_dir()) {
        for e in std::fs::read_dir(family.path()).unwrap().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.ends_with(".json") {
                all.push(format!("{}/{name}", family.file_name().to_string_lossy()));
            }
        }
    }
    all.sort();
    assert!(!all.is_empty(), "no shard under {}", dir.display());
    for f in &all {
        let text = std::fs::read_to_string(shards::at(&dir, f))
            .unwrap()
            .replace("\r\n", "\n");
        let g = shards::parse(&text).unwrap();
        let builds: std::collections::BTreeSet<String> = g.hashes.values().flat_map(|p| p.keys().cloned()).collect();
        assert_eq!(shards::render(&g, &builds), text, "{f}");
        for b in &builds {
            assert_eq!(shards::shard_of(b).unwrap(), shards::at(Path::new(""), f), "{b}");
        }
    }
    // the golden they make, written as one file (`--golden FILE`), reads back the same
    let g = golden();
    assert_eq!(Golden::parse(&g.render()).unwrap().hashes, g.hashes);
    let mut small = Golden::default();
    small.hashes.insert(
        String::from("s"),
        BTreeMap::from([(
            String::from("b"),
            BTreeMap::from([(String::from("c"), strs(&["B", "A", "A"]))]),
        )]),
    );
    let back = Golden::parse(&small.render()).unwrap();
    assert_eq!(back.hashes["s"]["b"]["c"], ["A", "B"]);
    assert!(!back.comment.is_empty());
}

/// A golden of (scenario, build, checkpoint, hash) rows.
fn golden_of(rows: &[(&str, &str, &str, &str)]) -> Golden {
    let mut g = Golden::default();
    for (sc, b, c, h) in rows {
        g.hashes
            .entry((*sc).to_owned())
            .or_default()
            .entry((*b).to_owned())
            .or_default()
            .insert((*c).to_owned(), strs(&[h]));
    }
    g
}

/// `accept` does not write as a scenario's own rows the checkpoints it takes from its `goldens-from` source, though a
/// recording hashes them too.
#[test]
fn accept_leaves_alone_what_a_scenario_takes_from_its_source() {
    let sources = BTreeMap::from([
        (String::from("dep"), String::from("src")),
        (String::from("heir"), String::from("src")),
        (String::from("kept"), String::from("src")),
        (String::from("far"), String::from("dep")),
    ]);
    // `heir` has no row of its own; `kept` pins the source's `a` itself; `dep` has a checkpoint of its own
    let mut g = golden_of(&[
        ("src", "b1", "a", "A0"),
        ("src", "b1", "b", "B0"),
        ("kept", "b1", "a", "A0"),
        ("dep", "b1", "own", "C0"),
        ("plain", "b1", "p", "P0"),
    ]);
    // the source's `a` moved; every scenario met it, and `b`; `far` (from `dep`, which pins no `a`) met it too
    let prop = golden_of(&[
        ("src", "b1", "a", "A1"),
        ("src", "b1", "b", "B0"),
        ("heir", "b1", "a", "A1"),
        ("heir", "b1", "b", "B0"),
        ("kept", "b1", "a", "A1"),
        ("kept", "b1", "b", "B0"),
        ("dep", "b1", "a", "A1"),
        ("dep", "b1", "b", "B0"),
        ("dep", "b1", "own", "C1"),
        ("dep", "b1", "fresh", "F1"),
        ("far", "b1", "a", "A1"),
        ("far", "b1", "own", "C1"),
        ("plain", "b1", "p", "P0"),
        ("plain", "b1", "q", "Q1"),
    ]);
    let mut lines = Vec::new();
    review::take(&prop, &mut g, &sources, &mut |l| lines.push(l.to_owned()));
    assert_eq!(
        g,
        golden_of(&[
            // the moved hash gets one row, the source's
            ("src", "b1", "a", "A1"),
            ("src", "b1", "b", "B0"),
            // a pin of its own moves with it; what it never pinned stays the source's
            ("kept", "b1", "a", "A1"),
            // its own checkpoints, one moved, one new
            ("dep", "b1", "own", "C1"),
            ("dep", "b1", "fresh", "F1"),
            // `dep` pins no `a`, so `far` keeps its own; `own` it takes from `dep`
            ("far", "b1", "a", "A1"),
            // no source: every checkpoint
            ("plain", "b1", "p", "P0"),
            ("plain", "b1", "q", "Q1"),
        ]),
        "and `heir` gets no row at all"
    );
    let line = |sc: &str| {
        lines
            .iter()
            .find(|l| l.trim_start().starts_with(sc))
            .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
            .unwrap_or_default()
    };
    assert_eq!(line("src"), "src b1 2 checkpoint(s); moved: a");
    assert_eq!(
        line("heir"),
        "heir b1 2 checkpoint(s); 2 taken from src's, no row of its own"
    );
    assert_eq!(
        line("kept"),
        "kept b1 2 checkpoint(s); moved: a; 1 taken from src's, no row of its own"
    );
    assert_eq!(
        line("dep"),
        "dep b1 4 checkpoint(s); moved: own; 2 taken from src's, no row of its own"
    );
    assert_eq!(
        line("far"),
        "far b1 2 checkpoint(s); new; 1 taken from dep's, no row of its own"
    );
    assert_eq!(line("plain"), "plain b1 2 checkpoint(s)");
    // a scenario named before its source still reads the source as accepted
    let early = BTreeMap::from([(String::from("a-dep"), String::from("z-src"))]);
    let mut g = golden_of(&[("z-src", "b1", "a", "A0")]);
    let prop = golden_of(&[("a-dep", "b1", "a", "A1"), ("z-src", "b1", "a", "A1")]);
    review::take(&prop, &mut g, &early, &mut |_| {});
    assert_eq!(g, golden_of(&[("z-src", "b1", "a", "A1")]));
    // a hash the source pins otherwise is the scenario's own; without the sources nothing is left out
    let mut g = golden_of(&[("z-src", "b1", "a", "A0")]);
    let prop = golden_of(&[("a-dep", "b1", "a", "A9")]);
    review::take(&prop, &mut g, &early, &mut |_| {});
    assert_eq!(g, golden_of(&[("a-dep", "b1", "a", "A9"), ("z-src", "b1", "a", "A0")]));
    let mut g = golden_of(&[("z-src", "b1", "a", "A0")]);
    review::take(
        &golden_of(&[("a-dep", "b1", "a", "A0")]),
        &mut g,
        &BTreeMap::new(),
        &mut |_| {},
    );
    assert_eq!(g, golden_of(&[("a-dep", "b1", "a", "A0"), ("z-src", "b1", "a", "A0")]));
}

/// Accepting a recording of every run's checkpoints with the hashes it is held to (its own and its `goldens-from`
/// source's) changes no row of the committed golden.
#[test]
fn accepting_an_unchanged_recording_changes_nothing() {
    let (d, g) = loaded();
    let mut prop = Golden::default();
    let mut taken = 0;
    for sc in &d.scenarios {
        for b in &sc.builds {
            let held = g.for_run(sc, b);
            let menus = &d.build(b).unwrap().menus;
            let mut met = BTreeMap::new();
            for ph in &sc.phases {
                let lines = defs::expand(defs::script_for(ph, menus, b).unwrap(), &d.regions, menus, b).unwrap();
                for n in defs::checkpoint_names(&lines) {
                    if let Some(h) = held.get(&n) {
                        met.insert(n, h.clone());
                    }
                }
            }
            let own = g.hashes.get(&sc.name).and_then(|p| p.get(b)).map_or(0, BTreeMap::len);
            taken += met.len() - own;
            if !met.is_empty() {
                prop.hashes.entry(sc.name.clone()).or_default().insert(b.clone(), met);
            }
        }
    }
    // among them internet-content and internet-served (from internet-page), camera-portrait, camera-quality,
    // camera-night and camera-sequence (camera), ptt-group (ptt-on), call-echo-test and call-hold-music (call-out),
    // voice-recorder-built-in (voice-recorder), internet-deck-served (internet-deck), internet-app-served
    // (internet-app), mms-out-stand-in (mms-out), voice-tag-sim (voice-tag) and cable (sms-in)
    assert_eq!(d.golden_sources().len(), 22, "the scenarios with goldens-from");
    assert!(taken > 0, "{taken} checkpoint(s) are held to another scenario's golden");
    let mut after = g.clone();
    review::take(&prop, &mut after, &d.golden_sources(), &mut |_| {});
    assert_eq!(after.render(), g.render());
    // and without the sources those hashes would be written a second time
    let mut doubled = g.clone();
    review::take(&prop, &mut doubled, &BTreeMap::new(), &mut |_| {});
    let rows = |x: &Golden| -> usize { x.hashes.values().flat_map(BTreeMap::values).map(BTreeMap::len).sum() };
    assert_eq!(rows(&doubled), rows(&g) + taken);
}

/// A one-phase run's result, with the checkpoints it met.
fn ran(ok: bool, met: &[(&str, &str)]) -> JobResult {
    JobResult {
        ok,
        events: met
            .iter()
            .map(|(n, h)| (1, String::from("ok"), (*n).to_owned(), (*h).to_owned()))
            .collect(),
        why: if ok {
            String::new()
        } else {
            String::from("phase 1: a checkpoint timed out")
        },
        checkpoints: met.iter().map(|(n, h)| (1, (*n).to_owned(), (*h).to_owned())).collect(),
        ..JobResult::default()
    }
}

/// `record` flags a recorded hash that differs from a golden the tier still meets: a recording takes a screen at its
/// first rest, the tier waits for the golden's, so a differing run reruns against the golden and what it still meets
/// is flagged (run line and page). The proposal stays as recorded.
#[test]
fn a_recording_says_what_the_tier_still_meets() {
    let d =
        load("[scenario.x]\ntitle = \"t\"\nscript = \"end\"\n[scenario.y]\ntitle = \"t\"\nscript = \"end\"\n").unwrap();
    let golden = golden_of(&[
        ("x", "b1", "idle", "A0"),
        ("x", "b1", "menu", "B0"),
        ("x", "b1", "item", "C0"),
        ("y", "b1", "idle", "A0"),
    ]);
    let scratch = TempDir::new("scenarios-tier").expect("a scratch directory");
    let out = scratch.path();
    let jobs: Vec<Job> = ["x", "y"]
        .iter()
        .map(|n| Job {
            work: out.join("work").join(n),
            ..job(&d, &golden, n, "b1", true, false)
        })
        .collect();
    // x: `menu` and `item` recorded on other screens than the golden's, `fresh` has no golden; y: as the golden
    let first = BTreeMap::from([
        (
            0,
            ran(true, &[("idle", "A0"), ("menu", "B1"), ("item", "C1"), ("fresh", "F1")]),
        ),
        (1, ran(true, &[("idle", "A0")])),
    ]);
    assert_eq!(review::differing(&jobs[0], &first[&0]), ["item", "menu"]);
    assert_eq!(
        review::to_check(&jobs, &first),
        [0],
        "only the run that differs from its golden"
    );
    // against the golden, x still meets `menu` on the golden's screen and times out at `item`: that one moved
    let tier = BTreeMap::from([(0, ran(false, &[("idle", "A0"), ("menu", "B0")]))]);
    assert_eq!(review::still_met(&jobs[0], &first[&0], &tier[&0]), ["menu"]);
    let recording = |tier: Option<&BTreeMap<usize, JobResult>>| {
        let mut lines = Vec::new();
        let (rows, proposal) = review::collect(
            &review::Recording {
                defs: &d,
                jobs: &jobs,
                first: &first,
                second: Some(&first),
                tier,
                out,
                golden: &golden,
                dies: &BTreeMap::new(),
                behaviour: &BTreeMap::new(),
                keep: true,
            },
            &mut |l| lines.push(l.split_whitespace().collect::<Vec<_>>().join(" ")),
        );
        (rows, proposal, lines)
    };
    let (rows, proposal, lines) = recording(Some(&tier));
    assert_eq!(
        lines,
        [
            "ok x b1 4 checkpoint(s); CHANGED item, menu; new fresh; the tier still meets the golden's: menu",
            "ok y b1 1 checkpoint(s)",
        ]
    );
    assert_eq!(
        (rows[0].met.as_slice(), rows[1].met.len()),
        (&[String::from("menu")][..], 0)
    );
    // the proposal stays as recorded
    assert_eq!(proposal.hashes["x"]["b1"]["menu"], ["B1"]);
    let page = std::fs::read_to_string(review::write_review(out, &rows, &golden).unwrap()).unwrap();
    assert!(
        page.contains("<td class='met'><code>B1</code></td>"),
        "the still-met cell, green"
    );
    assert!(
        page.contains("<td class='chg'><code>C1</code></td>"),
        "the moved cell, yellow"
    );
    assert!(
        page.contains("<td class='new'><code>F1</code></td>"),
        "the new cell, blue"
    );
    // without the runs against the golden (`--once`), nothing is said of the tier
    let (rows, _, lines) = recording(None);
    assert_eq!(lines[0], "ok x b1 4 checkpoint(s); CHANGED item, menu; new fresh");
    assert!(rows.iter().all(|r| r.met.is_empty()));
    // a checkpoint from a `goldens-from` source is held to it too, through the job's golden
    let mut heir = jobs[1].clone();
    heir.golden = BTreeMap::from([(String::from("idle"), strs(&["A0", "A9"]))]);
    assert!(
        review::differing(&heir, &ran(true, &[("idle", "A9")])).is_empty(),
        "any of its hashes"
    );
    assert_eq!(review::differing(&heir, &ran(true, &[("idle", "A1")])), ["idle"]);
}
