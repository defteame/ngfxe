// SPDX-License-Identifier: MPL-2.0

//! MS-CAB (`installer.mscf`): an in-house walker rather than the `cab` crate (which re-decodes a folder per member and
//! refuses a member on one bad CFDATA checksum; it stays a test oracle).
//!
//! - Header rule \[C\] (the package census: 0 false positives on 2,418 inputs): `MSCF`, reserved words 0, version
//!   1.3, `cFolders ≥ 1`, `cFiles ≥ 1`, `36 ≤ coffFiles < cbCabinet`. A probe never requires `cbCabinet` to fit the
//!   bytes left (89 real cabinets would be rejected); a short cabinet is `ProbeFit::Truncated`.
//! - Folders are shared streams ([`ngfxe_fw_core::Container::shared_stream`]): a member is a window of its folder's
//!   one decode (MSZIP: `CK` + raw DEFLATE per block, the decoder reset per block and the 32 KiB window carried,
//!   through `ngfxe-fw-codec`; stored; LZX behind the `lzx` feature; Quantum unsupported).
//! - Integrity \[C\]: every CFDATA checksum (`csum == 0` → not present) is verified at open; a
//!   mismatch is a `CfData` failure on the block and on the members it feeds, a warning (`CAB0104`), and the block
//!   still decodes. A missing `CK` (`CAB0105`) or a cabinet cut short (`CAB0101`) ends the folder at the last good
//!   block: members wholly inside the decoded prefix are listed and intact, the member the cut falls in is listed with
//!   its decoded part (a failed `ChainToEof` on it), the rest are not listed; the lost ranges are named in the
//!   outcome's gaps (as in the RH-20 DP 4.1 download).

use alloc::boxed::Box;
use alloc::format;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::ops::Range;

use ngfxe_bytes::endian::{le_u16, le_u32};
use ngfxe_bytes::{DriveCtx, IoError};
use ngfxe_fw_codec::lzx::LzxDecoder;
use ngfxe_fw_codec::mszip::MszipDecoder;
use ngfxe_fw_codec::{CodecError, CodecLimits};
use ngfxe_fw_core::diag::codes;
use ngfxe_fw_core::entry::{
    Entry, EntryOrigin, EntrySource, Name, NameEnc, PRODUCE_MAX, PartRef, Produced, Producer, ProducerFactory,
    StreamSpec,
};
use ngfxe_fw_core::format::{Candidate, Container, Format, FormatRole, Probe, ProbeFit};
use ngfxe_fw_core::read::{bad, read_exact, read_upto, short};
use ngfxe_fw_core::{
    Check, CheckKind, CodecId, Diagnostic, Error, FormatId, Gap, OpCtx, Outcome, Source, Span, Verdict,
};

use crate::read::cstr;

/// `installer.mscf`.
pub const MSCF: FormatId = FormatId::new("installer.mscf");

/// The fixed CFHEADER length.
pub const CFHEADER_LEN: usize = 36;
/// `cfhdrPREV_CABINET`.
const FLAG_PREV: u16 = 0x0001;
/// `cfhdrNEXT_CABINET`.
const FLAG_NEXT: u16 = 0x0002;
/// `cfhdrRESERVE_PRESENT`.
const FLAG_RESERVE: u16 = 0x0004;
/// A CFFILE name is at most 255 bytes plus its NUL (`CB_MAX_FILENAME`).
const NAME_MAX: usize = 257;
/// CFFILE attribute: the name is UTF-8.
const ATTR_NAME_UTF8: u16 = 0x80;
/// The largest reserve areas plus prefix names read before the CFFOLDER array.
const HEADER_AREA_MAX: u64 = 1 << 20;

/// A folder's compression (`typeCompress`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Compression {
    /// `0`: stored.
    Stored,
    /// `1`: MSZIP.
    Mszip,
    /// `2`: Quantum (level bits 4–7, window bits 8–12); unsupported.
    Quantum {
        /// The window bits.
        window: u8,
    },
    /// `3`: LZX (window bits 8–12; `0x1503` = LZX:21).
    Lzx {
        /// The window bits.
        window: u8,
    },
    /// Anything else.
    Unknown(u16),
}

impl Compression {
    /// Decodes `typeCompress`.
    #[must_use]
    pub fn from_type(t: u16) -> Compression {
        let window = u8::try_from((t >> 8) & 0x1F).unwrap_or(0);
        match t & 0x000F {
            0 => Compression::Stored,
            1 => Compression::Mszip,
            2 => Compression::Quantum { window },
            3 => Compression::Lzx { window },
            _ => Compression::Unknown(t),
        }
    }

