// SPDX-License-Identifier: MPL-2.0

//! InstallShield cabinet sets (`installer.isc`, the `@is` set view; `installer.isc-volume`, a lone volume).
//!
//! Set assembly: `data1.hdr` from the directory (`MemberScope::SameDir`); volume *n* as `data<n>.cab` from the same
//! directory, then from sibling `DiskN\` directories (the WinZip multi-disk sets spread 51 volumes over
//! `Disk1..Disk50`, which the reference tools' installer extractor never gathered: 118 "volume missing" failures).
//! Volumes are bound by name, never by an `ISc(` signature scan.
//!
//! Listing (in file-table order): every descriptor with data, under `<IS directory>\<name>`; URL pseudo-directories
//! (`://`, 1–91 per set) and absolute directories are dropped, so their files sit at the root (`IS0004`); placeholders
//! (flag 8, data offset 0, no name) are not listed (`IS0003`). Link aliases (`link_flags & PREV`, 77,732 archive files,
//! chains up to 11 hops) are resolved hop by hop to their chain head with cycle detection and listed as `Alias` entries
//! of the head; the prior InstallShield extractor skips them and loses 19 distinct files of `rh20_408.exe`
//! (`alias-records-skipped` in the repository's `tests/golden/python-defects.md`).
//!
//! Bytes: a compressed file is `Chunked` (independent 32 KiB raw-DEFLATE chunks, no NUL appended) over a `Window`
//! of its volume, or over a concatenation across volumes for a split file; a stored file is that window itself. A file
//! whose volume is missing, or that is obfuscated (never in 426,283 archive descriptors), stays listed and reads fail,
//! so the rest of the set stays usable (`IS0005`, `IS0007`).
//!
//! Integrity: a file's descriptor lists the MD5 of its expanded bytes (`IsMd5`, [`IsCabinet::listed_descriptor`]);
//! neither the reader nor a read through the VFS checks it.

mod header;
mod volume;

pub use header::{
    CommonHeader, FILE_COMPRESSED, FILE_INVALID, FILE_OBFUSCATED, FILE_SPLIT, FileDescriptor, Header, LINK_PREV,
    SIGNATURE, common_header, major,
};
pub use volume::{NO_LAST_FILE, Part, PartError, VolumeHeader};

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use ngfxe_bytes::{Concat, DriveCtx, IoError, Source, Unreadable, Window};
use ngfxe_fw_codec::is_chunk;
use ngfxe_fw_core::diag::codes;
use ngfxe_fw_core::entry::{
    ChunkedSpec, Entry, EntryKind, EntryOrigin, EntrySource, MemberId, Name, NameEnc, PartRef, Produced, Producer,
    ProducerFactory, StreamSpec,
};
use ngfxe_fw_core::format::{
    Candidate, Container, DirView, Format, FormatRole, MemberResolver, MemberScope, Probe, ProbeFit, SetFormat,
};
use ngfxe_fw_core::read::{bad, read_exact, read_upto};
use ngfxe_fw_core::{
    Check, CheckKind, CodecId, Diagnostic, Error, FormatId, Gap, OpCtx, Outcome, Privacy, Span, Stage, Verdict,
};

/// `installer.isc`: the set format behind `@is`.
pub const ISC: FormatId = FormatId::new("installer.isc");
/// `installer.isc-volume`: a lone `ISc(` volume.
pub const ISC_VOLUME: FormatId = FormatId::new("installer.isc-volume");

/// The largest header volume read (a few KB to ~200 KB measured; 3,139 files at most).
const HEADER_MAX: u64 = 64 << 20;
/// The most volumes looked for (51 measured).
const VOLUMES_MAX: u32 = 1024;
/// Output bytes per non-final chunk from major 6 (measured on 2.7 M chunks).
const CHUNK: u64 = is_chunk::CHUNK_OUT as u64;
/// Output bytes per non-final chunk below major 6: 10 KiB \[C\] (the 13 InstallShield 5 sets of the DCT-3
/// corpus, every compressed file's chunks; the 32 KiB rule reads none of them).
pub const CHUNK_V5: u64 = 10 * 1024;

