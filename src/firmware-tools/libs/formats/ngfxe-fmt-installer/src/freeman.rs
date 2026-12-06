// SPDX-License-Identifier: MPL-2.0

//! Freeman installers (`installer.freeman`): the DCT-3 flash-file packages of 1999–2004, a 16-bit NE or a 32-bit PE
//! stub carrying an install program and a gzip-compressed package whose file table names every file. Read as data,
//! never executed.
//!
//! ```text
//! file      stub (NE or PE) ‖ zero padding ‖ trailer(16) ‖ FI record ‖ install program ‖ gzip member … to EOF
//! trailer   NE: "NB02" ‖ FF × 12            PE: u32 ‖ u16 0x0020 ‖ u16 ‖ u32 total length ‖ u32 0
//!           (the stub's own length, the trailer included: a PE trailer's length field equals the trailer's end)
//! FI        "FI" ‖ a NUL-terminated message ("Copying temporary support file. …"), fixed fields; the install
//!           program's length L is a u32 at FI + 0x56 (NE) / FI + 0x5A (PE) and its bytes start at FI + 0x130 (NE)
//!           / FI + 0x134 (PE); the program ends with a trailer of its own
//! package   one gzip member per part (FLG 0, OS 0 or 11), concatenated they are the package:
//!             member 0   the package's setup program (an NE or PE ending with a trailer)
//!             member 1   the package header: tag 0x10 (NE) / 0x20 (PE), the title (a Pascal string at 39 / 49),
//!                        a u16 (+2 padding in the 32-bit layout), a u32 record count, then the records:
//!                        NE {u16 flags, u32, u32 size, u32 compressed} / PE {u16 flags, u16, u32, u32, u32 size,
//!                        u32 compressed}, each followed by two Pascal strings: the source path and the file name
//!             member 2…  the stored files, in record order: a record whose compressed size is the next member's
//!                        length and whose size is that member's ISIZE is stored there
//! ```
//!
//! Measured on the DCT-3 corpus: 36 installers, 24 NE and 12 PE; every stub trailer, FI record and program trailer
//! as above; every table record with a compressed size matched to its member in order, the members consumed exactly to
//! EOF on 34. The records not stored are the install program (the outer attachment), the build-machine source entries
//! of the support files (compressed size 0) and, on the 6 packages that list the support files twice, the second group
//! (`PE0101`). A zero gap after member 1 on 11 installers (1–44 bytes on the 9 complete ones: the header member written
//! into reserved space, `PE0103`); one member that does not inflate (its `GzipCrc` fails); two downloads cut short
//! (`PE0102`: the files past the cut stay listed and unreadable, the container `Partial`).
//!
//! Entries are the stored files by their table names, each the inflated gzip member (a stream of the table's
//! size); checks are `GzipCrc` for the two parts inflated at open. A file's own `GzipCrc` is its member's trailer
//! ([`FreemanContainer::member`]), which the reader does not check. The source paths name build machines and people's
//! drives (private): they are kept out of every name.

use alloc::boxed::Box;
use alloc::format;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::ops::Range;

use ngfxe_bytes::endian::{le_u16, le_u32};
use ngfxe_bytes::{Unreadable, Window};
use ngfxe_fw_codec::CodecLimits;
use ngfxe_fw_codec::deflate::{End, InflateFactory, Inflater, SourceEnd};
use ngfxe_fw_codec::gzip::{FCOMMENT, FEXTRA, FHCRC, FNAME, HEADER_LEN, MAGIC, RESERVED, TRAILER_LEN, trailer_ok};
use ngfxe_fw_core::diag::codes;
use ngfxe_fw_core::entry::{Entry, EntryOrigin, EntrySource, Name, NameEnc, StreamSpec};
use ngfxe_fw_core::format::{Candidate, Container, Format, FormatRole, Probe, ProbeFit};
use ngfxe_fw_core::read::{bad, read_upto, short};
use ngfxe_fw_core::{
    Check, CheckKind, CodecId, Diagnostic, Error, FormatId, Gap, OpCtx, Outcome, Source, Span, Stage, Verdict,
};

