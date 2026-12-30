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
//! One item at a time on each link, one job at a time, as a PC tool installs, each job a new tool session. The two links
//! do not wait for each other: the phones take content by infrared and answer on their cable at the same time \[C:run, on
//! 6220 06.34, 6610i 04.40, 7250i 05.41 and 5140 03.17\]. An item whose route needs the person first (turning infrared on)
//! waits in [`Stage::WaitingLink`] with the step while the virtual PC looks for the phone ([`FlowOptions::jobs`]' patience,
//! 60 s of guest time by default \[S\]), and what goes over the cable goes on meanwhile.
//!
//! An item over the cable first asks the phone who it is (gnokii's identify, `ngfxe-pc`'s `Job::Identify`), as a PC tool
//! connects before it writes. A phone that is still starting is asked again every few seconds, up to
//! [`FlowOptions::boot`] \[S\], with the cable let go between, so a PC tool can have it.
//!
//! What goes into a phone's Inbox is sent, not installed ([`Stage::Sent`]): the phone's person does the rest. A program is
//! installed once the phone's own list has it, which whoever reads the list says ([`QueueCmd::Listed`]); where nobody can
//! read that list it stays sent.
//!
//! A build with USB or Bluetooth and no FBUS cable takes its links in the order of its routes
//! ([`ContentCaps::in_order`]), and an item's view has the one it goes by. Of those that a person switches on in the
//! phone it is the first that is on; with none on, the item asks for its first, and goes by whichever comes on. The
//! next is tried only where the one before never came up: once the phone answered, asked its person or took a part, the
//! item stops there and isn't sent again by another way. A link that needs nothing of its person (a cable) and never
//! came up is not made up for by asking for one that does. An item whose person chose Bluetooth goes by it alone, and
//! waits until the phone has it on.
//!
//! A phone that takes no notice of the USB cable though it went in twice ([`Flow::unnoticed`]) may be asking its person
//! something first: the item says so ([`Stage::Unnoticed`]) and waits, the phone looked for again and again, and goes by
//! itself once the phone has its answers. Without them it ends after ten minutes ([`RefusedWhy::Unnoticed`]).
//!
//! A program put on a drive and opened there by the phone keeps its link until its person is done with the phone's installer
//! ([`PhoneAsk::Install`]): the phone runs one at a time. That it is installed is seen on the drive, as the phone then
//! deletes the file. One the phone was left alone with ([`QueueCmd::Listed`], not there) leaves the link to the next item;
//! its file is deleted when the item is sent again or cleared. A phone that leaves the file there has it deleted once its
//! installer lets go of it: the program was sent then, and whether its person installed it is not known.

use std::time::Duration;

use ngfxe_content::{
    Content, Install, InstallPlan, Item, JobOptions, Next, Options, PutInto, Refusal, Why, gather_from, goes_into,
    no_route, plan_route, routes_for,
};
use ngfxe_desc::content::{ContentCaps, InstallRecipe, Route, Transport as Link};
use ngfxe_host::clock::civil_from_days;
use ngfxe_media::personal::When;
use ngfxe_pc::fbus::Dialect;
use ngfxe_pc::job::{Ask, Job, JobError, Outcome};
use ngfxe_pc::{JobId, Transport, Update, irda};

use super::tasks::BETWEEN;
use super::{ContentFile, ContentView, ItemView, PhoneAsk, QueueCmd, RefusedBy, RefusedWhy, RouteView, Stage, Via};
use crate::files::{FolderHeld, series60};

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

    /// Stops the job `id` on `link`, whether it runs or waits its turn: it ends [`JobError::Stopped`] as its update says.
    fn stop(&mut self, link: Transport, id: JobId);

    /// Whether the phone can be met on `link` now: over a cable always, over infrared or Bluetooth while the phone has it
    /// on. A port that can't tell says yes.
    fn live(&self, link: Transport) -> bool {
        let _ = link;
        true
    }
}

/// Why the virtual PC stopped an item's job that the person cancelled.
pub const CANCELLED: &str = "cancelled";

/// How the flow plans and runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlowOptions {
    /// The links a route may take (every one by default: the virtual PC opens each on demand).
    pub links: Vec<Link>,
    /// The link a new item's route takes where the build offers one over it; `None`: the build's first route, as for a
    /// build that takes its links in order.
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
            links: vec![Link::Fbus, Link::Irda, Link::Bluetooth],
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
    /// The phone answered to it by that route: sent again, it goes by no other.
    met: bool,
    /// The links that never came up for it though they were on, by their lanes.
    tried: [bool; LANES.len()],
    /// None of the links it may go by is on in the phone: it waits for its person to switch one on.
    off: bool,
    /// The folder a person put it into.
    into: Option<PutInto>,
    plan: Option<InstallPlan>,
    stage: Stage,
    warnings: Vec<String>,
    /// The job that deletes what the phone has of it and did not install.
    leftover: Option<Job>,
    /// Its place in the queue (a retry queues it again, at the end).
    seq: u64,
    /// When its file was last changed (UTC), where that is known.
    modified: Option<When>,
}

/// `ms` since 1970 as a file's date, where the phones' calendar has it: from 1980 on.
fn date_of(ms: u64) -> Option<When> {
    let (days, s) = (ms / 86_400_000, ms / 1_000 % 86_400);
    let (year, month, day) = civil_from_days(i64::try_from(days).ok()?);
    let year = u16::try_from(year).ok().filter(|y| (1980..=2099).contains(y))?;
    let part = |n: u64| u8::try_from(n).ok();
    When::new(
        year,
        u8::try_from(month).ok()?,
        u8::try_from(day).ok()?,
        part(s / 3_600)?,
        part(s / 60 % 60)?,
        part(s % 60)?,
    )
}

impl Entry {
    fn bytes(&self) -> u64 {
        self.plan.as_ref().map_or(0, InstallPlan::bytes)
    }