/// What becomes of one file descriptor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileState {
    /// Listed as entry `entry` with its own bytes.
    File {
        /// The entry index.
        entry: usize,
    },
    /// Listed as entry `entry`, an alias of descriptor `head` (its chain head) after `hops` links.
    Alias {
        /// The entry index.
        entry: usize,
        /// The head descriptor.
        head: u32,
        /// Links followed.
        hops: u32,
    },
    /// A placeholder: not listed.
    Placeholder,
    /// An alias whose chain ends at a placeholder: no data, not listed (the reference tools' extractor skipped
    /// it too).
    AliasOfPlaceholder,
    /// An alias whose chain has a cycle or leaves the table: not listed (`IS0002`).
    BrokenAlias,
}

/// How a listed file's bytes are read.
#[derive(Clone, Debug)]
enum Plan {
    /// Stored or chunked bytes over these parts.
    Parts { parts: Vec<Part>, compressed: bool },
    /// Unreadable: the reason (public).
    Unreadable(String),
}

/// A file's provenance: `(part, range in the part, offset in the stored stream)`.
type Assembly = Vec<(PartRef, core::ops::Range<u64>, u64)>;

/// One data volume.
#[derive(Clone)]
struct Volume {
    member: Option<MemberId>,
    src: Source,
    header: VolumeHeader,
}

/// An InstallShield cabinet set: the header volume, the data volumes, and the listing.
#[derive(Clone)]
pub struct IsCabinet {
    header: Header,
    volumes: Vec<Option<Volume>>,
    states: Vec<FileState>,
    entries: Vec<Entry>,
    /// Per entry: the descriptor it reads (the head for an alias) and how.
    reads: Vec<(u32, Arc<Plan>)>,
    /// Per entry: the descriptor it lists (the alias itself for an alias).
    listed: Vec<u32>,
    diags: Vec<Diagnostic>,
}

impl core::fmt::Debug for IsCabinet {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("IsCabinet")
            .field("major", &self.header.major)
            .field("files", &self.header.file_count)
            .field("entries", &self.entries.len())
            .field("volumes", &self.volumes.len())
            .finish_non_exhaustive()
    }
}

/// Whether an IS directory is dropped (its files listed at the root): a URL pseudo-directory or an absolute path.
fn dropped_dir(d: &str) -> bool {
    let b = d.as_bytes();
    d.contains("://")
        || b.first().is_some_and(|&c| c == b'\\' || c == b'/')
        || (b.get(1) == Some(&b':') && b.first().is_some_and(u8::is_ascii_alphabetic))
}

/// The raw bytes of `dir` + separator + `name` in encoding `enc`.
fn joined(dir: Option<&Name>, name: &Name, enc: NameEnc) -> Name {
    match dir {
        Some(d) if !d.raw().is_empty() => {
            let mut raw = Vec::with_capacity(d.raw().len().saturating_add(name.raw().len()).saturating_add(2));
            raw.extend_from_slice(d.raw());
            if enc == NameEnc::Utf16Le {
                raw.extend_from_slice(&[b'\\', 0]);
            } else {
                raw.push(b'\\');
            }
            raw.extend_from_slice(name.raw());
            Name::decode(&raw, enc)
        }
        _ => name.clone(),
    }
}

/// What a descriptor resolves to, by recursion (the rule the reference tools' extractor applied too): a placeholder
/// has no data; an alias takes its `link_previous`'s result; anything else is its own head.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Res {
    Placeholder,
    Head { head: u32, hops: u32 },
    AliasOfPlaceholder,
    Broken,
}

