// SPDX-License-Identifier: MPL-2.0

//! The node's speed switches (`PhoneIo::set_speed`): each makes a run faster and leaves the machine the same, so a
//! lever's switch off is its own reference (`ngfxe-bench exact`).
//!
//! - [`DSP_SAMPLE`]: the DSPs are sampled — their inputs read again and applied, `Lead3Agent::sample` — only where one
//!   can have moved since the last sampling. A DSP's inputs (its hold and the rings' gate, its interrupt lines, its
//!   clock, power, a reset) are the models' state, and every change to it marks the MCU's lines stale too: an MCU
//!   access to a device, a DSP's access to one, a mail line a DSP's run raised, a device phase that did work, the
//!   runner ending the quiet window with stale lines, a reset. So the node marks the DSPs stale at those same places,
//!   and at a power-off and a load. Where nothing marked them, a sampling would apply the inputs the DSPs already hold
//!   and change nothing, so each DSP's record only follows its core (its gate and local time). Off, the DSPs are
//!   sampled after every MCU run and every device phase.
//! - [`MCU_STRETCH`]: in the plain batch, the MCU's instructions of many steps in one run of the core
//!   (`crate::stretch`). Off, one run a step.
//! - [`DSP_BATCH`]: the steps in which the MCU waits and a DSP runs, many in one call, one DSP alone across their ends
//!   (`crate::dsp_batch`). Off, the machine runs them one by one.
//! - [`MCU_XLAT`]: in those runs, the MCU's code translated (`crate::mcu_xlat`), in a build with an executor. Off,
//!   interpreted.
//! - [`DSP_XLAT`]: in a DSP's runs across steps, its code translated (`crate::dsp_xlat`), in a build with an executor. Off,
//!   interpreted.
//! - [`MCU_WAIT`]: in the MCU's stretch, its waiting loops' passes and its delay loops' turns passed over, the core set
//!   where they leave it (`crate::mcu_wait`). Off, every instruction runs. Each row of the rule's world has its own name,
//!   `mcu-wait.ROW` ([`crate::mcu_wait::ROWS`]), for the tests: a row off leaves its check out, which is wrong.
//! - [`QUIET_PORTS`]: a DSP's port access that changes nothing a step's end looks at is no event (`crate::quiet`). Off,
//!   every access is one. Each row of the rule has its own name, `quiet-ports.ROW` ([`crate::quiet::ROWS`]), for the
//!   tests.
//! - [`CTSI_EDGES`]: the quiet window ends at the CTSI's next acting tick (`ngfxe_ip_upp::ctsi::Ctsi::acting_due`: the
//!   MCU timer's match, the sleep clock's arrival or load, the call timer, the timing engine's next event), not at every
//!   input edge of its 32 kHz sleep clock (793 steps). The edges between are taken as their own ticks would have taken
//!   them (`Ctsi::settle`) before the CTSI's next tick, before every save and at a power-off, so a snapshot holds the
//!   bytes a tick at every edge leaves. Off, every edge is a due.
//! - [`PHASE_MARKS`]: a device phase marks stale only what moved since the cores took their inputs in (`crate::marks`):
//!   the MCU's lines where they moved since its last look, the DSPs where one of their inputs did since their last
//!   sampling. Off, every phase marks both. Each mark has its own name, `phase-marks.ROW` ([`crate::marks::ROWS`]), for
//!   the tests: a row off takes its mark out of the rule.
//! - [`GRID_WINDOW`]: where the runner ends the quiet window without stale lines (its cadences: the keys, the outputs
//!   and the sound, the network's host pump, …), the next step's device phase is light when no block is due by then
//!   and nothing waits: the blocks' ticks are left, what the runner moved for a core is marked stale as a phase marks
//!   it (`crate::marks`), and the window is weighed again from the blocks' dues, where what the runner gave a model
//!   shows (the network's data in the radio's). An infrared ring's request waits only where its channel would move a
//!   half-word: the firmware leaves the transmitter armed with no channel running. The phase points do not move. Off,
//!   every such phase is full.
//! - [`MCU_QUIET`]: an MCU load or store whose device accesses change nothing a step's end looks at leaves the step as
//!   touched as it was and marks nothing stale (`crate::mcu_quiet`): the NOR's, the trace window's and TC's accesses,
//!   the interrupt controllers' reads and their depths written, the reads of the serial bus's status, and the CTSI's
//!   reads of the rows the UPP's block holds.
//!   Off, every such access touches the step. Each row of the rule has its own name, `mcu-quiet.ROW`
//!   ([`crate::mcu_quiet::ROWS`]), for the tests.
//! - [`QUIET_WRITES`]: a DSP's write into memory another master sees (the SDRAM window, its API RAM, its block where
//!   the MCU's window shows it, the RAM the DSPs share) leaves the step as touched as it was; it stays an event
//!   (`crate::quiet_writes`). Off, the write touches the step, and its end runs a device phase. Each row of the rule has
//!   its own name, `quiet-writes.ROW` ([`crate::quiet_writes::ROWS`]), for the tests.
//! - [`KEPT_DUES`]: the quiet window is weighed from the blocks' dues as kept since the last phase that worked them out,
//!   each worked out again only where an access since may have moved it, or every one where something fell due or the
//!   runner ended the window (`crate::dues`). Off, every phase works out every block's due. `kept-dues.check` (for the
//!   tests) works every one out at every phase and counts a kept one that differs.
//! - [`MCU_LEAD`]: the steps in which the MCU and a DSP both run go to the plain batch (`crate::plain`), the general
//!   step's pieces in the node's own loop, and there the MCU's lead (`crate::mcu_lead`) runs the MCU alone over a pure
//!   stretch, then the DSP through the same steps, the MCU's part translated where it can ([`MCU_LEAD_XLAT`]). Both on
//!   as built; off, the machine takes those steps one by one. `mcu-lead.always-back` sets every lead back a step short
//!   of where its DSP's part ended (for the tests). `mcu-lead.dsps` (on as built) takes the steps in which both DSPs
//!   run too: their part of the lead is a window apart over the MCU's kept steps (`crate::dsps_apart`); off, the plain
//!   batch takes them a step at a time.
//!   [`MCU_LEAD_LAZY_MASK`]: the TLB entries that write into the SDRAM the DSPs' window shows write nothing in the
//!   lead's translated runs; masked as such a run starts, they stay masked until a translated run outside the lead
//!   (`crate::mcu_xlat`'s `mask`). Off, they are masked and put back around every lead's run. `mcu-lead.mask-check`
//!   (for the tests) checks the TLB every translated run sees against the TLB with no masking, the masking turned at
//!   random between runs; `mcu-lead.mask-check.N` seeds the random choices with N. [`MCU_LEAD_WINDOW_WRITES`] (on as
//!   built): the MCU's writes into the SDRAM the DSPs' window shows are kept in a lead beside one DSP, each with its
//!   step (`crate::lead_window`); off, such a write ends the MCU's part of the lead, refused.
//!   [`MCU_LEAD_QUIET_DEVICES`] (on as built): the MCU's quiet accesses to the interrupt controllers, the trace
//!   window, the CTSI's MCU timer and the serial bus's status are kept in a lead (`crate::lead_device`); off, each ends
//!   the MCU's part of the lead, refused.
//!   [`MCU_LEAD_BUSY_CHIP`] (on as built): a lead, and a window of the two DSPs, starts while the NOR die programs,
//!   erases or is suspended too, and the lead keeps the MCU's reads of its status; off, those steps are taken one by
//!   one.
//!   [`MCU_LEAD_PAIR_WRITES`]: where both DSPs run in the lead, a DSP's write to its own block runs on in it
//!   (`crate::quiet_writes`); [`MCU_LEAD_LONE_WRITES`]: where one does.
//! - [`DSPS_APART`]: in the DSP batch, the steps in which both DSPs run as windows, each DSP through a window alone, the
//!   C-DSP first and privately (`crate::dsps_apart`). On as built, as `mcu-lead.dsps` is: both proved exact against
//!   them off (`ngfxe-bench exact` over the TIKU classes, the node's tests against the steps one by one, the TIKU
//!   trials) and faster, natively and in Chrome. Off, the two run a step at a time by turns. For the tests:
//!   `dsps-apart.always-back` sets the C-DSP back in every window, `dsps-apart.fall-back` takes every stall of the
//!   A-DSP's beside a window as its fallback, `dsps-apart.idle-reaches` every run of the A-DSP's there that ends gated
//!   as ended by an event before its `IDLE`. [`DSPS_APART_FIRST_BLOCKS`] (on as built) runs the C-DSP's first run in
//!   its blocks, each granule of its own RAM saved whole before the run first writes it; off, that run is interpreted.
//!   [`DSPS_APART_FIRST_BLOCKS_AFTER`] only once that run is still going a number of steps past the window's top. In
//!   those blocks [`DSPS_APART_READS`] and [`DSPS_APART_RADIO`] make the quiet port accesses the interpreter makes
//!   there, by the same journal, and [`DSPS_APART_RECENT`] saves the granules the last run from the same place wrote.

