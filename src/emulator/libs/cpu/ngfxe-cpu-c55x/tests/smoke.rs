// SPDX-License-Identifier: MPL-2.0

//! The frame's smoke run: each build's DSP reset handler, from the reset vector, on the bare harness with the die's DSP
//! layout (`ngfxe_c55x_kit::dct4::die`). A firmware trial in the `default` tier; the dies are read at test time
//! (`NGFXE_CACHE/dies`, default `%LOCALAPPDATA%\ngfxe\dies`), and without one the trial skips loudly.
//!
//! At the frame's reach, the handler's first 33 instructions (`REACH`, a fixed point whatever the run does after it),
//! each trial checks public facts only (bit positions, ports, counts, addresses; no firmware byte, no constant the code
//! loads):
//!
//! - the reset path: IVPD = `0xFFFF` fetches vector 0 from the boot window, whose first byte's bits 29–28 read `10`
//!   (every vector record starts `0x6A`) \[C\]: revision 2's 32-bit stack, the Lead3's own dual stacks with slow
//!   return (the delta register's `L3-STACK`) \[D\];
//! - the handler's first steps: INTM (`ST1_55` bit 10) and `ST3_55` bits 7–8 set, both stack pointers written, the
//!   two idle-handshake polls of MMR `0x37` passed (`ST3_55` bits 0–1 clear), and the I/O: one write to port
//!   `0x0000`, then writes to DSPMIF's port `0x5803`;
//! - the MDP page model on the firmware's own code: the first data reads are the zero-fill tables' first record, read
//!   through `MDP05` at the measured addresses (04.08 `0x40FC1C`, 06.34 `0x40FC84`, RM-37 `0x40F52C`), where the
//!   revision-2 model would read page 0.
//!
//! Then the run goes on for at most `BUDGET` bundles to a stop, an idle or the budget, and prints where. A stop must
//! be the unknown-access policy's (a row or an operand form with no semantics, an unknown opcode or MMR), never the
//! frame's own trouble (an unmapped access in the die's layout, a malformed pair).
//!
//! On 04.08 the manuals' machine ([`Config::rev2`]) stops at the handler's first MDP-form move, a Lead3 delta that
//! revision 2 does not define.

#![allow(clippy::disallowed_methods)]

mod support;

use ngfxe_cpu_c55x::{BareBus, Config, Lead3, Mode, StackMode, Step, Stop};
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use support::{BUILDS, Recorder, die};

/// The frame's reach: the handler's instructions before its first computation (the D unit's `AND k16, src, dst`).
const REACH: u64 = 33;

/// Bundles the run goes on for after the reach (the bare boot needs far more; this is a smoke run).
const BUDGET: usize = 10_000;

fn fail(e: impl std::fmt::Display) -> Failed {
    Failed::from(e.to_string())
}

/// Runs until a stop, an idle or the budget: bundles run.
fn run_to_stop(core: &mut Lead3<Recorder<BareBus>>, bus: &mut Recorder<BareBus>) -> usize {
    let mut n = 0;
    while n < BUDGET {
        match core.step(bus) {
            Step::Ran => n += 1,
            Step::Idle | Step::Stopped => break,
        }
    }
    n
}

fn lead3(build: &str, table: u32, c: &mut Checks) -> Result<(), Failed> {
    let path = die(build).ok_or_else(|| fail("the die vanished"))?;
    let nor = std::fs::read(&path).map_err(fail)?;
    let mut bus = Recorder::new(ngfxe_c55x_kit::dct4::die(&nor));
    let mut core: Lead3<Recorder<BareBus>> = Lead3::new(Config::lead3());
    // the fixed point: the frame's reach
    while core.instret() < REACH {
        let s = core.step(&mut bus);
        if s != Step::Ran {
            return Err(fail(format!(
                "{s:?} after {} instructions, short of the frame's reach: {:?}",
                core.instret(),
                core.stopped().map(ToString::to_string)
            )));
        }
    }
    let r = core.regs();
    c.eq(
        "the stack configuration the reset vector selects (L3-STACK)",
        r.stack,
        StackMode::DualSlow,
    )?;
    c.ok(
        "INTM (ST1_55 bit 10) set by the handler",
        core.intm() && r.st[1] & (1 << 10) != 0,
    )?;
    c.eq("ST3_55 bits 7 and 8 set by the handler", r.st[3] & 0x0180, 0x0180)?;
    c.eq("ST3_55 bits 0-1 clear: both handshake polls passed", r.st[3] & 3, 0)?;
    c.ok("both stack pointers written", r.sp_init && r.ssp_init)?;
    let ports = bus.inner.ports();
    c.eq(
        "the ports accessed",
        ports.keys().copied().collect::<Vec<_>>(),
        vec![0x0000, 0x5803],
    )?;
    c.eq("port 0x0000 written once", ports[&0x0000].writes, 1)?;
    c.ok("port 0x5803 written", ports[&0x5803].writes >= 1)?;
    c.eq("no port read", ports.values().map(|p| p.reads).sum::<u64>(), 0)?;
    c.ok("at least two data reads", bus.reads.len() >= 2)?;
    c.eq(
        "the first data reads: the zero-fill start table's first record, through MDP05 (page 40h)",
        (bus.reads[0], bus.reads[1]),
        (table, table + 1),
    )?;
    c.eq("no tripwire", core.tripwires().hits.iter().sum::<u64>(), 0)?;
    // run on, to the first stop
    let bundles = run_to_stop(&mut core, &mut bus);
    let report = core.stopped().copied();
    say(&format!(
        "{build}: {} instructions, {} cycles ({bundles} bundles past the reach); {}",
        core.instret(),
        core.cycles(),
        report.map_or_else(|| "no stop: idle or the budget".to_owned(), |r| r.to_string())
    ));
    if let Some(rep) = report {
        c.ok(
            "a stop of the unknown-access policy, not the frame's own trouble",
            !matches!(
                rep.stop,
                Stop::Unmapped { .. } | Stop::StackConfig | Stop::Pair(_) | Stop::Invalid(_)
            ),
        )?;
    }
    Ok(())
}

fn rev2(build: &str, c: &mut Checks) -> Result<(), Failed> {
    let path = die(build).ok_or_else(|| fail("the die vanished"))?;
    let nor = std::fs::read(&path).map_err(fail)?;
    let mut bus = Recorder::new(ngfxe_c55x_kit::dct4::die(&nor));
    let mut core: Lead3<Recorder<BareBus>> = Lead3::new(Config::rev2());
    run_to_stop(&mut core, &mut bus);
    let rep = core.stopped().copied().ok_or_else(|| fail("no stop"))?;
    say(&format!("{build} under revision 2: {rep}"));
    c.ok(
        "a Lead3 delta row stops the revision-2 machine",
        matches!(rep.stop, Stop::NotInModel(_)),
    )?;
    let text = rep.to_string();
    c.ok("the first MDP-form move", text.contains("MDP05"))?;
    c.ok(
        "revision 2's M40 (ST1_55 bit 10) set where the Lead3 sets INTM",
        core.mode(Mode::M40),
    )?;
    Ok(())
}

fn main() {
    let mut trials = Vec::new();
    for (build, table) in BUILDS {
        let name = format!("smoke {build}: the reset handler, then on to a stop, an idle or the budget");
        trials.push(trial::on_die(&name, build, false, move |c| lead3(build, table, c)));
    }
    let name = "smoke rh20-0408: the manuals' machine stops at the first MDP-form move".to_owned();
    trials.push(trial::on_die(&name, "rh20-0408", false, move |c| rev2("rh20-0408", c)));
    trial::run(trials);
}
