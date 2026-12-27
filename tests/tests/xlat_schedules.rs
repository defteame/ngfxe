// SPDX-License-Identifier: MPL-2.0

//! The machine's state does not depend on when a block's compile finishes, a firmware trial (default tier; skips
//! loudly without the dies). LLE mode's translator enters a block only once its code is back (`Executor::ready`), and
//! natively a compiler thread returns it, so the host's scheduler decides which bundles the interpreter runs meanwhile.
//! Each stretch runs on the interpreter alone and under adversarial compile schedules ([`SCHEDULES`]); at three points
//! and at the end, every schedule must match the interpreter:
//!
//! - the D4SN snapshot, byte for byte;
//! - the sound, the screen (the glass as RGB) and every line with its step (FNV-1a 64 folds);
//! - agent 1's run count (the wait-loop skip's counts follow the schedule and are only printed);
//! - the MDI transcript from the stretch's start, the DSP's writes of the registers the MCU sees each stamped at its
//!   own tick. A logged write makes its step impure, so its run crosses no further; a translated run that crossed into
//!   the node's step goes on in it as the interpreter's does (`ngfxe-node-upp`'s `cross_step`).
//!
//! The interpreter's first snapshot, restored under the real compiler thread, must end where the unbroken run does,
//! and every stretch must run translated code. [`control`] shows the comparison catches a translator that counts one
//! cycle too many in one block run.
//!
//! The stretches, from in-memory forks: RH-20 04.08's boot and search, idle and calls at FR, EFR and AMR 12.2; RM-37
//! 03.10's boot and first band scan, idle and call at FR (family B's bearer offers no AMR on the TCH/F); RM-37 04.40's
//! start-up tune.
//!
//! It prints and checks only counts, steps and hashes, which are public; the forks stay in memory.

use std::cell::Cell;
use std::time::{Duration, Instant};

use ngfxe_assembly::Assembled;
use ngfxe_bts::AirConfig;
use ngfxe_bts::speech::Codec;
use ngfxe_digest::fnv::{FNV1A64_OFFSET, fnv1a64, fnv1a64_of};
use ngfxe_emu_core::surface::{HostEvent, HostKind};
use ngfxe_mdi::mdit;
use ngfxe_node_upp::UppNode;
use ngfxe_node_upp::config::DspSetup;
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::builds::upp::Stretches;
use ngfxe_tests::die;
use ngfxe_tests::fail;
use ngfxe_tests::rig::{Folding, Rig, press, snapshot, upp};
use ngfxe_vnet::VnetCell;
use ngfxe_xlat::exec::{Caps, Executor, Link};
use ngfxe_xlat::ir::Func;
use ngfxe_xlat_c55x::C55x;
use ngfxe_xlat_c55x::wire::Copied;
use ngfxe_xlat_c55x::{Ctx, Job, Made};
use ngfxe_xlat_native::{Native, NativeOptions};
use ngfxe_xlat_testkit::sched::{Order, Schedule, Scheduled};

/// The network the machine runs with.
#[derive(Clone, Copy, Debug)]
enum Net {
    /// `--net off`, as the tune's held state runs.
    Off,
    /// The default cell, the network assigning a call `Codec`'s speech channel (`--net codec=`).
    Cell(Codec),
}

/// `ngfxe run --dsp lle` on the die with `net`, as the bench's classes run it (the session's options, no landmark set).
fn machine(image: &[u8], net: Net) -> Result<Box<Assembled>, Failed> {
    let (net, air) = match net {
        Net::Off => (None, AirConfig::default()),
        Net::Cell(codec) => (
            Some(VnetCell::default()),
            AirConfig {
                codec,
                ..AirConfig::default()
            },
        ),
    };
    Ok(Rig {
        dsp: DspSetup::Lle,
        net,
        air,
        quiet: true,
        ..Rig::plain()
    }
    .machine(image)?)
}

thread_local! {
    /// The compile holds' generator, one per compiler thread, each from the same seed.
    static HOLD: Cell<u64> = const { Cell::new(0x9E37_79B9_7F4A_7C15) };
}

/// The longest a compile is held on the real compiler thread, in µs.
const HOLD_US: u64 = 500;

