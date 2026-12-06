// SPDX-License-Identifier: MPL-2.0

//! TIKU's revision of DSPMIF: a DSP held by its interface's hold bits. TIKU has one interface per DSP (the C-DSP's and
//! the A-DSP's), each the UPP's block. The hold is a rule beside the block, never inside it, so the UPP's DSPMIF has no
//! field or branch for TIKU, and its layout and code are the 6220's.
//!
//! The start \[C:run: 05.50 on the TIKU node\]: at each cold start the MCU parks each DSP and hands its memory over
//! (`DMIFCR1`), loads it, and releases it by writing `DMIFCR2` without its hold bits ([`HOLD_BITS`]), the start
//! routine's last store. So a DSP is held while its `DMIFCR2` carries any hold bit ([`held`]) \[D, S: no write of the
//! boot tells a per-bit level from a pair rule; the plain level is taken\]. The die's reset holds it
//! ([`hold_at_reset`]).

use super::{CTRL2, DspMif};

/// `DMIFCR2`'s hold bits: bits 1, 3, 5, 7 and 9, which both parks carry (`0xF2AA`, `0x06AA`) and both releases clear
/// (`0xD014`, `0x0400`) \[C:run; D\].
pub const HOLD_BITS: u16 = 0x02AA;

/// Whether DSP interface `m`'s latched `DMIFCR2` holds its DSP.
#[must_use]
pub const fn held(m: &DspMif) -> bool {
    m.ctrl2() & HOLD_BITS != 0
}

/// What the die's reset leaves in a DSP interface: its hold bits set, the DSP held until the MCU's release \[S: the
/// UPP's hold from reset until the start; the boot parks both before it reads either\].
pub fn hold_at_reset(m: &mut DspMif) {
    m.reg[CTRL2 as usize >> 1] |= HOLD_BITS;
}
