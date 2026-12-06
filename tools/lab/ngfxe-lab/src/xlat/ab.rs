// SPDX-License-Identifier: MPL-2.0

//! The translator's measurements: the interleaved A/B (the interpreter and the translator, warm, alternated in one
//! process, their medians; ns an instruction all-in; the projection to the real-time targets) and a block entry's cost
//! (a loop of one block, linked and not). Run on a quiet machine; anywhere else a run only checks the tool.

use ngfxe_xlat_c55x::C55x;
use ngfxe_xlat_c55x::dispatch::{DispatchOptions, Dispatcher};

use ngfxe_cpu_c55x::Lead3;
use ngfxe_testkit::cpu::wall_secs;
use ngfxe_xlat::exec::{Executor, Safe};
use ngfxe_xlat_testkit::replay::{RamBus, ReplayOptions, World, loop_world, replay, translator};

use super::{arg, flag, load_world, opts_of, show};

/// A call's DSP instructions a guest second — the DSP stopped 4.66 M times a guest second, 6.5 instructions a run
/// \[C:run\] — and the machine's time outside the DSP a guest second (0.21 s), for the projection.
const CALL_INSTR_PER_S: f64 = 4.66e6 * 6.5;
const OUTSIDE_S: f64 = 0.21;

/// `ab WORLD... [--rounds N] [--exec safe|native]`.
pub(crate) fn ab_cmd(args: &[String]) {
    let rounds: usize = arg(args, "--rounds").and_then(|v| v.parse().ok()).unwrap_or(5);
    let exec = arg(args, "--exec").unwrap_or("safe").to_owned();
    let worlds: Vec<String> = args[2..].iter().take_while(|a| !a.starts_with("--")).cloned().collect();
    for path in worlds {
        let w = load_world(&path, args);
        match exec.as_str() {
            "safe" => ab(&w, &path, args, rounds, Safe::new, |_| {
                "the safe-Rust executor".to_owned()
            }),
            "native" => ab(
                &w,
                &path,
                args,
                rounds,
                || {
                    ngfxe_xlat_native::Native::new(ngfxe_xlat_native::NativeOptions {
                        opt_level: match arg(args, "--opt") {
                            Some("none") => "none",
                            _ => "speed",
                        },
                        chain: !flag(args, "--no-code-links"),
                        ..ngfxe_xlat_native::NativeOptions::default()
                    })
                    .expect("the native executor")
                },
                |x: &ngfxe_xlat_native::Native<C55x>| {
                    let mut s = String::new();
                    let _ = <_ as Executor<C55x>>::report(x, &mut s);
                    s.trim().to_owned()
                },
            ),
            other => panic!("no executor `{other}`: safe or native"),
        }
    }
}

/// The median of `v` (the mean of the middle two for an even count); NaN for none.
pub(crate) fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    let n = v.len();
    match n {
        0 => f64::NAN,
        _ if n % 2 == 1 => v[n / 2],
        _ => f64::midpoint(v[n / 2 - 1], v[n / 2]),
    }
}

/// A call's real-time factor at `ns` an instruction (the DSP's) plus the time outside it.
fn real_time(ns: f64) -> f64 {
    1.0 / (CALL_INSTR_PER_S * ns * 1e-9 + OUTSIDE_S)
}

