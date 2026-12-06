// SPDX-License-Identifier: MPL-2.0

//! Container entries: names, node-free provenance, and how an entry's bytes reach the VFS.
//!
//! How a container hands over bytes ([`EntrySource`]). Format crates are `no_std` and cannot depend on the VFS,
//! which owns the progressive `Materialized` store (spill, retention, limits) and the chunk cache. A container returns
//! random-access bytes ([`EntrySource::Bytes`]: windows, memory, concatenations, sparse images, transforms), or
//! describes a decode for the VFS to run: a progressive stream with a [`ProducerFactory`] ([`EntrySource::Stream`]:
//! zip inflate, an MSZIP folder, a `.dpc` LZMA stream), independent 32 KiB chunks ([`EntrySource::Chunked`]:
//! InstallShield compressed files), or a window of one of the container's shared streams ([`EntrySource::Shared`]):
//! the members of a solid stream are windows over one decode, which the VFS materialises once per opened container
//! ([`Container::shared_stream`](crate::Container::shared_stream)).
//!
//! Where no VFS runs (a test, the test kit's reader), [`drain`] reads random-access bytes or a progressive stream whole
//! through a sink, which may stop it early.

use alloc::borrow::ToOwned;
use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use core::ops::{ControlFlow, Range};

use crate::ctx::{OpCtx, Stage};
use crate::error::Error;
use crate::integrity::Check;
use crate::privacy::Privacy;
use crate::vocab::{CodecId, Endian, XformId};
use ngfxe_bytes::{DriveCtx, IoError, MaybeSend, NoDrive, Source};

/// How a name's raw bytes are encoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NameEnc {
    /// 7-bit ASCII.
    Ascii,
    /// IBM PC code page 437 (zip names without the UTF-8 flag).
    Cp437,
    /// Windows-1252 (MS-CAB, InstallShield tables before major 17, `.dpc` directories).
    Cp1252,
    /// UTF-8.
    Utf8,
    /// UTF-16LE (InstallShield major ≥ 17, IS 2011 records, FAT long names).
    Utf16Le,
    /// A synthetic ASCII name (views, synthetic entries).
    Synthetic,
}

/// A name: its raw bytes exactly as stored, a decoded display form (invalid sequences become U+FFFD), and the encoding.
/// Files are never renamed in the graph; only the extraction layout sanitises.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Name {
    raw: Box<[u8]>,
    display: Box<str>,
    enc: NameEnc,
}

impl fmt::Debug for Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Name({:?}, {:?})", self.display, self.enc)
    }
}

impl fmt::Display for Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.display)
    }
}

/// Windows-1252 0x80–0x9F as Unicode.org's CP1252.TXT maps it: `None` (shown as U+FFFD) for its five undefined bytes,
/// 0x81, 0x8D, 0x8F, 0x90 and 0x9D, which `ngfxe-transcode`'s web table reads as C1 controls.
const CP1252_HIGH: [Option<char>; 32] = [
    Some('\u{20AC}'),
    None,
    Some('\u{201A}'),
    Some('\u{0192}'),
    Some('\u{201E}'),
    Some('\u{2026}'),
    Some('\u{2020}'),
    Some('\u{2021}'),
    Some('\u{02C6}'),
    Some('\u{2030}'),
    Some('\u{0160}'),
    Some('\u{2039}'),
    Some('\u{0152}'),
    None,
    Some('\u{017D}'),
    None,
    None,
    Some('\u{2018}'),
    Some('\u{2019}'),
    Some('\u{201C}'),
    Some('\u{201D}'),
    Some('\u{2022}'),
    Some('\u{2013}'),
    Some('\u{2014}'),
    Some('\u{02DC}'),
    Some('\u{2122}'),
    Some('\u{0161}'),
    Some('\u{203A}'),
    Some('\u{0153}'),
    None,
    Some('\u{017E}'),
    Some('\u{0178}'),
];

