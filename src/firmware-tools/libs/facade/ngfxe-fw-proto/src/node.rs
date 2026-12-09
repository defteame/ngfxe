// SPDX-License-Identifier: MPL-2.0

//! A node and its four result channels as DTOs: its format with the evidence, its one [`OutcomeDto`], its
//! [`IntegrityDto`] with the checks behind it, and the [`DiagnosticDto`]s its interpretation emitted. The facade's
//! conversions from `ngfxe-fw-core`'s types are total over its variant lists.

use alloc::string::String;
use alloc::vec::Vec;

use serde::{Deserialize, Serialize};

use crate::request::ByteRange;

/// A privacy class, ordered public < private < unit data < secret.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "kebab-case")]
pub enum PrivacyDto {
    /// Public: structure, sizes, offsets, versions, product types, hashes, diagnostics.
    Public,
    /// Firmware: payload bytes, host paths. Shown locally; exported only on an explicit extract.
    #[default]
    Private,
    /// Unit and provisioning data: IMEI, PM payloads, calibration, a person's files. The studio's tree marks them.
    UnitData,
    /// Credentials given to the tools. Never displayed, serialised or exported.
    Secret,
}

impl PrivacyDto {
    /// Its name: `public`, `private`, `unit data` or `secret`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            PrivacyDto::Public => "public",
            PrivacyDto::Private => "private",
            PrivacyDto::UnitData => "unit data",
            PrivacyDto::Secret => "secret",
        }
    }
}

/// What created a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum NodeKindDto {
    /// An opened file or directory tree.
    Root,
    /// A container's entry.
    Entry,
    /// A synthetic child: a container view or a set view.
    View,
    /// Another entry's bytes under another name.
    Alias,
}

/// How a node's bytes were made.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum OriginKindDto {
    /// An opened source.
    Root,
    /// A window of its parent's bytes, at an offset.
    Window,
    /// Its parent's bytes decoded (not byte-mappable).
    Decoded,
    /// Its parent's bytes transformed, at the same offsets.
    Transformed,
    /// Assembled from parts.
    Assembled,
    /// Another node's bytes under another name.
    Alias,
    /// No bytes of its own (a directory, a set view).
    #[default]
    None,
}

/// Where a node's bytes come from.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct OriginDto {
    /// How they were made.
    pub kind: OriginKindDto,
    /// The node whose bytes hold these (private).
    pub parent: Option<String>,
    /// The offset in them, for a window.
    pub offset: Option<u64>,
    /// The codec or transform (public).
    pub via: Option<String>,
}

/// One piece of probe evidence (public).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct EvidenceDto {
    /// What was seen.
    pub what: String,
    /// Where in the probed bytes.
    pub at: Option<ByteRange>,
}

/// How well an interpretation fits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum FitDto {
    /// The structure checks out as far as the probe can see.
    Exact,
    /// A weaker match.
    Plausible,
    /// The prefix matches but the input is cut short.
    Truncated,
}

/// The chosen interpretation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct FormatDto {
    /// The format id (`phoenix.a2`, `installer.pe`, …).
    pub id: String,
    /// 0..=100.
    pub confidence: u8,
    /// How well it fits.
    pub fit: FitDto,
    /// Where the format starts in the node.
    pub at: u64,
    /// Why.
    pub evidence: Vec<EvidenceDto>,
}

/// A named gap of a partial result (public).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct GapDto {
    /// What is missing.
    pub what: String,
}

/// How much of a node's format is understood: exactly one per node, never "plausible success".
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum OutcomeDto {
    /// Fully understood for the node's role.
    Supported,
    /// Usable, with named gaps.
    Partial {
        /// The gaps.
        missing: Vec<GapDto>,
    },
    /// Ciphertext.
    Encrypted {
        /// The cipher (none: unknown).
        cipher: Option<String>,
        /// The key's state (`required`, `recovered:anchor4`, …), never a key.
        key: String,
        /// The encrypted ranges.
        ranges: Vec<ByteRange>,
    },
    /// Recognised, handler missing or compiled out.
    Unsupported {
        /// What.
        what: String,
        /// The Cargo feature that would enable it.
        missing_feature: Option<String>,
    },
    /// No rule identified the bytes. (`ngfxe-fw-core` keeps the first bytes it saw; they are the input's own, private,
    /// and not carried here.)
    Unknown,
    /// A structural guard refused an interpretation.
    Rejected {
        /// The guard.
        guard: String,
    },
}

impl OutcomeDto {
    /// The variant's name, as `ngfxe-fw-core` names it (`Supported`, `Partial`, …).
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            OutcomeDto::Supported => "Supported",
            OutcomeDto::Partial { .. } => "Partial",
            OutcomeDto::Encrypted { .. } => "Encrypted",
            OutcomeDto::Unsupported { .. } => "Unsupported",
            OutcomeDto::Unknown => "Unknown",
            OutcomeDto::Rejected { .. } => "Rejected",
        }
    }

    /// The badge the tools' listings show (`S`, `P`, `E`, `U`, `?`, `R`).
    #[must_use]
    pub const fn badge(&self) -> &'static str {
        match self {
            OutcomeDto::Supported => "S",
            OutcomeDto::Partial { .. } => "P",
            OutcomeDto::Encrypted { .. } => "E",
            OutcomeDto::Unsupported { .. } => "U",
            OutcomeDto::Unknown => "?",
            OutcomeDto::Rejected { .. } => "R",
        }
    }
}

