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
//! - A file is answered whole, its names and its bytes: what a person opened, they see. A node that holds a phone's own data
//!   (whatever is in a phone's stores, [`crate::phone`]; a `.pm` file, a flat PMM) says so in its record's class, a label.
//! - A refusal and a diagnostic inside a phone's store name no path: a log keeps them, and people paste logs into reports.
//! - Diagnostics the request's work emitted are attached to its terminal, once, with their node paths.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::{Arc, Mutex, PoisonError};

use ngfxe_bytes::{Extent, MaybeSendSync, Source};
use ngfxe_fmt_pm::ids::{PM_FILE, PMM_PAGES};
use ngfxe_fw_core::ctx::Stage;
use ngfxe_fw_core::vocab::count;
use ngfxe_fw_core::{
    Check, DiagSink, Diagnostic, Error, FacetKind, Integrity, IntegrityState, NodeId, OpCtx, Outcome, Privacy,
    ProbeFit, Progress, Severity, StatusCode,
};
use ngfxe_fw_mcu::header::McuHeader;
use ngfxe_fw_media::{Media, PrebuiltSet};
use ngfxe_fw_proto::die::{DieReport, RegionKind};
use ngfxe_fw_proto::frame::{Body, Capabilities, ErrorDoc, Event, ExportBody, Listing, ReadBody, Reply, Status};
use ngfxe_fw_proto::node::{
    CheckDto, DiagnosticDto, EvidenceDto, FacetDto, FitDto, FormatDto, GapDto, IntegrityDto, IntegrityStateDto,
    NodeInfoDto, NodeKindDto, NodeRecord, OriginDto, OriginKindDto, OutcomeDto, PrivacyDto, SeverityDto, SpanDto,
};
use ngfxe_fw_proto::phone::{HexSpan, PhoneFiles, Structure};
use ngfxe_fw_proto::request::{ByteRange, Page, Request, RootSpec};
use ngfxe_fw_proto::{Answer, Terminal, schema};
use ngfxe_fw_vfs::{NodeKind, Origin, safe_path};

use crate::Session;
use crate::convert::{key_state, verdict};
use crate::die::inspect;
use crate::phone::{self, Flash, Image, NAND_ENDING, Side};

/// The largest [`Request::Read`] answered, bytes (a hex view's page is 64 KiB).
pub const MAX_READ: u64 = 1 << 20;
/// The most children one [`Request::Children`] lists.
pub const MAX_CHILDREN: u32 = 10_000;
/// An export reads and reports progress this many bytes at a time.
const EXPORT_BLOCK: u64 = 1 << 20;

/// A root opened.
pub struct Opened {
    /// Its bytes.
    pub source: Source,
    /// The name the root takes (private: a host path is shown locally, never exported).
    pub name: String,
}

/// Opens the roots requests name: the surface's host side (a host file natively, a browser `File` in a worker).
pub trait Opener: MaybeSendSync {
    /// The bytes of `root`, and its name.
    ///
    /// # Errors
    /// What opening it fails with (`NotFound`, the host's I/O error, `InvalidArg` for a spec this surface does not
    /// open).
    fn open(&self, root: &RootSpec) -> Result<Opened, Error>;

    /// The factory image of the firmware in `image`, a phone's NOR, where this host keeps one, with its NAND after it where it
    /// has one: it tells the files the phone came with.
    fn factory_of(&self, image: &[u8]) -> Option<Vec<u8>> {
        let _ = image;
        None
    }
}

/// The events callback: natively it may be called from the core's worker threads, so it must be `Send`.
#[cfg(not(target_arch = "wasm32"))]
pub type EventFn<'a> = dyn FnMut(Event) + Send + 'a;
/// The events callback (one thread in a worker).
#[cfg(target_arch = "wasm32")]
pub type EventFn<'a> = dyn FnMut(Event) + 'a;

/// Answers requests over one session. `Send + Sync` natively: a surface may run several requests at once from several
/// threads (an `OpCtx` stays with one thread).
pub struct Server {
    session: Session,
    opener: Box<dyn Opener>,
    /// The files of the flash images asked about.
    files: Mutex<BTreeMap<NodeId, Arc<PhoneFiles>>>,
    /// The last flash images read for their records and structure.
    images: Mutex<Vec<(NodeId, Arc<Image>)>>,
}

