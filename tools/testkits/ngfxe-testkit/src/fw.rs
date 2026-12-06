// SPDX-License-Identifier: MPL-2.0

//! The format layer's tests' side of the VFS, for the tests that may not depend on it (the format crates', the trials',
//! the fuzz harnesses'): what a probe sees of bytes in memory, the formats that claim them, and an entry's bytes read
//! the way the VFS materialises them.
//!
//! - **Probes**: [`both_ends`] is what the VFS shows a node it reads at random (the first and last [`WINDOW`] bytes),
//!   [`head_only`] what it shows of a decoded stream it does not read ahead of; [`probe`] and [`claims`] ask one
//!   format or a registry.
//! - **Reads**: random-access bytes read, a progressive stream driven to its end
//!   ([`ngfxe_fw_core::entry::drain`]), a chunked stream through the caller's decoder (the InstallShield codec is
//!   the installer's: the kit shares no code with the parsers), a shared stream's window cut from one decode per
//!   container ([`Reader`]). A read is [`Bound::Exact`], held to the length its source states as the VFS holds a
//!   container to it, or [`Bound::Max`] for a walk over hostile input.
//! - **Listed digests**: [`Reader::verify`] holds an entry, read as the VFS reads it, to the digest its container
//!   lists for it ([`Listed`]: a CRC-32, a gzip trailer, an MD5), which the containers state and do not check;
//!   [`Listed::verdict`] holds an entry already read whole.
//! - **Hostile streams**: [`produce_some`] drives a stream a few steps, its output dropped.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ops::ControlFlow;

use ngfxe_bytes::NoDrive;
use ngfxe_digest::Md5;
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_core::entry::{self, EntrySource, Produced, StreamSpec};
use ngfxe_fw_core::format::{Candidate, Container, Format, NoSiblings, Probe};
use ngfxe_fw_core::{Error, FormatId, OpCtx, Source, Stage, Verdict};

/// The probe window at each end of a node: the VFS's `PROBE_WINDOW`, held equal by `ngfxe-fw-vfs`'s session test.
pub const WINDOW: usize = 64 << 10;

/// What a probe sees of `bytes` (named `name`) as the VFS shows a node it reads at random: the first and the last
/// [`WINDOW`] bytes, no parent, no siblings.
#[must_use]
pub fn both_ends<'a>(bytes: &'a [u8], name: Option<&'a str>) -> Probe<'a> {
    Probe {
        tail: bytes.get(bytes.len().saturating_sub(WINDOW)..).unwrap_or_default(),
        ..head_only(bytes, name)
    }
}

/// What a probe sees of `bytes` (named `name`) as the VFS shows a decoded stream, which it does not read ahead of: the
/// first [`WINDOW`] bytes and no tail, no parent, no siblings.
#[must_use]
pub fn head_only<'a>(bytes: &'a [u8], name: Option<&'a str>) -> Probe<'a> {
    Probe {
        head: bytes.get(..bytes.len().min(WINDOW)).unwrap_or_default(),
        tail: &[],
        len: bytes.len() as u64,
        name,
        parent: None,
        siblings: &NoSiblings,
    }
}

/// The candidates `f` offers for `p`, in its order.
#[must_use]
pub fn probe(f: &dyn Format, p: &Probe<'_>) -> Vec<Candidate> {
    let mut out = Vec::new();
    f.probe(p, &mut out);
    out
}

/// The formats of `formats` that claim `p`, best first (equal confidences in `formats`' order).
#[must_use]
pub fn claims(formats: &[Box<dyn Format>], p: &Probe<'_>) -> Vec<FormatId> {
    let mut c: Vec<Candidate> = formats.iter().flat_map(|f| probe(f.as_ref(), p)).collect();
    c.sort_by_key(|c| std::cmp::Reverse(c.confidence));
    c.into_iter().map(|c| c.format).collect()
}

/// How much of an entry a read takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bound {
    /// All of it, held to the length its source states (what the VFS requires of a container).
    Exact,
    /// About `n` bytes at most, the stated lengths not held (a walk over hostile input): a source or a stream that
    /// states more than `n` is refused, and so are random-access bytes or a chunked stream's input or output over
    /// `n`; a stream stops once past `n`, keeping the rest of its last step.
    Max(u64),
}

