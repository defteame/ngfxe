// SPDX-License-Identifier: MPL-2.0

//! The DSP-only batch on the tested builds' dies (a firmware trial of the `default` tier; a loud skip without the
//! dies). The machine is `Rig::lle`'s; its gate holds the DSP until the MCU readies the rings. Where the machine's
//! sleeping loop steps the gated MCU with the Lead3 running beside it, the node takes many steps in one call
//! (`ngfxe_node_upp`'s `dsp_batch`) or declines and the machine takes each.
//!
//! Where it runs on these builds \[C, measured by this trial and `soak stretches`\]: family B's idle band scans with
//! the MCU asleep (from ~468.4 M steps, then every ~640 M), after a handful of batches; on family A, 06.34's start-up
//! tune with the MCU asleep (from ~122.3 M) and 04.08's idle band scan (from ~469.2 M). With the instruction cache the
//! tunes play on time and the scans are answered before the MCU sleeps.
//!
//! Per build, the prefix runs once with the batch on to a fork just before the stretch (family B: 468 M, before the
//! second band scan; family A: its row), its batch steps pinned. From the fork:
//!
//! - three machines run to 16 points ([`with_and_without`]); at each the D4SN version-3 snapshots are byte-identical,
//!   the stops equal and every line printed at the same step. The batches are the same with and without run-ahead, and
//!   agent 1 runs no more often with it;
//! - the full audit over the stretch's first 100 K steps with the MCU asleep: each DSP-only batch compared with the
//!   general steps it replaces, their quiet device phases forced; no finding. The stretch is short because a full audit
//!   saves the node's 2.7 MB of sections three times a check;
//! - the control over the stretch's first 500 K steps ([`control`]): the batch runs over a hidden due and the audit
//!   names a DSP-only batch.
//!
//! With `--ignored`: the same comparison over family B's first three idle band scans (468 M to 2,010 M), and the speed
//! smoke ([`speed`]).
//!
//! It prints only counts, steps, rates and hashes; the die's bytes are read at run time, the fork's state kept in
//! memory only.

use std::time::Instant;

use ngfxe_assembly::Assembled;
use ngfxe_digest::fnv::fnv1a64_of;
use ngfxe_emu_machine::{Audit, RunStop, Sampling};
use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::fail;
use ngfxe_tests::read_image;
use ngfxe_tests::rig::{Folding, Rig, snapshot, upp};

/// A build and its stretches (its row's `Batch` pins).
type Build = ngfxe_tests::With<ngfxe_tests::builds::upp::Batch>;

/// The tested `upp` LLE builds whose batch stretches were measured.
fn builds() -> Vec<Build> {
    ngfxe_tests::builds()
        .trialled()
        .family("upp")
        .lle()
        .having(|f| f.batch.as_ref())
}

/// The points compared.
const POINTS: u64 = 16;
/// The ignored comparison's and the idle speed smoke's end: family B's first three idle band scans (~468.5 M, ~1.09 G,
/// ~1.74 G).
const IDLE_END: u64 = 2_010_000_000;
/// The idle speed smoke's start: family B's idle, the MCU asleep since ~200 M, before the second band scan.
const IDLE_FROM: u64 = 460_000_000;
/// The steps the CTSI's due is reported late in the control (a timing-engine compare hidden past a batch's steps).
const LATE: u64 = 50;

/// `ngfxe run --dsp lle --net off --wdt-permissive` on the die.
fn machine(image: &[u8]) -> Result<Box<Assembled>, Failed> {
    Ok(Rig::lle().machine(image)?)
}

/// The DSP-only batch's counts: batches, steps.
fn batch_counts(a: &Assembled) -> (u64, u64) {
    let s = a.machine.stats();
    (s.dsp_batches, s.dsp_batch_steps)
}

/// The prefix, run once with the batch on: the machine's state at the fork (in memory only).
fn fork(b: &Build, image: &[u8], c: &mut Checks) -> Result<Vec<u8>, Failed> {
    let mut a = machine(image)?;
    let mut r = Folding::new();
    let s = a.machine.run(&mut r, b.fork);
    c.eq("the prefix runs to the fork", format!("{s:?}"), "Reached".to_owned())?;
    c.eq(
        "the prefix's DSP-only batches as pinned (a handful on family B; none on family A before its fork)",
        batch_counts(&a),
        b.prefix,
    )?;
    a.machine.save().map_err(fail)
}

/// A machine loaded from the fork's state, the batch `on` or off, run-ahead and the wait-loop skip `ahead` or off.
fn from_fork_ahead(image: &[u8], state: &[u8], on: bool, ahead: bool) -> Result<Box<Assembled>, Failed> {
    let mut a = machine(image)?;
    a.machine.load(state).map_err(fail)?;
    let n = upp(&mut a);
    n.set_dsp_batch(on);
    n.set_run_ahead(ahead);
    n.set_spin_skip(ahead);
    Ok(a)
}

/// [`from_fork_ahead`] with run-ahead and the wait-loop skip as the node is built.
fn from_fork(image: &[u8], state: &[u8], on: bool) -> Result<Box<Assembled>, Failed> {
    from_fork_ahead(image, state, on, true)
}