    fn codec(self) -> Option<CodecId> {
        match self {
            Compression::Mszip => Some(CodecId::MSZIP),
            Compression::Lzx { .. } => Some(CodecId::LZX),
            _ => None,
        }
    }
}

/// The CFHEADER fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    /// `cbCabinet`: the cabinet's declared size.
    pub cb_cabinet: u32,
    /// `coffFiles`: where the CFFILE table starts.
    pub coff_files: u32,
    /// `cFolders`.
    pub folders: u16,
    /// `cFiles`.
    pub files: u16,
    /// `flags`.
    pub flags: u16,
    /// `setID` (12345 on every family-A launcher cabinet).
    pub set_id: u16,
    /// `iCabinet`.
    pub i_cabinet: u16,
    /// `cbCFHeader`, `cbCFFolder`, `cbCFData` (0 unless `RESERVE_PRESENT`).
    pub reserve: (u16, u8, u8),
}

/// The CFHEADER at the start of `b`, when it satisfies the header rule (the bytes after it are not needed).
#[must_use]
pub fn header(b: &[u8]) -> Option<Header> {
    if b.get(..8) != Some(b"MSCF\0\0\0\0") {
        return None;
    }
    let cb_cabinet = le_u32(b, 8)?;
    let coff_files = le_u32(b, 0x10)?;
    if le_u32(b, 0x0C)? != 0 || le_u32(b, 0x14)? != 0 || b.get(0x18..0x1A)? != [3, 1] {
        return None;
    }
    let folders = le_u16(b, 0x1A)?;
    let files = le_u16(b, 0x1C)?;
    if folders == 0 || files == 0 || coff_files < 36 || coff_files >= cb_cabinet {
        return None;
    }
    Some(Header {
        cb_cabinet,
        coff_files,
        folders,
        files,
        flags: le_u16(b, 0x1E)?,
        set_id: le_u16(b, 0x20)?,
        i_cabinet: le_u16(b, 0x22)?,
        reserve: (0, 0, 0),
    })
}

/// One CFDATA block that is wholly present.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Block {
    /// Where its CFDATA header starts, relative to the cabinet.
    pub header: u64,
    /// Where its data starts, relative to the cabinet.
    pub data: u64,
    /// `csum`.
    pub csum: u32,
    /// `cbData`.
    pub cb_data: u16,
    /// `cbUncomp`.
    pub cb_uncomp: u16,
    /// Where its output starts in the folder.
    pub out: u64,
    /// The checksum verdict (`NotApplicable` for a stored 0).
    pub verdict: Verdict,
}

/// Why a folder's decodable prefix ends before its declared block count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderEnd {
    /// Every declared block is present.
    Complete,
    /// The cabinet ends inside block `at` (`CAB0101`).
    Truncated {
        /// The first missing block.
        at: u16,
    },
    /// MSZIP block `at` lacks its `CK` signature (`CAB0105`).
    BadSignature {
        /// The bad block.
        at: u16,
    },
}

/// One CFFOLDER and its blocks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folder {
    /// `coffCabStart`.
    pub coff_cab_start: u32,
    /// `cCFData`: the declared block count.
    pub declared_blocks: u16,
    /// The compression.
    pub compression: Compression,
    /// The blocks that are wholly present, in order (the decodable prefix).
    pub blocks: Vec<Block>,
    /// The folder's output length over [`Folder::blocks`].
    pub out_len: u64,
    /// Whether the prefix is the whole folder.
    pub end: FolderEnd,
}

impl Folder {
    /// The input range (relative to the cabinet) of the blocks that produce output `r`.
    fn input_for(&self, r: &Range<u64>) -> Range<u64> {
        let mut lo = u64::MAX;
        let mut hi = 0u64;
        for b in &self.blocks {
            let out_end = b.out.saturating_add(u64::from(b.cb_uncomp));
            if b.out < r.end && r.start < out_end || (r.start == r.end && b.out == r.start) {
                lo = lo.min(b.header);
                hi = hi.max(b.data.saturating_add(u64::from(b.cb_data)));
            }
        }
        if lo == u64::MAX { 0..0 } else { lo..hi }
    }
}

/// One CFFILE.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CabFile {
    /// The name (cp1252, or UTF-8 when attribute `0x80` is set).
    pub name: Name,
    /// `cbFile`.
    pub size: u32,
    /// `uoffFolderStart`.
    pub uoff: u32,
    /// `iFolder` (`0xFFFD..=0xFFFF`: continued from or into another cabinet).
    pub folder: u16,
    /// The DOS date.
    pub date: u16,
    /// The DOS time.
    pub time: u16,
    /// `attribs`.
    pub attribs: u16,
}

