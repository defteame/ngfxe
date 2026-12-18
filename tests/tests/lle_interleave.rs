// SPDX-License-Identifier: MPL-2.0

//! The interleaved batch on the tested builds' dies (a firmware trial of the `default` tier; a loud skip without the
//! dies). The machine is `Rig::lle`'s with the network on (the default cell), through the MCU's boot, the DSP's
//! release, its search for the cell and family B's first band scan. There the MCU and the Lead3 both run, and the
//! node's plain batch runs agent 1's item 16b in each of its steps (`StepNode::plain_interleaves`) where the machine
//! would take a general step.
//!
//! Inside the batch the MCU's waiting loops are passed over, its counting loops taken in closed form, and the MCU run
//! ahead of the DSP over its pure stretches (`ngfxe_node_upp`'s `mcu_wait` and `mcu_lead`,
//! `docs/architecture/machine.md#where-it-lives`).
//!
//! Per build, from power-on:
//!
//! - four machines run to 16 points over the first [`END`] steps ([`with_and_without`]); at each the D4SN version-3
//!   snapshots are byte-identical, the stops equal and every line printed at the same step. The skip takes steps on the
//!   builds whose MCU waits early, the lead on every build, the counting loops on 06.34;
//! - the full audit over [`AUDIT`]'s stretch, and every batch compared whole over [`AUDIT_WAIT`]'s (06.34's counting
//!   loop there) and [`AUDIT_LEAD`]'s, everything on: every plain batch checked against the general steps it replaces
//!   (which run item 16b and every MCU instruction), every quiet window checked; no finding.
//!
//! With `--ignored`: the same comparison to [`LONG_END`], and the speed smoke ([`speed`]).
//!
//! It prints only counts, steps, rates and hashes; the die's bytes are read at run time, the states kept in memory
//! only.

use std::time::Instant;

use ngfxe_assembly::Assembled;
use ngfxe_digest::fnv::fnv1a64_of;
use ngfxe_emu_machine::{Audit, RunStop, Sampling};
use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::builds::upp::McuWait;
use ngfxe_tests::fail;
use ngfxe_tests::read_image;
use ngfxe_tests::rig::{Folding, Rig, builds, snapshot, upp};
use ngfxe_vnet::VnetCell;

/// The points compared.
const POINTS: u64 = 16;
/// The comparison's end: the boot, the DSP's release (~10.5–17.5 M), its search and family B's first band scan.
const END: u64 = 60_000_000;
/// The ignored comparison's end: the start-up tunes, the registration, family B into its idle.
const LONG_END: u64 = 400_000_000;
/// The full audit's stretch: the DSP searching beside the awake MCU on every build.
const AUDIT: (u64, u64) = (20_000_000, 20_030_000);
/// The second audit's stretch: the MCU in its idle loop after the search's answer (from ~35–42 M on 04.08 and family B
/// \[C\]), the DSP beside it.
const AUDIT_WAIT: (u64, u64) = (44_000_000, 45_000_000);
/// The third audit's stretch: the DSP's search beside the awake MCU after [`AUDIT`]'s, where the MCU leads over its
/// pure stretches on every build \[C: the trial's counts\].
const AUDIT_LEAD: (u64, u64) = (20_030_000, 20_530_000);
/// The first DSP generation's latest release of its DSP, where the three stretches above were set: 06.34's MCU releases
/// it at step 13,714,614 (04.08's at 10,475,455, family B's and the 7250i's at 8,264,296–8,285,476) \[C:run\].
const FIRST_RELEASE: u64 = 13_714_614;
/// How far past its DSP's release a machine runs to find it: the later generation's MCU releases its DSP at 39.8 M
/// steps (06.22 \[C:run\]).
const RELEASE_BY: u64 = 100_000_000;
/// 06.34's first receive window, its search's start (17.5 M steps, `LleRuns::sti_to`'s reading \[C:run\]): a build
/// whose row places its search (`Facts::search_at`) has the stretches as far past it.
const FIRST_SEARCH: u64 = 17_500_000;
/// How the build's MCU waits before [`END`] and in [`AUDIT_WAIT`]'s stretch, from its row (`McuWait`).
fn wait_of(name: &str) -> Option<McuWait> {
    ngfxe_tests::builds()
        .trialled()
        .get(name)
        .and_then(|b| b.upp())
        .and_then(|f| f.mcu_wait)
}

