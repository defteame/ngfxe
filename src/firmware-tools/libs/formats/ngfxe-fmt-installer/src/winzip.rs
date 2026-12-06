// SPDX-License-Identifier: MPL-2.0

//! Zip self-extractors (`installer.winzip-sfx`, `installer.ne-zip-sfx`): a PE or NE stub with a zip after its image, in
//! the PE's `_winzip_` section or in the overlay. The zip itself is `archive.zip`'s: this container offers it as
//! the `@zip` view, a window from the zip's first local header (after the settings) to the end of the section or
//! overlay, whose recorded offsets count the stub (`zip -A`), which the zip reader opens with a cut. A self-extractor
//! inside a zip is a member decoded from a stream, whose tail the VFS does not read ahead: its probe finds the zip
//! where the image ends, and the open reads the end record.
//!
//! WinZip Self-Extractor settings: the WinZip stubs put NUL-terminated strings before the first local header (the
//! default folder, the copyright line, the command line `-win32 -le -d* -overwrite`). The folder names the product on
//! the DCT-3 flash tool's install tree (`c:\wintesla\<designator>`). The probe and the open read the settings to find
//! the zip after them; nothing reports them.
//!
//! Measured on the DCT-3 corpus: 99 zip self-extractors (30 `_winzip_` PEs with the zip padded with zeros to the
//! section's end, 30 PEs with the zip in the overlay after WinZip SE settings, 39 NE stubs of four builds), all with
//! file-absolute offsets, every member's CRC-32 good; and 56 more inside four plain zips (a product's installer and its
//! language variants, each a self-extractor).

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

use ngfxe_bytes::endian::{le_u16, le_u32};
use ngfxe_fw_core::entry::{Entry, EntryOrigin, EntrySource};
use ngfxe_fw_core::format::{Candidate, Container, Format, FormatRole, Probe, ProbeFit, ViewContent, ViewDesc};
use ngfxe_fw_core::read::{bad, read_upto};
use ngfxe_fw_core::{Error, FacetSet, FormatId, OpCtx, Source};

/// `installer.winzip-sfx`: a PE whose zip follows its image (the `_winzip_` section or the overlay).
pub const WINZIP_SFX: FormatId = FormatId::new("installer.winzip-sfx");
/// `installer.ne-zip-sfx`: a 16-bit NE stub with a zip in its overlay.
pub const NE_ZIP_SFX: FormatId = FormatId::new("installer.ne-zip-sfx");

/// The WinZip section's name.
pub const SECTION: &[u8; 8] = b"_winzip_";
/// The longest settings prefix read.
const SETTINGS_MAX: usize = 4096;

/// The WinZip Self-Extractor settings before the zip.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    /// The default folder (`c:\wintesla\nsm-5`), when set.
    pub folder: Option<String>,
    /// Whether a copyright string names WinZip (or its maker).
    pub winzip: bool,
    /// The command line (`-win32 -le -d* -overwrite`).
    pub command: Option<String>,
}

/// Parses the strings before the first local header in `head` (the section's or the overlay's first bytes): `None`
/// when no local header follows NUL-terminated printable strings within 4 KiB.
#[must_use]
pub fn settings(head: &[u8]) -> Option<Settings> {
    let window = head.get(..head.len().min(SETTINGS_MAX))?;
    let pk = window.windows(4).position(|w| w == b"PK\x03\x04")?;
    let prefix = window.get(..pk)?;
    let strings: Vec<&[u8]> = prefix.split(|&c| c == 0).collect();
    // every string printable (Latin-1 from 0x20), the prefix ending with the last string's NUL
    if !prefix.is_empty() && prefix.last() != Some(&0) {
        return None;
    }
    if strings.iter().any(|s| s.iter().any(|&c| c < 0x20 || c == 0x7F)) {
        return None;
    }
    let text = |s: &[u8]| -> String { s.iter().map(|&c| char::from(c)).collect() };
    let mut out = Settings::default();
    if let Some(first) = strings.first().filter(|s| !s.is_empty() && !s.starts_with(b"-")) {
        out.folder = Some(text(first));
    }
    out.winzip = strings.iter().any(|s| {
        let t = text(s).to_ascii_lowercase();
        // WinZip's name, or its maker's company name (the older stubs' copyright line)
        t.contains("winzip") || t.contains("nico m")
    });
    out.command = strings.iter().rev().find(|s| s.starts_with(b"-")).map(|s| text(s));
    Some(out)
}

/// The zip window in a stub and why.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ZipWindow {
    /// The window's bytes in the file.
    range: Range<u64>,
    /// Whether it is the `_winzip_` section (else the overlay).
    section: bool,
}

