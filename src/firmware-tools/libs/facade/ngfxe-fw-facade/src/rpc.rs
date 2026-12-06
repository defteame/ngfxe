// SPDX-License-Identifier: MPL-2.0

//! The request dispatcher: a [`Server`] answers `ngfxe-fw-proto` requests over one session, so every surface (the tools
//! studio's native backend and its web worker) gets the same bodies for the same request; only the framing differs.
//!
//! - Lifecycle: [`Server::dispatch`] emits zero or more [`Event`]s through its callback, then returns one
//!   [`Terminal`] (with its bytes, [`Answer::data`]). A cancelled request ends with the `cancelled` terminal.
//! - Addressing: requests name nodes by VFS path; node ids stay here.
//! - The host stays with the surface: a root is opened through the surface's [`Opener`] (a host file natively, a
//!   browser `File` in the worker); the dispatcher touches nothing.
//! - Conversions from the core's types are total over the core's variant lists: a core variant without its DTO
//!   fails to build here.
//! - Privacy at the boundary: [`Request::Read`] and [`Request::Export`] mask a node's unit data unless the request
//!   reveals that node (a `.pm` file or flat PMM whole; a die's PMM record data and programmed hole,
//!   [`crate::die::inspect`]) and its credentials always (an NFP header's password, a `.psw` list), and list what they
//!   masked.
//! - Diagnostics the request's work emitted are attached to its terminal, once, with their node paths.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::{Arc, Mutex, PoisonError};

use ngfxe_bytes::{Extent, MaybeSendSync, Source};
use ngfxe_fmt_dp::ids::NFP_HEADER;
use ngfxe_fmt_pm::ids::{PM_FILE, PMM_PAGES};
use ngfxe_fw_core::ctx::Stage;
use ngfxe_fw_core::vocab::count;
use ngfxe_fw_core::{
    Check, DiagSink, Diagnostic, Error, FacetKind, Integrity, IntegrityState, KeyState, NodeId, OpCtx, Outcome,
    Privacy, ProbeFit, Progress, Severity, StatusCode, Verdict,
};
use ngfxe_fw_mcu::header::McuHeader;
use ngfxe_fw_proto::frame::{
    Body, Capabilities, ErrorDoc, Event, ExportBody, Listing, Masked, ReadBody, Reply, Status,
};
use ngfxe_fw_proto::node::{
    CheckDto, DiagnosticDto, EvidenceDto, FacetDto, FitDto, FormatDto, GapDto, IntegrityDto, IntegrityStateDto,
    NodeInfoDto, NodeKindDto, NodeRecord, OriginDto, OriginKindDto, OutcomeDto, PrivacyDto, SeverityDto, SpanDto,
    VerdictDto,
};
use ngfxe_fw_proto::request::{ByteRange, Request, RootSpec};
use ngfxe_fw_proto::{Answer, Terminal, schema};
use ngfxe_fw_vfs::{NodeKind, Origin, safe_path};

use crate::Session;
use crate::die::{Inspection, inspect};

/// The largest [`Request::Read`] answered, bytes (a hex view's page is 64 KiB).
pub const MAX_READ: u64 = 1 << 20;
/// The most children one [`Request::Children`] lists.
pub const MAX_CHILDREN: u32 = 10_000;
/// An export reads and reports progress this many bytes at a time.
const EXPORT_BLOCK: u64 = 1 << 20;

/// Opens the roots requests name: the surface's host side (a host file natively, a browser `File` in a worker).
pub trait Opener: MaybeSendSync {
    /// The bytes of `root` and the name the root takes (private: a host path is shown locally, never exported).
    ///
    /// # Errors
    /// What opening it fails with (`NotFound`, the host's I/O error, `InvalidArg` for a spec this surface does not
    /// open).
    fn open(&self, root: &RootSpec) -> Result<(Source, String), Error>;
}

/// The events callback: natively it may be called from the core's worker threads, so it must be `Send`.
#[cfg(not(target_arch = "wasm32"))]
pub type EventFn<'a> = dyn FnMut(Event) + Send + 'a;
/// The events callback (one thread in a worker).
#[cfg(target_arch = "wasm32")]
pub type EventFn<'a> = dyn FnMut(Event) + 'a;

