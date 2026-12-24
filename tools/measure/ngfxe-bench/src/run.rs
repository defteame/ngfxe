// SPDX-License-Identifier: MPL-2.0

//! `run`: the Rust machine alone, a side of every A/B, on a die from power-on or a snapshot for N steps, with the
//! classes' machine options in `ngfxe run`'s spelling (`--net off|gprs=1`, `--camera FILE|pattern|none`,
//! `--keys STEP:KEY[:HOLD],…`), quiet (the models' lines not formatted), and `ngfxe run`'s `speed` lines at the end, so
//! the A/B reads both sides alike. The machine and its runner are [`crate::machine`]'s, shared with the wasm module;
//! this side reads the files and keeps the clocks.

use std::time::Instant;

use ngfxe_digest::fnv::fnv1a64_of;
use ngfxe_emu_machine::RunStop;
use ngfxe_testkit::cpu;

use crate::machine::{self, BenchRunner, Proxy, Pump};

/// The speed meter: every `every` steps (checked where the network pump runs, every 4,096) and for the whole run, steps
/// per second of wall and of process CPU time; each stretch's line also gives the machine's thread's CPU time, what the
/// stretch costs on a core of its own whatever else the host runs.
struct Speed {
    every: u64,
    next: u64,
    t0: Instant,
    c0: Option<u64>,
    s0: u64,
    tl: Instant,
    cl: Option<u64>,
    sl: u64,
    /// The machine's thread's CPU time at the start, and at the last line, nanoseconds (0: the host has no such clock).
    th0: u64,
    thl: u64,
}

impl Speed {
    fn start(every: u64, steps: u64) -> Speed {
        let (t, c) = (Instant::now(), cpu::process_cpu_ns());
        Speed {
            every,
            next: if every == 0 { u64::MAX } else { steps + every },
            t0: t,
            c0: c,
            s0: steps,
            tl: t,
            cl: c,
            sl: steps,
            th0: cpu::thread_cpu_ns().unwrap_or(0),
            thl: cpu::thread_cpu_ns().unwrap_or(0),
        }
    }

    fn report(&mut self, steps: u64, whole: bool) {
        let (t, c) = (Instant::now(), cpu::process_cpu_ns());
        let ds = steps - if whole { self.s0 } else { self.sl };
        let w = t.duration_since(if whole { self.t0 } else { self.tl }).as_secs_f64();
        let p = match (if whole { self.c0 } else { self.cl }, c) {
            (Some(a), Some(b)) => Some(b.saturating_sub(a) as f64 / 1e9),
            _ => None,
        };
        let rate = |s: f64| if s > 0.0 { ds as f64 / s / 1e6 } else { 0.0 };
        let head = if whole {
            format!("the run, {ds}")
        } else {
            format!("step {steps}")
        };
        let th = cpu::thread_cpu_ns().unwrap_or(0);
        // a stretch's line: the machine's thread's share of it
        let thread = if !whole && self.thl != 0 && th != 0 {
            format!(
                ", the machine's thread {:.3} s",
                th.saturating_sub(self.thl) as f64 / 1e9
            )
        } else {
            String::new()
        };
        match p {
            Some(p) => println!(
                "speed     {head} steps: {:.2} M/s of wall time ({w:.3} s), {:.2} M/s of CPU time ({p:.3} s){thread}",
                rate(w),
                rate(p)
            ),
            None => println!(
                "speed     {head} steps: {:.2} M/s of wall time ({w:.3} s), no process CPU clock on this host",
                rate(w)
            ),
        }
        if whole && self.th0 != 0 && th != 0 {
            println!(
                "speed     the machine's thread: {:.3} s of CPU time",
                th.saturating_sub(self.th0) as f64 / 1e9
            );
        }
        self.tl = t;
        self.cl = c;
        self.sl = steps;
        if !whole {
            self.thl = th;
        }
        while self.every != 0 && self.next <= steps {
            self.next += self.every;
        }
    }
}