use crate::mcu_xlat::McuXlatMode;
use crate::node::TikuNode;

/// Sampling the DSPs only when an input can have moved.
pub const DSP_SAMPLE: &str = "dsp-sample";

/// The MCU's instructions of many steps in one run.
pub const MCU_STRETCH: &str = "mcu-stretch";

/// The DSPs' steps beside a waiting MCU in one call.
pub const DSP_BATCH: &str = "dsp-batch";
/// The MCU's code translated.
pub const MCU_XLAT: &str = "mcu-xlat";
/// The DSPs' code translated.
pub const DSP_XLAT: &str = "dsp-xlat";
/// The DSPs' uncached fetches from their own blocks, whose wait is known, charged in translated code
/// (`ngfxe_cpu_c55x::C55xBus::PLAIN_FETCH`); off, the interpreter runs every such bundle. On as built.
pub const DSP_PLAIN_FETCH: &str = "dsp-xlat.plain-fetch";
/// A DSP's block about to be dropped because it leaves at its first bundle tried first with every pass counted
/// (`ngfxe_xlat_c55x::dispatch::DispatchOptions::close_trial`); off, only the runs the dispatcher enters count. On as
/// built.
pub const DSP_CLOSE_TRIAL: &str = "dsp-xlat.close-trial";
/// The pass of a conditional repeat (`RPTCC`) whose condition no longer holds made in translated code
/// (`ngfxe_xlat_c55x::front::BusRules::FAILING_PASS`); off, the interpreter makes it. On as built.
pub const DSP_FAILING_PASS: &str = "dsp-xlat.failing-pass";
/// Links in the DSPs' translated code that check a register wider than 32 bits, an accumulator
/// (`ngfxe_xlat_c55x::dispatch::DispatchOptions::wide_checks`); off, the dispatcher follows them itself. On as built.
pub const DSP_WIDE_CHECKS: &str = "dsp-xlat.wide-checks";
/// The ways on from a DSP's block that no link in the code can hold (a side exit; a resume point with many checks; a
/// block with checks of its own) followed inside the executor's run by the dispatcher's own rule
/// (`ngfxe_xlat_c55x::dispatch::DispatchOptions::look_far`); off, the run ends there and the dispatcher follows them. On
/// as built.
pub const DSP_LOOK: &str = "dsp-xlat.look";
/// The C-DSP's loops that read the timing engine's counter until a time comes, passed as time
/// (`ngfxe_cpu_c55x::pollwait`; the bus's side is `crate::dsps_apart::devices::waits`); off, each read is made. On as
/// built.
pub const DSP_WAITS: &str = "dsp-waits";
/// The DSPs' repeated copies and fills that no block runs, made in one loop of the core (`ngfxe_cpu_c55x::movepass`);
/// off, each iteration is a step of its own. On as built.
pub const DSP_MOVES: &str = "dsp-moves";
/// In the browser, blocks whose stand-ins have run many steps while their code is made on another worker compiled at once
/// (`ngfxe_xlat_wasm::exec::WasmOptions::here_after`): a finished module is taken in between the worker's turns only.
/// `xlat-stands.mcu` and `xlat-stands.dsps` are the MCU's translator and the DSPs' alone; `.N` behind any of the three
/// takes N steps in place of [`XLAT_STANDS_STEPS`]. On as built; nothing on the desktop, whose compiled code is taken in
/// where it is asked for.
pub const XLAT_STANDS: &str = "xlat-stands";
/// [`XLAT_STANDS`]'s steps as built and where the switch names none.
pub const XLAT_STANDS_STEPS: u32 = 4_096;
/// The blocks each translator has made off the machine's thread at once, at most: a place just hot beyond them waits
/// (`ngfxe_xlat_c55x::dispatch::DispatchOptions::makings` and the ARM's), so the places met most come first where many
/// are hot together, as at the start of a phone whose blocks are known from the time before. `xlat-makings.mcu`,
/// `xlat-makings.dsps` and `.N` as [`XLAT_STANDS`] has them, of [`XLAT_MAKINGS_MOST`]; off, no limit. On as built.
pub const XLAT_MAKINGS: &str = "xlat-makings";
/// [`XLAT_MAKINGS`]'s count as built and where the switch names none.
pub const XLAT_MAKINGS_MOST: u32 = 4;
#[cfg(dsp_xlat)]
const _: () = assert!(
    XLAT_MAKINGS_MOST == ngfxe_xlat::exec::MAKINGS,
    "as every phone's translators"
);
/// The MCU's waiting and delay loops passed over.
pub const MCU_WAIT: &str = "mcu-wait";
/// ... those that poll the busy NOR die or an interrupt controller among them (`crate::mcu_wait`); off, such a read
/// ends a pass's record as any device's does. On as built.
pub const MCU_WAIT_POLLS: &str = "mcu-wait.polls";

