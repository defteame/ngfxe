// SPDX-License-Identifier: MPL-2.0

//! The run's instruments on a TIKU image through `ngfxe run` (`cli_runs`), and on a hand-made die.

use ngfxe_desc::ResolvedNode;
use ngfxe_emu_core::build::{Accel, LaidMedia, LaidMedium, NodeBuildOptions};
use ngfxe_emu_core::{AgentId, Diag, Node, Time};
use ngfxe_emu_instruments::probe::ProbeConfig;
use ngfxe_node_tiku::{TIME_BASE, TikuBuilder, TikuOptions};
use ngfxe_testkit::Corpus;
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::{Checks, Failed, say};
use ngfxe_tests::cli_runs::{Ran, ngfxe};
use ngfxe_tests::fail;
use ngfxe_tests::tiku::{CPSR_AT_ENTRY, NOR, V05_50, decrypted};

/// The steps each run takes: past the power chip's version read and the die's id at `DMIFIDR` (step 5,103,748).
const STEPS: &str = "6M";

/// `ngfxe run` in `dir` with `args`.
fn run(dir: &TempDir, args: &[&str]) -> Result<Ran, Failed> {
    let v: Vec<String> = core::iter::once("run")
        .chain(args.iter().copied())
        .map(String::from)
        .collect();
    ngfxe(&v, Some(dir.path())).map_err(fail)
}

