// SPDX-License-Identifier: MPL-2.0

//! The 6230's idle gate on 05.50's firmware (`NGFXE_FIRMWARES`) laid raw: the MCU's clock stopped at the idle routine's
//! store to BRAIN's `CCR.CLEAR` bit 23 until an interrupt, and the machine's sleep skip over the steps it sleeps through
//! (`ngfxe-node-tiku`'s `idle`), with no cell on the air; and the CTSI's due at its acting ticks only, its sleep clock's
//! edges between taken before each save (`ngfxe_node_tiku::levers::CTSI_EDGES`). Needs `--features tiku`. No firmware
//! byte is kept.

use ngfxe_desc::ResolvedNode;
use ngfxe_emu_core::build::{Accel, LaidMedia, LaidMedium, NodeBuildOptions};
use ngfxe_emu_core::surface::PhoneIo as _;
use ngfxe_emu_core::{GateReasons, Node as _};
use ngfxe_emu_machine::{Fire, Flow, Machine, MachineConfig, RunStop, Runner};
use ngfxe_emu_session::open::tiku::{self, DieBoard, ImageFlag, Nor};
use ngfxe_emu_state::d4sn::SnapId;
use ngfxe_node_tiku::levers::CTSI_EDGES;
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

/// Before the idle task's first sleep (about step 230.3 M of 05.50's boot) nothing is skipped \[C:run\].
const BEFORE_FIRST_SLEEP: u64 = 228_000_000;
/// At idle the MCU sleeps between interrupts. On this lay (the image alone: no language pack, no content) the A-DSP
/// keeps awake for stretches of seconds, never at `IDLE`, its mail unchanged, as it does on the machine before the
/// ARM9TDMI's cycles, the MCU asleep at the idle store meanwhile; between them both DSPs rest and the sleep skip jumps
/// nearly every step. A cycle of the two is about 363 M steps, 100 M of them skipped in one stretch of about 104 M
/// \[C:run\]. When the first rest falls moves with everything the start does, so a whole cycle is looked at.
const ASLEEP_FROM: u64 = 730_000_000;
/// A little more than a cycle, in [`PIECE`]s.
const PIECES: usize = 37;
const PIECE: u64 = 10_000_000;
/// The pieces of the stretch inside a rest that is looked at: 60 M steps.
const RESTING: usize = 6;
/// The least steps skipped in a cycle; 100.4 M and 106.0 M measured, by where the rest falls \[C:run\].
const CYCLE_SKIPS: u64 = 95_000_000;

/// The MCU sleeps once its idle task may: no step is skipped before the first sleep; at idle, while both DSPs rest, the
/// sleep skip jumps most steps and the MCU's clock is stopped between its interrupts.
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
    let mut pieces = [0; PIECES];
    let mut before = skipped;
    for (k, piece) in (1..).zip(&mut pieces) {
        run(&mut m, ASLEEP_FROM + k * PIECE)?;
        *piece = m.stats().sleep_skipped - before;
        before += *piece;
    }
    let cycle: u64 = pieces.iter().sum();
    let (at, rest) = (0..)
        .zip(pieces.windows(RESTING).map(|w| w.iter().sum::<u64>()))
        .max_by_key(|&(_, n)| n)
        .ok_or_else(|| fail("no stretch to look at"))?;
    say(&format!(
        "steps {ASLEEP_FROM} to {}: {cycle} step(s) skipped, {rest} of them in the {} from {}",
        m.steps(),
        RESTING as u64 * PIECE,
        ASLEEP_FROM + at * PIECE
    ));
    c.ok(
        "at idle, both DSPs resting, the sleep skip jumps more than half the steps",
        rest > RESTING as u64 * PIECE / 2,
    )?;
    c.ok(
        "a cycle of rest and work skips as many steps as ever",
        cycle > CYCLE_SKIPS,
    )?;
    Ok(())
}

/// Where the round trip looks for a stopped MCU: inside the boot's first sleeping stretch (about steps 230.3 M to 262 M)
/// \[C:run\].
const SAVE_FROM: u64 = 235_000_000;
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

/// The points the edges' trial saves at, inside the idle stretch past the sleep veto: an odd count of steps apart, so
/// most fall inside a sleep skip, between the sleep clock's edges.
const EDGES_EVERY: u64 = 1_000_003;
/// How many.
const EDGES_POINTS: u64 = 8;
/// The steps a search for the MCU timer's match goes forward at a time.
const MATCH_STRIDE: u64 = 997;
/// How far it looks.
const MATCH_WITHIN: u64 = 52_000_000;

/// The sleep clock's input edges by the machine's step that the CTSI has not taken yet: its next edge at or before now.
fn edges_outstanding(m: &M) -> bool {
    let f = m.nodes()[0].fab();
    f.d.ctsi.ctsi.next_edge <= f.cx.now
}

/// The MCU timer's matches so far.
fn matches(m: &M) -> u64 {
    m.nodes()[0].fab().d.ctsi.ctsi.n_match
}

