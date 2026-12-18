// SPDX-License-Identifier: MPL-2.0

//! The studio's core: the loop over the model. The page's commands ([`Command`], `ngfxe-fw-proto`'s `studio`
//! protocol) become calls on the model ([`Explorer`]), and the model's state becomes events ([`Event`]). The same
//! `Studio` runs natively (on the desktop program's core thread, `crate::native::core_thread`) and in the browser (in
//! the studio worker, `crate::web::core`); only its [`StudioHost`] and [`Outlet`] differ.
//!
//! - Windows, not wholes: the page says which tree rows and hex rows it shows, and [`Studio::pump`] renders those rows,
//!   asks for the interpretation of rows not yet interpreted, reads the hex pages they need, and sends them again
//!   whenever their content changes.
//! - Driven by arrivals: nothing runs between messages. The core's holder calls [`Studio::pump`] after each batch of
//!   commands and whenever the backend has something.
//! - Changes only: the core keeps the last JSON of each view event (tree window, selection, hex window, jobs, status)
//!   and sends one only when it differs; new log and diagnostic entries are appended.

use std::collections::BTreeMap;

use ngfxe_fw_proto::studio::{
    CachedDie, Capability, Command, CommandEnvelope, Event, FetchState, Fetched, HexWindow, Input, JobState, JobView,
    NavKey, Row, STUDIO_PROTOCOL, SelectionView, StatusView,
};
use ngfxe_fw_proto::{ReqId, RootSpec};

use crate::model::explorer::{Dest, Explorer, Fetch, Finished, RowKey, Sel, is_record};
use crate::model::hexpages::{Byte, parse_goto};
use crate::model::paths::DeepLink;

/// Where the core's events go: the page's channel natively, the studio worker's `postMessage` in the browser.
pub trait Outlet {
    /// Sends `event`, with a download's `bytes` beside it.
    fn send(&mut self, event: &Event, bytes: Option<Vec<u8>>);
}

/// What the core needs of its host. Every method but the first two has a default for a host that cannot do it.
pub trait StudioHost {
    /// What the host can do (announced in `ready`).
    fn capabilities(&self) -> Vec<Capability>;
    /// The host's lines for *About*.
    fn about(&self) -> Vec<String>;
    /// Asks the person for files to open; the answer comes as [`Studio::picked`]. False: no dialog here.
    fn pick_open(&mut self) -> bool {
        false
    }
    /// Asks where an export named `suggested` goes; the answer comes as [`Studio::save_to`]. False: no dialog here.
    fn pick_save(&mut self, _suggested: &str) -> bool {
        false
    }
    /// Writes a finished export where its [`Dest::File`] says; the result comes as [`Studio::delivered`].
    fn deliver(&mut self, f: Finished) {
        let _ = f;
    }
    /// The recent inputs, newest first.
    fn recent(&self) -> Vec<String> {
        Vec::new()
    }
    /// Puts `path` first among the recent inputs; whether the list changed.
    fn touch_recent(&mut self, _path: &str) -> bool {
        false
    }
    /// The die cache's dies.
    fn cached(&self) -> Vec<CachedDie> {
        Vec::new()
    }
    /// Closes the window. False: no window to close.
    fn close_window(&mut self) -> bool {
        false
    }
    /// Whether the host path `path` is a file there.
    fn is_file(&self, _path: &str) -> bool {
        false
    }
}

/// The page's hex view: its first row, its rows, its bytes a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct HexView {
    top: u64,
    rows: u32,
    cols: u8,
}

/// What a save dialog was asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Saving {
    /// The selection's export.
    Export,
    /// A phone's file, by its node.
    File(String),
    /// Every file of a flash image, with those its phone came with or not.
    All(String, bool),
}

/// The core.
pub struct Studio {
    explorer: Explorer,
    host: Box<dyn StudioHost>,
    out: Box<dyn Outlet>,
    caps: Vec<Capability>,
    tree: (u64, u32),
    hex: Option<HexView>,
    hex_cursor: Option<u64>,
    hex_jumped: bool,
    hex_target: Option<(String, u64, u64)>,
    last: BTreeMap<&'static str, String>,
    log_sent: u64,
    diag_sent: u64,
    engine_sent: bool,
    hello: bool,
    save_pending: Option<Saving>,
    /// A record to go to, once the image's records are here.
    goto_record: Option<String>,
    phone_sent: Option<(Option<String>, u64)>,
}

