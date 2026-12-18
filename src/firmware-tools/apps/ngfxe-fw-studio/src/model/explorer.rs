// SPDX-License-Identifier: MPL-2.0

//! The explorer's state: the open roots and what is known of each node (record, children, identity, die map,
//! diagnostics), the tree as the user expanded it, flattened ([`Explorer::rows`]), the selection, the hex view's pages
//! and the jobs. The core calls its methods; [`Explorer::poll`] applies what the backend answered.
//!
//! Requests go by path through the [`Backend`] and are remembered by id; an answer no longer wanted (a node closed, a
//! view scrolled away) is dropped. A listing never interprets a child: only the rows in view ask for their `Info`
//! ([`Explorer::want_info`]), at most [`INFO_IN_FLIGHT`] at a time. A node whose bytes are a DCT-4 MCU image or die
//! gets its regions as child rows from the engine's `Die` answer; a region is shown and exported as its range of the
//! node.
//!
//! Privacy: a phone's files are listed and shown like any other; a line of the log, a notice and a job name none of them
//! (`phone`).
//!
//! This file holds [`Explorer`], its rows, requests and jobs; each submodule adds an `impl Explorer`:
//!
//! | Part | What |
//! |---|---|
//! | `reads` | what the UI reads, the finished exports taken and saved, a line said |
//! | `requests` | the requests, sent by path and remembered by id |
//! | `actions` | what the user does: select, toggle, a row clicked, an export, the jobs |
//! | `phone` | a phone's flash image: its files and records, a file's bytes, the files saved |
//! | `answers` | what came back: the clock, the poll, the diagnostics, the answer per request kind |
//! | `tree` | the tree: the rows flattened, each row's view, the roots settled, the state as JSON |

mod actions;
mod answers;
mod phone;
mod reads;
mod requests;
mod tree;

pub use phone::{is_record, other_memory};

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

use ngfxe_fw_proto::die::DieReport;
use ngfxe_fw_proto::phone::{DCT4_NOR, PhoneCompare, PhoneFiles, PhoneRecords};
use ngfxe_fw_proto::studio::{Badge, JobState, Row, RowKind, Tone};
use ngfxe_fw_proto::{
    Answer, Body, Capabilities, DiagnosticDto, ErrorDoc, Event, IdentifyRecord, Listing, NodeRecord, Page, ReqId,
    Request, RootSpec, Status, Terminal,
};
use serde_json::json;

use crate::backend::{Backend, BackendMsg, Notice};
use crate::model::hexpages::{HexModel, HexTarget, PageData};
use crate::model::log::LogTail;
use crate::model::paths::{DeepLink, ancestors, human, last_segment};

/// `Info` requests for the rows in view, at most this many at a time.
pub const INFO_IN_FLIGHT: usize = 8;
/// Children listed per page.
pub const CHILD_PAGE: u32 = 1_000;
/// Diagnostics kept for the panel.
pub const DIAG_KEEP: usize = 2_000;
/// Requests kept in the trace.
pub const TRACE_KEEP: usize = 64;

/// Something asked for: not yet, on its way, done, failed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Fetch<T> {
    /// Not asked.
    #[default]
    NotAsked,
    /// On its way.
    Loading(ReqId),
    /// Here.
    Done(T),
    /// Refused or failed.
    Failed(ErrorDoc),
}

impl<T> Fetch<T> {
    /// The value, when here.
    #[must_use]
    pub fn done(&self) -> Option<&T> {
        match self {
            Fetch::Done(t) => Some(t),
            _ => None,
        }
    }

    /// Whether it is on its way.
    #[must_use]
    pub fn loading(&self) -> bool {
        matches!(self, Fetch::Loading(_))
    }

    /// Whether it settled (here or failed).
    #[must_use]
    pub fn settled(&self) -> bool {
        matches!(self, Fetch::Done(_) | Fetch::Failed(_))
    }
}

/// What is known of one node.
#[derive(Clone, Debug)]
pub struct NodeState {
    /// Its record (a listing's until an `Info` interprets it).
    pub record: NodeRecord,
    /// An `Info` on its way.
    pub info: Option<ReqId>,
    /// The `Info` failed.
    pub info_error: Option<ErrorDoc>,
    /// Its children, as listed (pages appended).
    pub children: Fetch<Listing>,
    /// What `ngfxe-fw identify` says of it.
    pub identify: Fetch<Box<IdentifyRecord>>,
    /// Its die map, when it is a DCT-4 image or die.
    pub die: Fetch<Box<DieReport>>,
    /// Its files, when it is a phone's flash image.
    pub files: Fetch<Box<PhoneFiles>>,
    /// Its records, when it is one.
    pub records: Fetch<Box<PhoneRecords>>,
    /// Diagnostics its requests' work emitted about it.
    pub diagnostics: Vec<DiagnosticDto>,
}

