// SPDX-License-Identifier: MPL-2.0

//! The session: the node arena, lazy interpretation (probe → rank → open), namespaces, children and path resolution.
//!
//! A node's children come from sites: the root directory of a file's interpretation (reached with the descent `!/`); a
//! directory's items and set views (attached with `/`); a namespace's root (a set view's, or a container's that a view
//! carries, attached with `/`). A child is created once, when first listed or resolved, and keeps its `NodeId` for the
//! life of its namespace.
//!
//! This file holds the vocabulary (the session, its nodes, slots, sites and interpretations, the drive's context, the
//! sibling lookup, the resolver) and its construction; the rest:
//! | Part | What |
//! |---|---|
//! | `arena` | the roots opened and closed, the nodes' records, paths and bytes, the ancestor loop |
//! | `interp` | lazy interpretation: probe, rank, open; the namespace it builds, its shared streams, the siblings |
//! | `listing` | the listings: a node's sites and children, the set views, each child made once |
//! | `info` | a node's outcome, integrity, facets and the forcing snapshot |
//! | `resolve` | path resolution against the open roots and a site's children |
//! | `members` | member resolution for a set format bound to one directory |

mod arena;
mod info;
mod interp;
mod listing;
mod members;
mod resolve;

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, RwLock};

use ngfxe_bytes::{Cost, SourceUid};
use ngfxe_digest::Sha256;
use ngfxe_fw_core::diag::codes;
use ngfxe_fw_core::entry::{Entry, EntryKind, EntryOrigin, EntrySource, Name, NameEnc, PartRef, path_components};
use ngfxe_fw_core::format::{
    Candidate, Container, DirEntryView, DirView, MemberResolver, MemberScope, Probe, SiblingInfo, SiblingLookup,
    ViewDesc,
};
use ngfxe_fw_core::{
    Check, Diagnostic, Error, FacetKind, FacetSet, FormatId, Guard, Integrity, Limits, MemberId, NodeId, OpCtx,
    Outcome, Privacy, Source,
};

use crate::host::HostServices;
use crate::materialize::{Accounting, BudgetDrive, MatEnv, materialize};
use crate::node::{ChildPage, Node, NodeInfo, NodeKind, Origin};
use crate::path::{NodePath, Token, escape_host, parse_inner, render_descent, render_entry, render_view, split};
use crate::registry::{Ranked, Registry};

/// The probe window at each end of a node.
pub const PROBE_WINDOW: usize = 64 * 1024;
/// The sibling head a set probe sees.
const SIBLING_HEAD: usize = 4 * 1024;
/// At most this many candidates are tried.
const MAX_ATTEMPTS: usize = 3;

/// A session's configuration.
#[derive(Clone, Debug)]
pub struct Config {
    /// The limits of reads made without an operation context (sources read directly) and the session budget.
    pub limits: Limits,
    /// Streams of this length or more are materialised into the spill store rather than memory (64 MiB).
    pub spill_threshold: u64,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            limits: Limits::desktop(),
            spill_threshold: 64 << 20,
        }
    }
}

// ---- namespaces ---------------------------------------------------------------------------------------------------

/// How a namespace's top-level children hang off its owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Attach {
    /// Through a format descent: `!/`, or `![id]/` for a forced interpretation.
    Descended(Option<FormatId>),
    /// Directly (`/`): set views, containers a view carries.
    Attached,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Item {
    Dir(usize),
    Entry(usize),
}

struct DirInfo {
    name: Name,
    parent: usize,
    items: Vec<Item>,
    subdirs: BTreeMap<String, usize>,
}

/// One set format that matched a directory.
#[derive(Clone)]
struct SetMatch {
    set: usize,
    candidate: Candidate,
}

