// SPDX-License-Identifier: MPL-2.0

//! An LST1 trace of the MCU re-executed, and two traces compared, for the frontends (`ngfxe trace replay|diff`), from
//! the assembly ([`ngfxe_assembly::lst1`]): the ARM core, its byte orders and the SoC's silent windows are the
//! machine's, so a frontend reaches them here, never through the core's crate. The DR4T comparison is
//! `ngfxe-emu-instruments`' `dr4tcmp`, which a frontend uses directly. Both read a trace as `ngfxe-bytes`'
//! `ByteStream`.

pub use ngfxe_assembly::lst1::{Lst1Compare, Lst1Diff, Lst1Rec, ReplayStats, Unreadable, Which, compare, replay};
/// The core's byte order a replay runs in: the descriptors' (BE-32, the DCT-4 MCU's; little-endian).
pub use ngfxe_desc::Endian;