impl NodeState {
    /// A node known by its path only (a deep link's ancestor, before its parent's listing names it).
    fn placeholder(path: &str) -> NodeState {
        NodeState::new(NodeRecord {
            path: path.to_owned(),
            name: last_segment(path).to_owned(),
            kind: ngfxe_fw_proto::NodeKindDto::Entry,
            size: None,
            privacy: ngfxe_fw_proto::PrivacyDto::Private,
            origin: ngfxe_fw_proto::OriginDto::default(),
            depth: 0,
            info: None,
        })
    }

    fn new(record: NodeRecord) -> NodeState {
        NodeState {
            record,
            info: None,
            info_error: None,
            children: Fetch::NotAsked,
            identify: Fetch::NotAsked,
            die: Fetch::NotAsked,
            files: Fetch::NotAsked,
            records: Fetch::NotAsked,
            diagnostics: Vec::new(),
        }
    }

    /// Whether its record is interpreted.
    #[must_use]
    pub fn interpreted(&self) -> bool {
        self.record.info.is_some()
    }

    /// Whether it may have child rows: children in the graph, or a die map (asked or possible). A record interpreted
    /// by an earlier request has no child count; then its listing says, or before that its `tree` facet (an
    /// installer's `Disk1` folder).
    #[must_use]
    pub fn expandable(&self) -> bool {
        let listed = self.children.done().map(|l| l.total > 0);
        let graph = match &self.record.info {
            Some(i) => match i.children {
                Some(n) => n > 0,
                None => listed.unwrap_or_else(|| i.facets.contains(&ngfxe_fw_proto::FacetDto::Tree)),
            },
            None => self.record.size.is_none(),
        };
        let listed = listed.unwrap_or(false);
        let die = match &self.die {
            Fetch::Done(d) => !d.regions.is_empty(),
            Fetch::Failed(_) => false,
            _ => self.may_be_die(),
        };
        graph || listed || die
    }

    /// Whether it might be a DCT-4 image or die: a phone's flash image, bytes the registry does not recognise (a flat MCU
    /// image), or identify found MCU facts.
    #[must_use]
    pub fn may_be_die(&self) -> bool {
        if self.identify.done().is_some_and(|i| i.mcu.is_some()) {
            return true;
        }
        self.record.size.is_some_and(|s| s >= 0x1_0000)
            && self.record.info.as_ref().is_some_and(|i| match &i.format {
                Some(f) => f.id == DCT4_NOR,
                None => i.children.is_none_or(|n| n == 0),
            })
    }
}

/// What is selected.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Sel {
    /// A node, by path.
    Node(String),
    /// A region of a die node: the node and the region's index in its die map.
    Region(String, usize),
}

impl Sel {
    /// The node it is (or is of).
    #[must_use]
    pub fn path(&self) -> &str {
        match self {
            Sel::Node(p) | Sel::Region(p, _) => p,
        }
    }
}

/// One row of the flattened tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RowKey {
    /// A node.
    Node(String, usize),
    /// A region of a die node.
    Region(String, usize, usize),
    /// The rest of a node's children, not listed yet.
    More(String, usize),
    /// A node's children on their way.
    Loading(String, usize),
    /// A node's children failed.
    Failed(String, usize),
}

impl RowKey {
    /// Its depth.
    #[must_use]
    pub fn depth(&self) -> usize {
        match self {
            RowKey::Node(_, d) | RowKey::More(_, d) | RowKey::Loading(_, d) | RowKey::Failed(_, d) => *d,
            RowKey::Region(_, _, d) => *d,
        }
    }
}

/// An export job.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Job {
    /// Its request.
    pub id: ReqId,
    /// What it exports (the job's label).
    pub label: String,
    /// What its line calls the file, for one of a phone's: never its name.
    pub file: Option<String>,
    /// Where it goes.
    pub dest: Dest,
    /// Bytes done and in total.
    pub progress: (u64, Option<u64>),
    /// Its state.
    pub state: JobState,
}

/// Where an export goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dest {
    /// A host file, chosen before (native; private).
    File(String),
    /// A download under the engine's suggested name (the web).
    Download,
}

