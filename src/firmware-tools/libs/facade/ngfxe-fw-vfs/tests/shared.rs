// SPDX-License-Identifier: MPL-2.0

//! Shared streams (member windows over one stream): the members of a solid stream are windows of one decode, which the
//! session materialises once per opened container, whichever member is read first and however many are read. That a
//! window of a shared stream never escapes its container is the materialiser's unit test.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ngfxe_bytes::{DriveCtx, IoError, Memory, Source, Window};
use ngfxe_fw_codec::CodecLimits;
use ngfxe_fw_codec::deflate::Inflater;
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_core::entry::{Entry, EntryOrigin, EntrySource, Name, Produced, Producer, ProducerFactory, StreamSpec};
use ngfxe_fw_core::format::{Candidate, Container, Format, FormatRole, Probe, ProbeFit, ViewContent, ViewDesc};
use ngfxe_fw_core::{CodecId, Error, FacetSet, FormatId, OpCtx};
use ngfxe_fw_vfs::{Config, HostServices, Registry, Session};
use ngfxe_testkit::Rng;

const SOLID: FormatId = FormatId::new("archive.tstsolid");

/// `SOL1`, u32 count, `{u16 name_len, name, u32 len}` per member, then one raw DEFLATE stream of every member
/// concatenated in directory order.
fn solid(members: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut out = b"SOL1".to_vec();
    out.extend_from_slice(&(members.len() as u32).to_le_bytes());
    let mut all = Vec::new();
    for (name, data) in members {
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        all.extend_from_slice(data);
    }
    out.extend(miniz_oxide::deflate::compress_to_vec(&all, 6));
    out
}

struct Solid {
    builds: Arc<AtomicUsize>,
}

struct SolidContainer {
    src: Source,
    stream_at: u64,
    total: u64,
    entries: Vec<Entry>,
    spans: Vec<(u64, u64)>,
    builds: Arc<AtomicUsize>,
    views: Vec<ViewDesc>,
}

impl Format for Solid {
    fn id(&self) -> FormatId {
        SOLID
    }

    fn role(&self) -> FormatRole {
        FormatRole::Transport
    }

    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
        if p.head.starts_with(b"SOL1") {
            out.push(Candidate::new(SOLID, 90, ProbeFit::Exact));
        }
    }

    fn open(&self, src: &Source, _c: &Candidate, _ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        let mut b = vec![0u8; src.len() as usize];
        src.read_exact_at(0, &mut b)?;
        let n = u32::from_le_bytes(b[4..8].try_into().unwrap()) as usize;
        let (mut at, mut off) = (8usize, 0u64);
        let (mut entries, mut spans) = (Vec::new(), Vec::new());
        for _ in 0..n {
            let nl = u16::from_le_bytes(b[at..at + 2].try_into().unwrap()) as usize;
            let name = std::str::from_utf8(&b[at + 2..at + 2 + nl]).unwrap();
            let len = u64::from(u32::from_le_bytes(b[at + 2 + nl..at + 6 + nl].try_into().unwrap()));
            entries.push(Entry::file(Name::utf8(name), len));
            spans.push((off, len));
            off += len;
            at += 6 + nl;
        }
        Ok(Box::new(SolidContainer {
            src: src.clone(),
            stream_at: at as u64,
            total: off,
            entries,
            spans,
            builds: Arc::clone(&self.builds),
            views: vec![ViewDesc {
                name: "stream",
                arg: None,
                facets: FacetSet::EMPTY,
            }],
        }))
    }
}

struct Factory {
    input: Source,
    len: u64,
    builds: Arc<AtomicUsize>,
}

struct Inflate {
    input: Source,
    pos: u64,
    len: u64,
    inf: Inflater,
}

impl ProducerFactory for Factory {
    fn build(&mut self, _cx: &dyn DriveCtx) -> Result<Box<dyn Producer>, IoError> {
        self.builds.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(Inflate {
            input: self.input.clone(),
            pos: 0,
            len: self.len,
            inf: Inflater::new(&CodecLimits::default()).map_err(IoError::from)?,
        }))
    }
}

