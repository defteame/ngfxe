// SPDX-License-Identifier: MPL-2.0

//! The core's facts ([`CoreFacts`]): architectural facts a Lead3 may hold either way, which neither TI's manuals nor
//! the patents settle and a die's firmware shows. The bus's host states them as a constant of the bus's type
//! ([`crate::C55xBus::CORE`]), fixed when the core is compiled for its bus; no configuration or state holds them.
//! [`CoreFacts::REFERENCE`] is the UPP's builds' reading \[S: no code the UPP's builds reach tells the two apart\]; a
//! die whose firmware needs the other states its own, with the evidence in its node.
//!
//! | Fact | [`CoreFacts::REFERENCE`] | The other | The evidence for the other \[C:fw: the firmware 05.50 on its two-DSP die's node\] |
//! |---|---|---|---|
//! | [`VectorReturn`]: the return the vector bits `10` keep | slow | fast: in RETA and CFCT | its C-DSP returns from its RAM test through RETA after zeroing its own stacks; its A-DSP's task switch saves and loads RETA |
//! | [`VectorSlot`]: a vector's bytes 4–7 | ignored | executed, after the context save | SPRU371F §5.2 asks for NOPs there, which the core would run \[C:doc\]; both DSPs' operating systems put the interrupt's index there (`MOV #k, mmap(@7Fh)` on its A-DSP, `MOV #k, mmap(@4Bh)` on its C-DSP), and their common handlers read it as their table's index (`0x025F6D`, `0x024582`) |
//! | [`MmapHigh`]: an `mmap()` operand at `60h`–`7Fh` | stops (SPRU374G p. 5-237: past the MMRs) | reaches the word of page 0 | its A-DSP's vectors write word `0x7F` by `mmap()` and its handler reads it back the same way |
//! | [`St2High`]: bits 12–14 of MMR `0x4B` (`ST2_55`) as read | as the status layout keeps them | 0 | its C-DSP's handler indexes a 32-entry table with the word its vector wrote there (`0x0C`): read with the layout's bits, `0x700C`, it calls through an empty slot |
//! | [`MmrPages`]: the main data pages whose first 96 words are the MMRs, under the Lead3's page model | every page | the pages below a bound; those from it hold memory there | its A-DSP's decoder, starting the start-up sound, searches its stream from data word `0x630035` on, one word at a time, through words `0x00`–`0x5F` of main data page `0x63` (its flash window, in the node's map), and reads them as the stream. It applies \[S\] to a pointer's operands (`*ARn`, `*CDP`, their lanes), the stacks, a debugger's word and the word after an MMR block's end. A direct (`@k`) or absolute (`*abs16(#k)`, `*(#k23)`) operand keeps the reference reading: a branch on the fact there would change the machine code of a core with the reference facts, and the die's start reaches its idle screen through its pointers |
//! | [`CircularZero`]: a pointer used and not moved in a circular buffer of zero words | stops (SPRU371F §6.11.2: undefined) | the buffer's start plus the pointer, as the address formula reads with no index bit | its A-DSP's speech filter, as a call is answered, reads `*AR7` (`0x29`) under the circular qualifier with `BK47` never written (`MACR.CR *AR7, *CDP+` at `0x820F17`), the other operands' buffers set just before; a pointer moved there would stop the core still |

/// What a pointer used and not moved addresses in a circular buffer of zero words ([`crate::unit::ea`]'s circular
/// stage).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CircularZero {
    /// The core stops: SPRU371F §6.11.2 asks for the buffer size register to be initialised first; the reference.
    Stops,
    /// The buffer's start plus the pointer, as the address formula reads with no index bit (the pointer's low N bits
    /// are its index, N the smallest with 2^N above the size: US 6,363,470 \[R\]). A pointer moved in such a buffer still
    /// stops the core.
    Linear,
}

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
    /// A pointer used and not moved in a circular buffer of zero words.
    pub circular_zero: CircularZero,
}

impl CoreFacts {
    /// Every fact as the UPP's builds read it.
    pub const REFERENCE: CoreFacts = CoreFacts {
        vector_return: VectorReturn::Slow,
        vector_slot: VectorSlot::Ignored,
        mmap_high: MmapHigh::Stops,
        st2_high: St2High::Layout,
        mmr_pages: MmrPages::Every,
        circular_zero: CircularZero::Stops,
    };

    /// Whether every fact is the reference's.
    #[must_use]
    pub const fn is_reference(self) -> bool {
        matches!(self.vector_return, VectorReturn::Slow)
            && matches!(self.vector_slot, VectorSlot::Ignored)
            && matches!(self.mmap_high, MmapHigh::Stops)
            && matches!(self.st2_high, St2High::Layout)
            && matches!(self.mmr_pages, MmrPages::Every)
            && matches!(self.circular_zero, CircularZero::Stops)
    }
}