struct Namespace {
    /// The node whose bytes the container parsed (origins are relative to it), or the node that carries it; set
    /// once, right after that node is created.
    owner: AtomicU64,
    format: Option<Candidate>,
    container: Arc<dyn Container>,
    /// Set namespaces: member ids (indices) → nodes.
    members: Vec<NodeId>,
    dirs: Vec<DirInfo>,
    /// Entry index → (dir, item index).
    entry_site: Vec<(usize, usize)>,
    views: Vec<ViewDesc>,
    kids: Vec<Mutex<Vec<Option<NodeId>>>>,
    set_views: Vec<OnceLock<Vec<SetMatch>>>,
    dir_nodes: Vec<Mutex<Option<NodeId>>>,
    /// The path prefix of top-level children.
    base_path: String,
    /// Descents at the children's level.
    depth: u32,
    privacy: Privacy,
    /// The root the namespace belongs to.
    root: NodeId,
    /// The container's shared streams, each materialised once on first use.
    shared: Mutex<BTreeMap<u32, Source>>,
}

impl Namespace {
    fn dir(&self, d: usize) -> Option<&DirInfo> {
        self.dirs.get(d)
    }

    fn owner(&self) -> NodeId {
        NodeId(self.owner.load(Ordering::Acquire))
    }

    fn set_owner(&self, id: NodeId) {
        self.owner.store(id.0, Ordering::Release);
    }

    fn root(&self) -> NodeId {
        self.root
    }
}

/// Where a listing comes from: a directory of a namespace.
#[derive(Clone)]
struct Site(Arc<Namespace>, usize);

#[derive(Clone, Debug)]
enum Kid {
    ContainerView(usize),
    SetView(usize),
    Item(Item),
}

// ---- per-node state -----------------------------------------------------------------------------------------------

enum Place {
    /// A file: its interpretation's root.
    Bytes,
    /// A directory of a namespace.
    Dir(Arc<Namespace>, usize),
    /// A namespace attached to this node.
    Given(Arc<Namespace>),
    /// Nothing below it.
    Empty,
}

struct Interp {
    format: Option<Candidate>,
    ns: Option<Arc<Namespace>>,
    outcome: Outcome,
    checks: Vec<Check>,
}

struct Cells {
    root: NodeId,
    place: Place,
    entry_checks: Vec<Check>,
    /// The candidate a set view was opened with (its node's "format").
    view_format: Option<Candidate>,
    interp: Mutex<BTreeMap<Option<FormatId>, Arc<Interp>>>,
    fingerprint: OnceLock<[u8; 32]>,
}

struct Slot {
    node: Arc<Node>,
    cells: Cells,
}

/// A session over firmware inputs. `Send + Sync`: every cache is behind a lock or a once-cell, and no session-wide lock
/// is held while a container or a format runs.
pub struct Session {
    cfg: Config,
    host: HostServices,
    registry: Arc<Registry>,
    acct: Arc<Accounting>,
    next_uid: AtomicU64,
    arena: RwLock<Vec<Option<Arc<Slot>>>>,
    roots: Mutex<Vec<(String, NodeId)>>,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session")
            .field("nodes", &self.arena.read().map_or(0, |a| a.iter().flatten().count()))
            .field("roots", &self.roots.lock().map_or(0, |r| r.len()))
            .field("registry", &self.registry)
            .finish_non_exhaustive()
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn bound(mut d: Diagnostic, node: NodeId) -> Diagnostic {
    d.bind(node);
    d
}

impl Session {
    /// A session with `registry` (the facade supplies its default registry).
    ///
    /// # Errors
    /// None; the signature leaves room for a configuration a session refuses.
    pub fn new(cfg: Config, host: HostServices, registry: Arc<Registry>) -> Result<Session, Error> {
        Ok(Session {
            acct: Arc::new(Accounting::new(cfg.limits)),
            cfg,
            host,
            registry,
            next_uid: AtomicU64::new(1),
            arena: RwLock::new(Vec::new()),
            roots: Mutex::new(Vec::new()),
        })
    }

    /// The registry.
    #[must_use]
    pub fn registry(&self) -> &Registry {
        &self.registry
    }

