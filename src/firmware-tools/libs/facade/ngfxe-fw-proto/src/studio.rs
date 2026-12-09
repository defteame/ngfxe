// SPDX-License-Identifier: MPL-2.0

//! The firmware studio's protocol (`ngfxe.fw.studio/1`; `docs/architecture/apps.md#the-firmware-tools-and-their-studio`):
//! what the studio's page says to its core ([`Command`]) and what the core answers ([`Event`]). Serde types, JSON on
//! the wire; `cargo xtask gen ts` writes their TypeScript to the studio client's `src/generated/studio.ts`.
//!
//! The wire is the emulator's envelope: page → core `{ protocol: 1, command, files? }`, core → page `{ protocol: 1,
//! event, bytes? }` ([`CommandEnvelope`], [`EventEnvelope`]). Enums are tagged by `type`, fields as in Rust, 64-bit
//! counts as numbers (exact below 2^53, which no file reaches). Large data travels beside the JSON: the browser's
//! `File`s beside an `open` ([`Input::File`] names them by index), an export's bytes beside a `download`. The page
//! carries no firmware bytes but a hex window's (a screen's worth) and a download's.
//!
//! The views are windows: the page says which tree rows ([`Command::TreeView`]) and hex rows ([`Command::HexView`]) are
//! in view, and the core answers those ([`Event::Tree`], [`Event::Hex`]) and again whenever they change; the
//! selection's facts come whole ([`Event::Selection`]), as the engine's DTOs.
//!
//! The hosts differ only by the [`Capability`]s the core announces in [`Event::Ready`]; the page offers a feature
//! because its host has it, never by asking which host it is.
//!
//! What a person opens is shown whole. The log, the notices and the jobs name no file of a person's phone: people paste
//! those into reports.

#![cfg_attr(
    feature = "ts",
    allow(
        clippy::large_stack_frames,
        reason = "ts-rs's derive builds a large type's declaration in one frame (Event 28-32 KiB, Command 24-28 KiB); \
                  the feature is the generator's alone"
    )
)]

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use serde::{Deserialize, Serialize};

use crate::die::DieReport;
use crate::frame::{Capabilities, ErrorDoc};
use crate::identify::IdentifyRecord;
use crate::node::{DiagnosticDto, NodeRecord};
use crate::phone::{HexSpan, PhoneCompare, PhoneFiles, PhoneRecords};

/// The studio protocol's version: the page's client and the core must agree on it.
pub const STUDIO_PROTOCOL: u32 = 1;

/// The schema id of the studio protocol (`ngfxe.<track>.<name>/<major>`).
pub const STUDIO_SCHEMA: &str = "ngfxe.fw.studio/1";

/// A command on the wire: `{ protocol: 1, command: {...} }` (the `File`s of an `open` travel beside it).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct CommandEnvelope {
    /// [`STUDIO_PROTOCOL`].
    pub protocol: u32,
    /// The command.
    pub command: Command,
}

/// An event on the wire: `{ protocol: 1, event: {...} }` (a download's bytes travel beside it).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct EventEnvelope {
    /// [`STUDIO_PROTOCOL`].
    pub protocol: u32,
    /// The event.
    pub event: Event,
}

/// An input to open.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(untagged)]
pub enum Input {
    /// The `file`-th `File` beside the command (the browser: a pick or a drop; capability `page_files`).
    File {
        /// Its index among the files beside.
        file: u32,
    },
    /// A host path, with the node to show after `#` (`PATH[#NODE]`; capability `host_paths`; private).
    Path {
        /// The path.
        path: String,
    },
}

/// A key the explorer's tree takes (the arrows and Enter, and the WAI-ARIA tree's Home, End and pages).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum NavKey {
    /// The row above.
    Up,
    /// The row below.
    Down,
    /// Collapses an expanded node, else goes to its parent.
    Left,
    /// Expands a closed node, else goes to its first child.
    Right,
    /// Expands or collapses.
    Enter,
    /// The first row.
    Home,
    /// The last row.
    End,
    /// A page of rows up.
    PageUp,
    /// A page of rows down.
    PageDown,
}