/// A model fetch as the protocol's.
fn fetched<T: Clone>(f: &Fetch<Box<T>>) -> Fetched<T> {
    match f {
        Fetch::NotAsked => Fetched::default(),
        Fetch::Loading(_) => Fetched {
            state: FetchState::Loading,
            value: None,
            error: None,
        },
        Fetch::Done(v) => Fetched {
            state: FetchState::Done,
            value: Some(v.clone()),
            error: None,
        },
        Fetch::Failed(e) => Fetched {
            state: FetchState::Failed,
            value: None,
            error: Some(e.clone()),
        },
    }
}

/// What a finished download says in its job.
fn downloaded(f: &Finished) -> String {
    format!("Downloaded {} ({} B)", f.called, f.bytes.len())
}

impl Studio {
    /// A core over `explorer`, its host `host`, its events to `out`.
    #[must_use]
    pub fn new(explorer: Explorer, host: Box<dyn StudioHost>, out: Box<dyn Outlet>) -> Studio {
        let mut caps = host.capabilities();
        caps.sort();
        caps.dedup();
        Studio {
            explorer,
            host,
            out,
            caps,
            tree: (0, 0),
            hex: None,
            hex_cursor: None,
            hex_jumped: false,
            hex_target: None,
            last: BTreeMap::new(),
            log_sent: 0,
            diag_sent: 0,
            engine_sent: false,
            hello: false,
            save_pending: None,
            goto_record: None,
            phone_sent: None,
        }
    }

    /// The model (for the headless paths and the tests).
    #[must_use]
    pub fn explorer(&self) -> &Explorer {
        &self.explorer
    }

    /// Whether the host has `c`.
    #[must_use]
    pub fn has(&self, c: Capability) -> bool {
        self.caps.contains(&c)
    }

    fn error(&mut self, message: impl Into<String>) {
        self.out.send(
            &Event::Error {
                message: message.into(),
            },
            None,
        );
    }

    /// A command envelope's JSON, with the roots of the browser's `File`s beside it (already handed to the backend). A
    /// malformed command, or one of another protocol, is answered by `error` and not obeyed.
    pub fn envelope(&mut self, json: &str, beside: Vec<RootSpec>) {
        match serde_json::from_str::<CommandEnvelope>(json) {
            Ok(env) if env.protocol == STUDIO_PROTOCOL => self.command(env.command, beside),
            Ok(env) => self.error(format!(
                "Protocol {} not supported (expected {STUDIO_PROTOCOL})",
                env.protocol
            )),
            Err(e) => self.error(format!("Unreadable command: {e}")),
        }
    }

