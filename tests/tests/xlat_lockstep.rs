// SPDX-License-Identifier: MPL-2.0

//! The DSP translator in lockstep with a shadow interpreter over the recorded worlds: calls (FR, EFR, AMR; families A
//! and B), a tune, the search and idle (`ngfxe_xlat_testkit::replay`), over the safe-Rust and the desktop executors.
//! After every block and every chain, the register file, counters, tripwires and memory writes must match the
//! interpreter's and the pc must follow the recording; at the end, the `lead3` section and memory hashes must match.
//! Each world also runs linked with I/O in a block's first bundle only (as the machine translates), resumed from a
//! mid-run snapshot (byte-identical to the interpreter's), from a warm start, and again with the blocks of its linked
//! run carried to a new core (as a session's carry takes them: each checked by content at its next entry). Its coverage
//! (instructions run translated, or passed as a repeated NOP's time) must reach
//! `ngfxe_xlat_testkit::replay::COVERAGE_FLOOR`.
//!
//! The worlds hold the DSP's code and data, so they live outside the tree, in `xlat-worlds/*.xlw` under the cache root;
//! `cargo xtask xlat-web worlds` makes them from the dies. Without them every trial skips loudly.
//!
//! `NGFXE_XLAT_LOCKSTEP`: set (not `0`), the trials run, as in the default tier's step; unset, they are registered
//! ignored unless `NGFXE_REQUIRE_CORPUS` is set.

use std::path::PathBuf;

use ngfxe_cpu_c55x::xlat::Blocks;
use ngfxe_testkit::corpus::Root;
use ngfxe_testkit::cpu::wall_secs;
use ngfxe_testkit::trial::{self, Checks, Failed, Trial, say};
use ngfxe_xlat::exec::{Executor, Safe};
use ngfxe_xlat_c55x::C55x;
use ngfxe_xlat_c55x::dispatch::{DispatchOptions, Dispatcher};
use ngfxe_xlat_c55x::front::{FrontOptions, IoMode};
use ngfxe_xlat_native::{Native, NativeOptions};
use ngfxe_xlat_testkit::replay::{COVERAGE_FLOOR, Replay, ReplayOptions, World, WorldBus, replay, translator};

/// The worlds' folder: `xlat-worlds` in the cache root (`ngfxe_testkit::corpus::cache_root`).
fn worlds_dir() -> Option<PathBuf> {
    Some(ngfxe_testkit::corpus::cache_root().ok()?.join("xlat-worlds"))
}

/// The desktop executor, its write log on for the memory comparison.
fn native() -> Native<C55x> {
    Native::new(NativeOptions {
        log_writes: true,
        ..NativeOptions::default()
    })
    .unwrap()
}