/// The DSPs' quiet port accesses.
pub const QUIET_PORTS: &str = "quiet-ports";
/// The MCU's quiet device accesses.
pub const MCU_QUIET: &str = "mcu-quiet";
/// A DSP's writes into memory another master sees, with no device phase of their own.
pub const QUIET_WRITES: &str = "quiet-writes";
/// The blocks' dues kept between phases.
pub const KEPT_DUES: &str = "kept-dues";
/// Every due worked out at every phase as well, a kept one that differs counted (for the tests).
pub const KEPT_DUES_CHECK: &str = "kept-dues.check";
/// The CTSI's due at its acting ticks only.
pub const CTSI_EDGES: &str = "ctsi-edges";
/// A device phase's stale marks by what it moved.
pub const PHASE_MARKS: &str = "phase-marks";
/// A grid point's device phase light where nothing is due.
pub const GRID_WINDOW: &str = "grid-window";
/// The MCU's lead over an awake DSP.
pub const MCU_LEAD: &str = "mcu-lead";
/// Every lead set back a step short of its DSP's end (for the tests).
pub const MCU_LEAD_BACK: &str = "mcu-lead.always-back";
/// Take the step of a refused access directly when the whole preceding lead was kept. Off as built.
pub const MCU_LEAD_DIRECT_STEP: &str = "mcu-lead.direct-step";
/// A lead, and a window of the two DSPs, while the NOR die is busy, up to the die's next edge, the MCU's reads of its
/// status kept in the lead (`crate::lead_device`); off, neither starts until the die answers its array again. On as
/// built.
pub const MCU_LEAD_BUSY_CHIP: &str = "mcu-lead.busy-chip";
/// The MCU's part of a lead translated where it can (`crate::mcu_xlat`'s `lead`), on as built.
pub const MCU_LEAD_XLAT: &str = "mcu-lead.xlat";
/// End the lead at a held loop's head only if the recorded registers match (`crate::mcu_wait`). On as built.
pub const MCU_LEAD_WAIT_CHECK: &str = "mcu-lead.wait-check";
/// A set-back's run without the DSP's writes the MCU can read set aside (`crate::mcu_lead`): wrong where the MCU reads
/// one, for the tests to show it.
pub const MCU_LEAD_BARE: &str = "mcu-lead.bare";
/// The MCU's lead over both DSPs awake, their part through a window apart (`crate::mcu_lead`, `crate::dsps_apart`), on
/// as built.
pub const MCU_LEAD_DSPS: &str = "mcu-lead.dsps";
/// The window's writes masked across the lead's translated runs, put back only before a run outside the lead.
pub const MCU_LEAD_LAZY_MASK: &str = "mcu-lead.lazy-mask";
/// Every translated run's TLB checked against the TLB with no masking, the masking turned at random between runs (for
/// the tests); `mcu-lead.mask-check.N` seeds the random choices.
pub const MCU_LEAD_MASK_CHECK: &str = "mcu-lead.mask-check";
/// The MCU's writes into the SDRAM the DSPs' window shows kept in a lead beside one DSP, each with its step, instead of
/// refused (`crate::lead_window`); on as built.
pub const MCU_LEAD_WINDOW_WRITES: &str = "mcu-lead.window-writes";
/// Where both DSPs run in a lead, a DSP's write to its own block runs on in it instead of ending its run there
/// (`crate::quiet_writes`). On as built.
pub const MCU_LEAD_PAIR_WRITES: &str = "mcu-lead.pair-writes";
/// [`MCU_LEAD_PAIR_WRITES`] where one DSP runs in the lead. On as built.
pub const MCU_LEAD_LONE_WRITES: &str = "mcu-lead.lone-writes";
/// The MCU's quiet device accesses no DSP can see kept in a lead (`crate::lead_device`): the interrupt controllers'
/// reads and depths, the trace window's writes, the MCU timer's reads, the serial bus's status. On as built.
pub const MCU_LEAD_QUIET_DEVICES: &str = "mcu-lead.quiet-devices";
/// A counted delay loop the MCU's part of a lead meets at a known head taken in closed form over the lead's steps, as the
/// waiting rule's stretch takes it (`crate::mcu_lead`). On as built.
pub const MCU_LEAD_CLOSED_LOOPS: &str = "mcu-lead.closed-loops";

