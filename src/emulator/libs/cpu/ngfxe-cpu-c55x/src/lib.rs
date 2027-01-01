// SPDX-License-Identifier: MPL-2.0

//! The Lead3 (TI C55x) core: the three units, the address engine in both page models, interrupts, repeats, cost and
//! cache models.
//!
//! The Lead3 is TI's early C55x core inside Nokia's UPP; this crate is its instruction-set simulator.
//!
//! | Module | Holds | From |
//! |---|---|---|
//! | [`regs`] | the register file and the hidden pipeline state | SPRU371F ch. 2, Table 5-6 |
//! | [`status`] | the status registers bit by bit, revision 2's layout and the Lead3's, the modes the semantics use | SPRU371F Fig. 2-16; `ngfxe_c55x_deltas::STATUS_BITS` |
//! | [`facts`] | the core facts a die's firmware shows either way, stated by the bus's type ([`CoreFacts`]) | the firmware |
//! | [`config`] | the knobs: [`PageModel`] `{Rev2, Lead3Mdp}`, [`StatusLayout`], the INTM window, the unmapped-access policy | the Lead3's deltas |
//! | [`mmr`] | the memory-mapped registers of both page models (MDP05/MDP67 at `0x2C`/`0x2D`) | SPRU371F Table 2-2; SPRS076 Table 3-9 |
//! | [`bus`] | [`C55xBus`]: program bytes, data words (the core serves the MMR window), I/O words | SPRU371F ch. 3 |
//! | [`copr`] | TI's hardware extensions (`copr()`): the core's side of the coprocessor beside the D unit | SPRU098; EP 0 992 895 A1 \[R\] |
//! | `harness` (feature `harness`) | `BareBus`: flat stores, log-and-latch I/O, the bare peripherals' port rules; tests only | — |
//! | [`predecode`] | the decoded-bundle cache and its invalidation | speed: a bundle decoded once |
//! | [`exec`] | the context semantics run in: registers, modes, memory, stacks, parallel pairs | SPRU371F §1.7, §4 |
//! | [`unit`](mod@unit) | the semantics, one module per unit, each with its registration point | SPRU374G |
//! | [`cost`] | cycles per instruction class, a parameter table \[S\] | SPRU374G's Cycles columns |
//! | [`icache`] | the Lead3's instruction cache, for time only: what a fetch from cacheable memory costs | US 6,658,578 §14 \[R\] |
//! | [`spin`] | the run-ahead's wait-loop skip: a waiting loop fast-forwarded, its counts advanced exactly | `docs/architecture/machine.md#where-it-lives` |
//! | [`movepass`] | the repeated move: a single repeat of a lone copy or fill made in one loop | run-ahead |
//! | [`nopwait`] | the repeated-NOP wait: a single repeat of a lone `NOP` passed as time, in closed form | run-ahead |
//! | [`pollwait`] | the poll wait: a two-bundle loop testing a port the bus holds steady, passed as time | run-ahead |
//! | [`tripwire`] | the pipeline-visible effects a sequential ISS does not reproduce | SPRU371F |
//! | [`stop`] | stop and report: every unknown is one | — |
//! | [`fault`] | the mutation tests' planted defects; their table and switch only in tests and under the `faults` feature | — |
//! | [`processor`] | `ngfxe-emu-core`'s `Processor` and `RunOn`, the `DebugPort`, the interrupt inputs' bit map | — |
//! | [`state`] | the `lead3` section | `docs/architecture/machine.md#sections` |
//! | [`xlat`] | the surface a translator of the core's code uses: the bundle as the core runs it, the P unit's rules, a block's retirement, the code's epoch | `docs/architecture/processors-and-dsp.md#the-code-translator` |
//! | `trace` (feature `trace`) | LSD1, the instruction trace: a bus that records each step's accesses, the writer, the reader | `docs/formats/lsd1.md` |
//!
//! The Lead3 is not revision 2. Its page model has three main data page pointers (MDP, MDP05, MDP67) where TI's
//! manuals have one high part per pointer, CDP paged by MDP. Its `ST1_55` holds SXMD, CPL, ARMS and INTM at bits 0, 8,
//! 9 and 10, its `ST0_55` TC1 and TC2 at bits 9 and 10 and the overflow flags at 12–15; `ST3_55` bits 0–1 are an idle
//! handshake acknowledged in MMR `0x37`; its C54x aliases protect nothing. The status layout's home is the delta
//! register, `ngfxe-c55x-deltas`. [`Config::lead3`] is the firmware's machine (the default); [`Config::rev2`] is the
//! manuals', for their conformance suites. The decoder is `ngfxe-isa-c55x`'s, and so are the operand codes' pointer
//! modifiers (`unit::ea` re-exports them); the units read only their own register fields' codes.
//!
//! Unknowns stop: an unassigned or undecoded form, an MMR the page model does not declare, an access nothing decodes
//! or a row with no semantics ends the run with a [`StopReport`] naming the pc and the form, never a no-op. I/O ports
//! are the bus's to log and latch; BERR on an undecoded access is a knob ([`Unmapped`]). One access raises the bus
//! error as the chip does and goes on, a word read of an MMR through a soft-dual packet's `Ymem`; the bus is told of
//! each, for the node's log ([`BusError`]). A node may ask the core to go past an instruction whose effect is unknown
//! ([`Lead3::leave_out`]); as built, nothing does.
//!
//! `no_std` + `alloc`; no host access, no global state, no floating point, no `usize` in state.

