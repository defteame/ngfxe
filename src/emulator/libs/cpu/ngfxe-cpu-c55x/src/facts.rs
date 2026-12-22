// SPDX-License-Identifier: MPL-2.0

//! The core's facts ([`CoreFacts`]): architectural facts a Lead3 may hold either way, which neither TI's manuals nor
//! the patents settle and a die's firmware shows. The bus's host states them as a constant of the bus's type
//! ([`crate::C55xBus::CORE`]), fixed when the core is compiled for its bus; no configuration or state holds them.
//! [`CoreFacts::REFERENCE`] is the UPP8M's builds' reading \[S: no code those builds reach tells the two apart\]; a
//! die whose firmware needs the other states its own, with the evidence in its node. The vectors' return may differ
//! between dies that share a bus type, so a bus may answer it per die ([`crate::C55xBus::vector_return`]).
//!
//! | Fact | [`CoreFacts::REFERENCE`] | The other | The evidence for the other \[C:fw: the firmware 05.50 on its two-DSP die's node\] |
//! |---|---|---|---|
//! | [`VectorReturn`]: the return the vector bits `10` keep | slow | fast: in RETA and CFCT | its C-DSP returns from its RAM test through RETA after zeroing its own stacks; its A-DSP's task switch saves and loads RETA. The UPP2M's too: the reset handler of its Series 30 builds copies 16 K words over both stacks inside a call, and returns |
//! | [`VectorSlot`]: a vector's bytes 4–7 | ignored | executed, after the context save | SPRU371F §5.2 asks for NOPs there, which the core would run \[C:doc\]; both DSPs' operating systems put the interrupt's index there (`MOV #k, mmap(@7Fh)` on its A-DSP, `MOV #k, mmap(@4Bh)` on its C-DSP), and their common handlers read it as their table's index (`0x025F6D`, `0x024582`) |
//! | [`MmapHigh`]: an `mmap()` operand at `60h`–`7Fh` | stops (SPRU374G p. 5-237: past the MMRs) | reaches the word of page 0 | its A-DSP's vectors write word `0x7F` by `mmap()` and its handler reads it back the same way |
//! | [`St2High`]: bits 12–14 of MMR `0x4B` (`ST2_55`) as read | as the status layout keeps them | 0 | its C-DSP's handler indexes a 32-entry table with the word its vector wrote there (`0x0C`): read with the layout's bits, `0x700C`, it calls through an empty slot |
//! | [`MmrPages`]: the main data pages whose first 96 words are the MMRs, under the Lead3's page model | every page | the pages below a bound; those from it hold memory there | its A-DSP's decoder, starting the start-up sound, searches its stream from data word `0x630035` on, one word at a time, through words `0x00`–`0x5F` of main data page `0x63` (its flash window, in the node's map), and reads them as the stream. It applies \[S\] to a pointer's operands (`*ARn`, `*CDP`, their lanes), the stacks, a debugger's word and the word after an MMR block's end. A direct (`@k`) or absolute (`*abs16(#k)`, `*(#k23)`) operand keeps the reference reading: a branch on the fact there would change the machine code of a core with the reference facts, and the die's start reaches its idle screen through its pointers |
//! | [`LineFall`]: when the core sees an interrupt input fall | at its next instruction boundary | at once, so an input that falls and rises again between two boundaries makes a second request | its A-DSP's codec handler acknowledges the codec's frame (`0x024871`) and returns to wait for the next. With a frame ending in the step of the acknowledge, the input is high again at the next boundary: a core that looks at boundaries only sees no edge, the request stays pending, no later frame can raise another, and the A-DSP's audio is silent until the next start \[C:run\]. A request's flag is set when the request reaches the CPU (SPRU371F §2.8.2), and nothing there makes it wait for an instruction \[C:doc\]. Nothing in this is that die's own: the reference is a fault of the model, kept only so that the dies on it do not move |

/// The return a die keeps for the Lead3's vector bits `10` ([`crate::StackMode::of_vector_on`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VectorReturn {
    /// The slow return: the return address on the stacks ([`crate::StackMode::DualSlow`]); the reference.
    Slow,
    /// The fast return: the return address in RETA and CFCT ([`crate::StackMode::DualFast`]).
    Fast,
}

/// What an interrupt's entry does with its vector's bytes 4–7 ([`crate::Lead3::boundary`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VectorSlot {
    /// Not run: the handler starts at the vector's target; the reference.
    Ignored,
    /// Run instruction by instruction after the context save, before the handler's first instruction.
    Executed,
}

/// Where an `mmap()` direct operand at `60h`–`7Fh` goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MmapHigh {
    /// The core stops: `mmap()` reaches the MMRs only; the reference.
    Stops,
    /// The data word of page 0 at that address.
    ReachesPage0,
}

/// Bits 12–14 of MMR `0x4B` (`ST2_55`) as a read of it returns them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum St2High {
    /// As the status layout keeps them; the reference.
    Layout,
    /// 0.
    Zero,
}

/// The main data pages whose first 96 words are MMRs under the Lead3's page model ([`crate::exec::Ea::data_on`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MmrPages {
    /// Every main data page ([`crate::mmr`]'s map); the reference.
    Every,
    /// The pages below this one; from it on, those words are memory.
    Below(u8),
}

/// When the core sees an interrupt input fall, which decides whether its next rise is an edge
/// ([`ngfxe_emu_core::Processor::set_irq_inputs`], `crate::unit::p::boundary`). Rises are latched at a boundary either
/// way.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LineFall {
    /// At the next instruction boundary: an input that falls and rises again before it never fell, and its second
    /// request is lost; the reference.
    AtBoundary,
    /// When the node sets the inputs: every fall counts.
    AtOnce,
}

/// The bits [`St2High::Zero`] clears.
pub const ST2_HIGH: u16 = 0x7000;

/// A core's facts, one field per fact.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CoreFacts {
    /// The return the vector bits `10` keep.
    pub vector_return: VectorReturn,
    /// A vector's bytes 4–7.
    pub vector_slot: VectorSlot,
    /// An `mmap()` operand at `60h`–`7Fh`.
    pub mmap_high: MmapHigh,
    /// Bits 12–14 of `ST2_55` as read.
    pub st2_high: St2High,
    /// The MMR pages (not for a direct or absolute operand).
    pub mmr_pages: MmrPages,
    /// When an interrupt input's fall is seen.
    pub line_fall: LineFall,
}

impl CoreFacts {
    /// Every fact as the UPP's builds read it.
    pub const REFERENCE: CoreFacts = CoreFacts {
        vector_return: VectorReturn::Slow,
        vector_slot: VectorSlot::Ignored,
        mmap_high: MmapHigh::Stops,
        st2_high: St2High::Layout,
        mmr_pages: MmrPages::Every,
        line_fall: LineFall::AtBoundary,
    };

    /// Whether every fact is the reference's.
    #[must_use]
    pub const fn is_reference(self) -> bool {
        matches!(self.vector_return, VectorReturn::Slow)
            && matches!(self.vector_slot, VectorSlot::Ignored)
            && matches!(self.mmap_high, MmapHigh::Stops)
            && matches!(self.st2_high, St2High::Layout)
            && matches!(self.mmr_pages, MmrPages::Every)
            && matches!(self.line_fall, LineFall::AtBoundary)
    }
}