/// Agent 1's runs, and the instructions the wait-loop skip passed over.
fn runs(a: &mut Assembled) -> (u64, u64) {
    let l = upp(a).lle().unwrap();
    (l.agent.stats().runs, l.agent.core().spun().instructions)
}

/// Three machines from the fork to `end`, compared at [`POINTS`] points: the batch with run-ahead and the wait-loop
/// skip, as the node is built (`docs/architecture/machine.md#run-ahead`); the batch without them
/// (`UppNode::set_run_ahead`, `set_spin_skip`: each step's item 16b to its boundary alone); and no batch
/// (`UppNode::set_dsp_batch`: the machine takes each step). Lines are compared as a fold of every line with its step.
/// Returns the batch's counts.
fn with_and_without(b: &Build, image: &[u8], state: &[u8], end: u64, c: &mut Checks) -> Result<(u64, u64), Failed> {
    let (mut on, mut off) = (from_fork(image, state, true)?, from_fork(image, state, false)?);
    let mut stepwise = from_fork_ahead(image, state, true, false)?;
    let (mut ron, mut roff, mut rstep) = (Folding::new(), Folding::new(), Folding::new());
    let span = end - b.fork;
    let mut first_hash = None;
    for k in 1..=POINTS {
        let p = b.fork + span * k / POINTS;
        let (son, soff) = (on.machine.run(&mut ron, p), off.machine.run(&mut roff, p));
        let sstep = stepwise.machine.run(&mut rstep, p);
        let (at_on, at_off) = (upp(&mut on).fab().ctx().steps, upp(&mut off).fab().ctx().steps);
        let at_step = upp(&mut stepwise).fab().ctx().steps;
        c.eq(
            &format!("the three runs toward step {p} end alike"),
            (format!("{son:?}"), at_on, format!("{son:?}"), at_on),
            (format!("{soff:?}"), at_off, format!("{sstep:?}"), at_step),
        )?;
        let (fon, foff, fstep) = (snapshot(&mut on)?, snapshot(&mut off)?, snapshot(&mut stepwise)?);
        c.ok(
            &format!("the v3 snapshots byte-identical at step {at_on}"),
            fon == foff && fon == fstep,
        )?;
        c.eq(
            &format!("the same lines at the same steps to step {at_on}"),
            (ron.fold, ron.lines, ron.fold, ron.lines),
            (roff.fold, roff.lines, rstep.fold, rstep.lines),
        )?;
        first_hash.get_or_insert(fnv1a64_of(&fon));
        if !matches!(son, RunStop::Reached) {
            break;
        }
    }
    let (n_on, n_off) = (batch_counts(&on), batch_counts(&off));
    c.eq("the machine without the batch takes none", n_off, (0, 0))?;
    c.eq(
        "the batches the same with and without run-ahead",
        batch_counts(&stepwise),
        n_on,
    )?;
    let ((runs_on, skipped), (runs_step, _)) = (runs(&mut on), runs(&mut stepwise));
    c.ok("run-ahead runs agent 1 no more often", runs_on <= runs_step)?;
    say(&format!(
        "{}: agent 1's runs {runs_step} without run-ahead, {runs_on} with it; the wait-loop skip passed over {skipped} \
         instruction(s)",
        b.name
    ));
    let (sleep_on, sleep_off) = (on.machine.stats().sleeping_steps, off.machine.stats().sleeping_steps);
    say(&format!(
        "{}: from step {} to {}: {} DSP-only batch(es), {} step(s) in them; {sleep_on} sleeping-loop step(s) left to the \
         machine ({sleep_off} without the batch); the first point's snapshot {:#018x}",
        b.name,
        b.fork,
        upp(&mut on).fab().ctx().steps,
        n_on.0,
        n_on.1,
        first_hash.unwrap_or(0),
    ));
    Ok(n_on)
}

/// The full audit over the band scan's start, from the fork: no finding.
fn full_audit(b: &Build, image: &[u8], state: &[u8], (from, to): (u64, u64), c: &mut Checks) -> Result<(), Failed> {
    let mut u = from_fork(image, state, true)?;
    let mut r = Folding::new();
    let s = u.machine.run(&mut r, from);
    c.eq("the run to the audited stretch", format!("{s:?}"), "Reached".to_owned())?;
    let (checked, batches) = (u.machine.stats().audited, batch_counts(&u));
    u.machine.audit_mode(Audit::Full);
    let s = u.machine.run(&mut r, to);
    c.eq("the audited run finds nothing", format!("{s:?}"), "Reached".to_owned())?;
    let st = u.machine.stats();
    say(&format!(
        "{}: the full audit from step {from} to {to}: {} check(s), {} of them DSP-only batches ({} step(s)), no finding",
        b.name,
        st.audited - checked,
        st.dsp_batches - batches.0,
        st.dsp_batch_steps - batches.1
    ));
    c.ok("the audited stretch holds DSP-only batches", st.dsp_batches > batches.0)
}

