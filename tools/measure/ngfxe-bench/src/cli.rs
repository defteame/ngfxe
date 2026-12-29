// SPDX-License-Identifier: MPL-2.0

//! The native command line: [`USAGE`]'s commands, their options and exit codes (0 done — and, with `--gate`, every
//! class at or above it — 1 a failure or a class under the gate, 2 usage).

use std::path::PathBuf;
use std::process::ExitCode;

use crate::{ab, classes, exact, run};

pub(crate) const USAGE: &str = "\
usage: ngfxe-bench classes (--aa | --base EXE | --wasm DIR [--node EXE] [--call N] | --browser DIST [--node EXE])
                           [--only A,B,...] [--reps N] [--gate R] [--floors FILE] [--json FILE] [--classes FILE]
                           [--ngfxe EXE] [--verbose]
       ngfxe-bench run BUILD --steps N [--snapshot-in FILE] [--net off|gprs=1|time=off|codec=NAME]
                         [--camera FILE|pattern|none]
                         [--keys SPEC] [--speed-every N] [--audit off|full|sampled[:EVERY]] [--audit-control N]
                         [--run-ahead on|off] [--spin-skip on|off] [--quiet-ports on|off] [--held-banks on|off] [--quiet-phases on|off] [--mcu-wait on|off] [--mcu-count on|off] [--mcu-lead on|off]
                         [--mcu-blocks on|off] [--plain on|off] [--mcu-xlat on|off|check] [--tiku-off NAME,...] [--tiku-on NAME,...]
                         [--mcu-xlat-sched here|hot:N|held:MAXUS[:SEED]|clean:0|1|widths:0|1|rounds:0|1|opt:L|ra:A|phases:0|1|arena:A|follow:N|split:0|1|resumes:0|1|decline:N|heads:0|1[,...]]
                         [--xlat machine|off|safe|native|sched:SPEC|wire:SPEC|wire1:SPEC|thread:MAXUS[:SEED]]
                         [--snapshot-out FILE]
       ngfxe-bench ab [--reps N] --a \"EXE ARGS\" --b \"EXE ARGS\"
       ngfxe-bench exact [--only A,B,...] [--points N] [--against \"ARGS\"] [--with \"ARGS\"] [--classes FILE]
                         [--ngfxe EXE]
       ngfxe-bench tiku IMAGE --build BUILD --steps N [--every M]   (a binary with the feature tiku)

  classes  the speed classes of tools/measure/ngfxe-bench/classes.toml, each an interleaved A/B over the same stretch
           from the same held snapshot (made once by `ngfxe run --no-landmarks`, kept in <cache>/bench/); prints the
           medians of CPU time and B / A per class (the median of the rounds' ratios, and the ratio of the medians).
           One comparison a run, no default:
    --aa             the A/A calibration: this binary on both sides (default 20 rounds); each class's floor, its A/A 5th
                     percentile, written to --floors FILE (default <cache>/bench/aa-floors.json); exit 1 when a class's
                     deterministic proxy differs between runs
    --base EXE       A a base commit's ngfxe-bench, B this one; each class's paired median gated at its A/A floor
                     (--floors, else the default file if there is one); the proxies compared
    --wasm DIR       A native, B the same `run` in wasm under Node (the module `cargo xtask bench --wasm` built into
                     DIR; js/run.mjs); the busy classes against 30 M steps/s, reported
    --browser DIST   A native, B the web app's core in headless Chrome (the build `cargo xtask web` left in DIST;
                     js/app.mjs: the session in the core's worker, sliced and unpaced; Chrome from NGFXE_CHROME or an
                     installed one); the busy classes unless --only names others, against 26 M steps/s, reported
    --call N         with --wasm: the steps of a call from JavaScript (default 1M)
    --node EXE       with --wasm or --browser: Node (default NGFXE_NODE, else PATH)
    --gate R         exit 1 when a class's paired ratio is under R
    --reps N         rounds (default 5)
    --ngfxe EXE      the built ngfxe that makes a held state the cache lacks (`cargo xtask bench` builds this tree's)
  run      the Rust machine alone on BUILD's die (a name in the dies' cache, or a file) for N steps, from power-on or
           --snapshot-in; prints the `speed` lines and the variants' counts (a TIKU die in a binary built with the
           feature tiku: the machine `ngfxe run` opens, the session's, its other media from the files beside the die,
           run in the command line's slices with the built-in sounds answered after each as it answers them, so the
           same presses reach the same state; --call-in STEP:FROM (repeatable) a call for the phone, --mic none the
           microphone silent, else the built-in sample, --sounds none no built-in sound answered (each silent); the
           MCU's and each DSP's instructions on the proxy line). Each
           lever switch keeps the machine's state, for the lever's A/B:
    --run-ahead off     LLE mode's DSP run to each step's boundary alone
    --spin-skip off     run-ahead interprets every iteration of a waiting loop
    --quiet-ports off   every I/O access of the DSP an event that touches its step
    --held-banks off    the MCU's accesses of the banks it holds through their window, as a device's
    --plain off         every step the general step: no plain batch, no sleep skip (the fast variants' reference)
    --mcu-blocks on     the MCU's plain steps from its decoded block cache (off by default)
    --tiku-off NAME     a TIKU node's speed switches off, by name: dsp-sample (its DSPs sampled after every MCU run and
                        device phase, not only where an input can have moved), mcu-stretch (its MCU's plain steps one
                        run of the core each), dsp-batch (its steps with the MCU waiting one by one),
                        mcu-xlat (its MCU's code interpreted), mcu-wait (its MCU's waiting and delay loops run, not
                        passed over), mcu-lead (the MCU's lead over an awake DSP, on as the node is built and with
                        the UPP's switch of that name, as --mcu-lead does), mcu-lead.xlat (the MCU's part of each lead
                        translated where it can, on as the node is built), mcu-lead.lazy-mask (the window's writes
                        masked and put back around every lead's translated run, not across them), mcu-lead.window-writes
                        (the MCU's writes into the SDRAM the DSPs' window shows kept in a lead beside one DSP, on as the
                        node is built; off, such a write ends the MCU's part of the lead), mcu-lead.dsps (the MCU's lead
                        over both DSPs awake, on as the node is built), dsps-apart (the two DSPs through windows of
                        steps apart, on as the node is built; off, a step at a time by turns)
    --tiku-on NAME      a TIKU node's speed switches on, by name, before the offs; for the proofs mcu-lead.always-back
                        (every lead set back a step short of its DSP's end), dsps-apart.always-back (the C-DSP set back
                        in every window), dsps-apart.fall-back (the A-DSP's every stall beside a window taken as its
                        fallback), dsps-apart.idle-reaches (the A-DSP's every run beside a window that ends gated taken
                        as ended by an event), dsps-apart.first-blocks (the C-DSP's first run in a window in its blocks,
                        on as the node is built), dsps-apart.first-blocks.after[.N] (that run in its blocks only once it
                        is still going N steps past the window's top, 16 by default), mcu-lead.closed-loops (a counted
                        delay loop the MCU's part of a lead meets taken in closed form over the lead's steps, on as the
                        node is built), mcu-lead.quiet-devices (the MCU's quiet accesses to the interrupt controllers,
                        the trace window, the CTSI's MCU timer and the serial bus's status kept in a lead, on as the
                        node is built), mcu-lead.mask-check[.N] (every translated run's TLB checked against the TLB with
                        no masking, the masking turned at random between runs, N its seed; `mcuxlat` counts any that
                        differ); both options may be repeated and add up, a name turned both on and off refused
    --mcu-xlat MODE     the MCU's code: on translated (as the node is built, in LLE mode), off interpreted, check both
                        in lockstep (every translated run checked against the interpreter); prints `mcuxlat` lines
    --mcu-xlat-sched S  how the MCU's blocks are made (comma-separated): on the machine's thread, at their N-th
                        meeting, each compile held up to MAXUS us; the IR's clean-up and width rules on or off; a making
                        that lacks a page made again or kept; Cranelift's optimisation level and register allocator;
                        runs past the quiet device phases or not; the code arena; the static branches a block follows
    --xlat MODE         the DSP's translated code, its counts printed after the run: machine (the default: the desktop
                        executor, compiling on its own thread), off, safe (a safe-Rust executor), native (Cranelift);
                        natively also sched:SPEC (each block's code released on a schedule that delays, reorders or
                        starves the compile queue: `ngfxe_xlat_testkit::sched`), wire:SPEC (each making through bytes,
                        as the browser's second worker; wire1:SPEC one round a making), thread:MAXUS[:SEED] (compiles on
                        their own thread, each held a pseudo-random 0..=MAXUS us first; SEED default 1)
           NGFXE_MCU_XLAT and NGFXE_MCU_XLAT_SCHED set the two MCU switches' defaults (an argument overrides them);
           NGFXE_MCU_AB=SLICE runs the MCU translator's in-process A/B, paused and running in turns of SLICE steps.
  ab       two commands that print the whole-run `speed` line (ngfxe run --speed-every, `run`), alternately N times
           (default 5): the medians of CPU time (of wall time for a side that prints none: ngfxe run) and B's speed as
           a multiple of A's (paired, and of the medians)
  exact    a speed lever's exactness: each class (every LLE class, or those --only names) from its held state with its
           keys, in two machines of this process: the reference with --against's `run` switches (default `--mcu-wait
           off`) and the machine as built with --with's (a lever off by default), to N points over its stretch
           (default 5); compares their snapshots byte for byte, their stops, and at the end the sound and the lines
           folded; exit 1 when one differs; each side's cost beside it, the machine thread's CPU cycles,
           the two taking turns; --ngfxe as for classes
  tiku     a TIKU machine timed, in a binary built with the feature tiku (`cargo run -p ngfxe-bench --features tiku`;
           `cargo xtask bench` builds none): BUILD's plain MCU image laid raw on its first board and run to step N;
           every M steps (default 10 M) the stretch's wall time and steps per second; at the end the three stretches
           the DSPs mark (held, the boot to B8, idle)
  same     whether the bench runs the machine the command line runs (the feature tiku): each TIKU class (--only, else
           every one held at a state reached by presses; --classes FILE, default classes-tiku.toml) has its held state
           made by --ngfxe EXE (the cache's) and by this bench's run from power-on with the same presses and options,
           then its stretch (--steps N, else the class's) from that state by both; each pair compared byte for byte,
           their SHA-256s printed; exit 1 when one differs";

/// The command line's entry: the command's exit code.
pub(crate) fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("run") => done(run::run(&args[1..])),
        #[cfg(feature = "tiku")]
        Some("tiku") => done(crate::tiku::run(&args[1..])),
        #[cfg(feature = "upp-omap1")]
        Some("phone") => done(crate::phone::main(&args[1..])),
        Some("ab") => done(ab_cmd(&args[1..])),
        Some("exact") => match exact_ask(&args[1..]) {
            Ok(ask) => verdict(exact::exact(&ask)),
            Err(e) => usage(&e),
        },
        Some("classes") => match classes_ask(&args[1..]) {
            Ok(ask) => verdict(classes::classes(&ask)),
            Err(e) => usage(&e),
        },
        #[cfg(feature = "tiku")]
        Some("same") => match same_ask(&args[1..]) {
            Ok(ask) => verdict(crate::same::same(&ask)),
            Err(e) => usage(&e),
        },
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

/// A command line its command refused, in its words: exit 2.
fn usage(e: &str) -> ExitCode {
    eprintln!("ngfxe-bench: {e}");
    ExitCode::from(2)
}

/// A command's verdict: 0 done, 1 a failure (in its words) or a class under the gate.
fn verdict(r: Result<bool, String>) -> ExitCode {
    match r {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("ngfxe-bench: {e}");
            ExitCode::from(1)
        }
    }
}

fn done(r: Result<(), String>) -> ExitCode {
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("ngfxe-bench: {e}");
            ExitCode::from(1)
        }
    }
}

/// A command given as one string: the program, then its arguments, split at white space.
fn cmd_of(s: &str) -> Result<ab::Cmd, String> {
    let mut w = s.split_whitespace();
    let exe = w.next().ok_or("an empty command")?;
    Ok(ab::Cmd {
        exe: exe.into(),
        args: w.map(str::to_owned).collect(),
    })
}

fn ab_cmd(args: &[String]) -> Result<(), String> {
    let (mut a, mut b, mut reps) = (None, None, 5usize);
    let mut it = args.iter();
    while let Some(x) = it.next() {
        let mut value = || it.next().cloned().ok_or_else(|| format!("{x} needs a value"));
        match x.as_str() {
            "--a" => a = Some(cmd_of(&value()?)?),
            "--b" => b = Some(cmd_of(&value()?)?),
            "--reps" => reps = value()?.parse().map_err(|_| "--reps: not a number")?,
            other => return Err(format!("unknown argument `{other}`")),
        }
    }
    let (a, b) = (a.ok_or("ab needs --a")?, b.ok_or("ab needs --b")?);
    println!("A: {}\nB: {}", a.line(), b.line());
    let r = ab::interleave(&a, &b, reps, |l| println!("{l}"))?;
    println!(
        "ab        A {:.2} M/s ({:.3} s), B {:.2} M/s ({:.3} s): B = {:.3} x A paired, {:.3} x the medians ({} \
         interleaved reps, {})",
        r.a_rate(),
        ab::AbResult::cpu_s(&r.a),
        r.b_rate(),
        ab::AbResult::cpu_s(&r.b),
        r.paired(),
        r.ratio(),
        reps,
        r.measure()
    );
    let (wp, wm) = r.wall_paired();
    println!("abwall    B = {wp:.3} x A paired, {wm:.3} x the medians (wall time)");
    Ok(())
}

/// `exact`'s command line: what it asks, or why the line is refused (a usage refusal, exit 2).
fn exact_ask(args: &[String]) -> Result<exact::Ask, String> {
    let mut ask = exact::Ask {
        file: PathBuf::from("tools/measure/ngfxe-bench/classes.toml"),
        only: Vec::new(),
        points: 5,
        against: vec![String::from("--mcu-wait"), String::from("off")],
        with: Vec::new(),
        ngfxe: None,
    };
    let mut it = args.iter();
    while let Some(x) = it.next() {
        let mut value = || it.next().cloned().ok_or_else(|| format!("usage: {x} needs a value"));
        match x.as_str() {
            "--only" => ask.only = value()?.split(',').map(str::to_owned).collect(),
            "--points" => {
                ask.points = value()?
                    .parse()
                    .ok()
                    .filter(|&n| n > 0)
                    .ok_or("usage: --points: a count")?;
            }
            "--against" => ask.against = value()?.split_whitespace().map(str::to_owned).collect(),
            "--with" => ask.with = value()?.split_whitespace().map(str::to_owned).collect(),
            "--classes" => ask.file = PathBuf::from(value()?),
            "--ngfxe" => ask.ngfxe = Some(PathBuf::from(value()?)),
            other => return Err(format!("usage: unknown argument `{other}`")),
        }
    }
    Ok(ask)
}

/// `same`'s command line: what it asks, or why the line is refused (a usage refusal, exit 2).
#[cfg(feature = "tiku")]
fn same_ask(args: &[String]) -> Result<crate::same::Ask, String> {
    let mut ask = crate::same::Ask {
        file: PathBuf::from("tools/measure/ngfxe-bench/classes-tiku.toml"),
        only: Vec::new(),
        ngfxe: PathBuf::new(),
        steps: None,
    };
    let mut it = args.iter();
    while let Some(x) = it.next() {
        let mut value = || it.next().cloned().ok_or_else(|| format!("usage: {x} needs a value"));
        match x.as_str() {
            "--only" => ask.only = value()?.split(',').map(str::to_owned).collect(),
            "--classes" => ask.file = PathBuf::from(value()?),
            "--ngfxe" => ask.ngfxe = PathBuf::from(value()?),
            "--steps" => {
                let v = value()?;
                ask.steps = Some(
                    ngfxe_emu_spec::count::parse_count_all(&v).ok_or_else(|| format!("usage: --steps {v}: a count"))?,
                );
            }
            other => return Err(format!("usage: unknown argument `{other}`")),
        }
    }
    if ask.ngfxe.as_os_str().is_empty() {
        return Err(String::from(
            "usage: same needs --ngfxe EXE, a built ngfxe with the feature tiku",
        ));
    }
    Ok(ask)
}

/// `classes`'s command line: what it asks, with one comparison named, or why the line is refused (a usage refusal,
/// exit 2).
fn classes_ask(args: &[String]) -> Result<classes::Ask, String> {
    let mut ask = classes::Ask {
        file: PathBuf::from("tools/measure/ngfxe-bench/classes.toml"),
        only: Vec::new(),
        reps: 5,
        gate: None,
        json: None,
        verbose: false,
        wasm: None,
        browser: None,
        aa: false,
        base: None,
        floors: None,
        ngfxe: None,
    };
    let mut reps = None;
    let (mut dist, mut node, mut call, mut web) = (None, None, 1_000_000u64, None);
    let mut it = args.iter();
    while let Some(x) = it.next() {
        let mut value = || it.next().cloned().ok_or_else(|| format!("usage: {x} needs a value"));
        match x.as_str() {
            "--only" => ask.only = value()?.split(',').map(str::to_owned).collect(),
            "--reps" => reps = Some(value()?.parse().map_err(|_| "usage: --reps: not a number")?),
            "--gate" => ask.gate = Some(value()?.parse().map_err(|_| "usage: --gate: not a ratio")?),
            "--json" => ask.json = Some(PathBuf::from(value()?)),
            "--classes" => ask.file = PathBuf::from(value()?),
            "--verbose" => ask.verbose = true,
            "--aa" => ask.aa = true,
            "--base" => ask.base = Some(PathBuf::from(value()?)),
            "--floors" => ask.floors = Some(PathBuf::from(value()?)),
            "--ngfxe" => ask.ngfxe = Some(PathBuf::from(value()?)),
            "--wasm" => dist = Some(PathBuf::from(value()?)),
            "--browser" => web = Some(PathBuf::from(value()?)),
            "--node" => node = Some(PathBuf::from(value()?)),
            "--call" => {
                call = ngfxe_emu_spec::count::parse_count_all(&value()?)
                    .filter(|&n| n > 0)
                    .ok_or("usage: --call: a count of steps")?;
            }
            other => return Err(format!("usage: unknown argument `{other}`")),
        }
    }
    // the A/A's rounds are its samples: a 5th percentile wants many
    ask.reps = reps.unwrap_or(if ask.aa { 20 } else { 5 });
    match [ask.aa, ask.base.is_some(), dist.is_some(), web.is_some()]
        .iter()
        .filter(|x| **x)
        .count()
    {
        0 => return Err(String::from(classes::NO_COMPARISON)),
        1 => {}
        _ => {
            return Err(String::from(
                "usage: --aa, --base, --wasm and --browser are four different A/Bs: one at a time",
            ));
        }
    }
    let node_exe = |node: Option<PathBuf>| {
        node.or_else(|| ngfxe_host::roots::process_env("NGFXE_NODE").map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("node"))
    };
    match (dist, web) {
        (Some(_), Some(_)) => return Err(String::from("usage: --wasm or --browser, not both")),
        (Some(dist), None) => {
            ask.wasm = Some(classes::Wasm {
                dist,
                node: node_exe(node),
                call,
            });
        }
        (None, Some(dist)) => {
            ask.browser = Some(classes::Browser {
                dist,
                node: node_exe(node),
            });
        }
        (None, None) if node.is_some() => return Err(String::from("usage: --node goes with --wasm or --browser")),
        (None, None) => {}
    }
    Ok(ask)
}
