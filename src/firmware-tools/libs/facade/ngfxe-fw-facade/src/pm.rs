// SPDX-License-Identifier: MPL-2.0

//! Permanent memory: a Phoenix `.pm` read (`ngfxe-fmt-pm`, its values held as unit data) and imported into the flat PMM
//! a decrypted MCU image lays out (`ngfxe-fw-write::pmm`), and the virgin PMM. An explicit `.pm` input is the caller's
//! consent to use its values (`pm import`); they reach the flat image and no report.

pub use ngfxe_bytes::endian::Order;
use ngfxe_fmt_pm::PmFile;
use ngfxe_fw_core::{Error, PrivacyPolicy};
pub use ngfxe_fw_write::pmm::{Options as ImportOptions, PmAreas, SwType, VirginIdentity, Written};

/// A parsed `.pm`, with its faults as the reference PM importer lists them.
pub type Pm = PmFile;

/// One of a [`Pm`]'s faults (`malformed`), named here so a program of the tools takes it from the facade.
pub use ngfxe_fmt_pm::pmfile::Fault;

/// Parses a `.pm` (never refuses: a malformed file lists its faults, [`PmFile::is_well_formed`]).
#[must_use]
pub fn read(text: &[u8]) -> Pm {
    PmFile::parse(text)
}

/// The Nokia product code a `.pm` carries (record `4/4`, ASCII to its NUL: `"0510966"`), which chooses the variant a
/// factory lays. An explicit `.pm` input is the caller's consent to read it; a value that is not digits is none.
#[must_use]
pub fn product_code(pm: &Pm) -> Option<String> {
    let v = pm
        .get(4, 4)?
        .value(&PrivacyPolicy::reveal_unit_data_everywhere(), None)
        .ok()?;
    let code: Vec<u8> = v.iter().copied().take_while(|b| *b != 0).collect();
    (!code.is_empty() && code.iter().all(u8::is_ascii_digit)).then(|| String::from_utf8_lossy(&code).into_owned())
}

/// A `.pm`'s areas as the PMM writer takes them: area → sub-index → bytes (the explicit input is the caller's consent;
/// the values go into the flat image only).
///
/// # Errors
/// A value the privacy policy does not reveal (none, under the consent).
pub fn areas(pm: &Pm) -> Result<PmAreas<'_>, Error> {
    let all = PrivacyPolicy::reveal_unit_data_everywhere();
    let mut areas = PmAreas::new();
    for rec in pm.records() {
        areas
            .entry(rec.area)
            .or_default()
            .insert(rec.sub, rec.value(&all, None)?);
    }
    Ok(areas)
}

fn refusal(e: &ngfxe_fw_write::pmm::PmmRefusal) -> Error {
    Error::Mismatch {
        node: None,
        what: e.to_string().into(),
    }
}

/// Imports `pm` into the flat PMM of the decrypted MCU image `mcu`.
///
/// # Errors
/// [`Error::Mismatch`] for a malformed `.pm` (its first fault) or the writer's refusal (a record the image's
/// directory does not declare, a quota, no PMM geometry in the image), in the reference PM importer's words.
pub fn import(mcu: &[u8], pm: &Pm, opts: &ImportOptions) -> Result<Written, Error> {
    if let Some(m) = pm.malformed_message() {
        return Err(Error::Mismatch {
            node: None,
            what: m.into(),
        });
    }
    ngfxe_fw_write::pmm::import_pm(mcu, &areas(pm)?, opts).map_err(|e| refusal(&e))
}

/// The virgin PMM of `mcu`: the page table formatted, the synthetic identity written.
///
/// # Errors
/// The writer's refusal, as for [`import`].
pub fn virgin(mcu: &[u8], id: &VirginIdentity, opts: &ImportOptions) -> Result<Written, Error> {
    ngfxe_fw_write::pmm::virgin(mcu, id, opts).map_err(|e| refusal(&e))
}

/// What [`write_again`] did, the writer's own.
pub use ngfxe_fw_write::again::Again;

/// Writes `payload` as record `id`/`sub` again on `die`, a die whose phone has run (from the flash base, its MCU first):
/// the new copy at the free end of a page of the record's category, the old one retired, as the phone itself leaves
/// it (`ngfxe-fw-write`'s `again`). The geometry is the die's own MCU's, its numbers and the store's in `order`, the
/// phone's byte order.
///
/// # Errors
/// [`Error::Mismatch`]: no PMM geometry in the die's MCU, or the writer's refusal (the id not in the directory, the record
/// half written, no room, bytes not erased), in its words.
pub fn write_again(die: &mut [u8], order: Order, rec: (u16, u16), payload: &[u8]) -> Result<Again, Error> {
    let mismatch = |what: String| Error::Mismatch {
        node: None,
        what: what.into(),
    };
    let geom = {
        let mcu = match order {
            Order::Big => ngfxe_fw_mcu::image_facts(die).mcu(die),
            Order::Little => little_endian_mcu(die),
        };
        ngfxe_fw_mcu::pmdir::PmmGeometry::from_image_in(order, mcu).map_err(|e| mismatch(e.to_string()))?
    };
    ngfxe_fw_write::again::write_again(die, ngfxe_fw_mcu::pmdir::link_base(order), &geom, rec, payload)
        .map_err(|e| mismatch(e.to_string()))
}

/// The MCU software of `die`, a little-endian phone's: up to its header's window's end, all of it where the header names
/// none.
fn little_endian_mcu(die: &[u8]) -> &[u8] {
    ngfxe_fw_mcu::tiku::header::parse(die)
        .window
        .and_then(|[_, end]| usize::try_from(end).ok())
        .and_then(|end| die.get(..end))
        .unwrap_or(die)
}

/// Writes `payload` as record `id`/`sub` again on `die` (from the flash base) in the older store, whose pages open with
/// `PMMCAT` (the 2300's, the 1600's, the 8310's), inside the permanent memory's area `area` (first and last address,
/// the area the flashing erases) and nowhere else: the new copy at the free end of the old copy's page, the old one
/// retired, as the phone itself leaves it (`ngfxe-fw-write`'s `pmmcat`). What lies above the store is never read or
/// written.
///
/// # Errors
/// [`Error::Mismatch`]: the writer's refusal (the area not a store of this form, the record half written or with no live
/// copy, another length, no room), in its words.
pub fn write_again_pmmcat(die: &mut [u8], area: (u32, u32), rec: (u16, u16), payload: &[u8]) -> Result<Again, Error> {
    ngfxe_fw_write::pmmcat::write_again(die, ngfxe_fw_mcu::DCT4_LINK_BASE, area, rec, payload).map_err(|e| {
        Error::Mismatch {
            node: None,
            what: e.to_string().into(),
        }
    })
}
