// SPDX-License-Identifier: MPL-2.0

//! The bus the core runs on: the C55x's three spaces (SPRU371F chapter 3) \[C:doc\] as one trait. The node implements
//! it over its DSP views, the bare harness (`harness::BareBus`) over flat stores.
//!
//! | Space | Unit | Width | Here |
//! |---|---|---|---|
//! | program | byte | 24-bit addresses | [`C55xBus::fetch`]: instruction fetches only |
//! | data | 16-bit word | 23-bit addresses | [`C55xBus::read`], [`C55xBus::write`], except the MMR window (words `0x00`–`0x5F` of page 0), which the core serves ([`crate::mmr`]) |
//! | I/O | 16-bit word | 16-bit addresses | [`C55xBus::io_read`], [`C55xBus::io_write`] |
//!
//! Program bytes `2W` and `2W + 1` are data word `W`, most significant byte first (SPRU371F §3.1: the whole 16 MB is
//! reachable as both spaces; §3.3.1) \[C:doc\]; the core relies on it to drop pre-decoded code its data writes cover
//! ([`crate::predecode`]). A long word's most significant half is at the even address (the core forms the pair:
//! §3.3.2). Writes by other masters and devices reach the core through
//! [`ngfxe_emu_core::Processor::invalidate_code`].
//!
//! An access nothing decodes returns a [`BusFault`], and the core applies [`crate::config::Unmapped`] (stop and report
//! by default, BERR behind a knob). An I/O port no model declares is the bus's to log and latch. Every access carries
//! the core's pc in an [`Origin`] (`lr` and `mode` zero); the node adds the master and the time.

use ngfxe_emu_core::{IrqInputs, Origin, StepCrossing};

use crate::facts::{CoreFacts, VectorReturn};
use crate::stop::{BusError, LaterForm};

/// Why the bus refused an access.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BusFault {
    /// Nothing decodes the address.
    Unmapped,
    /// Something decodes it and refuses this access (a write to a read-only store).
    Refused,
    /// A stall, not a fault: the target cannot complete the access now (the node's gate on the shared MDI RAM). The
    /// core undoes the bundle and runs it again, with no boundary before it ([`crate::Lead3::stalled`]), unless the
    /// bundle already wrote or reached a port: then it stops and reports. A bus that stalls says so before each bundle
    /// ([`C55xBus::may_stall`]).
    Stall,
}

/// A bus's counts of the core's accesses, for the wait-loop skip ([`C55xBus::quiet`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Quiet {
    /// Plain data reads.
    pub reads: u64,
    /// Every other access the bus notes.
    pub other: u64,
}

/// The bus a Lead3 core runs on; the core is generic over it (`Lead3<B>`), so every access is a direct call. A run's
/// questions at the machine's steps (yield after a bundle, cross a step's end, translate) belong to the supertrait
/// [`StepCrossing`].
pub trait C55xBus: StepCrossing {
    /// The core's facts ([`crate::facts`]): [`CoreFacts::REFERENCE`] unless the host states its die's. The core reads
    /// its vectors, its `mmap()` operands and `ST2_55` from this constant, not from its configuration or state. A bus
    /// that wraps another must forward it (`const CORE: CoreFacts = B::CORE;`), or the die's core runs on the
    /// reference facts.
    const CORE: CoreFacts = CoreFacts::REFERENCE;

    /// **The plain program range**: byte addresses `[lo, hi)` where [`C55xBus::fetched`] of an uncached fetch does
    /// nothing in any state of this bus, and the master ticks each 16-bit word there waits. A translator may charge such
    /// a fetch itself, by the bundle's decoded wait and the core's clock. None by default: every fetch that waits outside
    /// the instruction cache is the interpreter's.
    const PLAIN_FETCH: Option<(u32, u32, u32)> = None;

    /// **Where code changes untold**: from this program byte address on, another master may write code without the core
    /// being told ([`ngfxe_emu_core::Processor::invalidate_code`]), and the program's own clear of its cache (CACLR)
    /// shows it the new code. The core decodes such code when it first runs it after the clear. So a translator's block
    /// may not take it in ahead, over a branch, a call or a return: what the block waits for before it gets there may
    /// be that very write. `None` by default: every write of code reaches the core.
    const UNTOLD_CODE: Option<u32> = None;