/// What the page says to the core.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Command {
    /// The page is there: answered by [`Event::Ready`], then every view afresh.
    Hello {
        /// The page's [`STUDIO_PROTOCOL`].
        protocol: u32,
    },
    /// Opens inputs: files beside the command, or host paths (`PATH[#NODE]`: the file opened, the node shown).
    Open {
        /// The inputs.
        inputs: Vec<Input>,
    },
    /// The host's open dialog; what is picked is opened (capability `host_dialogs`).
    Pick,
    /// Files dropped on the host's window, by their paths (capability `host_paths`).
    Drop {
        /// The paths (private).
        paths: Vec<String>,
    },
    /// Closes the root that holds `path` (the longest root prefix: *Close its file*).
    Close {
        /// A node of the root (private).
        path: String,
    },
    /// The tree rows in view (with the page's overscan): answered by [`Event::Tree`].
    TreeView {
        /// The first row.
        first: u64,
        /// How many.
        count: u32,
    },
    /// A click on a row: selects a node or a region, or lists the next page on a "… more" row.
    SelectRow {
        /// The row.
        row: u64,
    },
    /// Expands or collapses a row (its disclosure, a double click).
    ToggleRow {
        /// The row.
        row: u64,
    },
    /// Selects a node by its path, or a region of its die map by index (the Die view's strip and table).
    Select {
        /// The node (private).
        path: String,
        /// The region's index in the node's die map.
        #[serde(default)]
        region: Option<u32>,
    },
    /// A key in the tree.
    Nav {
        /// The key.
        key: NavKey,
    },
    /// The hex rows in view: answered by [`Event::Hex`].
    HexView {
        /// The first row.
        top: u64,
        /// How many.
        rows: u32,
        /// Bytes a row: 8, 16 or 32.
        cols: u8,
    },
    /// Go to an offset or an address (`0x…` hex, else decimal, `_` allowed; at or above the view's base an address), or in a
    /// phone's flash image to a record by its reference (`158/73`).
    HexGoto {
        /// What the person typed.
        text: String,
    },
    /// Exports the selection (a node whole, a region as its range) where the host's save dialog says (`saves`), or as a
    /// download (`downloads`).
    Export,
    /// The records of the phone's flash image the selection is in: answered by [`Event::Records`].
    Records,
    /// The bytes of a file or a record of a phone's flash image, for its preview or a comparison: answered by
    /// [`Event::FileBytes`].
    FileBytes {
        /// The node (private).
        path: String,
    },
    /// Saves one file of a phone's flash image under its safe name, where the host's save dialog says or as a download.
    SaveFile {
        /// The file's node (private).
        path: String,
    },
    /// Saves every file of the phone's flash image the selection is in as one archive.
    SaveAll {
        /// With the files that came with the phone.
        prebuilt: bool,
    },
    /// Holds the phone's flash image `b` against `a`: answered by [`Event::Compare`].
    Compare {
        /// The first image (private).
        a: String,
        /// The second.
        b: String,
    },
    /// Cancels a job.
    CancelJob {
        /// The job.
        id: u64,
    },
    /// Drops the finished jobs from the list.
    ClearJobs,
    /// The die cache's dies: answered by [`Event::Cached`] (capability `die_cache`).
    ListCached,
    /// *Quit*: the host closes its window (capability `quit`).
    CloseWindow,
    /// The explorer's state as JSON, for the test drivers: answered by [`Event::Probe`] (capability `probe`).
    Probe,
}

/// What the core's host can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    /// The system's open and save dialogs ([`Command::Pick`]; an export asks where first).
    HostDialogs,
    /// Inputs by host path: drops, deep links, the recent list, the die cache.
    HostPaths,
    /// The page's picks and drops go as `File`s beside [`Command::Open`].
    PageFiles,
    /// An export is written where the save dialog said, and the job says where.
    Saves,
    /// An export comes back as [`Event::Download`], its bytes beside.
    Downloads,
    /// The recent inputs, kept by the host (at most 10 host paths, private).
    Recent,
    /// The die cache's dies ([`Command::ListCached`]).
    DieCache,
    /// *Quit* closes the window ([`Command::CloseWindow`]).
    Quit,
    /// [`Command::Probe`] answered (the test drivers').
    Probe,
}

