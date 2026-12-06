// SPDX-License-Identifier: MPL-2.0

//! The registry handlers: `pm.pm-file` (a Phoenix `.pm` restore template or backup) and `pm.pmm-pages` (a flat PMM page
//! image, the PMM writer's flat form or a content image's page run).
//!
//! Neither container lists entries: a `.pm`'s values are unit data and stay behind [`crate::pmfile::Record::value`]; a
//! flat PMM's records need the geometry of their MCU image ([`crate::geometry::Geometry`]), which a lone node does not
//! carry, so its outcome names that gap.

use alloc::boxed::Box;
use alloc::vec::Vec;

use ngfxe_bytes::Source;
use ngfxe_fw_core::format::{Candidate, Container, Format, Probe, ProbeFit};
use ngfxe_fw_core::outcome::Gap;
use ngfxe_fw_core::read::{bad_magic, read_all};
use ngfxe_fw_core::{Entry, EntryOrigin, EntrySource, Error, FormatId, OpCtx, Outcome};

use crate::pmfile::PmFile;
use crate::store::{PAGE_MAGIC, PAGE_VERSION};

/// A Phoenix `.pm` file.
pub const PM_FILE: FormatId = FormatId::new("pm.pm-file");
/// A flat PMM page image.
pub const PMM_PAGES: FormatId = FormatId::new("pm.pmm-pages");

/// The largest `.pm` read whole (the corpus's largest full backup is 219,843 bytes).
pub const PM_FILE_MAX: u64 = 4 << 20;

/// Whether `head` starts like a `.pm`: after blank and comment lines, a `[decimal]` line, and nothing that is not
/// ASCII text.
fn looks_like_pm(head: &[u8]) -> bool {
    if head.is_empty() || head.iter().any(|b| *b == 0 || *b >= 0x80) {
        return false;
    }
    let pm = PmFile::parse(head);
    pm.record_count() > 0 && !pm.area_order().is_empty()
}

/// The `pm.pm-file` handler.
#[derive(Clone, Copy, Debug, Default)]
pub struct PmFileFormat;

impl Format for PmFileFormat {
    fn id(&self) -> FormatId {
        PM_FILE
    }

    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
        if p.len > PM_FILE_MAX || !looks_like_pm(p.head) {
            return;
        }
        let named = p
            .name
            .is_some_and(|n| n.rsplit('.').next().is_some_and(|e| e.eq_ignore_ascii_case("pm")));
        let pm = PmFile::parse(p.head);
        let fit = if pm.is_well_formed() || (p.head.len() as u64) < p.len {
            ProbeFit::Exact
        } else {
            ProbeFit::Plausible
        };
        out.push(Candidate::new(PM_FILE, if named { 80 } else { 65 }, fit).because(
            "[record id] sections of sub-index = hex entries",
            Some(0..p.head.len() as u64),
        ));
    }

    fn open(&self, src: &Source, _c: &Candidate, _ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        let pm = PmFile::parse(&read_all(src, PM_FILE_MAX, ".pm size")?);
        if pm.record_count() == 0 {
            return Err(bad_magic(PM_FILE, 0));
        }
        let outcome = if pm.is_well_formed() {
            Outcome::Supported
        } else {
            Outcome::Partial {
                missing: alloc::vec![Gap {
                    what: "malformed lines (the Phoenix writer's grammar is not met)".into(),
                }],
            }
        };
        Ok(Box::new(PmContainer { outcome }))
    }
}

/// An opened `.pm` or flat PMM: an outcome and nothing to list.
#[derive(Debug)]
struct PmContainer {
    outcome: Outcome,
}

impl Container for PmContainer {
    fn entries(&self) -> &[Entry] {
        &[]
    }

    fn open_entry(&self, _i: usize, _ctx: &OpCtx<'_>) -> Result<(EntrySource, EntryOrigin), Error> {
        Err(Error::NotFound)
    }

    fn outcome(&self) -> Outcome {
        self.outcome.clone()
    }
}

