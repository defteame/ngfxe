// SPDX-License-Identifier: MPL-2.0

//! The session end to end over a synthetic archive format defined here (`archive.tst`) and a set format
//! (`installer.tstset`): listing, paths and resolution, nested descents, progressive and chunked entries, set views
//! with member resolution, provenance, limits, loops, roots, close and extraction.

use std::sync::{Arc, Mutex};

use ngfxe_bytes::{DriveCtx, IoError, Memory, Source, Window};
use ngfxe_fw_codec::CodecLimits;
use ngfxe_fw_codec::deflate::Inflater;
use ngfxe_fw_core::ctx::{NoKeys, NoProgress};
use ngfxe_fw_core::entry::{
    ChunkedSpec, Entry, EntryOrigin, EntrySource, Name, PartRef, Produced, Producer, ProducerFactory, StreamSpec,
};
use ngfxe_fw_core::format::{
    Candidate, Container, DirView, Format, FormatRole, MemberResolver, MemberScope, Probe, ProbeFit, SetFormat,
    ViewContent, ViewDesc,
};
use ngfxe_fw_core::{
    Cancel, Check, CheckKind, CodecId, DiagSink, Diagnostic, Error, FacetKind, FacetSet, FormatId, Guard,
    IntegrityState, Limits, NodeId, OpCtx, Outcome, Privacy, PrivacyPolicy, Verdict,
};
use ngfxe_fw_vfs::{
    BundleManifest, Config, ExtractLayout, ExtractOpts, ExtractSink, HostServices, Origin, Registry, SafePath, Session,
    SinkWriter,
};
use ngfxe_testkit::Rng;
use ngfxe_testkit::synth::is_chunk as sis;

// ---- a synthetic archive format -----------------------------------------------------------------------------------

const TST: FormatId = FormatId::new("archive.tst");
const TST_ALT: FormatId = FormatId::new("archive.tst-alt");
const TSTSET: FormatId = FormatId::new("installer.tstset");

#[derive(Clone, Copy, PartialEq, Eq)]
enum Method {
    Stored = 0,
    Deflate = 1,
    Chunked = 2,
    Dir = 3,
    Private = 4,
    Damaged = 5,
}

struct Member {
    name: String,
    method: Method,
    data: Vec<u8>,
}

fn member(name: &str, method: Method, data: &[u8]) -> Member {
    Member {
        name: name.into(),
        method,
        data: data.to_vec(),
    }
}

/// `TST1`, u32 count, then `u16 name_len, name, u8 method, u32 stored_len, u32 out_len, data` per member.
fn archive(members: &[Member]) -> Vec<u8> {
    let mut out = b"TST1".to_vec();
    out.extend_from_slice(&(members.len() as u32).to_le_bytes());
    for m in members {
        let (stored, out_len) = match m.method {
            Method::Deflate => (miniz_oxide::deflate::compress_to_vec(&m.data, 6), m.data.len()),
            Method::Chunked => (sis::stream(&m.data, sis::ChunkCoding::Miniz(6)), m.data.len()),
            Method::Dir => (Vec::new(), 0),
            _ => (m.data.clone(), m.data.len()),
        };
        out.extend_from_slice(&(m.name.len() as u16).to_le_bytes());
        out.extend_from_slice(m.name.as_bytes());
        out.push(m.method as u8);
        out.extend_from_slice(&(stored.len() as u32).to_le_bytes());
        out.extend_from_slice(&(out_len as u32).to_le_bytes());
        out.extend_from_slice(&stored);
    }
    out
}

struct Tst;

struct TstContainer {
    src: Source,
    entries: Vec<Entry>,
    spans: Vec<(u64, u64, u64, u8)>,
    views: Vec<ViewDesc>,
}

fn read_all(src: &Source) -> Vec<u8> {
    let mut v = vec![0u8; src.len() as usize];
    src.read_exact_at(0, &mut v).unwrap();
    v
}

impl Format for Tst {
    fn id(&self) -> FormatId {
        TST
    }

