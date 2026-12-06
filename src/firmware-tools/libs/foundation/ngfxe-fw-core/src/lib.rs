// SPDX-License-Identifier: MPL-2.0

//! Firmware-tools vocabulary: formats, containers, probes, outcomes, diagnostics, privacy classes.
//!
//! Types and traits, and the bounded reads every reader makes of a source ([`read`]); no parsing, no serde, no host
//! access (everything is read through [`ReadAt`]). `no_std + alloc`.
//!
//! - the registry traits ([`format`]): [`Format`] (probe a node's bytes, open a [`Container`]) and [`SetFormat`]
//!   (recognise a directory of members); [`Probe`], [`Candidate`], [`Entry`], [`EntryOrigin`] and [`EntrySource`]
//!   (random-access bytes, a progressive stream or a chunked stream);
//! - facet kinds ([`facet`]);
//! - the four result channels: [`Outcome`] and [`Integrity`] per node, [`Error`] per operation, [`Diagnostic`] per
//!   finding (stable codes in [`diag::codes`]);
//! - privacy classes ([`privacy`]) and the redaction types [`Sensitive`] and [`KeyMaterial`];
//! - the operation context [`OpCtx`] and its [`Limits`];
//! - bounded reads ([`read`]), one copy for every format crate;
//! - the TIKU header's layout ([`tiku`]), shared by the cipher and the image facts;
//! - the shared vocabulary ([`vocab`]): image platforms, [`Generation`], [`FamilySlug`], byte order, cipher ids.
//!
//! No enum here is `#[non_exhaustive]`, so a new variant fails to build wherever a `match` does not handle it. Two
//! variant-list macros, each proven complete here, are exported for the facade's protocol mapping (`ngfxe-fw-facade`'s
//! `rpc`): `outcome_variants!` and `facet_kind_variants!`.
//!
//! Containers report no identity facts (the tools' identity is the facade's `identify` and the census's probes) and
//! never learn node ids: where a type needs one (a [`Span`] in a [`Diagnostic`]) a container writes
//! [`NodeId::SELF`], and the VFS rewrites it to the reporting node.

#![no_std]
#![warn(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    clippy::alloc_instead_of_core
)]
#![deny(
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects
)]

extern crate alloc;

pub mod ctx;
pub mod diag;
pub mod entry;
pub mod error;
pub mod facet;
pub mod format;
pub mod format_id;
pub mod integrity;
pub mod limits;
pub mod node;
pub mod outcome;
pub mod privacy;
pub mod read;
pub mod tiku;
pub mod vocab;

pub use ctx::{Cancel, DiagSink, KeyProvider, KeySubject, OpCtx, Progress, Stage};
pub use diag::{DiagCode, Diagnostic, Severity, Span};
pub use entry::{
    ChunkedSpec, Entry, EntryKind, EntryOrigin, EntrySource, MemberId, Name, NameEnc, PartRef, Produced, Producer,
    ProducerFactory, StreamSpec,
};
pub use error::{Error, FormatErrorKind, StatusCode};
pub use facet::{FacetKind, FacetSet};
pub use format::{
    Candidate, Container, DirEntryView, DirView, EvidenceItem, Format, FormatRole, MemberResolver, MemberScope, Probe,
    ProbeFit, SetFormat, SiblingInfo, SiblingLookup, ViewContent, ViewDesc,
};
pub use format_id::FormatId;
pub use integrity::{Check, CheckKind, Integrity, IntegrityState, Verdict, aggregate_integrity};
pub use limits::Limits;
pub use ngfxe_bytes::{IoError, MaybeSend, MaybeSendSync, ReadAt, Source};
/// A program's identity: the SHA-256 of its bytes as an image holds them (`ngfxe-digest`'s, shared by both tracks).
pub use ngfxe_digest::CodeId;
pub use node::NodeId;
pub use outcome::{Gap, Guard, KeyMethod, KeyState, Outcome};
pub use privacy::{KeyMaterial, Privacy, PrivacyPolicy, Sensitive};
pub use vocab::{CipherId, CodecId, Endian, FamilySlug, Generation, ImagePlatform, XformId};
