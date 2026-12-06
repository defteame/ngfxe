// SPDX-License-Identifier: MPL-2.0

//! Zip archives (`archive.zip`): the `no_std` zip-lite reader: the end record searched from the end, zip64,
//! the central directory as the listing, stored and deflated members.
//!
//! Listing is the central directory (PKWARE APPNOTE 4.3.12): names are CP437 unless general-purpose bit 11
//! says UTF-8; a name ending in `/` is a directory; zip64 extended information (header `0x0001`) supplies the
//! sizes and offsets the 32-bit fields mark `0xFFFFFFFF`. A prefix (an SFX stub, `zip -A` not run) shifts every
//! offset: the shift is `EOCD offset − CD size − recorded CD offset`, used when the central directory is found
//! there and not at the recorded offset. The opposite case is a cut: a window over a self-extractor's zip whose
//! offsets were rewritten to count the stub before it (`zip -A`), so every recorded offset is larger than the
//! window's; the cut is `recorded CD offset − (EOCD offset − CD size)`, subtracted from every offset. All 99 zip
//! self-extractors of the DCT-3 corpus record file offsets (the `_winzip_` sections, the WinZip SE
//! overlays, the 16-bit NE ones), so their `@zip` windows open with a cut.
//!
//! Members: stored members are windows of the file; deflated members are progressive streams (raw DEFLATE
//! through `ngfxe-fw-codec`'s `InflateFactory` and its 64 KiB ring, about 1 MiB per step) of exactly the recorded size
//! (`End::Exact`). A member whose general-purpose bit 0 is set is ZipCrypto (the CDMA NFP packages,
//! `archive.zip.nfp`): listed, and reading it is `KeyRequired` (`ZIP0002`). Other methods are listed and unsupported
//! (`ZIP0003`).
//!
//! Integrity: the central directory lists each member's CRC-32 (`ZipCrc`), which needs the whole member; the reader
//! does not check it (the tests hold every member to it: the archive's 195 outer zips, 2,302 members, 0 CRC errors). A
//! local header that disagrees with the central directory (signature, name) makes that member unreadable; the others
//! stay readable.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use ngfxe_bytes::Window;
use ngfxe_bytes::endian::{le_u16, le_u32, le_u64};
use ngfxe_fw_codec::deflate::{self, InflateFactory};
use ngfxe_fw_core::diag::codes;
use ngfxe_fw_core::entry::{Entry, EntryOrigin, EntrySource, Name, NameEnc, StreamSpec};
use ngfxe_fw_core::format::{Candidate, Container, Format, FormatRole, Probe, ProbeFit};
use ngfxe_fw_core::read::{bad, read_upto, short};
use ngfxe_fw_core::{CipherId, CodecId, Diagnostic, Error, FormatId, Limits, OpCtx, Source};

/// `archive.zip`.
pub const ZIP: FormatId = FormatId::new("archive.zip");

/// The end record's signature.
const EOCD_SIG: u32 = 0x0605_4B50;
/// The end record's length before its comment.
const EOCD_LEN: usize = 22;
const ZIP64_LOCATOR_SIG: u32 = 0x0706_4B50;
const ZIP64_LOCATOR_LEN: u64 = 20;
const ZIP64_EOCD_SIG: u32 = 0x0606_4B50;
const ZIP64_EOCD_LEN: usize = 56;
/// The zip64 locator and end record together: what lies between the directory and the end record of a zip64.
const ZIP64_RECORDS_LEN: u64 = ZIP64_LOCATOR_LEN + ZIP64_EOCD_LEN as u64;
/// A central directory header's signature.
pub(crate) const CDH_SIG: u32 = 0x0201_4B50;
/// A central directory header's length before its name.
pub(crate) const CDH_LEN: usize = 46;
/// A local header's signature.
pub(crate) const LFH_SIG: u32 = 0x0403_4B50;
/// A local header's length before its name.
pub(crate) const LFH_LEN: usize = 30;
/// The end record's comment is at most 65,535 bytes.
const TAIL_MAX: u64 = EOCD_LEN as u64 + 65_535;
/// The largest central directory read (95,995 nested entries measured fit in a few MiB).
const CD_MAX: u64 = 256 << 20;