    fn role(&self) -> FormatRole {
        FormatRole::Transport
    }

    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
        if p.head.starts_with(b"TST1") {
            out.push(Candidate::new(TST, 90, ProbeFit::Exact).because("TST1", Some(0..4)));
        }
    }

    fn open(&self, src: &Source, _c: &Candidate, _ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        let b = read_all(src);
        let bad = || Error::unsupported(Some(TST), "malformed");
        let n = u32::from_le_bytes(b.get(4..8).ok_or_else(bad)?.try_into().unwrap()) as usize;
        let mut at = 8usize;
        let (mut entries, mut spans) = (Vec::new(), Vec::new());
        for _ in 0..n {
            let nl = u16::from_le_bytes(b.get(at..at + 2).ok_or_else(bad)?.try_into().unwrap()) as usize;
            let name = String::from_utf8(b.get(at + 2..at + 2 + nl).ok_or_else(bad)?.to_vec()).unwrap();
            at += 2 + nl;
            let method = *b.get(at).ok_or_else(bad)?;
            let stored = u32::from_le_bytes(b.get(at + 1..at + 5).ok_or_else(bad)?.try_into().unwrap()) as u64;
            let out_len = u32::from_le_bytes(b.get(at + 5..at + 9).ok_or_else(bad)?.try_into().unwrap()) as u64;
            at += 9;
            let mut e = if method == Method::Dir as u8 {
                Entry::dir(Name::utf8(&name))
            } else {
                Entry::file(Name::utf8(&name), out_len)
            };
            if method == Method::Private as u8 {
                e.privacy = Privacy::UnitData;
            }
            if method == Method::Damaged as u8 {
                e.checks.push(Check::new(CheckKind::ZipCrc, Verdict::Fail));
            }
            entries.push(e);
            spans.push((at as u64, stored, out_len, method));
            at += stored as usize;
        }
        Ok(Box::new(TstContainer {
            src: src.clone(),
            entries,
            spans,
            views: vec![ViewDesc {
                name: "raw",
                arg: None,
                facets: FacetSet::EMPTY,
            }],
        }))
    }
}

struct DeflateFactory {
    input: Source,
    len: u64,
}

struct DeflateProducer {
    input: Source,
    pos: u64,
    len: u64,
    inf: Inflater,
}

impl ProducerFactory for DeflateFactory {
    fn build(&mut self, _cx: &dyn DriveCtx) -> Result<Box<dyn Producer>, IoError> {
        Ok(Box::new(DeflateProducer {
            input: self.input.clone(),
            pos: 0,
            len: self.len,
            inf: Inflater::new(&CodecLimits::default()).map_err(IoError::from)?,
        }))
    }
}

impl Producer for DeflateProducer {
    fn stage(&self) -> &'static str {
        "tst.inflate"
    }

    fn final_len(&self) -> u64 {
        self.len
    }

    fn working_set(&self) -> u64 {
        64 * 1024
    }

    fn produce(
        &mut self,
        out: &mut dyn FnMut(&[u8]) -> Result<(), IoError>,
        _cx: &dyn DriveCtx,
    ) -> Result<Produced, IoError> {
        if self.inf.is_done() {
            return Ok(Produced::Done);
        }
        let n = (self.input.len() - self.pos).min(16 * 1024) as usize;
        let mut buf = vec![0u8; n];
        self.input.read_exact_at(self.pos, &mut buf)?;
        let more = self.pos + (n as u64) < self.input.len();
        let mut pieces = Vec::new();
        let fed = self
            .inf
            .feed(&buf, more, &mut |p| {
                pieces.extend_from_slice(p);
                Ok(())
            })
            .map_err(IoError::from)?;
        out(&pieces)?;
        self.pos += fed.consumed as u64;
        Ok(if fed.done { Produced::Done } else { Produced::More })
    }

    fn restart(&mut self) -> Result<(), IoError> {
        self.pos = 0;
        self.inf = Inflater::new(&CodecLimits::default()).map_err(IoError::from)?;
        Ok(())
    }
}

impl Container for TstContainer {
    fn entries(&self) -> &[Entry] {
        &self.entries
    }

    fn open_entry(&self, i: usize, _ctx: &OpCtx<'_>) -> Result<(EntrySource, EntryOrigin), Error> {
        let &(off, stored, out_len, method) = self.spans.get(i).ok_or(Error::NotFound)?;
        let window: Source = Arc::new(Window::new(self.src.clone(), off, stored)?);
        Ok(match method {
            1 => (
                EntrySource::Stream(StreamSpec {
                    len: out_len,
                    codec: CodecId::DEFLATE,
                    factory: Box::new(DeflateFactory {
                        input: window,
                        len: out_len,
                    }),
                }),
                EntryOrigin::Decoded {
                    codec: CodecId::DEFLATE,
                    input: off..off + stored,
                },
            ),
            2 => (
                EntrySource::Chunked(ChunkedSpec {
                    input: window,
                    len: out_len,
                    chunk_out: 32 * 1024,
                    codec: CodecId::IS_CHUNK,
                }),
                EntryOrigin::Decoded {
                    codec: CodecId::IS_CHUNK,
                    input: off..off + stored,
                },
            ),
            _ => (EntrySource::Bytes(window), EntryOrigin::Window { offset: off }),
        })
    }

