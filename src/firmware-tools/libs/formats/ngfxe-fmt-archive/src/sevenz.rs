// SPDX-License-Identifier: MPL-2.0

//! 7z archives (`archive.7z`): the Care-era data packages' `archive.dpc` files that are 7-Zip archives by content
//! (`37 7A BC AF 27 1C`; the `.dpc` name is only a hint).
//!
//! Probe (always compiled): the signature, version major 0 and the start header's CRC-32 over its twenty bytes;
//! a next header that lies past the end of the node is `Truncated`.
//!
//! Open (feature `sevenz`, std): the header (plain or itself packed) is read by `sevenz-rust2` (Apache-2.0); the
//! members are listed with their sizes and CRC-32s, directories included. Every member of a solid block is a window of
//! the block's shared stream: the block is decoded once per opened container, progressively, at most 1 MiB of
//! output per step, by a decode chain built here from `lzma-rust2`'s readers (LZMA, LZMA2, the BCJ filters, DELTA and
//! COPY) over the block's packed stream, so memory stays at the dictionary however large the block (the BB5 corpus's
//! Care packages unpack 3.3 GB from 66 MB). A block the chain cannot express (BCJ2's four streams, encryption, another
//! method) keeps its members listed and unreadable (`SZ0001`), never guessed. Without the feature the format still
//! probes, and opening answers `Unsupported{missing_feature: "sevenz"}`.
//!
//! Integrity: `SevenZCrc` needs the whole member; `read_listing` gives the header's CRC-32 of each member for the
//! caller to check against the bytes it reads (the archive: 178 archives, 53,501 entries).

use alloc::boxed::Box;
use alloc::vec::Vec;

use ngfxe_bytes::endian::le_u32;
use ngfxe_fw_core::format::{Candidate, Container, Format, FormatRole, Probe, ProbeFit};
use ngfxe_fw_core::{Error, FormatId, OpCtx, Source};

/// `archive.7z`.
pub const SEVENZ: FormatId = FormatId::new("archive.7z");

/// The signature.
pub const MAGIC: [u8; 6] = [0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C];

/// The signature header's length: signature, version, start header CRC, next header offset, size and CRC.
pub const SIGNATURE_HEADER_LEN: u64 = 32;

/// The signature header's fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SignatureHeader {
    /// The format version `(major, minor)`.
    pub version: (u8, u8),
    /// Whether the start header's CRC-32 holds.
    pub crc_ok: bool,
    /// The next header's offset from the end of the signature header.
    pub next_offset: u64,
    /// The next header's size.
    pub next_size: u64,
}

impl SignatureHeader {
    /// The end of the next header in the file.
    #[must_use]
    pub fn end(&self) -> Option<u64> {
        SIGNATURE_HEADER_LEN
            .checked_add(self.next_offset)?
            .checked_add(self.next_size)
    }
}

/// The signature header of `head`, when it starts with one.
#[must_use]
pub fn signature_header(head: &[u8]) -> Option<SignatureHeader> {
    if head.get(..6)? != MAGIC {
        return None;
    }
    let version = (*head.get(6)?, *head.get(7)?);
    let crc = le_u32(head, 8)?;
    let start = head.get(12..32)?;
    let lo = u64::from(le_u32(start, 0)?);
    let hi = u64::from(le_u32(start, 4)?);
    let size_lo = u64::from(le_u32(start, 8)?);
    let size_hi = u64::from(le_u32(start, 12)?);
    Some(SignatureHeader {
        version,
        crc_ok: crc32fast::hash(start) == crc,
        next_offset: lo | (hi << 32),
        next_size: size_lo | (size_hi << 32),
    })
}

/// The `archive.7z` format.
#[derive(Clone, Copy, Debug, Default)]
pub struct SevenZFormat;

impl Format for SevenZFormat {
    fn id(&self) -> FormatId {
        SEVENZ
    }

    fn role(&self) -> FormatRole {
        FormatRole::Transport
    }

