// SPDX-License-Identifier: MPL-2.0

//! **The 6230's machine, timed** (the feature `tiku`): `ngfxe-bench tiku IMAGE --build BUILD --steps N [--every M]` lays
//! the TIKU build `BUILD`'s plain MCU image (as the firmware tools decrypt it) raw on its first board, as the node's
//! trials do, and runs the machine to step `N`, printing every `M` steps (default 10 M) the stretch's wall time and
//! steps per second, and at the end the three stretches the DSPs mark: to the first DSP's release (the MCU alone, the
//! DSPs held), from it to the last DSP's first `IDLE` (the boot to B8), and from there to `N` (idle). A build without
//! LLE mode has no DSP agents: the whole run is the first stretch (the DSPs held throughout). Wall time on the host's
//! clock, the machine's own construction outside it.

use std::time::Instant;

use ngfxe_desc::ResolvedNode;
use ngfxe_emu_core::build::{Accel, LaidMedia, LaidMedium, NodeBuildOptions};
use ngfxe_emu_machine::{Fire, Flow, Machine, MachineConfig, RunStop, Runner};
use ngfxe_emu_session::open::tiku::{self, DieBoard, ImageFlag, Nor};
use ngfxe_node_tiku::{TIME_BASE, TikuBuilder, TikuNode, TikuOptions};

/// The stride while a mark may still fall: the stretches' edges are within it, whatever the cadence.
const FINE: u64 = 100_000;

/// The step from which the stops are cut to [`FINE`] until B8, so the stretch with the DSPs held runs in the cadence's
/// strides: 05.50's first release is at step 12.73 M \[C:run\]; a build that released before it would see its release
/// mark at its first stop past it.
const MARKS_FROM: u64 = 12_000_000;

/// The step the run stops at next, from step `now`: the next multiple of `every` (the next print) or `end`; while a mark
/// may still fall (`marking`: LLE mode, B8 not yet seen), a stop that would pass [`MARKS_FROM`] is cut to it, and from
/// it on to [`FINE`] — keyed on the next stop, so a cadence coarser than the marks' distance from a print never carries
/// a mark to the print after it.
fn next_stop(now: u64, every: u64, end: u64, marking: bool) -> u64 {
    let print = (now / every + 1).saturating_mul(every).min(end);
    if !marking || print <= MARKS_FROM {
        print
    } else if now < MARKS_FROM {
        MARKS_FROM
    } else {
        print.min(now + FINE)
    }
}

/// A runner that does nothing at the cadences.
struct Quiet;

impl Runner<TikuNode> for Quiet {
    fn fire(&mut self, _: &mut [TikuNode], _: &mut Fire<'_>) -> Flow {
        Flow::Go
    }
}