    fn views(&self) -> &[ViewDesc] {
        &self.views
    }

    fn open_view(&self, i: usize, _arg: Option<&str>, _ctx: &OpCtx<'_>) -> Result<ViewContent, Error> {
        if i != 0 {
            return Err(Error::NotFound);
        }
        Ok(ViewContent {
            source: Some(EntrySource::Bytes(self.src.clone())),
            origin: EntryOrigin::Window { offset: 0 },
            container: None,
        })
    }
}

/// A second format claiming the same magic with the same confidence: an ambiguity.
struct TstAlt;

impl Format for TstAlt {
    fn id(&self) -> FormatId {
        TST_ALT
    }

    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
        if p.head.starts_with(b"TST1") && p.name.is_some_and(|n| n.ends_with(".amb")) {
            out.push(Candidate::new(TST_ALT, 90, ProbeFit::Plausible));
        }
    }

    fn open(&self, _src: &Source, _c: &Candidate, _ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        Err(Error::unsupported(Some(TST_ALT), "never opens"))
    }
}

// ---- a set format: a.hdr lists "name offset len" lines over a.dat ------------------------------------------------

struct TstSet;

struct SetContainer {
    entries: Vec<Entry>,
    parts: Vec<(u64, u64)>,
    dat: ngfxe_fw_core::MemberId,
    dat_src: Source,
}

impl SetFormat for TstSet {
    fn id(&self) -> FormatId {
        TSTSET
    }

    fn view(&self) -> &'static str {
        "tstset"
    }

    fn probe_set(&self, dir: &DirView<'_>, out: &mut Vec<Candidate>) {
        let has = |n: &str| dir.entries.iter().any(|e| e.name.display().eq_ignore_ascii_case(n));
        if has("a.hdr") && has("a.dat") {
            out.push(Candidate::new(TSTSET, 80, ProbeFit::Exact));
        }
    }

    fn open_set(
        &self,
        members: &dyn MemberResolver,
        _c: &Candidate,
        ctx: &OpCtx<'_>,
    ) -> Result<Box<dyn Container>, Error> {
        let hdr = members.find("A.HDR", MemberScope::SameDir).ok_or(Error::NotFound)?;
        let dat = members.find("a.dat", MemberScope::SameDir).ok_or(Error::NotFound)?;
        assert_eq!(members.list("a.*", MemberScope::SameDir).len(), 2);
        assert_eq!(
            members.name(dat).map(|n| n.display().to_owned()).as_deref(),
            Some("a.dat")
        );
        let text = String::from_utf8(read_all(&members.open(hdr, ctx)?)).unwrap();
        let dat_src = members.open(dat, ctx)?;
        let mut entries = Vec::new();
        let mut parts = Vec::new();
        for line in text.lines() {
            let f: Vec<&str> = line.split(' ').collect();
            let (off, len) = (f[1].parse().unwrap(), f[2].parse().unwrap());
            entries.push(Entry::file(Name::utf8(f[0]), len));
            parts.push((off, len));
        }
        Ok(Box::new(SetContainer {
            entries,
            parts,
            dat,
            dat_src,
        }))
    }
}

impl Container for SetContainer {
    fn entries(&self) -> &[Entry] {
        &self.entries
    }

    fn open_entry(&self, i: usize, _ctx: &OpCtx<'_>) -> Result<(EntrySource, EntryOrigin), Error> {
        let (off, len) = self.parts[i];
        Ok((
            EntrySource::Bytes(Arc::new(Window::new(self.dat_src.clone(), off, len)?)),
            EntryOrigin::Assembled {
                parts: vec![(PartRef::Member(self.dat), off..off + len, 0)],
            },
        ))
    }
}

// ---- fixtures -------------------------------------------------------------------------------------------------------