/// What decodes a chunked stream's input whole (the installer's `is_chunk` codec, which the kit does not link).
pub type ChunkDecoder = dyn Fn(&[u8]) -> Result<Vec<u8>, Error>;

/// A digest a container lists for one of its entries, which [`Reader::verify`] holds the entry's bytes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Listed {
    /// A CRC-32: a zip or an NFP package's member's (`ZipCrc`), a RAR member's (`RarCrc`).
    Crc32(u32),
    /// A gzip member's trailer (`GzipCrc`: a Freeman installer's member).
    Gzip {
        /// Its CRC-32.
        crc32: u32,
        /// Its ISIZE: the length modulo 2³².
        isize: u32,
    },
    /// An MD5: an InstallShield file descriptor's (`IsMd5`).
    Md5([u8; 16]),
}

impl Listed {
    /// Whether `bytes`, an entry read whole without its container ([`drain`], [`drain_with`]), are what it lists:
    /// `Pass` or `Fail`.
    #[must_use]
    pub fn verdict(self, bytes: &[u8]) -> Verdict {
        let mut d = Digesting::of(self);
        d.update(bytes);
        d.verdict(self)
    }
}

/// A [`Listed`] digest taken over bytes as they are read.
struct Digesting {
    crc: crc32fast::Hasher,
    md5: Option<Md5>,
    len: u64,
}

impl Digesting {
    fn of(want: Listed) -> Self {
        Digesting {
            crc: crc32fast::Hasher::new(),
            md5: matches!(want, Listed::Md5(_)).then(Md5::new),
            len: 0,
        }
    }

    fn update(&mut self, b: &[u8]) {
        match &mut self.md5 {
            Some(m) => m.update(b),
            None => self.crc.update(b),
        }
        self.len += b.len() as u64;
    }

    fn verdict(self, want: Listed) -> Verdict {
        let holds = match want {
            Listed::Crc32(c) => self.crc.finalize() == c,
            Listed::Gzip { crc32, isize } => {
                self.crc.finalize() == crc32 && (self.len & 0xFFFF_FFFF) == u64::from(isize)
            }
            Listed::Md5(m) => self.md5.is_some_and(|h| h.finalize() == m),
        };
        if holds { Verdict::Pass } else { Verdict::Fail }
    }
}

/// The stage a kit read checkpoints (no progress is reported).
const STAGE: Stage = Stage("testkit.read");

fn refused(n: u64, needed: u64) -> Error {
    Error::Limit {
        what: "bytes a test reads",
        limit: n,
        needed,
    }
}

/// Every byte of `src`.
///
/// # Errors
/// [`Error::Internal`] for a source longer than this host's address space; what reading it fails with.
pub fn read_all(src: &Source) -> Result<Vec<u8>, Error> {
    read_within(src, Bound::Exact)
}

/// Every byte of `src`, refused above `bound`.
///
/// # Errors
/// [`Error::Limit`] for a source over [`Bound::Max`]; as [`read_all`].
pub fn read_within(src: &Source, bound: Bound) -> Result<Vec<u8>, Error> {
    if let Bound::Max(n) = bound
        && src.len() > n
    {
        return Err(refused(n, src.len()));
    }
    let mut v = vec![0u8; usize::try_from(src.len()).map_err(|_| Error::Internal)?];
    src.read_exact_at(0, &mut v)?;
    Ok(v)
}

/// The bytes of an entry source that is neither chunked nor a shared window, held to its stated length.
///
/// # Errors
/// [`Error::Internal`] for a chunked or a shared source and for bytes of another length than stated; what reading,
/// building or producing fails with.
pub fn drain(es: EntrySource) -> Result<Vec<u8>, Error> {
    bytes_of(es, Bound::Exact, None)
}

/// As [`drain`], a chunked source decoded by `chunks` (an entry source with no container to read it through).
///
/// # Errors
/// As [`drain`]; what `chunks` fails with.
pub fn drain_with(es: EntrySource, chunks: &ChunkDecoder) -> Result<Vec<u8>, Error> {
    bytes_of(es, Bound::Exact, Some(chunks))
}