/// **The in-process A/B**, which cancels a loaded host's noise: two translators over the desktop executor, with knobs
/// `NGFXE_XAB_A` and `NGFXE_XAB_B` (`NAME=VALUE,...` over the environment's `NGFXE_XLAT_*`), run in turns of
/// `NGFXE_XAB_SLICE` steps (default 26 M, a guest second) over the same machine, whose state is the same whichever runs.
/// Each slice's machine-thread cycles are measured; after the warm-up (`NGFXE_XAB_SKIP` pairs, default 2) it reports B
/// against A per pair, their median and the totals' ratio.
#[cfg(not(target_arch = "wasm32"))]
fn xab(
    a: &mut ngfxe_assembly::Assembled,
    r: &mut BenchRunner<Speed>,
    spec_a: &str,
    until: u64,
) -> Result<RunStop, String> {
    let spec_b = std::env::var("NGFXE_XAB_B").unwrap_or_default();
    let slice: u64 = std::env::var("NGFXE_XAB_SLICE")
        .ok()
        .and_then(|v| ngfxe_emu_spec::count::parse_count_all(&v))
        .unwrap_or(26_000_000);
    let skip: usize = std::env::var("NGFXE_XAB_SKIP")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(2);
    machine::check_spec(spec_a, machine::NATIVE_KNOBS).map_err(|e| format!("NGFXE_XAB_A: {e}"))?;
    machine::check_spec(&spec_b, machine::NATIVE_KNOBS).map_err(|e| format!("NGFXE_XAB_B: {e}"))?;
    let n = a.machine.node_mut(0).upp_mut().ok_or("NGFXE_XAB_A: no UPP node")?;
    let xa = machine::native_xlat(n, &machine::knob_set(spec_a), false, None)?;
    let xb = machine::native_xlat(n, &machine::knob_set(&spec_b), false, None)?;
    let _ = n.set_dsp_xlat(Some(xa));
    // A node's switch as a knob of each side (QPHASES=off), set at each turn with its translator
    let qp = |spec: &str| machine::knob_set(spec)("QPHASES").as_deref() != Some("off");
    let (qa, qb) = (qp(spec_a), qp(&spec_b));
    n.set_quiet_phases(qa);
    let mut other = Some(xb);
    let (mut ca, mut cb) = (Vec::new(), Vec::new());
    // Each turn's wall time and the process's CPU time beside the machine thread's cycles
    let (mut wa, mut wb, mut pa, mut pb) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut stop = RunStop::Reached;
    let mut turn = 0usize;
    while a.machine.steps() < until {
        let to = a.machine.steps().saturating_add(slice).min(until);
        let (t0, p0) = (Instant::now(), cpu::process_cpu_ns().unwrap_or(0));
        let c0 = cpu::thread_cycles().unwrap_or(0);
        stop = a.machine.run(r, to);
        let c1 = cpu::thread_cycles().unwrap_or(0);
        let (w, p) = (
            t0.elapsed().as_secs_f64(),
            cpu::process_cpu_ns().unwrap_or(0).saturating_sub(p0) as f64,
        );
        if turn.is_multiple_of(2) { &mut ca } else { &mut cb }.push(c1.saturating_sub(c0) as f64);
        if turn.is_multiple_of(2) { &mut wa } else { &mut wb }.push(w);
        if turn.is_multiple_of(2) { &mut pa } else { &mut pb }.push(p);
        if stop != RunStop::Reached {
            break;
        }
        // the other translator's turn
        turn += 1;
        if let Some(n) = a.machine.node_mut(0).upp_mut() {
            other = n.set_dsp_xlat(other.take());
            n.set_quiet_phases(if turn.is_multiple_of(2) { qa } else { qb });
        }
    }
    let pairs = ca.len().min(cb.len());
    let mut ratios: Vec<f64> = (skip.min(pairs)..pairs).map(|i| cb[i] / ca[i].max(1.0)).collect();
    let in_order = ratios.iter().map(|x| format!("{x:.3}")).collect::<Vec<_>>().join(" ");
    ratios.sort_by(f64::total_cmp);
    let med = crate::ab::median(&ratios);
    let (sa, sb): (f64, f64) = (ca.iter().skip(skip).sum(), cb.iter().skip(skip).sum());
    println!(
        "xab       A `{spec_a}` against B `{spec_b}`: {pairs} pair(s) of {slice} steps, the first {skip} skipped; B/A          median {med:.4}, totals {:.4}; ratios {}",
        sb / sa.max(1.0),
        ratios.iter().map(|x| format!("{x:.3}")).collect::<Vec<_>>().join(" ")
    );
    println!("xab       the pairs in order: {in_order}");
    // B/A of each pair by the wall and by the process's CPU (a slice's steps are the same for both turns of a pair)
    let ratio = |x: &[f64], y: &[f64]| {
        (0..x.len().min(y.len()))
            .map(|i| format!("{:.3}", y[i] / x[i].max(f64::MIN_POSITIVE)))
            .collect::<Vec<_>>()
            .join(" ")
    };
    println!("xab       the pairs in order, by the wall: {}", ratio(&wa, &wb));
    println!("xab       the pairs in order, by CPU: {}", ratio(&pa, &pb));
    Ok(stop)
}

