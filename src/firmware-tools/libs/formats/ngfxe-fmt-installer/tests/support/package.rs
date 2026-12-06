// SPDX-License-Identifier: MPL-2.0

//! One data package installer walked end to end with this crate alone (PE, overlay, launcher family, cabinet or record
//! chain, InstallShield set, every file's MD5), and the member list as the reference tools' installer extractor prints
//! it, so that the two can be compared line for line.

#![allow(dead_code)]

use std::collections::BTreeMap;
use std::sync::Arc;

use ngfxe_bytes::{Memory, Source, Window};
use ngfxe_digest::{Sha256, md5, sha256};
use ngfxe_fmt_installer::isc::{FileState, IsCabinet};
use ngfxe_fmt_installer::pe::PeFormat;
use ngfxe_fmt_installer::pftw::PftwFormat;
use ngfxe_fmt_installer::plain::{Charset, PlainFormat};
use ngfxe_fw_core::entry::EntrySource;
use ngfxe_fw_core::format::{Candidate, Container, Format, Probe};
use ngfxe_fw_core::{CheckKind, MemberId, OpCtx, Verdict};
use ngfxe_testkit::fw::{self, read_all};

use super::chunks;

/// One set file's bytes, summarised.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FileSum {
    pub(crate) md5: [u8; 16],
    pub(crate) sha256: [u8; 32],
    pub(crate) size: u64,
}

/// What was found in one installer.
pub(crate) struct Package {
    /// The launcher family (`installer.pftw4`, `installer.is-plain`, `installer.is-plainw`).
    pub(crate) family: &'static str,
    /// The launcher container's outcome.
    pub(crate) outcome: String,
    /// The launcher's diagnostic codes.
    pub(crate) diags: Vec<String>,
    /// The media file names (the launcher's entries), in order.
    pub(crate) media: Vec<String>,
    /// The media entries that could not be opened: `(name, error)`.
    pub(crate) media_errors: Vec<(String, String)>,
    /// The media entries a truncated download cut short (listed with the bytes present, a failed `ChainToEof`),
    /// as lower-case leaf names.
    pub(crate) cut_media: Vec<String>,
    /// The set, when the media hold one; the error when its header does not parse.
    pub(crate) cab: Option<Result<IsCabinet, String>>,
    /// Per set entry: its bytes summarised, or the error reading it.
    pub(crate) files: Vec<Result<FileSum, String>>,
}

impl Package {
    /// The set, when it opened.
    pub(crate) fn set(&self) -> Option<&IsCabinet> {
        self.cab.as_ref().and_then(|c| c.as_ref().ok())
    }
}

/// Reads up to 64 KiB of `src` from 0.
fn head(src: &Source) -> Result<Vec<u8>, String> {
    let n = src.len().min(64 * 1024) as usize;
    let mut b = vec![0u8; n];
    src.read_exact_at(0, &mut b).map_err(|e| e.to_string())?;
    Ok(b)
}

fn first(f: &dyn Format, head: &[u8], len: u64) -> Option<Candidate> {
    let p = Probe {
        len,
        ..fw::head_only(head, None)
    };
    fw::probe(f, &p).into_iter().max_by_key(|c| c.confidence)
}

/// The launcher families, in the registry's order.
fn families() -> [(&'static str, &'static dyn Format); 3] {
    [
        ("installer.pftw4", &PftwFormat),
        ("installer.is-plain", &PlainFormat(Charset::Ansi)),
        ("installer.is-plainw", &PlainFormat(Charset::Wide)),
    ]
}

/// The lower-case leaf of a media name.
fn leaf(name: &str) -> String {
    name.rsplit(['\\', '/']).next().unwrap_or(name).to_lowercase()
}

/// The media a launcher lists: `(name, source)`, and `(name, error)` for those that do not open.
type Media = (Vec<(String, Source)>, Vec<(String, String)>);