    /// Whether [`C55xBus::CORE`]'s MMRs are in every main data page ([`crate::facts::MmrPages::Every`]). The core
    /// branches on this constant before forming a data address (`crate::exec`'s `data_ea!`), so with the reference's
    /// fact it uses [`crate::exec::Ea::data_in`] with no branch.
    const MMR_EVERY_PAGE: bool = matches!(Self::CORE.mmr_pages, crate::facts::MmrPages::Every);

    /// The return this die keeps for the Lead3's vector bits `10`, asked at each reset's vector fetch:
    /// [`C55xBus::CORE`]'s, unless one bus type hosts dies of both kinds and this one's differs. The stack
    /// configuration it selects is a register, so no code of the core is compiled for the answer, and a translator
    /// reads the configuration as it reads any other state.
    fn vector_return(&self) -> VectorReturn {
        Self::CORE.vector_return
    }

    /// Program space: fills `buf` from `addr` on (24-bit addresses) and returns how many leading bytes some store backs
    /// (0 when nothing decodes `addr`); bytes past that are unspecified. No side effect: the pre-decode cache is a
    /// process cache, and no machine state may depend on its misses. What a fetch reports goes to
    /// [`C55xBus::fill_wait`] and [`C55xBus::fetched`].
    fn fetch(&mut self, addr: u32, buf: &mut [u8]) -> usize;

    /// Data space: the word at 23-bit address `word` (never an MMR address).
    ///
    /// # Errors
    /// [`BusFault`] when nothing decodes `word` or it refuses the read.
    fn read(&mut self, word: u32, at: Origin) -> Result<u16, BusFault>;

    /// Data space: writes `value` to the word at `word` (never an MMR address).
    ///
    /// # Errors
    /// [`BusFault`] when nothing decodes `word` or it refuses the write.
    fn write(&mut self, word: u32, value: u16, at: Origin) -> Result<(), BusFault>;

    /// I/O space: the word at `port`.
    ///
    /// # Errors
    /// [`BusFault`] when the node refuses the port (a bus that logs and latches never does).
    fn io_read(&mut self, port: u16, at: Origin) -> Result<u16, BusFault>;

    /// I/O space: writes `value` to `port`.
    ///
    /// # Errors
    /// [`BusFault`] when the node refuses the port.
    fn io_write(&mut self, port: u16, value: u16, at: Origin) -> Result<(), BusFault>;

    /// The core raised the bus error `e` and goes on from it: told at its packet's end, after the packet's accesses,
    /// for the node's log. Nothing by default.
    ///
    /// # Errors
    /// [`BusFault::Stall`] from a bus that puts back what the packet wrote ([`C55xBus::undoes_writes`]): the packet
    /// runs again whole, and tells it again.
    fn bus_error(&mut self, e: &BusError) -> Result<(), BusFault> {
        let _ = e;
        Ok(())
    }

    /// The core is about to run the instruction `f`, a reserved bit of which a later manual gives a meaning
    /// ([`ngfxe_isa_c55x::later`]): whether it goes on with the older manual's instruction, this bus's node having said
    /// so in its log. `false` (the default): the core stops there ([`crate::Stop::Later`]). Asked each time the
    /// instruction comes up, before the bundle's first access.
    ///
    /// # Errors
    /// [`BusFault::Stall`] from a bus that has the bundle run again, which asks again; not where
    /// [`LaterForm::at_entry`] is set.
    fn reads_on(&mut self, f: &LaterForm) -> Result<bool, BusFault> {
        let _ = f;
        Ok(false)
    }

    /// The interrupt inputs at an instruction boundary, as the part's interrupt fabric drives them now. `None` (the
    /// default): the lines last given through [`ngfxe_emu_core::Processor::set_irq_inputs`].
    fn irq_inputs(&mut self) -> Option<IrqInputs> {
        None
    }

    /// The core executes `IDLE`: the chip takes its idle configuration register into its idle status register, and the
    /// domains the configuration selects idle. The answer: whether the CPU's domain is one of them, so that the core
    /// waits (`false`: it goes on at the next instruction). `None` (the default): the chip states no domains, and the
    /// page model's rule holds (`crate::unit::p::intr`).
    fn idle(&mut self) -> Option<bool> {
        None
    }

