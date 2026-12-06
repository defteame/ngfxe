// SPDX-License-Identifier: MPL-2.0

//! A 32-bit register's lanes, little-endian: what an access narrower than a word reads of a register and writes into
//! it \[S: the firmware reaches these blocks with word accesses alone\]. The blocks of 32-bit registers share them.

use ngfxe_emu_core::{Access, Width};

/// The lanes an access of `a`'s width at `a.off` reads of the register's value `v`.
pub(crate) const fn lanes(v: u32, a: &Access) -> u32 {
    peek_lanes(v, a.off, a.width)
}

/// The lanes a debugger's read of width `w` at `off` reads of the register's value `v`.
pub(crate) const fn peek_lanes(v: u32, off: u32, w: Width) -> u32 {
    (v >> ((off & 3) * 8)) & w.value_mask()
}

/// `old` with the lanes of an access of `a`'s width at `a.off` replaced by `v`'s low bytes.
pub(crate) const fn merge(old: u32, a: &Access, v: u32) -> u32 {
    let shift = (a.off & 3) * 8;
    let m = a.width.value_mask();
    (old & !(m << shift)) | ((v & m) << shift)
}