/// Every entry of `c` as a source, sharing each shared stream's decode (the VFS's job, done here by hand).
fn media_sources(c: &dyn Container, ctx: &OpCtx<'_>) -> Media {
    let mut shared: BTreeMap<u32, Result<Source, String>> = BTreeMap::new();
    let mut out = Vec::new();
    let mut errs = Vec::new();
    for (i, e) in c.entries().iter().enumerate() {
        let name = e.name.display().to_owned();
        let src = c
            .open_entry(i, ctx)
            .map_err(|e| e.to_string())
            .and_then(|(es, _)| match es {
                EntrySource::Bytes(s) => Ok(s),
                EntrySource::Shared { stream, offset, len } => {
                    let whole = shared
                        .entry(stream)
                        .or_insert_with(|| {
                            c.shared_stream(stream, ctx)
                                .and_then(fw::drain)
                                .map(|v| Memory::source(v))
                                .map_err(|e| e.to_string())
                        })
                        .clone()?;
                    Window::new(whole, offset, len)
                        .map(|w| Arc::new(w) as Source)
                        .map_err(|e| e.to_string())
                }
                other => chunks::reader(c)
                    .read(other, ctx)
                    .map(Memory::source)
                    .map_err(|e| e.to_string()),
            });
        match src {
            Ok(s) => out.push((name, s)),
            Err(e) => errs.push((name, e)),
        }
    }
    (out, errs)
}

/// Walks an installer: `Err` when it is not a PE with a launcher family this crate reads.
pub(crate) fn analyse(src: Source, ctx: &OpCtx<'_>) -> Result<Package, String> {
    let h = head(&src)?;
    let pe = first(&PeFormat, &h, src.len()).ok_or("not a PE image")?;
    let pc = PeFormat.open(&src, &pe, ctx).map_err(|e| e.to_string())?;
    let v = pc.open_view(0, None, ctx).map_err(|e| format!("no overlay: {e}"))?;
    let Some(EntrySource::Bytes(ov)) = v.source else {
        return Err("the overlay is not a window".into());
    };
    let oh = head(&ov)?;
    let mut opened = None;
    for (id, f) in families() {
        if let Some(c) = first(f, &oh, ov.len()) {
            match f.open(&ov, &c, ctx) {
                Ok(l) => {
                    opened = Some((id, l));
                    break;
                }
                Err(e) => return Err(format!("{id} recognised the overlay but did not open: {e}")),
            }
        }
    }
    let (family, launcher) = opened.ok_or("no launcher family of this crate recognises the overlay")?;
    let cut_media = launcher
        .entries()
        .iter()
        .filter(|e| {
            e.checks
                .iter()
                .any(|c| c.kind == CheckKind::ChainToEof && c.verdict == Verdict::Fail)
        })
        .map(|e| leaf(e.name.display()))
        .collect();
    let (media, media_errors) = media_sources(launcher.as_ref(), ctx);
    let by_leaf: BTreeMap<String, Source> = media.iter().map(|(n, s)| (leaf(n), s.clone())).collect();
    let mut cab = None;
    let mut files = Vec::new();
    if let Some(hdr) = by_leaf.get("data1.hdr") {
        let vols: Vec<(u32, Source, Option<MemberId>)> = (1..=1024u32)
            .filter_map(|n| by_leaf.get(&format!("data{n}.cab")).map(|s| (n, s.clone(), None)))
            .collect();
        let opened = read_all(hdr)
            .map_err(|e| e.to_string())
            .and_then(|h| IsCabinet::open(&h, vols, ctx).map_err(|e| e.to_string()));
        if let Ok(c) = &opened {
            for i in 0..c.entries().len() {
                files.push(sum(c, i));
            }
        }
        cab = Some(opened);
    }
    Ok(Package {
        family,
        outcome: launcher.outcome().name().to_owned(),
        diags: launcher.diagnostics().iter().map(|d| d.code.to_string()).collect(),
        media: media.iter().map(|(n, _)| n.clone()).collect(),
        media_errors,
        cut_media,
        cab,
        files,
    })
}

