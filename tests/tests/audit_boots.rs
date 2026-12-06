// SPDX-License-Identifier: MPL-2.0

//! The audit over the tested builds' boots: the contract that makes the quiet window, the sleep skip and the plain
//! batches exact (`docs/architecture/machine.md#timed-models-and-events`), checked on the real node.
//!
//! The builds are the tested `upp` ones, each on its die and on the DSP its goldens were recorded on; `NGFXE_BUILDS`
//! narrows them. Every trial is a firmware trial (`--ignored`), skipped loudly without its die. The default tier runs
//! the `sampled` trials, the long tier the `full` ones (`cargo xtask validate`, `gate` profile).
//!
//! Knobs, each a step count:
//! - `NGFXE_AUDIT_STEPS`: the sampled audit's length (default 5 M; the default tier runs 400 M, to idle).
//! - `NGFXE_AUDIT_FULL_STEPS`: the full audit's length (default 500 k; the long tier runs 20 M).
//! - `NGFXE_AUDIT_LLE_FROM`: where LLE mode's audit starts (default 14 M).
//! - `NGFXE_AUDIT_LLE_STEPS`: LLE mode's audited stretch (default 200 k).

use ngfxe_tests::fail;
use ngfxe_tests::read_image;

use std::time::Instant;

use ngfxe_assembly::config::VnetCell;
use ngfxe_assembly::{AnyNode, Assembled};
use ngfxe_emu_machine::{Audit, RunStop, Sampling, Stats};
use ngfxe_emu_spec::count::parse_count_all;
use ngfxe_node_upp::config::DspSetup;
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::rig::{Rig, runner};

fn count(var: &str, default: u64) -> u64 {
    match std::env::var(var) {
        Ok(s) if !s.trim().is_empty() => parse_count_all(s.trim()).unwrap_or_else(|| panic!("{var}={s}: not a count")),
        _ => default,
    }
}

/// The node's sampling as the `default` tier runs it.
const SAMPLING: Sampling = Sampling {
    exclude: ngfxe_node_upp::AUDIT_UNTICKED,
    ..Sampling::DEFAULT
};

/// Whether `build`'s goldens were recorded on the DSP's own code (a program the stand-in does not admit).
fn own_code(build: &str) -> bool {
    ngfxe_tests::builds()
        .get(build)
        .is_some_and(|b| b.recorded_on_own_code())
}

/// The machine `ngfxe run --no-landmarks` builds on `build`'s die (`Rig::plain`), on the DSP its goldens were
/// recorded on.
fn machine(build: &str) -> Result<Box<Assembled>, Failed> {
    let dsp = if own_code(build) { DspSetup::Lle } else { DspSetup::Hle };
    Ok(Rig { dsp, ..Rig::plain() }.machine(&read_image(build)?)?)
}

/// LLE mode's machine on `build`'s die, as `ngfxe run --dsp lle --wdt-permissive --no-landmarks` builds it: one fabric,
/// the Lead3 as agent 1, the network on.
fn lle_machine(build: &str) -> Result<Box<Assembled>, Failed> {
    let rig = Rig {
        net: Some(VnetCell::default()),
        landmarks: false,
        ..Rig::lle()
    };
    Ok(rig.machine(&read_image(build)?)?)
}

/// How far LLE mode's run hops looking for the DSP at work on an own-code build, and the step by which every such
/// build's DSP is at work \[C:run: by 60 M\].
const HOP: u64 = 1_000_000;
const RUNNING_BY: u64 = 200_000_000;

/// The most steps the sampled audit may move from the sleep skips to the general steps on the DSP's own code: twice
/// the most measured (8 on rh37-v0622, 2 on nhl4jx-v0541 and npl5-v0317, over the `default` tier's 400 M \[C:run\]);
/// none on the stand-in. A check's restore re-derives the node's caches, which may end a sleep skip early; the end
/// state is unchanged.
const MOVED: u64 = 16;