/// The zip end record in `tail` (the last bytes of a file of `len` bytes): where its central directory starts in
/// the file (the end record's offset minus the directory's size), when a central header is there.
fn zip_directory_at(tail: &[u8], len: u64) -> Option<u64> {
    let i = (0..tail.len().saturating_sub(21)).rev().find(|&i| {
        le_u32(tail, i) == Some(0x0605_4B50)
            && le_u16(tail, i.saturating_add(20))
                .is_some_and(|c| i.saturating_add(22).saturating_add(usize::from(c)) <= tail.len())
    })?;
    let cd_size = u64::from(le_u32(tail, i.saturating_add(12))?);
    let tail_start = len.checked_sub(tail.len() as u64)?;
    let cd_at = tail_start.saturating_add(i as u64).checked_sub(cd_size)?;
    // the central directory's first header, when the tail holds it (a directory larger than the tail is taken on
    // the end record's word; the zip reader validates it on open)
    match cd_at.checked_sub(tail_start) {
        Some(k) => (le_u32(tail, usize::try_from(k).ok()?) == Some(0x0201_4B50)).then_some(cd_at),
        None => Some(cd_at),
    }
}

/// Where a PE's zip is: the `_winzip_` section holding the central directory, or the overlay when the directory lies
/// in it.
fn pe_zip(head: &[u8], tail: &[u8], len: u64) -> Option<ZipWindow> {
    let pe = crate::pe::parse(head, len).ok()?;
    let cd = zip_directory_at(tail, len)?;
    if let Some(s) = pe.sections.iter().find(|s| &s.name == SECTION && s.raw_size > 0) {
        let start = u64::from(s.raw_ptr);
        let end = start.checked_add(u64::from(s.raw_size))?.min(len);
        return (start <= cd && cd < end).then_some(ZipWindow {
            range: start..end,
            section: true,
        });
    }
    (!pe.overlay.is_empty() && cd >= pe.overlay.start && cd < pe.overlay.end).then(|| ZipWindow {
        range: pe.overlay.clone(),
        section: false,
    })
}

/// Where an NE's zip is: its overlay, when the central directory lies in it.
fn ne_zip(head: &[u8], tail: &[u8], len: u64) -> Option<ZipWindow> {
    let ne = crate::ne::parse(head, len).ok()?;
    let cd = zip_directory_at(tail, len)?;
    (!ne.overlay.is_empty() && cd >= ne.overlay.start).then_some(ZipWindow {
        range: ne.overlay,
        section: false,
    })
}

/// Without a tail: whether a zip starts where the stub's image ends (`start`, within the head), after the WinZip
/// settings or at once.
fn zip_starts_at(head: &[u8], start: u64) -> bool {
    let Some(w) = usize::try_from(start).ok().and_then(|s| head.get(s..)) else {
        return false;
    };
    w.starts_with(b"PK\x03\x04") || settings(w).is_some_and(|s| s.winzip || s.folder.is_some())
}

/// Without a tail: the PE's `_winzip_` section, or its overlay, when a zip starts there.
fn pe_zip_head(head: &[u8], len: u64) -> Option<ZipWindow> {
    let pe = crate::pe::parse(head, len).ok()?;
    if let Some(s) = pe.sections.iter().find(|s| &s.name == SECTION && s.raw_size > 0) {
        let start = u64::from(s.raw_ptr);
        let end = start.checked_add(u64::from(s.raw_size))?.min(len);
        return zip_starts_at(head, start).then_some(ZipWindow {
            range: start..end,
            section: true,
        });
    }
    (!pe.overlay.is_empty() && zip_starts_at(head, pe.overlay.start)).then(|| ZipWindow {
        range: pe.overlay.clone(),
        section: false,
    })
}

/// Without a tail: the NE's overlay, when a zip starts there.
fn ne_zip_head(head: &[u8], len: u64) -> Option<ZipWindow> {
    let ne = crate::ne::parse(head, len).ok()?;
    (!ne.overlay.is_empty() && zip_starts_at(head, ne.overlay.start)).then_some(ZipWindow {
        range: ne.overlay,
        section: false,
    })
}

/// An opened self-extractor: the `@zip` view.
struct SfxContainer {
    src: Source,
    /// The zip itself: from its first local header (after the settings) to the window's end.
    zip: Range<u64>,
    views: Vec<ViewDesc>,
}

impl core::fmt::Debug for SfxContainer {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("SfxContainer")
            .field("zip", &self.zip)
            .finish_non_exhaustive()
    }
}

impl SfxContainer {
    fn open(src: &Source, window: ZipWindow) -> Result<SfxContainer, Error> {
        let head = read_upto(src, window.range.start, SETTINGS_MAX as u64)?;
        // the `@zip` view starts at the first local header, so that a zip reader probing only its head (a member
        // decoded from a stream, whose tail is not read ahead) finds one at 0
        let skip = settings(&head)
            .and_then(|_| head.windows(4).position(|w| w == b"PK\x03\x04"))
            .map_or(0, |p| p as u64);
        let zip = window.range.start.saturating_add(skip)..window.range.end;
        Ok(SfxContainer {
            src: src.clone(),
            zip,
            views: alloc::vec![ViewDesc {
                name: "zip",
                arg: None,
                facets: FacetSet::EMPTY,
            }],
        })
    }
}