    /// Applies a command (its `File`s beside, as roots); [`Studio::pump`] sends what changed.
    pub fn command(&mut self, cmd: Command, beside: Vec<RootSpec>) {
        match cmd {
            Command::Hello { protocol } => {
                if protocol != STUDIO_PROTOCOL {
                    self.error(format!(
                        "Protocol {protocol} not supported (expected {STUDIO_PROTOCOL})"
                    ));
                    return;
                }
                self.hello = true;
                self.last.clear();
                self.log_sent = 0;
                self.diag_sent = 0;
                self.engine_sent = false;
                self.phone_sent = None;
                let ready = Event::Ready {
                    protocol: STUDIO_PROTOCOL,
                    version: String::from(env!("CARGO_PKG_VERSION")),
                    host: self.explorer.backend_text(),
                    capabilities: self.caps.clone(),
                    recent: self.host.recent(),
                    about: self.host.about(),
                };
                self.out.send(&ready, None);
            }
            Command::Open { inputs } => {
                for i in inputs {
                    match i {
                        Input::File { file } => match beside.get(file as usize) {
                            Some(r) => self.explorer.open(r.clone()),
                            None => self.error(format!("File {file} missing from the command")),
                        },
                        Input::Path { path } => self.open_path(&path),
                    }
                }
            }
            Command::Pick => {
                if !(self.has(Capability::HostDialogs) && self.host.pick_open()) {
                    self.error("No open dialog here: the page picks its files");
                }
            }
            Command::Drop { paths } => {
                for p in paths {
                    self.open_path(&p);
                }
            }
            Command::Close { path } => {
                let root = self
                    .explorer
                    .roots()
                    .iter()
                    .filter(|r| path.starts_with(r.as_str()))
                    .max_by_key(|r| r.len())
                    .cloned();
                if let Some(r) = root {
                    self.explorer.close_root(&r);
                }
            }
            Command::TreeView { first, count } => self.tree = (first, count.min(4_096)),
            Command::SelectRow { row } => self.explorer.select_row(row as usize),
            Command::ToggleRow { row } => self.explorer.toggle_row(row as usize),
            Command::Select { path, region } => match region {
                Some(i) => self.explorer.select(Sel::Region(path, i as usize)),
                None => self.explorer.show(&path),
            },
            Command::Nav { key } => self.nav(key),
            Command::HexView { top, rows, cols } => {
                let cols = if matches!(cols, 8 | 32) { cols } else { 16 };
                self.hex = Some(HexView {
                    top,
                    rows: rows.min(1_024),
                    cols,
                });
            }
            Command::HexGoto { text } => self.hex_goto(&text),
            Command::Export => self.export(),
            Command::Records => self.explorer.want_records(),
            Command::FileBytes { path } => self.explorer.want_preview(&path),
            Command::Compare { a, b } => self.explorer.compare(&a, &b),
            Command::SaveFile { path } => match self.explorer.file(&path).map(|f| f.save_as.clone()) {
                Some(name) => self.save(&name, Saving::File(path)),
                None => self.error("Nothing to save: the file is not listed"),
            },
            Command::SaveAll { prebuilt } => self.save_all(prebuilt),
            Command::CancelJob { id } => self.explorer.cancel_job(ReqId(id)),
            Command::ClearJobs => self.explorer.clear_jobs(),
            Command::ListCached => {
                let dies = self.host.cached();
                self.out.send(&Event::Cached { dies }, None);
            }
            Command::CloseWindow => {
                if !self.host.close_window() {
                    self.error("No window to close here");
                }
            }
            Command::Probe => {
                let state = self.explorer.state_json();
                self.out.send(&Event::Probe { state }, None);
            }
        }
    }

    /// Opens a host path (`PATH[#NODE]`), first among the recent inputs.
    fn open_path(&mut self, path: &str) {
        if !self.has(Capability::HostPaths) {
            self.error("This host opens no paths: the page hands its files over");
            return;
        }
        let link = DeepLink::parse(path);
        if self.has(Capability::Recent) && self.host.touch_recent(&link.file) {
            let paths = self.host.recent();
            self.out.send(&Event::Recent { paths }, None);
        }
        // a phone's NOR has its NAND beside it, and the other way round: both are the phone
        let beside = crate::model::explorer::other_memory(&link.file).filter(|p| self.host.is_file(p));
        self.explorer.open_link_with(link, beside);
    }

    /// What the host's open dialog picked.
    pub fn picked(&mut self, paths: Vec<String>) {
        for p in paths {
            self.open_path(&p);
        }
    }

    /// Where the host's save dialog said an export goes (`None`: the person gave up).
    pub fn save_to(&mut self, path: Option<String>) {
        if let (Some(what), Some(p)) = (self.save_pending.take(), path) {
            self.start(what, Dest::File(p));
        }
    }

    fn start(&mut self, what: Saving, dest: Dest) {
        let started = match what {
            Saving::Export => self.explorer.export(dest),
            Saving::File(path) => self.explorer.save_file(&path, dest),
            Saving::All(image, prebuilt) => self.explorer.save_all(&image, prebuilt, dest),
        };
        if started.is_none() {
            self.error("Nothing to save: it is no longer open");
        }
    }

    /// Saves every file of the flash image the selection is in, with those its phone came with where `prebuilt`.
    fn save_all(&mut self, prebuilt: bool) {
        let image = self
            .explorer
            .selection()
            .and_then(|s| self.explorer.image_of(s.path()))
            .and_then(|i| Some((self.explorer.node(&i)?.record.name.clone(), i)));
        let Some((name, image)) = image else {
            self.error("Nothing to save: select a phone's flash image");
            return;
        };
        let stem = name.rsplit_once('.').map_or(name.as_str(), |(s, _)| s);
        self.save(&format!("{stem} files.zip"), Saving::All(image, prebuilt));
    }

    /// What the host's write of job `id` came to.
    pub fn delivered(&mut self, id: u64, result: Result<String, String>) {
        self.explorer.saved(ReqId(id), result);
    }