/// **The MCU translator's in-process A/B** (`NGFXE_MCU_AB=SLICE`): the run in turns of `SLICE` steps (a count: `13M`),
/// the MCU's translator paused (A) and running (B) in the order A B B A so a drift of the host's load cancels; each
/// turn's machine-thread cycles and wall time are measured. `NGFXE_MCU_AB_SKIP` turns are skipped first (default 8, the
/// blocks' making). With `NGFXE_MCU_AB_HEADS=1` the translator runs in both, A offered a run at every plain step's top
/// and B only at a head. The translator is exact, so the pairs are the same game's adjacent stretches. Reports the
/// pairs' ratios of the cycles: their median, the totals' ratio, the ratios in order.
fn mcu_ab(a: &mut ngfxe_assembly::Assembled, r: &mut BenchRunner<Speed>, slice: &str, until: u64) -> RunStop {
    let slice = ngfxe_emu_spec::count::parse_count_all(slice)
        .unwrap_or(13_000_000)
        .max(1);
    let skip: usize = std::env::var("NGFXE_MCU_AB_SKIP")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(8);
    let heads = std::env::var("NGFXE_MCU_AB_HEADS").is_ok_and(|v| v == "1");
    let (mut ca, mut cb, mut wa, mut wb) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut stop = RunStop::Reached;
    let mut turn = 0usize;
    while a.machine.steps() < until {
        let on = matches!(turn % 4, 1 | 2);
        if let Some(n) = a.machine.node_mut(0).upp_mut() {
            if heads {
                n.set_mcu_xlat_heads(on);
            } else {
                n.set_mcu_xlat_paused(!on);
            }
        }
        let to = a.machine.steps().saturating_add(slice).min(until);
        let t0 = Instant::now();
        let c0 = cpu::thread_cycles().unwrap_or(0);
        stop = a.machine.run(r, to);
        let c1 = cpu::thread_cycles().unwrap_or(0);
        let w = t0.elapsed().as_secs_f64();
        if turn >= skip {
            if on { &mut cb } else { &mut ca }.push(c1.saturating_sub(c0) as f64);
            if on { &mut wb } else { &mut wa }.push(w);
        }
        if stop != RunStop::Reached {
            break;
        }
        turn += 1;
    }
    if let Some(n) = a.machine.node_mut(0).upp_mut() {
        n.set_mcu_xlat_paused(false);
        n.set_mcu_xlat_heads(true);
    }
    let pairs = ca.len().min(cb.len());
    let mut ratios: Vec<f64> = (0..pairs).map(|i| ca[i] / cb[i].max(1.0)).collect();
    let in_order = ratios.iter().map(|x| format!("{x:.3}")).collect::<Vec<_>>().join(" ");
    ratios.sort_by(f64::total_cmp);
    let med = crate::ab::median(&ratios);
    let (sa, sb): (f64, f64) = (ca.iter().take(pairs).sum(), cb.iter().take(pairs).sum());
    let (swa, swb): (f64, f64) = (wa.iter().take(pairs).sum(), wb.iter().take(pairs).sum());
    println!(
        "mcuab     {pairs} pair(s) of {slice} steps after {skip} turn(s): the translator's speed-up (A cycles / B \
         cycles) median {med:.4}, totals {:.4}; by the wall totals {:.4}; A {:.3} G cycles, B {:.3} G cycles",
        sa / sb.max(1.0),
        swa / swb.max(f64::MIN_POSITIVE),
        sa / 1e9,
        sb / 1e9
    );
    println!("mcuab     the pairs in order: {in_order}");
    stop
}

