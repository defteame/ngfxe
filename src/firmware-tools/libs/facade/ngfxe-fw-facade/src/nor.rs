// SPDX-License-Identifier: MPL-2.0

//! A phone's NOR as read off the chip: the MCU in the stored form its installer's records give it, which the phone
//! unscrambles as it reads, and the flash image ngfxe runs, made from it ([`unscramble`]).
//!
//! The NOR of an RH-20 read off the chip holds the MCU's records of its installer byte for byte, ciphertext and all,
//! and its language pack, permanent memory and files as the phone left them \[C:hw\]. A NOR in that form is told by its
//! structure alone ([`is_stored`]): a whole chip whose first bytes are a DCT-4 MCU's header (its magic, `F8 1F` and
//! `PeaK`, below the crypt start, plain in both forms) whose anchor at `+0x84` is not plaintext: `FF` × 8 in every
//! plaintext image, so in every die ngfxe lays, and the key's crib in ciphertext.
//!
//! Its flash image keeps every byte as read but the MCU's span, from the crypt start (`+0x84`) to the last byte its end
//! pointer names, decrypted as the factory decrypts an installer's MCU records: the same ciphertext at the same
//! addresses, under the same ladders and oracles (`crate::decrypt::decrypt_region`), and the factory's condition that
//! Nokia's checksum closes. What is kept is the phone's own: the per-unit hole at `+0x2C` (FAID and the PM-208
//! mirror), the language pack, the permanent memory with the files in it. The end pointer lies above the crypt start,
//! so the header is decrypted on its own first: the same ladder over its `0x104` bytes, keyed by the anchor and its
//! round trip, the image's facts (which need the whole image) not asked.
//!
//! The format [`DCT4_NOR_STORED`] opens such a NOR to one view, [`DIE`]: its flash image, which `phone.dct4-nor` reads.

use std::ops::Range;
use std::sync::Arc;

use ngfxe_bytes::{Memory, Source};
use ngfxe_fw_core::entry::{Entry, EntryOrigin, EntrySource};
use ngfxe_fw_core::format::{Candidate, Container, Format, Probe, ProbeFit, ViewContent, ViewDesc};
use ngfxe_fw_core::read::read_all;
use ngfxe_fw_core::{Check, Error, FacetKind, FacetSet, FormatId, OpCtx, Outcome, Verdict};
use ngfxe_fw_crypt::{Candidates, Dispatch, Region, Report};
use ngfxe_fw_kb::ciphers::{Oracle, RegionRole};
use ngfxe_fw_mcu::DCT4_LINK_BASE;
use ngfxe_fw_mcu::header::McuHeader;

use crate::decrypt::{DecryptOpts, McuOracles, checksum_closes, decrypt_region};

/// A DCT-4 phone's whole NOR as read off the chip, its MCU in the stored form.
pub const DCT4_NOR_STORED: FormatId = FormatId::new(ngfxe_fw_proto::phone::DCT4_NOR_STORED);

/// The view of a NOR as read that is its flash image.
pub const DIE: &str = "die";

/// The smallest and the largest NOR chip of these phones.
pub(crate) const CHIPS: Range<u64> = (4 << 20)..(64 << 20) + 1;

/// Whether `len` bytes are a whole chip's: a power of two among [`CHIPS`].
#[must_use]
pub(crate) fn is_chip(len: u64) -> bool {
    CHIPS.contains(&len) && len.is_power_of_two()
}

/// Whether `head`, the first bytes of `len` bytes, is a DCT-4 phone's NOR in the stored form: a whole chip whose first
/// bytes are a DCT-4 MCU's header with its anchor not in plaintext.
#[must_use]
pub fn is_stored(head: &[u8], len: u64) -> bool {
    is_chip(len)
        && ngfxe_fw_crypt::profile::is_dct4_mcu_header(head)
        && McuHeader::parse(head).is_some_and(|h| !h.anchor_is_plain())
}

/// A NOR as read, unscrambled.
#[derive(Clone, Debug)]
pub struct Unscrambled {
    /// Its flash image: the NOR with the MCU's span decrypted, every other byte as read.
    pub die: Vec<u8>,
    /// The MCU's span: its bytes from the flash base, as its end pointer names them.
    pub span: u32,
    /// The ladder's report on the span (public: never the key).
    pub report: Report,
}

fn refused(what: String) -> Error {
    Error::Mismatch {
        node: None,
        what: what.into(),
    }
}

/// The oracles of the header's own pass: none of the image's facts, which need the whole image.
struct HeaderOnly;

impl ngfxe_fw_crypt::ImageOracles for HeaderOnly {
    fn verdict(&self, _: Oracle, _: &[u8], _: u32) -> Verdict {
        Verdict::Unverifiable
    }
}

/// The header of `nor` decrypted on its own: the ladder over its first [`McuHeader::LEN`] bytes, keyed by the anchor
/// and its round trip.
fn header(nor: &[u8], disp: &Dispatch) -> Result<McuHeader, Error> {
    let head = nor.get(..McuHeader::LEN).ok_or(Error::Internal)?;
    let region = Region {
        src: Memory::source(head.to_vec()),
        base: DCT4_LINK_BASE,
        role: RegionRole::Mcu,
    };
    let d = ngfxe_fw_crypt::decrypt(&region, disp, &Candidates::default(), &HeaderOnly).map_err(|r| r.error)?;
    McuHeader::parse(&d.plain).ok_or(Error::Internal)
}