/// Builds `spec`'s producer and drives it at most `steps` times, its output dropped, until it is done or fails: a
/// stream out of hostile input exercised without trusting the length it states (the caller bounds that).
pub fn produce_some(spec: &mut StreamSpec, steps: usize) {
    if let Ok(mut p) = spec.factory.build(&NoDrive) {
        for _ in 0..steps {
            if !matches!(p.produce(&mut |_| Ok(()), &NoDrive), Ok(Produced::More)) {
                break;
            }
        }
    }
}

fn held(bound: Bound, out: Vec<u8>, stated: u64) -> Result<Vec<u8>, Error> {
    match bound {
        Bound::Exact if out.len() as u64 != stated => Err(Error::Internal),
        Bound::Max(n) if out.len() as u64 > n => Err(refused(n, out.len() as u64)),
        _ => Ok(out),
    }
}

/// `es`'s bytes under `bound`: a shared window is the [`Reader`]'s, a chunked stream `chunks`'.
fn bytes_of(es: EntrySource, bound: Bound, chunks: Option<&ChunkDecoder>) -> Result<Vec<u8>, Error> {
    let stated = es.len();
    if let Bound::Max(n) = bound
        && stated > n
    {
        return Err(refused(n, stated));
    }
    match es {
        EntrySource::Bytes(s) => read_within(&s, bound),
        EntrySource::Stream(_) => {
            let d = DefaultCtx::default();
            let mut out = Vec::new();
            entry::drain(es, &d.ctx(), STAGE, &mut |b| {
                out.extend_from_slice(b);
                Ok(match bound {
                    Bound::Max(n) if out.len() as u64 > n => ControlFlow::Break(()),
                    _ => ControlFlow::Continue(()),
                })
            })?;
            match bound {
                Bound::Exact => held(bound, out, stated),
                Bound::Max(_) => Ok(out),
            }
        }
        EntrySource::Chunked(spec) => {
            let decode = chunks.ok_or(Error::Internal)?;
            let input = read_within(&spec.input, bound)?;
            held(bound, decode(&input)?, stated)
        }
        EntrySource::Shared { .. } => Err(Error::Internal),
    }
}

/// Reads a container's entries as the VFS would, each shared stream decoded once (the decode kept while the reader
/// lives; a failed one is tried again).
pub struct Reader<'a> {
    c: &'a dyn Container,
    bound: Bound,
    chunks: Option<&'a ChunkDecoder>,
    shared: RefCell<BTreeMap<u32, Vec<u8>>>,
}

impl<'a> Reader<'a> {
    /// A reader of `c`'s entries, [`Bound::Exact`], with no chunk decoder (a chunked entry is [`Error::Internal`]).
    #[must_use]
    pub fn new(c: &'a dyn Container) -> Self {
        Reader {
            c,
            bound: Bound::Exact,
            chunks: None,
            shared: RefCell::new(BTreeMap::new()),
        }
    }

    /// Reads under `bound` instead.
    #[must_use]
    pub fn bounded(self, bound: Bound) -> Self {
        Reader { bound, ..self }
    }

    /// Decodes chunked entries with `decode`.
    #[must_use]
    pub fn chunks(self, decode: &'a ChunkDecoder) -> Self {
        Reader {
            chunks: Some(decode),
            ..self
        }
    }