/// A parsed cabinet at `base` of a source: header, folders with their verified blocks, files, and what was found.
#[derive(Clone)]
pub struct Cabinet {
    src: Source,
    base: u64,
    /// The CFHEADER.
    pub header: Header,
    /// The folders.
    pub folders: Vec<Folder>,
    /// The CFFILE table, in order.
    pub files: Vec<CabFile>,
    /// Whether `cbCabinet` runs past the end of the source.
    pub truncated: bool,
    checks: Vec<Check>,
    diags: Vec<Diagnostic>,
}

impl core::fmt::Debug for Cabinet {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Cabinet")
            .field("base", &self.base)
            .field("header", &self.header)
            .field("folders", &self.folders.len())
            .field("files", &self.files.len())
            .field("truncated", &self.truncated)
            .finish_non_exhaustive()
    }
}

/// The MS-CAB checksum fold (libmspack's rule): XOR of the little-endian words of `data`, the 1–3 tail bytes folded
/// big-endian-first, from `seed`.
#[must_use]
pub fn checksum(data: &[u8], seed: u32) -> u32 {
    let mut c = seed;
    let mut words = data.chunks_exact(4);
    for w in &mut words {
        if let Ok(a) = <[u8; 4]>::try_from(w) {
            c ^= u32::from_le_bytes(a);
        }
    }
    let ul = match words.remainder() {
        [b0, b1, b2] => (u32::from(*b0) << 16) | (u32::from(*b1) << 8) | u32::from(*b2),
        [b0, b1] => (u32::from(*b0) << 8) | u32::from(*b1),
        [b0] => u32::from(*b0),
        _ => 0,
    };
    c ^ ul
}

/// A CFDATA block's stored checksum: the fold of the data, then of `cbData ‖ cbUncomp` as one LE word.
#[must_use]
pub fn cfdata_checksum(data: &[u8], cb_data: u16, cb_uncomp: u16) -> u32 {
    let mut hdr = [0u8; 4];
    hdr[..2].copy_from_slice(&cb_data.to_le_bytes());
    hdr[2..].copy_from_slice(&cb_uncomp.to_le_bytes());
    checksum(&hdr, checksum(data, 0))
}

