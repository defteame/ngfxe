// SPDX-License-Identifier: MPL-2.0

//! What comes back: per request, zero or more [`Event`]s, then exactly one [`Terminal`]: a [`Reply`] carrying a
//! [`Body`] (its `schema` names it) and the diagnostics the request's work emitted, or an [`ErrorDoc`]. Each transport
//! decides how they cross a boundary (the studio's engine tags them beside the request's id and the transferred
//! buffers, `ngfxe-fw-studio`'s `backend`).

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use serde::{Deserialize, Serialize};

use crate::die::DieReport;
use crate::identify::IdentifyRecord;
use crate::node::{DiagnosticDto, NodeRecord};
use crate::phone::{PhoneCompare, PhoneFiles, PhoneRecords, Structure};
use crate::request::ByteRange;

/// What the core behind a transport offers (`ngfxe.fw.capabilities/1`, public).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Capabilities {
    /// The request schema it takes ([`crate::schema::REQUEST`]).
    pub protocol: String,
    /// The core's version.
    pub version: String,
    /// The format ids its registry knows.
    pub formats: Vec<String>,
    /// The knowledge base's digest, hex.
    pub kb_digest: String,
    /// The largest [`crate::Request::Read`] it answers, bytes.
    pub max_read: u64,
}

/// A page of a node's children (`ngfxe.fw.ls/1`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listing {
    /// The node listed (private).
    pub path: String,
    /// Its children in total.
    pub total: u64,
    /// The position of the first record.
    pub offset: u64,
    /// The page's children.
    pub records: Vec<NodeRecord>,
}

/// A range of a node's bytes (`ngfxe.fw.read/1`); the bytes are the reply's first attachment.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadBody {
    /// The node (private).
    pub path: String,
    /// The range read (clamped to the node and to `max_read`).
    pub range: ByteRange,
    /// The node's length.
    pub size: u64,
    /// Never-written ranges inside it (a hole is not a written `0xFF`).
    pub holes: Vec<ByteRange>,
}

/// A node's bytes whole, for a file (`ngfxe.fw.export/1`); the bytes are the reply's first attachment.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportBody {
    /// The node (private).
    pub path: String,
    /// The range exported.
    pub range: ByteRange,
    /// A file name for it (the node's name, made safe; private).
    pub name: String,
    /// The time the phone gave it, for a file of a phone's flash image (`2004-12-07T18:03:00`, in the phone's own clock).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time: Option<String>,
    /// The SHA-256 of the bytes, hex.
    pub sha256: String,
}

/// A terminal's body; `schema` names it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "schema")]
pub enum Body {
    /// [`crate::Request::Capabilities`].
    #[serde(rename = "ngfxe.fw.capabilities/1")]
    Capabilities(Capabilities),
    /// [`crate::Request::Open`], [`crate::Request::Info`].
    #[serde(rename = "ngfxe.fw.record/1")]
    Node(Box<NodeRecord>),
    /// [`crate::Request::Children`].
    #[serde(rename = "ngfxe.fw.ls/1")]
    Listing(Listing),
    /// [`crate::Request::Read`].
    #[serde(rename = "ngfxe.fw.read/1")]
    Read(ReadBody),
    /// [`crate::Request::Identify`].
    #[serde(rename = "ngfxe.fw.identify/1")]
    Identify(Box<IdentifyRecord>),
    /// [`crate::Request::Die`].
    #[serde(rename = "ngfxe.fw.die-map/1")]
    Die(Box<DieReport>),
    /// [`crate::Request::Files`].
    #[serde(rename = "ngfxe.fw.phone-files/1")]
    Files(Box<PhoneFiles>),
    /// [`crate::Request::Records`].
    #[serde(rename = "ngfxe.fw.phone-records/1")]
    Records(Box<PhoneRecords>),
    /// [`crate::Request::Structure`].
    #[serde(rename = "ngfxe.fw.structure/1")]
    Structure(Structure),
    /// [`crate::Request::Compare`].
    #[serde(rename = "ngfxe.fw.phone-compare/1")]
    Compare(Box<PhoneCompare>),
    /// [`crate::Request::Export`], [`crate::Request::SaveAll`].
    #[serde(rename = "ngfxe.fw.export/1")]
    Export(ExportBody),
    /// [`crate::Request::Close`].
    #[serde(rename = "ngfxe.fw.ack/1")]
    Ack,
}