use crate::read::cstr;

/// `installer.freeman`.
pub const FREEMAN: FormatId = FormatId::new("installer.freeman");

/// The NE stub's trailer.
pub const NE_TRAILER: [u8; 16] = *b"NB02\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF";
/// The FI record's magic.
pub const FI: &[u8; 2] = b"FI";
/// The longest zero padding skipped between a stub's image and its trailer, or between package members.
const PAD_MAX: u64 = 4096;
/// The largest part inflated at open (the setup program and the header: 0.4 MB and 0.12 MB measured).
const PART_MAX: u64 = 64 << 20;
/// The most table records.
const RECORDS_MAX: u32 = 100_000;

/// The two builds of the Freeman installer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flavour {
    /// The 16-bit NE build (`NB02` trailers, header tag `0x10`).
    Ne16,
    /// The 32-bit PE build (length trailers, header tag `0x20`).
    Pe32,
}

impl Flavour {
    /// Where the install program's length sits, from the FI record.
    const fn length_at(self) -> u64 {
        match self {
            Flavour::Ne16 => 0x56,
            Flavour::Pe32 => 0x5A,
        }
    }

    /// Where the install program starts, from the FI record.
    const fn program_at(self) -> u64 {
        match self {
            Flavour::Ne16 => 0x130,
            Flavour::Pe32 => 0x134,
        }
    }

    /// The package header's tag.
    #[must_use]
    pub const fn header_tag(self) -> u8 {
        match self {
            Flavour::Ne16 => 0x10,
            Flavour::Pe32 => 0x20,
        }
    }
}

/// Whether `t` (16 bytes at file offset `at`) is a Freeman trailer of `flavour`.
#[must_use]
pub fn is_trailer(t: &[u8], at: u64, flavour: Flavour) -> bool {
    match flavour {
        Flavour::Ne16 => t.get(..16) == Some(&NE_TRAILER[..]),
        Flavour::Pe32 => {
            le_u16(t, 4) == Some(0x20)
                && le_u32(t, 12) == Some(0)
                && le_u32(t, 8).is_some_and(|len| u64::from(len) == at.saturating_add(16))
        }
    }
}

/// The outer layout of a Freeman installer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stub {
    /// The stub's build.
    pub flavour: Flavour,
    /// Where the stub's image ends (headers and sections or segments).
    pub image_end: u64,
    /// Where its trailer is.
    pub trailer_at: u64,
    /// Where the FI record starts.
    pub fi_at: u64,
    /// The install program's bytes.
    pub program: Range<u64>,
}

impl Stub {
    /// Where the package's first gzip member starts.
    #[must_use]
    pub fn package_at(&self) -> u64 {
        self.program.end
    }
}

/// Finds the Freeman layout in `head` (the file's first bytes: 64 KiB hold both builds' FI record and the program's
/// length) of a file of `len` bytes, given the stub's image end. `None` when any step fails: the trailer after zero
/// padding, the FI record, the program inside the file and starting with `MZ`.
#[must_use]
pub fn detect(head: &[u8], len: u64, image_end: u64, flavour: Flavour) -> Option<Stub> {
    let mut at = image_end;
    while head.get(usize::try_from(at).ok()?) == Some(&0) && at < image_end.saturating_add(PAD_MAX) {
        at = at.checked_add(1)?;
    }
    // after the zero padding, the trailer (neither build's trailer starts with a zero byte on any of the 36)
    let t = head.get(usize::try_from(at).ok()?..usize::try_from(at.checked_add(16)?).ok()?)?;
    if !is_trailer(t, at, flavour) {
        return None;
    }
    let fi_at = at.checked_add(16)?;
    let fi = usize::try_from(fi_at).ok()?;
    if head.get(fi..fi.checked_add(2)?) != Some(&FI[..]) {
        return None;
    }
    let l = u64::from(le_u32(
        head,
        usize::try_from(fi_at.checked_add(flavour.length_at())?).ok()?,
    )?);
    let start = fi_at.checked_add(flavour.program_at())?;
    let end = start.checked_add(l)?;
    if end > len || head.get(usize::try_from(start).ok()?..usize::try_from(start).ok()?.checked_add(2)?) != Some(b"MZ")
    {
        return None;
    }
    Some(Stub {
        flavour,
        image_end,
        trailer_at: at,
        fi_at,
        program: start..end,
    })
}

