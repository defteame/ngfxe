// SPDX-License-Identifier: MPL-2.0

//! The die checks' catalogue ([the table](super)): each check's name and whether a failure builds nothing,
//! and the checks an assembled die ([`super::assemble`]) and a finished one (the facade's inspector) answer alike, with
//! the same words. Where the two answer differently (the size, the hole and the PMM's pages, which a finished die
//! measures another way), each writes its own words under the catalogue's name.

use alloc::format;
use alloc::string::String;

use ngfxe_fw_core::Verdict;
use ngfxe_fw_mcu::checksum::{ChecksumVerdict, mcu_checksum};
use ngfxe_fw_mcu::entry::EntryError;
use ngfxe_fw_mcu::header::McuHeader;
use ngfxe_fw_mcu::ident::FwIdent;

use super::DieCheck;
use crate::lay::PPM_MAGICS;

/// A die check.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Check {
    /// `size`: the size and its basis.
    Size,
    /// `erase-areas`: the erase areas.
    EraseAreas,
    /// `hole`: the per-unit hole.
    Hole,
    /// `plaintext-guard`: the plaintext guard.
    Guard,
    /// `checksum`: the MCU checksum.
    Checksum,
    /// `entry`: the entry.
    Entry,
    /// `window`: the window.
    Window,
    /// `overlap`: no overlap.
    Overlap,
    /// `pmm-pages`: the PMM's pages.
    Pages,
    /// `unit-data`: unit data.
    UnitData,
    /// `pairing`: the MCU's identity against the PPM banner (advisory).
    Pairing,
    /// `span`: the MCU span against the die (information).
    Span,
}

impl Check {
    /// Its name, as [the table](super) gives it.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Check::Size => "size",
            Check::EraseAreas => "erase-areas",
            Check::Hole => "hole",
            Check::Guard => "plaintext-guard",
            Check::Checksum => "checksum",
            Check::Entry => "entry",
            Check::Window => "window",
            Check::Overlap => "overlap",
            Check::Pages => "pmm-pages",
            Check::UnitData => "unit-data",
            Check::Pairing => "pairing",
            Check::Span => "span",
        }
    }

    /// Whether a failure builds nothing: every check but the advisory pairing and the span's information.
    #[must_use]
    pub const fn required(self) -> bool {
        !matches!(self, Check::Pairing | Check::Span)
    }

    /// This check's result: `ok` passes (`Some(true)`), fails (`Some(false)`) or does not apply (`None`), with what
    /// was measured.
    #[must_use]
    pub fn verdict(self, ok: Option<bool>, detail: String) -> DieCheck {
        DieCheck {
            id: self.id(),
            required: self.required(),
            verdict: match ok {
                Some(true) => Verdict::Pass,
                Some(false) => Verdict::Fail,
                None => Verdict::NotApplicable,
            },
            detail,
        }
    }
}

/// `plaintext-guard`, the plaintext guard over the MCU's header ([`McuHeader::is_plaintext`]); no header fails it.
#[must_use]
pub fn guard(header: Option<&McuHeader>) -> DieCheck {
    let ok = header.is_some_and(McuHeader::is_plaintext);
    Check::Guard.verdict(
        Some(ok),
        String::from(if ok {
            "PeaK at +0x28, a B at +0x100, the FFFF anchors at +0x84"
        } else {
            "not a decrypted DCT-4 MCU image"
        }),
    )
}

/// `checksum`, the MCU checksum over the span of `image` on the die (index 0 = `base`): stored = computed, a stored
/// `FFFF` not applicable.
#[must_use]
pub fn checksum(image: &[u8], base: u32) -> DieCheck {
    match mcu_checksum(image, base) {
        Ok(s) => Check::Checksum.verdict(
            match s.verdict {
                ChecksumVerdict::Match => Some(true),
                ChecksumVerdict::Mismatch => Some(false),
                ChecksumVerdict::NotProgrammed => None,
            },
            format!(
                "stored 0x{:04X}, computed 0x{:04X} over [0x{:08X}, 0x{:08X}]",
                s.stored,
                s.computed,
                base.saturating_add(s.range.0),
                base.saturating_add(s.range.1)
            ),
        ),
        Err(e) => Check::Checksum.verdict(Some(false), format!("{e}")),
    }
}