    /// The bundle that ends changed `MPNMC`, which puts the chip's boot ROM into the map or takes it out (SPRU371F
    /// §2.10.4.7). The core keeps the bit alone: a bus with such a ROM ends the run here and looks at it before the
    /// next bundle. Nothing by default.
    fn rom_mode(&mut self) {}

    /// The wait-loop skip's counts ([`crate::spin`]) in a run-ahead run whose loops the bus lets the core skip: `reads`
    /// counts plain data reads only, `other` every other access the bus notes in any way. Equal `other` at two marks
    /// means only plain reads came between, and they left no trace but `reads`. `None` (the default): no skip.
    fn quiet(&mut self) -> Option<Quiet> {
        None
    }

    /// The wait-loop skip passed `reads` plain data reads; the bus counts them as made.
    fn skip_quiet(&mut self, reads: u64) {
        let _ = reads;
    }

    /// The repeated-NOP wait ([`crate::nopwait`]): whether this run may pass a repeated `NOP`'s iterations as time.
    /// Only when the node's interrupt inputs hold for the whole run (no [`C55xBus::irq_inputs`]) and nothing looks at
    /// bundles one by one (no step observer, no per-step trace). Asked once a run; `false` (the default) interprets
    /// every iteration.
    fn pass_nops(&mut self) -> bool {
        false
    }

    /// The repeated move ([`crate::movepass`]): whether this run may make a repeated copy's or fill's iterations in one
    /// loop, each with the calls an interpreted one makes. Asked once a run, with [`C55xBus::pass_nops`], whose
    /// conditions hold for it too; `false` (the default) interprets every iteration.
    fn pass_moves(&mut self) -> bool {
        false
    }

    /// The poll wait ([`crate::pollwait`]): `Some((v, t))` when
    /// - a read of I/O `port` answers `v` now and at every master tick before `t` (the core's local time) by time
    ///   alone, so only an access (an event, which ends a run) could move it sooner; and
    /// - the read is quiet: no event; nothing printed, traced, latched or owed; no device phase asked for;
    ///   [`C55xBus::pass_nops`]'s conditions hold; nothing left on the bus but the counts
    ///   [`C55xBus::pass_port_reads`] makes.
    ///
    /// `None` (the default): every read is interpreted. Asked, changing nothing, after a read that may confirm a poll
    /// and before its reads are passed. `v` is in the result because the answer may move at a machine step between the
    /// confirming read and the pass (the frame sync's edge); the core passes only while the bus answers the confirmed
    /// value or one the loop goes on alike with (`pollwait`'s tests
    /// `a_poll_confirmed_before_its_answer_moved_passes_nothing_after`, `a_wait_on_a_counter_goes_on_over_its_words`).
    fn port_steady(&mut self, port: u16) -> Option<(u16, u64)> {
        let _ = port;
        None
    }

    /// The poll wait passed `n` reads of `port` ([`C55xBus::port_steady`]): the bus counts them as made, every count a
    /// read leaves (the port view's reads, the quiet accesses). Nothing by default.
    fn pass_port_reads(&mut self, port: u16, n: u64) {
        let _ = (port, n);
    }

    /// [`C55xBus::pass_port_reads`] of a run's pass, for a bus whose reads leave more than counts: the bundle at `pc`
    /// made them, the `i`th (from 0) starting at the core's local time `at(i)`. The bus may stand in a later step.
    fn pass_port_reads_at(&mut self, port: u16, pc: u32, n: u64, at: &dyn Fn(u64) -> u64) {
        let _ = (pc, at);
        self.pass_port_reads(port, n);
    }

    /// In a run apart (`crate::xlat::Blocks::private_run`): each granule (32 data words, its number the word address
    /// over 32) of the DSP's own memory the bus saved since it was last asked, before the run first wrote it, handed to
    /// `saved` in the order saved; a translator's blocks may then write it. Nothing by default.
    fn take_saved(&mut self, saved: &mut dyn FnMut(u32)) {
        let _ = saved;
    }

