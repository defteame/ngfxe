// SPDX-License-Identifier: MPL-2.0

//! The API RAM: the MDI's memory, which the MCU and the DSP share, at the place the die's descriptor gives it (its
//! `api_ram`: MCU `0x0C100000`, the DSP's data word `0x6000`, a 4 KiB page), the SoC table's `API` row.
//!
//! The store keeps the DSP's order, each data word most significant byte first, so the MDI's codec (`ngfxe-mdi`, its
//! big-endian cells under a fold mask) and the DSP's view read it as they do on the UPP's boards. The MCU reaches it
//! through [`ApiWindow`]: MCU halfword `2w` is the DSP's word `0x6000 + w`, in address order, as TIKU's node reaches its
//! API RAMs \[C:fw: the cellular software reads and writes the MDI's cursor cells with plain halfword accesses at its
//! descriptor's places (`hw_mdi_m2d_space`, `0x5299DE78` on 4.0421.4), the m2d head its own at `+0x3E8`, and the DSP's
//! code writes the m2d tail and the d2m head at data words `0x61F5` and `0x61F6` and only reads `0x61F4` and `0x61F7`;
//! D: only that order gives each master its own cursors\]. A crossed window (`Order::Be32`, the DSP memory window's
//! lanes) would give the MCU's m2d head to the DSP's m2d tail.
//!
//! Its bytes are saved in a section of their own ([`SECTION`]): the MCU reaches the store through a device, which the
//! MCU's `space` section does not save.

use ngfxe_emu_core::{StoreId, Width};
use ngfxe_emu_state::{Visit, Visitor};

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The section's leaf (`wd2.api`): the store's bytes.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("api", STATE_VERSION);

/// The MCU's window onto the API RAM: MCU byte `x` is store byte `x ^ 1`, so MCU halfword `2w` is the DSP's word `w`.
#[derive(Copy, Clone, Debug)]
pub struct ApiWindow;

impl ApiWindow {
    /// Reads `width` bytes at MCU byte `off` of store bytes `s`, least significant first; a byte past the store reads
    /// 0.
    #[must_use]
    pub fn read(s: &[u8], off: u32, width: Width) -> u32 {
        (0..u32::from(width.bytes())).fold(0, |v, i| {
            let b = s.get((off.wrapping_add(i) ^ 1) as usize).copied().unwrap_or(0);
            v | u32::from(b) << (8 * i)
        })
    }

    /// Writes the low `width` bytes of `value` at MCU byte `off` of store bytes `s`; a byte past the store is dropped.
    pub fn write(s: &mut [u8], off: u32, width: Width, value: u32) {
        for i in 0..u32::from(width.bytes()) {
            if let Some(b) = s.get_mut((off.wrapping_add(i) ^ 1) as usize) {
                *b = (value >> (8 * i)) as u8;
            }
        }
    }
}

/// The section: the store's bytes.
pub struct ApiSection<'a> {
    /// The API RAM's store.
    pub store: StoreId,
    /// The node's stores.
    pub stores: &'a mut ngfxe_emu_bus::Stores,
}

impl Visit for ApiSection<'_> {
    fn visit(&mut self, v: &mut dyn Visitor) {
        let bytes = self.stores.bytes_mut(self.store);
        let n = bytes.len() as u32;
        v.field("api->bytes");
        v.bytes(bytes);
        if v.loading() && v.ok() {
            self.stores.mark_dirty(self.store, 0, n);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// MCU halfword `2w` is the DSP's word `w`, most significant byte first in the store: the cellular software's m2d
    /// head at `+0x3E8` is the DSP's word `0x61F4`, which the DSP only reads, and its m2d tail at `+0x3EA` the DSP's
    /// `0x61F5`; a word access covers two DSP words, the lower first.
    #[test]
    fn mcu_halfwords_are_dsp_words_in_address_order() {
        let mut s = alloc::vec![0u8; 0x1000];
        ApiWindow::write(&mut s, 0x3E8, Width::W16, 0x1234);
        ApiWindow::write(&mut s, 0x3EA, Width::W16, 0x00AB);
        assert_eq!(&s[0x3E8..0x3EC], [0x12, 0x34, 0x00, 0xAB]);
        assert_eq!(ngfxe_mdi_cell(&s, 0x3E8), 0x1234, "the DSP's word 0x61F4");
        assert_eq!(ApiWindow::read(&s, 0x3E8, Width::W32), 0x00AB_1234);
        assert_eq!(ApiWindow::read(&s, 0x3E9, Width::W8), 0x12);
        ApiWindow::write(&mut s, 0xFFF, Width::W16, 0xFFFF);
        assert_eq!(s[0xFFE], 0xFF, "the last byte kept, the one past the store dropped");
        assert_eq!(ApiWindow::read(&s, 0x1000, Width::W16), 0);
    }

    /// A big-endian cell, as the MDI's codec reads one.
    fn ngfxe_mdi_cell(s: &[u8], off: usize) -> u16 {
        u16::from_be_bytes([s[off], s[off + 1]])
    }
}
