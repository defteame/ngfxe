// SPDX-License-Identifier: MPL-2.0

//! The parts only the descriptor sketches fit (feature `sketches`): the later families' dies, companions and memories,
//! grouped by the die family whose sketch first needed them. A family's bring-up moves its literals to the modules of
//! their part kinds (`nor`, `ram`, `uem` …).
//!
//! Unknown and contested values are first-class. The evidence cites the hardware matrix by the row's main ASIC code (a
//! Nokia parts list read and paged per row) and the family survey. The DCT-3 parts ([`mad`]) are read from the product
//! catalog's folders, never from a GPL emulator.

use ngfxe_desc::{Fact, NorTiming};

pub mod mad;
pub mod omap1;
pub mod rap;
pub mod upp;
pub mod wd2;

/// The program and erase times of a NOR die whose datasheet nobody has read, shared by every sketch NOR. The model
/// needs them (zero is not neutral), so a machine built on a sketch refuses until they are known.
pub static TIMING_UNREAD: NorTiming = NorTiming {
    program_ns: Fact::Unknown("no datasheet of the die is read"),
    erase_us: Fact::Unknown("no datasheet of the die is read"),
    erase_small_us: Fact::Unknown("no datasheet of the die is read"),
    suspend_ns: Fact::Unknown("no datasheet of the die is read"),
};