/// IBM code page 437, 0x80–0xFF (the Unicode.org mapping).
const CP437_HIGH: [u16; 128] = [
    0x00C7, 0x00FC, 0x00E9, 0x00E2, 0x00E4, 0x00E0, 0x00E5, 0x00E7, 0x00EA, 0x00EB, 0x00E8, 0x00EF, 0x00EE, 0x00EC,
    0x00C4, 0x00C5, 0x00C9, 0x00E6, 0x00C6, 0x00F4, 0x00F6, 0x00F2, 0x00FB, 0x00F9, 0x00FF, 0x00D6, 0x00DC, 0x00A2,
    0x00A3, 0x00A5, 0x20A7, 0x0192, 0x00E1, 0x00ED, 0x00F3, 0x00FA, 0x00F1, 0x00D1, 0x00AA, 0x00BA, 0x00BF, 0x2310,
    0x00AC, 0x00BD, 0x00BC, 0x00A1, 0x00AB, 0x00BB, 0x2591, 0x2592, 0x2593, 0x2502, 0x2524, 0x2561, 0x2562, 0x2556,
    0x2555, 0x2563, 0x2551, 0x2557, 0x255D, 0x255C, 0x255B, 0x2510, 0x2514, 0x2534, 0x252C, 0x251C, 0x2500, 0x253C,
    0x255E, 0x255F, 0x255A, 0x2554, 0x2569, 0x2566, 0x2560, 0x2550, 0x256C, 0x2567, 0x2568, 0x2564, 0x2565, 0x2559,
    0x2558, 0x2552, 0x2553, 0x256B, 0x256A, 0x2518, 0x250C, 0x2588, 0x2584, 0x258C, 0x2590, 0x2580, 0x03B1, 0x00DF,
    0x0393, 0x03C0, 0x03A3, 0x03C3, 0x00B5, 0x03C4, 0x03A6, 0x0398, 0x03A9, 0x03B4, 0x221E, 0x03C6, 0x03B5, 0x2229,
    0x2261, 0x00B1, 0x2265, 0x2264, 0x2320, 0x2321, 0x00F7, 0x2248, 0x00B0, 0x2219, 0x00B7, 0x221A, 0x207F, 0x00B2,
    0x25A0, 0x00A0,
];

fn decode_byte(enc: NameEnc, b: u8) -> char {
    match (enc, b) {
        (_, 0..=0x7F) => char::from(b),
        (NameEnc::Cp1252, 0x80..=0x9F) => CP1252_HIGH
            .get(usize::from(b.saturating_sub(0x80)))
            .copied()
            .flatten()
            .unwrap_or(char::REPLACEMENT_CHARACTER),
        (NameEnc::Cp1252, _) => char::from(b), // 0xA0..=0xFF equal Latin-1
        (NameEnc::Cp437, _) => CP437_HIGH
            .get(usize::from(b.saturating_sub(0x80)))
            .and_then(|&u| char::from_u32(u32::from(u)))
            .unwrap_or(char::REPLACEMENT_CHARACTER),
        _ => char::REPLACEMENT_CHARACTER,
    }
}

fn encode_char(enc: NameEnc, c: char, out: &mut Vec<u8>) -> bool {
    if c.is_ascii() {
        out.push(c as u8);
        return true;
    }
    let found = match enc {
        NameEnc::Cp1252 => {
            let code = u32::from(c);
            if (0xA0..=0xFF).contains(&code) {
                u8::try_from(code).ok()
            } else {
                CP1252_HIGH
                    .iter()
                    .position(|&m| m == Some(c))
                    .and_then(|i| u8::try_from(i.saturating_add(0x80)).ok())
            }
        }
        NameEnc::Cp437 => CP437_HIGH
            .iter()
            .position(|&u| u32::from(u) == u32::from(c))
            .and_then(|i| u8::try_from(i.saturating_add(0x80)).ok()),
        _ => None,
    };
    match found {
        Some(b) => {
            out.push(b);
            true
        }
        None => false,
    }
}

/// What a UTF-16 decode makes of an odd byte at the end of its bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OddByte {
    /// U+FFFD, as a lone surrogate becomes.
    Replace,
    /// Nothing: the byte is dropped.
    Drop,
}