/// `entry`, the entry decoded: its target, or why it does not decode.
#[must_use]
pub fn entry(entry: Result<u32, EntryError>) -> DieCheck {
    Check::Entry.verdict(
        Some(entry.is_ok()),
        match entry {
            Ok(t) => format!("entry 0x{t:08X}"),
            Err(e) => format!("{e}"),
        },
    )
}

/// The `window` check's magic: whether `bytes` start as a window does, `PPM\0` or `PPMV` ([`PPM_MAGICS`]).
#[must_use]
pub fn window_magic(bytes: &[u8]) -> bool {
    PPM_MAGICS.iter().any(|m| bytes.starts_with(m))
}

/// `pairing` (advisory), the MCU's identity `mcu` against the PPM banner's first three lines (`V <version>`, the date,
/// the type designator, each as the caller splits the banner); no PPM window (`banner` `None`) does not apply.
#[must_use]
pub fn pairing(banner: Option<&[String; 3]>, mcu: Option<&FwIdent>) -> DieCheck {
    let Some([first, date, product]) = banner else {
        return Check::Pairing.verdict(None, String::from("no PPM window"));
    };
    let Some(id) = mcu else {
        return Check::Pairing.verdict(Some(false), String::from("the MCU has no identity block"));
    };
    let version = first.strip_prefix("V ").unwrap_or_default();
    Check::Pairing.verdict(
        Some(id.version == version && id.date == *date && id.product == *product),
        format!(
            "MCU {} {} {}, PPM {version} {date} {product}",
            id.version, id.date, id.product
        ),
    )
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString;

    use super::*;

    /// The catalogue runs in the table's order, each check by its name; only the pairing and the span are not
    /// required.
    #[test]
    fn the_catalogue_runs_in_order() {
        let all = [
            Check::Size,
            Check::EraseAreas,
            Check::Hole,
            Check::Guard,
            Check::Checksum,
            Check::Entry,
            Check::Window,
            Check::Overlap,
            Check::Pages,
            Check::UnitData,
            Check::Pairing,
            Check::Span,
        ];
        let names = [
            "size",
            "erase-areas",
            "hole",
            "plaintext-guard",
            "checksum",
            "entry",
            "window",
            "overlap",
            "pmm-pages",
            "unit-data",
            "pairing",
            "span",
        ];
        for ((n, c), name) in (1u8..).zip(all).zip(names) {
            assert_eq!(c.id(), name);
            assert_eq!(c.required(), n <= 10, "{}", c.id());
        }
    }

    /// The pairing compares the version without its `V `, the date and the designator; a missing window does not
    /// apply, a missing identity fails.
    #[test]
    fn the_pairing_reads_the_banners_three_lines() {
        let id = FwIdent {
            va: 0,
            version: "4.08".to_string(),
            date: "01-02-03".to_string(),
            product: "XY-1".to_string(),
        };
        let banner = ["V 4.08".to_string(), "01-02-03".to_string(), "XY-1".to_string()];
        let c = pairing(Some(&banner), Some(&id));
        assert_eq!(c.verdict, Verdict::Pass);
        assert_eq!(c.detail, "MCU 4.08 01-02-03 XY-1, PPM 4.08 01-02-03 XY-1");
        let other = ["4.08".to_string(), "01-02-03".to_string(), "XY-1".to_string()];
        let c = pairing(Some(&other), Some(&id));
        assert_eq!(
            (c.verdict, c.detail.as_str()),
            (Verdict::Fail, "MCU 4.08 01-02-03 XY-1, PPM  01-02-03 XY-1")
        );
        assert_eq!(pairing(None, Some(&id)).verdict, Verdict::NotApplicable);
        assert_eq!(pairing(Some(&banner), None).detail, "the MCU has no identity block");
        assert!(!pairing(Some(&banner), None).required);
    }
}
