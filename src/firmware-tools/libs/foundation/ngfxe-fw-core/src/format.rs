// SPDX-License-Identifier: MPL-2.0

//! The registry traits: [`Format`], [`SetFormat`] and [`Container`]. The registry itself (explicit, ordered, no
//! distributed slices) and its execution live in the VFS; each family crate exports its handlers and the facade
//! assembles them from enabled features.
//!
//! Rules every handler follows: magic and structure first, names are hints only; a probe sees at most 64 KiB of head
//! and tail, and a truncated prefix yields [`ProbeFit::Truncated`], never "not this format"; an unknown record type is
//! an error with its offset, never a byte scan; probes are unconditional and only `open` sits behind a feature (a
//! compiled-out format opens to `Unsupported{missing_feature}`).

use alloc::borrow::Cow;
use alloc::boxed::Box;
use alloc::vec::Vec;
use core::ops::Range;

use crate::ctx::OpCtx;
use crate::diag::Diagnostic;
use crate::entry::{Entry, MemberId};
use crate::entry::{EntryOrigin, EntrySource, Name};
use crate::error::Error;
use crate::facet::FacetSet;
use crate::format_id::FormatId;
use crate::integrity::Check;
use crate::node::NodeId;
use crate::outcome::Outcome;
use ngfxe_bytes::{MaybeSendSync, Source};

/// A sibling of the probed node, answered without opening anything.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SiblingInfo {
    /// Its length.
    pub len: u64,
    /// Its first bytes (at most 4 KiB).
    pub head: Vec<u8>,
}

/// Answers "is `data2.cab` next to this `data1.hdr`?".
pub trait SiblingLookup {
    /// The sibling named `name` (case-insensitive), if any.
    fn sibling(&self, name: &str) -> Option<SiblingInfo>;
}

/// A node without siblings.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoSiblings;

impl SiblingLookup for NoSiblings {
    fn sibling(&self, _name: &str) -> Option<SiblingInfo> {
        None
    }
}

/// What a probe sees.
pub struct Probe<'a> {
    /// The first 64 KiB (or the whole node if shorter).
    pub head: &'a [u8],
    /// The last 64 KiB when the source is random-access or complete; empty otherwise.
    pub tail: &'a [u8],
    /// The node's length.
    pub len: u64,
    /// The name, a hint only.
    pub name: Option<&'a str>,
    /// The parent's format.
    pub parent: Option<FormatId>,
    /// The siblings.
    pub siblings: &'a dyn SiblingLookup,
}

impl core::fmt::Debug for Probe<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Probe")
            .field("head_len", &self.head.len())
            .field("tail_len", &self.tail.len())
            .field("len", &self.len)
            .field("name", &self.name)
            .field("parent", &self.parent)
            .finish_non_exhaustive()
    }
}

impl<'a> Probe<'a> {
    /// The bytes a probe reads the node's end from: its tail, or its head when the head is the whole node. `None` for
    /// a node with neither (a member decoded from a stream, whose tail the VFS does not read ahead).
    #[must_use]
    pub fn tail_or_whole(&self) -> Option<&'a [u8]> {
        if !self.tail.is_empty() {
            Some(self.tail)
        } else if u64::try_from(self.head.len()).is_ok_and(|n| n >= self.len) {
            Some(self.head)
        } else {
            None
        }
    }
}

/// How well a candidate fits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ProbeFit {
    /// The structure checks out as far as the probe can see.
    Exact,
    /// A weaker match (e.g. a local zip header without its trailer).
    Plausible,
    /// The prefix matches but the input is cut short.
    Truncated,
}

/// One piece of probe evidence (public text, optional range of the probed bytes).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvidenceItem {
    /// What was seen.
    pub what: Cow<'static, str>,
    /// Where.
    pub at: Option<Range<u64>>,
}

/// The confidence a candidate needs to be opened without being forced: a weaker one is listed, never opened. The
/// weakest claims that still open sit on it (a bare `MZ`, a Phoenix header whose token walk does not land).
pub const OPEN_THRESHOLD: u8 = 40;

/// The two best candidates are ambiguous when their confidences differ by less than this (`REG0001`); both stay
/// selectable, and the better ranked is opened first.
pub const AMBIGUITY_WINDOW: u8 = 10;