/// UTF-16 text in `order`, lossy: a lone surrogate becomes U+FFFD, and an odd byte at the end what `odd` says. Every
/// format crate's UTF-16 decode (names, file-manager fields, text files).
#[must_use]
pub fn utf16_lossy(raw: &[u8], order: Endian, odd: OddByte) -> String {
    let units = raw.chunks(2).filter_map(|p| match <[u8; 2]>::try_from(p) {
        Ok(b) => Some(order.u16_from_bytes(b)),
        Err(_) => (odd == OddByte::Replace).then_some(0xFFFD),
    });
    char::decode_utf16(units)
        .map(|r| r.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

/// `text` up to (not including) its first NUL: the string a fixed-size, NUL-padded field holds.
#[must_use]
pub fn until_nul(mut text: String) -> String {
    if let Some(at) = text.find('\0') {
        text.truncate(at);
    }
    text
}

impl Name {
    /// A name from raw bytes in `enc`; the display form is decoded (lossy).
    #[must_use]
    pub fn decode(raw: &[u8], enc: NameEnc) -> Name {
        let display: String = match enc {
            NameEnc::Utf8 | NameEnc::Synthetic => String::from_utf8_lossy(raw).into_owned(),
            NameEnc::Ascii => raw
                .iter()
                .map(|&b| {
                    if b.is_ascii() {
                        char::from(b)
                    } else {
                        char::REPLACEMENT_CHARACTER
                    }
                })
                .collect(),
            NameEnc::Cp1252 | NameEnc::Cp437 => raw.iter().map(|&b| decode_byte(enc, b)).collect(),
            NameEnc::Utf16Le => utf16_lossy(raw, Endian::Little, OddByte::Replace),
        };
        Name {
            raw: raw.into(),
            display: display.into_boxed_str(),
            enc,
        }
    }

    /// A synthetic ASCII name (views such as `@overlay`, synthetic entries).
    #[must_use]
    pub fn synthetic(s: &str) -> Name {
        Name {
            raw: s.as_bytes().into(),
            display: s.into(),
            enc: NameEnc::Synthetic,
        }
    }

    /// A UTF-8 name.
    #[must_use]
    pub fn utf8(s: &str) -> Name {
        Name {
            raw: s.as_bytes().into(),
            display: s.into(),
            enc: NameEnc::Utf8,
        }
    }

    /// The raw bytes, exactly as stored.
    #[must_use]
    pub fn raw(&self) -> &[u8] {
        &self.raw
    }

    /// The decoded display form.
    #[must_use]
    pub fn display(&self) -> &str {
        &self.display
    }

    /// The encoding.
    #[must_use]
    pub fn enc(&self) -> NameEnc {
        self.enc
    }

    /// Whether the display form encodes back to exactly the raw bytes (a path segment is then
    /// rendered from the display form, otherwise from the raw bytes, escaped).
    #[must_use]
    pub fn round_trips(&self) -> bool {
        let mut out = Vec::with_capacity(self.raw.len());
        let ok = match self.enc {
            NameEnc::Utf8 | NameEnc::Synthetic => {
                out.extend_from_slice(self.display.as_bytes());
                true
            }
            NameEnc::Ascii => self.display.chars().all(|c| encode_char(NameEnc::Ascii, c, &mut out)),
            NameEnc::Cp1252 | NameEnc::Cp437 => self.display.chars().all(|c| encode_char(self.enc, c, &mut out)),
            NameEnc::Utf16Le => {
                for u in self.display.encode_utf16() {
                    out.extend_from_slice(&u.to_le_bytes());
                }
                true
            }
        };
        ok && out.as_slice() == &*self.raw
    }
}

impl From<&str> for Name {
    fn from(s: &str) -> Name {
        Name::utf8(s)
    }
}

/// What kind of child an entry is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EntryKind {
    /// A file with bytes.
    File,
    /// A directory (children only).
    Dir,
    /// Another entry's bytes under another name (an InstallShield link alias).
    Alias,
}

/// One entry of a container.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The name, with `/` as the only separator between path components.
    pub name: Name,
    /// File, directory or alias.
    pub kind: EntryKind,
    /// The length of the entry's bytes, when known without decoding.
    pub len: Option<u64>,
    /// The class of the entry's bytes, from provenance (roots start at private).
    pub privacy: Privacy,
    /// For an alias: the index of the entry whose bytes it names.
    pub alias_of: Option<usize>,
    /// Checks the container already has for this entry (a descriptor MD5 verified, a CRC failed).
    pub checks: Vec<Check>,
}