/// The result of an alias whose `link_previous` resolved to `r`.
fn derive(r: Res) -> Res {
    match r {
        Res::Head { head, hops } => Res::Head {
            head,
            hops: hops.saturating_add(1),
        },
        Res::Placeholder | Res::AliasOfPlaceholder => Res::AliasOfPlaceholder,
        Res::Broken => Res::Broken,
    }
}

/// Resolves every descriptor once: each chain is walked with an on-path mark (a cycle, or a link out of the
/// table, is `Broken`) and the results are memoised along the path, so the whole table costs O(files).
fn resolve_states(h: &Header) -> Vec<Res> {
    let n = h.files.len();
    let mut memo: Vec<Option<Res>> = alloc::vec![None; n];
    let mut on_path: Vec<bool> = alloc::vec![false; n];
    for start in 0..n {
        if memo.get(start).copied().flatten().is_some() {
            continue;
        }
        let mut path: Vec<usize> = Vec::new();
        let mut cur = start;
        // the result of the last element pushed on `path`
        let last = loop {
            if let Some(r) = memo.get(cur).copied().flatten() {
                break derive(r); // the last pushed element is an alias of `cur`
            }
            if on_path.get(cur).copied().unwrap_or(true) {
                break Res::Broken; // a cycle
            }
            if let Some(m) = on_path.get_mut(cur) {
                *m = true;
            }
            path.push(cur);
            let Some(fd) = h.files.get(cur) else {
                break Res::Broken;
            };
            if fd.is_placeholder() {
                break Res::Placeholder;
            }
            if !fd.is_alias() {
                break Res::Head {
                    head: u32::try_from(cur).unwrap_or(u32::MAX),
                    hops: 0,
                };
            }
            let next = fd.link_prev as usize;
            if next >= n {
                break Res::Broken;
            }
            cur = next;
        };
        let mut r = last;
        let len = path.len();
        for (k, &i) in path.iter().enumerate().rev() {
            if k.saturating_add(1) < len {
                r = derive(r);
            }
            if let Some(m) = memo.get_mut(i) {
                *m = Some(r);
            }
            if let Some(m) = on_path.get_mut(i) {
                *m = false;
            }
        }
    }
    memo.into_iter().map(|m| m.unwrap_or(Res::Broken)).collect()
}

