// SPDX-License-Identifier: MPL-2.0

//! The PC module's portable work (tested natively): the install flow ([`crate::content::flow`]) and `ngfxe-pc`'s
//! engines, one per link, on the machine's guest time; what the browser's virtual PC (`ngfxe-web-pc`, its own wasm
//! module) exports to its worker, and what the desktop's core runs natively. It lives here because the PC module's
//! binary, an app, can be no one's dependency.
//!
//! Once a slice the worker's glue hands it what the machine module's far ends saw ([`Seen`]: whether the PC holds each
//! link's cable, the phone's bytes there, the notes on its waiting work, a restore) with the guest time, and takes back
//! its bytes for the phone and the links it wants ([`PcModule::exchange`]). The engines run as the native virtual PC's
//! do (`ngfxe_hostlink::virtual_pc`; shared code in `ngfxe_pc::virtual_pc`): made when a job first needs one, or at once
//! on a link the phone sends files by, with the same seed; ticked with guest time and given the phone's bytes only while
//! holding the cable; a job interrupted by a restore stopped with the same reason; its steps in the same words.
//!
//! What else a person asks of the phone's cable ([`Tasks`]: its personal data read, files deleted) shares it with the
//! installs that go over it, a task and an item in turn. An item by infrared holds neither up. The contacts of a phone
//! that a question for them can restart ([`PcIdent::memory`]) are read from its memory, which the PC asks its driver for
//! ([`Exchanged::memory`]): that takes no cable.
//!
//! The PC also synchronises the phone's contacts and calendar ([`Syncs`]), with the running phone's own Sync service, lent
//! to it for that ([`Exchanged::sync`], [`PcModule::lent`]).
//!
//! On a link the build sends files by (`ContentCaps::sends`) the PC is there for the phone from its start: it answers when
//! the phone looks for one and takes what it sends ([`Received`]). That costs the machine nothing while the phone is
//! quiet: the PC keeps the cable without work ([`Exchanged::there`]). Over Bluetooth a headset may be there beside it
//! ([`PcModule::headset`]).

use std::time::Duration;

use crate::content::cable::{self, Exchanged, PcIdent, Seen, Upload};
use crate::content::changes::Changes;
use crate::content::flow::{CANCELLED, Flow, FlowOptions, OnCable, PcPort, transport_of};
use crate::content::headset::{HeadsetCmd, HeadsetView};
use crate::content::received::{Received, ReceivedView};
use crate::content::syncs::Syncs;
use crate::content::tasks::Tasks;
use crate::content::{ContentFile, ContentView, QueueCmd, Via};
use crate::files::{FileHeld, FilesDeleted, FilesDeleting, FolderHeld, FolderMade};
use crate::personal::{PersonalFound, PersonalList, PersonalView, words};
use crate::sync::PcSync;
use ngfxe_desc::content::{Route, Transport as Link};
use ngfxe_pc::bluetooth::{Event as Air, Heard};
use ngfxe_pc::virtual_pc::{RESTORED, SEED};
use ngfxe_pc::{Arrival, Job, JobId, Pc, Transport, Update};

/// The links in the exchange's order ([`crate::content::cable`]).
pub const LINKS: [Transport; cable::LINKS] = [Transport::Fbus, Transport::Irda, Transport::Bluetooth, Transport::Usb];

/// The links the content caps name, in that order.
const CAPS_LINKS: [Link; cable::LINKS] = [Link::Fbus, Link::Irda, Link::Bluetooth, Link::Usb];

/// How long a job looks for the phone on the USB cable before the cable goes out and in again, of the phone's own time: the
/// 7610 notices one that goes in within half a second, and never one that was in while it started \[C:run\].
const NOTICES: Duration = Duration::from_secs(3);

/// How long a job of the FBUS cable's looks for the phone on the USB cable, of the phone's own time.
const LOOKS: Duration = Duration::from_secs(10);

/// The cable's place in [`LINKS`].
const CABLE: usize = index(Transport::Fbus);
/// Bluetooth's.
const AIR: usize = index(Transport::Bluetooth);