/// Stored.
pub const METHOD_STORED: u16 = 0;
/// Deflated.
pub const METHOD_DEFLATE: u16 = 8;

/// One member of the central directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    /// The name (CP437, or UTF-8 by flag bit 11).
    pub name: Name,
    /// The compression method.
    pub method: u16,
    /// The general-purpose flags.
    pub flags: u16,
    /// The CRC-32 of the uncompressed data.
    pub crc32: u32,
    /// The compressed size.
    pub compressed: u64,
    /// The uncompressed size.
    pub size: u64,
    /// Where its local header is (in the file, the prefix shift applied).
    pub local: u64,
    /// The DOS `(date, time)`.
    pub dos_date_time: (u16, u16),
}

impl Member {
    /// Whether it is a directory (a name ending in `/`).
    #[must_use]
    pub fn is_dir(&self) -> bool {
        self.name.raw().last() == Some(&b'/')
    }

    /// Whether it is encrypted (ZipCrypto or stronger: flag bit 0).
    #[must_use]
    pub fn encrypted(&self) -> bool {
        self.flags & 1 != 0
    }
}

/// A parsed central directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Directory {
    /// The members, in central-directory order.
    pub members: Vec<Member>,
    /// Where the central directory is in the file.
    pub cd_offset: u64,
    /// Its size.
    pub cd_size: u64,
    /// The prefix shift (0 unless the zip follows a prefix its offsets do not count).
    pub shift: u64,
    /// The cut (0 unless the zip's offsets count a prefix the source does not hold: a self-extractor's window).
    pub cut: u64,
    /// Where the end record is.
    pub eocd: u64,
    /// Whether the zip64 end record was used.
    pub zip64: bool,
}

/// The end record's fields: `(entries, cd size, cd offset)` and where it is.
struct End {
    at: u64,
    entries: u64,
    cd_size: u64,
    cd_offset: u64,
    zip64: bool,
}

/// The last end record in `tail` (a file's last bytes) whose comment fits before the end: its offset in `tail`.
pub(crate) fn end_record_in(tail: &[u8]) -> Option<usize> {
    (0..tail.len().saturating_sub(EOCD_LEN - 1)).rev().find(|&i| {
        le_u32(tail, i) == Some(EOCD_SIG)
            && le_u16(tail, i.saturating_add(20))
                .is_some_and(|c| i.saturating_add(EOCD_LEN).saturating_add(usize::from(c)) <= tail.len())
    })
}

/// Finds the end record in the file's tail (the last one whose comment fits the file).
fn find_end(src: &Source) -> Result<End, Error> {
    let len = src.len();
    let start = len.saturating_sub(TAIL_MAX);
    let tail = read_upto(src, start, TAIL_MAX)?;
    if tail.len() < EOCD_LEN {
        return Err(short(ZIP, 0, EOCD_LEN as u64));
    }
    let i = end_record_in(&tail).ok_or_else(|| bad(ZIP, len, "end of central directory record"))?;
    let entries = u64::from(le_u16(&tail, i.saturating_add(10)).unwrap_or(0));
    let cd_size = u64::from(le_u32(&tail, i.saturating_add(12)).unwrap_or(0));
    let cd_offset = u64::from(le_u32(&tail, i.saturating_add(16)).unwrap_or(0));
    let mut end = End {
        at: start.saturating_add(i as u64),
        entries,
        cd_size,
        cd_offset,
        zip64: false,
    };
    if entries == 0xFFFF || cd_size == 0xFFFF_FFFF || cd_offset == 0xFFFF_FFFF {
        zip64_end(src, &mut end)?;
    }
    Ok(end)
}

/// Reads the zip64 end record through its locator (just before the end record).
fn zip64_end(src: &Source, end: &mut End) -> Result<(), Error> {
    let at = end
        .at
        .checked_sub(ZIP64_LOCATOR_LEN)
        .ok_or_else(|| bad(ZIP, end.at, "zip64 end locator"))?;
    let loc = read_upto(src, at, ZIP64_LOCATOR_LEN)?;
    if le_u32(&loc, 0) != Some(ZIP64_LOCATOR_SIG) {
        return Err(bad(ZIP, at, "zip64 end locator"));
    }
    let rec = le_u64(&loc, 8).ok_or_else(|| short(ZIP, at, 8))?;
    let b = read_upto(src, rec, ZIP64_EOCD_LEN as u64)?;
    if le_u32(&b, 0) != Some(ZIP64_EOCD_SIG) || b.len() < ZIP64_EOCD_LEN {
        return Err(bad(ZIP, rec, "zip64 end record"));
    }
    end.entries = le_u64(&b, 32).unwrap_or(0);
    end.cd_size = le_u64(&b, 40).unwrap_or(0);
    end.cd_offset = le_u64(&b, 48).unwrap_or(0);
    end.zip64 = true;
    Ok(())
}