/// What of a node is withheld at the boundary: ranges of its bytes with their class and why (`0..u64::MAX` for all of
/// it), and a die's inspection when it is one.
#[derive(Debug, Default)]
struct UnitData {
    ranges: Vec<(Range<u64>, Privacy, String)>,
    die: Option<Arc<Inspection>>,
}

/// Answers requests over one session. `Send + Sync` natively: a surface may run several requests at once from several
/// threads (an `OpCtx` stays with one thread).
pub struct Server {
    session: Session,
    opener: Box<dyn Opener>,
    unit: Mutex<BTreeMap<NodeId, Arc<UnitData>>>,
}

impl std::fmt::Debug for Server {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Server")
            .field("session", &self.session)
            .finish_non_exhaustive()
    }
}

#[derive(Default)]
struct Collect(Mutex<Vec<Diagnostic>>);

impl DiagSink for Collect {
    fn emit(&self, d: Diagnostic) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).push(d);
    }
}

/// The core's progress, forwarded as [`Event::Progress`] (a stage at a time, the core's rate).
struct Forward<'e, 'a> {
    events: Mutex<&'e mut EventFn<'a>>,
}

impl Progress for Forward<'_, '_> {
    fn update(&self, stage: Stage, done: u64, total: Option<u64>) {
        let mut f = self.events.lock().unwrap_or_else(PoisonError::into_inner);
        (*f)(Event::Progress {
            stage: stage.0.to_owned(),
            done,
            total,
        });
    }
}

fn status(s: StatusCode) -> Status {
    match s {
        StatusCode::InvalidArg => Status::InvalidArg,
        StatusCode::NoMem => Status::NoMem,
        StatusCode::Io => Status::Io,
        StatusCode::Format => Status::Format,
        StatusCode::Unsupported => Status::Unsupported,
        StatusCode::FeatureDisabled => Status::FeatureDisabled,
        StatusCode::Rejected => Status::Rejected,
        StatusCode::Mismatch => Status::Mismatch,
        StatusCode::Encrypted => Status::Encrypted,
        StatusCode::KeyRequired => Status::KeyRequired,
        StatusCode::NotFound => Status::NotFound,
        StatusCode::Limit => Status::Limit,
        StatusCode::Cancelled => Status::Cancelled,
        StatusCode::State => Status::State,
        StatusCode::Internal => Status::Internal,
    }
}

fn severity(s: Severity) -> SeverityDto {
    match s {
        Severity::Error => SeverityDto::Error,
        Severity::Warning => SeverityDto::Warning,
        Severity::Info => SeverityDto::Info,
        Severity::Note => SeverityDto::Note,
    }
}

/// A privacy class as the protocol names it.
#[must_use]
pub fn privacy(p: Privacy) -> PrivacyDto {
    match p {
        Privacy::Public => PrivacyDto::Public,
        Privacy::Private => PrivacyDto::Private,
        Privacy::UnitData => PrivacyDto::UnitData,
        Privacy::Secret => PrivacyDto::Secret,
    }
}

fn range_dto(r: &Range<u64>) -> ByteRange {
    ByteRange::new(r.start, r.end)
}

/// A key's state, never a key (`recovered:anchor4`, `required`, …).
pub(crate) fn key_state(k: &KeyState) -> String {
    match k {
        KeyState::Recovered(m) => format!("{}:{}", k.id(), m.id()),
        KeyState::NotRecovered { tried } => format!("{} ({} tried)", k.id(), count(tried.len(), "method")),
        _ => k.id().to_owned(),
    }
}