/// The speed smoke's stretches: the search (both processors awake) and the start-up tune (family B's from its start
/// request, family A's play from ~78.7 M).
const SEARCH: (u64, u64) = (14_000_000, 26_000_000);
const TUNE: (u64, u64) = (73_000_000, 194_000_000);

/// Which of the interleaved batch's skips are on.
#[derive(Copy, Clone, Debug)]
struct Skips {
    wait: bool,
    count: bool,
    lead: bool,
}

/// As the node is built.
const ALL: Skips = Skips {
    wait: true,
    count: true,
    lead: true,
};
/// The machine without the counting loops and the lead.
const WAIT_ONLY: Skips = Skips {
    wait: true,
    count: false,
    lead: false,
};
/// The machine without the waiting-loop skip.
const NONE: Skips = Skips {
    wait: false,
    count: false,
    lead: false,
};

/// `ngfxe run --dsp lle --wdt-permissive` on the die (the network on), interleaving when `on`, with `skips`.
fn machine_with(image: &[u8], on: bool, skips: Skips) -> Result<Box<Assembled>, Failed> {
    let mut a = Rig {
        net: Some(VnetCell::default()),
        ..Rig::lle()
    }
    .machine(image)?;
    upp(&mut a).set_interleave(on);
    upp(&mut a).set_mcu_wait(skips.wait);
    upp(&mut a).set_mcu_count(skips.count);
    upp(&mut a).set_mcu_lead(skips.lead);
    Ok(a)
}

/// [`machine_with`], the skips as the node is built (on).
fn machine(image: &[u8], on: bool) -> Result<Box<Assembled>, Failed> {
    machine_with(image, on, ALL)
}