// ---- the package ----------------------------------------------------------------------------------------------------

/// One table record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    /// Its flags word.
    pub flags: u16,
    /// The expanded size.
    pub size: u32,
    /// The compressed size (the gzip member's length; 0 = not in this package).
    pub compressed: u32,
    /// The file name (the second Pascal string).
    pub name: Vec<u8>,
    /// The source path's length (the path itself is private and not kept).
    pub path_len: u8,
}

/// The package header (member 1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table {
    /// The title (`<designator> Product Support`, …).
    pub title: Vec<u8>,
    /// The records, in order.
    pub records: Vec<Record>,
    /// Where the records end in the header part.
    pub end: usize,
}

/// Parses the package header of `flavour` from `part` (member 1, inflated).
///
/// # Errors
/// `Error::Format` for a wrong tag, a count above the limit, or records that run past the part.
pub fn table(part: &[u8], flavour: Flavour) -> Result<Table, Error> {
    if part.first() != Some(&flavour.header_tag()) {
        return Err(bad(FREEMAN, 0, "package header tag"));
    }
    let (title_at, pad, rec_len) = match flavour {
        Flavour::Ne16 => (39usize, 0usize, 14usize),
        Flavour::Pe32 => (49, 2, 20),
    };
    let pstr = |at: usize| -> Option<(&[u8], usize)> {
        let n = usize::from(*part.get(at)?);
        let from = at.saturating_add(1);
        Some((part.get(from..)?.get(..n)?, from.saturating_add(n)))
    };
    let (title, mut p) = pstr(title_at).ok_or_else(|| bad(FREEMAN, title_at as u64, "package title"))?;
    p = p.saturating_add(2).saturating_add(pad);
    let count = le_u32(part, p).ok_or_else(|| bad(FREEMAN, p as u64, "record count"))?;
    if count > RECORDS_MAX {
        return Err(bad(FREEMAN, p as u64, "record count"));
    }
    p = p.saturating_add(4);
    let mut records = Vec::new();
    for _ in 0..count {
        let r = part
            .get(p..p.saturating_add(rec_len))
            .ok_or_else(|| bad(FREEMAN, p as u64, "record"))?;
        let flags = le_u16(r, 0).unwrap_or(0);
        let (size, compressed) = match flavour {
            Flavour::Ne16 => (le_u32(r, 6).unwrap_or(0), le_u32(r, 10).unwrap_or(0)),
            Flavour::Pe32 => (le_u32(r, 12).unwrap_or(0), le_u32(r, 16).unwrap_or(0)),
        };
        let (path, q) = pstr(p.saturating_add(rec_len)).ok_or_else(|| bad(FREEMAN, p as u64, "record source path"))?;
        let (name, q) = pstr(q).ok_or_else(|| bad(FREEMAN, p as u64, "record file name"))?;
        records.push(Record {
            flags,
            size,
            compressed,
            name: name.to_vec(),
            path_len: u8::try_from(path.len()).unwrap_or(u8::MAX),
        });
        p = q;
    }
    Ok(Table {
        title: title.to_vec(),
        records,
        end: p,
    })
}

/// A gzip member of the package: where it is and what its trailer says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    /// The member's bytes in the file.
    pub range: Range<u64>,
    /// Its DEFLATE stream's start.
    pub deflate_at: u64,
    /// The trailer's CRC-32.
    pub crc32: u32,
    /// The trailer's ISIZE.
    pub isize: u32,
}