/// The desktop executor's compile clock, asked at each compile's start and end: holds the compiler thread a
/// pseudo-random 0..=[`HOLD_US`] µs, then returns the time.
fn held_clock() -> Duration {
    let us = HOLD.with(|h| {
        let mut x = h.get();
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        h.set(x);
        x.wrapping_mul(0x2545_F491_4F6C_DD1D) % (HOLD_US + 1)
    });
    std::thread::sleep(Duration::from_micros(us));
    ngfxe_testkit::cpu::since_start()
}

/// What runs the DSP's code beside the interpreter.
#[derive(Clone, Copy, Debug)]
enum Sched {
    /// No translator: the interpreter alone (the reference).
    Interp,
    /// The desktop executor compiling at once, each block's code released on the schedule; blocks made at the `hot`-th
    /// meeting when given (else the machine's 4,096th).
    Queue(Schedule, Option<u32>),
    /// The desktop executor on its own compiler thread, each compile held a pseudo-random time ([`held_clock`]).
    Thread,
}

impl Sched {
    fn name(self) -> String {
        match self {
            Sched::Interp => String::from("the interpreter alone"),
            Sched::Queue(s, None) => format!("the queue {s}"),
            Sched::Queue(s, Some(h)) => format!("the queue {s}, blocks made at the {h}th meeting"),
            Sched::Thread => format!("the compiler threads, placed apart, each compile held 0..{HOLD_US} µs"),
        }
    }
}

/// The schedules every stretch runs under, the interpreter alone (the reference) first. Blocks made at their 16th
/// meeting, not the 4,096th, make many blocks in a short stretch.
const SCHEDULES: [Sched; 10] = [
    Sched::Interp,
    Sched::Queue(Schedule::Instant, None),
    Sched::Queue(Schedule::Delay(5_000), None),
    Sched::Queue(Schedule::Jitter { seed: 7, max: 20_000 }, None),
    Sched::Queue(
        Schedule::Queue {
            per: 200,
            order: Order::Lifo,
            seed: 0,
        },
        None,
    ),
    Sched::Queue(
        Schedule::Queue {
            per: 100,
            order: Order::Random,
            seed: 5,
        },
        None,
    ),
    Sched::Queue(Schedule::Starve(50_000), None),
    Sched::Queue(Schedule::Never, None),
    Sched::Queue(Schedule::Jitter { seed: 9, max: 30_000 }, Some(16)),
    Sched::Thread,
];

/// Sets agent 1's translator for `s`.
fn set_xlat(a: &mut Assembled, s: Sched) -> Result<(), Failed> {
    let n = upp(a);
    match s {
        Sched::Interp => {
            let _ = n.set_dsp_xlat(None);
        }
        Sched::Queue(sched, hot) => set_queued(n, sched, hot)?,
        Sched::Thread => {
            // placed as the frontends place them: where the threads run moves the compiles' timing
            let place = ngfxe_host::placement::Placement::new(ngfxe_host::placement::Policy::default());
            let e = Native::background(NativeOptions::default(), Some(held_clock), &|f| {
                place.machine();
                let p = place.clone();
                std::thread::spawn(move || {
                    p.compiler();
                    f();
                });
            })
            .map_err(fail)?;
            if !n.use_dsp_executor(e) {
                return Err(fail("no translator for this machine"));
            }
        }
    }
    Ok(())
}

/// [`set_xlat`]'s queue: the desktop executor's blocks released on `sched`, made at their `hot`-th meeting when given.
/// A separate frame keeps the translator off [`set_xlat`]'s, under clippy's stack-size threshold.
fn set_queued(n: &mut UppNode, sched: Schedule, hot: Option<u32>) -> Result<(), Failed> {
    let e = Native::new(NativeOptions::default()).map_err(fail)?;
    let mut x = n
        .dsp_translator(Scheduled::new(e, sched))
        .ok_or_else(|| fail("no translator for this machine"))?;
    if let Some(h) = hot {
        x.opts.hot = h;
    }
    let _ = n.set_dsp_xlat(Some(Box::new(x)));
    Ok(())
}

/// A run's folds: the runner's lines and sound ([`Folding::with_sound`]) and the MDI transcript drained so far (its
/// fold and item count).
struct Run {
    fold: Folding,
    transcript: (u64, u64),
}