impl Cabinet {
    /// Parses the cabinet at `base` of `src`: header, prefix names, folders, files, and every CFDATA block header;
    /// verifies every present block's checksum and MSZIP signature. Folders never overlap; the block walk reads
    /// each input byte at most once, so work and memory are bounded by the source.
    ///
    /// # Errors
    /// `Error::Format` for a header that fails the rule or tables that do not fit; `Error::Limit` for more files
    /// than `ctx.limits.max_entries`.
    pub fn open(src: &Source, base: u64, ctx: &OpCtx<'_>) -> Result<Cabinet, Error> {
        let avail = src.len().saturating_sub(base);
        let head = read_upto(src, base, 64 * 1024)?;
        let mut header = header(&head).ok_or_else(|| bad(MSCF, base, "CFHEADER"))?;
        ctx.limits.check_entries(u64::from(header.files))?;
        let truncated = u64::from(header.cb_cabinet) > avail;
        // the header area: CFHEADER, reserve, prefix names, CFFOLDERs (bounded before the file table)
        let area_len = u64::from(header.coff_files).min(HEADER_AREA_MAX).min(avail);
        let area = read_exact(src, base, area_len, HEADER_AREA_MAX, "MSCF header area", MSCF)?;
        let mut p = CFHEADER_LEN;
        if header.flags & FLAG_RESERVE != 0 {
            let at = base.saturating_add(p as u64);
            let cbh = le_u16(&area, p).ok_or_else(|| short(MSCF, at, 4))?;
            let cbf = *area.get(p.saturating_add(2)).ok_or_else(|| short(MSCF, at, 4))?;
            let cbd = *area.get(p.saturating_add(3)).ok_or_else(|| short(MSCF, at, 4))?;
            header.reserve = (cbh, cbf, cbd);
            p = p.saturating_add(4).saturating_add(usize::from(cbh));
        }
        for flag in [FLAG_PREV, FLAG_NEXT] {
            if header.flags & flag != 0 {
                for _ in 0..2 {
                    let (_, next) = cstr(&area, p, NAME_MAX)
                        .ok_or_else(|| bad(MSCF, base.saturating_add(p as u64), "szCabinet"))?;
                    p = next;
                }
            }
        }
        let mut diags = Vec::new();
        let mut checks = Vec::new();
        let mut folders = Vec::new();
        folders
            .try_reserve_exact(usize::from(header.folders))
            .map_err(|_| Error::NoMem {
                wanted: u64::from(header.folders),
            })?;
        let mut raw_folders = Vec::new();
        for i in 0..usize::from(header.folders) {
            let at = p.saturating_add(i.saturating_mul(usize::from(header.reserve.1).saturating_add(8)));
            let file_at = base.saturating_add(at as u64);
            let coff = le_u32(&area, at).ok_or_else(|| short(MSCF, file_at, 8))?;
            let ndata = le_u16(&area, at.saturating_add(4)).ok_or_else(|| short(MSCF, file_at, 8))?;
            let ty = le_u16(&area, at.saturating_add(6)).ok_or_else(|| short(MSCF, file_at, 8))?;
            raw_folders.push((coff, ndata, Compression::from_type(ty)));
        }
        // folders must not overlap: each input byte is walked at most once
        let mut order: Vec<usize> = (0..raw_folders.len()).collect();
        order.sort_by_key(|&i| raw_folders.get(i).map_or(0, |f| f.0));
        let mut walked_to = 0u64;
        let mut walked: Vec<Option<Folder>> = (0..raw_folders.len()).map(|_| None).collect();
        let mut buf = Vec::new();
        let mut bad_blocks = 0usize;
        let mut any_checksum = false;
        for &fi in &order {
            let Some(&(coff, ndata, compression)) = raw_folders.get(fi) else {
                continue;
            };
            if u64::from(coff) < walked_to {
                return Err(bad(MSCF, base, "CFFOLDER.coffCabStart (folders overlap)"));
            }
            let mut blocks = Vec::new();
            let mut q = u64::from(coff);
            let mut out = 0u64;
            let mut end = FolderEnd::Complete;
            let cbd = u64::from(header.reserve.2);
            for bi in 0..ndata {
                ctx.checkpoint(ngfxe_fw_core::Stage("mscf.walk"), q, Some(avail))?;
                let hdr_end = q.saturating_add(8 + cbd);
                if hdr_end > avail {
                    end = FolderEnd::Truncated { at: bi };
                    break;
                }
                let mut h = [0u8; 8];
                src.read_exact_at(base.saturating_add(q), &mut h)?;
                let csum = le_u32(&h, 0).unwrap_or(0);
                let cb_data = le_u16(&h, 4).unwrap_or(0);
                let cb_uncomp = le_u16(&h, 6).unwrap_or(0);
                let data = hdr_end;
                let data_end = data.saturating_add(u64::from(cb_data));
                if data_end > avail {
                    end = FolderEnd::Truncated { at: bi };
                    break;
                }
                buf.clear();
                buf.try_reserve(usize::from(cb_data)).map_err(|_| Error::NoMem {
                    wanted: u64::from(cb_data),
                })?;
                buf.resize(usize::from(cb_data), 0);
                src.read_exact_at(base.saturating_add(data), &mut buf)?;
                if compression == Compression::Mszip && buf.get(..2) != Some(b"CK") {
                    diags.push(
                        codes::CAB0105
                            .diag(format!("folder {fi}, block {bi}: the folder ends before it"))
                            .at(Span::here(base.saturating_add(data)..base.saturating_add(data_end))),
                    );
                    end = FolderEnd::BadSignature { at: bi };
                    break;
                }
                let verdict = if csum == 0 {
                    Verdict::NotApplicable
                } else if cfdata_checksum(&buf, cb_data, cb_uncomp) == csum {
                    any_checksum = true;
                    Verdict::Pass
                } else {
                    any_checksum = true;
                    bad_blocks = bad_blocks.saturating_add(1);
                    diags.push(
                        codes::CAB0104
                            .diag(format!("folder {fi}, block {bi}"))
                            .at(Span::here(base.saturating_add(q)..base.saturating_add(data_end))),
                    );
                    let mut c = Check::new(CheckKind::CfData, Verdict::Fail);
                    c.span = Some(Span::here(base.saturating_add(q)..base.saturating_add(data_end)));
                    checks.push(c);
                    Verdict::Fail
                };
                blocks.try_reserve(1).map_err(|_| Error::NoMem { wanted: 32 })?;
                blocks.push(Block {
                    header: q,
                    data,
                    csum,
                    cb_data,
                    cb_uncomp,
                    out,
                    verdict,
                });
                out = out.saturating_add(u64::from(cb_uncomp));
                q = data_end;
            }
            walked_to = q;
            if let Some(slot) = walked.get_mut(fi) {
                *slot = Some(Folder {
                    coff_cab_start: coff,
                    declared_blocks: ndata,
                    compression,
                    blocks,
                    out_len: out,
                    end,
                });
            }
        }
        folders.extend(walked.into_iter().flatten());
        if any_checksum && bad_blocks == 0 {
            checks.push(Check::new(CheckKind::CfData, Verdict::Pass));
        }
        // the CFFILE table
        let table_at = u64::from(header.coff_files);
        let table_max = u64::from(header.files)
            .saturating_mul((16 + NAME_MAX) as u64)
            .min(avail.saturating_sub(table_at));
        let table = if table_at < avail {
            read_exact(
                src,
                base.saturating_add(table_at),
                table_max,
                64 << 20,
                "MSCF file table",
                MSCF,
            )?
        } else {
            Vec::new()
        };
        let mut files = Vec::new();
        files
            .try_reserve_exact(usize::from(header.files))
            .map_err(|_| Error::NoMem {
                wanted: u64::from(header.files),
            })?;
        let mut p = 0usize;
        for _ in 0..header.files {
            let rec = table
                .get(p..p.saturating_add(16))
                .ok_or_else(|| short(MSCF, base.saturating_add(table_at).saturating_add(p as u64), 16))?;
            let size = le_u32(rec, 0).unwrap_or(0);
            let uoff = le_u32(rec, 4).unwrap_or(0);
            let folder = le_u16(rec, 8).unwrap_or(0);
            let date = le_u16(rec, 10).unwrap_or(0);
            let time = le_u16(rec, 12).unwrap_or(0);
            let attribs = le_u16(rec, 14).unwrap_or(0);
            let name_at = p.saturating_add(16);
            let (raw, next) = cstr(&table, name_at, NAME_MAX).ok_or_else(|| {
                bad(
                    MSCF,
                    base.saturating_add(table_at).saturating_add(name_at as u64),
                    "CFFILE.szName",
                )
            })?;
            let enc = if attribs & ATTR_NAME_UTF8 != 0 {
                NameEnc::Utf8
            } else {
                NameEnc::Cp1252
            };
            files.push(CabFile {
                name: Name::decode(raw, enc),
                size,
                uoff,
                folder,
                date,
                time,
                attribs,
            });
            p = next;
        }
        if truncated {
            diags.push(codes::CAB0101.diag(format!("cbCabinet {} but {} bytes remain", header.cb_cabinet, avail)));
            checks.push(Check::new(CheckKind::ChainToEof, Verdict::Fail));
        }
        Ok(Cabinet {
            src: src.clone(),
            base,
            header,
            folders,
            files,
            truncated,
            checks,
            diags,
        })
    }