    /// The name an export of the selection is offered under (the node's; a region's `<node>.<label>.bin`).
    fn suggested(&self) -> Option<String> {
        let sel = self.explorer.selection()?;
        let n = self.explorer.node(sel.path())?;
        n.record.size?;
        let name = self
            .explorer
            .file(sel.path())
            .map_or_else(|| n.record.name.clone(), |f| f.save_as.clone());
        Some(match (sel, self.explorer.die(sel.path())) {
            (Sel::Region(_, i), Some(d)) => d
                .regions
                .get(*i)
                .map_or(name.clone(), |r| format!("{name}.{}.bin", r.label.replace(' ', "-"))),
            _ => name,
        })
    }

    fn export(&mut self) {
        let Some(name) = self.suggested() else {
            self.error("Nothing to export: select a node or a region with bytes");
            return;
        };
        self.save(&name, Saving::Export);
    }

    /// Saves `what` where the host's dialog says, offering `name`, or as a download.
    fn save(&mut self, name: &str, what: Saving) {
        if self.has(Capability::Saves) {
            if self.host.pick_save(name) {
                self.save_pending = Some(what);
            } else {
                self.error("No save dialog here");
            }
        } else if self.has(Capability::Downloads) {
            self.start(what, Dest::Download);
        } else {
            self.error("This host neither saves nor downloads");
        }
    }

    fn nav(&mut self, key: NavKey) {
        let page = (self.tree.1 as isize - 1).max(1);
        let sel_row = self.explorer.selected_row();
        let row = sel_row.map(|i| (i, self.explorer.row_view(i)));
        match key {
            NavKey::Up => self.explorer.move_selection(-1),
            NavKey::Down => self.explorer.move_selection(1),
            NavKey::PageUp => self.explorer.move_selection(-page),
            NavKey::PageDown => self.explorer.move_selection(page),
            NavKey::Home => self.explorer.move_selection(isize::MIN / 2),
            NavKey::End => self.explorer.move_selection(isize::MAX / 2),
            NavKey::Enter => {
                if let Some(Sel::Node(p)) = self.explorer.selection().cloned() {
                    self.explorer.toggle(&p);
                }
            }
            NavKey::Right => match (self.explorer.selection().cloned(), row) {
                (Some(Sel::Node(p)), Some((_, v))) if v.expandable && !v.expanded => self.explorer.toggle(&p),
                (Some(_), Some((_, v))) if v.expanded => self.explorer.move_selection(1),
                (None, _) => self.explorer.move_selection(0),
                _ => {}
            },
            NavKey::Left => match (self.explorer.selection().cloned(), row) {
                (Some(Sel::Node(p)), Some((_, v))) if v.expanded => self.explorer.toggle(&p),
                (Some(_), Some((i, _))) => {
                    let d = self.explorer.rows().get(i).map_or(0, RowKey::depth);
                    let parent = (0..i)
                        .rev()
                        .find(|j| self.explorer.rows().get(*j).is_some_and(|r| r.depth() < d));
                    if let Some(j) = parent {
                        self.explorer.move_selection(j as isize - i as isize);
                    }
                }
                _ => {}
            },
        }
    }

    /// Goes to the record asked for once the image's records are here: in the image's own bytes, its header first.
    fn goto_record(&mut self) {
        let Some(name) = self.goto_record.clone() else { return };
        let Some((image, at)) = self.explorer.record_at(&name) else {
            let waits = self.explorer.records().is_some_and(Fetch::loading);
            if !waits {
                self.goto_record = None;
                self.error(format!("No record {name} here"));
            }
            return;
        };
        self.goto_record = None;
        self.explorer.show(&image);
        // the new target is taken now, so its first window does not go back to its top
        let _ = self.hex_window();
        self.jump(at);
    }

    /// Shows view offset `off` a third of the way down, the cursor on it.
    fn jump(&mut self, off: u64) {
        let v = self.hex.unwrap_or(HexView {
            top: 0,
            rows: 0,
            cols: 16,
        });
        let row = off / u64::from(v.cols.max(1));
        self.hex = Some(HexView {
            top: row.saturating_sub(u64::from(v.rows) / 3),
            ..v
        });
        self.hex_cursor = Some(off);
        self.hex_jumped = true;
    }

