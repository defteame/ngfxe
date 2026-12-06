// SPDX-License-Identifier: MPL-2.0

//! TIKU's revision of the codec interface: `UIFCSTR` bit 0 reads set while the interface runs, a frame's words ready at
//! each `HW_AudioInt` \[C:fw: 05.50's A-DSP vector 4 handler (`0x024896`) moves a frame only while it reads set; S: set
//! while the interface runs\]. [`read`] applies it on top of the UPP's [`UifCodec`], which has no TIKU field or branch;
//! a peek stays the UPP's, without the bit.

use ngfxe_emu_core::{Access, MasterId};

use super::{CSTR, UifCodec};

/// `UIFCSTR`'s bit 0 on TIKU: a frame's words ready while the codec interface runs.
pub const CSTR_READY: u32 = 1;

/// A read of the codec interface's register at `a.off` on TIKU (`dsp` the reading DSP's master): the UPP's
/// ([`UifCodec::read`]), with [`CSTR_READY`] set in `UIFCSTR` while the interface runs.
pub fn read(c: &mut UifCodec, a: &Access, dsp: MasterId) -> u32 {
    let v = c.read(a, dsp);
    if a.off & !1 == CSTR && c.due() != u64::MAX {
        v | CSTR_READY
    } else {
        v
    }
}