/// Unscrambles `nor`, a DCT-4 phone's whole NOR as read off the chip at `0x01000000` ([`is_stored`]): its flash image,
/// the MCU's span decrypted as the factory decrypts an installer's records.
///
/// # Errors
/// [`Error::Unsupported`] for bytes that are not such a NOR; the ladder's refusal (`Encrypted` when no key verifies,
/// `Rejected` by the plaintext guard); [`Error::Mismatch`] for a header whose end pointer or window does not lie on the
/// chip, a checksum that does not close, or a window that does not start a language pack in plain.
pub fn unscramble(nor: &[u8]) -> Result<Unscrambled, Error> {
    let len = nor.len() as u64;
    let not_stored = || Error::Unsupported {
        format: Some(DCT4_NOR_STORED),
        what: "not a DCT-4 phone's whole NOR in the stored form".into(),
        missing_feature: None,
    };
    if !is_stored(nor, len) {
        return Err(not_stored());
    }
    let disp = ngfxe_fw_crypt::dispatch_flat_mcu(nor).ok_or_else(not_stored)?;
    let h = header(nor, &disp)?;
    // the span, by the end pointer: past the header, on the chip, before the window the header names
    let span = h
        .end_pointer
        .checked_sub(DCT4_LINK_BASE)
        .and_then(|last| last.checked_add(1))
        .filter(|s| u64::from(*s) > McuHeader::LEN as u64 && u64::from(*s) <= len)
        .ok_or_else(|| {
            refused(format!(
                "the MCU's end pointer 0x{:08X} names no last byte on the chip",
                h.end_pointer
            ))
        })?;
    let window = h
        .ppm_base()
        .checked_sub(DCT4_LINK_BASE)
        .filter(|w| *w >= span && u64::from(*w) < len)
        .ok_or_else(|| {
            refused(format!(
                "the window 0x{:08X} the MCU's header names does not lie on the chip past the MCU",
                h.ppm_base()
            ))
        })?;
    let (s, w) = (span as usize, window as usize);
    let mcu = nor.get(..s).ok_or(Error::Internal)?;
    let region = Region {
        src: Memory::source(mcu.to_vec()),
        base: DCT4_LINK_BASE,
        role: RegionRole::Mcu,
    };
    let d = decrypt_region(&region, &disp, &DecryptOpts::default(), &McuOracles)?;
    let (mut die, report) = (d.plain, d.report);
    if !checksum_closes(&report) {
        return Err(refused(String::from("decrypted, the MCU's checksum does not close")));
    }
    die.extend_from_slice(nor.get(s..).ok_or(Error::Internal)?);
    if !die.get(w..).is_some_and(crate::window::is_window) {
        return Err(refused(format!(
            "no language pack in plain at the window 0x{:08X} the MCU's header names",
            h.ppm_base()
        )));
    }
    Ok(Unscrambled { die, span, report })
}

/// The formats here: a DCT-4 phone's NOR as read ([`DCT4_NOR_STORED`]).
#[must_use]
pub fn formats() -> Vec<Box<dyn Format>> {
    vec![Box::new(StoredNor)]
}

/// A DCT-4 phone's NOR as read off the chip ([`DCT4_NOR_STORED`]).
struct StoredNor;

/// A NOR as read, opened: its flash image as its one view, and the ladder's checks.
struct Opened {
    die: Source,
    views: [ViewDesc; 1],
    checks: Vec<Check>,
    outcome: Outcome,
}

impl Format for StoredNor {
    fn id(&self) -> FormatId {
        DCT4_NOR_STORED
    }

    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
        if is_stored(p.head, p.len) {
            out.push(Candidate::new(self.id(), 90, ProbeFit::Exact).because(
                "a DCT-4 MCU's header in the stored form at the start of a whole chip",
                Some(0..McuHeader::LEN as u64),
            ));
        }
    }

    fn open(&self, src: &Source, _c: &Candidate, ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        let nor = read_all(src, ctx.limits.node_bytes.min(CHIPS.end), "flash memory")?;
        let u = unscramble(&nor)?;
        Ok(Box::new(Opened {
            die: Memory::source(u.die),
            views: [ViewDesc {
                name: DIE,
                arg: None,
                facets: FacetSet::EMPTY.with(FacetKind::Bytes),
            }],
            checks: u.report.checks,
            outcome: u.report.outcome,
        }))
    }
}

impl Container for Opened {
    fn entries(&self) -> &[Entry] {
        &[]
    }

    fn open_entry(&self, _i: usize, _ctx: &OpCtx<'_>) -> Result<(EntrySource, EntryOrigin), Error> {
        Err(Error::NotFound)
    }

    fn checks(&self) -> &[Check] {
        &self.checks
    }

    fn views(&self) -> &[ViewDesc] {
        &self.views
    }

    fn open_view(&self, i: usize, _arg: Option<&str>, _ctx: &OpCtx<'_>) -> Result<ViewContent, Error> {
        if i != 0 {
            return Err(Error::NotFound);
        }
        Ok(ViewContent {
            source: Some(EntrySource::Bytes(Arc::clone(&self.die))),
            origin: EntryOrigin::Assembled { parts: Vec::new() },
            container: None,
        })
    }

    fn outcome(&self) -> Outcome {
        self.outcome.clone()
    }
}