/// Four machines from power-on to `end`, compared at [`POINTS`] points: the node as built ([`ALL`]); with the skip but
/// neither the counting loops nor the lead ([`WAIT_ONLY`], `UppNode::set_mcu_count`, `UppNode::set_mcu_lead`); with
/// none of them ([`NONE`], `UppNode::set_mcu_wait`); and not interleaving (`UppNode::set_interleave`: a general step
/// whenever agent 1 runs beside the MCU). Lines are compared as a fold of every line with its step.
fn with_and_without(name: &str, image: &[u8], end: u64, c: &mut Checks) -> Result<(), Failed> {
    let (mut on, mut off) = (machine(image, true)?, machine(image, false)?);
    let mut nowait = machine_with(image, true, NONE)?;
    let mut wait_only = machine_with(image, true, WAIT_ONLY)?;
    let (mut ron, mut roff, mut rnw) = (Folding::new(), Folding::new(), Folding::new());
    let mut r_wo = Folding::new();
    let mut first_hash = None;
    for k in 1..=POINTS {
        let p = end * k / POINTS;
        let (son, soff) = (on.machine.run(&mut ron, p), off.machine.run(&mut roff, p));
        let (snw, s_wo) = (nowait.machine.run(&mut rnw, p), wait_only.machine.run(&mut r_wo, p));
        let (at_on, at_off) = (upp(&mut on).fab().ctx().steps, upp(&mut off).fab().ctx().steps);
        let (at_nw, at_wo) = (
            upp(&mut nowait).fab().ctx().steps,
            upp(&mut wait_only).fab().ctx().steps,
        );
        c.eq(
            &format!("the four runs toward step {p} end alike"),
            (
                format!("{son:?}"),
                at_on,
                format!("{son:?}"),
                at_on,
                format!("{son:?}"),
                at_on,
            ),
            (
                format!("{soff:?}"),
                at_off,
                format!("{snw:?}"),
                at_nw,
                format!("{s_wo:?}"),
                at_wo,
            ),
        )?;
        let (fon, foff, fnw) = (snapshot(&mut on)?, snapshot(&mut off)?, snapshot(&mut nowait)?);
        let f_wo = snapshot(&mut wait_only)?;
        c.ok(
            &format!("the v3 snapshots byte-identical at step {at_on}"),
            fon == foff && fon == fnw && fon == f_wo,
        )?;
        c.eq(
            &format!("the same lines at the same steps to step {at_on}"),
            (ron.fold, ron.lines, ron.fold, ron.lines, ron.fold, ron.lines),
            (roff.fold, roff.lines, rnw.fold, rnw.lines, r_wo.fold, r_wo.lines),
        )?;
        first_hash.get_or_insert(fnv1a64_of(&fon));
        if !matches!(son, RunStop::Reached) {
            break;
        }
    }
    let (st_on, st_off) = (*on.machine.stats(), *off.machine.stats());
    say(&format!(
        "{name}: to step {}: with the interleaved batch {} plain batch(es), {} step(s), {} general step(s), item 16b \
         {} time(s) in the machine; without it {} plain batch(es), {} step(s), {} general step(s), item 16b {} time(s); \
         the first point's snapshot {:#018x}",
        upp(&mut on).fab().ctx().steps,
        st_on.plain_batches,
        st_on.plain_steps,
        st_on.general_steps,
        st_on.item16b,
        st_off.plain_batches,
        st_off.plain_steps,
        st_off.general_steps,
        st_off.item16b,
        first_hash.unwrap_or(0),
    ));
    c.ok(
        "the interleaved batch took steps the machine took alone without it",
        st_on.general_steps < st_off.general_steps && st_on.item16b < st_off.item16b,
    )?;
    c.eq(
        "the waiting-loop skip, the counting loops and the lead leave the batches as they were",
        (
            st_on.plain_batches,
            st_on.plain_steps,
            st_on.general_steps,
            st_on.plain_batches,
            st_on.plain_steps,
            st_on.general_steps,
        ),
        (
            nowait.machine.stats().plain_batches,
            nowait.machine.stats().plain_steps,
            nowait.machine.stats().general_steps,
            wait_only.machine.stats().plain_batches,
            wait_only.machine.stats().plain_steps,
            wait_only.machine.stats().general_steps,
        ),
    )?;
    let w = upp(&mut on).mcu_wait_stats();
    say(&format!(
        "{name}: the MCU's waiting loops: {} iteration(s) recorded, {} confirmed, {} fouled; the MCU virtual {} \
         time(s), woken {}, over {} step(s) ({} jump(s), {} DSP run(s)); agent 1's runs {} with the skip, {} without",
        w.recorded,
        w.confirmed,
        w.fouled,
        w.entered,
        w.woken,
        w.steps,
        w.jumps,
        w.joint,
        upp(&mut on).lle().map_or(0, |l| l.agent.stats().runs),
        upp(&mut nowait).lle().map_or(0, |l| l.agent.stats().runs),
    ));
    if wait_of(name) == Some(McuWait::IdleLoop) {
        c.ok("the waiting-loop skip took steps", w.steps > 0)?;
    }
    let l = upp(&mut on).mcu_lead_stats();
    say(&format!(
        "{name}: the counting loops: {} taken in closed form over {} step(s); the MCU lead: {} lead(s) over {} \
         step(s), {} MCU instruction(s) run, {} set back ({} instruction(s) dropped), {} DSP run(s); agent 1's runs {} \
         with them, {} without",
        w.counted,
        w.count_steps,
        l.leads,
        l.steps,
        l.insns,
        l.set_back,
        l.dropped,
        l.runs,
        upp(&mut on).lle().map_or(0, |l| l.agent.stats().runs),
        upp(&mut wait_only).lle().map_or(0, |l| l.agent.stats().runs),
    ));
    c.ok("the lead took steps", l.steps > 0)?;
    if wait_of(name) == Some(McuWait::CountingLoop) {
        c.ok("the counting loops took steps", w.count_steps > 0)?;
    }
    Ok(())
}

/// Which of the three audits a stretch is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Which {
    /// [`AUDIT`]'s.
    Search,
    /// [`AUDIT_WAIT`]'s.
    Wait,
    /// [`AUDIT_LEAD`]'s.
    Lead,
}

/// The step the build's MCU releases its DSP at, measured on the trial's machine.
///
/// # Errors
/// No release by [`RELEASE_BY`].
fn release_of(image: &[u8]) -> Result<u64, Failed> {
    let mut u = machine(image, true)?;
    let mut r = Folding::new();
    let mut at = 0;
    while at < RELEASE_BY {
        at += 1_000_000;
        let _ = u.machine.run(&mut r, at);
        if let Some(s) = upp(&mut u).lle().and_then(|l| l.released_at) {
            return Ok(s);
        }
    }
    Err(fail(format!("no DSP release by step {RELEASE_BY}")))
}