    /// Where the cabinet starts in its source.
    #[must_use]
    pub fn base(&self) -> u64 {
        self.base
    }

    /// The checks found at open (`CfData` per failing block or one pass; `ChainToEof` for a short cabinet).
    #[must_use]
    pub fn checks(&self) -> &[Check] {
        &self.checks
    }

    /// The diagnostics found at open.
    #[must_use]
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diags
    }

    /// Folder `i`'s decoded stream: every block of its decodable prefix, in order.
    ///
    /// # Errors
    /// `Unsupported` for Quantum, unknown methods and LZX without the `lzx` feature; `NotFound` for a bad index.
    pub fn folder_stream(&self, i: usize) -> Result<EntrySource, Error> {
        let f = self.folders.get(i).ok_or(Error::NotFound)?;
        match f.compression {
            Compression::Stored | Compression::Mszip => {}
            Compression::Lzx { window } => {
                if !cfg!(feature = "lzx") {
                    return Err(Error::feature_disabled(Some(MSCF), "MS-CAB LZX folders", "lzx"));
                }
                if !ngfxe_fw_codec::lzx::WINDOW_BITS.contains(&window) {
                    return Err(bad(MSCF, self.base, "LZX window bits"));
                }
            }
            Compression::Quantum { .. } => {
                return Err(Error::unsupported(Some(MSCF), "MS-CAB Quantum folders"));
            }
            Compression::Unknown(t) => {
                return Err(Error::unsupported(
                    Some(MSCF),
                    &format!("MS-CAB compression type {t:#06x}"),
                ));
            }
        }
        Ok(EntrySource::Stream(StreamSpec {
            len: f.out_len,
            codec: f.compression.codec().unwrap_or(CodecId::MSZIP),
            factory: Box::new(FolderFactory {
                src: self.src.clone(),
                base: self.base,
                blocks: Arc::from(f.blocks.clone()),
                compression: f.compression,
                len: f.out_len,
            }),
        }))
    }
}

/// Builds the producer of one folder.
struct FolderFactory {
    src: Source,
    base: u64,
    blocks: Arc<[Block]>,
    compression: Compression,
    len: u64,
}

impl ProducerFactory for FolderFactory {
    fn build(&mut self, _cx: &dyn DriveCtx) -> Result<Box<dyn Producer>, IoError> {
        Ok(Box::new(FolderProducer::new(
            self.src.clone(),
            self.base,
            Arc::clone(&self.blocks),
            self.compression,
            self.len,
        )?))
    }
}