/// **The placement's in-process A/B** (`NGFXE_PAB=SLICE`): the run in turns of `SLICE` steps (a count: `13M`), the
/// placement off (A) and on (B, the run's policy: `NGFXE_PLACEMENT`), switched between turns (`Placement::switch`
/// restores or re-places every thread placed so far), in the order A B B A so a drift of the host's load cancels. Each
/// turn's wall time, machine-thread cycles and process CPU time are measured; `NGFXE_PAB_SKIP` turns are skipped first
/// (default 4, the translator's first blocks). Reports the pairs' B/A of the rate by each clock: their median, the
/// totals' ratio, the ratios in order. Where a thread runs is not state, so the machine's state is the same either way.
fn pab(
    a: &mut ngfxe_assembly::Assembled,
    r: &mut BenchRunner<Speed>,
    place: &ngfxe_host::placement::Placement,
    slice: &str,
    until: u64,
) -> RunStop {
    let slice = ngfxe_emu_spec::count::parse_count_all(slice)
        .unwrap_or(13_000_000)
        .max(1);
    let skip: usize = std::env::var("NGFXE_PAB_SKIP")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(4);
    // a turn: (on, steps, wall s, the machine thread's cycles, the process's CPU ns)
    let mut turns: Vec<(bool, u64, f64, f64, f64)> = Vec::new();
    let mut stop = RunStop::Reached;
    let mut switched = true;
    let mut k = 0usize;
    while a.machine.steps() < until {
        let on = matches!(k % 4, 1 | 2);
        switched &= place.switch(on);
        let s0 = a.machine.steps();
        let to = s0.saturating_add(slice).min(until);
        let (t0, c0, p0) = (Instant::now(), cpu::thread_cycles(), cpu::process_cpu_ns());
        stop = a.machine.run(r, to);
        let wall = t0.elapsed().as_secs_f64();
        let cycles = match (c0, cpu::thread_cycles()) {
            (Some(x), Some(y)) => y.saturating_sub(x) as f64,
            _ => f64::NAN,
        };
        let cpu_ns = match (p0, cpu::process_cpu_ns()) {
            (Some(x), Some(y)) => y.saturating_sub(x) as f64,
            _ => f64::NAN,
        };
        turns.push((on, a.machine.steps() - s0, wall, cycles, cpu_ns));
        if stop != RunStop::Reached {
            break;
        }
        k += 1;
    }
    // back as the run's policy has it
    let _ = place.switch(true);
    // the pairs: turns (2j, 2j + 1) after the skip, one A and one B each; B's rate over A's by each clock
    let mut by: [Vec<f64>; 3] = [Vec::new(), Vec::new(), Vec::new()];
    let mut tot = [[0.0f64; 2]; 3];
    let first = skip + skip % 2;
    let mut j = first;
    while j + 1 < turns.len() {
        let (x, y) = (turns[j], turns[j + 1]);
        let (ta, tb) = if x.0 { (y, x) } else { (x, y) };
        if ta.0 != tb.0 && ta.1 > 0 && tb.1 > 0 {
            for (n, (ca, cb)) in [(ta.2, tb.2), (ta.3, tb.3), (ta.4, tb.4)].into_iter().enumerate() {
                by[n].push((tb.1 as f64 / cb) / (ta.1 as f64 / ca));
                tot[n][0] += ca / ta.1 as f64;
                tot[n][1] += cb / tb.1 as f64;
            }
        }
        j += 2;
    }
    let pairs = by[0].len();
    let med = |v: &[f64]| crate::ab::median(&v.iter().copied().filter(|x| x.is_finite()).collect::<Vec<_>>());
    let in_order = by[0].iter().map(|x| format!("{x:.3}")).collect::<Vec<_>>().join(" ");
    println!(
        "pab       A off against B `{}`: {pairs} pair(s) of {slice} steps, the first {first} turn(s) skipped{}; B/A by the \
         wall median {:.4}, totals {:.4}; by the machine thread's cycles median {:.4}, totals {:.4}; by the \
         process's CPU median {:.4}, totals {:.4}",
        ngfxe_host::roots::read_env(ngfxe_host::placement::ENV_VAR)
            .map_or_else(|| String::from("apart"), |v| v.to_string_lossy().into_owned()),
        if switched { "" } else { " (a switch was refused)" },
        med(&by[0]),
        tot[0][0] / tot[0][1],
        med(&by[1]),
        tot[1][0] / tot[1][1],
        med(&by[2]),
        tot[2][0] / tot[2][1],
    );
    println!("pab       the pairs in order, by the wall: {in_order}");
    println!("pab       {}", place.said());
    stop
}