/// `steps` of the boot under `audit`: the stop and the machine's counts.
fn run(a: &mut Assembled, audit: Audit, steps: u64) -> (RunStop, Stats) {
    a.machine.audit_mode(audit);
    let mut r = runner();
    let stop = loop {
        let s = a.machine.run(&mut r, steps);
        r.lines.clear();
        if s != RunStop::Reached || a.machine.steps() >= steps {
            break s;
        }
    };
    (stop, *a.machine.stats())
}

/// The sampled audit (one skip in 64, `ngfxe_node_upp::AUDIT_UNTICKED` left out) over `NGFXE_AUDIT_STEPS` of the
/// boot: no finding, and the end state and counts match the unaudited run's, but for [`MOVED`].
fn sampled(build: &str, c: &mut Checks) -> Result<(), Failed> {
    let steps = count("NGFXE_AUDIT_STEPS", 5_000_000);
    let (mut a, mut b) = (machine(build)?, machine(build)?);
    let t0 = Instant::now();
    let (stop, st) = run(&mut a, Audit::Sampled(SAMPLING), steps);
    let secs = t0.elapsed().as_secs_f64();
    c.eq("the sampled audit", stop, RunStop::Reached)?;
    let (_, plain) = run(&mut b, Audit::Off, steps);
    c.ok(
        "the audited run ended in the unaudited run's state",
        a.machine.save().map_err(fail)? == b.machine.save().map_err(fail)?,
    )?;
    let path = |s: &Stats| (s.general_steps + s.sleep_skipped, s.plain_steps, s.sleep_skips);
    c.eq("the audited run took the unaudited run's path", path(&st), path(&plain))?;
    // step for step on the stand-in; `MOVED` on the DSP's own code
    let moved = st.general_steps.checked_sub(plain.general_steps);
    if own_code(build) {
        c.ok(
            &format!("at most {MOVED} steps went from the sleep skips to the general steps: {moved:?}"),
            moved.is_some_and(|m| m <= MOVED),
        )?;
    } else {
        c.eq("the audited run's general steps", st.general_steps, plain.general_steps)?;
    }
    c.ok("something was checked", st.audited > 0)?;
    say(&format!(
        "sampled {build}: {steps} steps, {} skip(s) checked in place, none changed anything ({} sleep skips, {} plain \
         steps; {} step(s) from the sleep skips to the general ones); {secs:.1} s",
        st.audited,
        st.sleep_skips,
        st.plain_steps,
        moved.unwrap_or(0)
    ));
    Ok(())
}

/// `Audit::Full` over `NGFXE_AUDIT_FULL_STEPS`: every quiet phase, sleep skip and plain batch checked against the work
/// it replaces, whole machine against whole machine.
fn full(build: &str, c: &mut Checks) -> Result<(), Failed> {
    let steps = count("NGFXE_AUDIT_FULL_STEPS", 500_000);
    let mut a = machine(build)?;
    let t0 = Instant::now();
    let (stop, st) = run(&mut a, Audit::Full, steps);
    c.eq("the full audit", stop, RunStop::Reached)?;
    say(&format!(
        "full {build}: {steps} steps, {} skip(s) checked whole, none changed anything; {:.1} s",
        st.audited,
        t0.elapsed().as_secs_f64()
    ));
    Ok(())
}