/// The zip64 extended information of a central header: the fields whose 32-bit value is `0xFFFFFFFF`, in order.
fn zip64_extra(extra: &[u8], size: &mut u64, compressed: &mut u64, local: &mut u64) {
    let mut p = 0usize;
    while let (Some(id), Some(n)) = (le_u16(extra, p), le_u16(extra, p.saturating_add(2))) {
        let body_at = p.saturating_add(4);
        let body = extra
            .get(body_at..body_at.saturating_add(usize::from(n)))
            .unwrap_or_default();
        if id == 1 {
            let mut q = 0usize;
            for field in [size, compressed, local] {
                if *field == 0xFFFF_FFFF {
                    if let Some(v) = le_u64(body, q) {
                        *field = v;
                    }
                    q = q.saturating_add(8);
                }
            }
            return;
        }
        p = body_at.saturating_add(usize::from(n));
    }
}

/// Parses the central directory of the zip in `src`.
///
/// # Errors
/// `Error::Format` (`archive.zip`) for a missing end record or a directory that does not parse; `Error::Limit`
/// for more entries than `limits` allow.
pub fn read_directory(src: &Source, limits: &Limits) -> Result<Directory, Error> {
    let end = find_end(src)?;
    if end.entries > limits.max_entries {
        return Err(Error::Limit {
            what: "entries per container",
            limit: limits.max_entries,
            needed: end.entries,
        });
    }
    if end.cd_size > CD_MAX || end.cd_size > end.at {
        return Err(bad(ZIP, end.at, "central directory size"));
    }
    // the directory ends where the end record (or the zip64 records) begin; a prefix shifts every offset
    let dir_end = if end.zip64 {
        end.at.saturating_sub(ZIP64_RECORDS_LEN)
    } else {
        end.at
    };
    let natural = dir_end.saturating_sub(end.cd_size);
    let cdh_at = |at: u64| {
        at.checked_add(4).is_some_and(|e| e <= src.len())
            && read_upto(src, at, 4).ok().and_then(|b| le_u32(&b, 0)) == Some(CDH_SIG)
    };
    let (cd_offset, shift, cut) = if end.entries == 0 || cdh_at(end.cd_offset) {
        (end.cd_offset, 0, 0)
    } else if natural >= end.cd_offset {
        (natural, natural.saturating_sub(end.cd_offset), 0)
    } else if cdh_at(natural) {
        // the offsets count a prefix this source does not hold (a window over a self-extractor's zip)
        (natural, 0, end.cd_offset.saturating_sub(natural))
    } else {
        return Err(bad(ZIP, end.at, "central directory offset"));
    };
    let cd = read_upto(src, cd_offset, end.cd_size)?;
    if (cd.len() as u64) < end.cd_size {
        return Err(short(ZIP, cd_offset, end.cd_size.saturating_sub(cd.len() as u64)));
    }
    let mut members = Vec::new();
    members
        .try_reserve(usize::try_from(end.entries.min((cd.len() / CDH_LEN) as u64)).unwrap_or(0))
        .map_err(|_| Error::NoMem { wanted: end.entries })?;
    let mut p = 0usize;
    for _ in 0..end.entries {
        let at = cd_offset.saturating_add(p as u64);
        if le_u32(&cd, p) != Some(CDH_SIG) {
            return Err(bad(ZIP, at, "central directory header signature"));
        }
        let h = cd
            .get(p..p.saturating_add(CDH_LEN))
            .ok_or_else(|| short(ZIP, at, CDH_LEN as u64))?;
        let field16 = |o: usize| le_u16(h, o).unwrap_or(0);
        let field32 = |o: usize| le_u32(h, o).unwrap_or(0);
        let (flags, method, time, date) = (field16(8), field16(10), field16(12), field16(14));
        let crc32 = field32(16);
        let mut compressed = u64::from(field32(20));
        let mut size = u64::from(field32(24));
        let (nlen, xlen, comment_len) = (
            usize::from(field16(28)),
            usize::from(field16(30)),
            usize::from(field16(32)),
        );
        let mut local = u64::from(field32(42));
        let name_at = p.saturating_add(CDH_LEN);
        let raw = cd
            .get(name_at..name_at.saturating_add(nlen))
            .ok_or_else(|| short(ZIP, at, CDH_LEN.saturating_add(nlen) as u64))?;
        let extra = cd
            .get(name_at.saturating_add(nlen)..name_at.saturating_add(nlen).saturating_add(xlen))
            .ok_or_else(|| short(ZIP, at, CDH_LEN.saturating_add(nlen).saturating_add(xlen) as u64))?;
        zip64_extra(extra, &mut size, &mut compressed, &mut local);
        let enc = if flags & 0x0800 != 0 {
            NameEnc::Utf8
        } else {
            NameEnc::Cp437
        };
        let local = local
            .checked_add(shift)
            .and_then(|l| l.checked_sub(cut))
            .filter(|l| *l < src.len())
            .ok_or_else(|| bad(ZIP, at, "local header offset"))?;
        members.push(Member {
            name: Name::decode(raw, enc),
            method,
            flags,
            crc32,
            compressed,
            size,
            local,
            dos_date_time: (date, time),
        });
        p = name_at
            .saturating_add(nlen)
            .saturating_add(xlen)
            .saturating_add(comment_len);
    }
    Ok(Directory {
        members,
        cd_offset,
        cd_size: end.cd_size,
        shift,
        cut,
        eocd: end.at,
        zip64: end.zip64,
    })
}