impl Entry {
    /// A file entry of class private.
    #[must_use]
    pub fn file(name: Name, len: u64) -> Entry {
        Entry {
            name,
            kind: EntryKind::File,
            len: Some(len),
            privacy: Privacy::Private,
            alias_of: None,
            checks: Vec::new(),
        }
    }

    /// A directory entry.
    #[must_use]
    pub fn dir(name: Name) -> Entry {
        Entry {
            name,
            kind: EntryKind::Dir,
            len: None,
            privacy: Privacy::Public,
            alias_of: None,
            checks: Vec::new(),
        }
    }
}

/// A member a [`crate::MemberResolver`] returned; containers never learn node ids.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MemberId(pub u32);

/// A part of an assembled entry: the container's own source, or a set member.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PartRef {
    /// The container's own source.
    SelfSource,
    /// A set member.
    Member(MemberId),
}

/// Node-free provenance of an entry, relative to the container's own source; the VFS turns it into an `Origin` when it
/// creates the child node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EntryOrigin {
    /// Byte-mappable 1:1 at `offset` of the container's source.
    Window {
        /// The offset.
        offset: u64,
    },
    /// Decoded from `input` (not byte-mappable).
    Decoded {
        /// The codec.
        codec: CodecId,
        /// The compressed input range.
        input: Range<u64>,
    },
    /// The same offsets as the container's source, transformed.
    Transformed {
        /// The transform.
        xform: XformId,
    },
    /// Assembled from parts: `(part, part range, offset in the entry)`.
    Assembled {
        /// The parts.
        parts: Vec<(PartRef, Range<u64>, u64)>,
    },
    /// The same bytes as another entry.
    Alias {
        /// The entry index.
        entry: usize,
    },
}

/// Whether a producer has more to give.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Produced {
    /// More output follows.
    More,
    /// The stream is complete.
    Done,
}

/// The most output a [`Producer`] emits per [`produce`](Producer::produce) call: 1 MiB.
pub const PRODUCE_MAX: usize = 1 << 20;

/// A progressive decoder the VFS drives into its `Materialized` store. Never a plain `Send`: producers hold their
/// parent `Source`.
pub trait Producer: MaybeSend {
    /// The progress stage id (`"zip.inflate"`, `"mscf.folder"`, `"dpc.lzma"`).
    fn stage(&self) -> &'static str;
    /// The final output length, declared before decoding.
    fn final_len(&self) -> u64;
    /// The working set charged before the first produce (dictionaries, rings).
    fn working_set(&self) -> u64;
    /// Emits the next piece of output (at most [`PRODUCE_MAX`] bytes per call) through `out`; checks `cx` for
    /// cancellation and ticks its progress.
    ///
    /// # Errors
    /// A decode failure, a refused charge, cancellation.
    fn produce(
        &mut self,
        out: &mut dyn FnMut(&[u8]) -> Result<(), IoError>,
        cx: &dyn DriveCtx,
    ) -> Result<Produced, IoError>;
    /// Back to output offset 0, for a reader that decodes the stream again; the VFS keeps every block it decodes and
    /// does not.
    ///
    /// # Errors
    /// When the producer cannot restart.
    fn restart(&mut self) -> Result<(), IoError>;
}

/// Builds a [`Producer`] at the first drive.
pub trait ProducerFactory: MaybeSend {
    /// A fresh producer at output offset 0.
    ///
    /// # Errors
    /// When the producer cannot be built (a refused charge, a key that is required).
    fn build(&mut self, cx: &dyn DriveCtx) -> Result<Box<dyn Producer>, IoError>;
}

/// A progressive stream the VFS materialises.
pub struct StreamSpec {
    /// The final length (known up front for every producer the archive needs).
    pub len: u64,
    /// The codec, for provenance.
    pub codec: CodecId,
    /// The factory.
    pub factory: Box<dyn ProducerFactory>,
}