impl Container for SfxContainer {
    fn entries(&self) -> &[Entry] {
        &[]
    }

    fn open_entry(&self, _i: usize, _ctx: &OpCtx<'_>) -> Result<(EntrySource, EntryOrigin), Error> {
        Err(Error::NotFound)
    }

    fn views(&self) -> &[ViewDesc] {
        &self.views
    }

    fn open_view(&self, i: usize, _arg: Option<&str>, _ctx: &OpCtx<'_>) -> Result<ViewContent, Error> {
        if i != 0 {
            return Err(Error::NotFound);
        }
        crate::pe::window_view(&self.src, &self.zip)
    }
}

/// The `installer.winzip-sfx` format.
#[derive(Clone, Copy, Debug, Default)]
pub struct WinzipSfxFormat;

impl Format for WinzipSfxFormat {
    fn id(&self) -> FormatId {
        WINZIP_SFX
    }

    fn role(&self) -> FormatRole {
        FormatRole::Transport
    }

    fn priority(&self) -> i16 {
        10
    }

    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
        match p.tail_or_whole() {
            Some(tail) => {
                if let Some(w) = pe_zip(p.head, tail, p.len) {
                    let why = if w.section {
                        "a `_winzip_` section"
                    } else {
                        "a zip end record after the image"
                    };
                    out.push(Candidate::new(WINZIP_SFX, 75, ProbeFit::Exact).because(why, Some(w.range)));
                }
            }
            // a member decoded from a stream (a self-extractor inside a zip): the open reads the end record
            None => {
                if let Some(w) = pe_zip_head(p.head, p.len) {
                    out.push(Candidate::new(WINZIP_SFX, 75, ProbeFit::Plausible).because(
                        "a zip where the image ends (the end record not read ahead)",
                        Some(w.range),
                    ));
                }
            }
        }
    }

    fn open(&self, src: &Source, _c: &Candidate, _ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        let head = read_upto(src, 0, 1 << 20)?;
        let tail_at = src.len().saturating_sub(64 << 10);
        let tail = read_upto(src, tail_at, 64 << 10)?;
        let w = pe_zip(&head, &tail, src.len()).ok_or_else(|| bad(WINZIP_SFX, 0, "a zip after the PE image"))?;
        Ok(Box::new(SfxContainer::open(src, w)?))
    }
}

/// The `installer.ne-zip-sfx` format.
#[derive(Clone, Copy, Debug, Default)]
pub struct NeZipSfxFormat;

impl Format for NeZipSfxFormat {
    fn id(&self) -> FormatId {
        NE_ZIP_SFX
    }

    fn role(&self) -> FormatRole {
        FormatRole::Transport
    }

    fn priority(&self) -> i16 {
        10
    }

    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
        match p.tail_or_whole() {
            Some(tail) => {
                if let Some(w) = ne_zip(p.head, tail, p.len) {
                    out.push(
                        Candidate::new(NE_ZIP_SFX, 75, ProbeFit::Exact)
                            .because("an NE whose overlay ends with a zip end record", Some(w.range)),
                    );
                }
            }
            None => {
                if let Some(w) = ne_zip_head(p.head, p.len) {
                    out.push(Candidate::new(NE_ZIP_SFX, 75, ProbeFit::Plausible).because(
                        "an NE whose overlay starts a zip (the end record not read ahead)",
                        Some(w.range),
                    ));
                }
            }
        }
    }

    fn open(&self, src: &Source, _c: &Candidate, _ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        let head = read_upto(src, 0, 1 << 20)?;
        let tail_at = src.len().saturating_sub(64 << 10);
        let tail = read_upto(src, tail_at, 64 << 10)?;
        let w = ne_zip(&head, &tail, src.len()).ok_or_else(|| bad(NE_ZIP_SFX, 0, "a zip after the NE image"))?;
        Ok(Box::new(SfxContainer::open(src, w)?))
    }
}

#[cfg(test)]
mod tests {
    use super::settings;

    #[test]
    fn winzip_settings_parse() {
        let s = settings(b"c:\\x\\abc-91\0\xa9 WinZip Computing, Inc.\0\0\0-win32 -le -d* -overwrite\0PK\x03\x04rest")
            .unwrap();
        assert_eq!(s.folder.as_deref(), Some("c:\\x\\abc-91"));
        assert!(s.winzip);
        assert_eq!(s.command.as_deref(), Some("-win32 -le -d* -overwrite"));
        let bare = settings(b"PK\x03\x04").unwrap();
        assert_eq!(bare, super::Settings::default());
        assert!(settings(b"\x01\x02\0PK\x03\x04").is_none());
        assert!(settings(b"no local header").is_none());
    }
}