    /// The memory's side of the cost model: the master ticks (wait states) the core waits to fetch the `len` program
    /// bytes at `addr`. Asked once per decoded bundle and kept with it: the answer is the address's, as the bus maps
    /// it. Charged for each execution that fetches the bundle ([`crate::Lead3::bundle`]), not for a single repeat's
    /// repetitions, a local loop's body the instruction buffer queue holds, or a bundle the instruction cache serves
    /// ([`C55xBus::cacheable`]). 0 (the default): free (the bare harness).
    fn fetch_wait(&mut self, addr: u32, len: u32) -> u64 {
        let _ = (addr, len);
        0
    }

    /// The master ticks (wait states) the data and I/O accesses since the last call cost the core; taken after each
    /// bundle and each interrupt entry. 0 (the default): free (the bare harness).
    fn take_wait(&mut self) -> u64 {
        0
    }

    /// Whether the Lead3's instruction cache ([`crate::icache`]) serves fetches of the program byte at `addr`: whether
    /// the part maps it to the memory behind the megacell's memory interface. Asked once per decoded bundle and kept
    /// with it; the cache serves the bundle while CAEN is set. `false` (the default): nothing cached (bare harness).
    fn cacheable(&mut self, addr: u32) -> bool {
        let _ = addr;
        false
    }

    /// The cache's burst configuration `BURST_LEN` (US 6,658,578 Table 110 \[R\]: `00` a 32-bit line, `10` a 64-bit
    /// burst, `11` a 128-bit burst): how much a miss fills ([`crate::icache::fill_lines`]). Asked at each miss. 0 (the
    /// default): the reset value, a line.
    fn cache_burst(&mut self) -> u8 {
        0
    }

    /// The master ticks a cache fill of the `bytes` program bytes at `addr` costs the core: one burst read. The cost
    /// model counts the fill as the memory access, so the bus counts and announces here what a fetch of those bytes
    /// reports (a busy die, a bank another master holds). 0 (the default): free.
    fn fill_wait(&mut self, addr: u32, bytes: u32) -> u64 {
        let _ = (addr, bytes);
        0
    }

    /// A memory fetch the cost model counts, other than a cache fill: each fetch charged at the bundle's
    /// [`C55xBus::fetch_wait`] (a repeat's set-up fetches included) from memory that waits or that the cache could
    /// serve but does not. The bus counts and announces what it reports, as in [`C55xBus::fill_wait`]. Memory with no
    /// wait and no cache (the internal RAM) costs and reports nothing. Nothing by default.
    fn fetched(&mut self, addr: u32, len: u32) {
        let _ = (addr, len);
    }

    /// Whether an access of the next bundle may stall ([`BusFault::Stall`]); if so, the core keeps the registers and
    /// tripwires the bundle starts from, to undo it. Asked before each bundle. `false` (the default): never stalls (the
    /// bare harness), and the core keeps nothing.
    fn may_stall(&mut self) -> bool {
        false
    }

    /// Whether a write of the interrupt's entry due at this boundary (its context save) may stall and be undone: the core
    /// then stops with the stall as its report, the registers and tripwires those before the boundary, the entry's
    /// earlier writes put back by the bus as a bundle's are ([`C55xBus::undoes_writes`]); once the report is taken
    /// ([`crate::Lead3::take_stop`]) the boundary runs again whole. Asked where an entry may be due. `false` (the
    /// default): such a stall stops the core with the entry half made.
    fn entry_may_stall(&mut self) -> bool {
        false
    }

    /// TI's hardware extensions for image and video (`copr()`, SPRU098): the coprocessor beside the core runs `op` and
    /// gives back the accumulators it writes ([`crate::copr`]). `None` (the default): the bus carries no coprocessor,
    /// and the core stops where its code would use one ([`crate::Stop::Copr`]).
    fn copr(&mut self, op: &crate::copr::CoprOp) -> Option<crate::copr::CoprResult> {
        let _ = op;
        None
    }

    /// Whether this bus, before it answers a stall ([`BusFault::Stall`]), puts back everything the bundle's earlier
    /// accesses changed (its writes; it lets no port access through first), so a bundle that wrote may still run again
    /// whole. `false` (the default): a stall after the bundle's own write or port access stops the core, since nothing
    /// takes the write back.
    fn undoes_writes(&self) -> bool {
        false
    }
}