    /// What is said beside it: how long the cable takes only until the phone has it, and not while the USB cable (`usb`)
    /// is in that one's place.
    fn notes(&self, usb: bool) -> impl Iterator<Item = &String> {
        let there = matches!(self.stage, Stage::Sent { .. } | Stage::Installed { .. });
        let slow = self.plan.as_ref().and_then(|p| p.slow.as_ref());
        self.warnings.iter().chain(slow.filter(|_| !usb && !there))
    }

    /// Whether it waits its turn, or for a link to come on.
    fn queued(&self) -> bool {
        self.stage == Stage::Checked || self.off
    }

    /// Whether the phone's own list tells that it is installed ([`RouteView::listed`]).
    fn listed(&self) -> bool {
        self.route
            .and_then(|r| self.routes.get(r))
            .is_some_and(|r| self.lists(r))
    }

    /// Whether it would by `route`: not one the phone only keeps.
    fn lists(&self, route: &Route) -> bool {
        route.listed() && !self.keeps(route)
    }

    /// Whether `route` puts it into the folder a person chose, where the phone doesn't open it ([`RouteView::kept`]).
    fn keeps(&self, route: &Route) -> bool {
        self.into.is_some() && goes_into(&route.recipe)
    }
}

/// The item being installed.
#[derive(Debug)]
struct Current {
    item: u32,
    install: Install,
    /// Whether the install's jobs have begun (over the cable, the phone is asked who it is first).
    installing: bool,
    /// Over the cable: when the phone was first asked, and when it is asked again.
    asked: Option<Duration>,
    again: Option<Duration>,
    /// What the person said of a name the phone has: whether its file is replaced.
    named: Option<bool>,
    /// The job running: its link and its number there.
    job: Option<(Transport, JobId)>,
    /// Whether that job has started (the link is its).
    started: bool,
    /// The phone answered a job of it, asked its person, or took a part of it.
    met: bool,
    /// Its link never came up ([`Install::unmet`]).
    unmet: bool,
    /// The job's result once it finished: the next job is made from it at the next pump.
    result: Option<Result<Outcome, JobError>>,
    /// Why the phone never came to answer who it is; else the install says why it stopped ([`Install::why`]).
    why: Option<Why>,
    /// The person cancelled it, and since when the install takes back what it wrote ([`Install::cancel`]).
    cancel: bool,
    cancelled: bool,
    /// The content's bytes the jobs before this one carried.
    sent_before: u64,
    /// This job's content (its progress's whole), 0 while it said none.
    job_total: u64,
    /// The last tenth said in a line.
    tenth: Option<u64>,
}

/// Who has the cable.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum OnCable {
    /// An item waits for a phone that did not answer; the cable is let go between its questions.
    Starting,
    /// An item is being installed.
    Installing,
}

/// The links in order.
const LANES: [Transport; 4] = [Transport::Fbus, Transport::Irda, Transport::Bluetooth, Transport::Usb];

/// A link's place in [`LANES`].
const fn lane(t: Transport) -> usize {
    match t {
        Transport::Fbus => 0,
        Transport::Irda => 1,
        Transport::Bluetooth => 2,
        Transport::Usb => 3,
    }
}

/// The link a route goes by.
pub(super) const fn transport_of(l: Link) -> Transport {
    match l {
        Link::Fbus => Transport::Fbus,
        Link::Irda => Transport::Irda,
        Link::Bluetooth => Transport::Bluetooth,
        Link::Usb => Transport::Usb,
    }
}

/// The question who the phone is, once: one still starting is asked again after a pause.
const ASK: Next = Next::Run(Job::Identify {
    dialect: Dialect::Gnokii,
    boot_timeout: Duration::ZERO,
});

/// How long after one look at a phone whose person installs a program comes the next, and after a step it did not take yet
/// the same step again.
const LOOK: Duration = Duration::from_secs(2);

/// How long after a program was opened comes the first look at a phone that leaves its file there: a look asks for the file's
/// delete, and the phone's installer must have the file by then. \[C:run: the 9500's did not after 4.1 s, and did in four
/// openings after 5.7 to 10.8 s; the 7710's did not after 0.5 s, and did after 2.9 s and 3.4 s\]; the rest is room for a busy
/// phone.
const STARTS: Duration = Duration::from_secs(30);

/// How much longer than one job's time a phone that takes no notice of the USB cable is looked for, of its own time: its
/// person may have to answer its first start's questions \[S\].
const ANSWERS: Duration = Duration::from_secs(600);

/// What an item over the cable waits for while the phone does not answer yet.
const STARTING: &str = "the phone is still starting";

/// The flow.
#[derive(Debug)]
pub struct Flow {
    caps: Option<&'static ContentCaps>,
    opts: FlowOptions,
    items: Vec<Entry>,
    next_id: u32,
    seq: u64,
    /// The item being installed on each link.
    current: [Option<Box<Current>>; LANES.len()],
    /// No item begins on the cable: another has its turn.
    held: bool,
    lines: Vec<String>,
    changed: bool,
    /// The jobs of cancelled items to stop at the next pump.
    stops: Vec<(Transport, JobId)>,
    /// What items left on the phone, to be deleted once their link is free, and the job doing so. Nothing is said of it.
    tidy: Vec<Job>,
    tidying: Option<(Transport, JobId)>,
    /// The links on which work began since [`Flow::take_begun`], by their lanes.
    begun: [bool; LANES.len()],
    /// The phone's time at the last pump.
    now: Duration,
    /// The USB cable is in the place of the FBUS one: what goes over the cable goes over USB.
    usb: bool,
}

/// A route's link, for people.
const fn via_of(t: Link) -> Via {
    match t {
        Link::Fbus => Via::Cable,
        Link::Irda => Via::Infrared,
        Link::Bluetooth => Via::Bluetooth,
        Link::Usb => Via::Usb,
    }
}

