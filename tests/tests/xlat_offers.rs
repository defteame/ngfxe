// SPDX-License-Identifier: MPL-2.0

//! The DSP core's run-ahead loop refuses the same offers the translator would, a firmware trial (default tier; skips
//! loudly without the dies). The loop asks the translator's cold filter, lent to it
//! (`ngfxe_cpu_c55x::xlat::Blocks::lend_filter`), so refused offers (a pc not hot yet, a block being made, a run nearly
//! at its limit) cost no call; without the filter every offer is a call (the reference).
//!
//! Each power-on tune the bench counts runs from the bench's held point for [`SPAN`] steps, with the filter lent and
//! not, on a fresh translator over the desktop executor with every block made at once (the same blocks at the same
//! offers on every host). Both sides must end with the same offers counted, translator counts, profile, cache size,
//! stop, steps and D4SN snapshot; with the filter lent, the translator is called only past it.
//!
//! It prints and checks only counts and hashes, which are public; the forks stay in memory.

use std::fmt::Write as _;
use std::time::Instant;

use ngfxe_assembly::Assembled;
use ngfxe_digest::fnv::fnv1a64_of;
use ngfxe_node_upp::UppNode;
use ngfxe_node_upp::config::DspSetup;
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::fail;
use ngfxe_tests::offers::Counted;
use ngfxe_tests::rig::{Rig, runner, snapshot, upp};
use ngfxe_xlat::exec::Executor;
use ngfxe_xlat_c55x::dispatch::Dispatcher;
use ngfxe_xlat_c55x::{C55x, cache};
use ngfxe_xlat_native::{Native, NativeOptions};
use ngfxe_xlat_testkit::sched::{Schedule, Scheduled};

/// The steps each side runs from the held point: 1.2 guest seconds at 26 M steps a second (0.2 s before the tune and
/// its first second).
const SPAN: u64 = 31_200_000;

/// The translator's lines in the counted report ([`Counted::node`]), after the offers: its counts
/// (`Dispatcher::stats`) and its cache size.
fn translator_lines<E: Executor<C55x>>(x: &Dispatcher<E>, out: &mut dyn core::fmt::Write) -> core::fmt::Result {
    writeln!(out, "counts    {:?}", x.stats())?;
    writeln!(out, "blocks    {} in the cache", x.cache.len())
}

/// `ngfxe run --dsp lle` on the die, quiet, as the bench's held states run it (the network's default cell).
fn machine(image: &[u8]) -> Result<Box<Assembled>, Failed> {
    Ok(Rig {
        dsp: DspSetup::Lle,
        quiet: true,
        ..Rig::plain()
    }
    .machine(image)?)
}

/// Gives `n` a fresh, counted translator on the desktop executor, every block made at once, its filter lent when
/// `lend`.
#[allow(
    clippy::large_stack_frames,
    reason = "a test thread's frame: the counted translator by value before it goes on the heap, some 16 KiB; the test \
              harness's threads have 2 MiB"
)]
fn set_counted(n: &mut UppNode, lend: bool) -> Result<(), Failed> {
    let e = Native::new(NativeOptions::default()).map_err(fail)?;
    let x = n
        .dsp_translator(Scheduled::new(e, Schedule::Instant))
        .ok_or_else(|| fail("no translator for this machine"))?;
    let _ = n.set_dsp_xlat(Some(Box::new(Counted::node(x, lend, translator_lines))));
    Ok(())
}

/// Where a side ends; `report` is the translator's (offers, counts, cache size).
struct End {
    stop: String,
    steps: u64,
    snapshot: Vec<u8>,
    report: String,
    profile: Vec<u8>,
}

/// The numbers of a report's line that starts with `head`, in order.
fn numbers(report: &str, head: &str) -> Vec<u64> {
    let line = report.lines().find(|l| l.starts_with(head)).unwrap_or("");
    line.split(|c: char| !c.is_ascii_digit())
        .filter_map(|w| w.parse().ok())
        .collect()
}

/// The offers' counts from a report: (every offer, the calls, past the lent filter, refused in the loop).
fn offers(report: &str) -> [u64; 4] {
    let mut n = [0u64; 4];
    let all = numbers(report, "offers");
    let paths = numbers(report, "paths");
    for (i, v) in all.iter().take(1).chain(paths.iter().take(3)).enumerate() {
        n[i] = *v;
    }
    n
}