impl Producer for Inflate {
    fn stage(&self) -> &'static str {
        "tstsolid.inflate"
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
        let n = (self.input.len() - self.pos).min(4096) as usize;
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

impl Container for SolidContainer {
    fn entries(&self) -> &[Entry] {
        &self.entries
    }

    fn open_entry(&self, i: usize, _ctx: &OpCtx<'_>) -> Result<(EntrySource, EntryOrigin), Error> {
        let &(offset, len) = self.spans.get(i).ok_or(Error::NotFound)?;
        Ok((
            EntrySource::Shared { stream: 0, offset, len },
            EntryOrigin::Decoded {
                codec: CodecId::DEFLATE,
                input: self.stream_at..self.src.len(),
            },
        ))
    }

    fn shared_stream(&self, stream: u32, _ctx: &OpCtx<'_>) -> Result<EntrySource, Error> {
        if stream != 0 {
            return Err(Error::NotFound);
        }
        let input: Source = Arc::new(Window::new(
            self.src.clone(),
            self.stream_at,
            self.src.len() - self.stream_at,
        )?);
        Ok(EntrySource::Stream(StreamSpec {
            len: self.total,
            codec: CodecId::DEFLATE,
            factory: Box::new(Factory {
                input,
                len: self.total,
                builds: Arc::clone(&self.builds),
            }),
        }))
    }

    fn views(&self) -> &[ViewDesc] {
        &self.views
    }

    fn open_view(&self, i: usize, _arg: Option<&str>, _ctx: &OpCtx<'_>) -> Result<ViewContent, Error> {
        if i != 0 {
            return Err(Error::NotFound);
        }
        Ok(ViewContent {
            source: Some(EntrySource::Shared {
                stream: 0,
                offset: 0,
                len: self.total,
            }),
            origin: EntryOrigin::Decoded {
                codec: CodecId::DEFLATE,
                input: self.stream_at..self.src.len(),
            },
            container: None,
        })
    }
}

fn session(builds: &Arc<AtomicUsize>) -> Session {
    let registry = Registry::builder()
        .with(vec![Box::new(Solid {
            builds: Arc::clone(builds),
        })])
        .build()
        .unwrap();
    Session::new(Config::default(), HostServices::default(), Arc::new(registry)).unwrap()
}

fn read(s: &Session, path: &str, ctx: &OpCtx<'_>) -> Vec<u8> {
    let n = s.resolve(path, ctx).unwrap();
    let src = s.node(n).unwrap().source.clone().unwrap();
    let mut v = vec![0u8; src.len() as usize];
    src.read_exact_at(0, &mut v).unwrap();
    v
}

#[test]
fn members_of_a_solid_stream_share_one_decode() {
    let mut r = Rng::seeded(71);
    let (a, b, c) = (r.text(70_000), r.bytes(3_000), r.text(150_000));
    let bytes = solid(&[("a.txt", a.clone()), ("dir/b.bin", b.clone()), ("c.txt", c.clone())]);
    let builds = Arc::new(AtomicUsize::new(0));
    let s = session(&builds);
    let d = DefaultCtx::default();
    let ctx = d.ctx();
    s.open_source(Memory::source(bytes), "x.sol", &ctx).unwrap();
    // the last member first, then the others, then the whole stream through a view
    assert_eq!(read(&s, "x.sol!/c.txt", &ctx), c);
    assert_eq!(read(&s, "x.sol!/a.txt", &ctx), a);
    assert_eq!(read(&s, "x.sol!/dir/b.bin", &ctx), b);
    let whole = read(&s, "x.sol!/@stream", &ctx);
    assert_eq!(whole.len(), a.len() + b.len() + c.len());
    assert_eq!(&whole[a.len()..a.len() + b.len()], &b[..]);
    assert_eq!(
        builds.load(Ordering::SeqCst),
        1,
        "one decode for every window of the stream"
    );
}