/// A way's link.
const fn link_of(v: Via) -> Link {
    match v {
        Via::Cable => Link::Fbus,
        Via::Infrared => Link::Irda,
        Via::Bluetooth => Link::Bluetooth,
        Via::Usb => Link::Usb,
    }
}

/// A route: where the content lands, the folder `into` where a person chose one and the route takes it there, and the link
/// the PC hands it over by: a choice's, or the one taken (`one`). Whether a card is in and has room is known only on the way,
/// so a phone with other words for its card has both.
fn route_words(r: &Route, into: Option<&PutInto>, one: bool) -> String {
    let by = match r.transport {
        Link::Fbus if one => ", over the cable",
        Link::Irda if one => ", over infrared",
        Link::Fbus => " (cable)",
        Link::Irda => " (infrared)",
        Link::Bluetooth => ", over Bluetooth",
        Link::Usb => ", over the USB cable",
    };
    let lands = match into {
        Some(i) if goes_into(&r.recipe) => i.words.clone(),
        _ => match r.recipe.card_folder() {
            Some(card) if card.lands != r.lands => format!("{} or {}", card.lands, r.lands),
            _ => r.lands.to_owned(),
        },
    };
    format!("{lands}{by}")
}

/// Why an install stopped, for the frontends.
const fn why_of(w: Why) -> RefusedWhy {
    match w {
        Why::NoAnswer => RefusedWhy::NoAnswer,
        Why::NoRoom => RefusedWhy::NoRoom,
        Why::NotTaken => RefusedWhy::NotTaken,
        Why::InstallerOpen => RefusedWhy::InstallerOpen,
        Why::Declined => RefusedWhy::Declined,
        Why::WrongCode => RefusedWhy::WrongCode,
        Why::Stopped => RefusedWhy::Stopped,
        Why::Other => RefusedWhy::Other,
    }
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
            current: Default::default(),
            held: false,
            lines: Vec::new(),
            changed: false,
            stops: Vec::new(),
            tidy: Vec::new(),
            tidying: None,
            begun: [false; LANES.len()],
            now: Duration::ZERO,
            usb: false,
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
                if !self.installs(item) {
                    self.drop_items(|e| e.id == item);
                }
            }
            QueueCmd::Clear => self.drop_items(|e| e.stage.ended()),
            QueueCmd::Cancel { item } => self.cancel(item),
            QueueCmd::CancelAll => {
                let all: Vec<u32> = self.items.iter().filter(|e| !e.stage.ended()).map(|e| e.id).collect();
                for item in all {
                    self.cancel(item);
                }
            }
            QueueCmd::Name { item, replace } => self.name(item, replace),
            QueueCmd::Listed { item, there } => self.listed(item, there),
        }
    }

    /// The items that `which` says off the list, and what the phone still has of them deleted.
    fn drop_items(&mut self, which: impl Fn(&Entry) -> bool) {
        let left = self.items.iter_mut().filter(|e| which(e));
        self.tidy.extend(left.filter_map(|e| e.leftover.take()));
        self.items.retain(|e| !which(e));
        self.changed = true;
    }

    /// What becomes of the name that `item` was told the phone has.
    fn name(&mut self, item: u32, replace: bool) {
        let Some(cur) = self.current.iter_mut().flatten().find(|c| c.item == item) else {
            return;
        };
        let e = self.items.iter_mut().find(|e| e.id == item);
        if let Some(e) = e.filter(|e| matches!(e.stage, Stage::NameTaken { .. })) {
            cur.named = Some(replace);
            // it may have taken them a while
            self.begun[lane(transport_of(e.routes[e.route.unwrap_or_default()].transport))] = true;
            e.stage = Stage::Connecting;
            self.changed = true;
        }
    }

    /// The phone's list has the program that `item` sent, or was left alone and has it not.
    fn listed(&mut self, item: u32, there: bool) {
        let Some(e) = self.items.iter_mut().find(|e| e.id == item) else {
            return;
        };
        if !e.listed() {
            return;
        }
        let (
            Stage::Sent { ask, .. }
            | Stage::WaitingPhone {
                ask: ask @ Some(PhoneAsk::Install),
                ..
            },
            Some(plan),
        ) = (&e.stage, &e.plan)
        else {
            return;
        };
        // its link is the next item's now
        if let Some(cur) = self
            .current
            .iter_mut()
            .find(|c| c.as_ref().is_some_and(|c| c.item == item))
        {
            let cur = cur.take();
            e.leftover = cur.as_ref().filter(|_| !there).and_then(|c| c.install.leftover());
            self.stops.extend(cur.and_then(|c| c.job));
        }
        let stage = if there {
            Stage::Installed {
                words: format!("{}: in {}", e.title, plan.lands),
            }
        } else {
            Stage::Sent {
                ask: ask.clone(),
                late: true,
            }
        };
        if e.stage != stage {
            e.stage = stage;
            self.lines.push(format!("{} {}: {}", e.id, e.title, e.stage.words()));
            self.changed = true;
        }
    }

    /// Cancels `item`: one waiting its turn ends at once; one being installed has its job stopped at the next pump, and
    /// what it wrote is taken back before it ends ([`Install::cancel`]). Either ends [`Stage::Cancelled`], and the next
    /// item goes on. A job that takes back what a refusal left is not stopped: the item ends as refused.
    fn cancel(&mut self, item: u32) {
        let Some(k) = self.items.iter().position(|e| e.id == item) else {
            return;
        };
        if self.items[k].stage.ended() {
            return;
        }
        let e = &mut self.items[k];
        let stage = match self.current.iter_mut().flatten().find(|c| c.item == item) {
            Some(cur) if cur.cancel => return,
            Some(cur) => {
                cur.cancel = true;
                if let Some(job) = cur.job.filter(|_| !(cur.installing && cur.install.cleaning())) {
                    self.stops.push(job);
                }
                Stage::Cancelling
            }
            None => Stage::Cancelled { words: String::new() },
        };
        e.off = false;
        e.stage = stage;
        self.lines.push(format!("{} {}: {}", e.id, e.title, e.stage.words()));
        self.changed = true;
    }

    /// Whether `item` is being installed.
    fn installs(&self, item: u32) -> bool {
        self.current.iter().flatten().any(|c| c.item == item)
    }

    /// Files dropped or picked: gathered (a JAD with its JAR is one item), each checked and planned on the build's
    /// caps, and queued. Returns the items' numbers.
    pub fn add(&mut self, files: Vec<ContentFile>) -> Vec<u32> {
        self.add_into(files, None)
    }

    /// [`Flow::add`], into a folder of the phone's a person chose: a file that can go into one goes by the cable, and the
    /// others where the phone keeps their kind.
    pub fn add_into(&mut self, files: Vec<ContentFile>, folder: Option<&FolderHeld>) -> Vec<u32> {
        let into = folder.map(|f| PutInto {
            id: f.id,
            path: f.path.clone(),
            words: f.words.clone(),
            card: f.card,
        });
        let dates: Vec<Option<When>> = files.iter().map(|f| f.modified.and_then(date_of)).collect();
        // each file's name and bytes moved into the plan's item, never copied
        let items: Vec<Item> = files
            .into_iter()
            .map(|f| Item {
                name: f.name,
                bytes: f.bytes,
            })
            .collect();
        let one = self.in_order();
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
                met: false,
                tried: Default::default(),
                off: false,
                into: None,
                plan: None,
                stage: Stage::Checked,
                warnings: Vec::new(),
                leftover: None,
                seq: self.seq,
                modified: from.first().and_then(|&k| dates.get(k).copied().flatten()),
            };
            match r {
                Ok(content) => {
                    e.title = content.title();
                    e.kind = content.kind().words().to_owned();
                    if let Some(caps) = self.caps {
                        e.routes = routes_for(caps, content.kind(), &self.opts.links);
                        if into.is_some() && e.routes.iter().any(|r| goes_into(&r.recipe)) {
                            e.routes.retain(|r| goes_into(&r.recipe));
                            e.into.clone_from(&into);
                        }
                        let preferred = self
                            .opts
                            .prefer
                            .filter(|_| !caps.in_order())
                            .and_then(|p| e.routes.iter().position(|r| r.transport == p));
                        e.route = (!e.routes.is_empty()).then(|| preferred.unwrap_or(0));
                    }
                    e.content = Some(content);
                    self.plan(&mut e);
                }
                Err(refusal) => {
                    e.title = refusal.what.clone();
                    e.stage = Stage::not_taken(refusal.why);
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
                        .map_or_else(String::new, |r| route_words(r, e.into.as_ref(), one))
                ),
            };
            self.lines.push(line);
            for w in e.notes(self.usb) {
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
        let Some(content) = &e.content else { return };
        let Some(caps) = self.caps else {
            let words = String::from("this phone's content caps are not known: nothing here knows what it takes");
            e.stage = Stage::refused(words, RefusedBy::Check);
            return;
        };
        let Some(route) = e.route.and_then(|k| e.routes.get(k)) else {
            e.stage = Stage::not_taken(no_route(caps, content.kind(), "which this phone has not"));
            return;
        };
        // of the phone's own drive, a person's folders alone take files
        let drive = matches!(route.recipe, InstallRecipe::PcSuiteFile { .. });
        if drive
            && e.into
                .as_ref()
                .is_some_and(|i| !i.card && !series60::is_persons(&i.path))
        {
            e.plan = None;
            e.stage = Stage::not_taken(String::from("no file is put into this folder: it is the phone's own"));
            return;
        }
        let opts = Options {
            transports: &self.opts.links,
            chunk: self.opts.chunk,
            into: e.into.as_ref(),
        };
        match plan_route(content, caps, route, &opts) {
            Ok(p) => {
                e.warnings.clone_from(&p.warnings);
                e.plan = Some(p);
                e.stage = Stage::Checked;
            }
            Err(Refusal { why, .. }) => {
                e.plan = None;
                e.stage = Stage::not_taken(why);
            }
        }
    }

    /// Whether the build takes its links in order, nobody asked.
    fn in_order(&self) -> bool {
        self.caps.is_some_and(ContentCaps::in_order)
    }

    /// Which links the phone can be met on, by their lanes: one with nothing to switch on in the phone always.
    fn on(&self, port: &dyn PcPort) -> [bool; LANES.len()] {
        let mut on = LANES.map(|t| port.live(t));
        for c in self.caps.map_or(&[][..], |c| c.transports) {
            on[lane(transport_of(c.transport))] |= c.before.is_empty();
        }
        on
    }

    /// The queued items, each on its way: the build's links in order, or the one its person chose.
    fn ways(&mut self, port: &dyn PcPort) {
        if !self.items.iter().any(Entry::queued) {
            return;
        }
        let (one, on) = (self.in_order(), self.on(port));
        for k in 0..self.items.len() {
            if !self.items[k].queued() {
                continue;
            }
            if one {
                self.way(k, on);
            } else {
                self.chosen_way(k, on);
            }
        }
    }

    /// The item `k` goes by its route and no other. By Bluetooth it waits, with the step, until the phone has it on.
    fn chosen_way(&mut self, k: usize, on: [bool; LANES.len()]) {
        let e = &mut self.items[k];
        let route = e.route.and_then(|n| e.routes.get(n));
        let off = route.is_some_and(|r| r.transport == Link::Bluetooth) && !on[lane(Transport::Bluetooth)];
        if e.off == off {
            return;
        }
        e.off = off;
        e.stage = if off { step_of(e) } else { Stage::Checked };
        self.lines.push(format!("{} {}: {}", e.id, e.title, e.stage.words()));
        self.changed = true;
    }

    /// The item `k` goes by the first of its routes whose link is on in the phone (`on`), one that was tried in vain left
    /// out; an item the phone answered to, by its own alone. With none on it asks for the first. Where every one was tried,
    /// or one that needs nothing of its person, it stays as it is.
    fn way(&mut self, k: usize, on: [bool; LANES.len()]) {
        let caps = self.caps;
        let by_itself = |r: &Route| {
            caps.and_then(|c| c.transport(r.transport))
                .is_some_and(|t| t.before.is_empty())
        };
        let e = &mut self.items[k];
        // a link that went off may be switched on again
        for (tried, on) in e.tried.iter_mut().zip(on) {
            *tried &= on;
        }
        let link = |n: usize| lane(transport_of(e.routes[n].transport));
        let mut open = (0..e.routes.len()).filter(|&n| !e.tried[link(n)] && (!e.met || e.route == Some(n)));
        let is_on = |&n: &usize| on[link(n)];
        let asks = !(0..e.routes.len()).any(|n| e.tried[link(n)] && by_itself(e.routes[n]));
        let (n, off) = match (open.clone().find(is_on), open.next().filter(|_| asks)) {
            (Some(n), _) => (n, false),
            (None, Some(n)) => (n, true),
            (None, None) => return,
        };
        if e.route == Some(n) && e.off == off && e.queued() {
            return;
        }
        let mut e = self.items.remove(k);
        e.route = Some(n);
        self.plan(&mut e);
        e.off = off && e.stage == Stage::Checked;
        if e.off {
            e.stage = step_of(&e);
        }
        let line = match &e.stage {
            Stage::Checked => format!(
                "{} {}: goes {}",
                e.id,
                e.title,
                route_words(e.routes[n], e.into.as_ref(), true)
            ),
            stage => format!("{} {}: {}", e.id, e.title, stage.words()),
        };
        self.lines.push(line);
        self.changed = true;
        self.items.insert(k, e);
    }

    /// Another route for an item that is not running ([`crate::content`]).
    fn choose(&mut self, item: u32, route: usize) {
        if self.installs(item) || self.in_order() {
            return;
        }
        let Some(k) = self.items.iter().position(|e| e.id == item) else {
            return;
        };
        let mut e = self.items.remove(k);
        if route < e.routes.len() && e.route != Some(route) {
            e.route = Some(route);
            if e.queued()
                || matches!(
                    e.stage,
                    Stage::Refused {
                        by: RefusedBy::Check,
                        ..
                    }
                )
            {
                e.off = false;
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
        self.tidy.extend(e.leftover.take());
        if self.in_order() && !e.met && !e.routes.is_empty() {
            e.route = Some(0);
        }
        e.tried = Default::default();
        self.plan(&mut e);
        let line = format!("{} {}: again: {}", e.id, e.title, e.stage.words());
        self.lines.push(line);
        self.items.insert(k, e);
        self.changed = true;
    }

    /// A job's update from the virtual PC on `link` (the others' are not the flow's).
    pub fn update(&mut self, link: Transport, u: &Update) {
        if let Update::Finished { id, .. } = u
            && self.tidying == Some((link, *id))
        {
            self.tidying = None;
            return;
        }
        // its job began once the phone had the link on
        let is_on = self.in_order() || link == Transport::Bluetooth;
        let Some(cur) = self.current[lane(link)].as_mut() else {
            return;
        };
        let Some((jl, jid)) = cur.job else { return };
        let id = match u {
            Update::Queued { id, .. }
            | Update::Started { id, .. }
            | Update::Note { id, .. }
            | Update::Progress { id, .. }
            | Update::Counted { id, .. }
            | Update::Asks { id, .. }
            | Update::Finished { id, .. } => *id,
            // the air around the phone is no install's, nor what the phone sends by itself, nor a synchronisation
            Update::Bluetooth(_) | Update::Headset(_) | Update::Arrival(_) | Update::Service { .. } => return,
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
        // cancelled: its stage stays until it ends, and only a job's end moves it on
        if cur.cancel {
            if let Update::Finished { result, .. } = u {
                (cur.job, cur.started, cur.job_total) = (None, false, 0);
                cur.result = Some(result.clone());
            }
            return;
        }
        match u {
            // another PC job has the link
            Update::Queued { .. } => {
                e.stage = Stage::WaitingLink {
                    words: String::from("busy"),
                    step: false,
                };
            }
            Update::Started { .. } => {
                cur.started = true;
                e.stage = match jl {
                    // the virtual PC asks the phone who it is (a phone still starting is waited for)
                    Transport::Fbus if !cur.installing => Stage::WaitingLink {
                        words: String::from(if cur.asked.is_some() { STARTING } else { "identifying" }),
                        step: false,
                    },
                    Transport::Fbus => Stage::Sending {
                        done: cur.sent_before,
                        total,
                    },
                    // looked for again: what the person may have to do stays said
                    _ if e.stage == Stage::Unnoticed && !cur.met => return,
                    // the file is there: its opening, and the looks whether its installer is done, say nothing new
                    _ if is_on && cur.sent_before > 0 => return,
                    _ if is_on => Stage::Connecting,
                    _ => step_of(e),
                };
            }
            Update::Note { text, .. } => {
                if !cur.started && text.starts_with("waiting") {
                    e.stage = Stage::WaitingLink {
                        words: text.clone(),
                        step: false,
                    };
                }
            }
            // the bytes of what the phone lists are no part of the item
            Update::Progress { total: whole, .. } if !cur.install.sends(*whole) => {}
            Update::Progress { done, total: whole, .. } => {
                cur.met = true;
                cur.job_total = *whole;
                let sent = cur.sent_before.saturating_add(*done).min(total);
                // everything sent: the phone checks and files what it got
                e.stage = if total > 0 && sent >= total {
                    Stage::WaitingPhone {
                        words: String::from("filing"),
                        ask: None,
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
            // over Bluetooth the phone asks its person before it takes anything
            Update::Asks { what: Some(what), .. } => {
                cur.met = true;
                let (words, ask) = match what {
                    Ask::Accept => (String::from("to be accepted"), PhoneAsk::Accept),
                    Ask::Code(code) => (format!("the code {code}"), PhoneAsk::Code { code: code.clone() }),
                };
                e.stage = Stage::WaitingPhone { words, ask: Some(ask) };
            }
            // answered
            Update::Asks { what: None, .. } => {
                if matches!(
                    e.stage,
                    Stage::WaitingPhone {
                        ask: Some(PhoneAsk::Accept | PhoneAsk::Code { .. }),
                        ..
                    }
                ) {
                    e.stage = Stage::Sending {
                        done: cur.sent_before,
                        total,
                    };
                }
            }
            // no install counts entries
            Update::Counted { .. }
            | Update::Bluetooth(_)
            | Update::Headset(_)
            | Update::Arrival(_)
            | Update::Service { .. } => {}
            Update::Finished { result, .. } => {
                if result.is_ok() {
                    cur.met = true;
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
            if let Stage::WaitingLink { words, .. } | Stage::WaitingPhone { words, .. } = &e.stage
                && !matches!(
                    (&before, &e.stage),
                    (Stage::WaitingLink { words: a, .. }, Stage::WaitingLink { words: b, .. }) if a == b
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

    /// Runs what can run at the phone's time `now`, on each link: the job after one that finished, the next item when none is
    /// being installed there.
    pub fn pump(&mut self, port: &mut dyn PcPort, now: Duration) {
        self.now = now;
        let usb = port.live(Transport::Usb) && !port.live(Transport::Fbus);
        self.changed |= usb != self.usb;
        self.usb = usb;
        for (link, id) in core::mem::take(&mut self.stops) {
            port.stop(link, id);
        }
        self.ways(&*port);
        for link in LANES {
            while self.pump_link(link, port, now) {}
        }
    }

    /// What can run on `link`; whether there may be more.
    fn pump_link(&mut self, link: Transport, port: &mut dyn PcPort, now: Duration) -> bool {
        if link == Transport::Usb
            && let Some(first) = self.looks_on(&*port, now)
        {
            self.follow(link, first, port, RefusedBy::Link);
            return true;
        }
        if let Some(cur) = self.current[lane(link)].as_mut() {
            // cancelled, its job stopped or ended: what it wrote is taken back (a job doing so already ends as it would)
            if cur.cancel && !cur.cancelled && cur.job.is_none() && !(cur.installing && cur.install.cleaning()) {
                cur.cancelled = true;
                (cur.again, cur.result) = (None, None);
                let next = if cur.installing {
                    cur.install.cancel()
                } else {
                    Next::Stopped(String::new())
                };
                self.follow(link, next, port, RefusedBy::Stopped);
                return true;
            }
            if let Some(replace) = cur.named.take() {
                let next = cur.install.named(replace);
                self.follow(link, next, port, RefusedBy::Phone);
                return true;
            }
            if cur.again.is_some_and(|t| now >= t) {
                cur.again = None;
                let next = if cur.installing { cur.install.look() } else { ASK };
                self.follow(link, next, port, RefusedBy::Link);
                return true;
            }
            let Some(r) = cur.result.take() else {
                return false; // a job runs, or the phone is let start
            };
            if cur.installing {
                cur.unmet = !cur.met && r.as_ref().is_err_and(|e| cur.install.unmet(e));
                let next = cur.install.next(&r);
                self.follow(link, next, port, refused_by(&r));
                return true;
            }
            let next = match &r {
                // the phone answered who it is: the install's own jobs now
                Ok(_) => {
                    cur.installing = true;
                    cur.install.start()
                }
                // over the FBUS cable, or the USB cable in its place
                Err(JobError::Fbus(_) | JobError::Link(_))
                    if now.saturating_sub(*cur.asked.get_or_insert(now)) < self.opts.boot =>
                {
                    cur.again = Some(now + BETWEEN);
                    let item = cur.item;
                    self.waits(item, STARTING);
                    return false;
                }
                Err(e) => {
                    cur.why = Some(Why::of(e));
                    Next::Stopped(format!("the phone did not answer on the cable: {e}"))
                }
            };
            self.follow(link, next, port, RefusedBy::Link);
            return true;
        }
        if self.held && link == Transport::Fbus {
            return false;
        }
        if self.tidying.is_some_and(|(l, _)| l == link) {
            return false;
        }
        if let Some(k) = self.tidy.iter().position(|j| j.transport() == link)
            && self.tidying.is_none()
        {
            self.tidying = port.run(self.tidy.remove(k)).ok().map(|id| (link, id));
            self.begun[lane(link)] = true;
            return true;
        }
        let Some(k) = self.next_on(link) else {
            return false;
        };
        let one = self.in_order();
        let e = &mut self.items[k];
        let Some(plan) = e.plan.clone() else { return false };
        let cable = link == Transport::Fbus;
        let jobs = JobOptions {
            modified: e.modified,
            ..self.opts.jobs
        };
        let mut install = Install::new(plan, jobs);
        // who the phone is, first; a failed start is the install's own refusal
        let first = if cable { ASK } else { install.start() };
        let line = format!(
            "{} {}: installing {}",
            e.id,
            e.title,
            e.route
                .and_then(|r| e.routes.get(r))
                .map_or_else(String::new, |r| route_words(r, e.into.as_ref(), one))
        );
        self.lines.push(line);
        self.begun[lane(link)] = true;
        self.current[lane(link)] = Some(Box::new(Current {
            item: e.id,
            install,
            installing: !cable,
            asked: None,
            again: None,
            named: None,
            job: None,
            started: false,
            met: false,
            unmet: false,
            result: None,
            why: None,
            cancel: false,
            cancelled: false,
            sent_before: 0,
            job_total: 0,
            tenth: None,
        }));
        self.follow(link, first, port, RefusedBy::Check);
        true
    }

    /// The next item that goes by `link`.
    fn next_on(&self, link: Transport) -> Option<usize> {
        let here = |p: &InstallPlan| transport_of(p.transport) == link;
        self.items
            .iter()
            .enumerate()
            .filter(|(_, e)| e.stage == Stage::Checked && e.plan.as_ref().is_some_and(here))
            .min_by_key(|(_, e)| e.seq)
            .map(|(k, _)| k)
    }

    /// The phone went back to a snapshot, and its time with it. A job under way is stopped by its link; an item between two
    /// questions to a starting phone ends as one whose question was.
    pub fn restored(&mut self, why: &str) {
        for cur in self.current.iter_mut().flatten() {
            if cur.again.take().is_some() {
                cur.result = Some(Err(JobError::Stopped(why.to_owned())));
            }
        }
    }

    /// `item` waits for `words`, said once.
    fn waits(&mut self, item: u32, words: &str) {
        let Some(e) = self.items.iter_mut().find(|e| e.id == item) else {
            return;
        };
        let stage = Stage::WaitingLink {
            words: words.to_owned(),
            step: false,
        };
        if e.stage != stage {
            e.stage = stage;
            self.changed = true;
            self.lines
                .push(format!("{} {}: waiting for the link: {words}", e.id, e.title));
        }
    }

    /// What the install said next: its job to the port, or its end.
    fn follow(&mut self, on: Transport, next: Next, port: &mut dyn PcPort, by: RefusedBy) {
        let one = self.in_order();
        let Some(cur) = self.current[lane(on)].as_mut() else {
            return;
        };
        let Some(k) = self.items.iter().position(|e| e.id == cur.item) else {
            self.current[lane(on)] = None;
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
                            e.stage = match link {
                                // the virtual PC takes the cable
                                Transport::Fbus => Stage::WaitingLink {
                                    words: String::from("cable"),
                                    step: false,
                                },
                                _ if one || link == Transport::Bluetooth => Stage::Connecting,
                                _ => step_of(e),
                            };
                            self.changed = true;
                        }
                        return;
                    }
                    Err(why) => {
                        cur.unmet = !cur.met;
                        Stage::refused(why, RefusedBy::Link)
                    }
                }
            }
            Next::Taken(name) => {
                let stage = Stage::NameTaken { name };
                self.stays(k, stage);
                return;
            }
            Next::Person => {
                cur.again = Some(self.now + if cur.install.starts() { STARTS } else { LOOK });
                let stage = Stage::WaitingPhone {
                    words: String::from("its installer asks"),
                    ask: Some(PhoneAsk::Install),
                };
                self.stays(k, stage);
                return;
            }
            Next::Later => {
                cur.again = Some(self.now + LOOK);
                if cur.install.queues() {
                    let stage = Stage::WaitingPhone {
                        words: String::from("its installer asks"),
                        ask: Some(PhoneAsk::Install),
                    };
                    self.stays(k, stage);
                    return;
                }
                let e = &self.items[k];
                self.lines.push(format!(
                    "{} {}: the phone does not take it yet: asked again",
                    e.id, e.title
                ));
                return;
            }
            Next::Done(_) if cur.install.hands_over() => {
                let p = cur.install.plan();
                // from the Inbox the phone's person installs a program; an installer that had it is done
                let inbox = matches!(p.recipe, InstallRecipe::ObexInbox { .. });
                Stage::Sent {
                    ask: (inbox && p.kind.is_app()).then_some(PhoneAsk::Inbox),
                    late: false,
                }
            }
            Next::Done(words) => Stage::Installed { words },
            Next::Stopped(words) if cur.cancelled => Stage::Cancelled { words },
            Next::Stopped(words) => {
                let why = match why_of(cur.why.unwrap_or(cur.install.why())) {
                    // the phone answered until then
                    RefusedWhy::NoAnswer if sent(&self.items[k].stage) => RefusedWhy::Stopped,
                    RefusedWhy::NoAnswer if self.items[k].stage == Stage::Unnoticed => RefusedWhy::Unnoticed,
                    why => why,
                };
                Stage::Refused {
                    words,
                    // the phone answered again since, and gave up what it had
                    by: match by {
                        RefusedBy::Phone if why == RefusedWhy::Stopped => RefusedBy::Link,
                        by => by,
                    },
                    why,
                    left: cur.install.left(),
                }
            }
        };
        let (met, unmet) = (cur.met, cur.unmet && matches!(end, Stage::Refused { .. }));
        let e = &mut self.items[k];
        e.stage = end;
        e.met |= met;
        let line = format!("{} {}: {}", e.id, e.title, e.stage.words());
        self.lines.push(line);
        self.current[lane(on)] = None;
        self.changed = true;
        if unmet && self.in_order() {
            self.items[k].tried[lane(on)] = true;
            let on = self.on(&*port);
            self.way(k, on);
        }
    }

    /// The phone took no notice of the USB cable though it went in again: the item that looks for it there says so. One
    /// the phone answered already looks for nothing.
    pub fn unnoticed(&mut self) {
        let Some(cur) = self.current[lane(Transport::Usb)].as_ref().filter(|c| !c.met) else {
            return;
        };
        let looks = |e: &Entry| e.id == cur.item && e.stage == Stage::Connecting;
        if let Some(k) = self.items.iter().position(looks) {
            self.stays(k, Stage::Unnoticed);
        }
    }

    /// Whether an item waits until the phone notices the USB cable ([`Flow::unnoticed`]).
    #[must_use]
    pub fn waits_for_answers(&self) -> bool {
        let waits = |c: &Current| !c.met && self.items.iter().any(|e| e.id == c.item && e.stage == Stage::Unnoticed);
        self.current[lane(Transport::Usb)].as_deref().is_some_and(waits)
    }

    /// The first job of an item anew, whose phone took no notice of the USB cable in all of its job's time: the person may
    /// still have to answer it. Not where another link of the item's is on, which is tried next, nor after [`ANSWERS`].
    fn looks_on(&mut self, port: &dyn PcPort, now: Duration) -> Option<Next> {
        if !self.waits_for_answers() {
            return None;
        }
        let on = self.on(port);
        let cur = self.current[lane(Transport::Usb)].as_mut()?;
        let e = self.items.iter().find(|e| e.id == cur.item)?;
        let unmet = |r: &Result<Outcome, JobError>| r.as_ref().is_err_and(|e| cur.install.unmet(e));
        if cur.cancel || !cur.result.as_ref().is_some_and(unmet) {
            return None;
        }
        let other = |r: &&Route| {
            let l = lane(transport_of(r.transport));
            l != lane(Transport::Usb) && on[l] && !e.tried[l]
        };
        if e.routes.iter().any(other) || now.saturating_sub(*cur.asked.get_or_insert(now)) >= ANSWERS {
            return None;
        }
        let jobs = JobOptions {
            modified: e.modified,
            ..self.opts.jobs
        };
        cur.result = None;
        cur.install = Install::new(e.plan.clone()?, jobs);
        Some(cur.install.start())
    }

    /// The item `k` goes no further until its person says so: `stage`, said once.
    fn stays(&mut self, k: usize, stage: Stage) {
        let e = &mut self.items[k];
        if e.stage != stage {
            e.stage = stage;
            self.lines.push(format!("{} {}: {}", e.id, e.title, e.stage.words()));
            self.changed = true;
        }
    }

    /// The queue as the frontends show it.
    #[must_use]
    pub fn view(&self) -> ContentView {
        let one = self.in_order();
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
                        .enumerate()
                        .filter(|&(n, _)| !one || Some(n) == e.route)
                        .map(|(_, r)| RouteView {
                            via: via_of(r.transport),
                            words: route_words(r, e.into.as_ref(), one),
                            before: self
                                .caps
                                .and_then(|c| c.transport(r.transport))
                                .map(|t| t.before.iter().map(|s| s.text.to_owned()).collect())
                                .unwrap_or_default(),
                            after: r.after.iter().map(|s| s.text.to_owned()).collect(),
                            listed: e.lists(r),
                            kept: e.keeps(r),
                        })
                        .collect(),
                    route: if one { e.route.map(|_| 0) } else { e.route },
                    stage: e.stage.clone(),
                    warnings: e.notes(self.usb).cloned().collect(),
                })
                .collect(),
            // the module's to say: it sees the links
            on: Vec::new(),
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

    /// Whether work began on `link` since the last call: an item, or the rest of one its person said something about. Its
    /// later jobs do not count, so a cable pulled out meanwhile stays out.
    pub fn take_begun(&mut self, link: Transport) -> bool {
        core::mem::take(&mut self.begun[lane(link)])
    }

    /// Whether anything still needs `link`: an item that waits for it or is on it, a program sent over it that the phone's
    /// list is still to tell of, or what an item left on the phone.
    #[must_use]
    pub fn needs(&self, link: Transport) -> bool {
        let told = |e: &Entry| {
            matches!(e.stage, Stage::Sent { .. })
                && e.listed()
                && e.plan.as_ref().is_some_and(|p| transport_of(p.transport) == link)
        };
        self.current[lane(link)].is_some()
            || self.next_on(link).is_some()
            || self.tidying.is_some_and(|(t, _)| t == link)
            || self.tidy.iter().any(|j| j.transport() == link)
            || self.items.iter().any(told)
    }

    /// Holds the cable's next item back, or lets it begin; the one being installed goes on.
    pub fn hold(&mut self, held: bool) {
        self.held = held;
    }

    /// Who has the cable; `None` while no item has begun there.
    #[must_use]
    pub fn on_cable(&self) -> Option<OnCable> {
        let cur = self.current[lane(Transport::Fbus)].as_ref()?;
        // a phone that answers is asked once, as a part of the install
        Some(if cur.installing || cur.asked.is_none() {
            OnCable::Installing
        } else {
            OnCable::Starting
        })
    }

    /// Whether an item waits for the cable, or has it.
    #[must_use]
    pub fn wants_cable(&self) -> bool {
        self.on_cable().is_some() || self.next_on(Transport::Fbus).is_some()
    }

    /// Whether an item waits or is being installed, or what one left on the phone is still to be deleted.
    #[must_use]
    pub fn busy(&self) -> bool {
        self.current.iter().any(Option::is_some)
            || self.items.iter().any(Entry::queued)
            || !self.tidy.is_empty()
            || self.tidying.is_some()
    }

    /// The items installed or sent, and refused, so far.
    #[must_use]
    pub fn counts(&self) -> (usize, usize) {
        let n = |f: fn(&Stage) -> bool| self.items.iter().filter(|e| f(&e.stage)).count();
        (
            n(|s| matches!(s, Stage::Installed { .. } | Stage::Sent { .. })),
            n(|s| matches!(s, Stage::Refused { .. })),
        )
    }
}

/// Whether the phone has taken a part of the item.
const fn sent(s: &Stage) -> bool {
    matches!(s, Stage::Sending { done, .. } if *done > 0)
}

/// The person's step that a route over the air waits for: turning the phone's infrared or Bluetooth on.
fn step_of(e: &Entry) -> Stage {
    let steps: Vec<&str> = e.plan.as_ref().map(|p| p.before.clone()).unwrap_or_default();
    Stage::WaitingLink {
        words: if steps.is_empty() {
            String::from("searching")
        } else {
            steps.join(" ")
        },
        step: !steps.is_empty(),
    }
}