#[derive(Default)]
struct Diags(Mutex<Vec<Diagnostic>>);

impl DiagSink for Diags {
    fn emit(&self, d: Diagnostic) {
        self.0.lock().unwrap().push(d);
    }
}

impl Diags {
    fn codes(&self) -> Vec<String> {
        self.0.lock().unwrap().iter().map(|d| d.code.to_string()).collect()
    }
}

struct Env {
    cancel: Cancel,
    limits: Limits,
    diags: Diags,
    privacy: PrivacyPolicy,
}

impl Env {
    fn new() -> Env {
        Env {
            cancel: Cancel::new(),
            limits: Limits::desktop(),
            diags: Diags::default(),
            privacy: PrivacyPolicy::default(),
        }
    }

    fn ctx(&self) -> OpCtx<'_> {
        OpCtx {
            progress: &NoProgress,
            cancel: &self.cancel,
            limits: &self.limits,
            diags: &self.diags,
            privacy: &self.privacy,
            keys: &NoKeys,
        }
    }
}

fn registry() -> Arc<Registry> {
    Arc::new(
        Registry::builder()
            .with(vec![Box::new(Tst), Box::new(TstAlt)])
            .with_sets(vec![Box::new(TstSet)])
            .build()
            .unwrap(),
    )
}

fn session() -> Session {
    Session::new(Config::default(), HostServices::default(), registry()).unwrap()
}

fn text(seed: u64, n: usize) -> Vec<u8> {
    Rng::seeded(seed).text(n)
}

fn package() -> Vec<u8> {
    let inner = archive(&[member("deep.txt", Method::Stored, b"deep")]);
    archive(&[
        member("hello.txt", Method::Stored, b"hello"),
        member("big.bin", Method::Deflate, &text(1, 300_000)),
        member("chunks.bin", Method::Chunked, &text(2, 100_000)),
        member("dir", Method::Dir, b""),
        member("dir\\a.txt", Method::Stored, b"in dir"),
        member("dir/sub/b.txt", Method::Stored, b"deeper"),
        member("dup.txt", Method::Stored, b"one"),
        member("dup.txt", Method::Stored, b"two"),
        member("inner.tst", Method::Stored, &inner),
        member("secret.pm", Method::Private, b"imei-ish"),
        member("bad.bin", Method::Damaged, b"crc fails"),
        member("set/a.hdr", Method::Stored, b"x.bin 0 3\ny.bin 3 4"),
        member("set/a.dat", Method::Stored, b"abcdefg"),
        member("code.x", Method::Stored, &[b'h' ^ 0x5A, b'i' ^ 0x5A]),
    ])
}

fn read(s: &Session, n: NodeId) -> Vec<u8> {
    read_all(s.node(n).unwrap().source.as_ref().unwrap())
}

fn names(s: &Session, ids: &[NodeId]) -> Vec<String> {
    ids.iter().map(|&i| s.path_of(i).unwrap().to_string()).collect()
}

// ---- tests ---------------------------------------------------------------------------------------------------------