fn ab<E: Executor<C55x>>(
    w: &World,
    name: &str,
    args: &[String],
    rounds: usize,
    make: impl Fn() -> E,
    info: impl Fn(&E) -> String,
) {
    let o = opts_of(args);
    let ox = ReplayOptions {
        translate: true,
        lockstep: false,
        diag: false,
        ..o
    };
    let oi = ReplayOptions { translate: false, ..ox };
    // the cold run: every block translated and compiled as it is met
    let mut xl = translator(make(), &ox);
    let cold = replay(w, None, &mut xl, ox, &wall_secs);
    show("translated (cold)", &cold);
    println!("  executor: {}", info(&xl.exec));
    // the rounds: the interpreter and the warm translator alternated
    let (mut ti, mut tx) = (Vec::new(), Vec::new());
    let mut last = None;
    for _ in 0..rounds.max(1) {
        let mut xi = translator(Safe::new(), &oi);
        let ri = replay(w, None, &mut xi, oi, &wall_secs);
        // this run's counts alone (the cache kept warm)
        xl.stats = ngfxe_xlat_c55x::dispatch::Stats::default();
        let rx = replay(w, None, &mut xl, ox, &wall_secs);
        // `--no-check`: a measurement of an inexact experiment (a lever's upper bound), its end state not compared
        if !flag(args, "--no-check") {
            assert_eq!(
                (ri.lead3, ri.mem, ri.instructions),
                (rx.lead3, rx.mem, rx.instructions),
                "the translated run ends where the interpreter's does"
            );
        }
        ti.push(ri.seconds);
        tx.push(rx.seconds);
        last = Some(rx);
    }
    let rx = last.expect("a round");
    let (mi, mx) = (median(ti), median(tx));
    let n = rx.instructions as f64;
    let share = rx.coverage();
    let (nsi, nsx) = (mi * 1e9 / n, mx * 1e9 / n);
    // the translated part alone: the untranslated share at the interpreter's rate taken out
    let nsb = (mx - mi * (1.0 - share)) * 1e9 / (n * share).max(1.0);
    let entries = rx.dispatch.entries.max(1) as f64;
    println!(
        "{name}: interpreter {nsi:.2} ns/instr, translated {nsx:.2} ns/instr all-in (x{:.2}); the translated part {nsb:.2} \
         ns/instr; {:.1} instructions a block entry ({} entries, {} linked); coverage {:.2} %; medians of {} rounds",
        mi / mx,
        n * share / entries,
        rx.dispatch.entries,
        rx.dispatch.linked,
        100.0 * share,
        rounds.max(1)
    );
    println!(
        "  projection (a call, {:.1} M DSP instructions and {OUTSIDE_S} s outside it a guest second): the interpreter \
         {:.2}x real time, the translator {:.2}x; the targets 2.5x (minimum: ~8 ns an instruction all-in) and 4.5x \
         (goal: 2.4-4.7 ns)",
        CALL_INSTR_PER_S / 1e6,
        real_time(nsi),
        real_time(nsx)
    );
}

/// `abx WORLD... --a "FLAGS" --b "FLAGS" [--rounds N] [--cycles]`: two translators over the desktop executor, each made
/// with its own flags (as the command line's), warmed, then their replays alternated in one process (A then B, B then
/// A) — each round's B/A of the translated replay's time; the median of the rounds' ratios, the medians of each side's
/// ns an instruction (`--cycles`: the thread's own cycles an instruction, where the host counts them; where it does
/// not, the report says so and keeps to the wall's ns). A loaded host's drift cancels.
pub(crate) fn abx_cmd(args: &[String]) {
    let rounds: usize = arg(args, "--rounds").and_then(|v| v.parse().ok()).unwrap_or(9);
    // `--cycles`: the thread's own cycles (billions) rather than the wall's seconds, where the host has the counter
    let cycles = flag(args, "--cycles") && ngfxe_testkit::cpu::thread_cycles().is_some();
    if flag(args, "--cycles") && !cycles {
        println!("abx: no thread cycle counter on this host: the rounds are timed by the wall clock, in ns");
    }
    let unit = if cycles { "cycles/instr" } else { "ns/instr" };
    let split = |k: &str| -> Vec<String> {
        let mut v = alloc_args();
        v.extend(arg(args, k).unwrap_or("").split_whitespace().map(str::to_owned));
        v
    };
    let (fa, fb) = (split("--a"), split("--b"));
    let worlds: Vec<String> = args[2..].iter().take_while(|a| !a.starts_with("--")).cloned().collect();
    let native = |f: &[String]| {
        ngfxe_xlat_native::Native::new(ngfxe_xlat_native::NativeOptions {
            chain: !flag(f, "--no-code-links"),
            ..ngfxe_xlat_native::NativeOptions::default()
        })
        .expect("the native executor")
    };
    for path in worlds {
        let w = load_world(&path, args);
        let (oa, ob) = (opts_of(&fa), opts_of(&fb));
        let warm = |o: ReplayOptions| ReplayOptions {
            translate: true,
            lockstep: false,
            diag: false,
            ..o
        };
        let (oa, ob) = (warm(oa), warm(ob));
        let mut xa = translator(native(&fa), &oa);
        let mut xb = translator(native(&fb), &ob);
        let ca = replay(&w, None, &mut xa, oa, &wall_secs);
        let cb = replay(&w, None, &mut xb, ob, &wall_secs);
        assert_eq!((ca.lead3, ca.mem), (cb.lead3, cb.mem), "A and B end alike");
        let n = ca.instructions as f64;
        let (mut ta, mut tb, mut r) = (Vec::new(), Vec::new(), Vec::new());
        for k in 0..rounds {
            let clock: &dyn Fn() -> f64 = if cycles { &super::gcycles } else { &wall_secs };
            let one = |x: &mut Dispatcher<ngfxe_xlat_native::Native<C55x>>, o: ReplayOptions| {
                x.stats = ngfxe_xlat_c55x::dispatch::Stats::default();
                replay(&w, None, x, o, clock).seconds
            };
            let (a, b) = if k % 2 == 0 {
                let a = one(&mut xa, oa);
                (a, one(&mut xb, ob))
            } else {
                let b = one(&mut xb, ob);
                (one(&mut xa, oa), b)
            };
            // the clock's units an instruction: ns of the wall's seconds, cycles of the thread's billions
            ta.push(a * 1e9 / n);
            tb.push(b * 1e9 / n);
            r.push(b / a);
        }
        println!(
            "{path}: A [{}] {:.2} {unit}, B [{}] {:.2} {unit} (medians of {rounds}); B/A paired median {:.4} (x{:.3} for B); cold A {:.3} s B {:.3} s; A's executor {} B's {}",
            fa[1..].join(" "),
            median(ta),
            fb[1..].join(" "),
            median(tb),
            median(r.clone()),
            1.0 / median(r),
            ca.seconds,
            cb.seconds,
            {
                let mut s = String::new();
                let _ = <_ as Executor<C55x>>::report(&xa.exec, &mut s);
                s.trim().replace("xlat      native: ", "")
            },
            {
                let mut s = String::new();
                let _ = <_ as Executor<C55x>>::report(&xb.exec, &mut s);
                s.trim().replace("xlat      native: ", "")
            }
        );
    }
}