    fn hex_goto(&mut self, text: &str) {
        if is_record(text.trim()) {
            self.goto_record = Some(text.trim().to_owned());
            self.goto_record();
            return;
        }
        let Some(t) = self.explorer.hex.target().cloned().filter(|_| self.hex.is_some()) else {
            return;
        };
        if let Some(off) = parse_goto(text, t.address) {
            self.jump(off.min(t.len.saturating_sub(1)));
        }
    }

    /// Sends `event` unless its JSON is what `key` sent last (or `force`).
    fn view(&mut self, key: &'static str, event: &Event, compare: &Event, force: bool) {
        let json = serde_json::to_string(compare).unwrap_or_default();
        if force || self.last.get(key) != Some(&json) {
            self.last.insert(key, json);
            self.out.send(event, None);
        }
    }

    fn selection_view(&self) -> Option<SelectionView> {
        let sel = self.explorer.selection()?;
        let path = sel.path();
        let n = self.explorer.node(path)?;
        Some(SelectionView {
            path: path.to_owned(),
            region: match sel {
                Sel::Region(_, i) => u32::try_from(*i).ok(),
                Sel::Node(_) => None,
            },
            record: Box::new(n.record.clone()),
            interpreting: n.record.info.is_none() && n.info_error.is_none(),
            info_error: n.info_error.clone(),
            identify: fetched(&n.identify),
            die: fetched(&n.die),
            diagnostics: n.diagnostics.clone(),
            image: self.explorer.image_of(path),
        })
    }

    fn hex_window(&mut self) -> Option<HexWindow> {
        let t = self.explorer.hex.target()?.clone();
        let id = (t.path.clone(), t.start, t.len);
        if self.hex_target.as_ref() != Some(&id) {
            self.hex_target = Some(id);
            self.hex_cursor = None;
            self.hex_jumped = true;
            if let Some(v) = &mut self.hex {
                v.top = 0;
            }
        }
        let v = self.hex.unwrap_or(HexView {
            top: 0,
            rows: 0,
            cols: 16,
        });
        let cols = u64::from(v.cols.max(1));
        let max_top = t.len.div_ceil(cols).saturating_sub(1);
        let top = v.top.min(max_top);
        let start = top.saturating_mul(cols).min(t.len);
        let end = top.saturating_add(u64::from(v.rows)).saturating_mul(cols).min(t.len);
        if end > start {
            self.explorer.want_bytes(start..end);
            self.explorer.want_structure(start..end);
        }
        let mut bytes = Vec::with_capacity(usize::try_from(end - start).unwrap_or(0));
        let mut marks = String::with_capacity(bytes.capacity());
        for off in start..end {
            let (b, m) = match self.explorer.hex.byte(off) {
                Byte::Data(b) => (b, 'd'),
                Byte::Hole => (0, 'h'),
                Byte::Missing => (0, '-'),
            };
            bytes.push(b);
            marks.push(m);
        }
        Some(HexWindow {
            path: t.path,
            start: t.start,
            len: t.len,
            address: t.address,
            top,
            cols: v.cols,
            rows: v.rows,
            cursor: self.hex_cursor,
            jumped: std::mem::take(&mut self.hex_jumped),
            bytes,
            marks,
            spans: self.explorer.spans(start..end),
            failure: self.explorer.hex.failure().cloned(),
        })
    }

    fn jobs(&self) -> Vec<JobView> {
        self.explorer
            .jobs
            .iter()
            .map(|j| JobView {
                id: j.id.0,
                label: j.label.clone(),
                done: j.progress.0,
                total: j.progress.1,
                state: j.state.clone(),
            })
            .collect()
    }

    fn status(&self) -> StatusView {
        let e = &self.explorer;
        StatusView {
            backend: e.backend_text(),
            roots: u32::try_from(e.roots().len()).unwrap_or(u32::MAX),
            in_flight: u32::try_from(e.in_flight()).unwrap_or(u32::MAX),
            running: u32::try_from(e.jobs.iter().filter(|j| j.state == JobState::Running).count()).unwrap_or(u32::MAX),
            last_open_ms: e.timings.last().map(|t| t.open_to_tree_ms),
            notice: e.notice().map(str::to_owned),
        }
    }