// ---- the members ---------------------------------------------------------------------------------------------------

/// The start of a member's data: its local header checked against the central directory.
pub(crate) fn data_start(src: &Source, m: &Member) -> Result<u64, Error> {
    let h = read_upto(src, m.local, LFH_LEN as u64)?;
    if le_u32(&h, 0) != Some(LFH_SIG) {
        return Err(bad(ZIP, m.local, "local header signature"));
    }
    let nlen = u64::from(le_u16(&h, 26).unwrap_or(0));
    let xlen = u64::from(le_u16(&h, 28).unwrap_or(0));
    let name = read_upto(src, m.local.saturating_add(LFH_LEN as u64), nlen)?;
    if name != m.name.raw() {
        return Err(Error::Mismatch {
            node: None,
            what: format!("the local header of {} names another file", m.name.display()).into(),
        });
    }
    let start = m
        .local
        .saturating_add(LFH_LEN as u64)
        .saturating_add(nlen)
        .saturating_add(xlen);
    if start.checked_add(m.compressed).is_none_or(|e| e > src.len()) {
        return Err(short(ZIP, start, m.compressed));
    }
    Ok(start)
}

/// A member's stored bytes (compressed, or encrypted) and where they start in the file: [`data_start`]'s window.
pub(crate) fn member_data(src: &Source, m: &Member) -> Result<(u64, Source), Error> {
    let start = data_start(src, m)?;
    Ok((start, Arc::new(Window::new(src.clone(), start, m.compressed)?)))
}

// ---- the container and the format ----------------------------------------------------------------------------------

/// An opened zip.
pub struct ZipContainer {
    src: Source,
    dir: Directory,
    entries: Vec<Entry>,
    diags: Vec<Diagnostic>,
}

impl core::fmt::Debug for ZipContainer {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("ZipContainer")
            .field("members", &self.dir.members.len())
            .finish_non_exhaustive()
    }
}

impl ZipContainer {
    /// Opens the zip in `src`.
    ///
    /// # Errors
    /// As [`read_directory`].
    pub fn open(src: &Source, ctx: &OpCtx<'_>) -> Result<ZipContainer, Error> {
        let dir = read_directory(src, ctx.limits)?;
        let mut diags = Vec::new();
        let mut entries = Vec::with_capacity(dir.members.len());
        for m in &dir.members {
            if m.is_dir() {
                entries.push(Entry::dir(m.name.clone()));
                continue;
            }
            if m.encrypted() {
                diags.push(codes::ZIP0002.diag(String::from(m.name.display())));
            } else if m.method != METHOD_STORED && m.method != METHOD_DEFLATE {
                diags.push(codes::ZIP0003.diag(format!("{}: method {}", m.name.display(), m.method)));
            }
            entries.push(Entry::file(m.name.clone(), m.size));
        }
        Ok(ZipContainer {
            src: src.clone(),
            dir,
            entries,
            diags,
        })
    }