/// A ranked interpretation of a node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    /// The format.
    pub format: FormatId,
    /// 0..=100, compared across every family's probes, so each probe keeps to one rough scale: about 90 when the
    /// structure validates as far as the probe sees, about 80 for a magic number with structure behind it, about 60
    /// for a magic number alone, and [`OPEN_THRESHOLD`] or less for a weaker or cut-short claim. Candidates rank by
    /// it first (then the format's priority, then registration order); two within [`AMBIGUITY_WINDOW`] are flagged.
    pub confidence: u8,
    /// Where the format starts in the node (usually 0).
    pub at: u64,
    /// How well it fits.
    pub fit: ProbeFit,
    /// Why.
    pub evidence: Vec<EvidenceItem>,
}

impl Candidate {
    /// A candidate at offset 0 with no evidence.
    #[must_use]
    pub fn new(format: FormatId, confidence: u8, fit: ProbeFit) -> Self {
        Candidate {
            format,
            confidence: confidence.min(100),
            at: 0,
            fit,
            evidence: Vec::new(),
        }
    }

    /// Adds evidence.
    #[must_use]
    pub fn because(mut self, what: impl Into<Cow<'static, str>>, at: Option<Range<u64>>) -> Self {
        self.evidence.push(EvidenceItem { what: what.into(), at });
        self
    }
}

/// Whether a format carries other files (transport) or is a payload: a walk for a package's files descends a
/// transport and never a payload, so a name inside a flash file is never taken for a member.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FormatRole {
    /// Launchers, SFX, archives (the Internet Archive's upload database among them), cabinets, InstallShield sets,
    /// `.dpc`, NFP.
    Transport,
    /// Phoenix flash files, PPM/UCP, INIs, media, everything else.
    Payload,
}

/// Recognises one node's bytes and opens a [`Container`].
pub trait Format: MaybeSendSync + 'static {
    /// The id.
    fn id(&self) -> FormatId;
    /// The deterministic tie-break among equal confidences (higher first).
    fn priority(&self) -> i16 {
        0
    }
    /// Transport or payload.
    fn role(&self) -> FormatRole {
        FormatRole::Payload
    }
    /// Cheap and prefix-only; may emit several candidates.
    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>);
    /// Full validation; the container.
    ///
    /// # Errors
    /// `Error::Format` (with an offset) when the structure does not validate; `Unsupported` when compiled out.
    fn open(&self, src: &Source, c: &Candidate, ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error>;
}

/// The entries of a directory-like node, as a set format sees them (no node is created for probing).
#[derive(Clone, Copy, Debug)]
pub struct DirView<'a> {
    /// The directory node.
    pub node: NodeId,
    /// Its entries.
    pub entries: &'a [DirEntryView],
}

/// One entry of a [`DirView`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirEntryView {
    /// The name (a path relative to the directory, `/`-separated).
    pub name: Name,
    /// File, directory or alias.
    pub kind: crate::entry::EntryKind,
    /// Its length, when known.
    pub len: u64,
    /// Its index in the directory's container.
    pub index: u32,
}

/// Where a member resolver searches.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MemberScope {
    /// The directory itself.
    SameDir,
    /// The directories next to it (`Disk2\…`, sibling `DiskN\` members).
    SiblingDirs,
    /// The enclosing package.
    ParentArchive,
}

/// Finds and opens the members of a set, case-insensitively and deterministically.
pub trait MemberResolver {
    /// The member named `name`.
    fn find(&self, name: &str, scope: MemberScope) -> Option<MemberId>;
    /// The members matching `pattern` (`*` and `?` wildcards), in container order.
    fn list(&self, pattern: &str, scope: MemberScope) -> Vec<MemberId>;
    /// A member's name.
    fn name(&self, m: MemberId) -> Option<Name>;
    /// A member's bytes.
    ///
    /// # Errors
    /// When the member cannot be read.
    fn open(&self, m: MemberId, ctx: &OpCtx<'_>) -> Result<Source, Error>;
}

/// Recognises a directory of members and opens a multi-source container: InstallShield sets, multi-disk members,
/// Symbian core + variant merges, die assembly.
pub trait SetFormat: MaybeSendSync + 'static {
    /// The id.
    fn id(&self) -> FormatId;
    /// The view name a match adds (`is` for `@is`).
    fn view(&self) -> &'static str;
    /// Probes the directory's entries.
    fn probe_set(&self, dir: &DirView<'_>, out: &mut Vec<Candidate>);
    /// Opens the set through a resolver bound to the directory.
    ///
    /// # Errors
    /// As [`Format::open`].
    fn open_set(
        &self,
        members: &dyn MemberResolver,
        c: &Candidate,
        ctx: &OpCtx<'_>,
    ) -> Result<Box<dyn Container>, Error>;
}

/// A container view descriptor: a synthetic child (`@overlay`, `@flash:cpu`, `@records`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ViewDesc {
    /// The view name without `@` (`flash`).
    pub name: &'static str,
    /// The argument (`cpu`), when the view takes one.
    pub arg: Option<Cow<'static, str>>,
    /// The facet kinds the view offers.
    pub facets: FacetSet,
}

