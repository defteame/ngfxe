// SPDX-License-Identifier: MPL-2.0

//! The DSP translator against the interpreter on synthetic programs (no firmware; fast tier). Random short programs
//! from `ngfxe-c55x-ref` (block repeats, local loops, single repeats, parallel and soft-dual pairs, calls, conditional
//! execution, critical sections, an interrupt service routine) run on random edge-biased states on two Lead3 cores:
//! one interprets every step, the other runs `ngfxe-xlat-c55x`'s blocks wherever its dispatcher can enter one. After
//! every block and step, the register file, counters, tripwires, memory writes, the bus's data read and write counts
//! (state to the machine's memory view) and the stops must match; the interrupt inputs change under both alike.
//!
//! The states come from `ngfxe_c55x_ref::diff::synth` on the Lead3's page model; half the cases move their data
//! pointers to page 0, the fast path, so blocks touch memory. Cases are seeded: the same programs on every host. The
//! tests live in `xlat_synth/` by subject (`exact::<name>`).

#![allow(clippy::print_stdout)]

#[path = "xlat_synth/away.rs"]
mod away;

use case::{check, one_case, one_case_over, run, run_away, run_away_wire, run_cache, run_io, run_with};
use programs::{call_main, filter_main, flag_main, loop_main, page_main, pair_main, port_main, rings, xreg_main};
#[path = "xlat_synth/bus.rs"]
mod bus;
#[path = "xlat_synth/cache.rs"]
mod cache;
#[path = "xlat_synth/case.rs"]
mod case;
#[path = "xlat_synth/circ.rs"]
mod circ;
#[path = "xlat_synth/copr.rs"]
mod copr;
#[path = "xlat_synth/exact.rs"]
mod exact;
#[path = "xlat_synth/far.rs"]
mod far;
#[path = "xlat_synth/later.rs"]
mod later;
#[path = "xlat_synth/links.rs"]
mod links;
#[path = "xlat_synth/loopend.rs"]
mod loopend;
#[path = "xlat_synth/mmr.rs"]
mod mmr;
#[path = "xlat_synth/offers.rs"]
mod offers;
#[path = "xlat_synth/programs.rs"]
mod programs;
#[path = "xlat_synth/rev2.rs"]
mod rev2;
#[path = "xlat_synth/rptcc.rs"]
mod rptcc;
#[path = "xlat_synth/softad.rs"]
mod softad;
#[path = "xlat_synth/sums.rs"]
mod sums;
#[path = "xlat_synth/wide.rs"]
mod wide;

use ngfxe_c55x_ref::decode::Decoder;
use ngfxe_c55x_ref::diff::rng::{Rng, case_seed};
use ngfxe_c55x_ref::diff::synth::{self, Shape};
use ngfxe_c55x_ref::model::Config as RefConfig;
use ngfxe_c55x_ref::model::status::Flag;
use ngfxe_c55x_ref::shared::{Memory, PageModel as RefModel};
use ngfxe_cpu_c55x::xlat::Blocks;
use ngfxe_cpu_c55x::{BusFault, C55xBus, Lead3, Step};
use ngfxe_emu_core::{IrqInputs, Origin, Processor};
use ngfxe_xlat::exec::{Access, Executor, Safe};
use ngfxe_xlat_c55x::C55x;
use ngfxe_xlat_c55x::Ports;
use ngfxe_xlat_c55x::dispatch::{DispatchOptions, Dispatcher, Ram};
use ngfxe_xlat_c55x::frame::{Geometry, RAM_BYTES, Ram64K, Ram80K};
use ngfxe_xlat_c55x::front::{FrontOptions, IoMode, Unit};
use ngfxe_xlat_c55x::wire::Maker;
use ngfxe_xlat_testkit::sched::{Schedule, Scheduled};