    /// The central directory.
    #[must_use]
    pub fn directory(&self) -> &Directory {
        &self.dir
    }
}

impl Container for ZipContainer {
    fn entries(&self) -> &[Entry] {
        &self.entries
    }

    fn open_entry(&self, i: usize, _ctx: &OpCtx<'_>) -> Result<(EntrySource, EntryOrigin), Error> {
        let m = self.dir.members.get(i).ok_or(Error::NotFound)?;
        if m.is_dir() {
            return Err(Error::NotFound);
        }
        if m.encrypted() {
            return Err(Error::KeyRequired {
                node: None,
                cipher: CipherId::ZIPCRYPTO,
            });
        }
        let (start, data) = member_data(&self.src, m)?;
        match m.method {
            METHOD_STORED => {
                if m.compressed != m.size {
                    return Err(bad(ZIP, m.local, "stored member sizes"));
                }
                Ok((EntrySource::Bytes(data), EntryOrigin::Window { offset: start }))
            }
            METHOD_DEFLATE => Ok((
                EntrySource::Stream(StreamSpec {
                    len: m.size,
                    codec: CodecId::DEFLATE,
                    factory: Box::new(InflateFactory::new(data, m.size, deflate::End::Exact, "zip.inflate")),
                }),
                EntryOrigin::Decoded {
                    codec: CodecId::DEFLATE,
                    input: start..start.saturating_add(m.compressed),
                },
            )),
            other => Err(Error::unsupported(
                Some(ZIP),
                &format!("zip compression method {other}"),
            )),
        }
    }

    fn diagnostics(&self) -> &[Diagnostic] {
        &self.diags
    }
}

/// The `archive.zip` format.
#[derive(Clone, Copy, Debug, Default)]
pub struct ZipFormat;

impl Format for ZipFormat {
    fn id(&self) -> FormatId {
        ZIP
    }

    fn role(&self) -> FormatRole {
        FormatRole::Transport
    }

    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
        if le_u32(p.head, 0) == Some(LFH_SIG) {
            out.push(Candidate::new(ZIP, 80, ProbeFit::Exact).because("a local file header at 0", Some(0..4)));
            return;
        }
        if p.head.starts_with(b"MZ") {
            return; // a self-extractor is a PE first; its zip is read through the overlay
        }
        // an end record in the tail: a zip after a prefix
        if let Some(i) = end_record_in(p.tail) {
            let at = p.len.saturating_sub(p.tail.len() as u64).saturating_add(i as u64);
            out.push(Candidate::new(ZIP, 60, ProbeFit::Exact).because(
                "an end-of-central-directory record in the tail",
                Some(at..at.saturating_add(EOCD_LEN as u64)),
            ));
        }
    }

    fn open(&self, src: &Source, _c: &Candidate, ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        Ok(Box::new(ZipContainer::open(src, ctx)?))
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::zip64_extra;

    #[test]
    fn zip64_extra_fields_fill_the_marked_values_in_order() {
        let mut extra = Vec::new();
        extra.extend_from_slice(&0x9999u16.to_le_bytes());
        extra.extend_from_slice(&2u16.to_le_bytes());
        extra.extend_from_slice(&[0, 0]);
        extra.extend_from_slice(&1u16.to_le_bytes());
        extra.extend_from_slice(&16u16.to_le_bytes());
        extra.extend_from_slice(&(5u64 << 32).to_le_bytes());
        extra.extend_from_slice(&(7u64 << 32).to_le_bytes());
        let (mut size, mut comp, mut local) = (0xFFFF_FFFF, 10, 0xFFFF_FFFF);
        zip64_extra(&extra, &mut size, &mut comp, &mut local);
        assert_eq!((size, comp, local), (5 << 32, 10, 7 << 32));
    }
}