/// The two DSPs apart.
pub const DSPS_APART: &str = "dsps-apart";
/// Every window's first DSP set back (for the tests).
pub const DSPS_APART_BACK: &str = "dsps-apart.always-back";
/// The A-DSP's stall beside a window at a block the C-DSP changed taken as its fallback, as where its bundle had made
/// an access first (for the tests).
pub const DSPS_APART_FALL_BACK: &str = "dsps-apart.fall-back";
/// The A-DSP's every run beside a window that ends gated taken as ended by an event before its `IDLE`, which reaches the
/// C-DSP (for the tests).
pub const DSPS_APART_IDLE_REACHES: &str = "dsps-apart.idle-reaches";
/// The window's first run in the C-DSP's blocks (`crate::dsps_apart`): each granule (32 words) of its own RAM saved
/// whole before the run first writes it, so its blocks write only where a set-back puts the bytes back. On as built.
pub const DSPS_APART_FIRST_BLOCKS: &str = "dsps-apart.first-blocks";
/// The timing controller's quiet reads made by the window's first run in its blocks, by the journal the interpreter
/// takes for them (`crate::dsps_apart::devices`); off, the block leaves such a read to the interpreter. On as built.
pub const DSPS_APART_READS: &str = "dsps-apart.reads";
/// [`DSPS_APART_READS`] for the quiet reads and writes of MFI, the coder and the SCU. On as built.
pub const DSPS_APART_RADIO: &str = "dsps-apart.radio";
/// The granules the window's first run last wrote from the same place (its pc and SP) saved as it starts, so its blocks
/// need not leave for the interpreter at their first write to each; only while such runs keep needing granules nobody
/// saved ahead. On as built.
pub const DSPS_APART_RECENT: &str = "dsps-apart.recent";
/// With [`DSPS_APART_FIRST_BLOCKS`], the window's first run interpreted to [`FIRST_BLOCKS_AFTER_STEPS`] steps past the
/// window's top and only then, still going, in the C-DSP's blocks: a short run pays none of a run apart's costs.
/// `dsps-apart.first-blocks.after.N` takes N steps; 0 (the switch off) is from the window's top.
pub const DSPS_APART_FIRST_BLOCKS_AFTER: &str = "dsps-apart.first-blocks.after";
/// [`DSPS_APART_FIRST_BLOCKS_AFTER`]'s steps where the switch names none.
pub const FIRST_BLOCKS_AFTER_STEPS: u32 = 16;

/// The A-DSP on a processor core of its own (`crate::beside`): off as built, on in the apps, whose host lends the core
/// where the computer has one to spare. For the tests, `two-cores.back.N` sets it back at every N-th place it can go
/// back to and `two-cores.random.SEED` at places chosen by a seed, one in 64; `two-cores.home.N` brings it home at
/// every N-th phase it has a part in; `two-cores.lead.N` and `two-cores.every.N` give its lead and its kept points'
/// distance in steps, `two-cores.hear.N` the microphone's samples it is sent at a time, `two-cores.places.N` the places
/// its translator takes before it begins anew; `two-cores.turns` runs the two
/// nodes by turns on one thread, `two-cores.stay` keeps it out on a host with no processor core to spare,
/// `two-cores.deaf` home while the phone listens to its microphone, `two-cores.silent` has it go out for its work
/// though the phone sends nothing, `two-cores.load.N` where the three cores run N instructions a step over 1 ms, and
/// `two-cores.idle` wherever it can, where it does nothing too. Four are on as built: without `two-cores.transfers`
/// each move of its transfer block brings it home, without `two-cores.moves-in` each that reads the SDRAM, without
/// `two-cores.heavy` its work is worth its steps alone where the split is weighed (`crate::gain`), and without
/// `two-cores.early` its own work sends it out only once the three cores' together does.
pub const TWO_CORES: &str = "two-cores";

/// A DSP's writes into the memory both DSPs reach left out of the other's decoded code (`crate::dsp_bus`'s peer
/// writes): wrong where the other runs code there, for the tests to show it.
pub const DSP_CODE_OWN: &str = "dsp-code.own";