    /// Sends the files and records of the flash image the selection is in, when either changed, and the bytes asked for.
    fn phone(&mut self) {
        let image = self.explorer.selection().and_then(|s| self.explorer.image_of(s.path()));
        let now = Some((image, self.explorer.phone_changes));
        if self.phone_sent != now {
            self.phone_sent = now;
            let files = self.explorer.files().map(fetched).unwrap_or_default();
            let records = self.explorer.records().map(fetched).unwrap_or_default();
            self.out.send(&Event::Files { files }, None);
            self.out.send(&Event::Records { records }, None);
            let compare = self.explorer.compared().map(fetched).unwrap_or_default();
            self.out.send(&Event::Compare { compare }, None);
        }
        for (path, got) in self.explorer.take_previews() {
            let (bytes, problem) = match got {
                Ok(b) => (Some(b), None),
                Err(why) => (None, Some(why)),
            };
            self.out.send(&Event::FileBytes { path, problem }, bytes);
        }
    }

    /// Applies what the backend answered, hands finished exports on, and sends what changed.
    pub fn pump(&mut self) {
        self.explorer.poll();
        for f in self.explorer.take_finished() {
            match &f.dest {
                Dest::Download => {
                    let text = downloaded(&f);
                    let ev = Event::Download {
                        job: f.id.0,
                        name: f.name.clone(),
                        sha256: f.sha256.clone(),
                    };
                    let id = f.id;
                    self.out.send(&ev, Some(f.bytes));
                    self.explorer.saved(id, Ok(text));
                }
                Dest::File(_) => self.host.deliver(f),
            }
        }
        if !self.hello {
            return;
        }
        if !self.engine_sent
            && let Some(c) = self.explorer.capabilities().cloned()
        {
            self.engine_sent = true;
            self.out.send(&Event::Engine { capabilities: c }, None);
        }
        // the tree's window: its rows asked for their interpretation, then rendered
        let total = self.explorer.rows().len() as u64;
        let first = self.tree.0.min(total);
        let end = first.saturating_add(u64::from(self.tree.1)).min(total);
        let idx: Vec<usize> = (first..end).map(|i| i as usize).collect();
        self.explorer.want_info(&idx);
        let rows: Vec<Row> = idx.iter().map(|&i| self.explorer.row_view(i)).collect();
        let scroll = self.explorer.take_scroll().map(|s| s as u64);
        let compare = Event::Tree {
            total,
            first,
            rows,
            scroll_to: None,
        };
        let event = match (&compare, scroll) {
            (Event::Tree { total, first, rows, .. }, Some(s)) => Event::Tree {
                total: *total,
                first: *first,
                rows: rows.clone(),
                scroll_to: Some(s),
            },
            _ => compare.clone(),
        };
        self.view("tree", &event, &compare, scroll.is_some());
        let selection = Event::Selection {
            selection: self.selection_view().map(Box::new),
        };
        self.view("selection", &selection, &selection, false);
        self.goto_record();
        let images = Event::Images {
            images: self.explorer.images(),
        };
        self.view("images", &images, &images, false);
        self.phone();
        let hex = Event::Hex {
            window: self.hex_window(),
        };
        self.view("hex", &hex, &hex, false);
        let jobs = Event::Jobs { jobs: self.jobs() };
        self.view("jobs", &jobs, &jobs, false);
        // the log's and the diagnostics' new entries
        let log = &self.explorer.log;
        let total_lines = log.dropped() + log.len() as u64;
        if total_lines > self.log_sent {
            let new = total_lines - self.log_sent;
            let take = usize::try_from(new).unwrap_or(usize::MAX).min(log.len());
            let lines: Vec<String> = log.lines().skip(log.len() - take).map(str::to_owned).collect();
            let dropped = new - take as u64;
            self.log_sent = total_lines;
            self.out.send(&Event::Log { lines, dropped }, None);
        }
        let total_diags = self.explorer.diagnostics_total;
        if total_diags > self.diag_sent {
            let held = self.explorer.diagnostics.len();
            let take = usize::try_from(total_diags - self.diag_sent)
                .unwrap_or(usize::MAX)
                .min(held);
            let added = self.explorer.diagnostics.iter().skip(held - take).cloned().collect();
            self.diag_sent = total_diags;
            self.out.send(&Event::Diagnostics { added }, None);
        }
        let status = Event::Status { status: self.status() };
        self.view("status", &status, &status, false);
    }
}