/// An outcome as the protocol carries it: total over the core's variant list, the `Unknown` magic left out (it is the
/// node's own first bytes, private).
#[must_use]
pub fn outcome(o: &Outcome) -> OutcomeDto {
    // every core variant has its DTO variant (and back): a new one fails to build here
    macro_rules! check_dto {
        ($($v:ident),*) => {
            #[allow(dead_code)]
            fn _outcome_dto_matches(o: &OutcomeDto) {
                match o { $(OutcomeDto::$v { .. } => {}),* }
            }
        };
    }
    ngfxe_fw_core::outcome_variants!(check_dto);
    match o {
        Outcome::Supported => OutcomeDto::Supported,
        Outcome::Partial { missing } => OutcomeDto::Partial {
            missing: missing
                .iter()
                .map(|g| GapDto {
                    what: g.what.to_string(),
                })
                .collect(),
        },
        Outcome::Encrypted { cipher, key, ranges } => OutcomeDto::Encrypted {
            cipher: cipher.map(|c| c.to_string()),
            key: key_state(key),
            ranges: ranges.iter().map(range_dto).collect(),
        },
        Outcome::Unsupported { what, missing_feature } => OutcomeDto::Unsupported {
            what: what.to_string(),
            missing_feature: missing_feature.map(str::to_owned),
        },
        Outcome::Unknown { .. } => OutcomeDto::Unknown,
        Outcome::Rejected { guard } => OutcomeDto::Rejected {
            guard: guard.name().to_owned(),
        },
    }
}

fn integrity_state(s: IntegrityState) -> IntegrityStateDto {
    match s {
        IntegrityState::Intact => IntegrityStateDto::Intact,
        IntegrityState::Unverified => IntegrityStateDto::Unverified,
        IntegrityState::Salvaged => IntegrityStateDto::Salvaged,
        IntegrityState::Mismatch => IntegrityStateDto::Mismatch,
        IntegrityState::Truncated => IntegrityStateDto::Truncated,
        IntegrityState::Damaged => IntegrityStateDto::Damaged,
    }
}

fn fit(f: ProbeFit) -> FitDto {
    match f {
        ProbeFit::Exact => FitDto::Exact,
        ProbeFit::Plausible => FitDto::Plausible,
        ProbeFit::Truncated => FitDto::Truncated,
    }
}

fn facet(k: FacetKind) -> FacetDto {
    match k {
        FacetKind::Bytes => FacetDto::Bytes,
        FacetKind::Tree => FacetDto::Tree,
        FacetKind::AddressSpace => FacetDto::AddressSpace,
    }
}

/// A verdict as the protocol carries it: a node's integrity check's and a die check's.
pub(crate) fn verdict(v: Verdict) -> VerdictDto {
    match v {
        Verdict::Pass => VerdictDto::Pass,
        Verdict::Fail => VerdictDto::Fail,
        Verdict::NotApplicable => VerdictDto::NotApplicable,
        Verdict::Unverifiable => VerdictDto::Unverifiable,
    }
}

/// Every facet kind, from the core's list.
fn all_facets() -> Vec<FacetKind> {
    macro_rules! all {
        ($($v:ident),*) => { vec![$(FacetKind::$v),*] };
    }
    ngfxe_fw_core::facet_kind_variants!(all)
}

/// A file name for a node's exported bytes (`range`: a part's span, named after it): its display name made safe on
/// every file system (`safe_path::file_name`), `node.bin` where nothing of it is left.
fn file_name(name: &str, range: Option<(u64, u64)>) -> String {
    let base = safe_path::file_name(name.trim_start_matches('@')).unwrap_or_else(|| String::from("node.bin"));
    match range {
        // the suffix counted in the length cap
        Some((a, z)) => safe_path::file_name(&format!("{base}.{a:08x}-{z:08x}.bin")).unwrap_or(base),
        None => base,
    }
}

impl Server {
    /// A server over `session`, opening roots through `opener`.
    #[must_use]
    pub fn new(session: Session, opener: Box<dyn Opener>) -> Server {
        Server {
            session,
            opener,
            unit: Mutex::new(BTreeMap::new()),
        }
    }

    /// The session.
    #[must_use]
    pub fn session(&self) -> &Session {
        &self.session
    }

    /// What this server offers.
    #[must_use]
    pub fn capabilities(&self) -> Capabilities {
        Capabilities {
            protocol: String::from(schema::REQUEST),
            version: String::from(env!("CARGO_PKG_VERSION")),
            formats: self
                .session
                .registry()
                .format_ids()
                .iter()
                .map(|f| f.as_str().to_owned())
                .collect(),
            kb_digest: ngfxe_digest::Hex(&ngfxe_fw_kb::digest()).to_string(),
            max_read: MAX_READ,
        }
    }