/// The core's facts (`ngfxe_cpu_c55x::facts`) in this test binary: the reference's. `xlat_synth_facts.rs` includes this
/// file and has another constant of the same name at its root.
#[allow(
    dead_code,
    reason = "the root's constant is read, which in another binary is not this one"
)]
pub(crate) const FACTS: ngfxe_cpu_c55x::CoreFacts = ngfxe_cpu_c55x::CoreFacts::REFERENCE;

/// The facts the cases' core has: the constant at the root of the test binary, never this module's own.
#[allow(
    unused_qualifications,
    reason = "needless where this file is the root; without it another binary would test the reference's facts"
)]
pub(crate) const fn core_facts() -> ngfxe_cpu_c55x::CoreFacts {
    crate::FACTS
}

/// The core's bus over a reference memory: the internal RAM as bytes (a block's direct memory), every other word from
/// the memory, a log of the words written, and the data reads and writes (a block's as `Ram::counted` reports them).
#[derive(Clone)]
struct SynthBus {
    ram: Vec<u8>,
    /// The internal RAM's data words from word 0, held in `ram`; the memory holds the rest.
    words: u32,
    /// The bytes of `ram` lent to a block: the rest of the RAM is its ports', or out of its reach ([`Wide::whole`]).
    lent: usize,
    /// The whole store lent ([`Wide::whole`]).
    whole: bool,
    /// RAM words a block read through its ports, and those its ports refused it.
    far_ram: u64,
    far_refused: u64,
    /// The words a block read and wrote through the lent bytes.
    fast_reads: u64,
    fast_writes: u64,
    mem: MemPorts,
    log: Vec<u32>,
    reads: u64,
    writes: u64,
    /// The instruction cache's burst configuration, when code is fetched through it.
    cache: Option<u8>,
    /// The master ticks each program word waits, the cache off (the plain fetches' tests, `cache`); 0: none.
    word_wait: u32,
    /// The coprocessor beside the core (TI's hardware extensions, `copr()`), when it has one.
    copr: Option<copr::Coproc>,
    /// The bus errors the core went on from, since last taken.
    bus_errors: Vec<ngfxe_cpu_c55x::BusError>,
    /// Where the core was let go on at a later core's form (`C55xBus::reads_on`), in order; none: it stops there.
    went_on: Option<Vec<ngfxe_cpu_c55x::LaterForm>>,
}

/// The master ticks a cache fill of `bytes` at `addr` keeps the core waiting: varies with the address and is not
/// always whole cycles (18 ticks a cycle).
const fn fill_ticks(addr: u32, bytes: u32) -> u64 {
    (3 * bytes + (addr >> 4 & 7)) as u64
}

/// The reference memory (its I/O space is also a block's ports), the port accesses in order (write, port, value,
/// origin), the count a block made, their waits ([`port_wait`]) and the other pages' words a block read.
#[derive(Clone)]
struct MemPorts(Memory, Vec<(bool, u16, u16, u32)>, u64, u64, u64);

/// The master ticks an access to `port` keeps the core waiting: 7 where its low three bits are 0, so the waits'
/// accounting is compared too.
const fn port_wait(port: u16) -> u64 {
    if port & 7 == 0 { 7 } else { 0 }
}

/// A synthetic bus's ports for a block: the reference memory's I/O space and its other pages.
struct SynthPorts<'a> {
    mem: &'a mut MemPorts,
    cache: Option<u8>,
    /// The RAM past the lent bytes, from `lent` on; `None` where the whole store is lent ([`Wide::whole`]).
    far: Option<&'a [u8]>,
    lent: usize,
    /// The RAM's bytes.
    end: usize,
    /// RAM words read through `far`, and those refused.
    far_ram: u64,
    far_refused: u64,
    /// The bus's coprocessor, if it has one (`copr`'s cases).
    copr: &'a mut Option<copr::Coproc>,
}