/// A badge's tone; the page picks the colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum Tone {
    /// Good.
    Ok,
    /// Needs attention.
    Warn,
    /// Wrong.
    Err,
    /// Neutral.
    Dim,
    /// A phone's own data.
    Privacy,
}

/// A badge of a tree row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Badge {
    /// Its text (`S`, `~`, `unit data`, `die`, …).
    pub text: String,
    /// Its tone.
    pub tone: Tone,
    /// What it means.
    pub tip: String,
}

/// What a tree row is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum RowKind {
    /// A node.
    #[default]
    Node,
    /// A region of a die node.
    Region,
    /// The rest of a node's children, not listed yet ("… N more").
    More,
    /// A node's children on their way ("Listing…").
    Listing,
    /// A node's children failed ("cannot list: …").
    Failed,
}

/// A tree row as the page draws it (the model's row, rendered in the core: the core holds the nodes).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Row {
    /// What it is.
    pub kind: RowKind,
    /// Its depth (0: a root).
    pub depth: u32,
    /// Its text (private: a node's name).
    pub label: String,
    /// A dimmer text after it (a format and a size; a region's address and size).
    pub detail: String,
    /// It has, or may have, children.
    pub expandable: bool,
    /// Its children show.
    pub expanded: bool,
    /// Something is on its way for it.
    pub loading: bool,
    /// It is the selection.
    pub selected: bool,
    /// A node that is a container's or a set's view, not a stored entry (a region, a listing's rest, a listing on
    /// its way and a listing that failed are told apart by `kind`).
    pub view: bool,
    /// Its badges.
    pub badges: Vec<Badge>,
    /// Its tooltip (a node's path, private; a region's note).
    pub tip: String,
}

/// Where a fetch of one of the selection's facts stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum FetchState {
    /// Not asked (nothing to ask: a directory has no bytes to identify, a node no die map).
    #[default]
    NotAsked,
    /// On its way.
    Loading,
    /// Here: `value`.
    Done,
    /// Refused or failed: `error`.
    Failed,
}

/// One of the selection's facts: where its fetch stands, and the value or the error.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Fetched<T> {
    /// Where it stands.
    pub state: FetchState,
    /// The value, when here (boxed: an identify record or a die map is large).
    pub value: Option<Box<T>>,
    /// Why not, when it failed.
    pub error: Option<ErrorDoc>,
}

impl<T> Default for Fetched<T> {
    fn default() -> Self {
        Fetched {
            state: FetchState::NotAsked,
            value: None,
            error: None,
        }
    }
}

/// The selection and what is known of its node: the Details and Die views draw it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SelectionView {
    /// The node (private).
    pub path: String,
    /// A region of its die map, by index, when a region is selected.
    pub region: Option<u32>,
    /// Its record (interpreted once `info` is there).
    pub record: Box<NodeRecord>,
    /// Its interpretation is on its way.
    pub interpreting: bool,
    /// Its interpretation failed.
    pub info_error: Option<ErrorDoc>,
    /// What `ngfxe-fw identify` says of it.
    pub identify: Fetched<IdentifyRecord>,
    /// Its die map (a DCT-4 MCU image or die).
    pub die: Fetched<DieReport>,
    /// The diagnostics its requests' work emitted about it.
    pub diagnostics: Vec<DiagnosticDto>,
    /// The phone's flash image it is, or is in (private): whose files [`Event::Files`] lists.
    pub image: Option<String>,
}

