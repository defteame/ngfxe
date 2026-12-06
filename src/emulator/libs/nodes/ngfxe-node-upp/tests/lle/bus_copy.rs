// SPDX-License-Identifier: MPL-2.0

//! The node's own DSP bus against `ngfxe_subsys_lead3::bus`, which it copies by hand (`one_fabric`'s bus docs say
//! why).

use ngfxe_cpu_c55x::{BusFault, C55xBus};
use ngfxe_emu_bus::{SpaceCounters, UnmappedSite};
use ngfxe_emu_core::{DiagEvent, Origin, StepCrossing};
use ngfxe_node_upp::fabric::Fab;
use ngfxe_subsys_lead3::bus::{self, Lead3Side};
use ngfxe_subsys_lead3::instance::Foreign;

use super::*;

/// The DSP's pc for the accesses.
const AT: Origin = Origin {
    pc: 0x0084_B7C0,
    lr: 0,
    mode: 0,
};

/// `DSP_DMIfCtrlR2`'s start value: banks 2-7 the DSP's, bank 8 the MCU's.
const OWNERS: u32 = 0x50FC;

/// A step observer that keeps nothing; while one is set, the instance records each access the bus completes.
struct Records;

impl lle::DspObserver<Fab> for Records {
    fn step(&mut self, _: &ngfxe_cpu_c55x::Lead3<Fab>, _: &Fab, _: &[DspAccess], _: lle::DspStep) {}
}

/// One access or question of the DSP's bus.
#[derive(Clone, Copy, Debug)]
enum Op {
    /// A data word read.
    Read(u32),
    /// A data word written.
    Write(u32, u16),
    /// Program bytes from an address.
    Fetch(u32, usize),
    /// A cache fill's wait, with what the fill reports.
    FillWait(u32, u32),
    /// An uncached fetch's reports.
    Fetched(u32, u32),
    /// The wait for fetching bytes.
    FetchWait(u32, u32),
    /// Whether the cache serves a program byte.
    Cacheable(u32),
}

/// What an [`Op`] answered.
#[derive(Clone, PartialEq, Eq, Debug)]
enum Answer {
    Read(Result<u16, BusFault>),
    Write(Result<(), BusFault>),
    Bytes(Vec<u8>),
    Ticks(u64),
    Done,
    Yes(bool),
}

/// `op` through the node's own bus; a read also checks `Fab::dsp_read_refused` against its answer.
fn own(n: &mut UppNode, op: Op) -> Answer {
    let f = n.fab_mut();
    match op {
        Op::Read(w) => {
            let refused = f.dsp_read_refused(w);
            let r = C55xBus::read(f, w, AT);
            assert_eq!(refused, r.is_err(), "dsp_read_refused({w:#X}) against read's {r:?}");
            Answer::Read(r)
        }
        Op::Write(w, v) => Answer::Write(C55xBus::write(f, w, v, AT)),
        Op::Fetch(a, len) => {
            let mut b = vec![0; len];
            let k = C55xBus::fetch(f, a, &mut b);
            b.truncate(k);
            Answer::Bytes(b)
        }
        Op::FillWait(a, len) => Answer::Ticks(C55xBus::fill_wait(f, a, len)),
        Op::Fetched(a, len) => {
            C55xBus::fetched(f, a, len);
            Answer::Done
        }
        Op::FetchWait(a, len) => Answer::Ticks(C55xBus::fetch_wait(f, a, len)),
        Op::Cacheable(a) => Answer::Yes(C55xBus::cacheable(f, a)),
    }
}

/// `op` through `ngfxe_subsys_lead3::bus`.
fn generic(n: &mut UppNode, op: Op) -> Answer {
    let f = n.fab_mut();
    match op {
        Op::Read(w) => Answer::Read(bus::read(f, w, AT)),
        Op::Write(w, v) => Answer::Write(bus::write(f, w, v, AT)),
        Op::Fetch(a, len) => {
            let mut b = vec![0; len];
            let k = bus::fetch(f, a, &mut b);
            b.truncate(k);
            Answer::Bytes(b)
        }
        Op::FillWait(a, len) => Answer::Ticks(bus::fill_wait(f, a, len)),
        Op::Fetched(a, len) => {
            bus::fetched(f, a, len);
            Answer::Done
        }
        Op::FetchWait(a, len) => Answer::Ticks(bus::fetch_wait(f, a, len)),
        Op::Cacheable(a) => Answer::Yes(bus::cacheable(f, a)),
    }
}