/// What a container view yields: bytes, a container of its own, or both (a flash space is bytes with further
/// views such as `@window`).
pub struct ViewContent {
    /// The bytes, when the view has any.
    pub source: Option<EntrySource>,
    /// Provenance relative to the container's source.
    pub origin: EntryOrigin,
    /// The view's own container, when it has children or views.
    pub container: Option<Box<dyn Container>>,
}

/// An opened node: entries, views, checks, diagnostics and an outcome.
pub trait Container: MaybeSendSync {
    /// The entries, in container order (an entry may alias another).
    fn entries(&self) -> &[Entry];
    /// Entry `i`'s bytes and provenance.
    ///
    /// # Errors
    /// When the entry cannot be read (a missing volume, a bad descriptor).
    fn open_entry(&self, i: usize, ctx: &OpCtx<'_>) -> Result<(EntrySource, EntryOrigin), Error>;
    /// The whole of shared stream `stream`, which [`EntrySource::Shared`] entries and views are windows of (the
    /// decoded MSZIP folder, the `.dpc` LZMA stream). The VFS asks once per opened
    /// container and materialises the answer, so every member of a solid stream shares one decode. The answer is
    /// never itself `Shared`.
    ///
    /// # Errors
    /// `Unsupported` by default; when the stream cannot be described (a codec compiled out, a bad index).
    fn shared_stream(&self, stream: u32, ctx: &OpCtx<'_>) -> Result<EntrySource, Error> {
        let _ = (stream, ctx);
        Err(Error::unsupported(None, "this container has no shared streams"))
    }
    /// Diagnostics found while opening (spans use `NodeId::SELF`).
    fn diagnostics(&self) -> &[Diagnostic] {
        &[]
    }
    /// The checks behind the node's integrity.
    fn checks(&self) -> &[Check] {
        &[]
    }
    /// The synthetic views, in a fixed order.
    fn views(&self) -> &[ViewDesc] {
        &[]
    }
    /// Opens view `i` of [`Container::views`] with `arg`.
    ///
    /// # Errors
    /// `Unsupported` by default; when the view cannot be built.
    fn open_view(&self, i: usize, arg: Option<&str>, ctx: &OpCtx<'_>) -> Result<ViewContent, Error> {
        let _ = (i, arg, ctx);
        Err(Error::unsupported(None, "this container has no views"))
    }
    /// How much of the node's format is understood.
    fn outcome(&self) -> Outcome {
        Outcome::Supported
    }
}

#[cfg(test)]
mod tests {
    use super::{AMBIGUITY_WINDOW, Candidate, NoSiblings, Probe, ProbeFit};
    use crate::FormatId;
    use crate::diag::codes;

    #[test]
    fn candidates_clamp_confidence() {
        let c = Candidate::new(FormatId::new("archive.zip"), 250, ProbeFit::Exact).because("PK", Some(0..2));
        assert_eq!(c.confidence, 100);
        assert_eq!(c.evidence.len(), 1);
    }

    #[test]
    fn a_probe_reads_the_end_from_its_tail_or_a_whole_head() {
        let probe = |head: &'static [u8], tail: &'static [u8], len: u64| Probe {
            head,
            tail,
            len,
            name: None,
            parent: None,
            siblings: &NoSiblings,
        };
        assert_eq!(probe(b"head", b"tail", 100).tail_or_whole(), Some(&b"tail"[..]));
        assert_eq!(probe(b"whole", b"", 5).tail_or_whole(), Some(&b"whole"[..]));
        assert_eq!(probe(b"head", b"", 100).tail_or_whole(), None);
    }

    /// The ambiguity code's words name the window it is raised for.
    #[test]
    fn the_ambiguity_code_names_its_window() {
        let words = alloc::format!("within {AMBIGUITY_WINDOW} confidence points");
        assert!(codes::REG0001.summary.contains(&words), "{}", codes::REG0001.summary);
    }
}