/// A link's place in [`LINKS`].
const fn index(t: Transport) -> usize {
    match t {
        Transport::Fbus => 0,
        Transport::Irda => 1,
        Transport::Bluetooth => 2,
        Transport::Usb => 3,
    }
}

/// A link as the page names it.
pub(super) const fn via(t: Transport) -> Via {
    match t {
        Transport::Fbus => Via::Cable,
        Transport::Irda => Via::Infrared,
        Transport::Bluetooth => Via::Bluetooth,
        Transport::Usb => Via::Usb,
    }
}

/// The engines, one per link, made when a job first needs one (boxed: an engine is large, and the module is made on the
/// stack); the links the board has.
#[derive(Debug)]
struct Engines {
    pcs: [Option<Box<Pc>>; cable::LINKS],
    now: Duration,
    links: [bool; cable::LINKS],
    /// The links the phone can be met on now ([`Seen::live`]).
    live: [bool; cable::LINKS],
    /// The jobs of the FBUS cable's that its phone does over the USB cable, by their numbers there.
    on_usb: Vec<JobId>,
}

impl Engines {
    /// The engine at `k`, made when it is first needed.
    fn at(&mut self, k: usize) -> &mut Pc {
        let now = self.now;
        self.pcs[k].get_or_insert_with(|| Box::new(Pc::new(LINKS[k], now, SEED)))
    }

    /// Whether the USB cable is where the FBUS cable would go: the phone gives the same services over it, and a PC on the
    /// FBUS cable gets no answer \[C:run: the 6230\].
    fn usb_instead(&self) -> bool {
        self.live[index(Transport::Usb)] && !self.live[CABLE]
    }

    /// The links a person turns on in the phone that are on, as the page names them.
    fn on(&self) -> Vec<Via> {
        let turned = [Transport::Irda, Transport::Bluetooth].into_iter();
        turned.filter(|t| self.live[index(*t)]).map(via).collect()
    }

    /// Ends the job `id` on `link` for `why`, over whichever cable it goes.
    fn end(&mut self, link: Transport, id: JobId, why: &str) {
        let on_usb = link == Transport::Fbus && self.on_usb.contains(&id);
        let over = if on_usb { Transport::Usb } else { link };
        if let Some(pc) = self.pcs[index(over)].as_mut() {
            pc.stop(id, why);
        }
    }

    /// The link whose job `u` is of: the FBUS cable's too where its job went over the USB cable (`t`).
    fn link_of(&mut self, t: Transport, u: &Update) -> Transport {
        let (id, ended) = match u {
            Update::Queued { id, .. }
            | Update::Started { id, .. }
            | Update::Note { id, .. }
            | Update::Progress { id, .. }
            | Update::Counted { id, .. }
            | Update::Asks { id, .. }
            | Update::Service { id, .. } => (*id, false),
            Update::Finished { id, .. } => (*id, true),
            Update::Bluetooth(_) | Update::Arrival(_) | Update::Headset(_) => return t,
        };
        let Some(k) = self.on_usb.iter().position(|j| t == Transport::Usb && *j == id) else {
            return t;
        };
        if ended {
            self.on_usb.swap_remove(k);
        }
        Transport::Fbus
    }
}

impl PcPort for Engines {
    fn run(&mut self, job: Job) -> Result<JobId, String> {
        let t = job.transport();
        let k = index(t);
        if !self.links[k] {
            return Err(format!("this phone has no {} link", t.name()));
        }
        let on_usb = t == Transport::Fbus && self.usb_instead();
        let (k, job) = if on_usb {
            let job = Job::OnUsb {
                job: Box::new(job),
                timeout: LOOKS,
            };
            (index(Transport::Usb), job)
        } else {
            (k, job)
        };
        let id = self
            .at(k)
            .push(job)
            .map_err(|j| format!("the {} link cannot take {}", t.name(), j.what()))?;
        if on_usb {
            self.on_usb.push(id);
        }
        Ok(id)
    }

    fn stop(&mut self, link: Transport, id: JobId) {
        self.end(link, id, CANCELLED);
    }

    fn live(&self, link: Transport) -> bool {
        self.live[index(link)]
    }
}