/// What the accesses so far left on a node.
#[derive(PartialEq, Eq, Debug)]
struct Marks {
    events: u64,
    stalled: u64,
    flash_read_busy: u64,
    flash_fetch_busy: u64,
    counters: SpaceCounters,
    unmapped: (Vec<UnmappedSite>, u32),
    foreign: [Foreign; 16],
    announced: u32,
    code_owed: (bool, bool),
    recorded: Vec<DspAccess>,
    touched: bool,
    diags: Vec<DiagEvent>,
    trace: Vec<u8>,
    /// `take_wait`, `may_stall` and `yield_after_step`, asked of the bus that made the accesses.
    asked: (u64, bool, bool),
}

fn marks(n: &mut UppNode, own: bool) -> Marks {
    let f = n.fab_mut();
    let asked = if own {
        (
            C55xBus::take_wait(f),
            C55xBus::may_stall(f),
            StepCrossing::yield_after_step(f),
        )
    } else {
        (bus::take_wait(f), bus::may_stall(f), bus::yield_after_step(f))
    };
    let mut diags = Vec::new();
    n.take_diags(&mut diags);
    let mut trace = Vec::new();
    n.drain_trace(|b| trace.extend_from_slice(b));
    let d = n.fab().dsp_fabric().unwrap();
    let (sites, dropped) = d.mem().unmapped_sites();
    Marks {
        events: d.events,
        stalled: d.n_stalled,
        flash_read_busy: d.n_flash_read_busy,
        flash_fetch_busy: d.n_flash_fetch_busy,
        counters: *d.mem().counters(),
        unmapped: (sites.to_vec(), dropped),
        foreign: d.foreign,
        announced: d.announced,
        code_owed: (d.code_owed(), d.arm_code.owed()),
        recorded: d.steps.clone().unwrap_or_default(),
        touched: n.fab().ctx().fx.touched(),
        diags,
        trace,
        asked,
    }
}

/// Runs `ops` on twin nodes set up by `setup`, through the node's own bus on one and the subsystem's on the other: the
/// answers and marks must match after each op, the sections after all. Returns the answers and the last marks.
fn twins(case: &str, setup: impl Fn(&mut UppNode), ops: &[Op]) -> (Vec<Answer>, Marks) {
    let bf = facts(BOARD);
    let mut pair = [node(&bf, &lle_options(), false), node(&bf, &lle_options(), false)];
    for n in &mut pair {
        n.fab_mut().write(By::Cpu(MCU_PC), 2, DSPMIF + 4, OWNERS);
        setup(n);
        n.open_trace(&Header::v2(1, 2));
        assert!(n.observe_dsp(Some(Box::new(Records))).is_none());
        let _ = marks(n, true);
    }
    let [a, b] = &mut pair;
    let mut answers = Vec::new();
    let mut last = None;
    for op in ops {
        let answer = own(a, *op);
        assert_eq!(answer, generic(b, *op), "{case}: {op:?}");
        answers.push(answer);
        let m = marks(a, true);
        assert_eq!(m, marks(b, false), "{case}: after {op:?}");
        last = Some(m);
    }
    assert_eq!(sections_of(a), sections_of(b), "{case}");
    (answers, last.expect("an access"))
}