/// Every switch, in this order.
pub const ALL: [&str; 15] = [
    DSP_SAMPLE,
    MCU_STRETCH,
    DSP_BATCH,
    MCU_XLAT,
    DSP_XLAT,
    MCU_WAIT,
    QUIET_PORTS,
    MCU_QUIET,
    QUIET_WRITES,
    KEPT_DUES,
    CTSI_EDGES,
    PHASE_MARKS,
    GRID_WINDOW,
    MCU_LEAD,
    DSPS_APART,
];

/// A count by translator: the steps waiting blocks' stand-ins run before their blocks are compiled at once
/// ([`XLAT_STANDS`]; 0: never), the blocks being made at once ([`XLAT_MAKINGS`]; 0: no limit).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Stands {
    /// The MCU's.
    pub mcu: u32,
    /// Each DSP's.
    pub dsps: u32,
}

impl Stands {
    /// These with the switch's part `part` (what follows its name) on, at `built` where it names no count, or off;
    /// `None` for none it has.
    #[cfg(dsp_xlat)]
    fn named(self, part: &str, on: bool, built: u32) -> Option<Stands> {
        let (mcu, dsps, steps) = if let Some(r) = part.strip_prefix(".mcu") {
            (true, false, r)
        } else if let Some(r) = part.strip_prefix(".dsps") {
            (false, true, r)
        } else {
            (true, true, part)
        };
        let steps = match steps.strip_prefix('.') {
            Some(n) => n.parse().ok()?,
            None if steps.is_empty() => built,
            None => return None,
        };
        let steps = if on { steps } else { 0 };
        Some(Stands {
            mcu: if mcu { steps } else { self.mcu },
            dsps: if dsps { steps } else { self.dsps },
        })
    }
}

/// The switches, and what they keep between calls. Not state: a load marks the DSPs stale.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Levers {
    /// [`DSP_SAMPLE`] is on.
    pub dsp_sample: bool,
    /// A DSP's input may have moved since the DSPs were last sampled.
    pub dsp_stale: bool,
    /// [`MCU_STRETCH`] is on.
    pub mcu_stretch: bool,
    /// [`DSP_BATCH`] is on.
    pub dsp_batch: bool,
    /// [`DSP_PLAIN_FETCH`] is on.
    pub dsp_plain_fetch: bool,
    /// [`DSP_CLOSE_TRIAL`] is on.
    pub dsp_close_trial: bool,
    /// [`DSP_FAILING_PASS`] is on.
    pub dsp_failing_pass: bool,
    /// [`DSP_WIDE_CHECKS`] is on.
    pub dsp_wide_checks: bool,
    /// [`DSP_LOOK`] is on.
    pub dsp_look: bool,
    /// [`DSP_WAITS`] is on.
    pub dsp_waits: bool,
    /// [`DSP_MOVES`] is on.
    pub dsp_moves: bool,
    /// [`XLAT_STANDS`]'s steps.
    pub xlat_stands: Stands,
    /// [`XLAT_MAKINGS`]'s counts.
    pub xlat_makings: Stands,
    /// [`MCU_WAIT`]'s rows that are on (`crate::mcu_wait::Row::bit`); none: off.
    pub mcu_wait: u8,
    /// [`MCU_WAIT_POLLS`] is on.
    pub mcu_wait_polls: bool,
    /// [`QUIET_PORTS`]'s rows that are on (`crate::quiet::Port::bit`).
    pub quiet_rows: u8,
    /// [`QUIET_WRITES`]'s rows that are on (`crate::quiet_writes::Row::bit`); none: off.
    pub quiet_writes: u8,
    /// [`CTSI_EDGES`] is on.
    pub ctsi_edges: bool,
    /// [`PHASE_MARKS`] is on.
    pub phase_marks: bool,
    /// Its rows that are on (`crate::marks::ROWS`).
    pub phase_rows: u8,
    /// [`GRID_WINDOW`] is on.
    pub grid_window: bool,
    /// [`MCU_LEAD`] is on.
    pub mcu_lead: bool,
    /// [`MCU_LEAD_BACK`] is on.
    pub lead_back: bool,
    /// [`MCU_LEAD_DIRECT_STEP`] is on.
    pub lead_direct_step: bool,
    /// [`MCU_LEAD_BUSY_CHIP`] is on.
    pub lead_busy_chip: bool,
    /// [`MCU_LEAD_XLAT`] is on.
    pub lead_xlat: bool,
    /// [`MCU_LEAD_WAIT_CHECK`] is on.
    pub lead_wait_check: bool,
    /// [`MCU_LEAD_BARE`] is on.
    pub lead_bare: bool,
    /// [`MCU_LEAD_DSPS`] is on.
    pub lead_dsps: bool,
    /// [`MCU_LEAD_LAZY_MASK`] is on.
    pub lazy_mask: bool,
    /// [`MCU_LEAD_MASK_CHECK`]'s seed: 0, off.
    pub mask_check: u64,
    /// [`MCU_LEAD_WINDOW_WRITES`] is on.
    pub window_writes: bool,
    /// [`MCU_LEAD_PAIR_WRITES`] is on.
    pub pair_writes: bool,
    /// [`MCU_LEAD_LONE_WRITES`] is on.
    pub lone_writes: bool,
    /// [`MCU_LEAD_CLOSED_LOOPS`] is on.
    pub closed_loops: bool,
    /// [`MCU_LEAD_QUIET_DEVICES`] is on.
    pub lead_devices: bool,
    /// [`DSPS_APART`] is on.
    pub dsps_apart: bool,
    /// [`DSPS_APART_BACK`] is on.
    pub apart_back: bool,
    /// [`DSPS_APART_FALL_BACK`] is on.
    pub apart_fall_back: bool,
    /// [`DSPS_APART_IDLE_REACHES`] is on.
    pub apart_idle_reaches: bool,
    /// [`DSPS_APART_FIRST_BLOCKS`] is on.
    pub apart_first_blocks: bool,
    /// [`DSPS_APART_READS`] is on.
    pub apart_reads: bool,
    /// [`DSPS_APART_RADIO`] is on.
    pub apart_radio: bool,
    /// [`DSPS_APART_RECENT`] is on.
    pub apart_recent: bool,
    /// [`DSPS_APART_FIRST_BLOCKS_AFTER`]'s steps: the first run in its blocks only once it is still going this many
    /// steps past the window's top; 0 from the top.
    pub apart_blocks_after: u32,
    /// [`DSP_CODE_OWN`] is on.
    pub code_own: bool,
}