#[test]
fn listing_paths_and_resolution() {
    let s = session();
    let env = Env::new();
    let ctx = env.ctx();
    let root = s
        .open_source(Memory::source(package()), "C:/pkgs/p!1.tst", &ctx)
        .unwrap();
    assert_eq!(s.path_of(root).unwrap().as_str(), "C:/pkgs/p!!1.tst");
    assert_eq!(s.interpretation(root, &ctx).unwrap().map(|c| c.format), Some(TST));
    assert_eq!(s.outcome_if_known(root).unwrap(), Some(Outcome::Supported));
    let kids = s.children(root, &ctx).unwrap();
    let p = "C:/pkgs/p!!1.tst!/";
    let want: Vec<String> = [
        "@raw",
        "hello.txt",
        "big.bin",
        "chunks.bin",
        "dir",
        "dup.txt",
        "dup.txt;2",
        "inner.tst",
        "secret.pm",
        "bad.bin",
        "set",
        "code.x",
    ]
    .iter()
    .map(|x| format!("{p}{x}"))
    .collect();
    assert_eq!(names(&s, &kids), want);
    // listing twice gives the same ids; paging agrees
    assert_eq!(s.children(root, &ctx).unwrap(), kids);
    let page = s.children_page(root, 2, 3, &ctx).unwrap();
    assert_eq!((page.total, &page.ids[..]), (12, &kids[2..5]));
    assert_eq!(s.child_count(root, &ctx).unwrap(), 12);
    // every child resolves back to itself, and so do nested paths
    for &k in kids.iter() {
        assert_eq!(s.resolve(s.path_of(k).unwrap().as_str(), &ctx).unwrap(), k);
    }
    let a = s.resolve("C:/pkgs/p!!1.tst!/dir/a.txt", &ctx).unwrap();
    assert_eq!(read(&s, a), b"in dir");
    let b = s.resolve("C:/pkgs/p!!1.tst!/dir/sub/b.txt", &ctx).unwrap();
    assert_eq!(s.path_of(b).unwrap().as_str(), "C:/pkgs/p!!1.tst!/dir/sub/b.txt");
    assert_eq!(read(&s, b), b"deeper");
    let two = s.resolve("C:/pkgs/p!!1.tst!/dup.txt;2", &ctx).unwrap();
    assert_eq!(read(&s, two), b"two");
    // case-insensitive when unique; a forced candidate names its format
    assert_eq!(s.resolve("C:/pkgs/p!!1.tst!/HELLO.TXT", &ctx).unwrap(), kids[1]);
    let deep = s.resolve("C:/pkgs/p!!1.tst!/inner.tst!/deep.txt", &ctx).unwrap();
    assert_eq!(read(&s, deep), b"deep");
    assert_eq!(s.node(deep).unwrap().depth, 2);
    let forced = s.resolve("C:/pkgs/p!!1.tst![archive.tst]/hello.txt", &ctx).unwrap();
    assert_eq!(
        s.path_of(forced).unwrap().as_str(),
        "C:/pkgs/p!!1.tst![archive.tst]/hello.txt"
    );
    assert_ne!(forced, kids[1], "a forced interpretation is its own namespace");
    assert!(env.diags.codes().contains(&"REG0004".to_owned()));
    for bad in [
        "C:/pkgs/p!!1.tst!/nope",
        "C:/pkgs/other.tst",
        "C:/pkgs/p!!1.tst![archive.zzz]/x",
    ] {
        assert!(matches!(s.resolve(bad, &ctx), Err(Error::NotFound)), "{bad}");
    }
    assert!(matches!(
        s.resolve("C:/pkgs/p!!1.tst!/a//b", &ctx),
        Err(Error::InvalidArg { .. })
    ));
}

#[test]
fn progressive_and_chunked_entries_decode_and_say_where_their_bytes_come_from() {
    let s = session();
    let env = Env::new();
    let ctx = env.ctx();
    let root = s.open_source(Memory::source(package()), "p.tst", &ctx).unwrap();
    let big = s.resolve("p.tst!/big.bin", &ctx).unwrap();
    assert_eq!(read(&s, big), text(1, 300_000));
    let chunks = s.resolve("p.tst!/chunks.bin", &ctx).unwrap();
    let src = s.node(chunks).unwrap().source.clone().unwrap();
    let mut mid = vec![0u8; 50_000];
    src.read_exact_at(20_000, &mut mid).unwrap();
    assert_eq!(mid, text(2, 100_000)[20_000..70_000]);
    // provenance: a decoded entry names its codec and its parent, a stored one its offset in the parent
    assert!(matches!(
        &s.node(big).unwrap().origin,
        Origin::Decoded { parent, codec: CodecId::DEFLATE, .. } if *parent == root
    ));
    let hello = s.resolve("p.tst!/hello.txt", &ctx).unwrap();
    let Origin::Window { parent, offset } = s.node(hello).unwrap().origin else {
        panic!("a stored entry is a window of its container");
    };
    assert_eq!(parent, root);
    assert_eq!(&package()[offset as usize + 1..offset as usize + 3], b"el");
}