/// The node's DSP bus matches `ngfxe_subsys_lead3::bus`, and `Fab::dsp_read_refused` matches `read`'s refusals and
/// stalls, on every role of the memory view: the same answers, counts, records, lines, trace and sections. Every
/// region is backed by a store at least its size (checked here), so no board reaches `read`'s and `write`'s `Unmapped`
/// paths for a missing or short store.
#[test]
fn the_node_s_dsp_bus_is_the_lead3_subsystem_s() {
    let bf = facts(BOARD);
    let m = bf.dsp.clone().expect("the DSP's windows");
    let n = node(&bf, &lle_options(), false);
    let d = n.fab().dsp_fabric().unwrap();
    for r in d.mem().regions() {
        let b = r.backing.expect("every region of the DSP's memory view is backed");
        let store = n.fab().stores().bytes(b.store).len();
        assert!(store >= (b.offset + r.size) as usize, "{}: its store holds it", r.name);
    }
    let unmapped = (0..0x0100_0000u32)
        .step_by(0x100)
        .find(|b| d.mem().region_at(*b).is_none())
        .expect("a program byte no region decodes");
    let api = m.api_ram.iter().find_map(|w| w.dsp).expect("the API RAM's DSP window");
    let flash = m.flash.dsp.expect("the flash window");
    let mut held = [None; 2];
    let mut owners = node(&bf, &lle_options(), false);
    owners.fab_mut().write(By::Cpu(MCU_PC), 2, DSPMIF + 4, OWNERS);
    for k in &m.banks {
        held[usize::from(Lead3Side::dsp_owns(owners.fab().devs(), k.number))].get_or_insert(k.dsp);
    }
    let [Some(mcu_bank), Some(dsp_bank)] = held else {
        panic!("a bank the MCU holds and a bank the DSP holds");
    };
    // at program byte `b` and at its region's last word; one fetch runs past the region's end
    let each = |b: u32| {
        let end = d
            .mem()
            .region_at(b)
            .and_then(|i| d.mem().region(i))
            .map_or(b + 0x100, |r| r.base + r.size)
            - 2;
        [
            Op::Read(b / 2),
            Op::Write(b / 2, 0xA55A),
            Op::Read(b / 2),
            Op::Write(b / 2 + 1, 0x1234),
            Op::Fetch(b, 8),
            Op::Fetch(end, 8),
            Op::FillWait(b, 16),
            Op::Fetched(b, 4),
            Op::FetchWait(b, 6),
            Op::Cacheable(b),
            Op::Read(end / 2),
            Op::Write(end / 2, 0x5AA5),
        ]
    };
    // each case reaches its path: its first read's and write's answers, and their counts
    let none = |_: &mut UppNode| {};
    let fault = |f| (Answer::Read(Err(f)), Answer::Write(Err(f)));
    let first = |(a, _): &(Vec<Answer>, Marks)| (a[0].clone(), a[1].clone());
    let plain = |r: &(Vec<Answer>, Marks)| matches!(first(r), (Answer::Read(Ok(_)), Answer::Write(Ok(()))));
    let r = twins("nothing decodes", none, &each(unmapped));
    assert_eq!(first(&r), fault(BusFault::Unmapped));
    assert!(plain(&twins("the internal RAM", none, &each(0x100))));
    let r = twins("a bank the DSP holds", none, &each(dsp_bank));
    assert!(plain(&r) && r.1.events > 0, "a shared write is an event");
    let r = twins("a bank the MCU holds", none, &each(mcu_bank));
    assert!(plain(&r) && r.1.foreign.iter().any(|f| f.reads > 0 && f.writes > 0) && r.1.announced > 0);
    assert!(plain(&twins("the API RAM", none, &each(api))));
    let held = |n: &mut UppNode| n.set_rings_gate(RingsGate::Access);
    let r = twins("the API RAM, the rings' gate holding", held, &each(api));
    assert!(first(&r) == fault(BusFault::Stall) && r.1.stalled > 0);
    let r = twins("the flash, its array", none, &each(flash));
    assert!(matches!(
        first(&r),
        (Answer::Read(Ok(_)), Answer::Write(Err(BusFault::Refused)))
    ));
    let r = twins("the flash, the die out of its array", die_out_of_array, &each(flash));
    assert!(first(&r) == fault(BusFault::Refused) && r.1.flash_read_busy > 0);
}