/// The PC module.
#[derive(Debug)]
pub struct PcModule {
    flow: Flow,
    tasks: Tasks,
    /// What a person changes in the folders of a phone that shows its drives over OBEX.
    changes: Changes,
    /// The synchronisations with the phone.
    syncs: Syncs,
    /// The files the phone sent.
    received: Received,
    /// How the headset stands.
    headset: HeadsetView,
    /// It is not told since it changed.
    headset_moved: bool,
    /// A task ran since the last item: the next turn at the cable is an install's.
    task_last: bool,
    engines: Engines,
    /// The steps not handed back yet.
    lines: Vec<String>,
    /// The machine's step at the last exchange (the lines say it).
    steps: u64,
    /// The jobs given outside the flow ([`PcModule::job`]) not ended yet: their ends are said too.
    own: Vec<(Transport, JobId)>,
    /// Since when a job looks for the phone on the USB cable, and whether the cable went out and in again for it already.
    looks: Option<(Duration, bool)>,
    /// The links that were on in the phone when the page was last told ([`ContentView::on`]).
    told_on: Vec<Via>,
}

impl PcModule {
    /// The PC module for `phone`: its content caps found by its identity over the enabled families
    /// (`ngfxe_catalogue::content_caps`; none: every item refused), the routes over its board's links.
    #[must_use]
    pub fn new(phone: &PcIdent) -> PcModule {
        let caps = ngfxe_catalogue::content_caps(&phone.product, &phone.version);
        let links: Vec<Link> = CAPS_LINKS
            .into_iter()
            .zip(phone.links)
            .filter_map(|(l, has)| has.then_some(l))
            .collect();
        let drives = |r: &Route| Some((transport_of(r.transport), r.recipe.card_drive()?));
        let mut over = caps
            .iter()
            .flat_map(|c| c.routes)
            .filter(|r| links.contains(&r.transport));
        let changes = Changes::over(over.find_map(drives));
        let ways = caps.iter().flat_map(|c| c.syncs);
        let ways = ways.filter(|s| links.contains(&s.transport));
        let version = ways.clone().next().and_then(|s| s.version);
        let syncs = ways.fold(Syncs::default().of_board(version), |all, s| {
            let names = s.names.map(|n| ngfxe_syncml::Names {
                service: n.pc,
                stores: n.stores,
            });
            let all = all.over(transport_of(s.transport), s.notes, names.unwrap_or_default());
            if s.unversioned { all.unversioned() } else { all }
        });
        let mut pcs = [const { None }; cable::LINKS];
        let mut received = Received::default();
        for (k, l) in CAPS_LINKS.into_iter().enumerate() {
            // over the cable a phone sends nothing by itself
            if l != Link::Fbus && phone.links[k] && caps.is_some_and(|c| c.sends_by(l)) {
                let pc = Pc::new(LINKS[k], Duration::ZERO, SEED);
                pcs[k].insert(Box::new(pc)).listen(true);
                received.listens();
            }
        }
        PcModule {
            flow: Flow::with(
                caps,
                FlowOptions {
                    links,
                    ..FlowOptions::default()
                },
            ),
            tasks: Tasks::new(phone.memory),
            changes,
            syncs,
            received,
            headset: HeadsetView::default(),
            headset_moved: false,
            task_last: false,
            engines: Engines {
                pcs,
                now: Duration::ZERO,
                links: phone.links,
                live: Default::default(),
                on_usb: Vec::new(),
            },
            lines: Vec::new(),
            steps: 0,
            own: Vec::new(),
            looks: None,
            told_on: Vec::new(),
        }
    }

    /// Files dropped or picked (a JAD and its JAR together): checked, planned, queued; returns their items' ids. The
    /// flow's lines about them go to the log with the next exchange.
    pub fn add(&mut self, files: Vec<ContentFile>) -> Vec<u32> {
        self.flow.add(files)
    }

    /// [`PcModule::add`], into a folder of the phone's a person chose ([`Flow::add_into`]).
    pub fn add_into(&mut self, files: Vec<ContentFile>, folder: Option<&FolderHeld>) -> Vec<u32> {
        self.flow.add_into(files, folder)
    }