impl IsCabinet {
    /// Assembles a set from the header volume's bytes and the data volumes `(n, source, member)`.
    ///
    /// # Errors
    /// As [`Header::parse`].
    pub fn open(
        header: &[u8],
        volumes: Vec<(u32, Source, Option<MemberId>)>,
        ctx: &OpCtx<'_>,
    ) -> Result<IsCabinet, Error> {
        let header = Header::parse(header, ctx.limits)?;
        let mut diags = Vec::new();
        // the data volumes, indexed by number
        let max = volumes.iter().map(|v| v.0).max().unwrap_or(0).min(VOLUMES_MAX);
        let mut vols: Vec<Option<Volume>> = (0..=max).map(|_| None).collect();
        for (n, src, member) in volumes {
            let head = read_upto(&src, 0, volume::header_len(header.major) as u64)?;
            let vh = common_header(&head).and_then(|_| volume::parse(&head, header.major));
            match (vh, vols.get_mut(n as usize)) {
                (Some(vh), Some(slot)) => {
                    *slot = Some(Volume {
                        member,
                        src,
                        header: vh,
                    });
                }
                _ => diags.push(codes::IS0001.diag(format!("data{n}.cab is not an InstallShield data volume"))),
            }
        }
        let vh = |n: u32| -> Option<VolumeHeader> { vols.get(n as usize).and_then(Option::as_ref).map(|v| v.header) };
        let states_raw = resolve_states(&header);
        let enc = header.encoding();
        let mut states = Vec::with_capacity(header.files.len());
        let mut entries = Vec::new();
        let mut reads = Vec::new();
        let mut listed = Vec::new();
        let mut entry_of: Vec<Option<usize>> = alloc::vec![None; header.files.len()];
        let (mut placeholders, mut url_files) = (0usize, 0usize);
        // plans are per head descriptor, shared by its aliases
        let mut plans: Vec<Option<Arc<Plan>>> = alloc::vec![None; header.files.len()];
        for (i, fd) in header.files.iter().enumerate() {
            if i % 4096 == 0 {
                ctx.checkpoint(Stage("is.list"), i as u64, Some(header.files.len() as u64))?;
            }
            let (head, hops) = match states_raw.get(i).copied().unwrap_or(Res::Broken) {
                Res::Placeholder => {
                    placeholders = placeholders.saturating_add(1);
                    states.push(FileState::Placeholder);
                    continue;
                }
                Res::AliasOfPlaceholder => {
                    placeholders = placeholders.saturating_add(1);
                    states.push(FileState::AliasOfPlaceholder);
                    continue;
                }
                Res::Broken => {
                    diags.push(codes::IS0002.diag(format!("descriptor {i} (link to {})", fd.link_prev)));
                    states.push(FileState::BrokenAlias);
                    continue;
                }
                Res::Head { head, hops } => (head, hops),
            };
            let Some(name) = fd.name.as_ref() else {
                placeholders = placeholders.saturating_add(1);
                states.push(FileState::Placeholder);
                continue;
            };
            let dir = header.dir_name(fd.dir);
            let dir = match dir {
                Some(d) if dropped_dir(d.display()) => {
                    url_files = url_files.saturating_add(1);
                    None
                }
                other => other,
            };
            let entry_name = joined(dir, name, enc);
            let head_fd = header.files.get(head as usize).ok_or(Error::Internal)?;
            let plan = match plans.get(head as usize).cloned().flatten() {
                Some(p) => p,
                None => {
                    let p = Arc::new(plan_for(
                        &header,
                        head_fd,
                        &vol_start(&header, head_fd, &vols),
                        &vh,
                        &mut diags,
                    ));
                    if let Some(slot) = plans.get_mut(head as usize) {
                        *slot = Some(Arc::clone(&p));
                    }
                    p
                }
            };
            let mut e = Entry::file(entry_name, head_fd.expanded);
            e.privacy = Privacy::Private;
            if matches!(*plan, Plan::Unreadable(_)) {
                e.checks.push(Check::new(CheckKind::ChainToEof, Verdict::Fail));
            }
            let pos = entries.len();
            if head as usize != i {
                e.kind = EntryKind::Alias;
                states.push(FileState::Alias { entry: pos, head, hops });
            } else {
                states.push(FileState::File { entry: pos });
            }
            if let Some(slot) = entry_of.get_mut(i) {
                *slot = Some(pos);
            }
            entries.push(e);
            reads.push((head, plan));
            listed.push(u32::try_from(i).unwrap_or(u32::MAX));
        }
        // aliases point at their head's entry (a head is always listed: its state is File)
        for st in &states {
            if let FileState::Alias { entry, head, .. } = st {
                let target = entry_of.get(*head as usize).copied().flatten();
                if let (Some(e), Some(t)) = (entries.get_mut(*entry), target) {
                    e.alias_of = Some(t);
                }
            }
        }
        if placeholders > 0 {
            diags.push(codes::IS0003.diag(format!("{placeholders} placeholders")));
        }
        if url_files > 0 {
            diags.push(codes::IS0004.diag(format!("{url_files} files")));
        }
        Ok(IsCabinet {
            header,
            volumes: vols,
            states,
            entries,
            reads,
            listed,
            diags,
        })
    }

    /// The header volume.
    #[must_use]
    pub fn header(&self) -> &Header {
        &self.header
    }

    /// What became of descriptor `i`.
    #[must_use]
    pub fn state(&self, i: u32) -> Option<&FileState> {
        self.states.get(i as usize)
    }