    /// Answers `req` under `ctx` (its cancel flag, limits and keys; its progress and diagnostics sinks also see the
    /// work), emitting events through `events`, and returns its one terminal.
    pub fn dispatch(&self, req: &Request, ctx: &OpCtx<'_>, events: &mut EventFn<'_>) -> Answer {
        let diags = Collect::default();
        let result = {
            let fwd = Forward {
                events: Mutex::new(events),
            };
            let cx = OpCtx {
                progress: &fwd,
                diags: &diags,
                ..*ctx
            };
            if ctx.cancel.is_cancelled() {
                Err(Error::Cancelled)
            } else {
                self.run(req, &cx, &fwd)
            }
        };
        let emitted = std::mem::take(&mut *diags.0.lock().unwrap_or_else(PoisonError::into_inner));
        let dtos: Vec<DiagnosticDto> = emitted.iter().map(|d| self.diagnostic(d)).collect();
        for d in emitted {
            ctx.emit(d);
        }
        match result {
            Ok((body, data)) => Answer {
                terminal: Terminal::Ok(Reply {
                    body,
                    diagnostics: dtos,
                }),
                data,
            },
            Err(e) => Answer {
                terminal: Terminal::Err(ErrorDoc {
                    status: status(e.status()),
                    message: e.to_string(),
                    path: req.path().map(str::to_owned),
                    diagnostics: dtos,
                }),
                data: Vec::new(),
            },
        }
    }

    fn run(&self, req: &Request, cx: &OpCtx<'_>, fwd: &Forward<'_, '_>) -> Result<(Body, Vec<Vec<u8>>), Error> {
        let none = Vec::new;
        match req {
            Request::Capabilities => Ok((Body::Capabilities(self.capabilities()), none())),
            Request::Open { root } => {
                let (src, name) = self.opener.open(root)?;
                let n = self.session.open_source(src, &name, cx)?;
                Ok((Body::Node(Box::new(self.record(n, true, cx)?)), none()))
            }
            Request::Close { path } => {
                let n = self.session.resolve(path, cx)?;
                self.session.close(n)?;
                self.unit.lock().unwrap_or_else(PoisonError::into_inner).clear();
                Ok((Body::Ack, none()))
            }
            Request::Info { path } => {
                let n = self.session.resolve(path, cx)?;
                Ok((Body::Node(Box::new(self.record(n, true, cx)?)), none()))
            }
            Request::Children { path, page } => {
                let n = self.session.resolve(path, cx)?;
                let p = self
                    .session
                    .children_page(n, page.offset, page.limit.min(MAX_CHILDREN), cx)?;
                let mut records = Vec::with_capacity(p.ids.len());
                for k in p.ids.iter() {
                    records.push(self.record(*k, false, cx)?);
                }
                Ok((
                    Body::Listing(Listing {
                        path: path.clone(),
                        total: p.total,
                        offset: p.offset,
                        records,
                    }),
                    none(),
                ))
            }
            Request::Read { path, range, reveal } => self.read(path, *range, *reveal, cx),
            Request::Identify { path } => {
                let n = self.session.resolve(path, cx)?;
                Ok((
                    Body::Identify(Box::new(crate::identify::record(&self.session, n, path, cx)?)),
                    none(),
                ))
            }
            Request::Die { path } => {
                let n = self.session.resolve(path, cx)?;
                match &self.unit_data(n, cx)?.die {
                    Some(i) => Ok((Body::Die(Box::new(i.report.clone())), none())),
                    None => Err(Error::Unsupported {
                        format: None,
                        what: "not a DCT-4 MCU image or die".into(),
                        missing_feature: None,
                    }),
                }
            }
            Request::Export { path, range, reveal } => self.export(path, *range, *reveal, cx, fwd),
        }
    }

    fn diagnostic(&self, d: &Diagnostic) -> DiagnosticDto {
        DiagnosticDto {
            severity: severity(d.severity),
            code: d.code.to_string(),
            message: d.message.to_string(),
            path: d
                .span
                .as_ref()
                .and_then(|s| self.session.path_of(s.node).ok())
                .map(|p| p.as_str().to_owned()),
            range: d.span.as_ref().map(|s| range_dto(&s.range)),
            notes: d.notes.iter().map(|n| n.to_string()).collect(),
        }
    }