    /// The files the phone sent.
    #[must_use]
    pub const fn received(&self) -> &Received {
        &self.received
    }

    /// The files the phone sent, when they changed since the last call; at first, once the PC listens, none.
    pub fn received_changed(&mut self) -> Option<ReceivedView> {
        self.received.view_changed()
    }

    /// What the operator's picture server tells of the pictures the phone uploads ([`Received::uploaded`]).
    pub fn uploaded(&mut self, u: Upload) {
        if !self.received.uploaded(u) {
            self.lines.push(format!(
                "PC        step {} a picture the phone uploaded is not kept: the list is full",
                self.steps
            ));
        }
    }

    /// Files the phone sent, no longer kept ([`Received::clear`]).
    pub fn clear_received(&mut self, ids: &[String]) {
        self.received.clear(ids);
    }

    /// The headset beside the phone comes, goes, or has its button pressed. On a board without Bluetooth there is none.
    pub fn headset(&mut self, c: HeadsetCmd) {
        if !self.engines.links[AIR] {
            return;
        }
        match c {
            HeadsetCmd::Near { on } => {
                // one that never came has nothing to leave
                if on || self.headset.near {
                    let now = self.engines.now;
                    self.engines.at(AIR).set_headset(on, now);
                }
                if on != self.headset.near {
                    self.headset_is(HeadsetView {
                        near: on,
                        ..HeadsetView::default()
                    });
                }
            }
            HeadsetCmd::Press => {
                if let Some(h) = self.engines.pcs[AIR].as_mut().and_then(|pc| pc.headset()) {
                    h.press();
                }
            }
        }
    }

    fn headset_is(&mut self, v: HeadsetView) {
        self.headset_moved |= v != self.headset;
        self.headset = v;
    }

    /// Something happened at the headset: how it stands then. What it still says as it goes changes nothing.
    fn heard(&mut self, h: Heard) {
        if !self.headset.near {
            return;
        }
        let v = self.headset;
        self.headset_is(match h {
            Heard::Connected => HeadsetView { connected: true, ..v },
            Heard::Gone => HeadsetView {
                connected: false,
                call: false,
                ..v
            },
            Heard::Voice(call) => HeadsetView { call, ..v },
            Heard::Ring | Heard::Speaker(_) | Heard::Microphone(_) => v,
        });
    }

    /// How the headset stands, when that changed since the last call.
    pub fn headset_changed(&mut self) -> Option<HeadsetView> {
        core::mem::take(&mut self.headset_moved).then_some(self.headset)
    }

    /// Lists of the phone's personal data to read ([`Tasks::read`]).
    pub fn read_personal(&mut self, lists: &[PersonalList]) {
        self.tasks.read(lists);
    }

    /// The person stopped those reads.
    pub fn stop_personal(&mut self) {
        let id = self.tasks.stop_reads();
        self.stop(id);
    }

    /// How far the reads of personal data are, when that changed since the last call.
    pub fn personal_changed(&mut self) -> Option<PersonalView> {
        self.tasks.view_changed()
    }

    /// The lists read since the last call.
    pub fn personal_found(&mut self) -> Vec<PersonalFound> {
        self.tasks.take_found()
    }

    /// Files and folders to delete from the phone ([`Changes::delete`], [`Tasks::delete`]).
    pub fn delete_files(&mut self, files: Vec<FileHeld>, folders: Vec<FolderHeld>) {
        if self.changes.there() {
            self.changes.delete(files, folders);
        } else {
            self.tasks.delete(files, folders);
        }
    }

    /// A folder to make on the phone ([`Changes::make`], [`Tasks::make`]).
    pub fn make_folder(&mut self, into: FolderHeld, name: String) {
        if self.changes.there() {
            self.changes.make(into, name);
        } else {
            self.tasks.make(into, name);
        }
    }

    /// The person stopped the delete.
    pub fn stop_delete(&mut self) {
        if let Some((t, id)) = self.changes.stop_delete()
            && let Some(pc) = self.engines.pcs[index(t)].as_mut()
        {
            pc.stop(id, "stopped by the person");
        }
        let id = self.tasks.stop_delete();
        self.stop(id);
    }

