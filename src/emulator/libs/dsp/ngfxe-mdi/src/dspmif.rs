// SPDX-License-Identifier: MPL-2.0

//! **DSPMIF's control words**: the MCU's side of the DSP's memory interface is four 16-bit registers, `+0x00..+0x06`
//! of its block. Here are their offsets and the start value; the block itself (base, latches, section) is
//! `ngfxe_ip_upp::dspmif`'s. Names \[C\]: Nokia's block map.

/// `DSP_UPPIdR`, read-only: the UPP's own identification.
pub const UPPID: u32 = 0x00;
/// `DSP_DMIfCtrlR1`: the DSP's start.
pub const CTRL1: u32 = 0x02;
/// `DSP_DMIfCtrlR2`: bank ownership.
pub const CTRL2: u32 = 0x04;
/// `DSP_DMIfCtrlR3`: untouched by every build.
pub const CTRL3: u32 = 0x06;

/// The `DSP_DMIfCtrlR1` value every build writes to start the DSP \[C\].
pub const START: u16 = 0x0AA9;