/// What a run of the cases did.
#[derive(Default, Debug)]
struct Tally {
    cases: u64,
    steps: u64,
    translated_steps: u64,
    blocks: u64,
    /// Block entries at a resume point.
    resumed: u64,
    /// Blocks the blocks' code went on to (links and the run loop's lookups), and those the lookups found.
    hops: u64,
    lookups: u64,
    /// Side exits the dispatcher followed to the entry record's variant.
    side_follows: u64,
    /// Blocks dropped as useless (they left at their first bundle in most runs), and the moves of the generation of the
    /// links in the blocks' code (each drops every one).
    useless: u64,
    generations: u64,
    /// Port accesses compared, and those blocks made.
    ports: u64,
    ports_translated: u64,
    /// Blocks made off the machine's thread, and makings made again with more bundles.
    made_away: u64,
    rounds: u64,
    /// Makings through the wire, and those that differ from the closure's making.
    wire: u64,
    wire_differ: u64,
    /// A warm start's makings handed off ahead of their first meeting, and the last case's profile.
    warm_ahead: u64,
    warm_starts: u64,
    profile: Vec<u8>,
    /// The instruction cache's lines blocks missed and filled, and those the interpreter missed.
    fills: u64,
    misses: u64,
    /// Steps blocks ran from code past page 0, and RAM words past the lent bytes their ports read and refused.
    high_steps: u64,
    far_ram: u64,
    far_refused: u64,
    /// Words past page 0 blocks wrote through the lent bytes, and all words they read and wrote there.
    high_writes: u64,
    fast_reads: u64,
    fast_writes: u64,
    /// The rows the cases' blocks held.
    rows: std::collections::BTreeSet<u16>,
    mismatches: Vec<String>,
}

thread_local! {
    /// Whether cached code sits in memory that waits ([`SynthBus`]'s `fetch_wait`), for the cases on this thread.
    static WAITS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// What a case's main program is beyond the program differential's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Extra {
    None,
    Ports,
    Pages,
    /// Loops of many iterations over pointers near the MMRs, a slow range and the program.
    Loops,
    /// Flags written and read in runs, under every D-unit mode.
    Flags,
    /// A loop calling the subroutine from several sites, starting at a return site ([`call_main`]).
    Calls,
    /// Filters: repeated multiplications among loads and stores ([`filter_main`]).
    Filters,
    /// The filters over circular buffers of any size, the pointers anywhere, with the pointers' own moves
    /// ([`programs::rings`]).
    Rings,
    /// Revision 2's extended registers, moved, loaded and stored ([`xreg_main`]).
    Extended,
    /// Pairs whose second is a branch, an `XCC` for the bundle after them or a push or pop of both stacks, in and out of
    /// block repeats ([`pair_main`]).
    Pairs,
}

/// An internal RAM past page 0 ([`WIDE`]): its data words, and the bytes of it lent to a block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Wide {
    words: u32,
    lent: usize,
    /// The whole store lent, as the machine lends one: a word past the lent bytes is refused and its bundle left to
    /// the interpreter. Else a block's ports read it.
    whole: bool,
}

thread_local! {
    /// When set, the cases on this thread run over this [`Wide`] RAM, with data and code past page 0 (`wide`).
    static WIDE: core::cell::Cell<Option<Wide>> = const { core::cell::Cell::new(None) };
}

thread_local! {
    /// When set, every case links blocks, with links in the blocks' code (`case::chain_opts`).
    static CHAINS: core::cell::Cell<bool> = const { core::cell::Cell::new(false) };
}

thread_local! {
    /// The core model of the cases on this thread (`rev2`); the Lead3's unless a test says otherwise.
    static MODEL: core::cell::Cell<RefModel> = const { core::cell::Cell::new(RefModel::Lead3Mdp) };
}

/// The configuration of [`MODEL`]'s cores: the reference's for the Lead3; for revision 2 without the pre-2.2 INTM window,
/// which the reference has by default under both.
fn model_config() -> RefConfig {
    let mut cfg = RefConfig::new(MODEL.get());
    if cfg.model == RefModel::Rev2 {
        cfg.knobs.intm_window = 0;
    }
    cfg
}