    /// The delete that waits or is under way, when it moved since the last call.
    pub fn files_deleting(&mut self) -> Option<FilesDeleting> {
        self.tasks
            .deleting_changed()
            .or_else(|| self.changes.deleting_changed())
    }

    /// The deletes that ended since the last call.
    pub fn files_deleted(&mut self) -> Vec<FilesDeleted> {
        let mut ended = self.tasks.take_deleted();
        ended.extend(self.changes.take_deleted());
        ended
    }

    /// What became of the folders to make since the last call.
    pub fn folders_made(&mut self) -> Vec<FolderMade> {
        let mut made = self.tasks.take_made();
        made.extend(self.changes.take_made());
        made
    }

    /// Synchronises the phone with the PC, or makes it ready to do so over the `air`, after a `restart` the person agreed
    /// to, over the link they chose ([`Syncs::ask`]).
    pub fn synchronise(&mut self, restart: bool, air: bool, over: Option<Via>) {
        self.syncs.ask(restart, air, over);
    }

    /// The person stopped that.
    pub fn stop_synchronise(&mut self) {
        if let Some((t, id)) = self.syncs.stop()
            && let Some(pc) = self.engines.pcs[index(t)].as_mut()
        {
            pc.stop(id, "stopped by the person");
        }
    }

    /// The copy of the phone's Sync service the last exchange asked for ([`Syncs::lent`]), before this one.
    pub fn lent(&mut self, octets: &[u8]) {
        self.syncs.lent(octets);
    }

    /// How the synchronisation goes, when that changed since the last call.
    pub fn synchronised(&mut self) -> Option<PcSync> {
        self.syncs.view_changed()
    }

    fn stop(&mut self, id: Option<JobId>) {
        if let Some(id) = id {
            self.engines.end(Transport::Fbus, id, "stopped by the person");
        }
    }

    /// The next turns at the cable: an install's item and a task, one after the other where both wait. `card`: there is a
    /// SIM card in the phone.
    fn turns(&mut self, card: bool) {
        let now = self.engines.now;
        let mine = self.tasks.wants(now) && !(self.task_last && self.flow.wants_cable());
        self.flow.hold(self.tasks.running() || mine);
        self.flow.pump(&mut self.engines, now);
        let taken = self.flow.on_cable().map(|c| match c {
            OnCable::Starting => words::STARTING,
            OnCable::Installing => words::INSTALL,
        });
        if taken.is_some() {
            self.task_last = false;
        }
        if let Some(id) = self.tasks.pump(&mut self.engines, now, taken, card) {
            self.task_last = true;
            self.own.push((Transport::Fbus, id));
        }
        self.own.extend(self.changes.pump(&mut self.engines));
        self.own.extend(self.syncs.pump(&mut self.engines));
    }

    /// A job of its own outside the flow (the driver's test: `tests/tests/virtual_pc.rs`) on its link's engine; returns
    /// its number. Its steps and end go to the log with the exchanges, worded like the flow's jobs.
    ///
    /// # Errors
    ///
    /// Why not: the board has no such link; the link cannot take the job.
    pub fn job(&mut self, job: Job) -> Result<JobId, String> {
        let t = job.transport();
        let id = self.engines.run(job)?;
        self.own.push((t, id));
        Ok(id)
    }

    /// A command of the page's: a route chosen, an item sent again or removed, the finished ones cleared.
    pub fn command(&mut self, c: QueueCmd) {
        self.flow.command(c);
    }

    /// The part of the phone's flash that has its contacts, which the last exchange asked for ([`Exchanged::memory`]):
    /// before the next.
    pub fn memory(&mut self, flash: &[u8]) {
        if let Some(said) = self.tasks.memory(flash, self.engines.now) {
            self.lines.push(format!("PC        step {} {said}", self.steps));
        }
    }