/// The report rides the network pump.
impl Pump for Speed {
    fn pump(&mut self, steps: u64) {
        if steps >= self.next {
            self.report(steps, false);
        }
    }
}

/// `--xlat thread:MAXUS[:SEED]`'s hold: the longest a compile is held, in µs, and the generator's
/// state — the process's, set once before the compiler's thread starts.
static HOLD_US: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static HOLD_RNG: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// Sets `--xlat thread:`'s hold: each compile held a pseudo-random 0..=`max_us` µs, from `seed`.
pub(crate) fn hold_compiles(max_us: u64, seed: u64) {
    HOLD_US.store(max_us, std::sync::atomic::Ordering::Relaxed);
    HOLD_RNG.store(seed ^ 0x9E37_79B9_7F4A_7C15, std::sync::atomic::Ordering::Relaxed);
}

/// The desktop executor's compile clock under `--xlat thread:` (called on the compiler's thread at each compile's
/// start and end): it first holds the thread a pseudo-random time, delaying and starving the compiles as a busy host
/// would, then returns the wall clock since the process first asked ([`cpu::since_start`]).
pub(crate) fn held_clock() -> std::time::Duration {
    use std::sync::atomic::Ordering::Relaxed;
    let max = HOLD_US.load(Relaxed);
    if max != 0 {
        let mut x = HOLD_RNG.load(Relaxed);
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        HOLD_RNG.store(x, Relaxed);
        let us = x.wrapping_mul(0x2545_F491_4F6C_DD1D) % (max + 1);
        std::thread::sleep(std::time::Duration::from_micros(us));
    }
    cpu::since_start()
}

/// The DSP's poll-wait line, `label` naming what it counts (`run`: the poll wait; `exact`: a class): the loops it
/// confirmed, the reads it passed, the gate's idles. A separate function, to keep it out of its caller's stack frame.
#[inline(never)]
pub(crate) fn poll_line(label: &str, l: &ngfxe_node_upp::lle::LleAgent) {
    let p = l.agent.core().poll_waits();
    println!(
        "pollwait  {label}: {} loop(s) confirmed, {} pass(es) over {} bundle(s), {} read(s) passed; the DSP idled in a poll {} time(s), {} released early",
        p.confirmed, p.passes, p.bundles, p.reads, l.poll_parks.0, l.poll_parks.1
    );
}

/// `--twice`'s first pass: the run from the start to its end, each `--speed-every` reported, then the machine wound back
/// to the start by a restore of the snapshot taken there, in place (its translators keep their blocks, each checked by
/// content at its next entry). Its end's snapshot is written beside `--snapshot-out`'s file (`-pass1`), to be held equal
/// to the second pass's.
#[inline(never)]
fn first_pass(a: &mut ngfxe_assembly::Assembled, o: &machine::Opts, steps: u64) -> Result<(), String> {
    let id = a.id;
    let start = a
        .machine
        .snapshot(id)
        .map_err(|e| format!("--twice: the start's snapshot: {e:?}"))?;
    let s0 = a.machine.steps();
    let mut r = BenchRunner::new(Speed::start(o.every, s0));
    println!("twice     the first pass, from step {s0}");
    let before = Proxy::now(a);
    let stop = a.machine.run(&mut r, s0.saturating_add(steps));
    r.pump.report(a.machine.steps(), true);
    // the first pass's own counts (the translators' reports since the machine was built: the second pass's are the two)
    println!("{}", Proxy::now(a).since(&before).line());
    #[cfg(all(feature = "tiku", not(target_arch = "wasm32")))]
    machine::tiku::say_run(a);
    if let Some(out) = o.snap_out.as_deref() {
        let p = format!("{}-pass1.snap", out.strip_suffix(".snap").unwrap_or(out));
        let bytes = a
            .machine
            .snapshot(id)
            .map_err(|e| format!("--twice: the first pass's end: {e:?}"))?;
        std::fs::write(&p, bytes).map_err(|e| format!("{p}: {e}"))?;
    }
    a.machine
        .restore(&start, &id, "the first pass's start")
        .map_err(|e| format!("--twice: the wind back: {e}"))?;
    println!(
        "twice     the first pass ended {stop:?}; wound back to step {}: the second pass",
        a.machine.steps()
    );
    Ok(())
}