    fn check(&self, c: &Check) -> CheckDto {
        CheckDto {
            kind: String::from(c.kind.name()),
            verdict: verdict(c.verdict),
            span: c.span.as_ref().and_then(|s| {
                Some(SpanDto {
                    path: self.session.path_of(s.node).ok()?.as_str().to_owned(),
                    range: range_dto(&s.range),
                })
            }),
        }
    }

    fn integrity(&self, i: &Integrity) -> IntegrityDto {
        IntegrityDto {
            state: integrity_state(i.state),
            checks: i.checks.iter().map(|c| self.check(c)).collect(),
        }
    }

    /// Node `n`'s record; interpreted when `force` (probing and opening it) or when an earlier request interpreted
    /// it already (then its child count is left out).
    fn record(&self, n: NodeId, force: bool, cx: &OpCtx<'_>) -> Result<NodeRecord, Error> {
        let node = self.session.node(n)?;
        let known = force || self.session.outcome_if_known(n)?.is_some();
        let info = if known {
            let i = self.session.info(n, cx)?;
            let facets = all_facets().into_iter().filter(|k| i.facets.contains(*k));
            Some(NodeInfoDto {
                format: i.format.as_ref().map(|c| FormatDto {
                    id: c.format.as_str().to_owned(),
                    confidence: c.confidence,
                    fit: fit(c.fit),
                    at: c.at,
                    evidence: c
                        .evidence
                        .iter()
                        .map(|e| EvidenceDto {
                            what: e.what.to_string(),
                            at: e.at.as_ref().map(range_dto),
                        })
                        .collect(),
                }),
                outcome: outcome(&i.outcome),
                integrity: self.integrity(&i.integrity),
                facets: facets.map(facet).collect(),
                children: if force {
                    Some(self.session.child_count(n, cx)?)
                } else {
                    None
                },
                privacy: privacy(i.node.privacy),
            })
        } else {
            None
        };
        let path = node.path.as_str().to_owned();
        let name = match node.kind {
            // a root is named by its host path: its file name
            NodeKind::Root => path
                .rsplit(['/', '\\'])
                .find(|s| !s.is_empty())
                .unwrap_or(&path)
                .to_owned(),
            NodeKind::View => crate::package::last_segment(&path).to_owned(),
            _ => node.name.to_string(),
        };
        let parent_path = |p: NodeId| self.session.path_of(p).ok().map(|p| p.as_str().to_owned());
        let origin = match &node.origin {
            Origin::Root { .. } => OriginDto {
                kind: OriginKindDto::Root,
                ..OriginDto::default()
            },
            Origin::Window { parent, offset } => OriginDto {
                kind: OriginKindDto::Window,
                parent: parent_path(*parent),
                offset: Some(*offset),
                via: None,
            },
            Origin::Decoded { parent, codec, .. } => OriginDto {
                kind: OriginKindDto::Decoded,
                parent: parent_path(*parent),
                offset: None,
                via: Some(codec.to_string()),
            },
            Origin::Transformed { parent, xform } => OriginDto {
                kind: OriginKindDto::Transformed,
                parent: parent_path(*parent),
                offset: None,
                via: Some(xform.to_string()),
            },
            Origin::Assembled { parts } => OriginDto {
                kind: OriginKindDto::Assembled,
                parent: parts.first().and_then(|p| parent_path(p.0)),
                offset: None,
                via: Some(count(parts.len(), "part")),
            },
            Origin::Alias { target } => OriginDto {
                kind: OriginKindDto::Alias,
                parent: parent_path(*target),
                offset: None,
                via: None,
            },
            Origin::None => OriginDto::default(),
        };
        Ok(NodeRecord {
            path,
            name,
            kind: match node.kind {
                NodeKind::Root => NodeKindDto::Root,
                NodeKind::Entry => NodeKindDto::Entry,
                NodeKind::View => NodeKindDto::View,
                NodeKind::Alias => NodeKindDto::Alias,
            },
            size: node.source.as_ref().map(|s| s.len()),
            privacy: privacy(node.privacy),
            origin,
            depth: node.depth,
            info,
        })
    }