#[test]
fn set_views_facet_kinds_and_loops() {
    let s = session();
    let env = Env::new();
    let ctx = env.ctx();
    let root = s.open_source(Memory::source(package()), "p.tst", &ctx).unwrap();
    // the set view hangs off the directory that holds its members
    let set_dir = s.resolve("p.tst!/set", &ctx).unwrap();
    let kids = s.children(set_dir, &ctx).unwrap();
    assert_eq!(
        names(&s, &kids),
        ["p.tst!/set/@tstset", "p.tst!/set/a.hdr", "p.tst!/set/a.dat"]
    );
    assert_eq!(s.interpretation(kids[0], &ctx).unwrap().map(|c| c.format), Some(TSTSET));
    let y = s.resolve("p.tst!/set/@tstset/y.bin", &ctx).unwrap();
    assert_eq!(read(&s, y), b"defg");
    // provenance: the member is assembled from a range of the set's data file
    let Origin::Assembled { parts } = s.node(y).unwrap().origin.clone() else {
        panic!("a set member is assembled from its parts");
    };
    let [(part, range, at)] = parts.as_slice() else {
        panic!("one part");
    };
    assert_eq!(s.path_of(*part).unwrap().as_str(), "p.tst!/set/a.dat");
    assert_eq!((range.clone(), *at), (3..7, 0));
    // nothing hangs off a file without a descent
    assert!(matches!(s.resolve("p.tst!/code.x/@plain", &ctx), Err(Error::NotFound)));
    // what a node offers: its bytes, and a tree when it lists children
    let offers = |n| s.info(n, &ctx).unwrap().facets;
    assert!(offers(root).contains(FacetKind::Bytes) && offers(root).contains(FacetKind::Tree));
    assert!(offers(y).contains(FacetKind::Bytes) && !offers(y).contains(FacetKind::Tree));
    assert!(!offers(set_dir).contains(FacetKind::Bytes) && offers(set_dir).contains(FacetKind::Tree));
    // `@raw` carries the container's own bytes: descending into it is an ancestor loop
    let raw = s.resolve("p.tst!/@raw", &ctx).unwrap();
    assert_eq!(
        s.outcome(raw, &ctx).unwrap(),
        Outcome::Rejected {
            guard: Guard::AncestorLoop
        }
    );
    assert!(env.diags.codes().contains(&"REG0003".to_owned()));
}

#[test]
fn outcomes_and_limits() {
    let s = session();
    let env = Env::new();
    let ctx = env.ctx();
    let unknown = s
        .open_source(Memory::source(b"ZZZZ not a format".to_vec()), "u.bin", &ctx)
        .unwrap();
    assert!(matches!(s.outcome(unknown, &ctx).unwrap(), Outcome::Unknown { magic } if &magic[..4] == b"ZZZZ"));
    assert!(s.children(unknown, &ctx).unwrap().is_empty());
    // two candidates within 10 points: REG0001, the first registered wins
    let amb = s.open_source(Memory::source(package()), "x.amb", &ctx).unwrap();
    assert_eq!(s.interpretation(amb, &ctx).unwrap().map(|c| c.format), Some(TST));
    assert!(env.diags.codes().contains(&"REG0001".to_owned()));
    // the depth limit refuses the descent, siblings unaffected
    let mut shallow = Env::new();
    shallow.limits.max_depth = 1;
    let sctx = shallow.ctx();
    let root = s.open_source(Memory::source(package()), "d.tst", &sctx).unwrap();
    let inner = s.resolve("d.tst!/inner.tst", &sctx).unwrap();
    assert_eq!(
        s.outcome(inner, &sctx).unwrap(),
        Outcome::Rejected {
            guard: Guard::DepthLimit
        }
    );
    assert!(s.outcome(root, &sctx).unwrap().is_supported());
    // entries per container: refused, not truncated
    let mut few = Env::new();
    few.limits.max_entries = 3;
    let r = s.open_source(Memory::source(package()), "e.tst", &few.ctx()).unwrap();
    assert!(matches!(s.children(r, &few.ctx()), Err(Error::Limit { .. })));
    // integrity: a failing check marks the entry
    let bad = s.resolve("d.tst!/bad.bin", &sctx).unwrap();
    assert_ne!(s.integrity(bad, &sctx).unwrap().state, IntegrityState::Intact);
    assert_eq!(s.integrity(root, &sctx).unwrap().state, IntegrityState::Unverified);
}