impl Run {
    fn new() -> Run {
        Run {
            fold: Folding::with_sound(),
            transcript: (FNV1A64_OFFSET, 0),
        }
    }
}

/// Where a run is at a point.
#[derive(Clone, Debug, PartialEq, Eq)]
struct At {
    stop: String,
    steps: u64,
    snapshot: Vec<u8>,
    lines: u64,
    sound: (u64, u64),
    screen: u64,
    transcript: (u64, u64),
    runs: u64,
}

fn screen(a: &Assembled) -> u64 {
    let Some((_, d)) = a.machine.display(0) else { return 0 };
    let (w, h) = d.size();
    let mut px = vec![0u8; usize::from(w) * usize::from(h) * 3];
    if d.rgb888(&mut px) { fnv1a64_of(&px) } else { 0 }
}

/// The run of `a` under `r` to `to`, and where it is then.
fn run_to(a: &mut Assembled, r: &mut Run, to: u64) -> Result<At, Failed> {
    let stop = a.machine.run(&mut r.fold, to);
    let mut fold = r.transcript.0;
    let items = upp(a).drain_mdi_transcript(|b| fold = fnv1a64(fold, b));
    r.transcript = (fold, items);
    let snapshot = snapshot(a)?;
    let runs = upp(a).lle().map_or(0, |l| l.agent.stats().runs);
    Ok(At {
        stop: format!("{stop:?}"),
        steps: a.machine.steps(),
        snapshot,
        lines: r.fold.fold,
        sound: (r.fold.sound, r.fold.inner.samples),
        screen: screen(a),
        transcript: r.transcript,
        runs,
    })
}

/// The instructions agent 1's translator ran translated, from its report (`xlat … and N instruction(s) run
/// translated`); 0 without one.
fn translated(a: &mut Assembled) -> u64 {
    let Some(r) = upp(a).dsp_xlat_report() else { return 0 };
    r.lines()
        .find_map(|l| {
            let (head, _) = l.split_once(" instruction(s) run translated")?;
            head.rsplit(' ').next()?.parse().ok()
        })
        .unwrap_or(0)
}

/// The first section whose bytes differ between two D4SN files (a failure's message).
fn first_difference(a: &[u8], b: &[u8]) -> String {
    let h = ngfxe_emu_state::d4sn::HEADER_BYTES;
    let sections = |f: &[u8]| -> Vec<(String, Vec<u8>)> {
        let Some(payload) = f.get(h..) else {
            return Vec::new();
        };
        ngfxe_emu_state::Framing::new(payload)
            .filter_map(Result::ok)
            .map(|s| (s.name_lossy(), payload[s.range].to_vec()))
            .collect()
    };
    if a.get(..h) != b.get(..h) {
        return String::from("the header");
    }
    for ((na, pa), (nb, pb)) in sections(a).iter().zip(&sections(b)) {
        if na != nb {
            return format!("section {na} against {nb}");
        }
        if pa != pb {
            let k = pa
                .iter()
                .zip(pb)
                .position(|(x, y)| x != y)
                .unwrap_or(pa.len().min(pb.len()));
            return format!("section {na} from byte {k}");
        }
    }
    String::from("the sections' count")
}