/// Runs `path`'s world on the interpreter, then in lockstep over executors from `make`; `warm` adds the warm start.
fn one_world<E: Executor<C55x>>(
    path: &PathBuf,
    make: &dyn Fn() -> E,
    warm: bool,
    c: &mut Checks,
) -> Result<(), Failed> {
    let bytes = std::fs::read(path).map_err(|e| Failed::from(format!("{}: {e}", path.display())))?;
    let w = World::from_bytes(&bytes).map_err(|e| Failed::from(format!("not a world: {}", e.0)))?;
    let interp = ReplayOptions {
        translate: false,
        ..ReplayOptions::default()
    };
    let ri = replay(&w, None, &mut translator(Safe::new(), &interp), interp, &wall_secs);
    c.eq(
        "the interpreter's run: steps whose bundle is not the recording's",
        ri.diverged,
        0,
    )?;
    let mut lines = Vec::new();
    for (chain, io, link_rechecks) in [
        (false, IoMode::Any, false),
        (true, IoMode::Any, false),
        (true, IoMode::FirstBundle, false),
        (true, IoMode::FirstBundle, true),
    ] {
        let o = ReplayOptions {
            lockstep: true,
            dispatch: DispatchOptions {
                chain,
                front: FrontOptions {
                    io,
                    link_rechecks,
                    ..FrontOptions::default()
                },
                ..DispatchOptions::default()
            },
            ..ReplayOptions::default()
        };
        let mut xl = translator(make(), &o);
        let r = replay(&w, None, &mut xl, o, &wall_secs);
        let what = match (chain, io, link_rechecks) {
            (false, ..) => "block by block",
            (true, IoMode::FirstBundle, true) => {
                "linked, I/O in a first bundle alone, recheck ends checked in the block"
            }
            (true, IoMode::FirstBundle, false) => "linked, I/O in a first bundle alone",
            (true, ..) => "linked",
        };
        if r.mismatches != 0 {
            say(&format!("  {what}: {}", r.first_mismatch.join("\n    ")));
        }
        for (check, got, want) in r.against(&ri) {
            c.eq(&format!("{what}: {check}"), got, want)?;
        }
        // the floor applies with port accesses anywhere; the first-bundle run leaves its I/O loops to the interpreter
        if io == IoMode::Any {
            c.ok(
                &format!(
                    "{what}: coverage {:.2} % at least {:.0} %",
                    100.0 * r.coverage(),
                    100.0 * COVERAGE_FLOOR
                ),
                r.coverage() >= COVERAGE_FLOOR,
            )?;
        }
        let d = &r.dispatch;
        lines.push(format!(
            "{what}: {:.2} % of {} instructions translated or passed as time ({} a repeated NOP's), {} block entries ({} linked, {} in the blocks' code, {} at a resume point), exits [variant, end, side] {:?}, {} blocks",
            100.0 * r.coverage(),
            r.instructions,
            r.passed,
            d.entries,
            d.linked,
            d.hops,
            d.resumed,
            d.exits,
            r.blocks
        ));
        if chain && io == IoMode::Any && warm {
            let profile = xl.cache.profile().to_vec();
            let line = warm_start(
                &w,
                &profile,
                make,
                o,
                (r.coverage(), xl.cache.dropped_useless),
                (ri.lead3, ri.mem),
                c,
            )?;
            lines.push(line);
        }
        if chain && io == IoMode::Any {
            let line = carried(&w, &mut xl, o, r.coverage(), (ri.lead3, ri.mem), c)?;
            lines.push(line);
        }
    }
    let k = snapshots(&w, make, (ri.lead3, ri.mem), c)?;
    say(&format!(
        "xlat_lockstep {} ({}, {} steps): {}; snapshot at step {} identical, resumed identical",
        path.file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default(),
        w.label,
        w.steps.len(),
        lines.join("; "),
        k
    ));
    Ok(())
}

/// Checks that mid-run snapshots of `w`, translated and interpreted, are byte-identical and that a run resumed from the
/// translated one ends at `end`; returns the snapshot's step. Separate so `one_world`'s frame stays under clippy's
/// stack-size threshold.
fn snapshots<E: Executor<C55x>>(
    w: &World,
    make: &dyn Fn() -> E,
    end: (u64, u64),
    c: &mut Checks,
) -> Result<usize, Failed> {
    let half = (w.steps.len() / 2) as u32;
    let ox = ReplayOptions {
        snap_at: half,
        ..ReplayOptions::default()
    };
    let rx = replay(w, None, &mut translator(make(), &ox), ox, &wall_secs);
    let sx = rx.snap.ok_or_else(|| Failed::from("no snapshot taken"))?;
    let oi = ReplayOptions {
        translate: false,
        snap_at: sx.k as u32,
        ..ReplayOptions::default()
    };
    let ri2 = replay(w, None, &mut translator(Safe::new(), &oi), oi, &wall_secs);
    let si = ri2.snap.ok_or_else(|| Failed::from("no interpreter snapshot"))?;
    for (check, holds) in sx.against(&si) {
        c.ok(check, holds)?;
    }
    let o = ReplayOptions::default();
    let rr = replay(w, Some(&sx), &mut translator(make(), &o), o, &wall_secs);
    c.eq("resumed translated: the lead3 section at the end", rr.lead3, end.0)?;
    c.eq("resumed translated: the memory at the end", rr.mem, end.1)?;
    Ok(sx.k)
}