#[test]
fn a_root_closes_with_its_nodes() {
    let s = session();
    let env = Env::new();
    let ctx = env.ctx();
    let root = s
        .open_source(Memory::source(package()), "D:/dps/one.tst", &ctx)
        .unwrap();
    assert_eq!(s.roots(), [("D:/dps/one.tst".to_owned(), root)]);
    assert!(matches!(&s.node(root).unwrap().origin, Origin::Root { .. }));
    let hello = s.resolve("D:/dps/one.tst!/hello.txt", &ctx).unwrap();
    assert_eq!(read(&s, hello), b"hello");
    // a root of that name is open
    assert!(matches!(
        s.open_source(Memory::source(package()), "D:/dps/one.tst", &ctx),
        Err(Error::InvalidArg { .. })
    ));
    s.close(root).unwrap();
    assert!(matches!(s.node(hello), Err(Error::InvalidArg { .. })));
    assert!(matches!(s.close(root), Err(Error::InvalidArg { .. })));
    assert!(s.roots().is_empty());
    // the name is free again, and ids are never reused
    let again = s
        .open_source(Memory::source(package()), "D:/dps/one.tst", &ctx)
        .unwrap();
    assert!(again.0 > hello.0);
}

#[derive(Default)]
struct MemSink {
    files: Vec<(String, Vec<u8>)>,
    dirs: Vec<String>,
    finished: Option<BundleManifest>,
}

struct MemWriter<'a> {
    sink: &'a mut MemSink,
    path: String,
    buf: Vec<u8>,
}

impl SinkWriter for MemWriter<'_> {
    fn write(&mut self, data: &[u8]) -> Result<(), Error> {
        self.buf.extend_from_slice(data);
        Ok(())
    }

    fn commit(self: Box<Self>) -> Result<(), Error> {
        let me = *self;
        me.sink.files.push((me.path, me.buf));
        Ok(())
    }
}

impl ExtractSink for MemSink {
    fn create_dir(&mut self, p: &SafePath) -> Result<(), Error> {
        self.dirs.push(p.to_string());
        Ok(())
    }

    fn create_file(&mut self, p: &SafePath, _size_hint: u64) -> Result<Box<dyn SinkWriter + '_>, Error> {
        let path = p.to_string();
        Ok(Box::new(MemWriter {
            sink: self,
            path,
            buf: Vec::new(),
        }))
    }

    fn finish(&mut self, manifest: &BundleManifest) -> Result<(), Error> {
        self.finished = Some(manifest.clone());
        Ok(())
    }
}

#[test]
fn extraction_lays_out_and_gates() {
    let s = session();
    let env = Env::new();
    let ctx = env.ctx();
    let root = s.open_source(Memory::source(package()), "p.tst", &ctx).unwrap();
    let mut sink = MemSink::default();
    let m = s.extract(root, &ExtractOpts::default(), &mut sink, &ctx).unwrap();
    let written: Vec<&str> = sink.files.iter().map(|(p, _)| p.as_str()).collect();
    assert!(written.contains(&"hello.txt") && written.contains(&"dir/sub/b.txt"));
    assert!(written.contains(&"dup.txt") && written.contains(&"dup.txt.dup1"));
    assert!(!written.contains(&"secret.pm"), "Unit data needs a reveal");
    assert!(!written.contains(&"bad.bin"), "damaged files are skipped");
    assert!(sink.dirs.contains(&"dir/sub".to_owned()));
    let big = sink.files.iter().find(|(p, _)| p == "big.bin").unwrap();
    assert_eq!(big.1, text(1, 300_000));
    assert_eq!(m.skipped.len(), 2);
    assert_eq!(sink.finished.as_ref(), Some(&m));
    // flat: every file's display name in one directory
    let mut flat = MemSink::default();
    let opts = ExtractOpts {
        layout: ExtractLayout::Flat,
    };
    s.extract(root, &opts, &mut flat, &ctx).unwrap();
    assert!(flat.files.iter().any(|(p, _)| p == "b.txt"));
}

/// Two entries that land on one path with the same content: it is written once and the later one recorded as the same
/// as that path, whether the names matched or the layout made them match. The same content at two different paths is
/// written twice.
#[test]
fn the_same_content_at_one_path_is_written_once() {
    let s = session();
    let env = Env::new();
    let ctx = env.ctx();
    let root = s
        .open_source(
            Memory::source(archive(&[
                member("same.txt", Method::Stored, b"same"),
                member("same.txt", Method::Stored, b"same"),
                member("other/same.txt", Method::Stored, b"same"),
            ])),
            "c.tst",
            &ctx,
        )
        .unwrap();
    let mut tree = MemSink::default();
    let m = s.extract(root, &ExtractOpts::default(), &mut tree, &ctx).unwrap();
    let written: Vec<&str> = tree.files.iter().map(|(p, _)| p.as_str()).collect();
    assert_eq!(written, ["same.txt", "other/same.txt"]);
    let same_as: Vec<(&str, Option<&str>)> = m
        .files
        .iter()
        .map(|f| (f.path.as_str(), f.same_as.as_deref()))
        .collect();
    assert_eq!(
        same_as,
        [
            ("same.txt", None),
            ("same.txt", Some("same.txt")),
            ("other/same.txt", None)
        ]
    );
    // flat: the third entry's name now collides, with the same content
    let mut flat = MemSink::default();
    let opts = ExtractOpts {
        layout: ExtractLayout::Flat,
    };
    let m = s.extract(root, &opts, &mut flat, &ctx).unwrap();
    assert_eq!(flat.files.len(), 1);
    assert_eq!(m.files.iter().filter(|f| f.same_as.is_some()).count(), 2);
}