enum Decoder {
    Stored,
    Mszip(Box<MszipDecoder>),
    Lzx(Box<LzxDecoder>),
}

/// Decodes a folder block by block (MSZIP strategy R: the 64 KiB ring of `ngfxe-fw-codec`).
struct FolderProducer {
    src: Source,
    base: u64,
    blocks: Arc<[Block]>,
    compression: Compression,
    len: u64,
    next: usize,
    produced: u64,
    decoder: Decoder,
    input: Vec<u8>,
    output: Vec<u8>,
}

fn decoder(compression: Compression) -> Result<Decoder, IoError> {
    Ok(match compression {
        Compression::Mszip => Decoder::Mszip(Box::new(MszipDecoder::new(&CodecLimits::default())?)),
        Compression::Lzx { window } => Decoder::Lzx(Box::new(LzxDecoder::new(window)?)),
        _ => Decoder::Stored,
    })
}

impl FolderProducer {
    fn new(src: Source, base: u64, blocks: Arc<[Block]>, compression: Compression, len: u64) -> Result<Self, IoError> {
        Ok(FolderProducer {
            src,
            base,
            blocks,
            compression,
            len,
            next: 0,
            produced: 0,
            decoder: decoder(compression)?,
            input: Vec::new(),
            output: Vec::new(),
        })
    }
}

impl Producer for FolderProducer {
    fn stage(&self) -> &'static str {
        "mscf.folder"
    }

    fn final_len(&self) -> u64 {
        self.len
    }

    fn working_set(&self) -> u64 {
        match self.compression {
            Compression::Lzx { window } => (1u64 << window.min(21)).saturating_add(64 << 10),
            _ => 128 << 10,
        }
    }

    fn produce(
        &mut self,
        out: &mut dyn FnMut(&[u8]) -> Result<(), IoError>,
        cx: &dyn DriveCtx,
    ) -> Result<Produced, IoError> {
        if cx.cancelled() {
            return Err(IoError::Cancelled);
        }
        self.output.clear();
        while self.output.len() < PRODUCE_MAX {
            let Some(b) = self.blocks.get(self.next).copied() else {
                break;
            };
            let input_at = self.base.saturating_add(b.data);
            self.input.clear();
            self.input
                .try_reserve(usize::from(b.cb_data))
                .map_err(|_| IoError::NoMem {
                    wanted: u64::from(b.cb_data),
                })?;
            self.input.resize(usize::from(b.cb_data), 0);
            self.src.read_exact_at(input_at, &mut self.input)?;
            let before = self.output.len();
            let sink = &mut self.output;
            let mut push = |piece: &[u8]| -> Result<(), CodecError> {
                sink.try_reserve(piece.len()).map_err(|_| CodecError::NoMem {
                    wanted: piece.len() as u64,
                })?;
                sink.extend_from_slice(piece);
                Ok(())
            };
            match &mut self.decoder {
                Decoder::Stored => {
                    if b.cb_data != b.cb_uncomp {
                        return Err(IoError::Decode {
                            codec: "mscf-stored",
                            input_offset: b.data,
                            produced: self.produced,
                        });
                    }
                    push(&self.input).map_err(IoError::from)?;
                }
                Decoder::Mszip(d) => d
                    .decode_block(&self.input, b.cb_uncomp, &mut push)
                    .map_err(|e| e.into_io_error(input_at, self.produced))?,
                Decoder::Lzx(d) => d
                    .decode_block(&self.input, b.cb_uncomp, &mut push)
                    .map_err(|e| e.into_io_error(input_at, self.produced))?,
            }
            let n = self.output.len().saturating_sub(before) as u64;
            if n != u64::from(b.cb_uncomp) {
                return Err(IoError::Decode {
                    codec: "mscf",
                    input_offset: input_at,
                    produced: self.produced,
                });
            }
            self.produced = self.produced.saturating_add(n);
            self.next = self.next.saturating_add(1);
        }
        if !self.output.is_empty() {
            out(&self.output)?;
        }
        cx.progress("mscf.folder", self.produced, self.len);
        Ok(if self.next >= self.blocks.len() {
            Produced::Done
        } else {
            Produced::More
        })
    }

    fn restart(&mut self) -> Result<(), IoError> {
        self.next = 0;
        self.produced = 0;
        self.decoder = decoder(self.compression)?;
        Ok(())
    }
}

// ---- the container -------------------------------------------------------------------------------------------------

/// What a cabinet-backed container lists: one entry per member that starts inside its folder's decodable prefix,
/// `len` its bytes there (short of the member's size only when the folder ends short).
#[derive(Clone, Debug)]
struct Listed {
    file: usize,
    folder: usize,
    len: u64,
}

