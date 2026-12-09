// SPDX-License-Identifier: MPL-2.0

//! The 6230's idle gate on 05.50's firmware (`NGFXE_FIRMWARES`) laid raw: the MCU's clock stopped at the idle routine's
//! store to BRAIN's `CCR.CLEAR` bit 23 until an interrupt, and the machine's sleep skip over the steps it sleeps through
//! (`ngfxe-node-tiku`'s `idle`), with no cell on the air. Needs `--features tiku`. No firmware byte is kept.

use ngfxe_desc::ResolvedNode;
use ngfxe_emu_core::build::{Accel, LaidMedia, LaidMedium, NodeBuildOptions};
use ngfxe_emu_core::{GateReasons, Node as _};
use ngfxe_emu_machine::{Fire, Flow, Machine, MachineConfig, RunStop, Runner};
use ngfxe_emu_session::open::tiku::{self, DieBoard, ImageFlag, Nor};
use ngfxe_emu_state::d4sn::SnapId;
use ngfxe_node_tiku::{TIME_BASE, TikuBuilder, TikuNode, TikuOptions};
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_testkit::{Corpus, Root};
use ngfxe_tests::fail;
use ngfxe_tests::session::sections_differing;
use ngfxe_tests::tiku::{NOR, V05_50, ZIP, decrypted};

type M = Machine<TikuNode>;

struct Quiet;

impl Runner<TikuNode> for Quiet {
    fn fire(&mut self, _: &mut [TikuNode], _: &mut Fire<'_>) -> Flow {
        Flow::Go
    }
}

/// No cell on the air (`--net off`): the network as `ngfxe run` builds it, the radio hearing the noise floor.
fn net_off(k: &TikuOptions) -> Result<Box<dyn ngfxe_bts::Network>, Failed> {
    let w = ngfxe_assembly::WorldOptions {
        cell: None,
        ..ngfxe_assembly::WorldOptions::default()
    };
    let net = ngfxe_assembly::world::tiku_network(&w, k, TIME_BASE.step_hz()).map_err(fail)?;
    Ok(net)
}

/// 05.50 laid raw on its board, both DSPs on their own code, the power key held from power-on, no cell on the air.
fn machine(fw: &Corpus) -> Result<M, Failed> {
    let (plain, base) = decrypted(fw, &V05_50)?;
    if base != 0 {
        return Err(fail("05.50 does not lie at the flash's base"));
    }
    let (_, build) = ngfxe_catalogue::CATALOGUE
        .build("rh12-v0550")
        .ok_or_else(|| fail("05.50 is not registered"))?;
    let board = build.pins.ok_or_else(|| fail("05.50 has no pins"))?.board;
    let r = ResolvedNode::of(board, board.step_node.id).ok_or_else(|| fail("the board's node"))?;
    let die = DieBoard {
        id: board.id,
        nor: Nor { base: 0, size: NOR.1 },
    };
    let raw = tiku::raw("mcu.bin", &plain, ImageFlag::Firmware, &die).map_err(fail)?;
    let mut media = LaidMedia::default();
    media.media.push(LaidMedium {
        slot: ngfxe_node_tiku::NOR_SLOT,
        bytes: raw.die.into_boxed_slice(),
    });
    let mut k = TikuOptions::default();
    k.run.quiet = true;
    let net = net_off(&k)?;
    let n = TikuBuilder::build(
        &r,
        &NodeBuildOptions {
            power_key_held: true,
            trace: None,
        },
        &k,
        net,
        media,
        &Accel::default(),
    )
    .map_err(fail)?;
    if n.dsp_agents().is_none() {
        return Err(fail("the node holds no DSP agents: a build without LLE mode"));
    }
    Machine::stepped(n, MachineConfig::stepped(TIME_BASE)).map_err(|e| fail(format!("{e:?}")))
}

fn run(m: &mut M, to: u64) -> Result<(), Failed> {
    match m.run(&mut Quiet, to) {
        RunStop::Reached => Ok(()),
        other => Err(fail(format!("the run stopped at step {}: {other:?}", m.steps()))),
    }
}

/// Whether the MCU's clock is stopped: agent 0's gate held for clock control.
fn mcu_stopped(m: &M) -> bool {
    m.nodes()[0].agents()[0].gate().holds(GateReasons::CLOCK_CONTROL)
}