    /// The container.
    #[must_use]
    pub fn container(&self) -> &'a dyn Container {
        self.c
    }

    /// Entry `i`'s bytes.
    ///
    /// # Errors
    /// What opening it fails with; as [`Reader::read`].
    pub fn entry(&self, i: usize, ctx: &OpCtx<'_>) -> Result<Vec<u8>, Error> {
        let (es, _) = self.c.open_entry(i, ctx)?;
        self.read(es, ctx)
    }

    /// The bytes of `es`, one of the container's entry sources: a shared window cut from its stream's one decode.
    ///
    /// # Errors
    /// [`Error::Internal`] for a window outside its stream, a chunked source with no decoder and (under
    /// [`Bound::Exact`]) bytes of another length than stated; [`Error::Limit`] over [`Bound::Max`]; what opening,
    /// reading, building or producing fails with.
    pub fn read(&self, es: EntrySource, ctx: &OpCtx<'_>) -> Result<Vec<u8>, Error> {
        let EntrySource::Shared { stream, offset, len } = es else {
            return bytes_of(es, self.bound, self.chunks);
        };
        if let Bound::Max(n) = self.bound
            && len > n
        {
            return Err(refused(n, len));
        }
        if !self.shared.borrow().contains_key(&stream) {
            let whole = bytes_of(self.c.shared_stream(stream, ctx)?, self.bound, self.chunks)?;
            self.shared.borrow_mut().insert(stream, whole);
        }
        let shared = self.shared.borrow();
        let whole = shared.get(&stream).ok_or(Error::Internal)?;
        let a = usize::try_from(offset).map_err(|_| Error::Internal)?;
        let b = a
            .checked_add(usize::try_from(len).map_err(|_| Error::Internal)?)
            .ok_or(Error::Internal)?;
        whole.get(a..b).map(<[u8]>::to_vec).ok_or(Error::Internal)
    }

    /// Entry `i` read as [`Reader::entry`] reads it and held to `want`, the digest its container lists for it: `Pass`
    /// or `Fail`. Under [`Bound::Exact`], random-access bytes and a progressive stream are digested as they are read
    /// ([`ngfxe_fw_core::entry::drain`]), never held whole.
    ///
    /// # Errors
    /// As [`Reader::entry`]: an entry that does not read has no verdict.
    pub fn verify(&self, i: usize, want: Listed, ctx: &OpCtx<'_>) -> Result<Verdict, Error> {
        let (es, _) = self.c.open_entry(i, ctx)?;
        let mut d = Digesting::of(want);
        match es {
            EntrySource::Bytes(_) | EntrySource::Stream(_) if self.bound == Bound::Exact => {
                let stated = es.len();
                entry::drain(es, ctx, STAGE, &mut |b| {
                    d.update(b);
                    Ok(ControlFlow::Continue(()))
                })?;
                if d.len != stated {
                    return Err(Error::Internal);
                }
            }
            es => d.update(&self.read(es, ctx)?),
        }
        Ok(d.verdict(want))
    }

    /// Every entry's display name and bytes (or the error reading it).
    #[must_use]
    pub fn all(&self, ctx: &OpCtx<'_>) -> Vec<(String, Result<Vec<u8>, Error>)> {
        self.c
            .entries()
            .iter()
            .enumerate()
            .map(|(i, e)| (e.name.display().to_owned(), self.entry(i, ctx)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use ngfxe_bytes::{DriveCtx, IoError, Memory};
    use ngfxe_digest::md5;
    use ngfxe_fw_core::ctx::DefaultCtx;
    use ngfxe_fw_core::entry::{
        ChunkedSpec, Entry, EntryOrigin, EntrySource, Name, Produced, Producer, ProducerFactory, StreamSpec,
    };
    use ngfxe_fw_core::format::{Candidate, Container, Format, Probe, ProbeFit};
    use ngfxe_fw_core::{CodecId, Error, FormatId, OpCtx, Source, Verdict};

    use super::{
        Bound, ChunkDecoder, Listed, Reader, both_ends, claims, drain, drain_with, head_only, probe, produce_some,
        read_all,
    };

    /// Claims bytes that start with its name (the id's after `raw.`), at a confidence of its own, at the offset its
    /// tail's length.
    struct Tagged(&'static str, u8);

    impl Format for Tagged {
        fn id(&self) -> FormatId {
            FormatId::new(self.0)
        }
        fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
            if p.head.starts_with(self.0.trim_start_matches("raw.").as_bytes()) {
                let mut c = Candidate::new(self.id(), self.1, ProbeFit::Exact);
                c.at = p.tail.len() as u64;
                out.push(c);
            }
        }
        fn open(&self, _src: &Source, _c: &Candidate, _ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
            Err(Error::Internal)
        }
    }

    #[test]
    fn probes_see_the_windows_the_vfs_shows() {
        let b: Vec<u8> = (0..200_000u32).map(|i| i as u8).collect();
        let p = both_ends(&b, Some("x.bin"));
        assert_eq!((p.head, p.tail), (&b[..65_536], &b[200_000 - 65_536..]));
        assert_eq!((p.len, p.name, p.parent), (200_000, Some("x.bin"), None));
        let h = head_only(&b, None);
        assert_eq!((h.head.len(), h.tail.len(), h.name), (65_536, 0, None));
        let short = both_ends(b"abc", None);
        assert_eq!((short.head, short.tail), (&b"abc"[..], &b"abc"[..]));
    }

    #[test]
    fn claims_are_best_first_in_registry_order_among_equals() {
        let formats: Vec<Box<dyn Format>> = vec![
            Box::new(Tagged("raw.ab", 40)),
            Box::new(Tagged("raw.a", 90)),
            Box::new(Tagged("raw.abc", 40)),
            Box::new(Tagged("raw.z", 99)),
        ];
        let ids: Vec<FormatId> = claims(&formats, &head_only(b"abcd", None));
        assert_eq!(
            ids,
            [
                FormatId::new("raw.a"),
                FormatId::new("raw.ab"),
                FormatId::new("raw.abc")
            ]
        );
        assert_eq!(
            probe(&Tagged("raw.ab", 1), &both_ends(b"ab", None))[0].at,
            2,
            "the tail reaches the format"
        );
    }

    /// Emits `data` three bytes a step, counting the steps.
    struct Steps {
        data: &'static [u8],
        at: usize,
        steps: &'static AtomicUsize,
    }

    impl Producer for Steps {
        fn stage(&self) -> &'static str {
            "test.steps"
        }
        fn final_len(&self) -> u64 {
            self.data.len() as u64
        }
        fn working_set(&self) -> u64 {
            0
        }
        fn produce(
            &mut self,
            out: &mut dyn FnMut(&[u8]) -> Result<(), IoError>,
            _cx: &dyn DriveCtx,
        ) -> Result<Produced, IoError> {
            self.steps.fetch_add(1, Ordering::Relaxed);
            let end = (self.at + 3).min(self.data.len());
            out(self.data.get(self.at..end).unwrap_or_default())?;
            self.at = end;
            Ok(if self.at == self.data.len() {
                Produced::Done
            } else {
                Produced::More
            })
        }
        fn restart(&mut self) -> Result<(), IoError> {
            self.at = 0;
            Ok(())
        }
    }

    struct StepsFactory(&'static [u8], &'static AtomicUsize);

    impl ProducerFactory for StepsFactory {
        fn build(&mut self, _cx: &dyn DriveCtx) -> Result<Box<dyn Producer>, IoError> {
            Ok(Box::new(Steps {
                data: self.0,
                at: 0,
                steps: self.1,
            }))
        }
    }

    static UNCOUNTED: AtomicUsize = AtomicUsize::new(0);

    /// A stream of `data` stating `len`.
    fn stream(data: &'static [u8], len: u64) -> EntrySource {
        EntrySource::Stream(StreamSpec {
            len,
            codec: CodecId::DEFLATE,
            factory: Box::new(StepsFactory(data, &UNCOUNTED)),
        })
    }

    fn window(offset: u64, len: u64) -> EntrySource {
        EntrySource::Shared { stream: 0, offset, len }
    }

    /// Two entries over one shared stream (`0123456789`), a window past its end, a chunked entry, a stream, a stream one
    /// byte short of its statement and random-access bytes; the shared stream's decodes counted.
    struct Fixed {
        entries: Vec<Entry>,
        decodes: AtomicUsize,
    }

    impl Container for Fixed {
        fn entries(&self) -> &[Entry] {
            &self.entries
        }
        fn open_entry(&self, i: usize, _ctx: &OpCtx<'_>) -> Result<(EntrySource, EntryOrigin), Error> {
            let es = match i {
                0 => window(2, 3),
                1 => window(5, 4),
                2 => window(8, 4),
                3 => EntrySource::Chunked(ChunkedSpec {
                    input: Memory::source(b"xy".to_vec()),
                    len: 4,
                    chunk_out: 1 << 15,
                    codec: CodecId::IS_CHUNK,
                }),
                4 => stream(b"hello world", 11),
                5 => stream(b"hello", 6),
                6 => EntrySource::Bytes(Memory::source(b"abc".to_vec())),
                _ => return Err(Error::NotFound),
            };
            Ok((es, EntryOrigin::Window { offset: 0 }))
        }
        fn shared_stream(&self, stream: u32, _ctx: &OpCtx<'_>) -> Result<EntrySource, Error> {
            if stream != 0 {
                return Err(Error::NotFound);
            }
            self.decodes.fetch_add(1, Ordering::Relaxed);
            Ok(self::stream(b"0123456789", 10))
        }
    }

    fn fixed() -> Fixed {
        Fixed {
            entries: vec![Entry::file(Name::utf8("a"), 3), Entry::file(Name::utf8("b"), 4)],
            decodes: AtomicUsize::new(0),
        }
    }

    fn twice(input: &[u8]) -> Result<Vec<u8>, Error> {
        Ok([input, input].concat())
    }

    fn limit(limit: u64, needed: u64) -> Result<Vec<u8>, Error> {
        Err(Error::Limit {
            what: "bytes a test reads",
            limit,
            needed,
        })
    }

    #[test]
    fn a_read_holds_the_stated_length() {
        assert_eq!(read_all(&Memory::source(b"abc".to_vec())), Ok(b"abc".to_vec()));
        assert_eq!(
            drain(EntrySource::Bytes(Memory::source(b"abc".to_vec()))),
            Ok(b"abc".to_vec())
        );
        assert_eq!(drain(stream(b"hello world", 11)), Ok(b"hello world".to_vec()));
        assert_eq!(
            drain(stream(b"hello", 6)),
            Err(Error::Internal),
            "one byte short of its statement"
        );
        assert_eq!(drain(window(0, 1)), Err(Error::Internal), "a window is the reader's");
        let chunked = || {
            EntrySource::Chunked(ChunkedSpec {
                input: Memory::source(b"xy".to_vec()),
                len: 4,
                chunk_out: 1 << 15,
                codec: CodecId::IS_CHUNK,
            })
        };
        assert_eq!(drain(chunked()), Err(Error::Internal), "no chunk decoder");
        assert_eq!(drain_with(chunked(), &twice), Ok(b"xyxy".to_vec()));
    }

    #[test]
    fn a_reader_decodes_each_shared_stream_once() {
        let c = fixed();
        let d = DefaultCtx::default();
        let ctx = d.ctx();
        let r = Reader::new(&c);
        assert_eq!(
            r.all(&ctx),
            [
                ("a".to_owned(), Ok(b"234".to_vec())),
                ("b".to_owned(), Ok(b"5678".to_vec()))
            ]
        );
        assert_eq!(
            c.decodes.load(Ordering::Relaxed),
            1,
            "one decode for every window of the stream"
        );
        assert_eq!(r.entry(2, &ctx), Err(Error::Internal), "a window past the stream's end");
        assert_eq!(r.entry(3, &ctx), Err(Error::Internal), "no chunk decoder");
        assert_eq!(Reader::new(&c).chunks(&twice).entry(3, &ctx), Ok(b"xyxy".to_vec()));
        let short: &ChunkDecoder = &|_| Ok(vec![0; 3]);
        assert_eq!(
            Reader::new(&c).chunks(short).entry(3, &ctx),
            Err(Error::Internal),
            "one byte short"
        );
    }

    #[test]
    fn an_entry_is_held_to_the_digest_its_container_lists() {
        let c = fixed();
        let d = DefaultCtx::default();
        let ctx = d.ctx();
        let r = Reader::new(&c).chunks(&twice);
        let crc = |b: &[u8]| Listed::Crc32(crc32fast::hash(b));
        let gzip = |b: &[u8], isize| Listed::Gzip {
            crc32: crc32fast::hash(b),
            isize,
        };
        // a shared window, a chunked entry, a stream, random-access bytes
        assert_eq!(r.verify(0, crc(b"234"), &ctx), Ok(Verdict::Pass));
        assert_eq!(r.verify(3, Listed::Md5(md5(b"xyxy")), &ctx), Ok(Verdict::Pass));
        assert_eq!(r.verify(4, gzip(b"hello world", 11), &ctx), Ok(Verdict::Pass));
        assert_eq!(r.verify(6, crc(b"abc"), &ctx), Ok(Verdict::Pass));
        // other bytes, another length
        assert_eq!(r.verify(0, crc(b"235"), &ctx), Ok(Verdict::Fail));
        assert_eq!(r.verify(3, Listed::Md5([0; 16]), &ctx), Ok(Verdict::Fail));
        assert_eq!(r.verify(4, gzip(b"hello world", 12), &ctx), Ok(Verdict::Fail));
        assert_eq!(r.verify(6, crc(b"abx"), &ctx), Ok(Verdict::Fail));
        // an entry that does not read has no verdict
        assert_eq!(
            r.verify(5, crc(b"hello"), &ctx),
            Err(Error::Internal),
            "one byte short of its statement"
        );
        assert_eq!(
            r.verify(2, crc(b""), &ctx),
            Err(Error::Internal),
            "a window past the stream's end"
        );
        assert_eq!(r.verify(7, crc(b""), &ctx), Err(Error::NotFound));
        // a bounded reader digests what it reads
        let small = Reader::new(&c).bounded(Bound::Max(16));
        assert_eq!(small.verify(4, crc(b"hello world"), &ctx), Ok(Verdict::Pass));
        assert_eq!(
            small.verify(5, crc(b"hello"), &ctx),
            Ok(Verdict::Pass),
            "a stream's length not held"
        );
        // bytes already read
        assert_eq!(gzip(b"abc", 3).verdict(b"abc"), Verdict::Pass);
        assert_eq!(gzip(b"abc", 4).verdict(b"abc"), Verdict::Fail);
        assert_eq!(Listed::Md5(md5(b"abc")).verdict(b"abx"), Verdict::Fail);
    }

    #[test]
    fn a_bounded_read_refuses_what_states_more_and_stops_a_stream_past_it() {
        let c = fixed();
        let d = DefaultCtx::default();
        let ctx = d.ctx();
        let small = Reader::new(&c).bounded(Bound::Max(3)).chunks(&twice);
        assert_eq!(small.entry(0, &ctx), limit(3, 10), "the stream states more");
        assert_eq!(small.entry(1, &ctx), limit(3, 4), "the window states more");
        assert_eq!(small.entry(3, &ctx), limit(3, 4), "the chunked entry states more");
        let roomy = Reader::new(&c).bounded(Bound::Max(4)).chunks(&twice);
        assert_eq!(roomy.entry(3, &ctx), Ok(b"xyxy".to_vec()));
        let over: &ChunkDecoder = &|_| Ok(vec![0; 5]);
        assert_eq!(
            Reader::new(&c).bounded(Bound::Max(4)).chunks(over).entry(3, &ctx),
            limit(4, 5)
        );
        // a stream's length is not held: it stops once past the bound, with the rest of its step
        assert_eq!(roomy.read(stream(b"0123456789", 4), &ctx), Ok(b"012345".to_vec()));
        assert_eq!(roomy.read(stream(b"01", 4), &ctx), Ok(b"01".to_vec()));
        assert_eq!(
            super::read_within(&Memory::source(vec![0; 5]), Bound::Max(4)),
            limit(4, 5)
        );
    }

    #[test]
    fn produce_some_stops_at_its_step_count_or_the_end() {
        static STEPS: AtomicUsize = AtomicUsize::new(0);
        let mut spec = StreamSpec {
            len: u64::MAX,
            codec: CodecId::DEFLATE,
            factory: Box::new(StepsFactory(b"0123456789", &STEPS)),
        };
        produce_some(&mut spec, 2);
        assert_eq!(STEPS.load(Ordering::Relaxed), 2);
        produce_some(&mut spec, 64);
        assert_eq!(STEPS.load(Ordering::Relaxed), 2 + 4, "done after four steps");
    }
}