/// One stretch from `fork` (`None`: power-on) to each of `points` under every schedule, against the interpreter; then
/// the interpreter's first point restored under the real compiler thread and run to the end.
fn stretch(
    what: &str,
    image: &[u8],
    net: Net,
    fork: Option<&[u8]>,
    points: &[u64],
    c: &mut Checks,
) -> Result<(), Failed> {
    let start = |s: Sched| -> Result<Box<Assembled>, Failed> {
        let mut a = machine(image, net)?;
        if let Some(state) = fork {
            a.machine.load(state).map_err(fail)?;
        }
        set_xlat(&mut a, s)?;
        upp(&mut a).record_mdi_transcript(&mdit::Header {
            mode: mdit::Mode::Lle,
            firmware: 0,
        });
        Ok(a)
    };
    let mut reference: Vec<At> = Vec::new();
    for s in SCHEDULES {
        let t0 = Instant::now();
        let mut a = start(s)?;
        let mut r = Run::new();
        let mut got = Vec::new();
        for &p in points {
            got.push(run_to(&mut a, &mut r, p)?);
        }
        let spun = upp(&mut a).lle().map_or((0, 0), |l| {
            let s = l.agent.core().spun();
            (s.skips, s.instructions)
        });
        let xl = translated(&mut a);
        if matches!(s, Sched::Queue(Schedule::Instant, None)) {
            c.ok(
                &format!("{what}: translated code ran (the schedules have something to move)"),
                xl > 0,
            )?;
        }
        let last = got.last().cloned().unwrap();
        say(&format!(
            "  {what}, {}: to step {} ({}) in {:.1} s; {xl} instruction(s) translated; agent 1's runs {}; the wait-loop \
             skip {} skip(s) over {} instruction(s); the snapshot {:#018x}, the sound {:#018x} ({} samples), the \
             screen {:#018x}, the MDI transcript {:#018x} ({} items)",
            s.name(),
            last.steps,
            last.stop,
            t0.elapsed().as_secs_f64(),
            last.runs,
            spun.0,
            spun.1,
            fnv1a64_of(&last.snapshot),
            last.sound.0,
            last.sound.1,
            last.screen,
            last.transcript.0,
            last.transcript.1
        ));
        if reference.is_empty() {
            c.ok(&format!("{what}: the stretch runs to its end"), last.stop == "Reached")?;
            reference = got;
            continue;
        }
        for (g, w) in got.iter().zip(&reference) {
            let at = format!("{what}, {}, at step {}", s.name(), w.steps);
            c.eq(
                &format!("{at}: the stop and the step"),
                (&g.stop, g.steps),
                (&w.stop, w.steps),
            )?;
            if g.snapshot != w.snapshot {
                return Err(fail(format!(
                    "{at}: the snapshot differs from the interpreter's: {}",
                    first_difference(&g.snapshot, &w.snapshot)
                )));
            }
            c.ok(&format!("{at}: the snapshot byte-identical"), true)?;
            c.eq(
                &format!("{at}: the lines, the sound, the screen"),
                (g.lines, g.sound, g.screen),
                (w.lines, w.sound, w.screen),
            )?;
            c.eq(
                &format!("{at}: the MDI transcript (its items, each with its tick)"),
                g.transcript,
                w.transcript,
            )?;
            c.eq(&format!("{at}: agent 1's runs"), g.runs, w.runs)?;
        }
    }
    // the interpreter's first point restored under the real compiler thread, run to the end
    let (first, end) = (&reference[0], reference.last().unwrap());
    let mut a = machine(image, net)?;
    let id = a.id;
    a.machine
        .restore(&first.snapshot, &id, "the first point")
        .map_err(fail)?;
    set_xlat(&mut a, Sched::Thread)?;
    let mut r = Run::new();
    let got = run_to(&mut a, &mut r, end.steps)?;
    c.ok(
        &format!(
            "{what}: the interpreter's snapshot at step {} restored under the compiler thread ends at step {} as the \
             unbroken run",
            first.steps, end.steps
        ),
        got.snapshot == end.snapshot && got.screen == end.screen,
    )
}

/// The control's executor: `inner`, but its `at`-th block run counts one cycle too many.
struct Leaky<E> {
    inner: E,
    runs: u64,
    at: u64,
}

impl<E: Executor<C55x>> Executor<C55x> for Leaky<E> {
    type Code = E::Code;
    fn caps(&self) -> Caps {
        self.inner.caps()
    }
    fn compile(&mut self, f: &Func) -> E::Code {
        self.inner.compile(f)
    }
    fn ready(&mut self, code: &E::Code) -> bool {
        self.inner.ready(code)
    }
    fn run(&mut self, code: &E::Code, ctx: &mut Ctx<'_>) -> u16 {
        let site = self.inner.run(code, ctx);
        self.runs += 1;
        if self.runs == self.at {
            ctx.frame.head.counters[ngfxe_xlat::frame::CYCLES] += 1;
        }
        site
    }
    fn handle(&self, code: &E::Code) -> u64 {
        self.inner.handle(code)
    }
    fn report(&self, out: &mut dyn core::fmt::Write) -> core::fmt::Result {
        self.inner.report(out)
    }
    fn set_link(&mut self, code: &E::Code, point: usize, way: usize, link: Option<Link<'_, E::Code>>) {
        self.inner.set_link(code, point, way, link);
    }
    fn make_away(&mut self, id: u64, job: Job) -> bool {
        self.inner.make_away(id, job)
    }
    fn made(&mut self, out: &mut Vec<(u64, Made, Option<E::Code>)>) {
        self.inner.made(out);
    }
    fn make_copied(&mut self, id: u64, copied: &Copied, job: &dyn Fn() -> Made) -> bool {
        self.inner.make_copied(id, copied, job)
    }
}