/// A request's result.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reply {
    /// The body.
    pub body: Body,
    /// What the request's work emitted (public), in order.
    #[serde(default)]
    pub diagnostics: Vec<DiagnosticDto>,
}

/// Why a request failed (the status codes of `ngfxe-fw-core`'s `Error::status`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// A caller mistake (a malformed path, a range out of the node).
    InvalidArg,
    /// Out of memory.
    NoMem,
    /// The host's I/O.
    Io,
    /// Malformed input.
    Format,
    /// Recognised, not supported.
    Unsupported,
    /// Compiled out.
    FeatureDisabled,
    /// A guard refused.
    Rejected,
    /// A check failed.
    Mismatch,
    /// Encrypted.
    Encrypted,
    /// A key is required.
    KeyRequired,
    /// No such node.
    NotFound,
    /// A limit was reached.
    Limit,
    /// Cancelled.
    Cancelled,
    /// A state error.
    State,
    /// A broken invariant.
    Internal,
}

/// Why a request did not produce what was asked (`ngfxe.fw.error/1`, public).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ErrorDoc {
    /// The status.
    pub status: Status,
    /// What (public).
    pub message: String,
    /// The node it concerns (private).
    #[serde(default)]
    pub path: Option<String>,
    /// What the request's work emitted before it failed (public).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub diagnostics: Vec<DiagnosticDto>,
}

impl ErrorDoc {
    /// An error of `status` saying `message`.
    #[must_use]
    pub fn new(status: Status, message: impl Into<String>) -> ErrorDoc {
        ErrorDoc {
            status,
            message: message.into(),
            path: None,
            diagnostics: Vec::new(),
        }
    }

    /// The cancelled terminal's document.
    #[must_use]
    pub fn cancelled() -> ErrorDoc {
        ErrorDoc::new(Status::Cancelled, "cancelled")
    }
}

/// A request's one terminal.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Terminal {
    /// Done.
    Ok(Reply),
    /// Failed or cancelled.
    Err(ErrorDoc),
}

impl Terminal {
    /// Whether it is the cancelled terminal.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        matches!(self, Terminal::Err(e) if e.status == Status::Cancelled)
    }
}

/// A request's terminal with the bytes it carries beside it (a read's range, an export's image), in order: what the
/// dispatcher returns and a transport hands back. The bytes never travel inside the JSON.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    /// The terminal.
    pub terminal: Terminal,
    /// The out-of-band bytes.
    pub data: Vec<Vec<u8>>,
}

impl Answer {
    /// The cancelled terminal, with no bytes.
    #[must_use]
    pub fn cancelled() -> Answer {
        Answer {
            terminal: Terminal::Err(ErrorDoc::cancelled()),
            data: Vec::new(),
        }
    }
}