/// Entry `i`'s bytes, read as the VFS reads them, summarised.
pub(crate) fn sum(c: &IsCabinet, i: usize) -> Result<FileSum, String> {
    let b = c
        .entry_source(i)
        .and_then(|(es, _)| fw::drain_with(es, &chunks::inflate))
        .map_err(|e| e.to_string())?;
    Ok(FileSum {
        md5: md5(&b),
        sha256: sha256(&b),
        size: b.len() as u64,
    })
}

/// The extractor's summary counts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Counts {
    pub(crate) extracted: u64,
    pub(crate) skipped: u64,
    pub(crate) failed: u64,
    pub(crate) md5_mismatch: u64,
    pub(crate) collisions: u64,
    pub(crate) dupes: u64,
}

/// The extractor's output: the printed files `(relative path, size, MD5 mismatch)` and the summary.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Listing {
    pub(crate) lines: Vec<(String, u64, bool)>,
    pub(crate) counts: Counts,
}

impl Listing {
    /// The digest a golden keeps: SHA-256 over the sorted lines and the summary, as hex.
    pub(crate) fn digest(&self) -> String {
        let mut lines: Vec<String> = self
            .lines
            .iter()
            .map(|(p, n, m)| format!("{p}\t{n}\t{}\n", u8::from(*m)))
            .collect();
        lines.sort();
        let mut h = Sha256::new();
        for l in &lines {
            h.update(l.as_bytes());
        }
        h.update(self.summary().as_bytes());
        ngfxe_digest::Hex(&h.finalize()).to_string()
    }

    /// The summary as `extracted.skipped.failed.md5_mismatch.collisions.dupes`.
    pub(crate) fn summary(&self) -> String {
        let c = &self.counts;
        format!(
            "{}.{}.{}.{}.{}.{}",
            c.extracted, c.skipped, c.failed, c.md5_mismatch, c.collisions, c.dupes
        )
    }

    /// The compact form a golden row keeps: the summary and the first 12 hex digits of [`Listing::digest`].
    pub(crate) fn compact(&self) -> String {
        format!("{}:{}", self.summary(), &self.digest()[..12])
    }
}