/// Reads the header of the gzip member at `at` (10 bytes and the optional fields): where its DEFLATE stream starts.
/// Lighter than `ngfxe_fw_codec::gzip::member_header`: one 1 KiB read, `FHCRC` skipped without its check, and an
/// `FEXTRA` or `FHCRC` that runs past the read left to the inflation that follows.
fn member_start(src: &Source, at: u64) -> Result<u64, Error> {
    let h = read_upto(src, at, 1024)?;
    if h.get(..3) != Some(&MAGIC[..]) {
        return Err(bad(FREEMAN, at, "gzip member magic"));
    }
    let flags = h.get(3).copied().unwrap_or(0);
    if flags & RESERVED != 0 {
        return Err(bad(FREEMAN, at.saturating_add(3), "gzip reserved flags"));
    }
    let mut p = HEADER_LEN;
    if flags & FEXTRA != 0 {
        let xlen = usize::from(le_u16(&h, p).ok_or_else(|| bad(FREEMAN, at, "gzip FEXTRA"))?);
        p = p.saturating_add(2).saturating_add(xlen);
    }
    for bit in [FNAME, FCOMMENT] {
        if flags & bit != 0 {
            (_, p) = cstr(&h, p, h.len()).ok_or_else(|| bad(FREEMAN, at, "gzip FNAME/FCOMMENT"))?;
        }
    }
    if flags & FHCRC != 0 {
        p = p.saturating_add(2);
    }
    Ok(at.saturating_add(p as u64))
}

/// Inflates the member at `at` whole (bounded by `PART_MAX`): its output, where it ends, and its trailer.
fn inflate_member(src: &Source, at: u64, ctx: &OpCtx<'_>) -> Result<(Vec<u8>, Member), Error> {
    let start = member_start(src, at)?;
    let limits = CodecLimits {
        output: PART_MAX,
        ..CodecLimits::from_limits(ctx.limits)
    };
    let mut inf = Inflater::new(&limits).map_err(|e| e.into_format_error(FREEMAN, start))?;
    let mut out = Vec::new();
    let total = src.len();
    let truncated = || short(FREEMAN, at, TRAILER_LEN);
    // a header whose optional fields run past the end of the file leaves no stream
    if start >= total {
        return Err(truncated());
    }
    let pos = match inf.read_from(src, start, ctx, Stage("freeman.part"), &mut |b| {
        out.extend_from_slice(b)
    })? {
        SourceEnd::At(end) => end,
        SourceEnd::Short => return Err(truncated()),
        SourceEnd::Failed { at: read_at, error } => return Err(error.into_format_error(FREEMAN, read_at)),
    };
    let t = read_upto(src, pos, TRAILER_LEN)?;
    let (crc32, isize) = (
        le_u32(&t, 0).ok_or_else(|| bad(FREEMAN, pos, "gzip trailer"))?,
        le_u32(&t, 4).ok_or_else(|| bad(FREEMAN, pos, "gzip trailer"))?,
    );
    Ok((
        out,
        Member {
            range: at..pos.saturating_add(TRAILER_LEN),
            deflate_at: start,
            crc32,
            isize,
        },
    ))
}

/// Skips zero padding (at most `PAD_MAX` bytes) from `at`.
fn skip_zeros(src: &Source, at: u64) -> Result<u64, Error> {
    let b = read_upto(src, at, PAD_MAX)?;
    Ok(at.saturating_add(b.iter().take_while(|&&c| c == 0).count() as u64))
}

/// What became of one table record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Placement {
    /// Stored in this member.
    Stored(Member),
    /// Stored past the end of a download cut short: listed, unreadable.
    Lost,
    /// Not in this package (the install program, a source entry, a second group of support files).
    NotStored,
}

/// The opened installer.
pub struct FreemanContainer {
    src: Source,
    stub: Stub,
    table: Table,
    parts: [Member; 2],
    placements: Vec<Placement>,
    entries: Vec<Entry>,
    /// Entry index → record index.
    entry_record: Vec<usize>,
    gap: Option<(u64, u64)>,
    truncated: bool,
    checks: Vec<Check>,
    diags: Vec<Diagnostic>,
}

impl core::fmt::Debug for FreemanContainer {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("FreemanContainer")
            .field("flavour", &self.stub.flavour)
            .field("records", &self.table.records.len())
            .field("entries", &self.entries.len())
            .field("truncated", &self.truncated)
            .finish_non_exhaustive()
    }
}