/// How far the stretches set on the first generation move on build `name`, which releases its DSP at `release`: as
/// much later than [`FIRST_RELEASE`] as it releases it, so the first generation's stay as set and the later
/// generation's sit as far past its release; or, where its row places its search ([`FIRST_SEARCH`]), as much later as
/// its search starts (the Series 30's, which starts it long after the release).
fn shift_of(name: &str, release: u64) -> u64 {
    match ngfxe_tests::builds()
        .get(name)
        .and_then(|b| b.upp())
        .and_then(|f| f.search_at)
    {
        Some(search) => search.saturating_sub(FIRST_SEARCH),
        None => release.saturating_sub(FIRST_RELEASE),
    }
}

/// A stretch set on the first generation, moved by `shift` ([`shift_of`]).
fn shifted((from, to): (u64, u64), shift: u64) -> (u64, u64) {
    (from + shift, to + shift)
}

/// The full audit over `(from, to)` (`audit` the mode: full, or every batch compared whole): no finding, plain batches
/// checked with agent 1 running.
fn full_audit_over(
    name: &str,
    image: &[u8],
    (which, (from, to)): (Which, (u64, u64)),
    audit: Audit,
    c: &mut Checks,
) -> Result<(), Failed> {
    let mut u = machine(image, true)?;
    let mut r = Folding::new();
    let s = u.machine.run(&mut r, from);
    c.eq("the run to the audited stretch", format!("{s:?}"), "Reached".to_owned())?;
    let before = *u.machine.stats();
    let dsp0 = upp(&mut u).lle().map_or(0, |l| l.agent.core().instret());
    let w0 = upp(&mut u).mcu_wait_stats();
    let l0 = upp(&mut u).mcu_lead_stats().steps;
    u.machine.audit_mode(audit);
    let s = u.machine.run(&mut r, to);
    c.eq("the audited run finds nothing", format!("{s:?}"), "Reached".to_owned())?;
    let st = *u.machine.stats();
    let dsp = upp(&mut u).lle().map_or(0, |l| l.agent.core().instret()) - dsp0;
    let w1 = upp(&mut u).mcu_wait_stats();
    let (virt, counted) = (w1.steps - w0.steps, w1.count_steps - w0.count_steps);
    let lead = upp(&mut u).mcu_lead_stats().steps - l0;
    say(&format!(
        "{name}: the audit ({audit:?}) from step {from} to {to}: {} check(s), {} plain batch(es) ({} step(s), the MCU \
         virtual in {virt}, {counted} of them in counting loops, the MCU leading in {lead}), {} general step(s), the \
         DSP {dsp} instruction(s); no finding",
        st.audited - before.audited,
        st.plain_batches - before.plain_batches,
        st.plain_steps - before.plain_steps,
        st.general_steps - before.general_steps,
    ));
    if which == Which::Wait && wait_of(name) == Some(McuWait::IdleLoop) {
        c.ok("the audited stretch holds the MCU's waiting loop passed over", virt > 0)?;
    }
    if which == Which::Wait && wait_of(name) == Some(McuWait::CountingLoop) {
        c.ok("the audited stretch holds a counting loop in closed form", counted > 0)?;
    }
    if which == Which::Lead {
        c.ok("the audited stretch holds the MCU's lead", lead > 0)?;
    }
    c.ok("the DSP ran in the audited stretch", dsp > 0)?;
    c.ok(
        "the audited stretch holds plain batches",
        st.plain_batches > before.plain_batches,
    )
}

fn image(name: &str) -> Result<Vec<u8>, Failed> {
    read_image(name)
}