    /// The listed entries (as the container lists them).
    #[must_use]
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The descriptor entry `i` reads (the chain head for an alias).
    #[must_use]
    pub fn entry_descriptor(&self, i: usize) -> Option<&FileDescriptor> {
        let (head, _) = self.reads.get(i)?;
        self.header.files.get(*head as usize)
    }

    /// The descriptor entry `i` lists (the alias's own for an alias, whose MD5 field the check uses).
    #[must_use]
    pub fn listed_descriptor(&self, i: usize) -> Option<&FileDescriptor> {
        self.header.files.get(*self.listed.get(i)? as usize)
    }

    /// The diagnostics found while assembling.
    #[must_use]
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diags
    }

    /// Entry `i`'s stored bytes as a source (compressed chunks or stored data), and whether it is compressed.
    fn stored(&self, i: usize) -> Result<(Source, bool, Assembly), Error> {
        let (_, plan) = self.reads.get(i).ok_or(Error::NotFound)?;
        let Plan::Parts { parts, compressed } = &**plan else {
            return Err(Error::Internal);
        };
        let mut srcs = Vec::with_capacity(parts.len());
        let mut assembled = Vec::with_capacity(parts.len());
        let mut at = 0u64;
        for p in parts {
            let v = self
                .volumes
                .get(p.volume as usize)
                .and_then(Option::as_ref)
                .ok_or(Error::Internal)?;
            // the end wraps, as a release build's `offset + len` did: the window or the concatenation below refuses
            // a part past its volume, a wrapped one included, with the error it always gave
            let end = p.offset.wrapping_add(p.len);
            srcs.push((v.src.clone(), p.offset..end));
            let part = v.member.map_or(PartRef::SelfSource, PartRef::Member);
            assembled.push((part, p.offset..end, at));
            at = at.saturating_add(p.len);
        }
        let src: Source = match srcs.as_slice() {
            [(s, r)] => Arc::new(Window::new(s.clone(), r.start, r.end.wrapping_sub(r.start))?),
            _ => Arc::new(Concat::new(srcs)?),
        };
        Ok((src, *compressed, assembled))
    }

    /// Entry `i`'s bytes as a container hands them to the VFS.
    ///
    /// # Errors
    /// `NotFound` for a bad index.
    pub fn entry_source(&self, i: usize) -> Result<(EntrySource, EntryOrigin), Error> {
        let e = self.entries.get(i).ok_or(Error::NotFound)?;
        if e.kind == EntryKind::Alias
            && let Some(t) = e.alias_of
        {
            let (src, _) = self.entry_source(t)?;
            return Ok((src, EntryOrigin::Alias { entry: t }));
        }
        let (head, plan) = self.reads.get(i).ok_or(Error::NotFound)?;
        let fd = self.header.files.get(*head as usize).ok_or(Error::Internal)?;
        if let Plan::Unreadable(_) = &**plan {
            return Ok((
                EntrySource::Bytes(Arc::new(Unreadable::new(fd.expanded))),
                EntryOrigin::Assembled { parts: Vec::new() },
            ));
        }
        let (src, compressed, parts) = self.stored(i)?;
        let origin = EntryOrigin::Assembled { parts };
        if compressed && self.header.major <= 5 {
            // 10 KiB chunks: a progressive stream (the VFS indexes only the 32 KiB chunks of major 6 and later)
            Ok((
                EntrySource::Stream(StreamSpec {
                    len: fd.expanded,
                    codec: CodecId::IS_CHUNK,
                    factory: Box::new(ChunkStream {
                        input: src,
                        len: fd.expanded,
                        chunk_out: CHUNK_V5,
                    }),
                }),
                origin,
            ))
        } else if compressed {
            Ok((
                EntrySource::Chunked(ChunkedSpec {
                    input: src,
                    len: fd.expanded,
                    chunk_out: is_chunk::CHUNK_OUT as u32,
                    codec: CodecId::IS_CHUNK,
                }),
                origin,
            ))
        } else {
            let len = src.len();
            let w: Source = if len == fd.expanded {
                src
            } else {
                Arc::new(Window::new(src, 0, fd.expanded.min(len))?)
            };
            Ok((EntrySource::Bytes(w), origin))
        }
    }
}

