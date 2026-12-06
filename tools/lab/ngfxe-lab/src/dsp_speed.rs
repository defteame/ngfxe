// SPDX-License-Identifier: MPL-2.0

//! **The DSP core's speed baseline**: nanoseconds an instruction of `ngfxe-cpu-c55x` on the bare harness, with
//! pre-decode (the default) and without it (`Lead3::set_predecode(false)`: every step decodes its bundle afresh), on
//! two mixes —
//!
//! - **the reached mix**: each build's boot from the reset vector to `main`'s first idle and each live handler from
//!   that idle to its `RETI` or its stop (the trials' paths, `tests/src/lead3.rs`), run untraced;
//! - **the call mix**: the codec and equaliser kernels of a call, through the trials' kernel harness with its first
//!   cut's synthetic inputs — the kernels that return, and the circular FIR's loop to a budget (the rest stop early on
//!   the first cut's inputs and are left out).
//!
//! **A measurement belongs on a quiet machine**; anywhere else a run only checks that the harness works. Run it as
//! `cargo run --profile bench -p ngfxe-lab -- dsp-speed`: the `bench` profile is release with fat LTO and no debug
//! assertions, as `cargo xtask bench` measures (what ships); the `gate` profile keeps debug assertions and overflow
//! checks, and the report names which ran. It prints the JSON report and writes
//! it to `NGFXE_SPEED_OUT` (a file outside the tree) or to `dsp-speed.json` in the system's temporary directory. Each
//! figure is the fastest of `NGFXE_SPEED_REPS` runs (default 3), instructions retired over the wall time of the
//! stepping loop alone (a run's setup -- the die's bus, the idle's restore, the kernel's inputs -- left out); a mix's
//! figure is its parts' weighted by their instructions. The dies are read at test time (loud skip without them).

use std::time::{Duration, Instant};

use ngfxe_testkit::trial::Trial;

use ngfxe_c55x_kit::dct4::BARE_PERIPHERALS;
use ngfxe_c55x_kit::dct4::call::{Ended, call};
use ngfxe_cpu_c55x::{BareBus, Config, LEAD3_SECTION, Lead3, Step};
use ngfxe_emu_core::{IrqInputs, Processor};
use ngfxe_fw_mcu::dsp::dsp_image;
use ngfxe_tests::die;
use ngfxe_tests::lead3::{self, End, LIVE};
use ngfxe_tests::rig;
use serde_json::{Value, json};

/// The circular FIR's budget in the call mix: its loop, not its (synthetic) end.
const FIR_BUDGET: u64 = 200_000;

/// The fastest of `reps` runs of `run` (which returns the instructions it retired and the time its stepping loop took,
/// its setup left out): (instructions, ns an instruction).
fn fastest(reps: u64, mut run: impl FnMut() -> (u64, Duration)) -> (u64, f64) {
    let mut best = f64::INFINITY;
    let mut n = 0;
    for _ in 0..reps {
        let (k, t) = run();
        n = k;
        best = best.min(t.as_nanos() as f64 / n.max(1) as f64);
    }
    (n, best)
}

/// The boot, untraced: steps from the reset vector until the core idles or stops; the instructions retired and the
/// loop's time.
fn boot(nor: &[u8], predecode: bool) -> (u64, Duration) {
    let mut bus = ngfxe_c55x_kit::dct4::die(nor).with_peripherals(&BARE_PERIPHERALS);
    let mut core: Lead3<BareBus> = Lead3::new(Config::lead3());
    core.set_predecode(predecode);
    let t0 = Instant::now();
    while core.instret() < lead3::BOOT_BUDGET {
        match core.step(&mut bus) {
            Step::Ran => {}
            Step::Idle | Step::Stopped => break,
        }
    }
    (core.instret(), t0.elapsed())
}

/// A handler, untraced, from the idle `snap`: the request raised (its IER bit set where the idle leaves it clear),
/// then exactly the `n` instructions the traced run retired to its end; the instructions and the loop's time.
fn handler(snap: &[u8], bus0: &BareBus, vector: u8, n: u64, predecode: bool) -> (u64, Duration) {
    let mut core: Lead3<BareBus> = Lead3::new(Config::lead3());
    ngfxe_emu_state::load(LEAD3_SECTION.name, &mut core, snap).expect("the lead3 section loads");
    core.set_predecode(predecode);
    let mut bus = bus0.clone();
    let (i, m) = if vector < 16 {
        (0, 1u16 << vector)
    } else {
        (1, 1u16 << (vector - 16))
    };
    core.regs_mut().ier[i] |= m;
    core.set_irq_inputs(IrqInputs(1 << vector));
    let i0 = core.instret();
    let t0 = Instant::now();
    while core.instret() - i0 < n {
        match core.step(&mut bus) {
            Step::Ran => {}
            Step::Idle | Step::Stopped => break,
        }
        if core.last().entry.is_some() {
            core.set_irq_inputs(IrqInputs::NONE);
        }
    }
    (core.instret() - i0, t0.elapsed())
}

/// A kernel through the harness from the idle `snap` with the first cut's inputs: the instructions, how it ended, and
/// the call's time.
fn kernel(snap: &[u8], bus0: &BareBus, entry: u32, budget: u64, predecode: bool) -> (u64, Ended, Duration) {
    let mut core: Lead3<BareBus> = Lead3::new(Config::lead3());
    ngfxe_emu_state::load(LEAD3_SECTION.name, &mut core, snap).expect("the lead3 section loads");
    core.regs_mut().idle = false;
    core.set_predecode(predecode);
    let mut bus = bus0.clone();
    lead3::inputs(&mut core, &mut bus);
    let t0 = Instant::now();
    let rep = call(&mut core, &mut bus, entry, budget);
    (rep.instructions, rep.ended, t0.elapsed())
}