    fn priority(&self) -> i16 {
        10
    }

    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
        let Some(h) = signature_header(p.head) else {
            return;
        };
        if h.version.0 != 0 || !h.crc_ok {
            out.push(
                Candidate::new(SEVENZ, 40, ProbeFit::Plausible)
                    .because("the 7z signature; the start header does not check", Some(0..32)),
            );
            return;
        }
        let fit = if h.end().is_none_or(|e| e > p.len) {
            ProbeFit::Truncated
        } else {
            ProbeFit::Exact
        };
        out.push(
            Candidate::new(SEVENZ, 90, fit)
                .because("the 7z signature and a start header whose CRC-32 holds", Some(0..32)),
        );
    }

    #[cfg(feature = "sevenz")]
    fn open(&self, src: &Source, _c: &Candidate, ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        Ok(Box::new(SevenZContainer::open(src, ctx)?))
    }

    #[cfg(not(feature = "sevenz"))]
    fn open(&self, _src: &Source, _c: &Candidate, _ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        Err(Error::feature_disabled(Some(SEVENZ), "7z archives", "sevenz"))
    }
}

#[cfg(feature = "sevenz")]
pub use imp::{BlockInfo, Coder, Listing, Member, Method, SevenZContainer, read_listing};

#[cfg(feature = "sevenz")]
mod imp {
    use alloc::borrow::ToOwned;
    use alloc::boxed::Box;
    use alloc::format;
    use alloc::string::String;
    use alloc::sync::Arc;
    use alloc::vec::Vec;
    use std::io::{Read, Seek, SeekFrom};

    use lzma_rust2::Lzma2Reader;
    use lzma_rust2::filter::bcj::BcjReader;
    use lzma_rust2::filter::delta::DeltaReader;
    use ngfxe_bytes::endian::le_u32;
    use ngfxe_bytes::{DriveCtx, IoError, Memory};
    use ngfxe_fw_codec::CodecLimits;
    use ngfxe_fw_codec::lzma::{LzmaDecoder, LzmaProps};
    use ngfxe_fw_core::diag::codes;
    use ngfxe_fw_core::entry::{
        Entry, EntryOrigin, EntrySource, Name, NameEnc, PRODUCE_MAX, Produced, Producer, ProducerFactory, StreamSpec,
    };
    use ngfxe_fw_core::format::Container;
    use ngfxe_fw_core::read;
    use ngfxe_fw_core::{CodecId, Diagnostic, Error, FormatErrorKind, Limits, OpCtx, Outcome, Source};
    use sevenz_rust2::{Archive, EncoderMethod, Password};

    use super::{SEVENZ, SIGNATURE_HEADER_LEN, signature_header};

    /// Blocks and members listed at most (a hostile header's counts are refused before anything is built).
    const MEMBERS_MAX: usize = 1 << 20;
    /// The largest header the reader is given (10,685 bytes measured on the BB5 corpus's largest archive).
    const HEADER_MAX: u64 = 64 << 20;

    /// A coder's method.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum Method {
        /// Stored.
        Copy,
        /// LZMA (properties: `lc/lp/pb` byte, `u32le` dictionary).
        Lzma,
        /// LZMA2 (properties: the dictionary code).
        Lzma2,
        /// A BCJ branch filter: `x86`, `arm`, `armt`, `arm64`, `ppc`, `sparc`, `ia64`, `riscv`.
        Bcj(&'static str),
        /// DELTA (properties: the distance − 1).
        Delta,
        /// Another method (BCJ2, AES, PPMd, BZip2, Deflate …): its id.
        Other(Vec<u8>),
    }

    impl Method {
        fn of(id: &[u8]) -> Method {
            match id {
                x if x == EncoderMethod::ID_COPY => Method::Copy,
                x if x == EncoderMethod::ID_LZMA => Method::Lzma,
                x if x == EncoderMethod::ID_LZMA2 => Method::Lzma2,
                x if x == EncoderMethod::ID_BCJ_X86 => Method::Bcj("x86"),
                x if x == EncoderMethod::ID_BCJ_ARM => Method::Bcj("arm"),
                x if x == EncoderMethod::ID_BCJ_ARM_THUMB => Method::Bcj("armt"),
                x if x == EncoderMethod::ID_BCJ_ARM64 => Method::Bcj("arm64"),
                x if x == EncoderMethod::ID_BCJ_PPC => Method::Bcj("ppc"),
                x if x == EncoderMethod::ID_BCJ_SPARC => Method::Bcj("sparc"),
                x if x == EncoderMethod::ID_BCJ_IA64 => Method::Bcj("ia64"),
                x if x == EncoderMethod::ID_BCJ_RISCV => Method::Bcj("riscv"),
                x if x == EncoderMethod::ID_DELTA => Method::Delta,
                other => Method::Other(other.to_vec()),
            }
        }