/// Runs `steps` bundles on both cores, `b` through the translator, comparing them after every block and step; returns
/// the bundles blocks ran.
fn lockstep<R: Geometry, E: Executor<C55x<R>>>(
    a: &mut Lead3<SynthBus>,
    b: &mut Lead3<SynthBus>,
    ba: &mut SynthBus,
    bb: &mut SynthBus,
    xl: &mut Dispatcher<E, R>,
    steps: u64,
) -> Result<u64, String> {
    lockstep_into(a, b, ba, bb, xl, steps, None)
}

/// [`lockstep`], the data words blocks wrote added to `written`.
fn lockstep_into<R: Geometry, E: Executor<C55x<R>>>(
    a: &mut Lead3<SynthBus>,
    b: &mut Lead3<SynthBus>,
    ba: &mut SynthBus,
    bb: &mut SynthBus,
    xl: &mut Dispatcher<E, R>,
    steps: u64,
    mut written: Option<&mut Vec<u32>>,
) -> Result<u64, String> {
    let mut i = 0;
    let mut translated = 0;
    while i < steps {
        let ran = xl.try_run(b, bb, steps - i, written.as_deref_mut()).unwrap_or(0);
        translated += ran;
        let n = if ran > 0 {
            for _ in 0..ran {
                let _ = a.step(ba);
            }
            ran
        } else {
            let (sa, sb) = (a.step(ba), b.step(bb));
            if sa != sb {
                return Err(format!("step {i}: outcomes {sa:?} / {sb:?}"));
            }
            1
        };
        if a.regs() != b.regs() || a.instret() != b.instret() || a.cycles() != b.cycles() || ba.ram != bb.ram {
            return Err(format!(
                "step {i}: {:?}",
                ngfxe_xlat_testkit::replay::regs_diff(b.regs(), a.regs())
            ));
        }
        i += n;
    }
    Ok(translated)
}

/// A loop at `synth::CODE` (`ADD #k, AC0` twice, then a branch back) on a tamed random state: both cores and buses.
fn loop_case(k: u8) -> (Box<Lead3<SynthBus>>, Box<Lead3<SynthBus>>, SynthBus, SynthBus) {
    let cfg = model_config();
    let mut rng = Rng::new(0x7810_C0DE);
    let mut st = synth::state(&mut rng, cfg.model, synth::CODE);
    synth::tame(&mut rng, cfg.model, &mut st, true);
    ngfxe_c55x_ref::model::status::set_flag(cfg.model, &mut st, Flag::C54cm, false);
    let mem = synth::memory(&mut rng, cfg.model, &st);
    let ccfg = ngfxe_c55x_kit::core_config(&cfg);
    let regs = ngfxe_c55x_kit::regs_of(&st, cfg.model);
    let mut a: Box<Lead3<SynthBus>> = Box::new(Lead3::new(ccfg));
    let mut b: Box<Lead3<SynthBus>> = Box::new(Lead3::new(ccfg));
    for c in [&mut a, &mut b] {
        c.force_pc(synth::CODE);
        *c.regs_mut() = regs;
        c.regs_mut().pc = synth::CODE;
        c.set_irq_inputs(IrqInputs(0));
    }
    let mut ba = SynthBus::new(&mem);
    // ADD #k, AC0 (0100000E kkkkDDDD); ADD #k, AC0; B L7 back to the first (0100101E 0LLLLLLL, L = -6)
    let code = [0x40, k << 4, 0x40, k << 4, 0x4A, 0x7A];
    let at = synth::CODE as usize;
    ba.ram[at..at + code.len()].copy_from_slice(&code);
    let bb = ba.clone();
    (a, b, ba, bb)
}

/// The translator's report, as text.
fn report_of(xl: &dyn Blocks<SynthBus>) -> String {
    let mut s = String::new();
    xl.report(&mut s).unwrap();
    s
}