/// LLE mode's full audit ([`lle_machine`]): unaudited to `NGFXE_AUDIT_LLE_FROM` (on an own-code build, on until the
/// DSP is at work), then `NGFXE_AUDIT_LLE_STEPS` under `Audit::Full` (on such a build, longer until the DSP runs).
/// Every quiet phase, skip and batch, the DSP-only and interleaved ones included, is checked with agent 1 running in
/// item 16b: no finding, and the Lead3 retired instructions.
fn full_lle(build: &str, c: &mut Checks) -> Result<(), Failed> {
    let mut from = count("NGFXE_AUDIT_LLE_FROM", 14_000_000);
    let steps = count("NGFXE_AUDIT_LLE_STEPS", 200_000);
    // the stand-in builds have the DSP at work at 14 M; an own-code build may have it quiet longer (rh37-v0622 to about
    // 40 M \[C:run\]) and at work in bursts after
    let search = own_code(build);
    let mut a = lle_machine(build)?;
    // agent 1's work: the Lead3's instructions (item 16b also runs inside the node's DSP-only and interleaved plain
    // batches, which the machine's counts miss)
    let instret = |a: &Assembled| {
        a.machine
            .nodes()
            .first()
            .and_then(AnyNode::upp)
            .and_then(|n| n.lle())
            .map_or(0, |l| l.agent.core().instret())
    };
    let before = if search {
        let (stop, _) = run(&mut a, Audit::Off, from.saturating_sub(HOP));
        c.eq("the unaudited run to the hop before", stop, RunStop::Reached)?;
        // on, unaudited, to where the DSP is running
        let mut seen = instret(&a);
        loop {
            let (stop, st) = run(&mut a, Audit::Off, from);
            c.eq(&format!("the unaudited run to {from}"), stop, RunStop::Reached)?;
            let now = instret(&a);
            if now > seen || from >= RUNNING_BY {
                break st;
            }
            seen = now;
            from += HOP;
        }
    } else {
        let (stop, st) = run(&mut a, Audit::Off, from);
        c.eq(&format!("the unaudited run to {from}"), stop, RunStop::Reached)?;
        st
    };
    let i0 = instret(&a);
    let t0 = Instant::now();
    // the stretch, and on an own-code build more stretches until the DSP runs
    let mut until = from + steps;
    let st = loop {
        let (stop, st) = run(&mut a, Audit::Full, until);
        c.eq("the full audit", stop, RunStop::Reached)?;
        if !search || instret(&a) > i0 || until >= RUNNING_BY {
            break st;
        }
        until += steps;
    };
    let dsp = instret(&a) - i0;
    c.ok("agent 1 ran in the audited stretch", dsp > 0)?;
    say(&format!(
        "full_lle {build}: {} steps from {from}, {} check(s) whole ({} plain batch(es), {} DSP-only), none changed \
         anything; the DSP {dsp} instruction(s); {:.1} s",
        until - from,
        st.audited - before.audited,
        st.plain_batches - before.plain_batches,
        st.dsp_batches - before.dsp_batches,
        t0.elapsed().as_secs_f64()
    ));
    Ok(())
}

/// The negative control: the CTSI's due reported 10,000 steps late (`UppNode::audit_control_ctsi_due_late`) stops the
/// sampled audit, naming `upp.ctsi` and the step.
fn late_due(build: &str, c: &mut Checks) -> Result<(), Failed> {
    let mut a = machine(build)?;
    a.machine
        .node_mut(0)
        .upp_mut()
        .ok_or_else(|| fail("no UPP node"))?
        .audit_control_ctsi_due_late(10_000);
    let (stop, _) = run(&mut a, Audit::Sampled(SAMPLING), 400_000_000);
    let RunStop::Audit(f) = stop else {
        return Err(fail(format!("the late due was not caught: {stop:?}")));
    };
    c.ok(
        &format!("the finding names the CTSI: {f}"),
        f.section.starts_with("section 'upp.ctsi'"),
    )?;
    say(&format!("a late due on {build}: caught -- {f}"));
    Ok(())
}

/// A leg of the audit, on one build.
type Leg = fn(&str, &mut Checks) -> Result<(), Failed>;

fn main() {
    let builds = ngfxe_tests::builds().trialled().family("upp").selected();
    let mut trials = Vec::new();
    // the control takes one build: the first of those the trials sample
    if let Some(b) = builds.clone().first_per_program().iter().next() {
        let build = b.id;
        trials.push(trial::on_die(
            &format!("sampled: a late due is named {build}"),
            build,
            true,
            move |c| late_due(build, c),
        ));
    }
    let legs: [(&str, Leg); 3] = [("sampled", sampled), ("full", full), ("full_lle", full_lle)];
    for build in builds.ids() {
        for (leg, f) in legs {
            trials.push(trial::on_die(&format!("{leg} {build}"), build, true, move |c| {
                f(build, c)
            }));
        }
    }
    trial::run_within_jobs(trials);
}