/// A cabinet as a container (`installer.mscf`, and the cabinet of an `installer.pftw4` launcher).
pub struct CabContainer {
    cab: Cabinet,
    entries: Vec<Entry>,
    listed: Vec<Listed>,
    checks: Vec<Check>,
    diags: Vec<Diagnostic>,
    missing: Vec<Gap>,
}

impl core::fmt::Debug for CabContainer {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("CabContainer")
            .field("cab", &self.cab)
            .field("entries", &self.entries.len())
            .finish_non_exhaustive()
    }
}

impl CabContainer {
    /// Lists `cab`'s members: files continued across cabinets and files that start beyond their folder's decodable
    /// prefix are not listed (they are named in the diagnostics and the outcome's gaps); a file the end of a short
    /// folder cuts (a truncated download, a bad `CK`) is listed with its decoded part, marked by a failed `ChainToEof`
    /// check, the rest named in the gaps. An InstallShield volume cut that way still yields every set file before the
    /// cut.
    #[must_use]
    pub fn new(cab: Cabinet) -> CabContainer {
        let mut entries = Vec::new();
        let mut listed = Vec::new();
        let mut diags: Vec<Diagnostic> = cab.diagnostics().to_vec();
        let mut missing = Vec::new();
        let bad_block_checks: Vec<Check> = cab
            .checks()
            .iter()
            .filter(|c| c.kind == CheckKind::CfData && c.verdict == Verdict::Fail)
            .cloned()
            .collect();
        for (i, f) in cab.files.iter().enumerate() {
            if f.folder >= 0xFFFD {
                diags.push(codes::CAB0103.diag(format!("{} (iFolder {:#06x})", f.name.display(), f.folder)));
                continue;
            }
            let fi = usize::from(f.folder);
            let Some(folder) = cab.folders.get(fi) else {
                diags.push(codes::CAB0106.diag(format!("{}: folder {fi} does not exist", f.name.display())));
                continue;
            };
            let mut range = u64::from(f.uoff)..u64::from(f.uoff).saturating_add(u64::from(f.size));
            let mut cut = false;
            if range.end > folder.out_len {
                if folder.end == FolderEnd::Complete {
                    diags.push(codes::CAB0106.diag(format!(
                        "{}: bytes {}..{} of a {}-byte folder",
                        f.name.display(),
                        range.start,
                        range.end,
                        folder.out_len
                    )));
                }
                if folder.end == FolderEnd::Complete || range.start >= folder.out_len {
                    missing.push(Gap {
                        what: format!("{}: beyond the decodable part of the cabinet", f.name.display()).into(),
                    });
                    continue;
                }
                // the folder ends short inside this member: list its decoded part
                missing.push(Gap {
                    what: format!(
                        "{}: bytes {}..{} beyond the decodable part of the cabinet",
                        f.name.display(),
                        folder.out_len.saturating_sub(range.start),
                        f.size
                    )
                    .into(),
                });
                range.end = folder.out_len;
                cut = true;
            }
            let mut e = Entry::file(f.name.clone(), range.end.saturating_sub(range.start));
            if cut {
                e.checks.push(Check::new(CheckKind::ChainToEof, Verdict::Fail));
            }
            let input = folder.input_for(&range);
            for c in &bad_block_checks {
                if let Some(s) = &c.span
                    && s.range.start < cab.base.saturating_add(input.end)
                    && cab.base.saturating_add(input.start) < s.range.end
                {
                    e.checks.push(c.clone());
                }
            }
            entries.push(e);
            listed.push(Listed {
                file: i,
                folder: fi,
                len: range.end.saturating_sub(range.start),
            });
        }
        let mut checks = cab.checks().to_vec();
        if !missing.is_empty() && !checks.iter().any(|c| c.kind == CheckKind::ChainToEof) {
            // a bad CK ends the folder short: the members after it are lost like a truncation's
            checks.push(Check::new(CheckKind::ChainToEof, Verdict::Fail));
        }
        CabContainer {
            cab,
            entries,
            listed,
            checks,
            diags,
            missing,
        }
    }

    /// Adds a check (a wrapper's own, such as the launcher's `ScgCabSize`).
    pub fn push_check(&mut self, c: Check) {
        self.checks.push(c);
    }

    /// Adds a diagnostic.
    pub fn push_diag(&mut self, d: Diagnostic) {
        self.diags.push(d);
    }

    fn listed(&self, i: usize) -> Result<(&CabFile, &Folder, usize, u64), Error> {
        let l = self.listed.get(i).ok_or(Error::NotFound)?;
        let f = self.cab.files.get(l.file).ok_or(Error::Internal)?;
        let folder = self.cab.folders.get(l.folder).ok_or(Error::Internal)?;
        Ok((f, folder, l.folder, l.len))
    }
}