/// Before the measured run: a warm start from an earlier run's translator profile (`--profile-in`), then `--twice`'s
/// first pass. A function of its own: [`run`]'s frame stays under clippy's stack-size threshold.
#[inline(never)]
fn prepare(a: &mut ngfxe_assembly::Assembled, o: &machine::Opts, steps: u64) -> Result<(), String> {
    if let Some(p) = o.profile.as_ref().and_then(|f| f.input.as_deref()) {
        let bytes = std::fs::read(p).map_err(|e| format!("{p}: {e}"))?;
        let taken = a.machine.node_mut(0).upp_mut().is_some_and(|n| n.warm_dsp_xlat(&bytes));
        if !taken {
            // a run without a translator (`--xlat off`: the interpreter's reference) has none to warm
            println!("profile   --profile-in {p}: not taken (no translator, or not a profile)");
        }
    }
    if o.twice {
        first_pass(a, o, steps)?;
    }
    Ok(())
}

/// The files a run writes at its end: `--snapshot-out`'s snapshot, `--profile-out`'s DSP translator profile and
/// `--store-out`'s translators' store (under the key of `a`'s firmware, [`machine::store_key`]). A function
/// of its own: [`run`]'s frame stays under clippy's stack-size threshold.
///
/// # Errors
///
/// The snapshot refused, a file not written.
#[inline(never)]
fn outputs(a: &mut ngfxe_assembly::Assembled, o: &machine::Opts) -> Result<(), String> {
    if let Some(p) = &o.snap_out {
        let id = a.id;
        let bytes = a.machine.snapshot(id).map_err(|e| format!("--snapshot-out: {e:?}"))?;
        std::fs::write(p, bytes).map_err(|e| format!("{p}: {e}"))?;
    }
    if let Some(p) = o.profile.as_ref().and_then(|f| f.output.as_ref()) {
        let bytes = a
            .machine
            .nodes()
            .first()
            .and_then(ngfxe_assembly::AnyNode::upp)
            .and_then(ngfxe_node_upp::UppNode::dsp_xlat_profile)
            .unwrap_or_default();
        std::fs::write(p, bytes).map_err(|e| format!("{p}: {e}"))?;
    }
    if let Some(p) = o.store_out() {
        let key = machine::store_key(a);
        let bytes = a
            .machine
            .nodes()
            .first()
            .and_then(|n| ngfxe_emu_core::PhoneIo::xlat_store(n, &key))
            .unwrap_or_default();
        println!("store     {p}: {} byte(s) written", bytes.len());
        std::fs::write(p, bytes).map_err(|e| format!("{p}: {e}"))?;
    }
    Ok(())
}

