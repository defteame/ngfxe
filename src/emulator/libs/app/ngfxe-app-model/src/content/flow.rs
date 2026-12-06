// SPDX-License-Identifier: MPL-2.0

//! The install flow (feature `content`): a queue of what the person dropped, each item checked and planned
//! (`ngfxe-content`: the kind from the bytes, the suite's check, a JAD made for a lone JAR, the running build's
//! `ContentCaps`), then installed one at a time as `ngfxe-content`'s [`Install`] makes its jobs, each run on the
//! virtual PC through the frontend's [`PcPort`] with its [`Update`]s handed back ([`Flow::update`]); the stages and
//! lines are reported as they come ([`Flow::view`], [`Flow::take_lines`]).
//!
//! Sans-IO, driven, never driving: a frontend gives commands ([`Flow::command`]), hands over the virtual PC's updates
//! and calls [`Flow::pump`] after them; the flow asks for a job only through the port. Nothing here touches the
//! machine: the phone's firmware installs, and the virtual PC plays the PC on its own cable
//! (`docs/architecture/apps.md#content-install`).
//!
//! One item at a time, one job at a time, as a PC tool installs, each job a new tool session. An item whose route needs
//! the person first (turning infrared on) waits in [`Stage::WaitingLink`] with the step while the virtual PC looks for
//! the phone ([`FlowOptions::jobs`]' patience, 60 s of guest time by default \[S\]). An item over the cable first asks
//! the phone who it is (gnokii's identify, `ngfxe-pc`'s `Job::Identify`: GetModel every 3 s until the phone answers, up
//! to [`FlowOptions::boot`]), as a PC tool connects before it writes, so an install queued while the phone starts waits
//! for it \[S\].

use std::time::Duration;

use ngfxe_content::{
    Content, Install, InstallPlan, Item, JobOptions, Next, Options, Refusal, gather_from, no_route, plan_route,
    routes_for,
};
use ngfxe_desc::content::{ContentCaps, Route, Transport as Link};
use ngfxe_pc::fbus::Dialect;
use ngfxe_pc::job::{Job, JobError, Outcome};
use ngfxe_pc::{JobId, Transport, Update, irda};

use super::{ContentFile, ContentView, ItemView, QueueCmd, RefusedBy, RouteView, Stage, Via};

/// The virtual PC as the flow sees it: natively the frontend's host links and the session (`ngfxe_hostlink`'s
/// `Links::job`, the `Command::OpenLink` it may hand back given to the session), in the browser the PC module.
pub trait PcPort {
    /// Queues `job` on the virtual PC, opening its link if the session was not opened with it: the job's number on its
    /// link's engine.
    ///
    /// # Errors
    ///
    /// Why the job cannot run: the phone has no such link.
    fn run(&mut self, job: Job) -> Result<JobId, String>;
}

/// How the flow plans and runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlowOptions {
    /// The links a route may take (both by default: the virtual PC opens either on demand).
    pub links: Vec<Link>,
    /// The link a new item's route takes where the build offers one over it; `None`: the build's first route.
    pub prefer: Option<Link>,
    /// How the jobs are made: the file system's patience, how long the infrared jobs look for the phone.
    pub jobs: JobOptions,
    /// The file system's largest write, bytes (the build's measured largest bounds it).
    pub chunk: u32,
    /// How long an item over the cable waits for a phone still starting.
    pub boot: Duration,
}

impl Default for FlowOptions {
    fn default() -> Self {
        FlowOptions {
            links: vec![Link::Fbus, Link::Irda],
            prefer: None,
            jobs: JobOptions {
                // the person may be turning infrared on meanwhile [S]
                discover: Duration::from_secs(60),
                ..JobOptions::default()
            },
            chunk: Options::default().chunk,
            // the virtual PC's trial waits as long for gnokii's identify [S]
            boot: Duration::from_secs(120),
        }
    }
}

/// An item of the queue.
#[derive(Debug)]
struct Entry {
    id: u32,
    files: Vec<String>,
    title: String,
    kind: String,
    content: Option<Content>,
    routes: Vec<&'static Route>,
    route: Option<usize>,
    plan: Option<InstallPlan>,
    stage: Stage,
    warnings: Vec<String>,
    /// Its place in the queue (a retry queues it again, at the end).
    seq: u64,
}