#![no_std]

extern crate alloc;

pub mod bus;
mod clock;
pub mod config;
mod const_str;
pub mod copr;
pub mod cost;
mod cpu;
pub mod exec;
pub mod facts;
pub mod fault;
#[cfg(any(test, feature = "harness"))]
pub mod harness;
pub mod icache;
pub mod mmr;
pub mod movepass;
pub mod nopwait;
pub mod pollwait;
pub mod predecode;
pub mod processor;
pub mod regs;
pub mod save;
pub mod spin;
pub mod state;
pub mod status;
pub mod stop;
#[cfg(feature = "trace")]
pub mod trace;
pub mod tripwire;
pub mod unit;
pub mod xlat;

pub use crate::bus::{BusFault, C55xBus, Quiet};
pub use crate::clock::Clock;
pub use crate::config::{Config, IntmWindow, PageModel, StatusLayout, Unmapped};
pub use crate::copr::{CoprOp, CoprResult};
pub use crate::cost::{CostClass, CostModel};
pub use crate::cpu::{Boundary, Last, Lead3, Step};
pub use crate::exec::{Core, Ea, Exec};
pub use crate::facts::{CoreFacts, LineFall, MmapHigh, MmrPages, St2High, VectorReturn, VectorSlot};
#[cfg(any(test, feature = "harness"))]
pub use crate::harness::BareBus;
pub use crate::icache::{ICache, ICacheModel};
pub use crate::movepass::MovePasses;
pub use crate::nopwait::{NopWait, NopWaits};
pub use crate::pollwait::{PollWait, PollWaits};
pub use crate::processor::{NMI_LINE, int_line, strobe};
pub use crate::regs::{Regs, StackMode};
pub use crate::save::C55xSave;
pub use crate::spin::Spun;
pub use crate::state::{LEAD3_SECTION, LEAD3_STATE_VERSION};
pub use crate::status::{Mode, Place};
pub use crate::stop::{BusError, LaterForm, Stop, StopReport};
pub use crate::tripwire::{Trip, Tripwires};
pub use crate::unit::p::vector_address;

#[cfg(test)]
mod tests {
    use alloc::format;

    use ngfxe_c55x_deltas::Tag as IsaTag;
    use ngfxe_emu_core::evidence::Tag;

    /// The evidence tag's two copies (`ngfxe_c55x_deltas::Tag`, `ngfxe_emu_core::evidence::Tag`) are one; the matches
    /// have no wildcard, so a tag added to either does not compile here.
    #[test]
    fn the_evidence_tags_two_copies_are_one() {
        let to_emu = |t: IsaTag| match t {
            IsaTag::C => Tag::C,
            IsaTag::D => Tag::D,
            IsaTag::S => Tag::S,
            IsaTag::U => Tag::U,
            IsaTag::R => Tag::R,
        };
        let to_isa = |t: Tag| match t {
            Tag::C => IsaTag::C,
            Tag::D => IsaTag::D,
            Tag::S => IsaTag::S,
            Tag::U => IsaTag::U,
            Tag::R => IsaTag::R,
        };
        for t in [Tag::C, Tag::D, Tag::S, Tag::U, Tag::R] {
            assert_eq!(to_emu(to_isa(t)), t);
            assert_eq!(format!("{:?}", to_isa(t)), t.name(), "the same letter");
        }
    }
}
