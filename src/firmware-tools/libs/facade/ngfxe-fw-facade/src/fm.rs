// SPDX-License-Identifier: MPL-2.0

//! The FileManager of a die: the PMM geometry located in the die's own MCU span, the first device's pages scanned,
//! records 157/158 read as objects and files ([`filemanager`]); and a die held against a UCP window's content list,
//! file by file and byte for byte ([`compare`]: the factory's check after the content extraction).
//!
//! The contents are private when they came from a data package's content (a factory die) and unit data in a device
//! dump: these functions return bytes and leave the class to the caller's provenance.

use ngfxe_fmt_pm::filemanager::{Comparison, Expected, compare as fm_compare};
use ngfxe_fmt_pm::{Geometry, Space, scan};
use ngfxe_fmt_ppm::{Ppm, fman};
use ngfxe_fw_core::Error;
use ngfxe_fw_mcu::span::mcu_span;

use crate::die::Nor;

/// What [`filemanager`] reads: the PMM's objects and files (`ngfxe-fmt-pm`'s), named here so a program of the tools
/// takes it from the facade.
pub use ngfxe_fmt_pm::FileManager;

/// The FileManager of `die` (a whole NOR image at [`Nor::DCT4`]'s base), read from its first device's PMM pages.
///
/// # Errors
/// [`Error::Mismatch`] when the die's MCU span holds no PMM geometry.
pub fn filemanager(die: &[u8]) -> Result<FileManager, Error> {
    // the die's MCU span: up to the end pointer at `+0xFC` when it points inside the die, else the whole die
    let mcu = mcu_span(die, Nor::DCT4.base).slice(die);
    let g = Geometry::locate(mcu).map_err(|e| Error::Mismatch {
        node: None,
        what: format!("no PMM geometry in the die's MCU: {e}").into(),
    })?;
    let space = Space::flat(Nor::DCT4.base, die);
    let s = scan(&space, &g, 0);
    Ok(FileManager::read(&space, &s))
}

/// `die`'s FileManager held against the content list of the UCP window `ucp`.
///
/// # Errors
/// [`filemanager`]'s; what parsing the window fails with.
pub fn compare(die: &[u8], ucp: &[u8]) -> Result<Comparison, Error> {
    let fm = filemanager(die)?;
    let p = Ppm::parse(ucp).map_err(|e| Error::Mismatch {
        node: None,
        what: format!("the UCP window: {e}").into(),
    })?;
    let entries = fman::entries(&p, ucp);
    let expected: Vec<Expected<'_>> = entries
        .iter()
        .map(|e| Expected {
            path: &e.path,
            name: &e.name,
            folder: e.is_folder(),
            data: ucp.get(e.data.clone()).unwrap_or_default(),
        })
        .collect();
    Ok(fm_compare(&fm, &expected))
}