/// Windows `os.path.isabs` for the directory strings the extractor sees.
fn isabs(s: &str) -> bool {
    let b = s.as_bytes();
    b.first().is_some_and(|&c| c == b'\\' || c == b'/')
        || (b.len() >= 3 && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/'))
}

/// The extractor's layout rule: the IS directory (dropped when a URL or absolute), `\` → `/`, components other
/// than `''`, `.`, `..`, then the file name's `os.path.basename`.
fn extractor_path(dir: Option<&str>, name: &str) -> String {
    let sub = dir.unwrap_or("");
    let sub = if sub.contains("://") || isabs(sub) { "" } else { sub };
    let mut parts: Vec<&str> = sub
        .split(['\\', '/'])
        .filter(|c| !c.is_empty() && *c != "." && *c != "..")
        .collect();
    let base = name.rsplit(['\\', '/']).next().unwrap_or(name);
    parts.push(base);
    parts.join("/")
}

/// What the reference installer extractor prints for this package, derived from this crate's reading: every file
/// descriptor in table order; placeholders (and aliases of placeholders) skipped; a broken alias chain or an
/// unreadable file a failure; a name already written (case-insensitively, as on the NTFS the extractor runs on) with
/// equal bytes an identical duplicate, with other bytes a `.dupN`; the MD5 checked against the listed descriptor.
/// `None` without a set.
pub(crate) fn extractor_view(p: &Package) -> Option<Listing> {
    let cab = p.set()?;
    let h = cab.header();
    let mut out = Listing::default();
    let mut written: BTreeMap<String, ([u8; 32], u64)> = BTreeMap::new();
    for fd in &h.files {
        match cab.state(fd.index) {
            Some(FileState::Placeholder | FileState::AliasOfPlaceholder) => {
                out.counts.skipped += 1;
            }
            Some(FileState::BrokenAlias) | None => {
                out.counts.failed += 1;
            }
            Some(FileState::File { entry } | FileState::Alias { entry, .. }) => {
                let Some(Ok(sum)) = p.files.get(*entry) else {
                    out.counts.failed += 1;
                    continue;
                };
                let listed = cab.listed_descriptor(*entry)?;
                let dir = h.dir_name(listed.dir).map(|d| d.display().to_owned());
                let name = listed.name.as_ref()?.display().to_owned();
                let mut path = extractor_path(dir.as_deref(), &name);
                let key = path.to_lowercase();
                if let Some((prev, prev_size)) = written.get(&key) {
                    if *prev == sum.sha256 && *prev_size == sum.size {
                        out.counts.dupes += 1;
                        out.counts.extracted += 1;
                        continue;
                    }
                    let mut n = 1;
                    while written.contains_key(&format!("{key}.dup{n}")) {
                        n += 1;
                    }
                    path = format!("{path}.dup{n}");
                    out.counts.collisions += 1;
                }
                written.insert(path.to_lowercase(), (sum.sha256, sum.size));
                let want = listed.md5.filter(|m| m.iter().any(|&b| b != 0));
                let mismatch = want.is_some_and(|w| w != sum.md5);
                if mismatch {
                    out.counts.md5_mismatch += 1;
                }
                out.lines.push((path, sum.size, mismatch));
                out.counts.extracted += 1;
            }
        }
    }
    Some(out)
}

/// The verdicts from the summaries already taken (no second read): `(pass, fail, not applicable, unreadable)`.
pub(crate) fn verdicts_from_sums(p: &Package) -> (u64, u64, u64, u64) {
    let mut v = (0, 0, 0, 0);
    let Some(cab) = p.set() else {
        return v;
    };
    for (i, s) in p.files.iter().enumerate() {
        let want = cab
            .listed_descriptor(i)
            .and_then(|d| d.md5)
            .filter(|m| m.iter().any(|&b| b != 0));
        match (s, want) {
            (Err(_), _) => v.3 += 1,
            (Ok(_), None) => v.2 += 1,
            (Ok(s), Some(w)) if s.md5 == w => v.0 += 1,
            (Ok(_), Some(_)) => v.1 += 1,
        }
    }
    v
}

/// Parses the reference installer extractor's output; `Err` with the exception line when it printed no summary.
pub(crate) fn parse_extractor(stdout: &str, stderr: &str) -> Result<Listing, String> {
    let mut out = Listing::default();
    let mut summary = false;
    for line in stdout.lines() {
        if let Some(rest) = line.strip_prefix("--- extracted=") {
            summary = true;
            let mut nums = BTreeMap::new();
            for tok in format!("extracted={rest}").split_whitespace() {
                if let Some((k, v)) = tok.split_once('=')
                    && let Ok(n) = v.parse::<u64>()
                {
                    nums.insert(k.to_owned(), n);
                }
            }
            let g = |k: &str| nums.get(k).copied().unwrap_or(0);
            // `skipped(no data)=N` splits at its space into `skipped(no` and `data)=N`
            out.counts = Counts {
                extracted: g("extracted"),
                skipped: g("data)"),
                failed: g("failed"),
                md5_mismatch: g("md5_mismatch"),
                collisions: g("name_collisions"),
                dupes: g("identical_dupes"),
            };
            continue;
        }
        let t = line.trim_start();
        let Some((num, rest)) = t.split_once("  ") else {
            continue;
        };
        let Ok(size) = num.parse::<u64>() else {
            continue;
        };
        let (path, mismatch) = match rest.strip_suffix("  !! MD5 MISMATCH") {
            Some(p) => (p, true),
            None => (rest, false),
        };
        out.lines.push((path.replace('\\', "/"), size, mismatch));
    }
    if !summary {
        let exc = stderr
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("no output")
            .trim();
        let ty = exc.split(':').next().unwrap_or(exc).trim();
        return Err(format!("crash:{ty}"));
    }
    Ok(out)
}
