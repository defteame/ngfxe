// SPDX-License-Identifier: MPL-2.0

//! The entry point, decoded, never a constant.
//!
//! The rule, \[C\] in 30/30 images: flash `0x01000100` holds a big-endian always-condition ARM `B`, and
//! `target = 0x01000108 + (sign_extend24(w) << 2)`. The target takes eight distinct values across the corpus's twelve
//! product types (35 across the archive): RH-30 carries RH-20's die and enters at `0x0107C000`, so the address is an
//! artefact of where the DSP blob ends in that build, not a property of the silicon. It is also the cheapest ciphertext
//! detector: in an encrypted image word `0x100` is not a branch and the decode fails cleanly.

/// Where the branch word lives and what the PC is when it executes: platform properties (TIKU enters at
/// `0x00000200` with flash at 0), not DCT-4 constants.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EntryRule {
    /// The address of the branch word (DCT-4: `0x01000100`).
    pub branch_at: u32,
    /// The PC when it executes, `branch_at + 8` on ARM (DCT-4: `0x01000108`).
    pub pc_at_branch: u32,
}

impl EntryRule {
    /// The DCT-4 rule.
    pub const DCT4: EntryRule = EntryRule {
        branch_at: 0x0100_0100,
        pc_at_branch: 0x0100_0108,
    };
}

/// Why no entry was decoded (each with its result code).
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum EntryError {
    /// The rule's branch lies below the flash base (`ERR_INVAL`).
    #[error("the entry branch lies below the flash base")]
    BelowBase,
    /// The image ends before the branch word (`ERR_FORMAT`).
    #[error("the image ends before the entry branch")]
    Short,
    /// The word is not an always-condition ARM `B`, as in ciphertext (`ERR_FORMAT`).
    #[error("the entry word {word:#010X} is not an always-condition ARM B")]
    NotBranch {
        /// The word read.
        word: u32,
    },
}

/// The raw branch word, big-endian from the image loaded at `flash_base`.
///
/// # Errors
/// [`EntryError::BelowBase`] or [`EntryError::Short`].
pub fn entry_word(image: &[u8], flash_base: u32, rule: EntryRule) -> Result<u32, EntryError> {
    let off = rule.branch_at.checked_sub(flash_base).ok_or(EntryError::BelowBase)?;
    let off = usize::try_from(off).map_err(|_| EntryError::Short)?;
    ngfxe_bytes::endian::be_u32(image, off).ok_or(EntryError::Short)
}

/// The entry target decoded from `image` loaded at `flash_base`.
///
/// # Errors
/// As [`entry_word`], and [`EntryError::NotBranch`] when the word's top byte is not `0xEA`.
pub fn entry_decode(image: &[u8], flash_base: u32, rule: EntryRule) -> Result<u32, EntryError> {
    let w = entry_word(image, flash_base, rule)?;
    decode_branch(w, rule.pc_at_branch).ok_or(EntryError::NotBranch { word: w })
}

/// The target of the always-condition ARM `B` `w` executed with PC `pc`: `pc + (sign_extend24(w) << 2)` in 32-bit
/// arithmetic; `None` when `w >> 24 != 0xEA` (the ARM instruction set's decode, [`ngfxe_isa_arm::b_always_target`]).
#[must_use]
pub const fn decode_branch(w: u32, pc: u32) -> Option<u32> {
    ngfxe_isa_arm::b_always_target(w, pc)
}
