// SPDX-License-Identifier: MPL-2.0

//! Where an image's parts are: the MCU software, the language window, the permanent memory's pages and the sector store,
//! each found through the firmware in the image itself.

use core::ops::Range;

use ngfxe_fmt_cnt::BLOCK;
use ngfxe_fmt_pm::{Geometry, GeometryError};
use ngfxe_fmt_ppm::Ppm;
use ngfxe_fw_mcu::DCT4_LINK_BASE;
use ngfxe_fw_mcu::header::McuHeader;
use ngfxe_fw_mcu::span::mcu_span;

/// The offset of flash address `addr` in an image.
pub(crate) fn offset(addr: u32) -> Option<usize> {
    usize::try_from(addr.checked_sub(DCT4_LINK_BASE)?).ok()
}

/// The image range of `len` bytes at flash address `addr`.
pub(crate) fn range(addr: u32, len: u32) -> Option<Range<usize>> {
    let at = offset(addr)?;
    Some(at..at.checked_add(usize::try_from(len).ok()?)?)
}

/// An image's parts, as ranges of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    /// The MCU software.
    pub mcu: Range<usize>,
    /// The language pack's or the content pack's window, when one is at the address the MCU's header names.
    pub window: Option<Range<usize>>,
    /// The permanent memory's pages and record types, from the tables in the MCU.
    pub geometry: Geometry,
    /// The area of a sector store, from its first block to the permanent memory: the 3220's. A store in use takes blocks
    /// past its last one.
    pub sectors: Option<Range<usize>>,
}

impl Layout {
    /// The parts of `nor`, a whole NOR image.
    ///
    /// # Errors
    /// [`GeometryError`] when no firmware in it names the permanent memory's pages.
    pub fn of(nor: &[u8]) -> Result<Layout, GeometryError> {
        let mcu = 0..mcu_span(nor, DCT4_LINK_BASE).slice(nor).len();
        let geometry = Geometry::locate(nor.get(mcu.clone()).unwrap_or_default())?;
        let window = window(nor);
        let from = window.as_ref().map_or(mcu.end, |w| w.end);
        let sectors = geometry
            .device(0)
            .iter()
            .filter_map(|p| offset(p.addr))
            .min()
            .and_then(|pages| sectors(nor, from, pages));
        Ok(Layout {
            mcu,
            window,
            geometry,
            sectors,
        })
    }
}

/// The window of `nor`: at the address its MCU's header names.
fn window(nor: &[u8]) -> Option<Range<usize>> {
    let at = offset(McuHeader::parse(nor)?.ppm_base())?;
    let len = Ppm::parse(nor.get(at..)?).ok()?.len()?;
    Some(at..at.checked_add(len)?)
}

/// The area of a sector store in `nor` between `from` and `to`, from its first block.
fn sectors(nor: &[u8], from: usize, to: usize) -> Option<Range<usize>> {
    let first = (from.checked_next_multiple_of(BLOCK)?..to)
        .step_by(BLOCK)
        .find(|at| nor.get(*at..).is_some_and(ngfxe_fmt_cnt::is_block))?;
    Some(first..to)
}