impl FreemanContainer {
    /// Opens the installer in `src` with the outer layout `stub`: inflates the package's first two members (the
    /// setup program and the header), parses the table, and lays the stored records onto the members.
    ///
    /// # Errors
    /// `Error::Format` when the parts or the table do not parse.
    pub fn open(src: &Source, stub: Stub, ctx: &OpCtx<'_>) -> Result<FreemanContainer, Error> {
        let mut checks = Vec::new();
        let mut diags = Vec::new();
        // member 0: the package's setup program, ending with a trailer of the package's build
        let (setup, m0) = inflate_member(src, stub.package_at(), ctx)?;
        let tail_at = setup.len().saturating_sub(16);
        let flavour = stub.flavour;
        if !is_trailer(setup.get(tail_at..).unwrap_or_default(), tail_at as u64, flavour) {
            return Err(bad(FREEMAN, m0.range.start, "the setup program's trailer"));
        }
        checks.push(gzip_check(&setup, &m0));
        drop(setup);
        // member 1: the header
        let (header, m1) = inflate_member(src, m0.range.end, ctx)?;
        checks.push(gzip_check(&header, &m1));
        let table = table(&header, flavour)?;
        drop(header);
        // the stored records, in order; a zero gap is allowed after the header member only
        let mut pos = m1.range.end;
        let after = skip_zeros(src, pos)?;
        let gap = (after > pos).then_some((pos, after.saturating_sub(pos)));
        if let Some((at, n)) = gap {
            diags.push(codes::PE0103.diag(format!("{n} zero bytes after the header member (at {at:#x})")));
        }
        pos = after;
        let total = src.len();
        let mut placements = Vec::with_capacity(table.records.len());
        let mut truncated = false;
        let mut not_stored = 0usize;
        for r in &table.records {
            if truncated {
                placements.push(if r.compressed > 0 {
                    Placement::Lost
                } else {
                    Placement::NotStored
                });
                continue;
            }
            let c = u64::from(r.compressed);
            if c < 18 {
                placements.push(Placement::NotStored);
                continue;
            }
            let end = pos.saturating_add(c);
            if end > total {
                // a member cut by the end of the file: this and every later stored record are lost
                if pos < total && read_upto(src, pos, 3)?.as_slice() == MAGIC {
                    truncated = true;
                    placements.push(Placement::Lost);
                } else {
                    not_stored = not_stored.saturating_add(1);
                    placements.push(Placement::NotStored);
                }
                continue;
            }
            let t = read_upto(src, end.saturating_sub(TRAILER_LEN), TRAILER_LEN)?;
            let isize = le_u32(&t, 4).unwrap_or(!r.size);
            let next = read_upto(src, end, 3)?;
            let at_boundary = end == total || next.as_slice() == MAGIC;
            let magic = read_upto(src, pos, 3)?;
            if magic.as_slice() == MAGIC && isize == r.size && at_boundary {
                let deflate_at = member_start(src, pos)?;
                placements.push(Placement::Stored(Member {
                    range: pos..end,
                    deflate_at,
                    crc32: le_u32(&t, 0).unwrap_or(0),
                    isize,
                }));
                pos = end;
            } else {
                not_stored = not_stored.saturating_add(1);
                placements.push(Placement::NotStored);
            }
        }
        if not_stored > 0 {
            diags.push(codes::PE0101.diag(format!("{not_stored} records with a size name no member here")));
        }
        let lost = placements.iter().filter(|p| matches!(p, Placement::Lost)).count();
        let to_eof = pos == total && !truncated;
        if truncated {
            diags.push(codes::PE0102.diag(format!("the package is cut short: {lost} files lost")));
        } else if pos != total {
            diags.push(codes::PE0102.diag(format!(
                "{} bytes after the last stored member (at {pos:#x})",
                total.saturating_sub(pos)
            )));
        }
        checks.push(Check::new(
            CheckKind::ChainToEof,
            if to_eof { Verdict::Pass } else { Verdict::Fail },
        ));
        // the entries: stored and lost records, by their file names
        let mut entries = Vec::new();
        let mut entry_record = Vec::new();
        for (i, (r, p)) in table.records.iter().zip(&placements).enumerate() {
            if matches!(p, Placement::NotStored) {
                continue;
            }
            let mut e = Entry::file(Name::decode(&r.name, NameEnc::Cp1252), u64::from(r.size));
            if matches!(p, Placement::Lost) {
                e.checks.push(Check::new(CheckKind::ChainToEof, Verdict::Fail));
            }
            entries.push(e);
            entry_record.push(i);
        }
        Ok(FreemanContainer {
            src: src.clone(),
            stub,
            table,
            parts: [m0, m1],
            placements,
            entries,
            entry_record,
            gap,
            truncated,
            checks,
            diags,
        })
    }