impl Default for Levers {
    /// Every switch on but the tests' own (`mcu-lead.always-back`, `mcu-lead.bare`, `mcu-lead.mask-check`,
    /// `dsps-apart.always-back`, `dsps-apart.fall-back`, `dsps-apart.idle-reaches`, `dsp-code.own`),
    /// and `dsps-apart.first-blocks.after`, off until proved. The DSPs stale.
    fn default() -> Levers {
        Levers {
            dsp_sample: true,
            dsp_stale: true,
            mcu_stretch: true,
            dsp_batch: true,
            dsp_plain_fetch: true,
            dsp_close_trial: true,
            dsp_failing_pass: true,
            dsp_wide_checks: true,
            dsp_look: true,
            dsp_waits: true,
            dsp_moves: true,
            xlat_stands: Stands {
                mcu: XLAT_STANDS_STEPS,
                dsps: XLAT_STANDS_STEPS,
            },
            xlat_makings: Stands {
                mcu: XLAT_MAKINGS_MOST,
                dsps: XLAT_MAKINGS_MOST,
            },
            mcu_wait: crate::mcu_wait::ALL_ROWS,
            mcu_wait_polls: true,
            quiet_rows: crate::quiet::ALL_ROWS,
            quiet_writes: crate::quiet_writes::ALL_ROWS,
            ctsi_edges: true,
            phase_marks: true,
            phase_rows: crate::marks::ALL_ROWS,
            grid_window: true,
            mcu_lead: true,
            lead_back: false,
            lead_direct_step: false,
            lead_busy_chip: true,
            lead_xlat: true,
            lead_wait_check: true,
            lead_bare: false,
            lead_dsps: true,
            lazy_mask: true,
            mask_check: 0,
            window_writes: true,
            pair_writes: true,
            lone_writes: true,
            closed_loops: true,
            lead_devices: true,
            dsps_apart: true,
            apart_back: false,
            apart_fall_back: false,
            apart_idle_reaches: false,
            apart_first_blocks: true,
            apart_reads: true,
            apart_radio: true,
            apart_recent: true,
            apart_blocks_after: 0,
            code_own: false,
        }
    }
}

impl TikuNode {
    /// The CTSI's input edges that the quiet window passed over, taken ([`CTSI_EDGES`]; `Fab::settle_ctsi`). Not while
    /// the phone is off: no tick comes then, the CTSI stands where the power-off left it, and the time since holds
    /// edges that would act.
    pub(crate) fn settle_ctsi(&mut self) {
        if self.on && self.fab.levers.ctsi_edges {
            self.fab.settle_ctsi();
        }
    }

    /// The DSPs' part of refreshing the agents: sampled where an input can have moved (or with [`DSP_SAMPLE`] off),
    /// else each record follows its core.
    pub(crate) fn refresh_dsps(&mut self) {
        let l = self.fab.levers;
        if !l.dsp_sample || l.dsp_stale {
            self.fab.ends.samplings[1] += 1;
            self.sample_dsps();
        } else {
            self.fab.ends.follows[1] += 1;
            self.follow_dsp(0);
            self.follow_dsp(1);
        }
    }

