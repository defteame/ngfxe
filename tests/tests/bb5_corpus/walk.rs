// SPDX-License-Identifier: MPL-2.0

//! One installer of the BB5 corpus walked as `ngfxe-fw extract` walks it: the outer zip a host file
//! ([`ngfxe_fw_host::FileSource`]), a facade session with the default registry and a spill directory outside every git
//! tree, every node reached through its children (zip → PE → `@overlay` → launcher chain → `Disk1` → `@is` → `.dpc` /
//! 7z / `.dcp` zips → package files).
//!
//! A session does not check declared digests at open, so the containers' crates check them here: the outer zip's
//! CRC-32 (`ngfxe_fmt_archive::zip::read_directory`), every InstallShield file's MD5 (`IsCabinet`), every `.dcp` and 7z
//! member's CRC-32 (`ngfxe_fmt_archive::sevenz`). Each file is read once, hashed and handed to the caller's analysis.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use ngfxe_fmt_installer::isc::IsCabinet;
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_core::{CheckKind, Limits, MemberId, NodeId, OpCtx, Outcome, Source, Verdict};
use ngfxe_fw_facade::{Config, Session};

/// The transport formats the walk descends: their children are package files, never payload structure.
const TRANSPORT: &[&str] = &[
    "installer.pe",
    "installer.is-plain",
    "installer.is-plainw",
    "installer.pftw4",
    "installer.mscf",
    "installer.isc",
    "archive.zip",
    "archive.7z",
    "dp.dpc",
];

/// A file of the package: a node with bytes the walk did not descend.
#[derive(Clone, Debug)]
pub(crate) struct Leaf {
    /// The path below the installer, `/`-separated display names (views keep their `@`).
    pub(crate) path: String,
    pub(crate) node: NodeId,
    pub(crate) size: u64,
    pub(crate) sha256: [u8; 32],
    /// CRC-32 (zlib).
    pub(crate) crc32: u32,
    /// The session's interpretation, when one was chosen.
    pub(crate) format: Option<&'static str>,
    /// The outcome's variant name.
    pub(crate) outcome: &'static str,
    /// The digest its container declares, and the verdict: `(check, verdict)`.
    pub(crate) declared: Option<(CheckKind, Verdict)>,
}

/// A container the walk opened (or failed to).
#[derive(Clone, Debug)]
pub(crate) struct Opened {
    /// Its path below the installer.
    pub(crate) path: String,
    pub(crate) format: &'static str,
    /// CRC-32 of a zip container up to [`CRC_MAX`] (a Care `.dcp`, which a VPL lists with its CRC-32), or of any
    /// container whose parent declares a digest for it.
    pub(crate) crc32: Option<u32>,
    /// The digest its container declares for it (an InstallShield file's MD5 of a `.dpc`, a zip member's CRC-32 of a
    /// `.dcp`), and the verdict.
    pub(crate) declared: Option<(CheckKind, Verdict)>,
}

/// The largest descended zip whose own CRC-32 is taken.
const CRC_MAX: u64 = 64 << 20;

/// Why something of the installer could not be read or checked.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Failure {
    /// The class (`open`, `read`, `md5`, `crc32`, `truncated`, `not-an-installer`, …).
    pub(crate) class: &'static str,
    pub(crate) path: String,
    /// The detail (public: an error's display text).
    pub(crate) detail: String,
}

/// The whole walk of one installer.
#[derive(Debug, Default)]
pub(crate) struct Walk {
    /// The installer's length.
    pub(crate) size: u64,
    pub(crate) sha256: [u8; 32],
    /// The outer zip's CRC-32 verdict.
    pub(crate) zip_crc: Option<Verdict>,
    /// The installer's interpretation.
    pub(crate) format: Option<&'static str>,
    pub(crate) outcome: &'static str,
    /// Every file.
    pub(crate) leaves: Vec<Leaf>,
    pub(crate) opened: Vec<Opened>,
    pub(crate) failures: Vec<Failure>,
}