    /// The outer layout.
    #[must_use]
    pub fn stub(&self) -> &Stub {
        &self.stub
    }

    /// The package header.
    #[must_use]
    pub fn table(&self) -> &Table {
        &self.table
    }

    /// What became of each record, in table order.
    #[must_use]
    pub fn placements(&self) -> &[Placement] {
        &self.placements
    }

    /// The setup program's and the header's members.
    #[must_use]
    pub fn parts(&self) -> &[Member; 2] {
        &self.parts
    }

    /// The zero gap after the header member: `(offset, length)`.
    #[must_use]
    pub fn gap(&self) -> Option<(u64, u64)> {
        self.gap
    }

    /// Whether the download is cut short.
    #[must_use]
    pub fn truncated(&self) -> bool {
        self.truncated
    }

    /// The record entry `i` lists.
    #[must_use]
    pub fn entry_record(&self, i: usize) -> Option<&Record> {
        self.table.records.get(*self.entry_record.get(i)?)
    }

    /// The gzip member entry `i` is stored in: its trailer's CRC-32 and ISIZE are the file's `GzipCrc`.
    ///
    /// # Errors
    /// `NotFound` for an entry not listed; `Truncated` for a file the download lost.
    pub fn member(&self, i: usize) -> Result<&Member, Error> {
        let r = *self.entry_record.get(i).ok_or(Error::NotFound)?;
        match self.placements.get(r) {
            Some(Placement::Stored(m)) => Ok(m),
            _ => Err(short(
                FREEMAN,
                self.src.len(),
                self.entries.get(i).and_then(|e| e.len).unwrap_or(0),
            )),
        }
    }
}

fn gzip_check(out: &[u8], m: &Member) -> Check {
    let ok = trailer_ok(m.crc32, m.isize, crc32fast::hash(out), out.len() as u64);
    let mut c = Check::new(CheckKind::GzipCrc, if ok { Verdict::Pass } else { Verdict::Fail });
    c.span = Some(Span::here(m.range.clone()));
    c
}

impl Container for FreemanContainer {
    fn entries(&self) -> &[Entry] {
        &self.entries
    }

    fn open_entry(&self, i: usize, _ctx: &OpCtx<'_>) -> Result<(EntrySource, EntryOrigin), Error> {
        let len = self.entries.get(i).and_then(|e| e.len).unwrap_or(0);
        let r = *self.entry_record.get(i).ok_or(Error::NotFound)?;
        if matches!(self.placements.get(r), Some(Placement::Lost)) {
            // listed, unreadable: the listing never fails on a file the download lost
            return Ok((
                EntrySource::Bytes(Arc::new(Unreadable::new(len))),
                EntryOrigin::Assembled { parts: Vec::new() },
            ));
        }
        let m = self.member(i)?;
        let data: Source = Arc::new(Window::new(
            self.src.clone(),
            m.deflate_at,
            m.range.end.saturating_sub(TRAILER_LEN).saturating_sub(m.deflate_at),
        )?);
        Ok((
            EntrySource::Stream(StreamSpec {
                len,
                codec: CodecId::DEFLATE,
                factory: Box::new(InflateFactory::new(data, len, End::ExactToInput, "freeman.inflate")),
            }),
            EntryOrigin::Decoded {
                codec: CodecId::DEFLATE,
                input: m.range.clone(),
            },
        ))
    }

    fn diagnostics(&self) -> &[Diagnostic] {
        &self.diags
    }