/// A check's verdict.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "kebab-case")]
pub enum VerdictDto {
    /// It holds.
    Pass,
    /// It fails.
    Fail,
    /// It does not apply.
    NotApplicable,
    /// The rule is unknown or cannot be evaluated (a verdict, not a failure).
    Unverifiable,
}

impl VerdictDto {
    /// A short text: `pass`, `FAIL`, `n/a`, `unverifiable`.
    #[must_use]
    pub const fn text(self) -> &'static str {
        match self {
            VerdictDto::Pass => "pass",
            VerdictDto::Fail => "FAIL",
            VerdictDto::NotApplicable => "n/a",
            VerdictDto::Unverifiable => "unverifiable",
        }
    }
}

/// A range of a node's bytes (private path, public range).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SpanDto {
    /// The node.
    pub path: String,
    /// The range of its bytes.
    pub range: ByteRange,
}

/// One integrity check.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct CheckDto {
    /// The check's name in the catalogue (`McuChecksum`, `IsMd5`, …).
    pub kind: String,
    /// Its verdict.
    pub verdict: VerdictDto,
    /// Where.
    pub span: Option<SpanDto>,
}

/// A node's integrity state, best first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum IntegrityStateDto {
    /// Every applicable check passed (and at least one exists).
    Intact,
    /// No check exists for this node.
    Unverified,
    /// Intact members were still yielded from a truncated or damaged input.
    Salvaged,
    /// A strong whole-object check failed, the bytes complete.
    Mismatch,
    /// The container or record chain ends short.
    Truncated,
    /// A localised corruption with intact bytes around it.
    Damaged,
}

impl IntegrityStateDto {
    /// Every state, best first.
    pub const ALL: [IntegrityStateDto; 6] = [
        IntegrityStateDto::Intact,
        IntegrityStateDto::Unverified,
        IntegrityStateDto::Salvaged,
        IntegrityStateDto::Mismatch,
        IntegrityStateDto::Truncated,
        IntegrityStateDto::Damaged,
    ];

    /// Its word on the wire (`intact`, `unverified`, …).
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            IntegrityStateDto::Intact => "intact",
            IntegrityStateDto::Unverified => "unverified",
            IntegrityStateDto::Salvaged => "salvaged",
            IntegrityStateDto::Mismatch => "mismatch",
            IntegrityStateDto::Truncated => "truncated",
            IntegrityStateDto::Damaged => "damaged",
        }
    }

    /// The badge the tools' listings show: `.` intact, `~` unverified, `SV` salvaged, `!` mismatch, `T` truncated, `D`
    /// damaged.
    #[must_use]
    pub const fn badge(self) -> &'static str {
        match self {
            IntegrityStateDto::Intact => ".",
            IntegrityStateDto::Unverified => "~",
            IntegrityStateDto::Salvaged => "SV",
            IntegrityStateDto::Mismatch => "!",
            IntegrityStateDto::Truncated => "T",
            IntegrityStateDto::Damaged => "D",
        }
    }
}

/// A node's integrity: the aggregate and the checks behind it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct IntegrityDto {
    /// The aggregate.
    pub state: IntegrityStateDto,
    /// The checks.
    pub checks: Vec<CheckDto>,
}

/// How bad a diagnostic is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum SeverityDto {
    /// Something asked for could not be done for this node.
    Error,
    /// An integrity failure or a format quirk.
    Warning,
    /// A normalisation or a choice that was made.
    Info,
    /// Context.
    Note,
}

/// A diagnostic (public only).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct DiagnosticDto {
    /// How bad.
    pub severity: SeverityDto,
    /// The stable code (`FLS0102`).
    pub code: String,
    /// What.
    pub message: String,
    /// The node it concerns (private).
    pub path: Option<String>,
    /// The range of that node's bytes.
    pub range: Option<ByteRange>,
    /// Notes.
    #[serde(default)]
    pub notes: Vec<String>,
}

/// A capability a node offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "kebab-case")]
pub enum FacetDto {
    /// Its bytes (every node).
    Bytes,
    /// Children.
    Tree,
    /// An address space.
    AddressSpace,
}

/// A node's interpretation: what [`crate::Request::Info`] forces.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct NodeInfoDto {
    /// The chosen interpretation.
    pub format: Option<FormatDto>,
    /// Its outcome.
    pub outcome: OutcomeDto,
    /// Its integrity.
    pub integrity: IntegrityDto,
    /// What it can offer.
    pub facets: Vec<FacetDto>,
    /// Its children in total (views, then entries); counted by [`crate::Request::Info`] only (a listing never
    /// resolves a child's set views).
    pub children: Option<u64>,
    /// Its effective class (never below the record's).
    pub privacy: PrivacyDto,
}

/// One node (`ngfxe.fw.record/1`, kind `node`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct NodeRecord {
    /// Its canonical VFS path (private).
    pub path: String,
    /// Its display name (private).
    pub name: String,
    /// What created it.
    pub kind: NodeKindDto,
    /// Its length in bytes (none: a directory or a set view, which has no bytes).
    pub size: Option<u64>,
    /// Its class from provenance.
    pub privacy: PrivacyDto,
    /// Where its bytes come from.
    pub origin: OriginDto,
    /// Format descents from its root.
    pub depth: u32,
    /// Its interpretation, when it has been forced ([`crate::Request::Info`] always forces it; a listing reports it
    /// only when an earlier request did).
    pub info: Option<NodeInfoDto>,
}