        /// The name 7-Zip prints.
        #[must_use]
        pub fn name(&self) -> String {
            match self {
                Method::Copy => "Copy".into(),
                Method::Lzma => "LZMA".into(),
                Method::Lzma2 => "LZMA2".into(),
                Method::Bcj(k) => format!("BCJ-{k}"),
                Method::Delta => "Delta".into(),
                Method::Other(id) => format!("method {}", ngfxe_bytes::hex::HexUpper(id)),
            }
        }
    }

    /// One coder of a block, in decode order (the packed stream's first).
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Coder {
        /// The method.
        pub method: Method,
        /// Its properties.
        pub props: Vec<u8>,
        /// Its output length.
        pub unpack: u64,
    }

    /// One block (7-Zip's "folder").
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct BlockInfo {
        /// Its output length.
        pub unpack: u64,
        /// Its packed stream: `(offset in the file, length)`.
        pub packed: (u64, u64),
        /// Its coders in decode order.
        pub coders: Vec<Coder>,
        /// Why the decode chain cannot be built, when it cannot.
        pub unsupported: Option<String>,
    }

    /// One member.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Member {
        /// The name (UTF-16 in the header).
        pub name: Name,
        /// Whether it is a directory.
        pub dir: bool,
        /// Its length.
        pub size: u64,
        /// The header's CRC-32 of its bytes.
        pub crc32: Option<u32>,
        /// Its block and its offset in the block's output, for a member with bytes.
        pub at: Option<(usize, u64)>,
    }

    /// A parsed header: the members and the blocks.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Listing {
        /// The members, in header order.
        pub members: Vec<Member>,
        /// The blocks.
        pub blocks: Vec<BlockInfo>,
        /// Whether the archive is solid.
        pub solid: bool,
    }

    /// `std::io::Read + Seek` over a source's window `[start, end)`.
    struct SourceReader {
        src: Source,
        start: u64,
        end: u64,
        pos: u64,
    }

    impl SourceReader {
        fn new(src: Source, start: u64, len: u64) -> Self {
            let end = start.saturating_add(len).min(src.len());
            SourceReader {
                src,
                start,
                end,
                pos: start,
            }
        }
    }

    impl Read for SourceReader {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let left = self.end.saturating_sub(self.pos);
            let n = usize::try_from(left).map_or(buf.len(), |l| l.min(buf.len()));
            let Some(dst) = buf.get_mut(..n) else {
                return Ok(0);
            };
            if n == 0 {
                return Ok(0);
            }
            self.src
                .read_exact_at(self.pos, dst)
                .map_err(|e| std::io::Error::other(format!("{e:?}")))?;
            self.pos = self.pos.saturating_add(n as u64);
            Ok(n)
        }
    }

    impl Seek for SourceReader {
        fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
            let len = self.end.saturating_sub(self.start);
            let target = match to {
                SeekFrom::Start(o) => Some(o),
                SeekFrom::End(d) => len.checked_add_signed(d),
                SeekFrom::Current(d) => self.pos.saturating_sub(self.start).checked_add_signed(d),
            };
            let t = target
                .filter(|t| *t <= len)
                .ok_or_else(|| std::io::Error::other("seek outside the 7z archive"))?;
            self.pos = self.start.saturating_add(t);
            Ok(t)
        }
    }

    fn bad(field: &'static str) -> Error {
        read::bad(SEVENZ, 0, field)
    }

    /// Parses the header of the 7z archive in `src` (a packed header is decoded by `sevenz-rust2`).
    ///
    /// # Errors
    /// `Error::Format` when the signature or the header does not parse; `Error::Limit` for more members than
    /// `limits` allow.
    pub fn read_listing(src: &Source, limits: &Limits) -> Result<Listing, Error> {
        let mut head = [0u8; 32];
        if src.len() < SIGNATURE_HEADER_LEN {
            return Err(read::short(SEVENZ, 0, SIGNATURE_HEADER_LEN.saturating_sub(src.len())));
        }
        src.read_exact_at(0, &mut head)?;
        let sh = signature_header(&head).ok_or_else(|| bad("7z signature header"))?;
        if !sh.crc_ok {
            return Err(bad("7z start header CRC-32"));
        }
        let end = sh.end().ok_or_else(|| bad("7z next header offset"))?;
        if end > src.len() {
            return Err(read::short(SEVENZ, SIGNATURE_HEADER_LEN, end.saturating_sub(src.len())));
        }
        if sh.next_size > HEADER_MAX {
            return Err(Error::Limit {
                what: "7z header size",
                limit: HEADER_MAX,
                needed: sh.next_size,
            });
        }
        let mut r = SourceReader::new(src.clone(), 0, src.len());
        let a = Archive::read(&mut r, &Password::empty()).map_err(|e| Error::Format {
            node: None,
            format: SEVENZ,
            offset: SIGNATURE_HEADER_LEN.saturating_add(sh.next_offset),
            kind: FormatErrorKind::Inconsistent {
                what: match e {
                    sevenz_rust2::Error::UnsupportedCompressionMethod(_) => "a packed header's method",
                    _ => "the 7z header",
                },
            },
        })?;
        if a.files.len() as u64 > limits.max_entries || a.files.len() > MEMBERS_MAX || a.blocks.len() > MEMBERS_MAX {
            return Err(Error::Limit {
                what: "entries per container",
                limit: limits.max_entries,
                needed: a.files.len() as u64,
            });
        }
        let firsts = a.stream_map.block_first_pack_stream_index();
        let offsets = a.stream_map.pack_stream_offsets();
        let sizes = a.pack_sizes();
        let mut blocks = Vec::with_capacity(a.blocks.len());
        for (b, block) in a.blocks.iter().enumerate() {
            let first = firsts.get(b).copied().unwrap_or(usize::MAX);
            let streams = firsts
                .get(b.saturating_add(1))
                .copied()
                .unwrap_or(sizes.len())
                .saturating_sub(first);
            let packed = match (offsets.get(first), sizes.get(first)) {
                (Some(o), Some(s)) => SIGNATURE_HEADER_LEN
                    .checked_add(a.pack_pos())
                    .and_then(|p| p.checked_add(*o))
                    .map(|p| (p, *s)),
                _ => None,
            };
            let coders: Vec<Coder> = block
                .ordered_coder_iter()
                .map(|(i, c)| Coder {
                    method: Method::of(c.encoder_method_id()),
                    props: c.properties().to_vec(),
                    unpack: block.get_unpack_size_at_index(i),
                })
                .collect();
            let unsupported = if streams != 1 {
                Some(format!("a block of {streams} packed streams (BCJ2)"))
            } else if coders.len() != block.coders.len() || coders.is_empty() {
                Some("a coder graph that is not one chain".to_owned())
            } else if let Some(c) = coders.iter().find(|c| matches!(c.method, Method::Other(_))) {
                Some(format!("coder {}", c.method.name()))
            } else if packed.is_none_or(|(p, s)| p.checked_add(s).is_none_or(|e| e > src.len())) {
                Some("a packed stream outside the file".to_owned())
            } else {
                None
            };
            blocks.push(BlockInfo {
                unpack: block.get_unpack_size(),
                packed: packed.unwrap_or((0, 0)),
                coders,
                unsupported,
            });
        }
        // members of a block are consecutive in header order; each starts where the previous one ended
        let mut offset_in: Vec<u64> = alloc::vec![0; blocks.len()];
        let mut members = Vec::with_capacity(a.files.len());
        for (i, f) in a.files.iter().enumerate() {
            let block = a.stream_map.file_block_index.get(i).copied().flatten();
            let at = match block {
                Some(b) if f.has_stream() && f.size() > 0 => {
                    let slot = offset_in.get_mut(b).ok_or_else(|| bad("7z member block index"))?;
                    let at = *slot;
                    *slot = slot.checked_add(f.size()).ok_or_else(|| bad("7z member sizes"))?;
                    Some((b, at))
                }
                _ => None,
            };
            let mut raw = Vec::with_capacity(f.name().len().saturating_mul(2));
            for u in f.name().encode_utf16() {
                raw.extend_from_slice(&u.to_le_bytes());
            }
            members.push(Member {
                name: Name::decode(&raw, NameEnc::Utf16Le),
                dir: f.is_directory(),
                size: f.size(),
                crc32: f.has_crc.then(|| u32::try_from(f.crc).unwrap_or(u32::MAX)),
                at,
            });
        }
        for (b, used) in offset_in.iter().enumerate() {
            if blocks.get(b).is_some_and(|bl| *used > bl.unpack) {
                return Err(bad("7z member sizes beyond their block"));
            }
        }
        Ok(Listing {
            members,
            blocks,
            solid: a.is_solid,
        })
    }

    /// The working set of a block's chain: its dictionaries.
    fn working_set(b: &BlockInfo) -> u64 {
        let dict = b
            .coders
            .iter()
            .map(|c| match c.method {
                Method::Lzma => lzma_dict(&c.props).map_or(0, u64::from),
                Method::Lzma2 => lzma2_dict(&c.props).map_or(0, u64::from),
                _ => 0,
            })
            .sum::<u64>();
        dict.saturating_add(PRODUCE_MAX as u64).saturating_add(1 << 20)
    }

    /// LZMA's dictionary size: the `u32le` after its properties byte.
    fn lzma_dict(props: &[u8]) -> Option<u32> {
        le_u32(props, 1)
    }

    /// LZMA2's dictionary size from its one property byte.
    fn lzma2_dict(props: &[u8]) -> Option<u32> {
        let b = u32::from(*props.first()?);
        if b > 40 {
            return None;
        }
        if b == 40 {
            return Some(u32::MAX);
        }
        Some((2 | (b & 1)) << (b / 2).saturating_add(11))
    }

    /// A block's decode chain: `Send` natively, not on `wasm32`, where a source is not.
    #[cfg(not(target_arch = "wasm32"))]
    type Chain = Box<dyn Read + Send>;
    /// A block's decode chain: `Send` natively, not on `wasm32`, where a source is not.
    #[cfg(target_arch = "wasm32")]
    type Chain = Box<dyn Read>;

    fn decode_error(e: impl core::fmt::Display) -> IoError {
        IoError::Backend {
            code: -1,
            message: format!("7z: {e}").into_boxed_str(),
        }
    }

    /// An LZMA coder over the codec crate's streaming decoder (its state boxed where it is built, so no frame holds it
    /// by value): the block's input pulled from the reader below, `unpack` bytes out.
    struct LzmaRead {
        inner: Chain,
        dec: LzmaDecoder,
        buf: Vec<u8>,
        at: usize,
        len: usize,
        eof: bool,
    }

    impl Read for LzmaRead {
        fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
            if out.is_empty() {
                return Ok(0);
            }
            loop {
                if self.at >= self.len && !self.eof {
                    self.len = self.inner.read(&mut self.buf)?;
                    self.at = 0;
                    self.eof = self.len == 0;
                }
                let input = self.buf.get(self.at..self.len).unwrap_or_default();
                let step = self
                    .dec
                    .decode(input, out, self.eof)
                    .map_err(|e| std::io::Error::other(format!("7z LZMA: {e:?}")))?;
                self.at = self.at.saturating_add(step.consumed);
                if step.produced > 0 || step.done {
                    return Ok(step.produced);
                }
                if self.eof && step.consumed == 0 {
                    return Err(std::io::Error::other("7z LZMA: the block's input ended early"));
                }
            }
        }
    }

    // Each reader is built by value before it is boxed: one per function keeps every frame small (the policy's 16 KiB,
    // `clippy::large_stack_frames`), whatever the coder.
    #[inline(never)]
    fn lzma(r: Chain, unpack: u64, props: u8, dict: u32) -> Result<Chain, IoError> {
        let limits = CodecLimits {
            output: u64::MAX,
            working_set: u64::MAX,
        };
        let dec = LzmaDecoder::new(LzmaProps { props, dict_size: dict }, unpack, &limits).map_err(decode_error)?;
        Ok(Box::new(LzmaRead {
            inner: r,
            dec,
            buf: alloc::vec![0u8; 64 << 10],
            at: 0,
            len: 0,
            eof: false,
        }))
    }

    #[inline(never)]
    fn lzma2(r: Chain, dict: u32) -> Chain {
        Box::new(Lzma2Reader::new(r, dict, None))
    }

    #[inline(never)]
    fn bcj(r: Chain, kind: &str) -> Chain {
        Box::new(match kind {
            "x86" => BcjReader::new_x86(r, 0),
            "arm" => BcjReader::new_arm(r, 0),
            "armt" => BcjReader::new_arm_thumb(r, 0),
            "arm64" => BcjReader::new_arm64(r, 0),
            "ppc" => BcjReader::new_ppc(r, 0),
            "sparc" => BcjReader::new_sparc(r, 0),
            "ia64" => BcjReader::new_ia64(r, 0),
            _ => BcjReader::new_riscv(r, 0),
        })
    }

    #[inline(never)]
    fn delta(r: Chain, distance: usize) -> Chain {
        Box::new(DeltaReader::new(r, distance))
    }

    /// The decode chain of block `b` over `src`.
    fn chain(src: &Source, b: &BlockInfo) -> Result<Chain, IoError> {
        if let Some(why) = &b.unsupported {
            return Err(decode_error(why));
        }
        let mut r: Chain = Box::new(SourceReader::new(src.clone(), b.packed.0, b.packed.1));
        for c in &b.coders {
            r = match &c.method {
                Method::Copy => r,
                Method::Lzma => {
                    let props = *c.props.first().ok_or_else(|| decode_error("LZMA properties"))?;
                    let dict = lzma_dict(&c.props).ok_or_else(|| decode_error("LZMA properties"))?;
                    lzma(r, c.unpack, props, dict)?
                }
                Method::Lzma2 => lzma2(r, lzma2_dict(&c.props).ok_or_else(|| decode_error("LZMA2 properties"))?),
                Method::Bcj(kind) => bcj(r, kind),
                Method::Delta => delta(r, usize::from(c.props.first().copied().unwrap_or(0)) + 1),
                Method::Other(_) => return Err(decode_error("an unsupported coder")),
            };
        }
        Ok(r)
    }

    struct BlockFactory {
        src: Source,
        block: BlockInfo,
    }

    impl ProducerFactory for BlockFactory {
        fn build(&mut self, _cx: &dyn DriveCtx) -> Result<Box<dyn Producer>, IoError> {
            Ok(Box::new(BlockProducer {
                chain: chain(&self.src, &self.block)?,
                src: self.src.clone(),
                block: self.block.clone(),
                produced: 0,
                buf: Vec::new(),
            }))
        }
    }

    /// Decodes one block, at most [`PRODUCE_MAX`] bytes per step.
    struct BlockProducer {
        chain: Chain,
        src: Source,
        block: BlockInfo,
        produced: u64,
        buf: Vec<u8>,
    }

    impl Producer for BlockProducer {
        fn stage(&self) -> &'static str {
            "7z.block"
        }

        fn final_len(&self) -> u64 {
            self.block.unpack
        }

        fn working_set(&self) -> u64 {
            working_set(&self.block)
        }

        fn produce(
            &mut self,
            out: &mut dyn FnMut(&[u8]) -> Result<(), IoError>,
            cx: &dyn DriveCtx,
        ) -> Result<Produced, IoError> {
            if cx.cancelled() {
                return Err(IoError::Cancelled);
            }
            let want = usize::try_from(self.block.unpack.saturating_sub(self.produced))
                .map_or(PRODUCE_MAX, |l| l.min(PRODUCE_MAX));
            self.buf.clear();
            self.buf.resize(want, 0);
            let mut got = 0usize;
            while got < want {
                let dst = self.buf.get_mut(got..want).unwrap_or_default();
                let n = self.chain.read(dst).map_err(decode_error)?;
                if n == 0 {
                    return Err(IoError::Decode {
                        codec: "7z",
                        input_offset: self.block.packed.0,
                        produced: self.produced.saturating_add(got as u64),
                    });
                }
                got = got.saturating_add(n);
            }
            if let Some(piece) = self.buf.get(..got)
                && !piece.is_empty()
            {
                out(piece)?;
            }
            self.produced = self.produced.saturating_add(got as u64);
            cx.progress("7z.block", self.produced, self.block.unpack);
            Ok(if self.produced == self.block.unpack {
                Produced::Done
            } else {
                Produced::More
            })
        }

        fn restart(&mut self) -> Result<(), IoError> {
            self.chain = chain(&self.src, &self.block)?;
            self.produced = 0;
            Ok(())
        }
    }

    /// An opened 7z archive.
    pub struct SevenZContainer {
        src: Source,
        listing: Listing,
        entries: Vec<Entry>,
        diags: Vec<Diagnostic>,
    }

    impl core::fmt::Debug for SevenZContainer {
        fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
            f.debug_struct("SevenZContainer")
                .field("members", &self.listing.members.len())
                .field("blocks", &self.listing.blocks.len())
                .finish_non_exhaustive()
        }
    }

    impl SevenZContainer {
        /// Opens the archive in `src`.
        ///
        /// # Errors
        /// As [`read_listing`].
        pub fn open(src: &Source, ctx: &OpCtx<'_>) -> Result<SevenZContainer, Error> {
            let listing = read_listing(src, ctx.limits)?;
            let mut diags = Vec::new();
            for (b, bl) in listing.blocks.iter().enumerate() {
                if let Some(why) = &bl.unsupported {
                    diags.push(codes::SZ0001.diag(format!("block {b}: {why}")));
                }
            }
            let entries = listing
                .members
                .iter()
                .map(|m| {
                    if m.dir {
                        Entry::dir(m.name.clone())
                    } else {
                        Entry::file(m.name.clone(), m.size)
                    }
                })
                .collect();
            Ok(SevenZContainer {
                src: src.clone(),
                listing,
                entries,
                diags,
            })
        }

        /// The header's listing.
        #[must_use]
        pub fn listing(&self) -> &Listing {
            &self.listing
        }
    }

    impl Container for SevenZContainer {
        fn entries(&self) -> &[Entry] {
            &self.entries
        }

        fn open_entry(&self, i: usize, _ctx: &OpCtx<'_>) -> Result<(EntrySource, EntryOrigin), Error> {
            let m = self.listing.members.get(i).ok_or(Error::NotFound)?;
            if m.dir {
                return Err(Error::NotFound);
            }
            let Some((b, offset)) = m.at else {
                // a member without a stream: empty
                return Ok((
                    EntrySource::Bytes(Arc::new(Memory::new(Vec::new()))),
                    EntryOrigin::Window { offset: 0 },
                ));
            };
            let bl = self.listing.blocks.get(b).ok_or(Error::Internal)?;
            if let Some(why) = &bl.unsupported {
                return Err(Error::unsupported(Some(SEVENZ), why));
            }
            Ok((
                EntrySource::Shared {
                    stream: u32::try_from(b).map_err(|_| Error::Internal)?,
                    offset,
                    len: m.size,
                },
                EntryOrigin::Decoded {
                    codec: CodecId::SEVENZ,
                    input: bl.packed.0..bl.packed.0.saturating_add(bl.packed.1),
                },
            ))
        }

        fn shared_stream(&self, stream: u32, _ctx: &OpCtx<'_>) -> Result<EntrySource, Error> {
            let bl = self.listing.blocks.get(stream as usize).ok_or(Error::NotFound)?;
            if let Some(why) = &bl.unsupported {
                return Err(Error::unsupported(Some(SEVENZ), why));
            }
            Ok(EntrySource::Stream(StreamSpec {
                len: bl.unpack,
                codec: CodecId::SEVENZ,
                factory: Box::new(BlockFactory {
                    src: self.src.clone(),
                    block: bl.clone(),
                }),
            }))
        }

        fn diagnostics(&self) -> &[Diagnostic] {
            &self.diags
        }

        fn outcome(&self) -> Outcome {
            let gaps: Vec<ngfxe_fw_core::Gap> = self
                .listing
                .blocks
                .iter()
                .filter_map(|b| b.unsupported.as_ref())
                .map(|why| ngfxe_fw_core::Gap {
                    what: format!("7z block: {why}").into(),
                })
                .collect();
            if gaps.is_empty() {
                Outcome::Supported
            } else {
                Outcome::Partial { missing: gaps }
            }
        }
    }
}