/// What a request emits before its terminal.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Event {
    /// Progress of a stage (`<family>.<step>`, public).
    Progress {
        /// The stage id.
        stage: String,
        /// Units done.
        done: u64,
        /// Units in total, when known.
        total: Option<u64>,
    },
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString;
    use alloc::vec;

    use super::*;
    use crate::node::{
        FacetDto, IntegrityDto, IntegrityStateDto, NodeInfoDto, NodeKindDto, OriginDto, OriginKindDto, OutcomeDto,
        PrivacyDto, SeverityDto,
    };
    use crate::request::{Page, ReqId, Request, RequestEnvelope, RootSpec};

    fn round<T: Serialize + for<'de> Deserialize<'de> + PartialEq + core::fmt::Debug>(v: &T) -> String {
        let s = serde_json::to_string(v).unwrap();
        let back: T = serde_json::from_str(&s).unwrap();
        assert_eq!(&back, v, "{s}");
        s
    }

    #[test]
    fn requests_round_trip_in_their_envelope() {
        let e = RequestEnvelope::new(
            ReqId(7),
            Request::Children {
                path: "a.bin!/x".to_string(),
                page: Page::first(10),
            },
        );
        let s = round(&e);
        assert_eq!(
            s,
            r#"{"schema":"ngfxe.fw.request/1","id":7,"request":{"method":"children","params":{"path":"a.bin!/x","page":{"offset":0,"limit":10}}}}"#
        );
        for r in [
            Request::Capabilities,
            Request::Open {
                root: RootSpec::File {
                    name: "d.nor".to_string(),
                    handle: 0,
                },
            },
            Request::Read {
                path: "p".to_string(),
                range: ByteRange::new(0, 16),
            },
            Request::Files { path: "p".to_string() },
            Request::Records { path: "p".to_string() },
            Request::Compare {
                a: "p".to_string(),
                b: "q".to_string(),
            },
            Request::Structure {
                path: "p".to_string(),
                range: ByteRange::new(0, 512),
            },
            Request::SaveAll {
                path: "p".to_string(),
                prebuilt: false,
            },
            Request::Export {
                path: "p".to_string(),
                range: None,
            },
        ] {
            let _ = round(&RequestEnvelope::new(ReqId(1), r));
        }
        // a unit request without its params, and the optional fields defaulted
        let bare: RequestEnvelope =
            serde_json::from_str(r#"{"schema":"ngfxe.fw.request/1","id":2,"request":{"method":"capabilities"}}"#)
                .unwrap();
        assert_eq!(bare.request, Request::Capabilities);
        let whole: Request = serde_json::from_str(r#"{"method":"export","params":{"path":"p"}}"#).unwrap();
        assert!(matches!(whole, Request::Export { range: None, .. }));
        assert_eq!(whole.lane(), crate::request::Lane::Job);
        assert_eq!(whole.path(), Some("p"));
    }

    #[test]
    fn terminals_and_events_carry_their_schema() {
        let node = NodeRecord {
            path: "d.nor".to_string(),
            name: "d.nor".to_string(),
            kind: NodeKindDto::Root,
            size: Some(16),
            privacy: PrivacyDto::Private,
            origin: OriginDto {
                kind: OriginKindDto::Root,
                ..OriginDto::default()
            },
            depth: 0,
            info: Some(NodeInfoDto {
                format: None,
                outcome: OutcomeDto::Unknown,
                integrity: IntegrityDto {
                    state: IntegrityStateDto::Unverified,
                    checks: vec![],
                },
                facets: vec![FacetDto::Bytes, FacetDto::AddressSpace],
                children: Some(0),
                privacy: PrivacyDto::Private,
            }),
        };
        let t = Terminal::Ok(Reply {
            body: Body::Node(Box::new(node)),
            diagnostics: vec![],
        });
        let s = round(&t);
        assert!(s.starts_with(r#"{"ok":{"body":{"schema":"ngfxe.fw.record/1","#), "{s}");
        // the closed sets' words on the wire
        for want in [
            r#""origin":{"kind":"root","#,
            r#""state":"unverified""#,
            r#""facets":["bytes","address-space"]"#,
        ] {
            assert!(s.contains(want), "{want} in {s}");
        }
        let ack = round(&Terminal::Ok(Reply {
            body: Body::Ack,
            diagnostics: vec![],
        }));
        assert!(ack.contains(r#""schema":"ngfxe.fw.ack/1""#), "{ack}");
        let err = round(&Terminal::Err(ErrorDoc::cancelled()));
        assert_eq!(
            err,
            r#"{"err":{"status":"cancelled","message":"cancelled","path":null}}"#
        );
        assert!(Terminal::Err(ErrorDoc::cancelled()).is_cancelled());
        let ev = round(&Event::Progress {
            stage: "export.read".to_string(),
            done: 1,
            total: Some(2),
        });
        assert_eq!(ev, r#"{"kind":"progress","stage":"export.read","done":1,"total":2}"#);
    }

    #[test]
    fn the_outcome_and_integrity_badges_and_the_privacy_order() {
        assert_eq!(OutcomeDto::Unknown.badge(), "?");
        assert_eq!(OutcomeDto::Supported.name(), "Supported");
        assert_eq!(IntegrityStateDto::Mismatch.badge(), "!");
        for s in IntegrityStateDto::ALL {
            assert_eq!(serde_json::to_value(s).unwrap(), s.id(), "{s:?}");
        }
        assert_eq!(serde_json::to_string(&SeverityDto::Warning).unwrap(), r#""warning""#);
        assert_eq!(PrivacyDto::UnitData.name(), "unit data");
        assert!(PrivacyDto::Private < PrivacyDto::UnitData);
        let r = ByteRange::new(4, 10);
        assert_eq!((r.len(), r.contains(9), r.contains(10)), (6, true, false));
    }
}
