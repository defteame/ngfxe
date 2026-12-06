// SPDX-License-Identifier: MPL-2.0

//! TIKU's revision of the RHEA bridge: `RHEA_ISTR` follows `RHEA_ICR`, showing at once the domains the idle
//! configuration selects \[S: TI's shows ICR's domains once idle; 05.50's A-DSP turns its instruction cache off and on
//! by writing ICR's cache domain, executing `IDLE` and waiting for ISTR's same bit to follow, set then clear
//! (`0x020256`–`0x02028E`) \[C:fw\]; the UPP's firmware never reads ISTR\].
//!
//! [`write()`] applies the rule outside the UPP's [`Rhea`], which has no field or branch for TIKU, so the UPP's
//! `lead3.rhea` bytes stay the 6220's.

use ngfxe_emu_bus::Device;
use ngfxe_emu_core::{Access, Effects};

use super::{ICR, ISTR, Rhea};

/// A write of a TIKU DSP's RHEA bridge: the UPP's latch ([`Rhea`]'s write), then, for a write of `RHEA_ICR`,
/// `RHEA_ISTR` set to the idle configuration.
pub fn write(r: &mut Rhea, a: &Access, value: u32, fx: &mut Effects) {
    Device::write(r, a, value, fx);
    if a.off & !1 == ICR {
        let i = (ISTR >> 1) as usize;
        r.reg[i] = r.icr();
    }
}