/// `tiku IMAGE --build BUILD --steps N [--every M]`.
///
/// # Errors
///
/// Usage, the image, the machine's refusal or stop.
pub(crate) fn run(args: &[String]) -> Result<(), String> {
    let usage = || "usage: ngfxe-bench tiku IMAGE --build BUILD --steps N [--every M]".to_owned();
    let (mut image, mut build, mut steps, mut every) = (None, None, None, 10_000_000u64);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--build" => build = it.next().cloned(),
            "--steps" => steps = it.next().and_then(|v| v.replace('_', "").parse::<u64>().ok()),
            "--every" => {
                every = it
                    .next()
                    .and_then(|v| v.replace('_', "").parse::<u64>().ok())
                    .ok_or_else(usage)?
            }
            p if image.is_none() && !p.starts_with("--") => image = Some(p.to_owned()),
            _ => return Err(usage()),
        }
    }
    let (Some(image), Some(id), Some(steps)) = (image, build, steps) else {
        return Err(usage());
    };
    let plain = std::fs::read(&image).map_err(|e| format!("{image}: {e}"))?;
    let (_, build) = ngfxe_catalogue::CATALOGUE
        .build(&id)
        .ok_or_else(|| format!("{id} is not registered"))?;
    let board = build.pins.ok_or_else(|| format!("{id} has no pins"))?.board;
    let r = ResolvedNode::of(board, board.step_node.id).ok_or("the board's node")?;
    let facts = ngfxe_node_tiku::board_facts(&r).map_err(|e| e.to_string())?;
    let die = DieBoard {
        id: board.id,
        nor: Nor {
            base: 0,
            size: u32::try_from(facts.nor_bytes).map_err(|_| "the NOR's size")?,
        },
    };
    let raw = tiku::raw("mcu.bin", &plain, ImageFlag::Firmware, &die).map_err(|e| e.to_string())?;
    let mut media = LaidMedia::default();
    media.media.push(LaidMedium {
        slot: ngfxe_node_tiku::NOR_SLOT,
        bytes: raw.die.into_boxed_slice(),
    });
    let opts = NodeBuildOptions {
        power_key_held: true,
        trace: None,
    };
    let mut node_opts = TikuOptions::default();
    node_opts.run.quiet = true;
    // no cell on the air (`--net off`), as before the node had a radio
    let w = ngfxe_assembly::WorldOptions {
        cell: None,
        ..ngfxe_assembly::WorldOptions::default()
    };
    let net = ngfxe_assembly::world::tiku_network(&w, &node_opts, TIME_BASE.step_hz()).map_err(|e| e.to_string())?;
    let n = TikuBuilder::build(&r, &opts, &node_opts, net, media, &Accel::default()).map_err(|e| e.to_string())?;
    let lle = n.dsp_agents().is_some();
    let mut m: Machine<TikuNode> =
        Machine::stepped(n, MachineConfig::stepped(TIME_BASE)).map_err(|e| format!("{e:?}"))?;
    println!(
        "tiku     {id} from {image}: to step {steps}, LLE mode {}",
        if lle { "on" } else { "off" }
    );
    // the stretches' marks: the first release, the last DSP's first IDLE
    let (mut released, mut b8) = (None::<(u64, f64)>, None::<(u64, f64)>);
    let t0 = Instant::now();
    let mut last = (0u64, 0.0f64);
    while m.steps() < steps {
        let to = next_stop(m.steps(), every, steps, lle && b8.is_none());
        match m.run(&mut Quiet, to) {
            RunStop::Reached => {}
            other => {
                let stop = m.nodes()[0].fab().stop.clone().unwrap_or_default();
                return Err(format!("the run stopped at step {}: {other:?} {stop}", m.steps()));
            }
        }
        let now = (m.steps(), t0.elapsed().as_secs_f64());
        if let Some(a) = m.nodes()[0].dsp_agents() {
            if released.is_none() && a.iter().any(|g| g.released_at.is_some()) {
                released = Some(now);
            }
            if b8.is_none() && a.iter().all(|g| g.first_idle.is_some()) {
                b8 = Some(now);
            }
        }
        if now.0.is_multiple_of(every) || now.0 == steps {
            let (ds, dt) = (now.0 - last.0, now.1 - last.1);
            println!(
                "speed    step {:>11}  {:>8.3} s  {:>7.2} M steps/s",
                now.0,
                dt,
                ds as f64 / dt.max(1e-9) / 1e6
            );
            last = now;
        }
    }
    let end = (m.steps(), t0.elapsed().as_secs_f64());
    let stretch = |name: &str, a: (u64, f64), b: (u64, f64)| {
        let (ds, dt) = (b.0 - a.0, b.1 - a.1);
        println!(
            "stretch  {name:<28} steps {:>11}..{:<11} {:>8.3} s  {:>7.2} M steps/s  {:.3}x real time",
            a.0,
            b.0,
            dt,
            ds as f64 / dt.max(1e-9) / 1e6,
            ds as f64 / TIME_BASE.step_hz() as f64 / dt.max(1e-9)
        );
    };
    match (released, b8) {
        (Some(r), Some(b)) => {
            stretch("the DSPs held (to release)", (0, 0.0), r);
            stretch("the boot to B8", r, b);
            stretch("idle (from B8)", b, end);
        }
        _ => stretch("the whole run", (0, 0.0), end),
    }
    stretch("all", (0, 0.0), end);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{FINE, MARKS_FROM, next_stop};

    /// The stops a run makes to `end` at the cadence `every`, the marks at `marks` (each seen at the first stop at or
    /// past it; marking until the last is seen), and the stop each mark was seen at.
    fn walk(every: u64, end: u64, marks: [u64; 2]) -> (Vec<u64>, [u64; 2]) {
        let (mut now, mut stops, mut seen) = (0, Vec::new(), [None, None]);
        while now < end {
            now = next_stop(now, every, end, seen[1].is_none());
            stops.push(now);
            for (k, at) in marks.iter().enumerate() {
                if seen[k].is_none() && now >= *at {
                    seen[k] = Some(now);
                }
            }
        }
        (stops, seen.map(Option::unwrap))
    }

    #[test]
    fn a_coarse_cadence_still_puts_the_release_and_b8_at_their_steps() {
        // 05.50's first release and its last first `IDLE` under the interim timing
        let marks = [12_733_024, 15_504_723];
        for every in [1_000_000, 10_000_000, 50_000_000] {
            let (stops, seen) = walk(every, 200_000_000, marks);
            for (at, mark) in seen.iter().zip(marks) {
                assert!(
                    *at >= mark && *at - mark < FINE,
                    "cadence {every}: mark {mark} seen at {at}"
                );
            }
            // after B8 the stops are the prints again, each at a multiple of the cadence, and the run ends at its end
            let after: Vec<u64> = stops.iter().copied().filter(|s| *s > seen[1]).collect();
            assert!(
                after.iter().all(|s| s % every == 0 || *s == 200_000_000),
                "cadence {every}: {after:?}"
            );
            assert_eq!(stops.last(), Some(&200_000_000));
            // before the marks' stretch the stops are the prints: the held stretch runs in the cadence's strides
            let before: Vec<u64> = stops.iter().copied().filter(|s| *s < MARKS_FROM).collect();
            assert!(before.iter().all(|s| s % every == 0), "cadence {every}: {before:?}");
        }
    }

    #[test]
    fn without_marks_the_stops_are_the_prints() {
        let mut now = 0;
        let mut stops = Vec::new();
        while now < 35 {
            now = next_stop(now, 10, 35, false);
            stops.push(now);
        }
        assert_eq!(stops, [10, 20, 30, 35]);
    }
}
