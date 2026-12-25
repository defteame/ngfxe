// SPDX-License-Identifier: MPL-2.0

//! Where an image's parts are: the MCU software, the language window, the permanent memory's pages and the sector store,
//! each found through the firmware in the image itself. A little-endian phone's (the 6230's) is linked at 0, and its sector
//! store is in its NAND, which lies after the NOR in the image.

use core::ops::Range;

use ngfxe_fmt_cnt::BLOCK;
use ngfxe_fmt_pm::geometry::Form;
use ngfxe_fmt_pm::{Geometry, GeometryError, Space};
use ngfxe_fmt_ppm::Ppm;
use ngfxe_fw_mcu::DCT4_LINK_BASE;
use ngfxe_fw_mcu::header::McuHeader;
use ngfxe_fw_mcu::span::mcu_span;
use ngfxe_fw_mcu::tiku::header::{marked, parse};

/// The offset of flash address `addr` in a big-endian image.
fn offset(addr: u32) -> Option<usize> {
    usize::try_from(addr.checked_sub(DCT4_LINK_BASE)?).ok()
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
    /// The NAND, where the image goes on past its NOR: the permanent memory's pages are the NOR's last.
    pub nand: Option<Range<usize>>,
    /// The flash address of the image's first byte.
    pub base: u32,
}

impl Layout {
    /// The parts of `image`, a phone's NOR of either byte order, and after it its NAND where it has one.
    ///
    /// # Errors
    /// [`GeometryError`] when no firmware in it names the permanent memory's pages.
    pub fn find(image: &[u8]) -> Result<Layout, GeometryError> {
        if marked(image) {
            Layout::little(image)
        } else {
            Layout::of(image)
        }
    }

    /// The parts of `image`, a little-endian one: its MCU software ends with its header's window.
    fn little(image: &[u8]) -> Result<Layout, GeometryError> {
        let end = parse(image).window.and_then(|[_, end]| usize::try_from(end).ok());
        let mcu = 0..end.map_or(image.len(), |e| e.min(image.len()));
        let geometry = Geometry::locate_as(Form::LITTLE, image.get(mcu.clone()).unwrap_or_default())?;
        let pages = geometry.device(0).into_iter();
        let nor = pages.filter_map(|p| usize::try_from(p.addr.checked_add(p.sector)?).ok());
        let nand = nor.max().filter(|end| *end < image.len()).map(|end| end..image.len());
        // the pack is in the first block past the software
        let window = mcu
            .end
            .checked_next_multiple_of(BLOCK)
            .and_then(|at| Some(at..at.checked_add(Ppm::parse(image.get(at..)?).ok()?.len()?)?));
        Ok(Layout {
            mcu,
            window,
            geometry,
            sectors: None,
            nand,
            base: 0,
        })
    }

    /// The parts of a NAND of `len` bytes without its NOR.
    pub(crate) const fn nand_alone(len: usize) -> Layout {
        Layout {
            mcu: 0..0,
            window: None,
            geometry: Geometry::none(Form::LITTLE),
            sectors: None,
            nand: Some(0..len),
            base: 0,
        }
    }

    /// The parts of a Series 60 phone's image of `len` bytes: none of those here, as its files are on drives.
    pub(crate) const fn of_drives(len: usize) -> Layout {
        Layout {
            mcu: 0..len,
            window: None,
            geometry: Geometry::none(Form::LITTLE),
            sectors: None,
            nand: None,
            base: 0,
        }
    }

    /// Whether `image` is a little-endian phone's, whose Gallery is in a NAND.
    #[must_use]
    pub fn little_endian(image: &[u8]) -> bool {
        marked(image)
    }

    /// The flash of `image`, the one this is the layout of.
    #[must_use]
    pub fn space<'a>(&self, image: &'a [u8]) -> Space<'a> {
        Space::of(self.geometry.form.order, self.base, image)
    }

    /// The image range of `len` bytes at flash address `addr`.
    pub(crate) fn range(&self, addr: u32, len: u32) -> Option<Range<usize>> {
        let at = usize::try_from(addr.checked_sub(self.base)?).ok()?;
        Some(at..at.checked_add(usize::try_from(len).ok()?)?)
    }

    /// The parts of `nor`, a whole big-endian NOR image.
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
            nand: None,
            base: DCT4_LINK_BASE,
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