/// A compressed file of the major-5 layout as a progressive stream: `u16le` length + an independent raw-DEFLATE
/// chunk, repeated; every non-final chunk inflates to exactly `chunk_out` bytes.
struct ChunkStream {
    input: Source,
    len: u64,
    chunk_out: u64,
}

impl ProducerFactory for ChunkStream {
    fn build(&mut self, _cx: &dyn DriveCtx) -> Result<Box<dyn Producer>, IoError> {
        Ok(Box::new(ChunkProducer {
            input: self.input.clone(),
            len: self.len,
            chunk_out: self.chunk_out,
            pos: 0,
            produced: 0,
            buf: Vec::new(),
            out: Vec::new(),
        }))
    }
}

struct ChunkProducer {
    input: Source,
    len: u64,
    chunk_out: u64,
    pos: u64,
    produced: u64,
    buf: Vec<u8>,
    out: Vec<u8>,
}

impl Producer for ChunkProducer {
    fn stage(&self) -> &'static str {
        "is.chunk"
    }

    fn final_len(&self) -> u64 {
        self.len
    }

    fn working_set(&self) -> u64 {
        2 * CHUNK + (64 << 10)
    }

    fn produce(
        &mut self,
        out: &mut dyn FnMut(&[u8]) -> Result<(), IoError>,
        cx: &dyn DriveCtx,
    ) -> Result<Produced, IoError> {
        if cx.cancelled() {
            return Err(IoError::Cancelled);
        }
        let total = self.input.len();
        let fail = |pos: u64, produced: u64| IoError::Decode {
            codec: "is-chunk",
            input_offset: pos,
            produced,
        };
        if self.pos >= total {
            return if self.produced == self.len {
                Ok(Produced::Done)
            } else {
                Err(fail(self.pos, self.produced))
            };
        }
        let mut l = [0u8; 2];
        self.input.read_exact_at(self.pos, &mut l)?;
        let n = u64::from(u16::from_le_bytes(l));
        let data = self.pos.saturating_add(2);
        if data.saturating_add(n) > total {
            return Err(fail(self.pos, self.produced));
        }
        self.buf.clear();
        self.buf.resize(usize::try_from(n).unwrap_or(0), 0);
        self.input.read_exact_at(data, &mut self.buf)?;
        self.out.clear();
        let rep = is_chunk::inflate_chunk(&self.buf, &mut self.out).map_err(IoError::from)?;
        let last = data.saturating_add(n) >= total;
        let produced = rep.produced as u64;
        if (!last && produced != self.chunk_out) || self.produced.saturating_add(produced) > self.len {
            return Err(fail(self.pos, self.produced));
        }
        out(&self.out)?;
        self.produced = self.produced.saturating_add(produced);
        self.pos = data.saturating_add(n);
        cx.progress("is.chunk", self.produced, self.len);
        if last {
            if self.produced != self.len {
                return Err(fail(self.pos, self.produced));
            }
            Ok(Produced::Done)
        } else {
            Ok(Produced::More)
        }
    }

    fn restart(&mut self) -> Result<(), IoError> {
        self.pos = 0;
        self.produced = 0;
        Ok(())
    }
}

/// The first volume of `fd`: its own field from major 6, the volume whose index range holds it below.
fn vol_start(h: &Header, fd: &FileDescriptor, vols: &[Option<Volume>]) -> u32 {
    if h.major >= 6 {
        return if fd.volume == 0 { 1 } else { u32::from(fd.volume) };
    }
    vols.iter()
        .enumerate()
        .find_map(|(n, v)| {
            let v = v.as_ref()?;
            (v.header.first_file_index <= fd.index && fd.index <= v.header.last_file_index)
                .then(|| u32::try_from(n).unwrap_or(1))
        })
        .unwrap_or(1)
}

