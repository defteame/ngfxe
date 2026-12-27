// SPDX-License-Identifier: MPL-2.0

//! A little-endian 32-bit register's byte lanes: what an access narrower than a word reads of a register and writes
//! into it. For a block whose registers take every width; one that takes its registers' own width alone needs none.

use ngfxe_emu_core::{Access, Width};

/// The lanes an access of `a`'s width at `a.off` reads of the register's value `v`.
#[must_use]
pub const fn read(v: u32, a: &Access) -> u32 {
    peek(v, a.off, a.width)
}

/// The lanes a debugger's read of width `w` at `off` reads of the register's value `v`.
#[must_use]
pub const fn peek(v: u32, off: u32, w: Width) -> u32 {
    (v >> ((off & 3) * 8)) & w.value_mask()
}

/// `old` with the lanes of an access of `a`'s width at `a.off` replaced by `v`'s low bytes.
#[must_use]
pub const fn merge(old: u32, a: &Access, v: u32) -> u32 {
    let shift = (a.off & 3) * 8;
    let m = a.width.value_mask();
    (old & !(m << shift)) | ((v & m) << shift)
}

#[cfg(test)]
mod tests {
    use ngfxe_emu_core::{AccessCtx, AccessKind, AddrSpace, Time};

    use super::*;

    #[test]
    fn an_access_reaches_its_own_lanes() {
        let at = |off, w| {
            Access::new(
                &AccessCtx::harness(Time::ZERO),
                AddrSpace::Data,
                off,
                w,
                AccessKind::Write,
            )
        };
        let v = 0x4433_2211;
        assert_eq!(read(v, &at(0x10, Width::W32)), v);
        assert_eq!(read(v, &at(0x12, Width::W16)), 0x4433);
        assert_eq!(peek(v, 0x13, Width::W8), 0x44);
        assert_eq!(merge(v, &at(0x11, Width::W8), 0xFFFF_FFAB), 0x4433_AB11);
        assert_eq!(merge(v, &at(0x12, Width::W16), 0x1234_5678), 0x5678_2211);
        assert_eq!(merge(v, &at(0x10, Width::W32), 7), 7);
    }
}