    fn checks(&self) -> &[Check] {
        &self.checks
    }

    fn outcome(&self) -> Outcome {
        if self.truncated {
            Outcome::Partial {
                missing: alloc::vec![Gap {
                    what: "files past the end of a download cut short".into(),
                }],
            }
        } else {
            Outcome::Supported
        }
    }
}

/// The `installer.freeman` format: an NE or PE stub whose image is followed by a Freeman trailer, the FI record and
/// the install program (all inside the probe's 64 KiB head).
#[derive(Clone, Copy, Debug, Default)]
pub struct FreemanFormat;

/// The stub's build and image end, from the head.
fn stub_of(head: &[u8], len: u64) -> Option<Stub> {
    if let Ok(ne) = crate::ne::parse(head, len) {
        return detect(head, len, ne.image_end, Flavour::Ne16);
    }
    let pe = crate::pe::parse(head, len).ok()?;
    detect(head, len, pe.image_end, Flavour::Pe32)
}

impl Format for FreemanFormat {
    fn id(&self) -> FormatId {
        FREEMAN
    }

    fn role(&self) -> FormatRole {
        FormatRole::Transport
    }

    fn priority(&self) -> i16 {
        20
    }

    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
        let Some(s) = stub_of(p.head, p.len) else {
            return;
        };
        let mut c = Candidate::new(FREEMAN, 85, ProbeFit::Exact)
            .because(
                "a Freeman trailer after the stub image",
                Some(s.trailer_at..s.trailer_at.saturating_add(16)),
            )
            .because("the FI record and the install program", Some(s.fi_at..s.program.start));
        if s.package_at() >= p.len {
            c.fit = ProbeFit::Truncated;
        }
        out.push(c);
    }

    fn open(&self, src: &Source, _c: &Candidate, ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        let head = read_upto(src, 0, 64 << 10)?;
        let stub = stub_of(&head, src.len()).ok_or_else(|| bad(FREEMAN, 0, "Freeman stub"))?;
        Ok(Box::new(FreemanContainer::open(src, stub, ctx)?))
    }
}

#[cfg(test)]
mod tests {
    use super::{Flavour, is_trailer, table};

    #[test]
    fn trailers_of_both_builds() {
        assert!(is_trailer(&super::NE_TRAILER, 0x3800, Flavour::Ne16));
        let mut pe = [0u8; 16];
        pe[4] = 0x20;
        pe[8..12].copy_from_slice(&0x8420u32.to_le_bytes());
        assert!(is_trailer(&pe, 0x8410, Flavour::Pe32));
        assert!(!is_trailer(&pe, 0x8400, Flavour::Pe32));
    }

    #[test]
    fn a_table_of_both_layouts() {
        for flavour in [Flavour::Ne16, Flavour::Pe32] {
            let (title_at, pad, rec) = match flavour {
                Flavour::Ne16 => (39, 0, 14),
                Flavour::Pe32 => (49, 2, 20),
            };
            let mut b = alloc::vec![0u8; title_at];
            b[0] = flavour.header_tag();
            b.push(3);
            b.extend_from_slice(b"T x");
            b.extend_from_slice(&[0u8; 2]);
            b.extend(core::iter::repeat_n(0u8, pad));
            b.extend_from_slice(&1u32.to_le_bytes());
            let mut r = alloc::vec![0u8; rec];
            let (s, c) = if flavour == Flavour::Ne16 { (6, 10) } else { (12, 16) };
            r[s..s + 4].copy_from_slice(&100u32.to_le_bytes());
            r[c..c + 4].copy_from_slice(&60u32.to_le_bytes());
            b.extend(r);
            b.push(4);
            b.extend_from_slice(b"c:\\x");
            b.push(5);
            b.extend_from_slice(b"a.bin");
            let t = table(&b, flavour).unwrap();
            assert_eq!(t.title, b"T x");
            assert_eq!((t.records[0].size, t.records[0].compressed), (100, 60));
            assert_eq!(t.records[0].name, b"a.bin");
            assert_eq!(t.end, b.len());
            assert!(table(&b[..b.len() - 1], flavour).is_err());
        }
    }
}