    fn env(&self) -> MatEnv {
        MatEnv {
            acct: Arc::clone(&self.acct),
            spill: Arc::clone(&self.host.spill),
            spill_threshold: self.cfg.spill_threshold,
            uid: SourceUid(self.next_uid.fetch_add(1, Ordering::Relaxed)),
        }
    }

    fn slot(&self, n: NodeId) -> Result<Arc<Slot>, Error> {
        let i = usize::try_from(n.0.wrapping_sub(1)).unwrap_or(usize::MAX);
        self.arena
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(i)
            .cloned()
            .flatten()
            .ok_or(Error::InvalidArg {
                what: "a stale or unknown node id",
            })
    }

    fn insert(&self, make: impl FnOnce(NodeId) -> (Node, Cells)) -> NodeId {
        let mut a = self.arena.write().unwrap_or_else(PoisonError::into_inner);
        let id = NodeId((a.len() as u64).saturating_add(1));
        let (node, cells) = make(id);
        a.push(Some(Arc::new(Slot {
            node: Arc::new(node),
            cells,
        })));
        id
    }

    fn cells(root: NodeId, place: Place) -> Cells {
        Cells {
            root,
            place,
            entry_checks: Vec::new(),
            view_format: None,
            interp: Mutex::new(BTreeMap::new()),
            fingerprint: OnceLock::new(),
        }
    }

    fn add_root(&self, name: &str) -> Result<(), Error> {
        let roots = lock(&self.roots);
        if roots.iter().any(|(h, _)| h == name) {
            return Err(Error::InvalidArg {
                what: "a root of that name is already open",
            });
        }
        Ok(())
    }

    pub(crate) fn accounting(&self) -> &Accounting {
        &self.acct
    }
}

/// The first entry of `dir` whose leaf name is `name`, in any case: its item index in the directory and its entry index.
fn find_leaf(dir: &DirInfo, entries: &[Entry], name: &str) -> Option<(usize, usize)> {
    let lower = name.to_lowercase();
    dir.items.iter().enumerate().find_map(|(i, it)| match *it {
        Item::Entry(e) if leaf_name(entries.get(e)).display().to_lowercase() == lower => Some((i, e)),
        _ => None,
    })
}

/// The leaf of an entry's name (its last path component), or a synthetic name for an empty one.
fn leaf_name(e: Option<&Entry>) -> Name {
    let Some(e) = e else {
        return Name::synthetic("?");
    };
    let comps = path_components(e.name.display());
    match comps.last() {
        None => Name::synthetic("unnamed"),
        Some(last) if comps.len() == 1 && last == e.name.display() => e.name.clone(),
        Some(last) => {
            let enc = e.name.enc();
            if matches!(enc, NameEnc::Ascii | NameEnc::Cp437 | NameEnc::Cp1252 | NameEnc::Utf8) {
                let raw = e.name.raw();
                let start = raw
                    .iter()
                    .rposition(|&b| b == b'/' || b == b'\\')
                    .map_or(0, |p| p.saturating_add(1));
                Name::decode(raw.get(start..).unwrap_or_default(), enc)
            } else {
                Name::utf8(last)
            }
        }
    }
}

/// A [`DriveCtx`](ngfxe_bytes::DriveCtx) owning what it needs, for drives started by the session under an operation.
struct DriveOwned {
    acct: Arc<Accounting>,
    limits: Limits,
    cancel: ngfxe_fw_core::Cancel,
}

/// Sibling lookup for a probe: the node's own directory, case-insensitive.
struct Siblings<'a> {
    session: &'a Session,
    site: Option<(Arc<Namespace>, usize)>,
    ctx: &'a OpCtx<'a>,
}

/// Member resolution for a set format bound to one directory.
struct Resolver<'a> {
    session: &'a Session,
    ns: Arc<Namespace>,
    dir: usize,
    ctx: &'a OpCtx<'a>,
    members: Mutex<Vec<NodeId>>,
}

// A session is shared across threads natively (every cache is behind a lock or a once-cell).
#[cfg(not(target_arch = "wasm32"))]
const _: fn() = || {
    fn is<T: Send + Sync>() {}
    is::<Session>();
};