/// 05.50 for [`STEPS`] steps with every instrument the node takes armed, and with none: each instrument shows its
/// output; the armed run ends in the unarmed run's state, byte for byte but the options' identity; the replay log
/// reaches the same state; an option the node does not take is refused before anything runs.
pub(super) fn on_05_50(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let dir = TempDir::new("tiku-instruments").map_err(fail)?;
    let (plain, _) = decrypted(fw, &V05_50)?;
    std::fs::write(dir.path().join("0550.img"), &plain).map_err(fail)?;
    drop(plain);

    let armed = run(
        &dir,
        &[
            "0550.img",
            "--steps",
            STEPS,
            "--watch",
            "0x200",
            "--watch-max",
            "2",
            "--watch-pc",
            "0x200",
            "--pc-hist",
            "--fold-at",
            "0,1000",
            "--swi-log",
            "--poll-k",
            "500",
            "--uem-log",
            "all",
            "--trace",
            "run.dr4t",
            "--log",
            "run.log",
            "--snapshot-out",
            "armed.snap",
        ],
    )?;
    c.eq(
        &format!("the armed run ends well: {}", armed.err.lines().last().unwrap_or("")),
        armed.code,
        0,
    )?;
    let o = &armed.out;
    c.ok(
        "--watch 0x200: its first hit at step 0, the core in SVC with interrupts masked",
        o.lines()
            .any(|l| l.starts_with("WATCH 0x00000200 #1 @0 ") && l.ends_with(&format!("cpsr={CPSR_AT_ENTRY:08X}"))),
    )?;
    c.eq(
        "--watch-max 2: the pc runs once, so one line",
        o.lines().filter(|l| l.starts_with("WATCH 0x00000200 ")).count(),
        1,
    )?;
    c.ok(
        "--watch-pc 0x200: first hit at step 0",
        o.contains("watch     0x00000200 first hit @step 0"),
    )?;
    c.ok(
        "--fold-at: step 0 folded",
        o.lines().any(|l| l.starts_with("FOLD step=0 h=0x")),
    )?;
    c.ok(
        "--fold-at: step 1000 folded",
        o.lines().any(|l| l.starts_with("FOLD step=1000 h=0x")),
    )?;
    c.ok("--pc-hist: its table", o.contains("pc-hist"))?;
    let all = format!("{}{}", armed.out, armed.err);
    c.ok(
        "--poll-k 500: the detector reports after 500 reads",
        all.lines()
            .any(|l| l.starts_with("POLL ") && l.contains("after=500 reads")),
    )?;
    c.ok(
        "--uem-log all: the power chip's registers",
        all.lines().any(|l| l.starts_with("UEM ")),
    )?;
    let swis = o
        .lines()
        .find(|l| l.starts_with("steps "))
        .and_then(|l| l.split(" swi ").nth(1))
        .and_then(|t| t.split_whitespace().next())
        .and_then(|n| n.parse::<u64>().ok())
        .unwrap_or(0);
    let logged = o.lines().filter(|l| l.starts_with("swi       #")).count();
    c.ok(
        &format!("--swi-log: {swis} SWI(s) taken, {logged} line(s)"),
        (swis == 0) == (logged == 0),
    )?;
    let trace = std::fs::metadata(dir.path().join("run.dr4t")).map_err(fail)?.len();
    c.ok(&format!("--trace: {trace} bytes of DR4T"), trace > 64)?;
    let uem = all.lines().filter(|l| l.starts_with("UEM ")).count();
    let polls = all.lines().filter(|l| l.starts_with("POLL ")).count();
    say(&format!(
        "instruments on 05.50 to step {STEPS}: --watch 0x200 hit at step 0; {swis} SWI(s), {logged} --swi-log line(s); \
         {uem} --uem-log line(s); {polls} poll(s) at k 500; {trace} bytes of DR4T"
    ));

    let plain_run = run(&dir, &["0550.img", "--steps", STEPS, "--snapshot-out", "plain.snap"])?;
    c.eq("the unarmed run ends well", plain_run.code, 0)?;
    let a = std::fs::read(dir.path().join("armed.snap")).map_err(fail)?;
    let p = std::fs::read(dir.path().join("plain.snap")).map_err(fail)?;
    // the options' identity (--poll-k is an option) differs in the header and in the `machine` section's identity
    // list (two media make a D4SN version-4 machine); both places get the unarmed value, then the files are compared
    let v = ["snapshot", "diff", "armed.snap", "plain.snap"].map(String::from);
    let d = ngfxe(&v, Some(dir.path())).map_err(fail)?;
    let options = |f: &[u8]| f.get(24..32).map(<[u8]>::to_vec).unwrap_or_default();
    let (oa, op) = (options(&a), options(&p));
    let mut same = a.clone();
    let mut places = 0;
    if oa.len() == 8 && op.len() == 8 && oa != op {
        let mut at = 0;
        while let Some(k) = same
            .get(at..)
            .and_then(|t| t.windows(8).position(|w| w == oa.as_slice()))
        {
            same[at + k..at + k + 8].copy_from_slice(&op);
            places += 1;
            at += k + 8;
        }
    }
    c.ok(
        &format!(
            "the instruments change nothing: the armed run's end state is the unarmed one's, byte for byte, the \
             options' identity apart ({} bytes; the identity in {places} place(s)): {}",
            a.len(),
            d.out.trim()
        ),
        p.len() == a.len() && same == p && places == 2,
    )?;

    let replay = run(
        &dir,
        &[
            "0550.img",
            "--replay",
            "run.log",
            "--steps",
            STEPS,
            "--snapshot-out",
            "replay.snap",
        ],
    )?;
    c.eq(
        &format!(
            "--replay: the log runs again: {}",
            replay.err.lines().last().unwrap_or("")
        ),
        replay.code,
        0,
    )?;
    let r = std::fs::read(dir.path().join("replay.snap")).map_err(fail)?;
    c.ok("--replay: to the logged run's end state", r == a)?;

    let refused = run(
        &dir,
        &["0550.img", "--steps", "1", "--lstrace", "run.lst1", "--dsp-log"],
    )?;
    c.eq("an option the node does not take: a usage refusal", refused.code, 2)?;
    for flag in ["--lstrace", "--dsp-log"] {
        c.ok(
            &format!("{flag}: refused for the real image, in words"),
            refused
                .err
                .lines()
                .any(|l| l.starts_with(&format!("ngfxe run: a family being brought up: {flag}: "))),
        )?;
    }
    Ok(())
}