impl fmt::Debug for StreamSpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StreamSpec")
            .field("len", &self.len)
            .field("codec", &self.codec)
            .finish_non_exhaustive()
    }
}

/// Independent chunks over a compressed stream, each decoded on demand (InstallShield: `u16le` length + raw DEFLATE, 32
/// KiB of output per chunk, the last one shorter).
pub struct ChunkedSpec {
    /// The chunk stream (a window or a concatenation across volumes).
    pub input: Source,
    /// The expanded length.
    pub len: u64,
    /// Output bytes per non-final chunk.
    pub chunk_out: u32,
    /// The codec.
    pub codec: CodecId,
}

impl fmt::Debug for ChunkedSpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ChunkedSpec")
            .field("input_len", &self.input.len())
            .field("len", &self.len)
            .field("chunk_out", &self.chunk_out)
            .finish_non_exhaustive()
    }
}

/// How a container hands an entry's (or a view's) bytes to the VFS (see the module docs).
pub enum EntrySource {
    /// Random-access bytes.
    Bytes(Source),
    /// A progressive decode.
    Stream(StreamSpec),
    /// Independent chunks.
    Chunked(ChunkedSpec),
    /// `[offset, offset + len)` of the container's shared stream `stream`
    /// ([`Container::shared_stream`](crate::Container::shared_stream)), materialised once for every entry that
    /// windows it.
    Shared {
        /// The shared stream's index.
        stream: u32,
        /// Where the entry starts in the stream's output.
        offset: u64,
        /// The entry's length.
        len: u64,
    },
}

impl fmt::Debug for EntrySource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EntrySource::Bytes(s) => f.debug_tuple("Bytes").field(&s.len()).finish(),
            EntrySource::Stream(s) => f.debug_tuple("Stream").field(s).finish(),
            EntrySource::Chunked(c) => f.debug_tuple("Chunked").field(c).finish(),
            EntrySource::Shared { stream, offset, len } => f
                .debug_struct("Shared")
                .field("stream", stream)
                .field("offset", offset)
                .field("len", len)
                .finish(),
        }
    }
}

impl EntrySource {
    /// The length of the bytes this source yields.
    #[must_use]
    pub fn len(&self) -> u64 {
        match self {
            EntrySource::Bytes(s) => s.len(),
            EntrySource::Stream(s) => s.len,
            EntrySource::Chunked(c) => c.len,
            EntrySource::Shared { len, .. } => *len,
        }
    }

    /// Whether it yields no bytes.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl From<Source> for EntrySource {
    fn from(s: Source) -> Self {
        EntrySource::Bytes(s)
    }
}

/// The largest step [`drain`] reads of random-access bytes at once.
const DRAIN_STEP: usize = 1 << 20;

/// What [`drain`] hands each piece of an entry to; `Break` once it has what it needs.
pub type DrainSink<'a> = dyn FnMut(&[u8]) -> Result<ControlFlow<()>, IoError> + 'a;

/// Reads `es` whole through `sink`, as an entry is read without the VFS: random-access bytes a step of at most 1 MiB
/// at a time, each step a [`checkpoint`](OpCtx::checkpoint) of `stage` first; a progressive stream's producer built
/// and driven until it is done, with no drive context (nothing outside charges or cancels it).
///
/// The sink's `Break` ends the drain early, once the step that returned it is over: the rest of that step's output
/// (one producer call may emit more than once) still reaches the sink.
///
/// # Errors
/// [`Error::Internal`] for a chunked or a shared source (decoding the one needs the installer codecs, the other its
/// container's [`shared_stream`](crate::Container::shared_stream)); what reading, building or producing fails with,
/// and what the sink fails with, each an [`IoError`] made an [`Error`] as `?` makes it.
pub fn drain(es: EntrySource, ctx: &OpCtx<'_>, stage: Stage, sink: &mut DrainSink<'_>) -> Result<(), Error> {
    match es {
        EntrySource::Bytes(s) => {
            let len = s.len();
            let mut buf = alloc::vec![0u8; DRAIN_STEP.min(usize::try_from(len).unwrap_or(0))];
            let mut at = 0u64;
            while at < len {
                ctx.checkpoint(stage, at, Some(len))?;
                let n = usize::try_from(len.saturating_sub(at))
                    .unwrap_or(usize::MAX)
                    .min(buf.len());
                let piece = buf.get_mut(..n).ok_or(Error::Internal)?;
                s.read_exact_at(at, piece)?;
                at = at.saturating_add(n as u64);
                if sink(piece)?.is_break() {
                    break;
                }
            }
            Ok(())
        }
        EntrySource::Stream(mut spec) => {
            let mut p = spec.factory.build(&NoDrive)?;
            let mut stop = false;
            loop {
                let r = p.produce(
                    &mut |b| {
                        if sink(b)?.is_break() {
                            stop = true;
                        }
                        Ok(())
                    },
                    &NoDrive,
                )?;
                if r == Produced::Done || stop {
                    return Ok(());
                }
            }
        }
        EntrySource::Chunked(_) | EntrySource::Shared { .. } => Err(Error::Internal),
    }
}