    /// Turns switch `name` on or off; `false` for a name the node does not have.
    pub(crate) fn set_lever(&mut self, name: &str, on: bool) -> bool {
        self.beside_home();
        if let Some(b) = self.fab.beside.as_deref_mut() {
            b.part(); // the next second node has the switches as they are then
        }
        // whatever the switch, the next phase works every due out (`crate::dues`)
        self.fab.dues.all_stale();
        match name {
            DSP_SAMPLE => {
                self.fab.levers.dsp_sample = on;
                self.fab.levers.dsp_stale = true;
                true
            }
            MCU_STRETCH => {
                self.fab.levers.mcu_stretch = on;
                true
            }
            DSP_BATCH => {
                self.fab.levers.dsp_batch = on;
                true
            }
            MCU_XLAT => {
                // a build without a translator has the interpreter alone, on or off
                let _ = self.set_mcu_xlat(if on { McuXlatMode::On } else { McuXlatMode::Off });
                true
            }
            #[cfg(dsp_xlat)]
            DSP_PLAIN_FETCH => self.set_plain_fetch(on),
            #[cfg(dsp_xlat)]
            DSP_CLOSE_TRIAL => self.set_close_trial(on),
            #[cfg(dsp_xlat)]
            DSP_FAILING_PASS => self.set_failing_pass(on),
            #[cfg(dsp_xlat)]
            DSP_WIDE_CHECKS => self.set_wide_checks(on),
            #[cfg(dsp_xlat)]
            DSP_LOOK => self.set_dsp_look(on),
            DSP_MOVES => {
                self.fab.levers.dsp_moves = on;
                true
            }
            DSP_WAITS => {
                self.fab.levers.dsp_waits = on;
                // the C-DSP's translator leaves such a loop to the core, or not: it begins anew
                #[cfg(dsp_xlat)]
                let made = self.dsp_xlat_anew();
                #[cfg(not(dsp_xlat))]
                let made = true;
                made
            }
            #[cfg(dsp_xlat)]
            _ if name.starts_with(XLAT_STANDS) => {
                let part = &name[XLAT_STANDS.len()..];
                match self.fab.levers.xlat_stands.named(part, on, XLAT_STANDS_STEPS) {
                    Some(to) => self.set_stands(to),
                    None => false,
                }
            }
            #[cfg(dsp_xlat)]
            _ if name.starts_with(XLAT_MAKINGS) => {
                let part = &name[XLAT_MAKINGS.len()..];
                match self.fab.levers.xlat_makings.named(part, on, XLAT_MAKINGS_MOST) {
                    Some(to) => self.set_makings(to),
                    None => false,
                }
            }
            DSP_XLAT => {
                let _ = self.set_dsp_xlat(on);
                true
            }
            MCU_WAIT => {
                self.fab.levers.mcu_wait = if on { crate::mcu_wait::ALL_ROWS } else { 0 };
                self.mcu_wait_switched();
                true
            }
            MCU_WAIT_POLLS => {
                self.fab.levers.mcu_wait_polls = on;
                self.mcu_wait_switched();
                true
            }
            QUIET_PORTS => {
                self.fab.levers.quiet_rows = if on { crate::quiet::ALL_ROWS } else { 0 };
                true
            }
            MCU_QUIET => {
                self.fab.d.mcu_quiet = if on { crate::mcu_quiet::ALL_ROWS } else { 0 };
                true
            }
            QUIET_WRITES => {
                self.fab.levers.quiet_writes = if on { crate::quiet_writes::ALL_ROWS } else { 0 };
                true
            }
            KEPT_DUES => {
                self.fab.dues.on = on;
                true
            }
            KEPT_DUES_CHECK => {
                self.fab.dues.check = on;
                true
            }
            CTSI_EDGES => {
                // the edges left are taken first, so a tick at every edge goes on from where it would stand; the
                // window ends, the next phase weighing the CTSI's due by the new rule
                if !on {
                    self.settle_ctsi();
                }
                self.fab.levers.ctsi_edges = on;
                self.fab.quiet_until = 0;
                true
            }
            PHASE_MARKS => {
                // off, the next phase marks both again; on, from the next phase
                self.fab.levers.phase_marks = on;
                self.fab.levers.phase_rows = crate::marks::ALL_ROWS;
                true
            }
            GRID_WINDOW => {
                self.fab.levers.grid_window = on;
                true
            }
            MCU_LEAD => {
                self.fab.levers.mcu_lead = on;
                true
            }
            MCU_LEAD_BACK => {
                self.fab.levers.lead_back = on;
                true
            }
            MCU_LEAD_DIRECT_STEP => {
                self.fab.levers.lead_direct_step = on;
                true
            }
            MCU_LEAD_BUSY_CHIP => {
                self.fab.levers.lead_busy_chip = on;
                true
            }
            MCU_LEAD_XLAT => {
                self.fab.levers.lead_xlat = on;
                true
            }
            MCU_LEAD_WAIT_CHECK => {
                self.fab.levers.lead_wait_check = on;
                true
            }
            MCU_LEAD_BARE => {
                self.fab.levers.lead_bare = on;
                true
            }
            MCU_LEAD_DSPS => {
                self.fab.levers.lead_dsps = on;
                true
            }
            MCU_LEAD_LAZY_MASK => {
                self.fab.levers.lazy_mask = on;
                true
            }
            MCU_LEAD_MASK_CHECK => {
                self.fab.levers.mask_check = u64::from(on);
                true
            }
            MCU_LEAD_WINDOW_WRITES => {
                self.fab.levers.window_writes = on;
                true
            }
            MCU_LEAD_PAIR_WRITES => {
                self.fab.levers.pair_writes = on;
                true
            }
            MCU_LEAD_LONE_WRITES => {
                self.fab.levers.lone_writes = on;
                true
            }
            MCU_LEAD_CLOSED_LOOPS => {
                self.fab.levers.closed_loops = on;
                true
            }
            MCU_LEAD_QUIET_DEVICES => {
                self.fab.levers.lead_devices = on;
                true
            }
            DSPS_APART => {
                self.fab.levers.dsps_apart = on;
                true
            }
            DSPS_APART_BACK => {
                self.fab.levers.apart_back = on;
                true
            }
            DSPS_APART_FALL_BACK => {
                self.fab.levers.apart_fall_back = on;
                true
            }
            DSPS_APART_IDLE_REACHES => {
                self.fab.levers.apart_idle_reaches = on;
                true
            }
            DSPS_APART_FIRST_BLOCKS => {
                self.fab.levers.apart_first_blocks = on;
                true
            }
            DSPS_APART_RADIO => {
                self.fab.levers.apart_radio = on;
                true
            }
            DSPS_APART_RECENT => {
                self.fab.levers.apart_recent = on;
                true
            }
            DSPS_APART_READS => {
                self.fab.levers.apart_reads = on;
                true
            }
            DSPS_APART_FIRST_BLOCKS_AFTER => {
                self.fab.levers.apart_blocks_after = if on { FIRST_BLOCKS_AFTER_STEPS } else { 0 };
                true
            }
            _ if name.starts_with(DSPS_APART_FIRST_BLOCKS_AFTER) => {
                // `dsps-apart.first-blocks.after.N`: N steps
                let Some(n) = name
                    .strip_prefix(DSPS_APART_FIRST_BLOCKS_AFTER)
                    .and_then(|r| r.strip_prefix('.'))
                    .and_then(|r| r.parse::<u32>().ok())
                else {
                    return false;
                };
                self.fab.levers.apart_blocks_after = if on { n } else { 0 };
                true
            }
            DSP_CODE_OWN => {
                self.fab.levers.code_own = on;
                true
            }
            TWO_CORES => self.set_beside(on),
            _ if name.starts_with(TWO_CORES) => self.set_beside_part(&name[TWO_CORES.len()..], on),
            _ if name.starts_with(PHASE_MARKS) => {
                // a row of the phases' marks
                let Some(r) = name
                    .strip_prefix(PHASE_MARKS)
                    .and_then(|r| r.strip_prefix('.'))
                    .and_then(|r| crate::marks::ROWS.iter().find(|(n, _)| *n == r))
                    .map(|&(_, r)| r)
                else {
                    return false;
                };
                let l = &mut self.fab.levers;
                l.phase_rows = if on { l.phase_rows | r } else { l.phase_rows & !r };
                true
            }
            _ if name.starts_with(MCU_LEAD_MASK_CHECK) => {
                // the masking's check with its seed, `mcu-lead.mask-check.N`
                let Some(seed) = name
                    .strip_prefix(MCU_LEAD_MASK_CHECK)
                    .and_then(|r| r.strip_prefix('.'))
                    .and_then(|n| n.parse::<u64>().ok())
                    .filter(|&n| n != 0)
                else {
                    return false;
                };
                self.fab.levers.mask_check = if on { seed } else { 0 };
                true
            }
            _ => {
                // a row of the waiting loops' rule, `mcu-wait.ROW`
                if let Some(row) = name
                    .strip_prefix(MCU_WAIT)
                    .and_then(|r| r.strip_prefix('.'))
                    .and_then(|r| crate::mcu_wait::ROWS.iter().find(|(n, _)| *n == r))
                    .map(|&(_, row)| row.bit())
                {
                    let rows = &mut self.fab.levers.mcu_wait;
                    *rows = if on { *rows | row } else { *rows & !row };
                    self.mcu_wait_switched();
                    return true;
                }
                // a row of the MCU's quiet accesses, `mcu-quiet.ROW`
                if let Some(row) = name
                    .strip_prefix(MCU_QUIET)
                    .and_then(|r| r.strip_prefix('.'))
                    .and_then(|r| crate::mcu_quiet::ROWS.iter().find(|(n, _)| *n == r))
                    .map(|&(_, row)| row.bit())
                {
                    let rows = &mut self.fab.d.mcu_quiet;
                    *rows = if on { *rows | row } else { *rows & !row };
                    return true;
                }
                // a row of a DSP's quiet writes, `quiet-writes.ROW`
                if let Some(row) = name
                    .strip_prefix(QUIET_WRITES)
                    .and_then(|r| r.strip_prefix('.'))
                    .and_then(|r| crate::quiet_writes::ROWS.iter().find(|(n, _)| *n == r))
                    .map(|&(_, row)| row.bit())
                {
                    let rows = &mut self.fab.levers.quiet_writes;
                    *rows = if on { *rows | row } else { *rows & !row };
                    return true;
                }
                // a row of the quiet ports' rule, `quiet-ports.ROW`
                let Some(p) = name
                    .strip_prefix(QUIET_PORTS)
                    .and_then(|r| r.strip_prefix('.'))
                    .and_then(|r| crate::quiet::ROWS.iter().find(|(n, _)| *n == r))
                    .map(|&(_, p)| p.bit())
                else {
                    return false;
                };
                let rows = &mut self.fab.levers.quiet_rows;
                *rows = if on { *rows | p } else { *rows & !p };
                true
            }
        }
    }
}