/// One mix's figures: (instructions, ns an instruction with pre-decode, without).
fn figure(instructions: u64, with: f64, without: f64) -> Value {
    json!({
        "instructions": instructions,
        "ns_per_instruction": { "predecode": with, "decode_every_step": without },
        "predecode_speedup": without / with,
    })
}

/// The instruction-weighted mean of `parts`' (instructions, ns) — the mix's own ns an instruction.
fn weighted(parts: &[(u64, f64)]) -> f64 {
    let n: u64 = parts.iter().map(|p| p.0).sum();
    parts.iter().map(|(k, ns)| *k as f64 * ns).sum::<f64>() / n.max(1) as f64
}

/// The instrument's one run: the speed baseline.
pub(crate) fn trials() -> Vec<Trial> {
    vec![Trial::test(
        "dsp-speed: the DSP core's ns an instruction on the bare harness, with and without pre-decode (a measurement \
         on a quiet machine, a smoke check anywhere else)",
        || {
            dsp_speed_baseline();
            Ok(())
        },
    )]
}

fn dsp_speed_baseline() {
    let reps = crate::speed_reps();
    let mut builds = Vec::new();
    let (mut reached_on, mut reached_off, mut calls_on, mut calls_off) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for build in rig::builds() {
        let Some(path) = die(build) else {
            println!("dsp_speed: SKIP {build}: no die in NGFXE_CACHE/dies (a loud skip)");
            continue;
        };
        let nor = std::fs::read(&path).unwrap();
        let img = dsp_image(&nor).unwrap();
        // the boot, both ways
        let (n_boot, boot_on) = fastest(reps, || boot(&nor, true));
        let (_, boot_off) = fastest(reps, || boot(&nor, false));
        reached_on.push((n_boot, boot_on));
        reached_off.push((n_boot, boot_off));
        // the idle the handlers start from, and their lengths from the traced runner (the same paths)
        let mut traced = lead3::boot(build, &nor, img.boot.init.unwrap(), img.boot.main.unwrap());
        assert!(traced.gate.is_some(), "{build}: the boot reached its first idle");
        let snap = lead3::snapshot(&mut traced.core);
        let bus0 = traced.bus.inner.clone();
        let mut isrs = Vec::new();
        let (mut isr_on, mut isr_off) = (Vec::new(), Vec::new());
        for v in LIVE {
            let r = lead3::isr(build, &snap, &traced.bus, v);
            let n = r.to_entry.unwrap_or(0) + r.instructions;
            let (got, on) = fastest(reps, || handler(&snap, &bus0, v, n, true));
            let (_, off) = fastest(reps, || handler(&snap, &bus0, v, n, false));
            assert_eq!(got, n, "{build} v{v}: the untraced run retires what the traced one did");
            let end = match r.end {
                End::Reti(_) => "reti",
                End::Stop(_) => "stop",
                End::SelfLoop(_) => "loop",
                End::Idle(_) => "idle",
                End::Budget(_) => "budget",
            };
            isrs.push(json!({ "vector": v, "end": end, "figure": figure(n, on, off) }));
            isr_on.push((n, on));
            isr_off.push((n, off));
        }
        reached_on.extend(isr_on.iter().copied());
        reached_off.extend(isr_off.iter().copied());
        // the call mix
        let mut kernels = Vec::new();
        for &(entry, role) in lead3::kernels_of(build).unwrap_or(&[]) {
            let fir = role == "circular FIR";
            let budget = if fir { FIR_BUDGET } else { 2_000_000 };
            let (n, ended, _) = kernel(&snap, &bus0, entry, budget, true);
            if !matches!(ended, Ended::Returned) && !fir {
                continue;
            }
            let timed = |predecode| {
                let (k, _, t) = kernel(&snap, &bus0, entry, budget, predecode);
                (k, t)
            };
            let (_, on) = fastest(reps, || timed(true));
            let (_, off) = fastest(reps, || timed(false));
            kernels.push(json!({ "entry": format!("{entry:06X}"), "role": role, "figure": figure(n, on, off) }));
            calls_on.push((n, on));
            calls_off.push((n, off));
        }
        builds.push(json!({
            "build": build,
            "boot": figure(n_boot, boot_on, boot_off),
            "handlers": isrs,
            "kernels": kernels,
        }));
    }
    let mix = |on: &[(u64, f64)], off: &[(u64, f64)]| figure(on.iter().map(|p| p.0).sum(), weighted(on), weighted(off));
    let report = json!({
        "what": "ngfxe-cpu-c55x on the bare harness: ns an instruction, the fastest of the runs, with pre-decode and \
                 decoding every step",
        "measurement": "a smoke check unless run on a quiet machine",
        "profile": if cfg!(debug_assertions) { "debug assertions on (dev or gate)" } else { "release" },
        "reps": reps,
        "reached_mix": mix(&reached_on, &reached_off),
        "call_mix": mix(&calls_on, &calls_off),
        "builds": builds,
    });
    let text = serde_json::to_string_pretty(&report).unwrap();
    println!("{text}");
    let out = std::env::var_os("NGFXE_SPEED_OUT")
        .map_or_else(|| std::env::temp_dir().join("dsp-speed.json"), std::path::PathBuf::from);
    std::fs::write(&out, &text).unwrap();
    println!("dsp_speed: the report is at {}", out.display());
    assert!(!builds.is_empty() || rig::builds().iter().all(|b| die(b).is_none()));
}