/// A finished export for the host to write or hand over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finished {
    /// The job.
    pub id: ReqId,
    /// Where it goes.
    pub dest: Dest,
    /// The engine's suggested file name.
    pub name: String,
    /// What a line about it calls it: the name, or for a phone's file what stands for it.
    pub called: String,
    /// The time the phone gave it, for a phone's file (`2004-12-07T18:03:00`).
    pub time: Option<String>,
    /// The bytes.
    pub bytes: Vec<u8>,
    /// Their SHA-256.
    pub sha256: String,
}

#[derive(Clone, Debug)]
enum Pending {
    /// `beside`: opened as the other memory of a phone the person opened, and left unselected; `mate`: that memory, opened
    /// once this file is.
    Open {
        label: String,
        started: f64,
        beside: bool,
        mate: Option<String>,
    },
    Info(String),
    Children(String),
    Identify(String),
    Die(String),
    Files(String),
    Records(String),
    Preview(String),
    Structure,
    Compare,
    Read(u64),
    Export,
    Close(String),
}

/// Open → tree shown, measured for a root.
#[derive(Clone, Debug, PartialEq)]
pub struct Timing {
    /// The root (private).
    pub root: String,
    /// Milliseconds from the open request to the frame its first rows showed in.
    pub open_to_tree_ms: f64,
}

/// The explorer.
pub struct Explorer {
    backend: Box<dyn Backend>,
    roots: Vec<String>,
    nodes: BTreeMap<String, NodeState>,
    pending: BTreeMap<ReqId, Pending>,
    expanded: BTreeSet<String>,
    selection: Option<Sel>,
    rows: Vec<RowKey>,
    rows_dirty: bool,
    /// The hex view.
    pub hex: HexModel,
    /// The jobs, newest last.
    pub jobs: Vec<Job>,
    finished: Vec<Finished>,
    /// Messages for the user.
    pub log: LogTail,
    /// Diagnostics received, newest last.
    pub diagnostics: VecDeque<DiagnosticDto>,
    /// Diagnostics received in all (those dropped from the front included).
    pub diagnostics_total: u64,
    caps: Option<Arc<Capabilities>>,
    previews: Vec<(String, Result<Vec<u8>, String>)>,
    structure: Option<phone::Structured>,
    compared: Option<phone::Compared>,
    /// How often an image's files or records changed: the page is sent them again when it differs.
    pub phone_changes: u64,
    deep: Vec<DeepLink>,
    measuring: BTreeMap<String, f64>,
    /// Open → tree shown, per root opened.
    pub timings: Vec<Timing>,
    scroll_to: Option<usize>,
    now: f64,
    clock: Box<dyn Fn() -> f64>,
    notice: Option<String>,
    pending_select: Option<String>,
    /// A deep link's node selected, to be brought into view once its row is listed (its record can come before its
    /// parent's listing).
    pending_scroll: Option<String>,
    sent_at: BTreeMap<ReqId, (&'static str, f64)>,
    /// The last requests: method, sent and done (ms, the explorer's clock), newest last.
    pub trace: VecDeque<(&'static str, f64, f64)>,
}

fn is_ok(t: &Terminal) -> Result<&Body, &ErrorDoc> {
    match t {
        Terminal::Ok(r) => Ok(&r.body),
        Terminal::Err(e) => Err(e),
    }
}

impl Explorer {
    /// An explorer over `backend`.
    #[must_use]
    pub fn new(backend: Box<dyn Backend>) -> Explorer {
        Explorer {
            backend,
            roots: Vec::new(),
            nodes: BTreeMap::new(),
            pending: BTreeMap::new(),
            expanded: BTreeSet::new(),
            selection: None,
            rows: Vec::new(),
            rows_dirty: false,
            hex: HexModel::default(),
            jobs: Vec::new(),
            finished: Vec::new(),
            log: LogTail::new(500),
            diagnostics: VecDeque::new(),
            diagnostics_total: 0,
            caps: None,
            previews: Vec::new(),
            structure: None,
            compared: None,
            phone_changes: 0,
            deep: Vec::new(),
            measuring: BTreeMap::new(),
            timings: Vec::new(),
            scroll_to: None,
            now: 0.0,
            clock: Box::new(|| 0.0),
            notice: None,
            pending_select: None,
            pending_scroll: None,
            sent_at: BTreeMap::new(),
            trace: VecDeque::new(),
        }
    }
}