#[cfg(all(test, dsp_xlat))]
mod tests {
    use super::*;

    #[test]
    fn the_counts_go_by_translator() {
        const N: u32 = XLAT_STANDS_STEPS;
        let built = Levers::default().xlat_stands;
        let of = |mcu, dsps| Some(Stands { mcu, dsps });
        assert_eq!(Some(built), of(4_096, 4_096), "on as built");
        assert_eq!(built.named("", false, N), of(0, 0));
        assert_eq!(built.named(".mcu", false, N), of(0, 4_096));
        assert_eq!(built.named(".dsps", false, N), of(4_096, 0));
        assert_eq!(built.named(".1", true, N), of(1, 1));
        assert_eq!(built.named(".mcu.16", true, N), of(16, 4_096));
        assert_eq!(built.named(".dsps.16", true, N), of(4_096, 16));
        for none in ["s", ".", ".none", ".mcu.", ".mcus", ".dsps.none", ".mcu.dsps"] {
            assert_eq!(built.named(none, true, N), None, "{none}");
        }
        // the makings': the same names, with a count of their own
        let most = Levers::default().xlat_makings;
        assert_eq!(Some(most), of(XLAT_MAKINGS_MOST, XLAT_MAKINGS_MOST), "on as built");
        assert_eq!(most.named(".dsps", false, XLAT_MAKINGS_MOST), of(XLAT_MAKINGS_MOST, 0));
        let off = Stands { mcu: 0, dsps: 0 };
        assert_eq!(off.named(".mcu", true, XLAT_MAKINGS_MOST), of(XLAT_MAKINGS_MOST, 0));
    }
}
