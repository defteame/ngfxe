// SPDX-License-Identifier: MPL-2.0

//! The registry handlers: `symbian.rom.eka1`, `symbian.rom.eka2`, `symbian.ext-rom.eka1`, `symbian.ext-rom.eka2`,
//! `symbian.rofs`, `symbian.rofx`. Each opens a node whose bytes start with its header (a BB5 partition's image through
//! `ngfxe-fmt-phoenix`'s `@part:<name>` view, or a flat dump) and lists the tree as entries; a file's bytes are a
//! window of the node when they lie inside it, else it is listed and unreadable (a core file an extension refers to, a
//! file in a demand-paged ROM's compressed part: a gap of the outcome).
//!
//! The tree's version files (`…/versions/sw.txt`, `model.txt`, `lang.txt`: UTF-16LE, `symbian.version-txt`;
//! `Resource/Versions/` in S60 5th edition, `System/Versions/` in S60 2nd edition) are read into [`Summary::versions`]:
//! the image's own software version, product type and model. They spell a line break as the two characters `\n`;
//! `sw.txt` holds the identity block `V <version>\n<date>\n<type designator>\n…` that `ngfxe_fw_mcu::ident` reads under
//! `Rule::Bb5`.

#![cfg_attr(
    target_arch = "wasm32",
    expect(
        clippy::arc_with_non_send_sync,
        reason = "one pointer type on both targets; browser handles are !Send"
    )
)]

use alloc::borrow::ToOwned;
use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use ngfxe_bytes::{Unreadable, Window};
use ngfxe_fw_core::entry::{Entry, EntryOrigin, EntrySource, Name, OddByte, utf16_lossy};
use ngfxe_fw_core::format::{Candidate, Container, Format, Probe, ProbeFit};
use ngfxe_fw_core::read;
use ngfxe_fw_core::{Endian, Error, FormatId, Gap, OpCtx, Outcome, Source};

use crate::rofs::{self, RofsHeader};
use crate::rom::{ExtRomHeader, Kernel, RomHeader};
use crate::romdir::{self, VMem};

/// `symbian.rom.eka1`.
pub const ROM_EKA1: FormatId = FormatId::new("symbian.rom.eka1");
/// `symbian.rom.eka2`.
pub const ROM_EKA2: FormatId = FormatId::new("symbian.rom.eka2");
/// `symbian.ext-rom.eka1`.
pub const EXT_ROM_EKA1: FormatId = FormatId::new("symbian.ext-rom.eka1");
/// `symbian.ext-rom.eka2`.
pub const EXT_ROM_EKA2: FormatId = FormatId::new("symbian.ext-rom.eka2");
/// `symbian.rofs`.
pub const ROFS: FormatId = FormatId::new("symbian.rofs");
/// `symbian.rofx`.
pub const ROFX: FormatId = FormatId::new("symbian.rofx");

/// The kinds of image this crate opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ImageKind {
    /// A core ROM.
    Rom(Kernel),
    /// An extension ROM.
    ExtRom(Kernel),
    /// `ROFS` (`false`) or `ROFx` (`true`).
    Rofs(bool),
}

impl ImageKind {
    /// Every kind, in registration order.
    pub const ALL: [ImageKind; 6] = [
        ImageKind::Rom(Kernel::Eka2),
        ImageKind::Rom(Kernel::Eka1),
        ImageKind::ExtRom(Kernel::Eka2),
        ImageKind::ExtRom(Kernel::Eka1),
        ImageKind::Rofs(false),
        ImageKind::Rofs(true),
    ];

    /// The format id.
    #[must_use]
    pub const fn format_id(self) -> FormatId {
        match self {
            ImageKind::Rom(Kernel::Eka1) => ROM_EKA1,
            ImageKind::Rom(Kernel::Eka2) => ROM_EKA2,
            ImageKind::ExtRom(Kernel::Eka1) => EXT_ROM_EKA1,
            ImageKind::ExtRom(Kernel::Eka2) => EXT_ROM_EKA2,
            ImageKind::Rofs(false) => ROFS,
            ImageKind::Rofs(true) => ROFX,
        }
    }

    /// The kind the first bytes `head` start, if any.
    #[must_use]
    pub fn of(head: &[u8]) -> Option<ImageKind> {
        if let Some(h) = RofsHeader::parse(head) {
            return Some(ImageKind::Rofs(h.extension));
        }
        if let Some(h) = RomHeader::parse(head) {
            return Some(ImageKind::Rom(h.kernel));
        }
        ExtRomHeader::parse(head).map(|h| ImageKind::ExtRom(h.kernel))
    }
}