impl Container for CabContainer {
    fn entries(&self) -> &[Entry] {
        &self.entries
    }

    fn open_entry(&self, i: usize, _ctx: &OpCtx<'_>) -> Result<(EntrySource, EntryOrigin), Error> {
        let (f, folder, fi, len) = self.listed(i)?;
        let range = u64::from(f.uoff)..u64::from(f.uoff).saturating_add(len);
        let base = self.cab.base;
        let origin = match folder.compression {
            Compression::Stored => {
                // byte-mappable: the member's bytes are the data of the blocks it spans
                let mut parts = Vec::new();
                for b in &folder.blocks {
                    let out = b.out..b.out.saturating_add(u64::from(b.cb_uncomp));
                    let lo = out.start.max(range.start);
                    let hi = out.end.min(range.end);
                    if lo < hi {
                        let inp = base.saturating_add(b.data).saturating_add(lo.saturating_sub(out.start));
                        parts.push((
                            PartRef::SelfSource,
                            inp..inp.saturating_add(hi.saturating_sub(lo)),
                            lo.saturating_sub(range.start),
                        ));
                    }
                }
                EntryOrigin::Assembled { parts }
            }
            c => {
                let input = folder.input_for(&range);
                EntryOrigin::Decoded {
                    codec: c.codec().unwrap_or(CodecId::MSZIP),
                    input: base.saturating_add(input.start)..base.saturating_add(input.end),
                }
            }
        };
        let stream = u32::try_from(fi).map_err(|_| Error::Internal)?;
        Ok((
            EntrySource::Shared {
                stream,
                offset: range.start,
                len: range.end.saturating_sub(range.start),
            },
            origin,
        ))
    }

    fn shared_stream(&self, stream: u32, _ctx: &OpCtx<'_>) -> Result<EntrySource, Error> {
        self.cab.folder_stream(stream as usize)
    }

    fn diagnostics(&self) -> &[Diagnostic] {
        &self.diags
    }

    fn checks(&self) -> &[Check] {
        &self.checks
    }

    fn outcome(&self) -> Outcome {
        if self.missing.is_empty() {
            Outcome::Supported
        } else {
            Outcome::Partial {
                missing: self.missing.clone(),
            }
        }
    }
}

/// The `installer.mscf` format: a standalone cabinet (`engine32.cab`, a loose `.cab`, an MSI's embedded cabinet).
#[derive(Clone, Copy, Debug, Default)]
pub struct MscfFormat;

impl Format for MscfFormat {
    fn id(&self) -> FormatId {
        MSCF
    }

    fn role(&self) -> FormatRole {
        FormatRole::Transport
    }

    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
        if let Some(h) = header(p.head) {
            let fit = if u64::from(h.cb_cabinet) > p.len {
                ProbeFit::Truncated
            } else {
                ProbeFit::Exact
            };
            out.push(Candidate::new(MSCF, 90, fit).because("MSCF header rule", Some(0..36)));
        }
    }

    fn open(&self, src: &Source, _c: &Candidate, ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        Ok(Box::new(CabContainer::new(Cabinet::open(src, 0, ctx)?)))
    }
}

#[cfg(test)]
mod tests {
    use super::{checksum, header};

    #[test]
    fn the_checksum_folds_tails_big_endian_first() {
        assert_eq!(checksum(&[1, 0, 0, 0, 0xAA], 0), 1 ^ 0xAA);
        assert_eq!(checksum(&[0xAA, 0xBB, 0xCC], 0), 0x00AA_BBCC);
        assert_eq!(checksum(&[0xAA, 0xBB], 7), 7 ^ 0xAABB);
    }

    #[test]
    fn the_header_rule_rejects_near_misses() {
        let mut h = alloc::vec![0u8; 36];
        h[..4].copy_from_slice(b"MSCF");
        h[8..12].copy_from_slice(&100u32.to_le_bytes());
        h[0x10..0x14].copy_from_slice(&44u32.to_le_bytes());
        h[0x18] = 3;
        h[0x19] = 1;
        h[0x1A] = 1;
        h[0x1C] = 1;
        assert!(header(&h).is_some());
        let mut v = h.clone();
        v[4] = 1; // reserved1
        assert!(header(&v).is_none());
        let mut v = h.clone();
        v[0x18] = 2; // version 1.2
        assert!(header(&v).is_none());
        let mut v = h.clone();
        v[0x10..0x14].copy_from_slice(&100u32.to_le_bytes()); // coffFiles == cbCabinet
        assert!(header(&v).is_none());
        let mut v = h;
        v[0x1A] = 0; // no folder
        assert!(header(&v).is_none());
    }
}