/// How a head descriptor's bytes are read.
fn plan_for(
    h: &Header,
    fd: &FileDescriptor,
    start: &u32,
    vh: &dyn Fn(u32) -> Option<VolumeHeader>,
    diags: &mut Vec<Diagnostic>,
) -> Plan {
    let name = fd.name.as_ref().map_or_else(String::new, |n| String::from(n.display()));
    if fd.flags & FILE_OBFUSCATED != 0 {
        diags.push(codes::IS0007.diag(name));
        return Plan::Unreadable("an obfuscated InstallShield file".into());
    }
    match volume::parts(fd, h.major, *start, h.file_count, vh) {
        Ok(parts) => Plan::Parts {
            parts,
            compressed: fd.flags & FILE_COMPRESSED != 0,
        },
        Err(PartError::MissingVolume(n)) => {
            diags.push(codes::IS0005.diag(format!("{name}: data{n}.cab")));
            Plan::Unreadable(format!("data{n}.cab is missing"))
        }
        Err(PartError::Exhausted { volume }) => {
            diags.push(codes::IS0008.diag(format!("{name}: volume {volume}")));
            Plan::Unreadable(format!(
                "the volume headers do not account for the file (volume {volume})"
            ))
        }
    }
}

// ---- the container and the formats --------------------------------------------------------------------------------

/// An opened InstallShield set.
#[derive(Debug)]
struct IsContainer {
    cab: IsCabinet,
    checks: Vec<Check>,
    missing: Vec<Gap>,
}

impl IsContainer {
    fn new(cab: IsCabinet) -> IsContainer {
        let missing: Vec<Gap> = cab
            .reads
            .iter()
            .filter_map(|(head, plan)| match &**plan {
                Plan::Unreadable(why) => Some(Gap {
                    what: format!("descriptor {head}: {why}").into(),
                }),
                Plan::Parts { .. } => None,
            })
            .collect();
        let mut checks = Vec::new();
        if !missing.is_empty() {
            checks.push(Check::new(CheckKind::ChainToEof, Verdict::Fail));
        }
        IsContainer { cab, checks, missing }
    }
}

impl Container for IsContainer {
    fn entries(&self) -> &[Entry] {
        self.cab.entries()
    }

    fn open_entry(&self, i: usize, _ctx: &OpCtx<'_>) -> Result<(EntrySource, EntryOrigin), Error> {
        self.cab.entry_source(i)
    }