/// The most entries listed.
const ENTRIES_MAX: usize = 200_000;

/// One listed file or directory, and where its bytes are.
#[derive(Clone, Debug)]
struct Item {
    path: String,
    dir: bool,
    size: u32,
    /// The node offset of its bytes, when they lie inside the node.
    at: Option<u64>,
}

/// A listed image: the items, the gaps.
struct ImageContainer {
    src: Source,
    kind: ImageKind,
    items: Vec<Item>,
    entries: Vec<Entry>,
    gaps: Vec<Gap>,
}

impl core::fmt::Debug for ImageContainer {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("ImageContainer")
            .field("kind", &self.kind)
            .field("entries", &self.entries.len())
            .finish_non_exhaustive()
    }
}

/// A listing's summary for callers that do not go through the registry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    /// The kind.
    pub kind: ImageKind,
    /// Files listed.
    pub files: usize,
    /// Directories listed.
    pub dirs: usize,
    /// Files whose bytes lie in the image.
    pub readable: usize,
    /// Why the walk stopped early, when it did.
    pub stop: Option<String>,
    /// The version files' text (`sw.txt`, `model.txt`, `lang.txt`), when present and readable.
    pub versions: Vec<(String, String)>,
}

fn utf16le_text(b: &[u8]) -> String {
    let b = b.strip_prefix(&[0xFF, 0xFE]).unwrap_or(b);
    utf16_lossy(b, Endian::Little, OddByte::Drop)
        // the files spell a line break as the two characters `\n`
        .replace("\\n", "\n")
}

/// The version files among `items`, read from `bytes`: `(file name, text)`.
fn versions(items: &[Item], bytes: &[u8]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for it in items {
        let lower = it.path.to_ascii_lowercase();
        let Some(name) = lower
            .strip_prefix("resource/versions/")
            .or_else(|| lower.strip_prefix("system/versions/"))
        else {
            continue;
        };
        if !matches!(name, "sw.txt" | "model.txt" | "lang.txt" | "langsw.txt") || it.dir {
            continue;
        }
        let Some(at) = it.at.and_then(|a| usize::try_from(a).ok()) else {
            continue;
        };
        let Some(b) = bytes.get(at..at.saturating_add(it.size as usize).min(at.saturating_add(4096))) else {
            continue;
        };
        out.push((name.to_owned(), utf16le_text(b)));
    }
    out
}

/// Lists the image in `bytes` (the node's whole bytes), a `kind` image.
///
/// # Errors
/// `Error::Format` when the header does not parse as `kind`.
fn list(bytes: &[u8], kind: ImageKind) -> Result<(Vec<Item>, Option<String>), Error> {
    let bad = |field| read::bad(kind.format_id(), 0, field);
    let len = bytes.len() as u64;
    let inside = |off: u64, size: u32| {
        off.checked_add(u64::from(size))
            .is_some_and(|e| e <= len)
            .then_some(off)
    };
    match kind {
        ImageKind::Rom(k) | ImageKind::ExtRom(k) => {
            let (base, root) = match kind {
                ImageKind::Rom(_) => {
                    let h = RomHeader::parse(bytes)
                        .filter(|h| h.kernel == k)
                        .ok_or_else(|| bad("TRomHeader"))?;
                    (h.base, h.root_list)
                }
                _ => {
                    let h = ExtRomHeader::parse(bytes)
                        .filter(|h| h.kernel == k)
                        .ok_or_else(|| bad("TExtensionRomHeader"))?;
                    (h.base, h.root_list)
                }
            };
            let vm = VMem::one(base, bytes);
            let l = romdir::walk(&vm, root, ENTRIES_MAX);
            let items = l
                .entries
                .iter()
                .map(|e| Item {
                    path: e.path.clone(),
                    dir: e.dir,
                    size: e.size,
                    at: if e.dir {
                        None
                    } else {
                        e.address.checked_sub(base).and_then(|o| inside(u64::from(o), e.size))
                    },
                })
                .collect();
            Ok((items, l.stop.map(|s| format!("{s:?}"))))
        }
        ImageKind::Rofs(_) => {
            let h = RofsHeader::parse(bytes).ok_or_else(|| bad("TRofsHeader"))?;
            let origin = rofs::origin(&h);
            let l = rofs::listing(bytes, &h, origin, ENTRIES_MAX);
            let items = l
                .entries
                .iter()
                .map(|e| Item {
                    path: e.path.clone(),
                    dir: e.dir,
                    size: e.size,
                    at: if e.dir || e.address == u32::MAX {
                        None
                    } else {
                        inside(u64::from(e.address), e.size)
                    },
                })
                .collect();
            Ok((items, l.stop.map(|s| format!("{s:?}"))))
        }
    }
}

