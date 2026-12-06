// SPDX-License-Identifier: MPL-2.0

//! The RAM ↔ flash translation over the RW record: `__scatterload` copies `size` bytes from flash `src` to RAM `dst`,
//! so the RAM byte `dst + k` was loaded from the flash byte `src + k` (`k < size`). Used by `scatter.rs`.

use ngfxe_fw_mcu::scatter::RwRecord;

/// Whether `ram` lies in `[dst, dst + size)` (written so it cannot overflow).
pub(crate) fn ram_in_range(r: &RwRecord, ram: u32) -> bool {
    ram >= r.dst && ram.wrapping_sub(r.dst) < r.size
}

/// Whether `flash` lies in `[src, src + size)`.
pub(crate) fn flash_in_range(r: &RwRecord, flash: u32) -> bool {
    flash >= r.src && flash.wrapping_sub(r.src) < r.size
}

/// The flash address the RAM byte `ram` was loaded from; `None` outside the region (half-open: `dst + size` is one
/// past the last copied byte and is not translatable).
pub(crate) fn ram_to_flash(r: &RwRecord, ram: u32) -> Option<u32> {
    ram_in_range(r, ram).then(|| r.src.wrapping_add(ram.wrapping_sub(r.dst)))
}

/// The exact inverse, over `[src, src + size)`.
pub(crate) fn flash_to_ram(r: &RwRecord, flash: u32) -> Option<u32> {
    flash_in_range(r, flash).then(|| r.dst.wrapping_add(flash.wrapping_sub(r.src)))
}