    fn diagnostics(&self) -> &[Diagnostic] {
        self.cab.diagnostics()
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

/// The `installer.isc` set format: `data1.hdr` + `dataN.cab` in one directory (`@is`).
#[derive(Clone, Copy, Debug, Default)]
pub struct IscSetFormat;

impl SetFormat for IscSetFormat {
    fn id(&self) -> FormatId {
        ISC
    }

    fn view(&self) -> &'static str {
        "is"
    }

    fn probe_set(&self, dir: &DirView<'_>, out: &mut Vec<Candidate>) {
        let has = |n: &str| {
            dir.entries
                .iter()
                .any(|e| e.kind == EntryKind::File && e.name.display().eq_ignore_ascii_case(n))
        };
        if has("data1.hdr") {
            let conf = if has("data1.cab") || has("data2.cab") { 90 } else { 70 };
            out.push(Candidate::new(ISC, conf, ProbeFit::Exact).because("data1.hdr beside dataN.cab", None));
        }
    }

    fn open_set(
        &self,
        members: &dyn MemberResolver,
        _c: &Candidate,
        ctx: &OpCtx<'_>,
    ) -> Result<Box<dyn Container>, Error> {
        let hdr = members.find("data1.hdr", MemberScope::SameDir).ok_or(Error::NotFound)?;
        let hsrc = members.open(hdr, ctx)?;
        let hbytes = read_exact(&hsrc, 0, hsrc.len(), HEADER_MAX, "IS header volume", ISC)?;
        let header = Header::parse(&hbytes, ctx.limits)?;
        let referenced = header
            .files
            .iter()
            .map(|f| u32::from(f.volume))
            .max()
            .unwrap_or(1)
            .max(1);
        let mut volumes = Vec::new();
        let mut diags = Vec::new();
        for n in 1..=VOLUMES_MAX {
            let name = format!("data{n}.cab");
            let found = members
                .find(&name, MemberScope::SameDir)
                .or_else(|| members.find(&name, MemberScope::SiblingDirs));
            match found {
                Some(m) => volumes.push((n, members.open(m, ctx)?, Some(m))),
                None if n > referenced => break,
                None => diags.push(codes::SET0001.diag(name)),
            }
        }
        let mut cab = IsCabinet::open(&hbytes, volumes, ctx)?;
        cab.diags.extend(diags);
        Ok(Box::new(IsContainer::new(cab)))
    }
}

/// The `installer.isc-volume` format: one `ISc(` volume on its own. A header volume is parsed and reported;
/// its files need the set (`@is` on the directory), so the node is `Partial`.
#[derive(Clone, Copy, Debug, Default)]
pub struct IscVolumeFormat;

/// A lone volume: no entries, the header's facts in the diagnostics.
#[derive(Debug)]
struct LoneVolume {
    diags: Vec<Diagnostic>,
    header: bool,
}

impl Container for LoneVolume {
    fn entries(&self) -> &[Entry] {
        &[]
    }

    fn open_entry(&self, _i: usize, _ctx: &OpCtx<'_>) -> Result<(EntrySource, EntryOrigin), Error> {
        Err(Error::NotFound)
    }

    fn diagnostics(&self) -> &[Diagnostic] {
        &self.diags
    }

    fn outcome(&self) -> Outcome {
        Outcome::partial(if self.header {
            "set incomplete: the files are listed by the directory's @is view"
        } else {
            "set incomplete: a data volume needs its header volume (data1.hdr)"
        })
    }
}

impl Format for IscVolumeFormat {
    fn id(&self) -> FormatId {
        ISC_VOLUME
    }

    fn role(&self) -> FormatRole {
        FormatRole::Transport
    }

    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
        if common_header(p.head).is_some() {
            out.push(Candidate::new(ISC_VOLUME, 60, ProbeFit::Exact).because("ISc( signature", Some(0..4)));
        }
    }

    fn open(&self, src: &Source, _c: &Candidate, ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        let head = read_upto(src, 0, 64)?;
        let common = common_header(&head).ok_or_else(|| bad(ISC_VOLUME, 0, "ISc( signature"))?;
        let mut diags = Vec::new();
        let is_header = common.cab_descriptor_size != 0;
        if is_header {
            let b = read_exact(src, 0, src.len(), HEADER_MAX, "IS header volume", ISC_VOLUME)?;
            let h = Header::parse(&b, ctx.limits)?;
            diags.push(codes::SET0001.diag(format!(
                "a header volume (major {}, {} files, {} directories) outside its set",
                h.major, h.file_count, h.directory_count
            )));
        } else {
            diags.push(
                codes::SET0001
                    .diag(format!(
                        "a data volume (version {:#010x}) outside its set",
                        common.version
                    ))
                    .at(Span::here(0..20)),
            );
        }
        Ok(Box::new(LoneVolume {
            diags,
            header: is_header,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::dropped_dir;

    #[test]
    fn url_and_absolute_directories_are_dropped() {
        assert!(dropped_dir("http://devapache.installshield.com/NetNirvana/engine700/"));
        assert!(dropped_dir("\\abs"));
        assert!(dropped_dir("C:\\x"));
        assert!(!dropped_dir("validate"));
        assert!(!dropped_dir("XX-00\\0500000"));
    }
}