impl Entry {
    fn bytes(&self) -> u64 {
        self.plan.as_ref().map_or(0, InstallPlan::bytes)
    }
}

/// The item being installed.
#[derive(Debug)]
struct Current {
    item: u32,
    install: Install,
    /// Whether the install's jobs have begun (over the cable, the phone is asked who it is first).
    installing: bool,
    /// The job running: its link and its number there.
    job: Option<(Transport, JobId)>,
    /// Whether that job has started (the link is its).
    started: bool,
    /// The job's result once it finished: the next job is made from it at the next pump.
    result: Option<Result<Outcome, JobError>>,
    /// The content's bytes the jobs before this one carried.
    sent_before: u64,
    /// This job's content (its progress's whole), 0 while it said none.
    job_total: u64,
    /// The last tenth said in a line.
    tenth: Option<u64>,
}

/// The flow.
#[derive(Debug)]
pub struct Flow {
    caps: Option<&'static ContentCaps>,
    opts: FlowOptions,
    items: Vec<Entry>,
    next_id: u32,
    seq: u64,
    current: Option<Current>,
    lines: Vec<String>,
    changed: bool,
}

/// A route's link, for people.
const fn via_of(t: Link) -> Via {
    match t {
        Link::Fbus => Via::Cable,
        Link::Irda => Via::Infrared,
    }
}

/// A way's link.
const fn link_of(v: Via) -> Link {
    match v {
        Via::Cable => Link::Fbus,
        Via::Infrared => Link::Irda,
    }
}

/// A route: where the content lands, and the link the PC hands it over by.
fn route_words(r: &Route) -> String {
    let via = match r.transport {
        Link::Fbus => "cable",
        Link::Irda => "infrared",
    };
    format!("{} ({via})", r.lands)
}

/// Who said no, from the result of the job an install stopped after.
fn refused_by(r: &Result<Outcome, JobError>) -> RefusedBy {
    match r {
        Ok(_) | Err(JobError::Irda(irda::Error::Refused { .. })) => RefusedBy::Phone,
        Err(JobError::Stopped(_)) => RefusedBy::Stopped,
        Err(_) => RefusedBy::Link,
    }
}

impl Flow {
    /// A flow for the build `caps` describes (`None`: content caps unknown, so everything is refused), with the default
    /// options.
    #[must_use]
    pub fn new(caps: Option<&'static ContentCaps>) -> Flow {
        Flow::with(caps, FlowOptions::default())
    }

    /// A flow with `opts`.
    #[must_use]
    pub fn with(caps: Option<&'static ContentCaps>, opts: FlowOptions) -> Flow {
        Flow {
            caps,
            opts,
            items: Vec::new(),
            next_id: 1,
            seq: 0,
            current: None,
            lines: Vec::new(),
            changed: false,
        }
    }