fn one(build: &str, what: &str, held: u64, c: &mut Checks) -> Result<(), Failed> {
    let path = ngfxe_tests::die(build).ok_or_else(|| fail(format!("no die for {build}")))?;
    let image = std::fs::read(&path).map_err(fail)?;
    // the prefix, once: its end state does not depend on the translator, which only makes it faster
    let t0 = Instant::now();
    let mut a = machine(&image)?;
    set_counted(upp(&mut a), true)?;
    let s = a.machine.run(&mut runner(), held);
    c.eq(
        &format!("{what}: the prefix runs to step {held}"),
        format!("{s:?}"),
        String::from("Reached"),
    )?;
    let fork = a.machine.save().map_err(fail)?;
    drop(a);
    say(&format!(
        "{what}: the prefix to step {held} in {:.1} s",
        t0.elapsed().as_secs_f64()
    ));
    let mut ends = Vec::new();
    for lend in [false, true] {
        let t0 = Instant::now();
        let mut a = machine(&image)?;
        a.machine.load(&fork).map_err(fail)?;
        set_counted(upp(&mut a), lend)?;
        let stop = a.machine.run(&mut runner(), held + SPAN);
        let snapshot = snapshot(&mut a)?;
        let end = End {
            stop: format!("{stop:?}"),
            steps: a.machine.steps(),
            snapshot,
            report: upp(&mut a).dsp_xlat_report().unwrap_or_default(),
            profile: upp(&mut a).dsp_xlat_profile().unwrap_or_default(),
        };
        let o = offers(&end.report);
        say(&format!(
            "{what}, the filter lent {}: {} offers ({} call(s), {} past the lent filter, {} refused in the loop), {} \
             block(s) in the profile's {} bytes (fold {:016x}), snapshot {:016x}, in {:.1} s",
            if lend { "yes" } else { "no" },
            o[0],
            o[1],
            o[2],
            o[3],
            cache::parse_profile(&end.profile).map_or(0, |p| p.len()),
            end.profile.len(),
            fnv1a64_of(&end.profile),
            fnv1a64_of(&end.snapshot),
            t0.elapsed().as_secs_f64()
        ));
        ends.push(end);
    }
    let (old, new) = (&ends[0], &ends[1]);
    c.eq(&format!("{what}: the stop"), &old.stop, &new.stop)?;
    c.eq(&format!("{what}: the steps"), old.steps, new.steps)?;
    // the report's lines that differ, but for `paths`: the paths the offers took are what lending changes
    let mut differ = String::new();
    for (l, r) in old.report.lines().zip(new.report.lines()) {
        if l != r && !l.starts_with("paths") {
            let _ = write!(differ, "\n  off: {l}\n  on:  {r}");
        }
    }
    c.eq(
        &format!("{what}: the report's lines (offers, counts, blocks) that differ"),
        (differ.as_str(), old.report.lines().count()),
        ("", new.report.lines().count()),
    )?;
    c.eq(
        &format!("{what}: the profile (the blocks made)"),
        &old.profile,
        &new.profile,
    )?;
    c.eq(
        &format!("{what}: the snapshot"),
        fnv1a64_of(&old.snapshot),
        fnv1a64_of(&new.snapshot),
    )?;
    let (o, n) = (offers(&old.report), offers(&new.report));
    c.eq(&format!("{what}: not lent, every offer a call"), (o[2], o[3]), (0, 0))?;
    c.eq(&format!("{what}: lent, no call"), n[1], 0)?;
    c.ok(
        &format!("{what}: offers refused in the loop and past the filter ({n:?})"),
        n[3] > 1_000_000 && n[2] > 1_000,
    )?;
    Ok(())
}

fn main() {
    let mut trials = Vec::new();
    for b in ngfxe_tests::builds()
        .trialled()
        .family("upp")
        .having(|f| f.held_tune.as_ref())
    {
        let (build, what, held) = (b.name, b.tune, b.held);
        let name = format!(
            "xlat_offers {build}: {what}'s power-on tune, the offers refused in the core's loop and by the translator"
        );
        trials.push(trial::on_die(&name, build, false, move |c| one(build, what, held, c)));
    }
    trial::run_within_jobs(trials);
}