    /// What of node `n` is withheld at the boundary (cached per node): unit data masked unless a request reveals the
    /// node; secrets always.
    fn unit_data(&self, n: NodeId, cx: &OpCtx<'_>) -> Result<Arc<UnitData>, Error> {
        if let Some(u) = self.unit.lock().unwrap_or_else(PoisonError::into_inner).get(&n) {
            return Ok(Arc::clone(u));
        }
        let node = self.session.node(n)?;
        let format = self.session.interpretation(n, cx)?.map(|c| c.format);
        let whole = |class, why: &str| UnitData {
            ranges: vec![(0..u64::MAX, class, String::from(why))],
            die: None,
        };
        let psw = node
            .name
            .to_string()
            .rsplit('.')
            .next()
            .is_some_and(|e| e.eq_ignore_ascii_case("psw"));
        let u = match (format, &node.source) {
            (_, None) => UnitData::default(),
            (Some(PM_FILE), _) => whole(Privacy::UnitData, "a .pm file: per-unit values"),
            (Some(PMM_PAGES), _) => whole(Privacy::UnitData, "a flat PMM: record data"),
            (_, _) if psw => whole(Privacy::Secret, "a .psw list: IMEIs and security codes (secret)"),
            (Some(NFP_HEADER), _) => {
                let text = crate::package::bytes(&self.session, n)?;
                match ngfxe_fmt_dp::nfp::password_values(&text) {
                    Some(v) => UnitData {
                        ranges: v
                            .into_iter()
                            .map(|r| {
                                (
                                    r.start as u64..r.end as u64,
                                    Privacy::Secret,
                                    String::from("the NFP header's password (secret)"),
                                )
                            })
                            .collect(),
                        die: None,
                    },
                    None => whole(
                        Privacy::Secret,
                        "an NFP header this rule cannot walk: its password (secret)",
                    ),
                }
            }
            (_, Some(src)) => {
                let mut head = [0u8; McuHeader::LEN];
                let n_head = src.read_at(0, &mut head)?;
                let looks = McuHeader::parse(head.get(..n_head).unwrap_or_default())
                    .is_some_and(|h| h.has_peak() || h.entry_word >> 24 == 0xEA);
                match looks.then(|| crate::package::bytes(&self.session, n)).transpose()? {
                    Some(bytes) => match inspect(&bytes) {
                        Some(i) => UnitData {
                            ranges: i
                                .unit_data
                                .iter()
                                .map(|r| (r.range.clone(), Privacy::UnitData, r.why.clone()))
                                .collect(),
                            die: Some(Arc::new(i)),
                        },
                        None => UnitData::default(),
                    },
                    None => UnitData::default(),
                }
            }
        };
        let u = Arc::new(u);
        self.unit
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(n, Arc::clone(&u));
        Ok(u)
    }

    /// Masks what of node `n` is withheld in `buf` (its bytes `at..at + buf.len()`): secret always, unit data unless
    /// `reveal`; the ranges masked.
    fn mask(&self, n: NodeId, at: u64, buf: &mut [u8], reveal: bool, cx: &OpCtx<'_>) -> Result<Vec<Masked>, Error> {
        if buf.is_empty() {
            return Ok(Vec::new());
        }
        let window = at..at.saturating_add(buf.len() as u64);
        let u = self.unit_data(n, cx)?;
        let mut out = Vec::new();
        for (r, class, why) in &u.ranges {
            if reveal && *class == Privacy::UnitData {
                continue;
            }
            let s = r.start.max(window.start);
            let e = r.end.min(window.end);
            if s >= e {
                continue;
            }
            let (Ok(a), Ok(b)) = (
                usize::try_from(s.saturating_sub(at)),
                usize::try_from(e.saturating_sub(at)),
            ) else {
                continue;
            };
            if let Some(dst) = buf.get_mut(a..b) {
                dst.fill(0);
            }
            out.push(Masked {
                range: ByteRange::new(s, e),
                class: privacy(*class),
                why: why.clone(),
            });
        }
        Ok(out)
    }