/// `run`.
///
/// # Errors
///
/// A bad option, a die, snapshot or scene that cannot be read, the machine's refusal, an audit finding.
pub(crate) fn run(args: &[String]) -> Result<(), String> {
    let mut o = machine::opts(args)?;
    // the run's placement, kept so its in-process A/B can switch it
    let place = machine::placement();
    o.place = Some(place.clone());
    let build = o.build.as_deref().ok_or("run needs a BUILD")?;
    let steps = o.steps.ok_or("run needs --steps")?;
    // the die: BUILD itself when it names a file (as `--browser`'s and `--wasm`'s sides get it), else that build's die
    // in `ngfxe factory`'s cache (as `classes` passes it, `classes::rust_cmd`)
    let die_path = ngfxe_testkit::corpus::die_or_file(build).map_err(|e| e.to_string())?;
    let die = std::fs::read(&die_path).map_err(|e| format!("{}: {e}", die_path.display()))?;
    let read = |p: &str| std::fs::read(p).map_err(|e| format!("{p}: {e}"));
    let snapshot = o.snap_in.as_deref().map(read).transpose()?;
    let ppm = match o.camera.as_deref() {
        Some(f) if f != "pattern" && f != "none" => Some(read(f)?),
        _ => None,
    };
    let mut a = machine::build(&die, &o, snapshot.as_deref(), ppm.as_deref())?;
    prepare(&mut a, &o, steps)?;
    let s0 = a.machine.steps();
    let before = Proxy::now(&a);
    let dsp_instr = |a: &ngfxe_assembly::Assembled| {
        a.machine
            .nodes()
            .first()
            .and_then(ngfxe_assembly::AnyNode::upp)
            .and_then(|n| n.lle())
            .map_or(0, |l| l.agent.core().instret())
    };
    let i0 = dsp_instr(&a);
    let cache_counts = |a: &ngfxe_assembly::Assembled| {
        a.machine
            .nodes()
            .first()
            .and_then(ngfxe_assembly::AnyNode::upp)
            .and_then(|n| n.lle())
            .map_or((0, 0), |l| {
                (l.agent.core().icache().hits, l.agent.core().icache().misses)
            })
    };
    let c0 = cache_counts(&a);
    let until = s0.saturating_add(steps);
    let mut r = BenchRunner::new(Speed::start(o.every, s0));
    if o.hashes {
        r.fold();
    }
    // a TIKU machine, the session's, hears the built-in sounds as the command line's does: those its restored state
    // calls for before its first step, then those it asks for after each of the command line's slices
    let mut sounds = crate::sounds::sessions(&a).then(|| crate::sounds::Answers::new(s0, o.hears()));
    if let Some(s) = sounds.as_mut().filter(|_| snapshot.is_some()) {
        s.after_load(&mut a);
    }
    // `--snapshot-at`'s points first, each written beside `--snapshot-out`'s file
    let mut stop = RunStop::Reached;
    for &at in o.snap_at.iter().filter(|&&p| p > s0 && p < until) {
        stop = match sounds.as_mut() {
            Some(s) => s.run_to(&mut a, &mut r, at),
            None => a.machine.run(&mut r, at),
        };
        if stop != RunStop::Reached {
            break;
        }
        let out = o.snap_out.as_deref().ok_or("--snapshot-at needs --snapshot-out FILE")?;
        let p = format!("{}-{at}.snap", out.strip_suffix(".snap").unwrap_or(out));
        let id = a.id;
        let bytes = a
            .machine
            .snapshot(id)
            .map_err(|e| format!("--snapshot-at {at}: {e:?}"))?;
        std::fs::write(&p, bytes).map_err(|e| format!("{p}: {e}"))?;
    }
    if stop == RunStop::Reached {
        stop = match (std::env::var("NGFXE_XAB_A"), std::env::var("NGFXE_PAB")) {
            _ if let Ok(slice) = std::env::var("NGFXE_MCU_AB") => mcu_ab(&mut a, &mut r, &slice, until),
            (Ok(spec_a), _) => xab(&mut a, &mut r, &spec_a, until)?,
            (_, Ok(slice)) => pab(&mut a, &mut r, &place, &slice, until),
            _ => match sounds.as_mut() {
                Some(s) => s.run_to(&mut a, &mut r, until),
                None => a.machine.run(&mut r, until),
            },
        };
    }
    let end = a.machine.steps();
    r.pump.report(end, true);
    println!("{}", machine::counts(a.machine.stats(), r.lines));
    // the deterministic proxy beside the timing, and the wait-loop skip's counts apart
    let proxy = Proxy::now(&a).since(&before);
    println!("{}", proxy.line());
    if let Some(w) = proxy.waitloop(o.one_thread()) {
        println!("{w}");
    }
    // LLE mode's counters below are the process's work since the machine was built: first the wait-loop skip
    if let Some(n) = a.machine.nodes().first().and_then(ngfxe_assembly::AnyNode::upp)
        && let Some(l) = n.lle()
    {
        let s = l.agent.core().spun();
        println!(
            "spin      the wait-loop skip: {} head visit(s), {} compared, {} confirmed; {} skip(s) over {} iteration(s), \
             {} instruction(s)",
            s.visits, s.compared, s.confirmed, s.skips, s.iterations, s.instructions
        );
        // the repeated NOPs passed as time
        let w = l.agent.core().nop_waits();
        println!(
            "nopwait   the repeated-NOP wait: {} pass(es) over {} iteration(s); the DSP idled {} time(s) for at most {} step(s), {} released early",
            w.passes, w.iterations, l.parks.0, l.parks.2, l.parks.1
        );
        // the DSP's polls passed as time
        poll_line("the poll wait", l);
        // the DSP's I/O accesses found quiet
        println!("quiet     {} quiet port access(es) of the DSP", n.quiet_accesses());
        // the MDI state machine's looks, one at each device phase
        println!(
            "mdi.sm    {} look(s) at the device phases (the process's count)",
            n.mdi_looks()
        );
        // the quiet device phases inside the runs
        let q = n.quiet_phases();
        println!(
            "qphases   {} run(s) past predicted phases: {} phase(s) predicted quiet, {} taken inside a run; {} quiet \
             access(es) of the timing engine had the phases predicted again; {} quiet access(es) counted an event; \
             {} missed",
            q.armed, q.predicted, q.taken, q.again, q.cut, q.missed
        );
        // the MCU's waiting loops
        let w = n.mcu_wait_stats();
        println!(
            "mcuwait   {} iteration(s) recorded ({} long look(s)), {} compared, {} confirmed ({} with a device phase \
             inside, {} changing bytes and putting them back), {} fouled; the MCU virtual {} time(s), woken {}, over {} \
             step(s): {} jump(s), {} DSP run(s), {} device phase(s) shown the iteration's bytes; {} batch(es) looked, \
             {} passed over; {} counting loop(s) in closed form over {} step(s); entries refused {:?}; {} parked at a \
             batch's end, {} virtual again at the next one's start, {} dropped",
            w.recorded,
            w.long,
            w.compared,
            w.confirmed,
            w.moved,
            w.changed,
            w.fouled,
            w.entered,
            w.woken,
            w.steps,
            w.jumps,
            w.joint,
            w.shown,
            w.looked,
            w.passed,
            w.counted,
            w.count_steps,
            w.refused,
            w.parked,
            w.resumed,
            w.dropped
        );
        // the MCU's decoded block cache and its code pages
        let (k, c) = (n.mcu_block_stats(), n.mcu_code_stats());
        println!(
            "mcublk    {} step(s) from the cache, {} entered by the table; {} block(s) made of {} instruction(s); {} \
             drop(s) for a code write, {} for the view's generation, {} for a full arena; {} step(s) declined; \
             the code pages: {} marked, {} store(s) of the MCU's and {} write(s) of others' kept, {} whole drop(s)",
            k.steps,
            k.lookups,
            k.made,
            k.made_insns,
            k.drops,
            k.regens,
            k.flushes,
            k.declined,
            c.marks,
            c.stores,
            c.writes,
            c.wholes
        );
        // the MCU lead
        let l = n.mcu_lead_stats();
        println!(
            "mculead   {} lead(s) over {} step(s), {} MCU instruction(s) run; ended {} impure, {} at the bound, {} before \
             a step, {} empty; {} DSP run(s); {} set back, {} instruction(s) dropped",
            l.leads, l.steps, l.insns, l.impure, l.bound, l.stopped, l.empty, l.runs, l.set_back, l.dropped
        );
        // the MCU's translator, since it was set
        if let Some(rep) = n.mcu_xlat_report() {
            println!("{rep}");
        }
        // the DSP translator's counts, since it was set (the stretch's)
        if let Some(rep) = n.dsp_xlat_report() {
            print!("{rep}");
            let c1 = cache_counts(&a);
            println!(
                "xlat      {} DSP instruction(s) in the stretch; the instruction cache {} line(s) hit, {} missed",
                dsp_instr(&a) - i0,
                c1.0 - c0.0,
                c1.1 - c0.1
            );
        }
    }
    // a TIKU machine's DSPs, and its MCU's translator, since it was made
    #[cfg(feature = "tiku")]
    machine::tiku::say_run(&a);
    // `--hashes`: what a person hears and sees, and every line, folded
    if let Some((pcm, lines)) = r.folds {
        let screen = a
            .machine
            .display(0)
            .and_then(|(_, d)| {
                let (w, h) = d.size();
                let mut px = vec![0u8; usize::from(w) * usize::from(h) * 3];
                d.rgb888(&mut px).then(|| fnv1a64_of(&px))
            })
            .unwrap_or(0);
        println!(
            "hashes    sound={pcm:016x} ({} sample(s)) screen={screen:016x} lines={lines:016x} ({} line(s))",
            r.samples(),
            r.lines
        );
    }
    outputs(&mut a, &o)?;
    match stop {
        RunStop::Reached => Ok(()),
        RunStop::Audit(f) => Err(format!("{f}")),
        other => {
            println!("stop      {other:?} at step {end}");
            Ok(())
        }
    }
}