/// The control: the CTSI's due reported [`LATE`] (`UppNode::audit_control_ctsi_due_late`, hiding the timer's and the
/// timing engine's edges) under a sampled audit that compares every batch whole and checks nothing else. The batch
/// runs over the hidden due, and the audit names a DSP-only batch.
fn control(b: &Build, image: &[u8], state: &[u8], (from, to): (u64, u64), c: &mut Checks) -> Result<(), Failed> {
    let mut u = from_fork(image, state, true)?;
    let mut r = Folding::new();
    let s = u.machine.run(&mut r, from);
    c.eq(
        "the control's run to its stretch",
        format!("{s:?}"),
        "Reached".to_owned(),
    )?;
    upp(&mut u).audit_control_ctsi_due_late(LATE);
    u.machine.audit_mode(Audit::Sampled(Sampling {
        every: u32::MAX,
        extra: 0,
        batch_every: 1,
        ..Sampling::DEFAULT
    }));
    let s = u.machine.run(&mut r, to);
    say(&format!(
        "{}: the control (the CTSI's due {LATE} steps late, every batch compared whole): {s:?}",
        b.name
    ));
    match s {
        RunStop::Audit(f) => c.eq("the audit names a DSP-only batch", f.what, "DSP-only batch"),
        other => Err(fail(format!("the batch over the hidden due was not caught: {other:?}"))),
    }
}

fn one_build(b: Build, c: &mut Checks) -> Result<(), Failed> {
    let image = read_image(b.name)?;
    let state = fork(&b, &image, c)?;
    let n = with_and_without(&b, &image, &state, b.end, c)?;
    c.ok("the batch took steps in the compared stretch", n.1 > 0)?;
    full_audit(&b, &image, &state, b.audit, c)?;
    control(&b, &image, &state, b.control, c)
}

/// The ignored comparison over family B's first three idle band scans.
fn idle_scans(b: Build, c: &mut Checks) -> Result<(), Failed> {
    let image = read_image(b.name)?;
    let state = fork(&b, &image, c)?;
    let n = with_and_without(&b, &image, &state, IDLE_END, c)?;
    c.ok("the batch took steps over the idle scans", n.1 > 0)
}

/// Steps a second to `to` (a machine loaded at the stretch's start), the batch `on` or off: the rate, the steps run.
fn rate(a: &mut Assembled, on: bool, to: u64) -> (f64, u64) {
    upp(a).set_dsp_batch(on);
    let mut r = Folding::new();
    let s0 = upp(a).fab().ctx().steps;
    let t = Instant::now();
    let _ = a.machine.run(&mut r, to);
    let dt = t.elapsed().as_secs_f64();
    let n = upp(a).fab().ctx().steps - s0;
    (n as f64 / dt.max(1e-9), n)
}

/// The speed smoke: steps a second with and without the batch from the same state, on the DSP's search with the MCU
/// awake (family A from 14 M to its search's answer; family B's first band scan, 20 M to 180 M) and on family B's idle
/// phase (460 M to 2,010 M). Indicative only; the bench measures speed.
fn speed(b: Build, c: &mut Checks) -> Result<(), Failed> {
    let image = read_image(b.name)?;
    let mut stretches = vec![("the search, the MCU awake", b.search)];
    if b.idle_scans {
        stretches.push((
            "the idle phase, three band scans with the MCU asleep",
            (IDLE_FROM, IDLE_END),
        ));
    }
    for (what, (from, to)) in stretches {
        let mut a = machine(&image)?;
        let mut r = Folding::new();
        let _ = a.machine.run(&mut r, from);
        let state = a.machine.save().map_err(fail)?;
        let mut rates = Vec::new();
        for on in [false, true] {
            let mut m = machine(&image)?;
            m.machine.load(&state).map_err(fail)?;
            let (v, n) = rate(&mut m, on, to);
            let (batches, steps) = batch_counts(&m);
            rates.push(v);
            say(&format!(
                "{}: {what}, steps {from} to {} with{} the batch: {:.2} M steps/s ({batches} batch(es), {steps} step(s) in \
                 them)",
                b.name,
                from + n,
                if on { "" } else { "out" },
                v / 1e6
            ));
        }
        say(&format!(
            "{}: {what}: with the batch {:.2}x the rate without (indicative)",
            b.name,
            rates[1] / rates[0]
        ));
    }
    c.ok("the smoke ran", true)
}

/// A trial's body.
type Body = fn(Build, &mut Checks) -> Result<(), Failed>;

fn main() {
    let mut trials = Vec::new();
    for b in builds() {
        // (what, body, ignored, family B only)
        let runs: [(&str, Body, bool, bool); 3] = [
            (
                "exact with and without the DSP-only batch at 16 points; the full audit; its control",
                one_build,
                false,
                false,
            ),
            (
                "exact with and without the batch over three idle band scans",
                idle_scans,
                true,
                true,
            ),
            (
                "the speed smoke: steps a second with and without the batch",
                speed,
                true,
                false,
            ),
        ];
        for (what, f, ignored, b_only) in runs {
            if b_only && !b.idle_scans {
                continue;
            }
            let name = format!("lle_batch {}: {what}", b.name);
            trials.push(trial::on_die(&name, b.name, ignored, move |c| f(b, c)));
        }
    }
    trial::run_within_jobs(trials);
}