/// The rows of the hex view the page asked for, and what each byte is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct HexWindow {
    /// The node shown (private).
    pub path: String,
    /// The node offset of the view's first byte (a region's start; 0 for a node).
    pub start: u64,
    /// The view's length.
    pub len: u64,
    /// The address the address column gives the view's first byte (a die's flash address; else 0).
    pub address: u64,
    /// The first row of the window.
    pub top: u64,
    /// Bytes a row.
    pub cols: u8,
    /// Rows in the window.
    pub rows: u32,
    /// The byte under the cursor (a view offset), when there is one.
    pub cursor: Option<u64>,
    /// The page must take `top` and `cursor` as its own: the answer of a go-to, or a new target.
    pub jumped: bool,
    /// The window's bytes, `rows × cols` from `top × cols` (fewer at the end); a hole or a missing byte is 0.
    pub bytes: Vec<u8>,
    /// One character a byte: `d` a byte, `h` never written (a hole), `-` not read yet.
    pub marks: String,
    /// What the window's bytes are made of, in a phone's flash image or one of its records (view offsets); none yet, or
    /// nothing known.
    pub spans: Vec<HexSpan>,
    /// The first page read that failed.
    pub failure: Option<ErrorDoc>,
}

/// A phone's flash image that is open.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ImageRef {
    /// Its node (private).
    pub path: String,
    /// Its name.
    pub name: String,
}

/// Where a job stands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum JobState {
    /// Running.
    Running,
    /// Done: what happened to the bytes.
    Done {
        /// The description.
        text: String,
        /// Written to a file by the host.
        #[serde(default, skip_serializing_if = "core::ops::Not::not")]
        #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
        written: bool,
    },
    /// Failed.
    Failed {
        /// Why.
        why: String,
    },
    /// Cancelled.
    Cancelled,
}

/// An export job.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct JobView {
    /// Its id (for [`Command::CancelJob`]).
    pub id: u64,
    /// What it exports.
    pub label: String,
    /// Bytes done.
    pub done: u64,
    /// Bytes in total, when known.
    pub total: Option<u64>,
    /// Where it stands.
    pub state: JobState,
}

/// The status line's facts.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct StatusView {
    /// The backend's words (`Native · 3 workers`, `Web · 1 worker`).
    pub backend: String,
    /// Roots open.
    pub roots: u32,
    /// Requests in flight.
    pub in_flight: u32,
    /// Jobs running.
    pub running: u32,
    /// The last root's open → tree time, milliseconds.
    pub last_open_ms: Option<f64>,
    /// The last thing that happened, in a line.
    pub notice: Option<String>,
}

/// A die of the die cache: each build's newest revision's `final.nor`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct CachedDie {
    /// `<build> (r<N>)`.
    pub build: String,
    /// Its host path (private).
    pub path: String,
}