/// The hand-made die's program, ARM words at their addresses: the SWI vector's handler sets `r0` and returns; the entry
/// sets `r0` and `r1`, takes `SWI 0x123`, and spins.
const PROGRAM: [(u32, u32); 6] = [
    (0x008, 0xE3A0_0007), // MOV r0, #7
    (0x00C, 0xE1B0_F00E), // MOVS pc, lr
    (0x200, 0xE3A0_0005), // MOV r0, #5
    (0x204, 0xE3A0_1009), // MOV r1, #9
    (0x208, 0xEF00_0123), // SWI 0x123
    (0x20C, 0xEAFF_FFFE), // B .
];

/// `--swi-log`, `--watch`, `--watch-pc` and `--fold-at` on a hand-made die, with the node's knobs as the assembly
/// passes them. 05.50 takes no SWI before step 140 M, so the SWI log needs this die.
pub(super) fn on_a_hand_made_die() -> Result<(), Failed> {
    let mut c = Checks::new("a hand-made die");
    let (_, build) = ngfxe_catalogue::CATALOGUE
        .build("rh12-v0550")
        .ok_or_else(|| fail("05.50 is not registered"))?;
    let board = build.pins.ok_or_else(|| fail("05.50 has no pins"))?.board;
    let r = ResolvedNode::of(board, board.step_node.id).ok_or_else(|| fail("the board's node"))?;
    let mut die = vec![0xFFu8; NOR.1 as usize];
    for (at, w) in PROGRAM {
        die[at as usize..at as usize + 4].copy_from_slice(&w.to_le_bytes());
    }
    let mut media = LaidMedia::default();
    media.media.push(LaidMedium {
        slot: ngfxe_node_tiku::NOR_SLOT,
        bytes: die.into_boxed_slice(),
    });
    let mut knobs = TikuOptions::default();
    knobs.run.probes = ProbeConfig {
        watch: vec![0x20C],
        watch_max: 2,
        ..ProbeConfig::default()
    };
    knobs.run.fold_at = vec![0, 3];
    knobs.run.watch_pc = 0x208;
    knobs.run.swi_log = true;
    let machine = NodeBuildOptions {
        power_key_held: true,
        trace: None,
    };
    let net = crate::net_off(&knobs)?;
    let mut n = TikuBuilder::build(&r, &machine, &knobs, net, media, &Accel::default()).map_err(fail)?;
    let tps = TIME_BASE.master_hz() / TIME_BASE.step_hz();
    let mut out = Vec::new();
    // the MCU on its reset clock, a cycle a step, the NOR's instructions with the memory's fold: the program, its SWI
    // taken and returned from, and two passes of its spin in 21 steps
    for s in 0..32 {
        let _ = n.run_agent(AgentId(0), Time((s + 1) * tps));
        n.device_phase(Time((s + 1) * tps));
    }
    n.take_diags(&mut out);
    let lines: Vec<String> = out
        .iter()
        .filter_map(|d| match &d.diag {
            Diag::Line { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect();
    c.ok(
        &format!("--swi-log: the SWI, its immediate, its caller's r0 and r1 and the r0 it resumes with: {lines:?}"),
        lines.iter().any(|l| {
            l.starts_with("swi       #1 step ")
                && l.contains("SWI 0x123 (ARM) at 0x00000208  r0=0x00000005 r1=0x00000009  -> r0=0x00000007")
        }),
    )?;
    c.eq(
        "--watch 0x20C: one line a pass, two at most",
        lines.iter().filter(|l| l.starts_with("WATCH 0x0000020C ")).count(),
        2,
    )?;
    let w = n
        .fab()
        .run
        .watch_pc_report()
        .ok_or_else(|| fail("--watch-pc's report"))?;
    c.ok(
        &format!("--watch-pc 0x208: r0 5 and r1 9 there, {:?}", w.hit),
        w.hit.is_some_and(|(_, r)| r[0] == 5 && r[1] == 9 && r[15] == 0x208),
    )?;
    let folds: Vec<String> = n.fab().run.guard.report().collect();
    c.ok(
        &format!("--fold-at 0,3: both folded, and apart: {folds:?}"),
        folds.len() == 2 && folds.iter().all(|f| f.contains(" h=0x")) && folds[0][13..] != folds[1][13..],
    )?;
    c.finish()
}