/// The summary of the image in `bytes`, when this crate lists it (for callers outside the registry: the corpus trials,
/// a partition's census).
#[must_use]
pub fn summarise(bytes: &[u8]) -> Option<Summary> {
    let kind = ImageKind::of(bytes)?;
    let (items, stop) = list(bytes, kind).ok()?;
    Some(Summary {
        kind,
        files: items.iter().filter(|i| !i.dir).count(),
        dirs: items.iter().filter(|i| i.dir).count(),
        readable: items.iter().filter(|i| !i.dir && i.at.is_some()).count(),
        stop,
        versions: versions(&items, bytes),
    })
}

/// The handler of one image kind.
#[derive(Clone, Copy, Debug)]
pub struct ImageFormat(pub ImageKind);

impl Format for ImageFormat {
    fn id(&self) -> FormatId {
        self.0.format_id()
    }

    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
        if ImageKind::of(p.head) == Some(self.0) {
            out.push(Candidate::new(self.id(), 80, ProbeFit::Exact).because(
                match self.0 {
                    ImageKind::Rom(_) => "a TRomHeader (the kernel by iRomHeaderSize and the root list)",
                    ImageKind::ExtRom(_) => "a TExtensionRomHeader (root list = base + 0x80)",
                    ImageKind::Rofs(_) => "a TRofsHeader",
                },
                Some(0..0x100),
            ));
        }
    }

    fn open(&self, src: &Source, _c: &Candidate, ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        let bytes = read::read_all(src, ctx.limits.node_bytes, "node bytes")?;
        let (items, stop) = list(&bytes, self.0)?;
        let mut gaps = Vec::new();
        if let Some(s) = stop {
            gaps.push(Gap {
                what: format!("the directory walk stopped: {s}").into(),
            });
        }
        let unreadable = items.iter().filter(|i| !i.dir && i.at.is_none()).count();
        if unreadable > 0 {
            gaps.push(Gap {
                what: format!("{unreadable} files whose bytes lie outside this image (a core, a paged part)").into(),
            });
        }
        let entries = items
            .iter()
            .map(|i| {
                if i.dir {
                    Entry::dir(Name::utf8(&i.path))
                } else {
                    Entry::file(Name::utf8(&i.path), u64::from(i.size))
                }
            })
            .collect();
        Ok(Box::new(ImageContainer {
            src: src.clone(),
            kind: self.0,
            items,
            entries,
            gaps,
        }))
    }
}

impl Container for ImageContainer {
    fn entries(&self) -> &[Entry] {
        &self.entries
    }

    fn open_entry(&self, i: usize, _ctx: &OpCtx<'_>) -> Result<(EntrySource, EntryOrigin), Error> {
        let it = self.items.get(i).ok_or(Error::NotFound)?;
        if it.dir {
            return Err(Error::NotFound);
        }
        // a file whose bytes lie outside this image (a core's paged part, a file an extension ROFS takes from the
        // image it extends) keeps its name and length; its reads fail, and the outcome names the gap
        let Some(at) = it.at else {
            return Ok((
                EntrySource::Bytes(Arc::new(Unreadable::new(u64::from(it.size)))),
                EntryOrigin::Assembled { parts: Vec::new() },
            ));
        };
        let w: Source = Arc::new(Window::new(self.src.clone(), at, u64::from(it.size))?);
        Ok((EntrySource::Bytes(w), EntryOrigin::Window { offset: at }))
    }

    fn outcome(&self) -> Outcome {
        if self.gaps.is_empty() {
            Outcome::Supported
        } else {
            Outcome::Partial {
                missing: self.gaps.clone(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ImageKind, utf16le_text};
    use crate::rom::Kernel;

    #[test]
    fn kinds_and_version_text() {
        let mut h = alloc::vec![0u8; 0x30];
        h[..8].copy_from_slice(b"ROFx\x30\xff\x00\x02");
        assert_eq!(ImageKind::of(&h), Some(ImageKind::Rofs(true)));
        assert_eq!(ImageKind::of(&[0; 0x100]), None);
        assert_eq!(ImageKind::Rom(Kernel::Eka2).format_id().as_str(), "symbian.rom.eka2");
        let mut b = alloc::vec![0xFF, 0xFE];
        for u in "V 1.0\\n01-02-09\\nRX-1".encode_utf16() {
            b.extend_from_slice(&u.to_le_bytes());
        }
        assert_eq!(utf16le_text(&b), "V 1.0\n01-02-09\nRX-1");
    }
}