/// Before the idle task's first sleep (about step 163.8 M of 05.50's boot) nothing is skipped \[C:run\].
const BEFORE_FIRST_SLEEP: u64 = 160_000_000;
/// The idle screen's sleep veto ends at about step 389.6 M \[C:run\]; from here the MCU sleeps between interrupts.
const ASLEEP_FROM: u64 = 390_000_000;
/// How far the idle stretch is looked at.
const ASLEEP_FOR: u64 = 60_000_000;

/// The MCU sleeps once its idle task may: no step is skipped before the first sleep; at idle, past the sleep veto,
/// the sleep skip jumps most steps and the MCU's clock is stopped between its interrupts.
fn sleeps_at_idle(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let mut m = machine(fw)?;
    run(&mut m, BEFORE_FIRST_SLEEP)?;
    c.eq(
        "the steps skipped before the idle task's first sleep",
        m.stats().sleep_skipped,
        0,
    )?;
    run(&mut m, ASLEEP_FROM)?;
    let (skips, skipped) = (m.stats().sleep_skips, m.stats().sleep_skipped);
    say(&format!(
        "by step {ASLEEP_FROM}: {skips} sleep skip(s), {skipped} step(s) skipped"
    ));
    c.ok("the boot sleeps after its first sleep", skipped > 0)?;
    run(&mut m, ASLEEP_FROM + ASLEEP_FOR)?;
    let idle = m.stats().sleep_skipped - skipped;
    say(&format!(
        "steps {ASLEEP_FROM} to {}: {idle} step(s) skipped",
        ASLEEP_FROM + ASLEEP_FOR
    ));
    c.ok(
        "at idle, past the sleep veto, the sleep skip jumps more than half the steps",
        idle > ASLEEP_FOR / 2,
    )?;
    Ok(())
}

/// Where the round trip looks for a stopped MCU: inside the boot's first sleeping stretch \[C:run\].
const SAVE_FROM: u64 = 200_000_000;
/// How far both machines run on from the save.
const RUN_ON: u64 = 4_000_000;

/// A snapshot taken while the MCU's clock is stopped loads into a new machine that runs on as the one that saved it:
/// the core's wait is in its section, agent 0's gate follows it, and the loaded machine saves the bytes it loaded.
fn round_trip_asleep(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let id = SnapId::default();
    let mut a = machine(fw)?;
    run(&mut a, SAVE_FROM)?;
    let mut tries = 0;
    while !mcu_stopped(&a) {
        tries += 1;
        if tries > 10_000 {
            return Err(fail(format!(
                "the MCU's clock not stopped at any step from {SAVE_FROM} to {}",
                a.steps()
            )));
        }
        let to = a.steps() + 97;
        run(&mut a, to)?;
    }
    let at = a.steps();
    say(&format!("the MCU's clock stopped at step {at}"));
    let saved = a.snapshot(id).map_err(|e| fail(e.why))?;
    run(&mut a, at + RUN_ON)?;
    let end = a.snapshot(id).map_err(|e| fail(e.why))?;
    let mut b = machine(fw)?;
    b.restore(&saved, &id, "the snapshot with the MCU asleep")
        .map_err(fail)?;
    c.ok("the loaded machine's MCU is asleep", mcu_stopped(&b))?;
    c.ok(
        "the loaded machine saves the bytes it loaded",
        b.snapshot(id).map_err(|e| fail(e.why))? == saved,
    )?;
    run(&mut b, at + RUN_ON)?;
    let again = b.snapshot(id).map_err(|e| fail(e.why))?;
    c.ok(
        &format!(
            "the loaded machine ends as the unbroken one: {}",
            sections_differing(&end, &again)
        ),
        again == end,
    )?;
    Ok(())
}

fn main() {
    trial::run(vec![
        trial::root_trial(
            "tiku: 05.50's MCU sleeps once its idle task may, and the sleep skip jumps the steps it sleeps through",
            Root::Firmwares,
            &[ZIP],
            sleeps_at_idle,
        ),
        trial::root_trial(
            "tiku: a snapshot taken while the MCU's clock is stopped loads into a machine that runs on as the one that \
             saved it",
            Root::Firmwares,
            &[ZIP],
            round_trip_asleep,
        ),
    ]);
}
