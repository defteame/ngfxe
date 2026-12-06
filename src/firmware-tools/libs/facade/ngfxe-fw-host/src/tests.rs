// SPDX-License-Identifier: MPL-2.0

#![allow(clippy::arithmetic_side_effects)]

use std::path::PathBuf;
use std::sync::Arc;

use ngfxe_bytes::{ReadAt, Window};
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_core::entry::{Entry, EntryOrigin, EntrySource, Name};
use ngfxe_fw_core::format::{Candidate, Container, Format, FormatRole, Probe, ProbeFit};
use ngfxe_fw_core::{Error, FormatId, Guard, OpCtx, Source};
use ngfxe_fw_vfs::{Config, ExtractOpts, Registry, SafePath, Session, SpillStore};

use super::{FileSource, FsSink, FsSinkOptions, TempFileSpill};

/// A scratch directory outside the checkout, removed by the guard.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Scratch {
        let d = std::env::temp_dir().join(format!("ngfxe-fw-host-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Scratch(d)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn files_read_positionally() {
    let s = Scratch::new("files");
    let p = s.0.join("f.bin");
    std::fs::write(&p, b"0123456789").unwrap();
    let f = FileSource::open(&p).unwrap();
    assert_eq!(f.len(), 10);
    let mut b = [0u8; 4];
    assert_eq!(f.read_at(3, &mut b).unwrap(), 4);
    assert_eq!(&b, b"3456");
    assert_eq!(f.read_at(8, &mut b).unwrap(), 2);
    assert_eq!(f.read_at(10, &mut b).unwrap(), 0);
    assert!(FileSource::open(&s.0.join("missing")).is_err());
}

#[test]
fn temp_file_spill_writes_reads_and_cleans_up() {
    let s = Scratch::new("spill");
    let store = TempFileSpill::new(s.0.join("spill"));
    let e = store.alloc(600).unwrap();
    e.write_at(100, b"abc").unwrap();
    assert!(e.write_at(599, b"xy").is_err());
    let mut b = [0u8; 3];
    e.read_exact_at(100, &mut b).unwrap();
    assert_eq!(&b, b"abc");
    e.seal();
    assert!(e.write_at(0, b"z").is_err());
    assert_eq!(std::fs::read_dir(s.0.join("spill")).unwrap().count(), 1);
    drop(e);
    assert_eq!(std::fs::read_dir(s.0.join("spill")).unwrap().count(), 0);
}

#[test]
fn the_sink_refuses_git_trees_and_never_overwrites() {
    let s = Scratch::new("sink");
    let repo = s.0.join("repo");
    std::fs::create_dir_all(repo.join(".git")).unwrap();
    assert!(matches!(
        FsSink::new(&repo.join("out"), FsSinkOptions::default()),
        Err(Error::Rejected {
            guard: Guard::OutputInGitTree,
            ..
        })
    ));
    assert!(FsSink::new(&repo.join("out"), FsSinkOptions { allow_git_tree: true }).is_ok());
    let mut sink = FsSink::new(&s.0.join("out"), FsSinkOptions::default()).unwrap();
    let p = SafePath::new(["a", "b.txt"]).unwrap();
    {
        use ngfxe_fw_vfs::ExtractSink;
        let mut w = sink.create_file(&p, 3).unwrap();
        w.write(b"abc").unwrap();
        w.commit().unwrap();
        assert!(matches!(
            sink.create_file(&p, 3),
            Err(Error::Rejected {
                guard: Guard::OutputExists,
                ..
            })
        ));
        // a writer dropped before its commit leaves nothing
        let q = SafePath::new(["partial.bin"]).unwrap();
        let mut w = sink.create_file(&q, 3).unwrap();
        w.write(b"x").unwrap();
        drop(w);
        assert!(!s.0.join("out").join("partial.bin").exists());
    }
    assert_eq!(std::fs::read(s.0.join("out").join("a").join("b.txt")).unwrap(), b"abc");
}

/// A stub archive, so that a host file has entries to extract: `PAK1`, then per member `u8 name length, name, u8
/// length, bytes`, each member a window of the file.
struct Pak;

const PAK: FormatId = FormatId::new("archive.pak");

struct PakContainer {
    src: Source,
    entries: Vec<Entry>,
    spans: Vec<(u64, u64)>,
}

fn pak(members: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = b"PAK1".to_vec();
    for (name, data) in members {
        out.push(name.len() as u8);
        out.extend_from_slice(name.as_bytes());
        out.push(data.len() as u8);
        out.extend_from_slice(data);
    }
    out
}

impl Format for Pak {
    fn id(&self) -> FormatId {
        PAK
    }

    fn role(&self) -> FormatRole {
        FormatRole::Transport
    }

    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
        if p.head.starts_with(b"PAK1") {
            out.push(Candidate::new(PAK, 90, ProbeFit::Exact).because("PAK1", Some(0..4)));
        }
    }

    fn open(&self, src: &Source, _c: &Candidate, _ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        let mut b = vec![0u8; src.len() as usize];
        src.read_exact_at(0, &mut b)?;
        let (mut entries, mut spans, mut at) = (Vec::new(), Vec::new(), 4usize);
        while at < b.len() {
            let n = b[at] as usize;
            let name = std::str::from_utf8(&b[at + 1..at + 1 + n]).unwrap();
            let len = b[at + 1 + n] as usize;
            entries.push(Entry::file(Name::utf8(name), len as u64));
            spans.push(((at + 2 + n) as u64, len as u64));
            at += 2 + n + len;
        }
        Ok(Box::new(PakContainer {
            src: src.clone(),
            entries,
            spans,
        }))
    }
}