/// The flash images kept read: the one looked at, and one beside it.
const IMAGES_KEPT: usize = 2;

/// The most bytes whose structure one [`Request::Structure`] answers.
const MAX_STRUCTURE: u64 = 0x1_0000;

/// Where a node is in a phone's flash image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct InPhone {
    /// The image's node.
    image: NodeId,
    /// The node is in one of the stores a person's files are in, not in the permanent memory's records.
    files: bool,
}

fn locked<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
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

/// The map of a NOR as read, its flash image's ([`crate::nor`]): the MCU's region says that its bytes here are stored
/// scrambled.
fn stored_map(mut r: DieReport) -> DieReport {
    for region in r.regions.iter_mut().filter(|g| g.kind == RegionKind::Mcu) {
        region
            .note
            .push_str("; stored scrambled here, as read off the chip: its @die holds it decrypted");
    }
    r
}

fn structure_of(path: &str, range: ByteRange, spans: Vec<HexSpan>) -> Structure {
    Structure {
        path: path.to_owned(),
        range,
        spans,
    }
}

impl Server {
    /// A server over `session`, opening roots through `opener`.
    #[must_use]
    pub fn new(session: Session, opener: Box<dyn Opener>) -> Server {
        Server {
            session,
            opener,
            files: Mutex::new(BTreeMap::new()),
            images: Mutex::new(Vec::new()),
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
                    path: req.path().filter(|p| !self.names_a_file(p)).map(str::to_owned),
                    diagnostics: dtos,
                }),
                data: Vec::new(),
            },
        }
    }

    /// `req`'s body, and the bytes of one that carries any.
    fn run(&self, req: &Request, cx: &OpCtx<'_>, fwd: &Forward<'_, '_>) -> Result<(Body, Vec<Vec<u8>>), Error> {
        let body = match req {
            Request::Read { path, range } => return self.read(path, *range, cx),
            Request::SaveAll { path, prebuilt } => return self.save_all(path, *prebuilt, cx),
            Request::Export { path, range } => return self.export(path, *range, cx, fwd),
            Request::Capabilities => Body::Capabilities(self.capabilities()),
            Request::Open { root } => self.open(root, cx)?,
            Request::Close { path } => self.close(path, cx)?,
            Request::Info { path } => self.info(path, cx)?,
            Request::Children { path, page } => self.children(path, *page, cx)?,
            Request::Identify { path } => self.identify(path, cx)?,
            Request::Die { path } => self.die(path, cx)?,
            Request::Files { path } => self.files(path, cx)?,
            Request::Records { path } => self.records(path, cx)?,
            Request::Structure { path, range } => self.structure(path, *range, cx)?,
            Request::Compare { a, b } => self.compare(a, b, cx)?,
        };
        Ok((body, Vec::new()))
    }

    fn open(&self, root: &RootSpec, cx: &OpCtx<'_>) -> Result<Body, Error> {
        let opened = self.opener.open(root)?;
        let n = self.session.open_source(opened.source, &opened.name, cx)?;
        // a phone's other memory may be open now
        locked(&self.files).clear();
        locked(&self.images).clear();
        Ok(Body::Node(Box::new(self.record(n, true, cx)?)))
    }

    fn close(&self, path: &str, cx: &OpCtx<'_>) -> Result<Body, Error> {
        let n = self.session.resolve(path, cx)?;
        self.session.close(n)?;
        locked(&self.files).clear();
        locked(&self.images).clear();
        Ok(Body::Ack)
    }

    fn info(&self, path: &str, cx: &OpCtx<'_>) -> Result<Body, Error> {
        let n = self.session.resolve(path, cx)?;
        Ok(Body::Node(Box::new(self.record(n, true, cx)?)))
    }

    fn identify(&self, path: &str, cx: &OpCtx<'_>) -> Result<Body, Error> {
        let n = self.session.resolve(path, cx)?;
        let record = crate::identify::record(&self.session, n, path, cx)?;
        Ok(Body::Identify(Box::new(record)))
    }

    fn die(&self, path: &str, cx: &OpCtx<'_>) -> Result<Body, Error> {
        let n = self.session.resolve(path, cx)?;
        let mut report = None;
        if let Some(src) = &self.session.node(n)?.source {
            // its header first: the rest is read for an image alone
            let mut head = [0u8; 0x200];
            let len = src.read_at(0, &mut head)?;
            let head = head.get(..len).unwrap_or_default();
            let looks = McuHeader::parse(head).is_some_and(|h| h.has_peak() || h.entry_word >> 24 == 0xEA)
                || ngfxe_fw_media::Layout::little_endian(head);
            if looks {
                let bytes = crate::package::bytes(&self.session, n)?;
                report = if crate::nor::is_stored(&bytes, bytes.len() as u64) {
                    // a NOR as read: its flash image's map, which places its parts at the same addresses
                    crate::nor::unscramble(&bytes)
                        .ok()
                        .and_then(|u| inspect(&u.die))
                        .map(stored_map)
                } else {
                    inspect(&bytes)
                };
            }
        }
        match report {
            Some(r) => Ok(Body::Die(Box::new(r))),
            None => Err(Error::Unsupported {
                format: None,
                what: "not a DCT-4 MCU image or die".into(),
                missing_feature: None,
            }),
        }
    }

    /// A page of the children of `path`.
    fn children(&self, path: &str, page: Page, cx: &OpCtx<'_>) -> Result<Body, Error> {
        let n = self.session.resolve(path, cx)?;
        let p = self
            .session
            .children_page(n, page.offset, page.limit.min(MAX_CHILDREN), cx)?;
        let mut records = Vec::with_capacity(p.ids.len());
        for k in p.ids.iter() {
            records.push(self.record(*k, false, cx)?);
        }
        Ok(Body::Listing(Listing {
            path: path.to_owned(),
            total: p.total,
            offset: p.offset,
            records,
        }))
    }

    /// The files of the flash image at `path`.
    fn files(&self, path: &str, cx: &OpCtx<'_>) -> Result<Body, Error> {
        let n = self.session.resolve(path, cx)?;
        Ok(Body::Files(Box::new((*self.phone_files(n, cx)?).clone())))
    }

    /// The format `n` is read as, where it is one of a phone's memories.
    fn memory_of(&self, n: NodeId, cx: &OpCtx<'_>) -> Result<Option<ngfxe_fw_core::FormatId>, Error> {
        let format = self.session.interpretation(n, cx)?.map(|c| c.format);
        Ok(format.filter(|f| [phone::DCT4_NOR, phone::NAND].contains(f)))
    }

    /// The other memory of the phone whose NOR or NAND `n` is: the node of the same name in the same folder, or opened
    /// beside it, with the NAND's ending (`final.nor`, `final.nand`).
    fn mate(&self, n: NodeId, cx: &OpCtx<'_>) -> Result<Option<NodeId>, Error> {
        let Some(format) = self.memory_of(n, cx)? else {
            return Ok(None);
        };
        let stem = |name: &str| -> String {
            let name = name.rsplit_once('.').map_or(name, |(s, _)| s);
            name.to_ascii_lowercase()
        };
        let ending = |name: &str| name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
        let node = self.session.node(n)?;
        let (own, others): (String, Vec<(String, NodeId)>) = match node.parent {
            Some(p) => {
                let name = |k: NodeId| Ok::<_, Error>(self.session.node(k)?.name.to_string());
                let mut others = Vec::new();
                for k in self.session.children(p, cx)?.iter().filter(|k| **k != n) {
                    others.push((name(*k)?, *k));
                }
                (name(n)?, others)
            }
            None => {
                let roots = self.session.roots();
                let own = roots.iter().find(|(_, k)| *k == n).map(|(name, _)| name.clone());
                (
                    own.unwrap_or_default(),
                    roots.into_iter().filter(|(_, k)| *k != n).collect(),
                )
            }
        };
        let want = if format == phone::DCT4_NOR {
            phone::NAND
        } else {
            phone::DCT4_NOR
        };
        for (name, k) in others {
            let named =
                stem(&name) == stem(&own) && (want != phone::NAND || ending(&name).as_deref() == Some(NAND_ENDING));
            if named && self.memory_of(k, cx)? == Some(want) {
                return Ok(Some(k));
            }
        }
        Ok(None)
    }

    /// The phone whose NOR or NAND `n` is, its other memory with it where that is open.
    fn flash(&self, n: NodeId, cx: &OpCtx<'_>) -> Result<Flash, Error> {
        let mate = self.mate(n, cx)?;
        let nand_first = self.memory_of(n, cx)? == Some(phone::NAND);
        let (nor, nand) = if nand_first { (mate, Some(n)) } else { (Some(n), mate) };
        let read = |k: Option<NodeId>| -> Result<Option<(Vec<u8>, String)>, Error> {
            k.map(|k| {
                Ok((
                    crate::package::bytes(&self.session, k)?,
                    self.session.path_of(k)?.as_str().to_owned(),
                ))
            })
            .transpose()
        };
        Ok(Flash::of(read(nor)?, read(nand)?))
    }

    /// The flash image `n`, read once for what is asked of it: with its other memory, where that is open.
    fn image(&self, n: NodeId, cx: &OpCtx<'_>) -> Result<Arc<Image>, Error> {
        if let Some((_, i)) = locked(&self.images).iter().find(|(k, _)| *k == n) {
            return Ok(Arc::clone(i));
        }
        let image = Arc::new(Image::read(self.flash(n, cx)?)?);
        let mut kept = locked(&self.images);
        kept.truncate(IMAGES_KEPT.saturating_sub(1));
        kept.insert(0, (n, Arc::clone(&image)));
        Ok(image)
    }

    /// The records and pages of the flash image at `path`.
    fn records(&self, path: &str, cx: &OpCtx<'_>) -> Result<Body, Error> {
        let n = self.session.resolve(path, cx)?;
        let image = self.image(n, cx)?;
        let Some(nor) = image.flash.nor.clone() else {
            return Err(Error::Unsupported {
                format: Some(phone::NAND),
                what: "a NAND holds no records: they are in the phone's NOR".into(),
                missing_feature: None,
            });
        };
        let table = phone::records(&image, &nor);
        Ok(Body::Records(Box::new(table)))
    }

    /// The flash image `b` held against `a`.
    fn compare(&self, a: &str, b: &str, cx: &OpCtx<'_>) -> Result<Body, Error> {
        let (x, y) = (self.session.resolve(a, cx)?, self.session.resolve(b, cx)?);
        let (image_a, image_b) = (self.image(x, cx)?, self.image(y, cx)?);
        let report = phone::compare(
            &Side {
                image: &image_a,
                path: image_a.flash.path(),
            },
            &Side {
                image: &image_b,
                path: image_b.flash.path(),
            },
        );
        Ok(Body::Compare(Box::new(report)))
    }

    /// What `range` of the node at `path` is made of: a flash image, or one of its records.
    fn structure(&self, path: &str, range: ByteRange, cx: &OpCtx<'_>) -> Result<Body, Error> {
        let n = self.session.resolve(path, cx)?;
        let node = self.session.node(n)?;
        // a record is a window of its image: what is known of it is the image's, at its place
        let (image, from) = match (self.in_phone(n, cx)?, &node.origin) {
            (Some(p), Origin::Window { offset, .. }) if !p.files => (p.image, *offset),
            (None, _) => (n, 0),
            _ => return Ok(Body::Structure(structure_of(path, range, Vec::new()))),
        };
        let size = node.source.as_ref().map_or(0, |s| s.len());
        let start = range.start.min(size);
        let end = range.end.min(size).min(start.saturating_add(MAX_STRUCTURE));
        // a NAND's bytes are its phone's after its NOR's
        let read = self.image(image, cx)?;
        let from = from.saturating_add(read.flash.start_of(self.session.path_of(image)?.as_str()).unwrap_or(0));
        let want = start.saturating_add(from)..end.saturating_add(from);
        let whole = from..size.saturating_add(from);
        let mut spans = read.structure(want);
        for s in &mut spans {
            // the runs round a record are not its own
            s.range = ByteRange::new(
                s.range.start.clamp(whole.start, whole.end).saturating_sub(from),
                s.range.end.clamp(whole.start, whole.end).saturating_sub(from),
            );
        }
        spans.retain(|s| !s.range.is_empty());
        Ok(Body::Structure(structure_of(path, range, spans)))
    }

    /// Where `n` is in a phone's flash image: the nearest view of a store above it, or itself.
    fn in_phone(&self, n: NodeId, cx: &OpCtx<'_>) -> Result<Option<InPhone>, Error> {
        let mut at = Some(n);
        while let Some(id) = at {
            let node = self.session.node(id)?;
            if node.kind == NodeKind::View
                && let Some(image) = node.parent
                && let view = node.name.to_string()
                && let view = view.strip_prefix('@').unwrap_or_default()
                && let view = view.split_once(':').map_or(view, |(v, _)| v)
                && let Some(files) = [(phone::FM, true), (phone::CNT, true), (phone::PMM, false)]
                    .iter()
                    .find(|(v, _)| view == *v)
                    .map(|(_, files)| *files)
                && self.memory_of(image, cx)?.is_some()
            {
                return Ok(Some(InPhone { image, files }));
            }
            at = node.parent;
        }
        Ok(None)
    }

    /// The name the flash image of a NOR as read (its view `@die`, [`crate::nor`]) is exported under: the NOR's, a
    /// flash image's (`<NOR> flash image.nor`); `None` for any other node.
    fn flash_image_name(&self, n: NodeId, cx: &OpCtx<'_>) -> Result<Option<String>, Error> {
        let node = self.session.node(n)?;
        let (NodeKind::View, Some(parent)) = (node.kind, node.parent) else {
            return Ok(None);
        };
        if node.name.to_string() != format!("@{}", crate::nor::DIE)
            || !self
                .session
                .interpretation(parent, cx)?
                .is_some_and(|c| c.format == crate::nor::DCT4_NOR_STORED)
        {
            return Ok(None);
        }
        let path = self.session.path_of(parent)?;
        let nor = crate::package::last_segment(path.as_str());
        let stem = nor.rsplit_once('.').map_or(nor, |(s, _)| s);
        Ok(Some(file_name(&format!("{stem} flash image.nor"), None)))
    }

    /// Whether `path` goes on into a store of a person's phone, where its steps are the person's names: such a path is
    /// left out of errors and diagnostics, which a log keeps.
    fn names_a_file(&self, path: &str) -> bool {
        [phone::FM, phone::CNT].iter().any(|v| {
            let Some((_, rest)) = path.split_once(phone::view_path("", v, None).as_str()) else {
                return false;
            };
            // past the view's argument
            let rest = match rest.strip_prefix(':') {
                Some(arg) => arg.find(['/', '!']).and_then(|at| arg.get(at..)).unwrap_or_default(),
                None => rest,
            };
            rest.starts_with(['/', '!']) && rest.len() > 2
        })
    }

    /// The files of the flash image `n` (kept for the next request), marked with those its phone came with where
    /// something says which they are.
    fn phone_files(&self, n: NodeId, cx: &OpCtx<'_>) -> Result<Arc<PhoneFiles>, Error> {
        if let Some(f) = locked(&self.files).get(&n) {
            return Ok(Arc::clone(f));
        }
        let flash = self.flash(n, cx)?;
        let came_with = self.prebuilt(&flash, cx);
        let files = Arc::new(phone::files(&flash, came_with.as_ref())?);
        locked(&self.files).insert(n, Arc::clone(&files));
        Ok(files)
    }

    /// The files the phone of `flash` came with: from the list its exported folder keeps beside the image (`prebuilt.tsv`
    /// over `media/`), else from its build's factory image, where the host keeps one.
    fn prebuilt(&self, flash: &Flash, cx: &OpCtx<'_>) -> Option<PrebuiltSet> {
        let kept = Some(flash.path()).and_then(|p| {
            let (folder, _) = p.rsplit_once('/')?;
            let (phone, media) = folder.rsplit_once('/')?;
            media
                .eq_ignore_ascii_case("media")
                .then(|| format!("{phone}/prebuilt.tsv"))
        });
        let list = kept.and_then(|p| {
            // a folder opened by itself has none: no diagnostic for that
            let quiet = ngfxe_fw_core::ctx::DefaultCtx::default();
            let cx = OpCtx {
                diags: quiet.ctx().diags,
                ..*cx
            };
            let n = self.session.resolve(&p, &cx).ok()?;
            let text = crate::package::bytes(&self.session, n).ok()?;
            PrebuiltSet::from_tsv(std::str::from_utf8(&text).ok()?)
        });
        list.or_else(|| {
            let nor = flash.nand.as_ref().map_or(flash.bytes.len(), |(_, at)| *at);
            let factory = self
                .opener
                .factory_of(flash.bytes.get(..nor).filter(|b| !b.is_empty())?)?;
            Media::open(&factory).ok().map(|m| PrebuiltSet::of(&m))
        })
    }

    fn save_all(&self, path: &str, prebuilt: bool, cx: &OpCtx<'_>) -> Result<(Body, Vec<Vec<u8>>), Error> {
        let n = self.session.resolve(path, cx)?;
        let flash = self.flash(n, cx)?;
        let came_with = self.prebuilt(&flash, cx);
        let zip = phone::archive(&flash, came_with.as_ref(), prebuilt, |done, of| {
            cx.checkpoint(Stage("phone.save"), done, Some(of))
        })?;
        let name = crate::package::last_segment(path);
        let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
        let sha256 = ngfxe_digest::Hex(&ngfxe_digest::sha256(&zip)).to_string();
        Ok((
            Body::Export(ExportBody {
                path: path.to_owned(),
                range: ByteRange::new(0, zip.len() as u64),
                name: file_name(&format!("{stem} files.zip"), None),
                time: None,
                sha256,
            }),
            vec![zip],
        ))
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
                .map(|p| p.as_str().to_owned())
                .filter(|p| !self.names_a_file(p)),
            range: d.span.as_ref().map(|s| range_dto(&s.range)),
            notes: d
                .notes
                .iter()
                .map(|n| n.to_string())
                .filter(|n| !self.names_a_file(n))
                .collect(),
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
        let info = known.then(|| self.session.info(n, cx)).transpose()?;
        let format = info.as_ref().and_then(|i| i.format.as_ref()).map(|c| c.format);
        // a phone's own data: whatever is in its stores, a `.pm` file, a flat PMM
        let class = if matches!(format, Some(PM_FILE | PMM_PAGES)) || self.in_phone(n, cx)?.is_some() {
            node.privacy.max(Privacy::UnitData)
        } else {
            node.privacy
        };
        let info = if let Some(i) = info {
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
                privacy: privacy(class),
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
            privacy: privacy(class),
            origin,
            depth: node.depth,
            info,
        })
    }

    fn read(&self, path: &str, range: ByteRange, cx: &OpCtx<'_>) -> Result<(Body, Vec<Vec<u8>>), Error> {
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
        Ok((
            Body::Read(ReadBody {
                path: path.to_owned(),
                range: ByteRange::new(start, end),
                size,
                holes,
            }),
            vec![buf],
        ))
    }

    fn export(
        &self,
        path: &str,
        range: Option<ByteRange>,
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
        // a phone's file has a name and a time of its own
        let file = match self.in_phone(n, cx)? {
            Some(p) if p.files && range.is_none() => {
                let files = self.phone_files(p.image, cx)?;
                files.files.iter().find(|f| f.path == node.path.as_str()).cloned()
            }
            _ => None,
        };
        // a NOR as read's flash image, whole: under the NOR's name, as a flash image the apps import
        let image = match range {
            None => self.flash_image_name(n, cx)?,
            Some(_) => None,
        };
        let name = file.as_ref().map_or_else(
            || {
                image.unwrap_or_else(|| {
                    let node = crate::package::last_segment(node.path.as_str());
                    file_name(node, range.map(|_| (r.start, r.end)))
                })
            },
            |f| f.save_as.clone(),
        );
        let sha256 = ngfxe_digest::Hex(&ngfxe_digest::sha256(&out)).to_string();
        Ok((
            Body::Export(ExportBody {
                path: path.to_owned(),
                range: ByteRange::new(r.start, r.end),
                name,
                time: file.and_then(|f| f.time),
                sha256,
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