/// The `pm.pmm-pages` handler: a page header `F0F0 0002 FFFF` at offset 0.
#[derive(Clone, Copy, Debug, Default)]
pub struct PmmPagesFormat;

fn page_header(head: &[u8]) -> bool {
    matches!(head, [a, b, c, d, 0xFF, 0xFF, ..]
        if u16::from_be_bytes([*a, *b]) == PAGE_MAGIC && u16::from_be_bytes([*c, *d]) == PAGE_VERSION)
}

impl Format for PmmPagesFormat {
    fn id(&self) -> FormatId {
        PMM_PAGES
    }

    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
        if page_header(p.head) && p.len >= 0x2000 {
            out.push(
                Candidate::new(PMM_PAGES, 60, ProbeFit::Plausible)
                    .because("a PMM2 page header F0F0 0002 FFFF", Some(0..6)),
            );
        }
    }

    fn open(&self, src: &Source, _c: &Candidate, _ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        let mut head = [0u8; 6];
        src.read_exact_at(0, &mut head)?;
        if !page_header(&head) {
            return Err(bad_magic(PMM_PAGES, 0));
        }
        Ok(Box::new(PmContainer {
            outcome: Outcome::Partial {
                missing: alloc::vec![Gap {
                    what: "the PMM geometry: the MCU image the pages belong to".into(),
                }],
            },
        }))
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use ngfxe_bytes::Memory;
    use ngfxe_fw_core::ctx::DefaultCtx;
    use ngfxe_fw_core::format::{Format, NoSiblings, Probe};
    use ngfxe_fw_core::{Candidate, Outcome};

    use super::{PM_FILE, PMM_PAGES, PmFileFormat, PmmPagesFormat};

    fn probe(f: &dyn Format, bytes: &[u8], name: &str) -> Vec<Candidate> {
        let mut out = Vec::new();
        f.probe(
            &Probe {
                head: bytes,
                tail: bytes,
                len: bytes.len() as u64,
                name: Some(name),
                parent: None,
                siblings: &NoSiblings,
            },
            &mut out,
        );
        out
    }

    #[test]
    fn pm_files_are_recognised_and_opened() {
        let text = b"[1]\r\n0=0102\r\n[4]\r\n3=00\r\n";
        let c = probe(&PmFileFormat, text, "x.PM");
        assert_eq!(c.len(), 1);
        assert_eq!((c[0].format, c[0].confidence), (PM_FILE, 80));
        assert!(probe(&PmFileFormat, b"MZ\x90\x00", "x.pm").is_empty());
        assert!(probe(&PmFileFormat, b"; nothing\r\n", "x.pm").is_empty());
        let d = DefaultCtx::default();
        let src = Memory::source(text.to_vec());
        let opened = PmFileFormat.open(&src, &c[0], &d.ctx()).unwrap();
        assert_eq!(opened.outcome(), Outcome::Supported);
        assert!(opened.entries().is_empty());
        let bad = Memory::source(b"[1]\r\n0=012\r\n".to_vec());
        assert!(matches!(
            PmFileFormat.open(&bad, &c[0], &d.ctx()).unwrap().outcome(),
            Outcome::Partial { .. }
        ));
    }

    #[test]
    fn page_images_are_recognised() {
        let mut img = alloc::vec![0xFFu8; 0x2000];
        img[..6].copy_from_slice(&[0xF0, 0xF0, 0x00, 0x02, 0xFF, 0xFF]);
        let c = probe(&PmmPagesFormat, &img, "pmm.flat");
        assert_eq!(c.first().map(|c| c.format), Some(PMM_PAGES));
        assert!(probe(&PmmPagesFormat, &img[..0x100], "x").is_empty());
        let d = DefaultCtx::default();
        let opened = PmmPagesFormat.open(&Memory::source(img), &c[0], &d.ctx()).unwrap();
        assert!(matches!(opened.outcome(), Outcome::Partial { .. }));
    }
}