/// Splits `path` on `/` and `\` into components, dropping empty ones and a leading separator; `.` and `..` are returned
/// as they are, for the caller to escape (they never climb out of a container).
#[must_use]
pub fn path_components(path: &str) -> Vec<String> {
    path.split(['/', '\\'])
        .filter(|c| !c.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects)]
mod tests {
    use alloc::boxed::Box;
    use alloc::sync::Arc;
    use alloc::vec;
    use alloc::vec::Vec;
    use core::ops::ControlFlow;
    use core::sync::atomic::{AtomicUsize, Ordering};

    use ngfxe_bytes::{DriveCtx, IoError, Memory};

    use super::{
        ChunkedSpec, EntrySource, Name, NameEnc, OddByte, Produced, Producer, ProducerFactory, StreamSpec, drain,
        path_components, until_nul, utf16_lossy,
    };
    use crate::ctx::{DefaultCtx, OpCtx, Stage};
    use crate::error::Error;
    use crate::vocab::{CodecId, Endian};

    /// Emits `pieces`, `per_call` of them each produce, counting the calls.
    struct Pieces {
        pieces: Vec<Vec<u8>>,
        next: usize,
        per_call: usize,
        calls: Arc<AtomicUsize>,
    }

    impl Producer for Pieces {
        fn stage(&self) -> &'static str {
            "test.pieces"
        }
        fn final_len(&self) -> u64 {
            self.pieces.iter().map(|p| p.len() as u64).sum()
        }
        fn working_set(&self) -> u64 {
            0
        }
        fn produce(
            &mut self,
            out: &mut dyn FnMut(&[u8]) -> Result<(), IoError>,
            _cx: &dyn DriveCtx,
        ) -> Result<Produced, IoError> {
            self.calls.fetch_add(1, Ordering::Relaxed);
            for _ in 0..self.per_call {
                if let Some(p) = self.pieces.get(self.next) {
                    out(p)?;
                    self.next += 1;
                }
            }
            Ok(if self.next >= self.pieces.len() {
                Produced::Done
            } else {
                Produced::More
            })
        }
        fn restart(&mut self) -> Result<(), IoError> {
            self.next = 0;
            Ok(())
        }
    }

    struct PiecesFactory(Vec<Vec<u8>>, usize, Arc<AtomicUsize>);

    impl ProducerFactory for PiecesFactory {
        fn build(&mut self, _cx: &dyn DriveCtx) -> Result<Box<dyn Producer>, IoError> {
            Ok(Box::new(Pieces {
                pieces: self.0.clone(),
                next: 0,
                per_call: self.1,
                calls: Arc::clone(&self.2),
            }))
        }
    }

    /// A stream of `pieces`, and the count of its producer's calls.
    fn stream(pieces: &[&[u8]], per_call: usize) -> (EntrySource, Arc<AtomicUsize>) {
        let calls = Arc::new(AtomicUsize::new(0));
        let pieces: Vec<Vec<u8>> = pieces.iter().map(|p| p.to_vec()).collect();
        let len = pieces.iter().map(|p| p.len() as u64).sum();
        let factory = Box::new(PiecesFactory(pieces, per_call, Arc::clone(&calls)));
        (
            EntrySource::Stream(StreamSpec {
                len,
                codec: CodecId::DEFLATE,
                factory,
            }),
            calls,
        )
    }

    fn collect(es: EntrySource, ctx: &OpCtx<'_>) -> Result<Vec<u8>, Error> {
        let mut out = Vec::new();
        drain(es, ctx, Stage("test.drain"), &mut |b| {
            out.extend_from_slice(b);
            Ok(ControlFlow::Continue(()))
        })?;
        Ok(out)
    }

    #[test]
    fn bytes_are_read_a_mebibyte_at_a_time_each_step_a_checkpoint() {
        let data: Vec<u8> = (0..(5usize << 19)).map(|i| (i % 251) as u8).collect();
        let d = DefaultCtx::default();
        let mut steps = Vec::new();
        drain(
            EntrySource::Bytes(Memory::source(data.clone())),
            &d.ctx(),
            Stage("test.drain"),
            &mut |b| {
                steps.push(b.to_vec());
                Ok(ControlFlow::Continue(()))
            },
        )
        .unwrap();
        assert_eq!(
            steps.iter().map(Vec::len).collect::<Vec<_>>(),
            [1 << 20, 1 << 20, 1 << 19]
        );
        assert_eq!(steps.concat(), data);
        assert_eq!(
            collect(EntrySource::Bytes(Memory::source(Vec::new())), &d.ctx()),
            Ok(Vec::new())
        );
        // a cancel during a step is seen at the next one's checkpoint
        let mut seen = 0;
        let cancelled = drain(
            EntrySource::Bytes(Memory::source(data)),
            &d.ctx(),
            Stage("test.drain"),
            &mut |_| {
                seen += 1;
                d.cancel.cancel();
                Ok(ControlFlow::Continue(()))
            },
        );
        assert_eq!((cancelled, seen), (Err(Error::Cancelled), 1));
        assert_eq!(
            collect(EntrySource::Bytes(Memory::source(vec![1])), &d.ctx()),
            Err(Error::Cancelled),
            "the first step checks too"
        );
    }

    #[test]
    fn a_stream_is_driven_to_its_end() {
        let d = DefaultCtx::default();
        let (es, calls) = stream(&[b"ab", b"", b"cde", b"f"], 1);
        assert_eq!(collect(es, &d.ctx()), Ok(b"abcdef".to_vec()));
        assert_eq!(calls.load(Ordering::Relaxed), 4);
    }

    #[test]
    fn a_break_ends_the_drain_after_its_step() {
        let d = DefaultCtx::default();
        let (es, calls) = stream(&[b"ab", b"cd", b"ef", b"gh"], 2);
        let mut out = Vec::new();
        drain(es, &d.ctx(), Stage("test.drain"), &mut |b| {
            out.extend_from_slice(b);
            Ok(ControlFlow::Break(()))
        })
        .unwrap();
        assert_eq!(
            (out.as_slice(), calls.load(Ordering::Relaxed)),
            (&b"abcd"[..], 1),
            "the step's rest still arrives"
        );
        let mut steps = 0;
        let bytes = EntrySource::Bytes(Memory::source(vec![7u8; 3 << 20]));
        drain(bytes, &d.ctx(), Stage("test.drain"), &mut |_| {
            steps += 1;
            Ok(ControlFlow::Break(()))
        })
        .unwrap();
        assert_eq!(steps, 1);
    }

    #[test]
    fn a_sink_error_and_the_sources_it_cannot_read() {
        let d = DefaultCtx::default();
        let eof = IoError::UnexpectedEof {
            offset: 0,
            wanted: 1,
            len: 0,
        };
        let failing = |es| drain(es, &d.ctx(), Stage("test.drain"), &mut |_| Err(eof.clone()));
        assert_eq!(
            failing(EntrySource::Bytes(Memory::source(vec![1]))),
            Err(Error::Io(eof.clone()))
        );
        assert_eq!(failing(stream(&[b"x"], 1).0), Err(Error::Io(eof.clone())));
        let shared = EntrySource::Shared {
            stream: 0,
            offset: 0,
            len: 1,
        };
        assert_eq!(collect(shared, &d.ctx()), Err(Error::Internal));
        let chunked = EntrySource::Chunked(ChunkedSpec {
            input: Memory::source(vec![0; 4]),
            len: 1,
            chunk_out: 1 << 15,
            codec: CodecId::DEFLATE,
        });
        assert_eq!(collect(chunked, &d.ctx()), Err(Error::Internal));
    }

    #[test]
    fn cp1252_and_cp437_decode_and_round_trip() {
        let n = Name::decode(&[b'a', 0x80, 0xE9], NameEnc::Cp1252);
        assert_eq!(n.display(), "a\u{20AC}\u{E9}");
        assert!(n.round_trips());
        let undefined = Name::decode(&[0x81], NameEnc::Cp1252);
        assert_eq!(undefined.display(), "\u{FFFD}");
        assert!(!undefined.round_trips(), "an undefined byte renders from raw");
        let d = Name::decode(&[0x80, 0x9B, 0xFF], NameEnc::Cp437);
        assert_eq!(d.display(), "\u{C7}\u{A2}\u{A0}");
        assert!(d.round_trips());
    }

    #[test]
    fn utf16_and_ascii() {
        let le = Name::decode(&[b'h', 0, b'i', 0], NameEnc::Utf16Le);
        assert_eq!(le.display(), "hi");
        assert!(le.round_trips());
        let odd = Name::decode(&[b'h', 0, b'i'], NameEnc::Utf16Le);
        assert_eq!(odd.display(), "h\u{FFFD}");
        assert!(!odd.round_trips());
        let a = Name::decode(&[b'x', 0xC3], NameEnc::Ascii);
        assert_eq!(a.display(), "x\u{FFFD}");
        assert!(!a.round_trips());
        assert!(Name::synthetic("@overlay").round_trips());
        let bad_utf8 = Name::decode(&[0xFF], NameEnc::Utf8);
        assert!(!bad_utf8.round_trips());
    }

    #[test]
    fn utf16_text_in_either_order_lossy() {
        assert_eq!(utf16_lossy(&[b'A', 0, b'b', 0], Endian::Little, OddByte::Replace), "Ab");
        assert_eq!(utf16_lossy(&[0, b'A', 0, b'b'], Endian::Big, OddByte::Drop), "Ab");
        // a lone surrogate and an odd byte at the end
        let raw = [0x00, 0x41, 0xD8, 0x00, 0x00, 0x42, 0x00];
        assert_eq!(utf16_lossy(&raw, Endian::Big, OddByte::Replace), "A\u{FFFD}B\u{FFFD}");
        assert_eq!(utf16_lossy(&raw, Endian::Big, OddByte::Drop), "A\u{FFFD}B");
        assert_eq!(
            utf16_lossy(&[0xD8, 0x00, 0x00, 0x41, 0x00], Endian::Big, OddByte::Replace),
            "\u{FFFD}A\u{FFFD}"
        );
        // a pair is one character
        assert_eq!(
            utf16_lossy(&[0x3D, 0xD8, 0x00, 0xDE], Endian::Little, OddByte::Drop),
            "\u{1F600}"
        );
        assert_eq!(utf16_lossy(&[], Endian::Big, OddByte::Replace), "");
    }

    #[test]
    fn a_field_ends_at_its_first_nul() {
        let field = |raw: &[u8]| until_nul(utf16_lossy(raw, Endian::Big, OddByte::Replace));
        assert_eq!(field(&[0, b'A', 0, b'b', 0, 0, 0, b'x']), "Ab");
        assert_eq!(field(&[0x00, 0x41, 0x00, 0x00, 0x00, 0x42]), "A");
        assert_eq!(
            field(&[0xD8, 0x00, 0x00, 0x00, 0x00, 0x41]),
            "\u{FFFD}",
            "a lone surrogate before the NUL"
        );
        assert_eq!(field(&[0, b'A', 0]), "A\u{FFFD}", "no NUL: the whole field");
    }

    #[test]
    fn components_drop_leading_and_empty_separators() {
        assert_eq!(path_components("\\Disk1\\\\a/b"), vec!["Disk1", "a", "b"]);
        assert_eq!(path_components("../x"), vec!["..", "x"]);
    }
}