#[test]
fn cancellation_stops_a_drive_and_a_later_drive_resumes() {
    let s = session();
    let env = Env::new();
    let ctx = env.ctx();
    s.open_source(Memory::source(package()), "p.tst", &ctx).unwrap();
    let big = s.resolve("p.tst!/big.bin", &ctx).unwrap();
    let src = s.node(big).unwrap().source.clone().unwrap();
    assert_eq!(src.drive(src.len(), &Cancelled), Err(IoError::Cancelled));
    assert_eq!(read_all(&src), text(1, 300_000));
}

/// The drive of an operation that was cancelled: it charges nothing and reports nothing.
struct Cancelled;

impl DriveCtx for Cancelled {
    fn cancelled(&self) -> bool {
        true
    }

    fn progress(&self, _stage: &'static str, _done: u64, _total: u64) {}

    fn charge(&self, _what: &'static str, _bytes: u64) -> Result<(), IoError> {
        Ok(())
    }

    fn release(&self, _what: &'static str, _bytes: u64) {}
}

#[test]
fn the_materialisation_limit_refuses() {
    let limits = Limits {
        node_bytes: 100_000,
        ..Limits::desktop()
    };
    let cfg = Config {
        limits,
        ..Config::default()
    };
    let s = Session::new(cfg, HostServices::default(), registry()).unwrap();
    let env = Env::new();
    let ctx = env.ctx();
    s.open_source(Memory::source(package()), "p.tst", &ctx).unwrap();
    let big = s.resolve("p.tst!/big.bin", &ctx).unwrap();
    let src = s.node(big).unwrap().source.clone().unwrap();
    let mut b = [0u8; 4];
    assert!(matches!(
        src.read_exact_at(0, &mut b),
        Err(IoError::LimitExceeded { what: "node_bytes", .. })
    ));
    // a spill threshold below the stream's length puts it in the spill store
    let cfg = Config {
        spill_threshold: 1000,
        ..Config::default()
    };
    let s = Session::new(cfg, HostServices::default(), registry()).unwrap();
    s.open_source(Memory::source(package()), "p.tst", &ctx).unwrap();
    let big = s.resolve("p.tst!/big.bin", &ctx).unwrap();
    assert_eq!(read(&s, big), text(1, 300_000));
}

mod names_round_trip {
    use proptest::prelude::*;

    use super::{Env, Member, Memory, Method, archive, member, session};

    proptest! {
        #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

        /// Any name a container gives an entry resolves back to its node through its canonical path.
        #[test]
        fn resolve_of_path_is_identity(names in proptest::collection::btree_set("[^/\\\\\\x00]{1,12}", 1..6)) {
            let s = session();
            let env = Env::new();
            let ctx = env.ctx();
            let members: Vec<Member> = names.iter().map(|n| member(n, Method::Stored, n.as_bytes())).collect();
            let root = s.open_source(Memory::source(archive(&members)), "R:/t.tst", &ctx).unwrap();
            // the container's views, then an entry a name
            prop_assert!(s.children(root, &ctx).unwrap().len() >= names.len());
            for &k in s.children(root, &ctx).unwrap().iter() {
                let p = s.path_of(k).unwrap();
                prop_assert_eq!(s.resolve(p.as_str(), &ctx).unwrap(), k, "{}", p);
            }
        }
    }
}

/// The kit's probe window (what its probes see at each end of a node) is the session's.
#[test]
fn the_kit_s_probe_window_is_the_session_s() {
    assert_eq!(ngfxe_testkit::fw::WINDOW, ngfxe_fw_vfs::PROBE_WINDOW);
}