/// The three audits, each placed by the build's DSP release or its search ([`shift_of`]).
fn full_audit(name: &str, image: &[u8], c: &mut Checks) -> Result<(), Failed> {
    let release = release_of(image)?;
    let shift = shift_of(name, release);
    say(&format!(
        "{name}: the DSP released at step {release}; the audits {:?}, {:?}, {:?}",
        shifted(AUDIT, shift),
        shifted(AUDIT_WAIT, shift),
        shifted(AUDIT_LEAD, shift)
    ));
    full_audit_over(name, image, (Which::Search, shifted(AUDIT, shift)), Audit::Full, c)?;
    let whole = Audit::Sampled(Sampling {
        every: u32::MAX,
        extra: 0,
        batch_every: 1,
        ..Sampling::DEFAULT
    });
    // the waiting-loop audit on the first DSP generation, and on a later one whose row names how its MCU waits (not
    // the 3220: its loops are seldom passed over before 60 M steps, 0 of 9,925 confirmed, and a million steps compared
    // batch by batch would outrun the trial)
    if ngfxe_tests::builds()
        .get(name)
        .is_some_and(|b| b.first_dsp_generation())
        || wait_of(name).is_some()
    {
        full_audit_over(name, image, (Which::Wait, shifted(AUDIT_WAIT, shift)), whole, c)?;
    } else {
        say(&format!(
            "{name}: no waiting-loop audit: the later DSP generation's MCU waits are not read (its row names none)"
        ));
    }
    full_audit_over(name, image, (Which::Lead, shifted(AUDIT_LEAD, shift)), whole, c)
}

fn one_build(name: &'static str, c: &mut Checks) -> Result<(), Failed> {
    let image = image(name)?;
    with_and_without(name, &image, END, c)?;
    full_audit(name, &image, c)
}

/// The ignored comparison to [`LONG_END`].
fn long(name: &'static str, c: &mut Checks) -> Result<(), Failed> {
    let image = image(name)?;
    with_and_without(name, &image, LONG_END, c)
}

/// The speed smoke: steps a second over the search and the start-up tune without the interleaved batch, with it, with
/// the waiting-loop skip and with everything, each from the same state. Indicative only; the bench measures speed
/// (`lle-search`, `lle-tune`).
fn speed(name: &'static str, c: &mut Checks) -> Result<(), Failed> {
    let image = image(name)?;
    for (what, (from, to)) in [("the search", SEARCH), ("the start-up tune", TUNE)] {
        let mut a = machine(&image, true)?;
        let mut r = Folding::new();
        let _ = a.machine.run(&mut r, from);
        let state = a.machine.save().map_err(fail)?;
        let mut rates = Vec::new();
        for (on, skips) in [(false, NONE), (true, NONE), (true, WAIT_ONLY), (true, ALL)] {
            let mut m = machine_with(&image, on, skips)?;
            m.machine.load(&state).map_err(fail)?;
            let mut r = Folding::new();
            let t = Instant::now();
            let _ = m.machine.run(&mut r, to);
            let n = upp(&mut m).fab().ctx().steps - from;
            let v = n as f64 / t.elapsed().as_secs_f64().max(1e-9);
            rates.push(v);
            say(&format!(
                "{name}: {what}, steps {from} to {} with{} the interleaved batch, {skips:?}: {:.2} M steps/s",
                from + n,
                if on { "" } else { "out" },
                v / 1e6
            ));
        }
        say(&format!(
            "{name}: {what}: with the interleaved batch {:.2}x the rate without, with the waiting-loop skip {:.2}x the \
             interleaved batch's, with the counting loops and the lead {:.2}x the skip's (indicative; the bench measures speed)",
            rates[1] / rates[0],
            rates[2] / rates[1],
            rates[3] / rates[2]
        ));
    }
    c.ok("the smoke ran", true)
}

/// A trial's body.
type Body = fn(&'static str, &mut Checks) -> Result<(), Failed>;

fn main() {
    let mut trials = Vec::new();
    for b in builds() {
        let runs: [(&str, Body, bool); 3] = [
            (
                "exact with and without the interleaved batch, the waiting-loop skip and the lead at 16 points; the \
                 audits",
                one_build,
                false,
            ),
            (
                "exact with and without the interleaved batch, the waiting-loop skip and the lead to 400 M steps",
                long,
                true,
            ),
            (
                "the speed smoke: steps a second with and without the interleaved batch, the skip and the lead",
                speed,
                true,
            ),
        ];
        for (what, f, ignored) in runs {
            let name = format!("lle_interleave {b}: {what}");
            trials.push(trial::on_die(&name, b, ignored, move |c| f(b, c)));
        }
    }
    trial::run_within_jobs(trials);
}