    fn read(&self, path: &str, range: ByteRange, reveal: bool, cx: &OpCtx<'_>) -> Result<(Body, Vec<Vec<u8>>), Error> {
        let n = self.session.resolve(path, cx)?;
        let node = self.session.node(n)?;
        let src = node.source.as_ref().ok_or(Error::InvalidArg {
            what: "a node without bytes (a directory or a set view)",
        })?;
        let size = src.len();
        let start = range.start.min(size);
        let end = range.end.min(size).min(start.saturating_add(MAX_READ)).max(start);
        let len = usize::try_from(end.saturating_sub(start)).map_err(|_| Error::InvalidArg { what: "a read range" })?;
        let mut buf = vec![0u8; len];
        src.read_exact_at(start, &mut buf)?;
        // the never-written runs inside the range
        let mut holes = Vec::new();
        let mut at = start;
        while at < end {
            let x = src.extent_at(at);
            let run_end = x.end().clamp(at.saturating_add(1), end);
            if let Extent::Hole { .. } = x {
                holes.push(ByteRange::new(at, run_end));
            }
            at = run_end;
        }
        let masked = self.mask(n, start, &mut buf, reveal, cx)?;
        Ok((
            Body::Read(ReadBody {
                path: path.to_owned(),
                range: ByteRange::new(start, end),
                size,
                holes,
                masked,
            }),
            vec![buf],
        ))
    }

    fn export(
        &self,
        path: &str,
        range: Option<ByteRange>,
        reveal: bool,
        cx: &OpCtx<'_>,
        fwd: &Forward<'_, '_>,
    ) -> Result<(Body, Vec<Vec<u8>>), Error> {
        let n = self.session.resolve(path, cx)?;
        let node = self.session.node(n)?;
        let src = node.source.as_ref().ok_or(Error::InvalidArg {
            what: "a node without bytes (a directory or a set view)",
        })?;
        let size = src.len();
        let r = range.map_or(0..size, |r| r.start.min(size)..r.end.min(size).max(r.start.min(size)));
        let total = r.end.saturating_sub(r.start);
        let len = usize::try_from(total).map_err(|_| Error::Limit {
            what: "export",
            limit: usize::MAX as u64,
            needed: total,
        })?;
        let mut out = Vec::new();
        out.try_reserve_exact(len).map_err(|_| Error::NoMem { wanted: total })?;
        out.resize(len, 0);
        let mut done = 0u64;
        let stage = Stage("export.read");
        fwd.update(stage, 0, Some(total));
        while done < total {
            let step = EXPORT_BLOCK.min(total.saturating_sub(done));
            let (a, b) = (done as usize, done.saturating_add(step) as usize);
            let dst = out.get_mut(a..b).ok_or(Error::Internal)?;
            src.read_exact_at(r.start.saturating_add(done), dst)?;
            done = done.saturating_add(step);
            cx.checkpoint(stage, done, Some(total))?;
        }
        let masked = self.mask(n, r.start, &mut out, reveal, cx)?;
        let name = file_name(
            crate::package::last_segment(node.path.as_str()),
            range.map(|_| (r.start, r.end)),
        );
        let sha256 = ngfxe_digest::Hex(&ngfxe_digest::sha256(&out)).to_string();
        Ok((
            Body::Export(ExportBody {
                path: path.to_owned(),
                range: ByteRange::new(r.start, r.end),
                name,
                sha256,
                masked,
            }),
            vec![out],
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::{file_name, outcome};
    use ngfxe_fw_core::Outcome;
    use ngfxe_fw_proto::OutcomeDto;

    #[test]
    fn names_and_outcomes() {
        assert_eq!(file_name("@flash:cpu", None), "flash_cpu");
        assert_eq!(file_name("a/b\\c.bin", None), "a_b_c.bin");
        assert_eq!(file_name("..", None), "node.bin");
        assert_eq!(file_name("CON", None), "_CON");
        assert_eq!(file_name("aux.bin", None), "_aux.bin");
        assert_eq!(file_name("CON", Some((0x10, 0x20))), "_CON.00000010-00000020.bin");
        assert_eq!(file_name("..", Some((0, 1))), "node.bin.00000000-00000001.bin");
        let ranged = file_name(&"x".repeat(300), Some((0, 0x100)));
        assert!(
            ranged.encode_utf16().count() <= 255 && ranged.ends_with(".bin"),
            "{ranged}"
        );
        assert_eq!(
            outcome(&Outcome::Unknown {
                magic: *b"MZ\0\0\0\0\0\0"
            }),
            OutcomeDto::Unknown,
            "the magic never leaves"
        );
        assert_eq!(outcome(&Outcome::Supported), OutcomeDto::Supported);
    }
}
