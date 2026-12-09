// SPDX-License-Identifier: MPL-2.0

//! The tools' serialised forms: DTOs, schemas and events for engine requests and answers, the identify record and the
//! studio.
//!
//! The facade's dispatcher (`ngfxe_fw_facade::rpc`) converts `ngfxe-fw-core`'s serde-free types into them; the studio
//! speaks them natively and in its web worker. The command line prints the identify record as is, and its other JSON
//! is its own. A new variant or optional field is additive (`ngfxe.fw.request/1` keeps its major).
//!
//! The lifecycle rule: for each request id the engine emits zero or more [`Event`]s, then exactly one
//! [`Terminal`], then nothing. Cancellation is a control of the transport, not a request; a cancelled request still
//! ends with its terminal ([`Status::Cancelled`], or its result when it finished first).
//!
//! Addressing: every request names its node by the canonical VFS path (`ngfxe-fw-vfs`'s `NodePath`) as a string;
//! node ids never cross a process or worker boundary, so a worker restart, a job hand-off and a deep link re-send a
//! path.
//!
//! Bytes travel out of band: a [`Reply`] carries its bytes beside the JSON (in process natively, as transferred
//! `ArrayBuffer`s from the web worker), never as JSON numbers or base64.
//!
//! Privacy: each field's documentation says its class (paths and names private, a root being a host path; structure,
//! sizes, offsets, versions, hashes and diagnostics public). A class is a label, for what a log may say and a row's chip: the
//! engine answers a file's own bytes and names whole. A key or a password a person gives the tools is in no form here.
//!
//! | module | what |
//! |---|---|
//! | [`request`] | [`ReqId`], [`ByteRange`], [`Page`], [`RootSpec`], [`Request`] and its [`RequestEnvelope`] |
//! | [`node`] | [`NodeRecord`] and the node's four channels as DTOs: format, [`OutcomeDto`], [`IntegrityDto`], [`DiagnosticDto`] |
//! | [`identify`] | [`IdentifyRecord`]: one record of `ngfxe-fw identify --json` (`ngfxe.fw.identify/1`); a pack's facts, [`PackFacts`] |
//! | [`die`] | [`DieReport`]: a die's map (MCU, hole, window, PMM, free space) and the die checks |
//! | [`phone`] | a phone's flash image: [`PhoneFiles`], the files its stores hold; [`PhoneRecords`], its permanent memory |
//! | [`frame`] | [`Body`], [`Reply`], [`Terminal`], [`ErrorDoc`], [`Event`], [`Capabilities`]; [`Answer`]: a terminal with its bytes |
//! | [`studio`] | the firmware studio's protocol (`ngfxe.fw.studio/1`): the page's commands, the core's events |
//! | `typescript` | (feature `ts`) the studio protocol's TypeScript, which `cargo xtask gen ts` writes |

// `no_std` but for the TypeScript generator (feature `ts`: ts-rs's derive names `std`), which only xtask builds
#![cfg_attr(not(feature = "ts"), no_std)]
#![warn(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    clippy::alloc_instead_of_core
)]

extern crate alloc;

pub mod die;
pub mod frame;
pub mod identify;
pub mod node;
pub mod phone;
pub mod request;
pub mod studio;
#[cfg(feature = "ts")]
pub mod typescript;

pub use die::{DieCheckDto, DieRegion, DieReport, FmSummary, PmmSummary, RegionKind, WindowSummary};
pub use frame::{Answer, Body, Capabilities, ErrorDoc, Event, ExportBody, Listing, ReadBody, Reply, Status, Terminal};
pub use identify::{
    ChecksumFacts, EntryFacts, FactTexts, IdentifyRecord, IdentityFacts, LanguageFacts, McuFacts, PackFacts,
    PhoenixFacts,
};
pub use node::{
    CheckDto, DiagnosticDto, EvidenceDto, FacetDto, FitDto, FormatDto, GapDto, IntegrityDto, IntegrityStateDto,
    NodeInfoDto, NodeKindDto, NodeRecord, OriginDto, OriginKindDto, OutcomeDto, PrivacyDto, SeverityDto, SpanDto,
    VerdictDto,
};
pub use phone::{
    Change, ComparedFile, ComparedRecord, HexSpan, PhoneCompare, PhoneFile, PhoneFiles, PhoneMark, PhonePage,
    PhoneRecord, PhoneRecords, PhoneStore, PhoneStoreFacts, RecordState, RecordUse, SpanFile, SpanKind, Structure,
};
pub use request::{ByteRange, Lane, Page, ReqId, Request, RequestEnvelope, RootSpec};

/// The schema ids (`ngfxe.fw.<name>/<major>`) a program writes by name. A reply's body carries its own: the
/// `serde(rename)` literals of [`Body`]'s variants; the studio's is [`studio::STUDIO_SCHEMA`].
pub mod schema {
    /// A request envelope.
    pub const REQUEST: &str = "ngfxe.fw.request/1";
}