/// The control: the same comparison over 04.08's FR call catches a translator that leaks into the machine's state at a
/// moment its blocks' timing decides ([`Leaky`] under a delayed queue), and names the section that differs.
fn control(image: &[u8], fork: &[u8], at: u64, c: &mut Checks) -> Result<(), Failed> {
    let to = at + CALL_SPAN;
    let net = Net::Cell(Codec::Fr);
    let mut a = machine(image, net)?;
    a.machine.load(fork).map_err(fail)?;
    set_xlat(&mut a, Sched::Interp)?;
    let want = run_to(&mut a, &mut Run::new(), to)?;
    let mut b = machine(image, net)?;
    b.machine.load(fork).map_err(fail)?;
    set_leaky(upp(&mut b))?;
    let got = run_to(&mut b, &mut Run::new(), to)?;
    let ran = translated(&mut b);
    c.ok(
        &format!(
            "the control: a translator that counts one cycle too many in one block run ({ran} instructions translated) \
             is caught"
        ),
        got.snapshot != want.snapshot,
    )?;
    say(&format!(
        "  the control: a leaking translator's snapshot at step {to} differs from the interpreter's: {}",
        first_difference(&got.snapshot, &want.snapshot)
    ));
    Ok(())
}

/// Gives `n` the control's translator: [`Leaky`] under a delayed queue, blocks made at their 16th meeting. A separate
/// frame keeps [`control`]'s under clippy's stack-size threshold (the translator is large).
fn set_leaky(n: &mut UppNode) -> Result<(), Failed> {
    let e = Leaky {
        inner: Scheduled::new(
            Native::new(NativeOptions::default()).map_err(fail)?,
            Schedule::Delay(1_000),
        ),
        runs: 0,
        at: 100,
    };
    // boxed as it is made (the translator's copies on this frame would pass the threshold)
    let mut x = Box::new(
        n.dsp_translator(e)
            .ok_or_else(|| fail("no translator for this machine"))?,
    );
    x.opts.hot = 16;
    let _ = n.set_dsp_xlat(Some(x));
    Ok(())
}

/// The machine's saved state and step once the network has its call active: the call at [`CALL_AT`], answered with
/// Send at [`ANSWER_AT`].
fn call_fork(image: &[u8], codec: Codec, c: &mut Checks) -> Result<(Vec<u8>, u64), Failed> {
    let mut a = machine(image, Net::Cell(codec))?;
    set_xlat(&mut a, Sched::Queue(Schedule::Instant, None))?;
    let e = HostEvent {
        at: CALL_AT,
        kind: HostKind::Call,
        from: "+15551234",
        text: "",
    };
    c.ok(
        "the network's call scripted",
        a.machine.node_mut(0).world().host_event(&e),
    )?;
    press(&mut a, "send", ANSWER_AT, 3_000_000)?;
    let mut r = Folding::with_sound();
    let mut t = ANSWER_AT;
    loop {
        t += 5_200_000;
        let s = a.machine.run(&mut r, t);
        c.eq("the run toward the call", format!("{s:?}"), String::from("Reached"))?;
        if upp(&mut a).network().call_active_at() != 0 {
            break;
        }
        c.ok(&format!("the call active by step {ACTIVE_BY}"), t < ACTIVE_BY)?;
    }
    Ok((a.machine.save().map_err(fail)?, a.machine.steps()))
}