/// Two machines from power-on: the CTSI due at its acting ticks only (as built), and at every edge of its sleep clock.
fn both(fw: &Corpus) -> Result<(M, M), Failed> {
    let on = machine(fw)?;
    let mut off = machine(fw)?;
    if !off.node_mut(0).set_speed(CTSI_EDGES, false) {
        return Err(fail(format!("the node has no switch {CTSI_EDGES}")));
    }
    Ok((on, off))
}

/// Runs both machines to `at` and compares their saves there: `true` when the first had edges outstanding.
fn same_at(on: &mut M, off: &mut M, at: u64, c: &mut Checks, id: &SnapId) -> Result<(bool, Vec<u8>), Failed> {
    run(on, at)?;
    run(off, at)?;
    let outstanding = edges_outstanding(on);
    let a = on.snapshot(*id).map_err(|e| fail(e.why))?;
    let b = off.snapshot(*id).map_err(|e| fail(e.why))?;
    c.ok(
        &format!(
            "step {at}{}: the save with the CTSI's edges skipped is the one with every edge ticked: {}",
            if outstanding { ", edges outstanding" } else { "" },
            sections_differing(&b, &a)
        ),
        a == b,
    )?;
    Ok((outstanding, a))
}

/// The step by which the MCU timer has matched since step `from`, found on a machine restored from `here` and run
/// forward [`MATCH_STRIDE`] steps at a time: the end of the stride the match falls in. Each machine in a function of
/// its own, so no one frame holds more than two.
fn match_after(fw: &Corpus, here: &[u8], from: u64, id: &SnapId, c: &mut Checks) -> Result<u64, Failed> {
    let mut s = machine(fw)?;
    s.restore(here, id, "the search's start").map_err(fail)?;
    let n = matches(&s);
    let mut t = from;
    while matches(&s) == n && t < from + MATCH_WITHIN {
        t += MATCH_STRIDE;
        run(&mut s, t)?;
    }
    c.ok(
        &format!("the MCU timer matches within {MATCH_WITHIN} steps of step {from}"),
        matches(&s) != n,
    )?;
    Ok(t)
}

/// A machine restored from `saved`, the save at step `at`, run to step `end`: its save there.
fn restored_to(fw: &Corpus, saved: &[u8], at: u64, end: u64, id: SnapId) -> Result<Vec<u8>, Failed> {
    let mut b = machine(fw)?;
    b.restore(saved, &id, &format!("the save at step {at}")).map_err(fail)?;
    run(&mut b, end)?;
    b.snapshot(id).map_err(|e| fail(e.why))
}

/// The CTSI's due at its acting ticks only: at points inside the idle stretch's sleep skips, where its sleep clock's
/// edges since its last tick are outstanding, the machine saves the bytes of the one that ticks every edge (the switch
/// off); just before and just after the MCU timer's match as well; and a machine restored from a save with edges
/// outstanding runs on as both do.
fn ctsi_edges_saved_as_ticked(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let id = SnapId::default();
    let (mut on, mut off) = both(fw)?;
    let mut outstanding = 0;
    let mut kept = None;
    for k in 1..=EDGES_POINTS {
        let at = ASLEEP_FROM + k * EDGES_EVERY;
        let (o, saved) = same_at(&mut on, &mut off, at, c, &id)?;
        if o {
            outstanding += 1;
            kept.get_or_insert((at, saved));
        }
    }
    say(&format!(
        "{outstanding} of {EDGES_POINTS} points with the sleep clock's edges outstanding"
    ));
    c.ok(
        "most points fall with edges outstanding",
        outstanding * 2 >= EDGES_POINTS,
    )?;
    // the MCU timer's match: found on a machine restored from here, then both saved one stride before and after it
    let from = on.steps();
    let here = on.snapshot(id).map_err(|e| fail(e.why))?;
    let t = match_after(fw, &here, from, &id, c)?;
    say(&format!(
        "the MCU timer's match between steps {} and {t}",
        t - MATCH_STRIDE
    ));
    let (before, _) = same_at(&mut on, &mut off, t - MATCH_STRIDE, c, &id)?;
    let _ = same_at(&mut on, &mut off, t, c, &id)?;
    say(&format!("before the match: edges outstanding {before}"));
    // a machine restored from a save with edges outstanding runs on as both
    let (at, saved) = kept.ok_or_else(|| fail("no point with edges outstanding"))?;
    let end = on.steps() + RUN_ON;
    let got = restored_to(fw, &saved, at, end, id)?;
    let (_, want) = same_at(&mut on, &mut off, end, c, &id)?;
    c.ok(
        &format!(
            "restored from step {at}, the machine ends at step {end} as both: {}",
            sections_differing(&want, &got)
        ),
        got == want,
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
        trial::root_trial(
            "tiku: the CTSI's due at its acting ticks only -- saves inside sleep skips, around the timer's match and a \
             restore are as with every edge ticked",
            Root::Firmwares,
            &[ZIP],
            ctsi_edges_saved_as_ticked,
        ),
    ]);
}