impl Container for PakContainer {
    fn entries(&self) -> &[Entry] {
        &self.entries
    }

    fn open_entry(&self, i: usize, _ctx: &OpCtx<'_>) -> Result<(EntrySource, EntryOrigin), Error> {
        let (off, len) = *self.spans.get(i).ok_or(Error::NotFound)?;
        let w = Window::new(self.src.clone(), off, len)?;
        Ok((EntrySource::Bytes(Arc::new(w)), EntryOrigin::Window { offset: off }))
    }
}

#[test]
fn host_files_open_as_roots_and_extract_through_the_sink() {
    let s = Scratch::new("roots");
    let file = s.0.join("src.pak");
    std::fs::write(
        &file,
        pak(&[("b.txt", b"bee"), ("a.txt", b"ay"), ("sub/c.txt", b"sea")]),
    )
    .unwrap();

    let session = Session::new(
        Config::default(),
        super::services(s.0.join("spill")),
        Arc::new(Registry::builder().with(vec![Box::new(Pak)]).build().unwrap()),
    )
    .unwrap();
    let d = DefaultCtx::default();
    let ctx = d.ctx();
    // a host file as a root: its bytes read from the file, its entries windows of it
    let root = super::open_path(&session, &file, &ctx).unwrap();
    assert_eq!(
        session.node(root).unwrap().source.as_ref().unwrap().len(),
        std::fs::metadata(&file).unwrap().len()
    );
    assert_eq!(session.children(root, &ctx).unwrap().len(), 3, "b.txt, a.txt, sub");
    let name = session.path_of(root).unwrap().as_str().to_owned();
    let c = session.resolve(&format!("{name}!/sub/c.txt"), &ctx).unwrap();
    let mut b = [0u8; 3];
    session
        .node(c)
        .unwrap()
        .source
        .as_ref()
        .unwrap()
        .read_exact_at(0, &mut b)
        .unwrap();
    assert_eq!(&b, b"sea");
    // extraction through the filesystem sink
    let mut sink = FsSink::new(&s.0.join("out"), FsSinkOptions::default()).unwrap();
    let m = session.extract(root, &ExtractOpts::default(), &mut sink, &ctx).unwrap();
    assert_eq!(m.files.len(), 3);
    assert_eq!(
        std::fs::read(s.0.join("out").join("sub").join("c.txt")).unwrap(),
        b"sea"
    );
    assert_eq!(sink.manifest(), Some(&m));
    // a second extraction into the same place never overwrites
    let mut again = FsSink::new(&s.0.join("out"), FsSinkOptions::default()).unwrap();
    assert!(
        session
            .extract(root, &ExtractOpts::default(), &mut again, &ctx)
            .is_err()
    );
}