/// A machine run from power-on to `to` (the interpreter's prefix, run once): its state then, saved.
fn fork_at(image: &[u8], net: Net, to: u64, c: &mut Checks) -> Result<Vec<u8>, Failed> {
    let mut a = machine(image, net)?;
    set_xlat(&mut a, Sched::Queue(Schedule::Instant, None))?;
    let s = a.machine.run(&mut Folding::with_sound(), to);
    c.eq(
        &format!("the prefix runs to step {to}"),
        format!("{s:?}"),
        String::from("Reached"),
    )?;
    a.machine.save().map_err(fail)
}

/// The network's call (in the idle screen) and its answer, at `lle_codecs`'s steps; the call must be active by
/// [`ACTIVE_BY`].
const CALL_AT: u64 = 250_000_000;
const ANSWER_AT: u64 = 400_000_000;
const ACTIVE_BY: u64 = 700_000_000;
/// A call's stretch: half a guest second.
const CALL_SPAN: u64 = 13_000_000;

/// Three points of a stretch from `from`, `span` steps long: a third, two thirds, the end.
fn thirds(from: u64, span: u64) -> [u64; 3] {
    [from + span / 3, from + 2 * span / 3, from + span]
}

/// The adaptive multi-rate at 12.2 kbit/s (`--net codec=amr12.2`).
fn amr122() -> Codec {
    Codec::from(ngfxe_emu_core::net_options::SpeechCodec::Amr12_2)
}

/// The trials' builds: every tested `upp` build whose DSP program runs on the emulated Lead3 and whose row names its
/// stretches.
fn sampled() -> Vec<(&'static str, &'static str, Stretches)> {
    ngfxe_tests::builds()
        .trialled()
        .family("upp")
        .lle()
        .having(|f| f.schedules.as_ref())
        .into_iter()
        .map(|b| (b.name, b.pins.0, b.pins.1))
        .collect()
}

fn one(build: &str, which: Stretches, c: &mut Checks) -> Result<(), Failed> {
    let path = die(build).ok_or_else(|| fail(format!("no die for {build}")))?;
    let image = std::fs::read(&path).map_err(fail)?;
    let cell = Net::Cell(Codec::default());
    match which {
        Stretches::FamilyA => {
            stretch(
                "04.08's boot and search",
                &image,
                cell,
                None,
                &[22_000_000, 44_000_000, 66_000_000],
                c,
            )?;
            let idle = fork_at(&image, cell, 400_000_000, c)?;
            stretch(
                "04.08's idle screen",
                &image,
                cell,
                Some(&idle),
                &thirds(400_000_000, 300_000_000),
                c,
            )?;
            for (name, codec) in [("FR", Codec::Fr), ("EFR", Codec::Efr), ("AMR 12.2", amr122())] {
                let (fork, at) = call_fork(&image, codec, c)?;
                if codec == Codec::Fr {
                    control(&image, &fork, at, c)?;
                }
                stretch(
                    &format!("04.08's call at {name}"),
                    &image,
                    Net::Cell(codec),
                    Some(&fork),
                    &thirds(at, CALL_SPAN),
                    c,
                )?;
            }
        }
        Stretches::FamilyB => {
            stretch(
                "03.10's boot and first band scan",
                &image,
                cell,
                None,
                &[15_000_000, 30_000_000, 45_000_000],
                c,
            )?;
            let idle = fork_at(&image, cell, 400_000_000, c)?;
            stretch(
                "03.10's idle screen",
                &image,
                cell,
                Some(&idle),
                &thirds(400_000_000, 300_000_000),
                c,
            )?;
            let (fork, at) = call_fork(&image, Codec::Fr, c)?;
            stretch(
                "03.10's call at FR",
                &image,
                Net::Cell(Codec::Fr),
                Some(&fork),
                &thirds(at, CALL_SPAN),
                c,
            )?;
        }
        Stretches::Tune => {
            let tune = fork_at(&image, Net::Off, 73_000_000, c)?;
            stretch(
                "04.40's start-up tune",
                &image,
                Net::Off,
                Some(&tune),
                &thirds(73_000_000, 52_000_000),
                c,
            )?;
        }
    }
    Ok(())
}

fn main() {
    let mut trials = Vec::new();
    for (build, what, which) in sampled() {
        let name = format!("xlat_schedules {build}: {what}, every compile schedule against the interpreter alone");
        trials.push(trial::on_die(&name, build, false, move |c| one(build, which, c)));
    }
    trial::run_within_jobs(trials);
}