/// The warm start: a fresh translator makes the cold run's `profile` ahead of the same run in lockstep, which must end
/// at `end`, keep at least the cold run's coverage and translate few blocks after the start.
fn warm_start<E: Executor<C55x>>(
    w: &World,
    profile: &[ngfxe_xlat_c55x::cache::ProfileEntry],
    make: &dyn Fn() -> E,
    o: ReplayOptions,
    cold: (f64, u64),
    end: (u64, u64),
    c: &mut Checks,
) -> Result<String, Failed> {
    let mut xw = translator(make(), &o);
    let mut rw = Box::new(Replay::new(w, None, o));
    let made = rw.warm(&mut xw, profile);
    let ahead = xw.stats.translated;
    rw.run(w, &mut xw, usize::MAX, &wall_secs);
    let rep = rw.finish(&xw);
    c.eq("warm: lockstep mismatches", rep.mismatches, 0)?;
    c.eq("warm: the lead3 section at the end", rep.lead3, end.0)?;
    c.eq("warm: the memory at the end", rep.mem, end.1)?;
    c.eq("warm: the profile's entries made", made, profile.len() as u64)?;
    let after = rep.dispatch.translated - ahead;
    // blocks dropped as useless are made again; 1 % of the profile allows for the order: with every block there from
    // the start, a resume point where the cold run had no block yet is closed and made as a block
    let useless = cold.1 + xw.cache.dropped_useless + profile.len() as u64 / 100;
    c.ok(
        &format!(
            "warm: {after} block(s) translated after the warm start, at most the {useless} dropped as useless and 1 % of the profile"
        ),
        after <= useless,
    )?;
    c.ok(
        &format!(
            "warm: coverage {:.3} %, at least the cold run's {:.3} %",
            100.0 * rep.coverage(),
            100.0 * cold.0
        ),
        rep.coverage() > cold.0 - 0.000_5,
    )?;
    Ok(format!(
        "warm: {made} of {} profiled made ahead, {after} after, {:.2} %",
        profile.len(),
        100.0 * rep.coverage()
    ))
}

/// Carried: the translator that ran `w` linked, taken to a new core as a session's carry takes it (`Blocks::rebind`:
/// every block kept, checked by content at its next entry), runs the world again in lockstep from its start. It must
/// end at `end` and keep at least the `cold` run's coverage (its blocks run from their first meeting).
fn carried<E: Executor<C55x>>(
    w: &World,
    xl: &mut Dispatcher<E>,
    o: ReplayOptions,
    cold: f64,
    end: (u64, u64),
    c: &mut Checks,
) -> Result<String, Failed> {
    let before = xl.stats();
    let kept = xl.cache.len();
    <Dispatcher<E> as Blocks<WorldBus>>::rebind(xl);
    let rep = replay(w, None, xl, o, &wall_secs);
    c.eq("carried: lockstep mismatches", rep.mismatches, 0)?;
    c.eq("carried: the lead3 section at the end", rep.lead3, end.0)?;
    c.eq("carried: the memory at the end", rep.mem, end.1)?;
    // the translator's counts run on across the carry: this run's are the difference
    let d = &rep.dispatch;
    let coverage = if rep.instructions == 0 {
        0.0
    } else {
        (d.instrs - before.instrs + rep.passed) as f64 / rep.instructions as f64
    };
    c.ok(
        &format!(
            "carried: coverage {:.3} %, at least the cold run's {:.3} %",
            100.0 * coverage,
            100.0 * cold
        ),
        coverage > cold - 0.000_5,
    )?;
    Ok(format!(
        "carried: {kept} block(s) to a new core, {} checked by content ({} dropped), {} made after, {:.2} %",
        d.verified - before.verified,
        d.dropped - before.dropped,
        d.translated - before.translated,
        100.0 * coverage
    ))
}

fn main() {
    let on = trial::archive_tier("NGFXE_XLAT_LOCKSTEP");
    let mut trials = Vec::new();
    let worlds: Vec<PathBuf> = worlds_dir()
        .and_then(|d| std::fs::read_dir(d).ok())
        .map(|it| {
            let mut v: Vec<PathBuf> = it
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x == "xlw"))
                .collect();
            v.sort();
            v
        })
        .unwrap_or_default();
    if worlds.is_empty() {
        trials.push(trial::absent(
            "xlat_lockstep: the recorded worlds",
            "no recorded worlds in NGFXE_CACHE/xlat-worlds (`cargo xtask xlat-web worlds` makes them from the dies)",
        ));
    }
    for path in worlds {
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        for native_exec in [false, true] {
            let name = if native_exec {
                format!(
                    "xlat_lockstep {stem} native: the desktop executor in lockstep with the interpreter, coverage, snapshots"
                )
            } else {
                format!("xlat_lockstep {stem}: the translator in lockstep with the interpreter, coverage, snapshots")
            };
            let (n, p) = (name.clone(), path.clone());
            trials.push(
                Trial::test(name, move || {
                    let mut c = Checks::new(&n);
                    // the warm start over the safe executor only: it is the dispatcher's, the same for both
                    if native_exec {
                        one_world(&p, &native, false, &mut c)?;
                    } else {
                        one_world(&p, &Safe::new, true, &mut c)?;
                    }
                    c.finish()
                })
                .with_kind(Root::Cache.canonical())
                .with_ignored_flag(!on),
            );
        }
    }
    trial::run_within_jobs(trials);
}