    /// The build's caps.
    #[must_use]
    pub fn caps(&self) -> Option<&'static ContentCaps> {
        self.caps
    }

    /// A command of the frontend's ([`QueueCmd`]); its files come by [`Flow::add`].
    pub fn command(&mut self, c: QueueCmd) {
        match c {
            QueueCmd::Prefer { via } => self.opts.prefer = via.map(link_of),
            QueueCmd::Route { item, route } => self.choose(item, usize::try_from(route).unwrap_or(usize::MAX)),
            QueueCmd::Retry { item } => self.retry(item),
            QueueCmd::Remove { item } => {
                if self.current.as_ref().map(|c| c.item) != Some(item) {
                    self.items.retain(|e| e.id != item);
                    self.changed = true;
                }
            }
            QueueCmd::Clear => {
                let running = self.current.as_ref().map(|c| c.item);
                self.items.retain(|e| !e.stage.ended() || Some(e.id) == running);
                self.changed = true;
            }
        }
    }

    /// Files dropped or picked: gathered (a JAD with its JAR is one item), each checked and planned on the build's
    /// caps, and queued. Returns the items' numbers.
    pub fn add(&mut self, files: Vec<ContentFile>) -> Vec<u32> {
        // each file's name and bytes moved into the plan's item, never copied
        let items: Vec<Item> = files
            .into_iter()
            .map(|f| Item {
                name: f.name,
                bytes: f.bytes,
            })
            .collect();
        let mut ids = Vec::new();
        for (from, r) in gather_from(&items) {
            let names: Vec<String> = from
                .iter()
                .filter_map(|&k| items.get(k).map(|i| i.file_name().to_owned()))
                .collect();
            let id = self.next_id;
            self.next_id += 1;
            self.seq += 1;
            let mut e = Entry {
                id,
                files: names,
                title: String::new(),
                kind: String::new(),
                content: None,
                routes: Vec::new(),
                route: None,
                plan: None,
                stage: Stage::Checked,
                warnings: Vec::new(),
                seq: self.seq,
            };
            match r {
                Ok(content) => {
                    e.title = content.title();
                    e.kind = content.kind().words().to_owned();
                    if let Some(caps) = self.caps {
                        e.routes = routes_for(caps, content.kind(), &self.opts.links);
                        let preferred = self
                            .opts
                            .prefer
                            .and_then(|p| e.routes.iter().position(|r| r.transport == p));
                        e.route = (!e.routes.is_empty()).then(|| preferred.unwrap_or(0));
                    }
                    e.content = Some(content);
                    self.plan(&mut e);
                }
                Err(refusal) => {
                    e.title = refusal.what.clone();
                    e.stage = Stage::Refused {
                        words: refusal.why,
                        by: RefusedBy::Check,
                    };
                }
            }
            let line = match &e.stage {
                Stage::Refused { words, .. } => format!("{} {}: refused: {words}", e.id, e.title),
                _ => format!(
                    "{} {}: checked: {}, {} bytes; {}",
                    e.id,
                    e.title,
                    e.kind,
                    e.bytes(),
                    e.route
                        .and_then(|k| e.routes.get(k))
                        .map_or_else(String::new, |r| route_words(r))
                ),
            };
            self.lines.push(line);
            for w in &e.warnings {
                self.lines.push(format!("{} {}: note: {w}", e.id, e.title));
            }
            ids.push(id);
            self.items.push(e);
        }
        self.changed = true;
        ids
    }

    /// Plans an item by its route: [`Stage::Checked`] with its plan, or refused by the check.
    fn plan(&mut self, e: &mut Entry) {
        let refuse = |why: String| Stage::Refused {
            words: why,
            by: RefusedBy::Check,
        };
        let Some(content) = &e.content else { return };
        let Some(caps) = self.caps else {
            e.stage = refuse(String::from(
                "this phone's content caps are not known: nothing here knows what it takes",
            ));
            return;
        };
        let Some(route) = e.route.and_then(|k| e.routes.get(k)) else {
            e.stage = refuse(no_route(caps, content.kind(), "which this phone has not"));
            return;
        };
        let opts = Options {
            transports: &self.opts.links,
            chunk: self.opts.chunk,
        };
        match plan_route(content, caps, route, &opts) {
            Ok(p) => {
                e.warnings.clone_from(&p.warnings);
                e.plan = Some(p);
                e.stage = Stage::Checked;
            }
            Err(Refusal { why, .. }) => {
                e.plan = None;
                e.stage = refuse(why);
            }
        }
    }

    /// Another route for an item that is not running ([`crate::content`]).
    fn choose(&mut self, item: u32, route: usize) {
        if self.current.as_ref().map(|c| c.item) == Some(item) {
            return;
        }
        let Some(k) = self.items.iter().position(|e| e.id == item) else {
            return;
        };
        let mut e = self.items.remove(k);
        if route < e.routes.len() && e.route != Some(route) {
            e.route = Some(route);
            if e.stage == Stage::Checked
                || matches!(
                    e.stage,
                    Stage::Refused {
                        by: RefusedBy::Check,
                        ..
                    }
                )
            {
                self.plan(&mut e);
            }
            self.changed = true;
        }
        self.items.insert(k, e);
    }

    /// An item that ended, queued again (planned again first).
    fn retry(&mut self, item: u32) {
        let Some(k) = self.items.iter().position(|e| e.id == item) else {
            return;
        };
        if !self.items[k].stage.ended() || self.items[k].content.is_none() {
            return;
        }
        let mut e = self.items.remove(k);
        self.seq += 1;
        e.seq = self.seq;
        self.plan(&mut e);
        let line = format!("{} {}: again: {}", e.id, e.title, e.stage.words());
        self.lines.push(line);
        self.items.insert(k, e);
        self.changed = true;
    }

    /// A job's update from the virtual PC on `link` (the others' are not the flow's).
    pub fn update(&mut self, link: Transport, u: &Update) {
        let Some(cur) = self.current.as_mut() else { return };
        let Some((jl, jid)) = cur.job else { return };
        let id = match u {
            Update::Queued { id, .. }
            | Update::Started { id, .. }
            | Update::Note { id, .. }
            | Update::Progress { id, .. }
            | Update::Finished { id, .. } => *id,
        };
        if link != jl || id != jid {
            return;
        }
        let Some(k) = self.items.iter().position(|e| e.id == cur.item) else {
            return;
        };
        let e = &mut self.items[k];
        let total = e.bytes();
        let before = e.stage.clone();
        match u {
            // another PC job has the link
            Update::Queued { .. } => {
                e.stage = Stage::WaitingLink {
                    words: String::from("busy"),
                };
            }
            Update::Started { .. } => {
                cur.started = true;
                e.stage = match jl {
                    // the virtual PC asks the phone who it is (a phone still starting is waited for)
                    Transport::Fbus if !cur.installing => Stage::WaitingLink {
                        words: String::from("identifying"),
                    },
                    Transport::Fbus => Stage::Sending {
                        done: cur.sent_before,
                        total,
                    },
                    Transport::Irda => Stage::WaitingLink {
                        words: infrared_words(e),
                    },
                };
            }
            Update::Note { text, .. } => {
                if !cur.started && text.starts_with("waiting") {
                    e.stage = Stage::WaitingLink { words: text.clone() };
                }
            }
            Update::Progress { done, total: whole, .. } => {
                cur.job_total = *whole;
                let sent = cur.sent_before.saturating_add(*done).min(total);
                // everything sent: the phone checks and files what it got
                e.stage = if total > 0 && sent >= total {
                    Stage::WaitingPhone {
                        words: String::from("filing"),
                    }
                } else {
                    Stage::Sending { done: sent, total }
                };
                let tenth = (sent * 10).checked_div(total).unwrap_or(10);
                if cur.tenth != Some(tenth) {
                    cur.tenth = Some(tenth);
                    self.lines.push(format!(
                        "{} {}: {} % ({sent} of {total} bytes)",
                        e.id,
                        e.title,
                        tenth * 10
                    ));
                }
            }
            Update::Finished { result, .. } => {
                if result.is_ok() {
                    cur.sent_before = cur.sent_before.saturating_add(cur.job_total);
                }
                cur.job_total = 0;
                cur.job = None;
                cur.started = false;
                cur.result = Some(result.clone());
            }
        }
        if e.stage != before {
            self.changed = true;
            if let Stage::WaitingLink { words } | Stage::WaitingPhone { words } = &e.stage
                && !matches!(
                    (&before, &e.stage),
                    (Stage::WaitingLink { words: a }, Stage::WaitingLink { words: b }) if a == b
                )
            {
                let what = if matches!(e.stage, Stage::WaitingLink { .. }) {
                    "waiting for the link"
                } else {
                    "waiting for the phone"
                };
                self.lines.push(format!("{} {}: {what}: {words}", e.id, e.title));
            }
        }
    }

    /// Runs what can run now: the job after one that finished, the next item when none is being installed.
    pub fn pump(&mut self, port: &mut dyn PcPort) {
        loop {
            if let Some(cur) = self.current.as_mut() {
                let Some(r) = cur.result.take() else {
                    return; // a job runs
                };
                if !cur.installing {
                    // the phone answered who it is (or not): the install's own jobs now
                    cur.installing = true;
                    let next = match &r {
                        Ok(_) => cur.install.start(),
                        Err(e) => Next::Stopped(format!("the phone did not answer on the cable: {e}")),
                    };
                    self.follow(next, port, RefusedBy::Link);
                    continue;
                }
                let next = cur.install.next(&r);
                self.follow(next, port, refused_by(&r));
                continue;
            }
            let Some(k) = self
                .items
                .iter()
                .enumerate()
                .filter(|(_, e)| e.stage == Stage::Checked && e.plan.is_some())
                .min_by_key(|(_, e)| e.seq)
                .map(|(k, _)| k)
            else {
                return;
            };
            let e = &mut self.items[k];
            let Some(plan) = e.plan.clone() else { return };
            let cable = plan.transport == Link::Fbus;
            let mut install = Install::new(plan, self.opts.jobs);
            let first = if cable {
                // who the phone is, first; a failed start is the install's own refusal
                Next::Run(Job::Identify {
                    dialect: Dialect::Gnokii,
                    boot_timeout: self.opts.boot,
                })
            } else {
                install.start()
            };
            let line = format!(
                "{} {}: installing {}",
                e.id,
                e.title,
                e.route
                    .and_then(|r| e.routes.get(r))
                    .map_or_else(String::new, |r| route_words(r))
            );
            self.lines.push(line);
            self.current = Some(Current {
                item: e.id,
                install,
                installing: !cable,
                job: None,
                started: false,
                result: None,
                sent_before: 0,
                job_total: 0,
                tenth: None,
            });
            self.follow(first, port, RefusedBy::Check);
        }
    }

    /// What the install said next: its job to the port, or its end.
    fn follow(&mut self, next: Next, port: &mut dyn PcPort, by: RefusedBy) {
        let Some(cur) = self.current.as_mut() else { return };
        let Some(k) = self.items.iter().position(|e| e.id == cur.item) else {
            self.current = None;
            return;
        };
        let end = match next {
            Next::Run(job) => {
                let link = job.transport();
                match port.run(job) {
                    Ok(id) => {
                        cur.job = Some((link, id));
                        cur.started = false;
                        let e = &mut self.items[k];
                        if e.stage == Stage::Checked {
                            e.stage = Stage::WaitingLink {
                                words: match link {
                                    // the virtual PC takes the cable
                                    Transport::Fbus => String::from("cable"),
                                    Transport::Irda => infrared_words(e),
                                },
                            };
                            self.changed = true;
                        }
                        return;
                    }
                    Err(why) => Stage::Refused {
                        words: why,
                        by: RefusedBy::Link,
                    },
                }
            }
            Next::Done(words) => Stage::Installed { words },
            Next::Stopped(words) => Stage::Refused { words, by },
        };
        let e = &mut self.items[k];
        e.stage = end;
        let line = format!("{} {}: {}", e.id, e.title, e.stage.words());
        self.lines.push(line);
        self.current = None;
        self.changed = true;
    }

    /// The queue as the frontends show it.
    #[must_use]
    pub fn view(&self) -> ContentView {
        ContentView {
            phone: self.caps.map_or_else(String::new, |c| c.title.to_owned()),
            items: self
                .items
                .iter()
                .map(|e| ItemView {
                    id: e.id,
                    files: e.files.clone(),
                    title: e.title.clone(),
                    kind: e.kind.clone(),
                    bytes: e.bytes(),
                    routes: e
                        .routes
                        .iter()
                        .map(|r| RouteView {
                            via: via_of(r.transport),
                            words: route_words(r),
                            before: self
                                .caps
                                .and_then(|c| c.transport(r.transport))
                                .map(|t| t.before.iter().map(|s| s.text.to_owned()).collect())
                                .unwrap_or_default(),
                            after: r.after.iter().map(|s| s.text.to_owned()).collect(),
                        })
                        .collect(),
                    route: e.route,
                    stage: e.stage.clone(),
                    warnings: e.warnings.clone(),
                })
                .collect(),
        }
    }

    /// Whether the view changed since the last call.
    pub fn take_changed(&mut self) -> bool {
        core::mem::take(&mut self.changed)
    }

    /// What happened since the last call, a line each (`3 NgTest: 40 % (560 of 1391 bytes)`), for a log and the CLI's
    /// progress lines.
    pub fn take_lines(&mut self) -> Vec<String> {
        core::mem::take(&mut self.lines)
    }

    /// Whether an item waits or is being installed.
    #[must_use]
    pub fn busy(&self) -> bool {
        self.current.is_some() || self.items.iter().any(|e| e.stage == Stage::Checked)
    }

    /// The items installed and refused so far.
    #[must_use]
    pub fn counts(&self) -> (usize, usize) {
        let n = |f: fn(&Stage) -> bool| self.items.iter().filter(|e| f(&e.stage)).count();
        (
            n(|s| matches!(s, Stage::Installed { .. })),
            n(|s| matches!(s, Stage::Refused { .. })),
        )
    }
}

/// What an infrared route waits for: the person's step (turning the phone's infrared on), else the PC looking for the
/// phone (which it does meanwhile too).
fn infrared_words(e: &Entry) -> String {
    let steps: Vec<&str> = e.plan.as_ref().map(|p| p.before.clone()).unwrap_or_default();
    if steps.is_empty() {
        String::from("searching")
    } else {
        steps.join(" ")
    }
}