/// An argument list's head (the program and a command), for a side's flags parsed as a command line.
fn alloc_args() -> Vec<String> {
    vec![String::from("ngfxe-lab xlat"), String::from("abx")]
}

/// `entry [--exec safe|native] [--bundles N] [--runs N]`: a loop of `N` bundles (N - 1 `NOP`s and a branch back) as one
/// block, run `runs` times — linked to itself (one dispatcher call) and entered anew each time (a call each).
pub(crate) fn entry_cmd(args: &[String]) {
    let exec = arg(args, "--exec").unwrap_or("safe").to_owned();
    match exec.as_str() {
        "safe" => entry(args, Safe::new),
        "native" => entry(args, || {
            ngfxe_xlat_native::Native::new(ngfxe_xlat_native::NativeOptions::default()).expect("the native executor")
        }),
        other => panic!("no executor `{other}`: safe or native"),
    }
}

fn entry<E: Executor<C55x>>(args: &[String], make: impl Fn() -> E) {
    let bundles: u32 = arg(args, "--bundles").and_then(|v| v.parse().ok()).unwrap_or(1).max(1);
    let runs: u64 = arg(args, "--runs").and_then(|v| v.parse().ok()).unwrap_or(2_000_000);
    let quiet = flag(args, "--quiet");
    let fresh = |make: &dyn Fn() -> E, chain: bool| -> (Box<Lead3<RamBus>>, RamBus, Dispatcher<E>) {
        let (core, bus) = loop_world(bundles);
        let xl = Dispatcher::new(
            make(),
            DispatchOptions {
                chain,
                links_in_code: !flag(args, "--no-code-links"),
                ..DispatchOptions::default()
            },
        );
        (core, bus, xl)
    };
    for chain in [true, false] {
        let (mut core, mut bus, mut xl) = fresh(&make, chain);
        // warm: the block made
        let _ = xl.try_run(&mut core, &mut bus, u64::from(bundles), None);
        let t0 = wall_secs();
        let mut done = 0u64;
        let want = runs * u64::from(bundles);
        while done < want {
            match xl.try_run(&mut core, &mut bus, want - done, None) {
                Ok(n) => done += n,
                Err(why) => panic!("no block ran: {why}"),
            }
        }
        let s = wall_secs() - t0;
        let e = xl.stats.entries.max(1) as f64;
        if !quiet {
            println!(
                "a {bundles}-bundle loop, {}: {:.2} ns a block run, {:.2} ns a bundle ({} runs, {} entries, {} linked, {} in the blocks' code)",
                if chain { "linked" } else { "entered anew (no links)" },
                s * 1e9 / e,
                s * 1e9 / done as f64,
                runs,
                xl.stats.entries,
                xl.stats.linked,
                xl.stats.hops
            );
        }
    }
}