/// What the core says to the page.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    /// The answer to [`Command::Hello`].
    Ready {
        /// The core's [`STUDIO_PROTOCOL`].
        protocol: u32,
        /// The studio's version.
        version: String,
        /// The backend's words (`Native · 3 workers`, `Web · 1 worker`).
        host: String,
        /// What the host can do, sorted.
        capabilities: Vec<Capability>,
        /// The recent inputs (capability `recent`; private).
        recent: Vec<String>,
        /// The host's lines for *About*.
        about: Vec<String>,
    },
    /// What the engine offers, once it said (the browser's engine worker answers after the core).
    Engine {
        /// The engine's capabilities.
        capabilities: Capabilities,
    },
    /// The tree rows asked for ([`Command::TreeView`]), again whenever they change.
    Tree {
        /// Rows in the whole tree.
        total: u64,
        /// The first row sent.
        first: u64,
        /// The rows.
        rows: Vec<Row>,
        /// A row the page brings into view (after a keyboard move or a deep link), once.
        scroll_to: Option<u64>,
    },
    /// The selection, whenever it or what is known of its node changes.
    Selection {
        /// The selection (none: nothing selected).
        selection: Option<Box<SelectionView>>,
    },
    /// The files of the phone's flash image the selection is in, whenever they change; `not_asked` outside one.
    Files {
        /// The files.
        files: Fetched<PhoneFiles>,
    },
    /// The records of that image, once asked for ([`Command::Records`]).
    Records {
        /// The records.
        records: Fetched<PhoneRecords>,
    },
    /// The phones' flash images open, whenever they change: what [`Command::Compare`] takes.
    Images {
        /// The images.
        images: Vec<ImageRef>,
    },
    /// Two images held against each other ([`Command::Compare`]); `not_asked` once one is closed.
    Compare {
        /// What differs.
        compare: Fetched<PhoneCompare>,
    },
    /// A file's or a record's bytes beside ([`Command::FileBytes`]).
    FileBytes {
        /// The file's node (private).
        path: String,
        /// Why there are none.
        problem: Option<String>,
    },
    /// The hex window asked for ([`Command::HexView`]), again as its pages arrive or its target changes.
    Hex {
        /// The window (none: the selection has no bytes).
        window: Option<HexWindow>,
    },
    /// The jobs, whenever one changes.
    Jobs {
        /// Every job, newest last.
        jobs: Vec<JobView>,
    },
    /// Lines for the log.
    Log {
        /// The new lines.
        lines: Vec<String>,
        /// Lines the core's tail dropped before the page saw them.
        dropped: u64,
    },
    /// Diagnostics received.
    Diagnostics {
        /// The new ones.
        added: Vec<DiagnosticDto>,
    },
    /// The status line, whenever it changes.
    Status {
        /// Its facts.
        status: StatusView,
    },
    /// The die cache's dies ([`Command::ListCached`]).
    Cached {
        /// The dies.
        dies: Vec<CachedDie>,
    },
    /// The recent inputs, whenever they change.
    Recent {
        /// The paths, newest first (private).
        paths: Vec<String>,
    },
    /// An export finished in the browser: its bytes beside, for the page to save.
    Download {
        /// The job.
        job: u64,
        /// The engine's suggested file name (private).
        name: String,
        /// The bytes' SHA-256, hex.
        sha256: String,
    },
    /// The explorer's state as JSON ([`Command::Probe`]; private).
    Probe {
        /// The JSON.
        state: String,
    },
    /// A command refused (another protocol, a malformed or unsupported command).
    Error {
        /// Why.
        message: String,
    },
    /// The core ended.
    Panic {
        /// Why.
        message: String,
    },
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString;
    use alloc::vec;

    use super::*;

    #[test]
    fn commands_and_events_have_their_wire_json() {
        let c = CommandEnvelope {
            protocol: STUDIO_PROTOCOL,
            command: Command::Open {
                inputs: vec![
                    Input::File { file: 0 },
                    Input::Path {
                        path: "a.exe#!/x".into(),
                    },
                ],
            },
        };
        let j = serde_json::to_string(&c).unwrap();
        assert_eq!(
            j,
            r#"{"protocol":1,"command":{"type":"open","inputs":[{"file":0},{"path":"a.exe#!/x"}]}}"#
        );
        assert_eq!(serde_json::from_str::<CommandEnvelope>(&j).unwrap(), c);
        let s: Command = serde_json::from_str(r#"{"type":"select","path":"d.nor"}"#).unwrap();
        assert_eq!(
            s,
            Command::Select {
                path: "d.nor".into(),
                region: None
            }
        );
        let n: Command = serde_json::from_str(r#"{"type":"nav","key":"page_down"}"#).unwrap();
        assert_eq!(n, Command::Nav { key: NavKey::PageDown });
        let e = Event::Jobs {
            jobs: vec![JobView {
                id: 3,
                label: "export x".into(),
                done: 1,
                total: Some(2),
                state: JobState::Done {
                    text: "ok".into(),
                    written: false,
                },
            }],
        };
        let j = serde_json::to_string(&e).unwrap();
        assert!(
            j.contains(r#""type":"jobs""#) && j.contains(r#""state":{"kind":"done","text":"ok"}"#),
            "{j}"
        );
        let w = serde_json::to_string(&JobState::Done {
            text: "Wrote 4 B to x.bin".into(),
            written: true,
        })
        .unwrap();
        assert_eq!(w, r#"{"kind":"done","text":"Wrote 4 B to x.bin","written":true}"#);
        let r = Event::Ready {
            protocol: 1,
            version: "0.1.0".to_string(),
            host: "Web · 1 worker".into(),
            capabilities: vec![Capability::PageFiles, Capability::Downloads],
            recent: vec![],
            about: vec![],
        };
        let j = serde_json::to_string(&r).unwrap();
        assert!(j.contains(r#""capabilities":["page_files","downloads"]"#), "{j}");
    }
}