impl Walk {
    /// Bytes of all files.
    #[must_use]
    pub(crate) fn bytes(&self) -> u64 {
        self.leaves.iter().map(|l| l.size).sum()
    }

    /// `(pass, fail)` of the declared digests of kind `k`.
    #[must_use]
    pub(crate) fn declared(&self, k: CheckKind) -> (usize, usize) {
        let mut v = (0, 0);
        let files = self.leaves.iter().map(|l| l.declared);
        let containers = self.opened.iter().map(|o| o.declared);
        for d in files.chain(containers) {
            match d {
                Some((kind, Verdict::Pass)) if kind == k => v.0 += 1,
                Some((kind, Verdict::Fail)) if kind == k => v.1 += 1,
                _ => {}
            }
        }
        v
    }
}

/// What the analysis sees of one file.
pub(crate) struct FileView<'a> {
    pub(crate) leaf: &'a Leaf,
    pub(crate) bytes: &'a [u8],
    /// The session, alive while the analysis runs (a file's views open through it).
    pub(crate) session: &'a Session,
    pub(crate) ctx: &'a OpCtx<'a>,
}

/// The static name of a format id (the registry's ids are `'static`).
fn fmt_name(s: &Session, n: NodeId, ctx: &OpCtx<'_>) -> Option<&'static str> {
    s.interpretation(n, ctx).ok().flatten().map(|c| c.format.as_str())
}

fn outcome_name(s: &Session, n: NodeId, ctx: &OpCtx<'_>) -> &'static str {
    s.outcome(n, ctx).map_or("error", |o| o.name())
}

/// Reads all of `src` (bounded by `limit`).
pub(crate) fn read_all(src: &Source, limit: u64) -> Result<Vec<u8>, String> {
    let len = src.len();
    if len > limit {
        return Err(format!("{len} bytes exceed the read limit {limit}"));
    }
    let mut v = vec![0u8; usize::try_from(len).map_err(|e| e.to_string())?];
    let mut at = 0usize;
    while at < v.len() {
        let end = (at + (8 << 20)).min(v.len());
        src.read_exact_at(at as u64, &mut v[at..end])
            .map_err(|e| e.to_string())?;
        at = end;
    }
    Ok(v)
}

fn digests(b: &[u8]) -> ([u8; 16], [u8; 32], u32) {
    (
        ngfxe_digest::hash::md5(b),
        ngfxe_digest::hash::sha256(b),
        crc32fast::hash(b),
    )
}

/// The last path segment.
#[must_use]
pub(crate) fn leaf_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Declared digests of the members of one container, by member path relative to it (`/`-separated).
#[derive(Default)]
struct Declared {
    /// Per member path, the digests of its occurrences in container order (InstallShield sets list one name twice
    /// in a directory: the same file in two groups, or two different files).
    by_path: BTreeMap<String, Vec<(CheckKind, Digest)>>,
    /// Occurrences of each path seen so far.
    seen: BTreeMap<String, usize>,
}

#[derive(Clone, Copy)]
enum Digest {
    Md5([u8; 16]),
    Crc32(u32),
}

impl Declared {
    fn insert(&mut self, rel: String, kind: CheckKind, d: Digest) {
        self.by_path.entry(rel).or_default().push((kind, d));
    }

    fn verdict(&mut self, rel: &str, md5: &[u8; 16], crc: u32) -> Option<(CheckKind, Verdict)> {
        let n = self.seen.entry(rel.to_owned()).or_default();
        let k = *n;
        *n += 1;
        let (kind, d) = self.by_path.get(rel)?.get(k)?;
        let ok = match d {
            Digest::Md5(m) if m.iter().all(|&b| b == 0) => return Some((*kind, Verdict::NotApplicable)),
            Digest::Md5(m) => m == md5,
            Digest::Crc32(c) => *c == crc,
        };
        Some((*kind, if ok { Verdict::Pass } else { Verdict::Fail }))
    }
}

/// The walk's state.
struct Walker<'a, F: FnMut(&FileView<'_>)> {
    s: &'a Session,
    ctx: &'a OpCtx<'a>,
    out: Walk,
    analyse: F,
    /// Containers whose members carry declared digests: the container's path → its members' digests.
    declared: Vec<(String, Declared)>,
    read_limit: u64,
}

impl<F: FnMut(&FileView<'_>)> Walker<'_, F> {
    fn fail(&mut self, class: &'static str, path: &str, detail: impl std::fmt::Display) {
        self.out.failures.push(Failure {
            class,
            path: path.to_owned(),
            detail: detail.to_string(),
        });
    }

    /// Whether a container declares a digest for the file at `path`.
    fn has_declared(&self, path: &str) -> bool {
        self.declared.iter().any(|(base, d)| {
            path.strip_prefix(base.as_str())
                .and_then(|r| r.strip_prefix('/'))
                .is_some_and(|rel| d.by_path.contains_key(rel))
        })
    }

    /// The declared digest of the file at `path`, from the innermost container that declares one.
    fn verdict_for(&mut self, path: &str, md5: &[u8; 16], crc: u32) -> Option<(CheckKind, Verdict)> {
        self.declared.iter_mut().rev().find_map(|(base, d)| {
            let rel = path.strip_prefix(base.as_str())?.strip_prefix('/')?;
            if d.by_path.contains_key(rel) {
                d.verdict(rel, md5, crc)
            } else {
                None
            }
        })
    }

    fn visit(&mut self, n: NodeId, path: &str, depth: usize) {
        if depth > 24 {
            self.fail("depth", path, "nesting deeper than 24 levels");
            return;
        }
        let node = match self.s.node(n) {
            Ok(x) => x,
            Err(e) => return self.fail("node", path, e),
        };
        let format = fmt_name(self.s, n, self.ctx);
        let outcome = outcome_name(self.s, n, self.ctx);
        let descend = match format {
            Some(f) => TRANSPORT.contains(&f),
            None => node.source.is_none(),
        };
        if descend {
            if let Some(f) = format {
                self.declare(n, f, path);
            }
            let kids = match self.s.children(n, self.ctx) {
                Ok(k) => k,
                Err(e) => {
                    self.fail("open", path, format!("{}: {e}", format.unwrap_or("directory")));
                    return;
                }
            };
            if let Some(f) = format {
                // a container its own container declares a digest for is checked like a file (a .dpc's MD5 tells a
                // damaged installer from a decoder's fault); a small zip's CRC-32 is kept for the VPLs
                let (mut crc32, mut declared) = (None, None);
                if let Some(src) = &node.source
                    && (self.has_declared(path) || (f == "archive.zip" && src.len() <= CRC_MAX))
                {
                    match read_all(src, self.read_limit) {
                        Ok(b) => {
                            let (md5, _, crc) = digests(&b);
                            crc32 = Some(crc);
                            declared = self.verdict_for(path, &md5, crc);
                            if let Some((k, Verdict::Fail)) = declared {
                                self.fail(
                                    if k == CheckKind::IsMd5 { "md5" } else { "crc32" },
                                    path,
                                    format!("{k:?}"),
                                );
                            }
                        }
                        Err(e) => self.fail("read", path, e),
                    }
                }
                self.out.opened.push(Opened {
                    path: path.to_owned(),
                    format: f,
                    crc32,
                    declared,
                });
                if let Ok(Outcome::Partial { missing }) = self.s.outcome(n, self.ctx) {
                    for g in missing {
                        self.fail("partial", path, format!("{f}: {}", g.what));
                    }
                }
            }
            for k in kids.iter() {
                let name = match self.s.node(*k) {
                    Ok(x) => x.name.display().to_owned(),
                    Err(e) => {
                        self.fail("node", path, e);
                        continue;
                    }
                };
                let p = if path.is_empty() {
                    name
                } else {
                    format!("{path}/{name}")
                };
                self.visit(*k, &p, depth + 1);
            }
            self.declared.retain(|(b, _)| b != path);
            return;
        }
        let Some(src) = node.source.clone() else {
            return;
        };
        let bytes = match read_all(&src, self.read_limit) {
            Ok(b) => b,
            Err(e) => return self.fail("read", path, e),
        };
        let (md5, sha256, crc32) = digests(&bytes);
        let declared = self.verdict_for(path, &md5, crc32);
        if let Some((k, Verdict::Fail)) = declared {
            self.fail(
                if k == CheckKind::IsMd5 { "md5" } else { "crc32" },
                path,
                format!("{k:?}"),
            );
        }
        let leaf = Leaf {
            path: path.to_owned(),
            node: n,
            size: bytes.len() as u64,
            sha256,
            crc32,
            format,
            outcome,
            declared,
        };
        (self.analyse)(&FileView {
            leaf: &leaf,
            bytes: &bytes,
            session: self.s,
            ctx: self.ctx,
        });
        self.out.leaves.push(leaf);
    }

    /// Records the digests a container declares for its members, keyed by the container's path.
    fn declare(&mut self, n: NodeId, format: &'static str, path: &str) {
        let d = match format {
            "archive.zip" => self.zip_digests(n),
            "installer.isc" => self.is_digests(n, path),
            "archive.7z" => self.sevenz_digests(n),
            _ => return,
        };
        match d {
            Ok(d) => self.declared.push((path.to_owned(), d)),
            Err(e) => self.fail("digests", path, format!("{format}: {e}")),
        }
    }

    fn zip_digests(&self, n: NodeId) -> Result<Declared, String> {
        let src = self
            .s
            .node(n)
            .map_err(|e| e.to_string())?
            .source
            .clone()
            .ok_or("no bytes")?;
        let dir = ngfxe_fmt_archive::zip::read_directory(&src, self.ctx.limits).map_err(|e| e.to_string())?;
        let mut d = Declared::default();
        for m in &dir.members {
            if !m.is_dir() {
                d.insert(
                    m.name.display().trim_end_matches('/').to_owned(),
                    CheckKind::ZipCrc,
                    Digest::Crc32(m.crc32),
                );
            }
        }
        Ok(d)
    }

    fn sevenz_digests(&self, n: NodeId) -> Result<Declared, String> {
        let src = self
            .s
            .node(n)
            .map_err(|e| e.to_string())?
            .source
            .clone()
            .ok_or("no bytes")?;
        let arc = ngfxe_fmt_archive::sevenz::read_listing(&src, self.ctx.limits).map_err(|e| e.to_string())?;
        let mut d = Declared::default();
        for m in &arc.members {
            if let Some(crc) = m.crc32 {
                d.insert(m.name.display().to_owned(), CheckKind::SevenZCrc, Digest::Crc32(crc));
            }
        }
        Ok(d)
    }

    /// The `@is` view's set, assembled again from its directory's `data1.hdr` and `data<n>.cab` nodes.
    fn is_digests(&self, n: NodeId, path: &str) -> Result<Declared, String> {
        let dir = self
            .s
            .node(n)
            .map_err(|e| e.to_string())?
            .parent
            .ok_or("no directory")?;
        let kids = self.s.children(dir, self.ctx).map_err(|e| e.to_string())?;
        let mut hdr = None;
        let mut vols = Vec::new();
        for k in kids.iter() {
            let node = self.s.node(*k).map_err(|e| e.to_string())?;
            let name = node.name.display().to_ascii_lowercase();
            let Some(src) = node.source.clone() else { continue };
            if name == "data1.hdr" {
                hdr = Some(read_all(&src, 256 << 20)?);
            } else if let Some(num) = name
                .strip_prefix("data")
                .and_then(|r| r.strip_suffix(".cab"))
                .and_then(|x| x.parse::<u32>().ok())
            {
                vols.push((num, src, None::<MemberId>));
            }
        }
        let hdr = hdr.ok_or("no data1.hdr beside the set")?;
        let cab = IsCabinet::open(&hdr, vols, self.ctx).map_err(|e| e.to_string())?;
        let mut d = Declared::default();
        for (i, e) in cab.entries().iter().enumerate() {
            if let Some(fd) = cab.listed_descriptor(i)
                && let Some(md5) = fd.md5
            {
                let rel = e.name.display().replace('\\', "/");
                d.insert(rel, CheckKind::IsMd5, Digest::Md5(md5));
            }
        }
        let _ = path;
        Ok(d)
    }
}

/// The facade session's limits for the walk: the desktop defaults with room for the corpus's largest nodes. A Care
/// package's 7z solid block unpacks to more than 4 GiB (measured on an S40 product's NDT package), spilled to disk.
#[must_use]
pub(crate) fn limits() -> Limits {
    Limits {
        node_bytes: 32 << 30,
        session_bytes: 64 << 30,
        ..Limits::desktop()
    }
}

/// Walks `member` of the zip at `zip` through a fresh facade session spilling to `spill`; `analyse` sees every file's
/// bytes. The walk's failures say what could not be read.
pub(crate) fn walk_installer<F: FnMut(&FileView<'_>)>(
    zip: &Path,
    member: &str,
    spill: &Path,
    analyse: F,
) -> Result<Walk, String> {
    std::fs::create_dir_all(spill).map_err(|e| format!("{}: {e}", spill.display()))?;
    let host = ngfxe_fw_host::services(spill.to_path_buf());
    let config = Config {
        limits: limits(),
        ..Config::default()
    };
    let s = Session::new(config, host).map_err(|e| e.to_string())?;
    let d = DefaultCtx::with_limits(limits());
    let ctx = d.ctx();
    let src = ngfxe_fw_host::FileSource::source(zip).map_err(|e| e.to_string())?;
    let zsrc = Arc::clone(&src);
    let root = s.open_source(src, "bb5", &ctx).map_err(|e| e.to_string())?;
    let n = s
        .resolve(&format!("bb5!/{member}"), &ctx)
        .map_err(|e| format!("{member}: {e}"))?;
    let mut w = Walker {
        s: &s,
        ctx: &ctx,
        out: Walk::default(),
        analyse,
        declared: Vec::new(),
        read_limit: 2 << 30,
    };
    // the installer itself: its bytes against the outer zip's CRC-32, then its tree
    let node = s.node(n).map_err(|e| e.to_string())?;
    let isrc = node.source.clone().ok_or("the member has no bytes")?;
    let bytes = read_all(&isrc, 2 << 30)?;
    let (_, sha256, crc) = digests(&bytes);
    drop(bytes);
    w.out.size = isrc.len();
    w.out.sha256 = sha256;
    let dir = ngfxe_fmt_archive::zip::read_directory(&zsrc, ctx.limits).map_err(|e| e.to_string())?;
    w.out.zip_crc = dir
        .members
        .iter()
        .find(|m| m.name.display() == member)
        .map(|m| if m.crc32 == crc { Verdict::Pass } else { Verdict::Fail });
    if w.out.zip_crc == Some(Verdict::Fail) {
        w.fail("crc32", member, "the outer zip's CRC-32 of the installer");
    }
    w.out.format = fmt_name(&s, n, &ctx);
    w.out.outcome = outcome_name(&s, n, &ctx);
    if w.out.format.is_none() {
        let mut head = [0u8; 8];
        let k = isrc.len().min(8) as usize;
        let _ = isrc.read_exact_at(0, &mut head[..k]);
        w.fail(
            "not-an-installer",
            member,
            format!("no format recognises it; first bytes {:02x?}", &head[..k]),
        );
    }
    w.visit(n, "", 0);
    let out = std::mem::take(&mut w.out);
    drop(w);
    s.close(root).map_err(|e| e.to_string())?;
    Ok(out)
}
