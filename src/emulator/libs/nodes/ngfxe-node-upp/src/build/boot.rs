// SPDX-License-Identifier: MPL-2.0

//! [`boot_state`]: where the node starts, the die's boot contract read off the laid media.

use super::*;

/// The boot state the die's rule reads off `media`'s NOR ([`crate::surface::NOR`]) on the board `bf` describes, for
/// [`crate::UppBuilder`]. The UPP8M's boot ROM enters the flash at its reset branch (`UppRevFacts::entry`: the
/// always-condition ARM `B` at [`BoardFacts::entry_branch_at`], executed with the PC at
/// [`BoardFacts::entry_pc_at_branch`]); the CPU starts at that branch's target, decoded from the NOR, never a constant.
/// A word there that is no such branch is not decoded: the CPU starts at the reset branch itself, where the boot ROM
/// enters the flash (\[S\]: the descriptor's fact; what the boot ROM does then is \[U\]). Only blank media start so (a
/// blank die's `0xFFFFFFFF`, `boards_assemble`): an image whose reset branch is no branch (an encrypted one) is refused
/// by its opener before any machine is built (`ngfxe-emu-session::open::dct4`, exit status 3). A NOR not laid gives no
/// word (0), and the node refuses it at its build.
#[must_use]
pub fn boot_state(bf: &BoardFacts, media: &LaidMedia) -> BootState {
    let at = bf.entry_branch_at;
    let word = media.get(crate::surface::NOR).and_then(|nor| {
        let off = usize::try_from(at.checked_sub(bf.flash_base)?).ok()?;
        let w = nor.get(off..off.checked_add(4)?)?;
        Some(u32::from_be_bytes([w[0], w[1], w[2], w[3]]))
    });
    BootState {
        entry: word
            .and_then(|w| ngfxe_isa_arm::b_always_target(w, bf.entry_pc_at_branch))
            .unwrap_or(at),
        word: word.unwrap_or(0),
    }
}