    /// One slice's exchange: the machine's guest time and step, what each link's far end saw and whether there is a SIM `card`
    /// in the phone in; the PC's bytes, the links it wants and the step lines out.
    pub fn exchange(&mut self, guest: Duration, steps: u64, seen: &[Seen; cable::LINKS], card: bool) -> Exchanged {
        // the guest time went back: a snapshot was loaded (its restore says so too, `Seen::replugged`)
        let back = guest < self.engines.now;
        self.engines.now = guest;
        self.engines.live = core::array::from_fn(|k| seen[k].live);
        self.steps = steps;
        let mut ups: Vec<(Transport, Update)> = Vec::new();
        for (k, s) in seen.iter().enumerate() {
            let Some(pc) = self.engines.pcs[k].as_mut() else {
                continue;
            };
            for n in &s.notes {
                pc.note_waiting(n);
            }
            if s.replugged || back {
                pc.restored(RESTORED);
            }
            if s.held {
                // the native order: the clock first, then the phone's bytes of the slice
                pc.tick(guest);
                if !s.bytes.is_empty() {
                    pc.input(guest, &s.bytes);
                }
            }
            let mut u = Vec::new();
            pc.drain(&mut u);
            ups.extend(u.into_iter().map(|u| (LINKS[k], u)));
        }
        self.syncs.sees(self.sync_pc().and_then(Pc::connected));
        self.updates(core::mem::take(&mut ups));
        if back || seen.iter().any(|s| s.replugged) {
            self.tasks.restored();
            self.changes.restored();
            self.syncs.restored();
            self.flow.restored(RESTORED);
        }
        self.turns(card);
        let sync_usb = self.syncs.link() == Some(Transport::Usb);
        let begun = self.changes.take_begun() && self.changes.over_usb() || self.syncs.take_begun() && sync_usb;
        let mut x = Exchanged {
            cable_in: self.flow.take_begun(Transport::Usb) || begun,
            ..Exchanged::default()
        };
        for (k, s) in seen.iter().enumerate() {
            let Some(pc) = self.engines.pcs[k].as_mut() else {
                continue;
            };
            if s.held {
                x.out[k] = pc.output(guest);
            }
            x.want[k] = pc.active() || pc.has_output();
            x.there[k] = pc.present();
            // what a job just started said (queued, started) goes with the slice it started in
            let mut u = Vec::new();
            pc.drain(&mut u);
            ups.extend(u.into_iter().map(|u| (LINKS[k], u)));
        }
        self.updates(ups);
        x.cable_again = self.unnoticed();
        x.cable_free = !(self.flow.needs(Transport::Usb)
            || self.changes.busy() && self.changes.over_usb()
            || self.syncs.busy() && sync_usb);
        let free = !self.sync_pc().is_some_and(Pc::active);
        x.sync = self.syncs.turn(free);
        self.take_flow_lines();
        x.memory = self.tasks.wants_memory(guest);
        x.lines = core::mem::take(&mut self.lines);
        x
    }

    /// The engine of the link the phone synchronises over, once it was made.
    fn sync_pc(&self) -> Option<&Pc> {
        self.engines.pcs[index(self.syncs.link()?)].as_deref()
    }

    /// Whether a job looks for the phone on the USB cable in vain for [`NOTICES`], and each time it has for as long again.
    /// From the second time on the phone may be asking its person something first, which what looks for it says. A file that
    /// waits for the answers has its cable left in from then on: the phone notices it by itself once it has them.
    fn unnoticed(&mut self) -> bool {
        let looks = |pc: &Pc| pc.running().is_some() && pc.connected() != Some(true);
        if !self.engines.pcs[index(Transport::Usb)].as_deref().is_some_and(looks) {
            self.looks = None;
            return false;
        }
        let now = self.engines.now;
        let (since, before) = *self.looks.get_or_insert((now, false));
        if now.saturating_sub(since) < NOTICES || self.flow.waits_for_answers() {
            return false;
        }
        self.looks = Some((now, true));
        if before {
            self.flow.unnoticed();
            self.changes.unnoticed();
        }
        true
    }

    /// The jobs' updates to the log's lines and to the flow; what the phone sends by itself to the files it sent.
    fn updates(&mut self, ups: Vec<(Transport, Update)>) {
        for (t, u) in ups {
            let t = self.engines.link_of(t, &u);
            if let Update::Arrival(a) = u {
                self.arrival(t, a);
                continue;
            }
            if let Update::Headset(Air::Headset(h)) = u {
                self.heard(h);
            }
            self.note(t, &u);
            self.flow.update(t, &u);
            self.tasks.update(t, &u, self.engines.now);
            self.changes.update(t, &u);
            self.syncs.update(t, &u);
        }
    }

    /// A file the phone sends by itself, coming, here or broken off. The log has its length and not its name: a business
    /// card's is a person's.
    fn arrival(&mut self, t: Transport, a: Arrival) {
        let by = via(t);
        let said = match a {
            Arrival::Coming { name, done, total } => return self.received.coming(by, &name, done, total),
            Arrival::Arrived { name, bytes, .. } => {
                let n = bytes.len();
                self.received.arrived(by, &name, bytes);
                format!("a file from the phone: {n} bytes")
            }
            Arrival::Broken { why, .. } => {
                self.received.broken(by);
                format!("a file from the phone did not come whole: {why}")
            }
        };
        self.lines
            .push(format!("PC        step {} {}: {said}", self.steps, t.name()));
    }

    /// A job's step as the native session thread logs it (`PC        step N FBUS job #1: …`,
    /// `ngfxe_pc::virtual_pc::line`): its start, steps and failure, and a standalone job's end; and what the headset hears.
    fn note(&mut self, t: Transport, u: &Update) {
        let own_end = match u {
            Update::Finished { id, .. } => self
                .own
                .iter()
                .position(|o| *o == (t, *id))
                .map(|k| self.own.swap_remove(k))
                .is_some(),
            _ => false,
        };
        if own_end
            || matches!(
                u,
                Update::Started { .. }
                    | Update::Note { .. }
                    | Update::Headset(Air::Headset(_))
                    | Update::Finished { result: Err(_), .. }
            )
        {
            self.lines.push(ngfxe_pc::virtual_pc::line(self.steps, t, u));
        }
    }

    /// The flow's lines, each with the step (`INSTALL   step N …`, as the desktop logs them).
    fn take_flow_lines(&mut self) {
        let steps = self.steps;
        self.lines.extend(
            self.flow
                .take_lines()
                .into_iter()
                .map(|l| format!("INSTALL   step {steps} {l}")),
        );
    }

    /// The queue as the page shows it, when it or the links on in the phone changed since the last call.
    pub fn view_changed(&mut self) -> Option<ContentView> {
        let on = self.engines.on();
        let turned = on != self.told_on;
        self.told_on = on;
        (self.flow.take_changed() || turned).then(|| self.view())
    }

    /// The queue as it stands, and the links on in the phone.
    #[must_use]
    pub fn view(&self) -> ContentView {
        ContentView {
            on: self.engines.on(),
            ..self.flow.view()
        }
    }

    /// Whether an item waits or is being installed, or the phone has business with the PC: the PC wants its exchanges.
    #[must_use]
    pub fn busy(&self) -> bool {
        self.flow.busy()
            || self.tasks.busy()
            || self.changes.busy()
            || self.syncs.busy()
            || self
                .engines
                .pcs
                .iter()
                .flatten()
                .any(|pc| pc.active() || pc.has_output())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How the headset stands follows what is heard at it, and nothing heard brings back one that went.
    #[test]
    fn a_headset_stands_as_it_hears() {
        let mut m = PcModule::new(&PcIdent {
            links: [true; cable::LINKS],
            ..PcIdent::default()
        });
        m.headset(HeadsetCmd::Near { on: true });
        let _ = m.headset_changed();
        let mut stands = |h| {
            m.heard(h);
            m.headset_changed().map(|v| (v.near, v.connected, v.call))
        };
        assert_eq!(stands(Heard::Connected), Some((true, true, false)));
        assert_eq!(stands(Heard::Ring), None);
        assert_eq!(stands(Heard::Voice(true)), Some((true, true, true)));
        assert_eq!(stands(Heard::Gone), Some((true, false, false)));
        m.headset(HeadsetCmd::Near { on: false });
        let _ = m.headset_changed();
        m.heard(Heard::Connected);
        assert_eq!(m.headset_changed(), None);
    }
}
