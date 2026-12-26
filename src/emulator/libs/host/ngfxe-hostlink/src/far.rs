// SPDX-License-Identifier: MPL-2.0

//! A link's far end: a PC tool's endpoint and the PC's side, one at a time ([`Far`]). It is outside the feature
//! `virtual-pc`, so the web build has it. The PC's side ([`PcSide`]) is either the cable lent to the apps' PC module
//! ([`PcCable`]) or the virtual PC in process (`crate::virtual_pc::VirtualPc`).
//!
//! One at a time, as a cable has one far end. A connected tool keeps the cable, and the PC side's work waits with a
//! note until the tool leaves. While the PC side has the cable, the tool's endpoint is not polled: a tool that connects
//! meanwhile waits in the listen queue (a WebSocket's server holds its news) until the PC side is done. A far end whose
//! PC side never had the cable shows only the tool's endpoint, in its lines and its report.
//!
//! The lent cable has no clock: the PC module runs on the guest time the glue hands it. A link the session was not
//! opened with is opened for it ([`Links::cable_attach`], [`Command::OpenLink`], logged).

use core::time::Duration;
use std::collections::VecDeque;

use ngfxe_emu_proto::api::Command;
use ngfxe_emu_proto::common::LinkId;

use crate::endpoint::{Counts, Endpoint, Polled};
use crate::link::HostLink;
use crate::links::{Links, SliceAsk, SlicePlan};
use crate::state::LinkState;

/// What the PC's side calls itself, as a tool's client is named by its address.
pub const NAME: &str = "virtual PC";

/// The PC's side of a far end.
pub trait PcSide: Endpoint {
    /// Whether it has work: it wants the cable.
    fn busy(&self) -> bool;
    /// Whether nothing is under way though it has the cable or wants it: it is there for the phone, as a PC with
    /// Bluetooth is.
    fn idle(&self) -> bool {
        false
    }
    /// A note on its work that waits for the cable while a tool has it.
    fn note_waiting(&mut self, text: &str);
    /// Its link's name (`FBUS`, `IrDA`).
    fn link_name(&self) -> &'static str;
}

/// Who has the cable.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
enum Holder {
    Nobody,
    Tool,
    Pc,
}

/// A link's far end: a tool's endpoint `E` and the PC's side `P`, one at a time.
#[derive(Debug)]
pub struct Far<E: Endpoint, P: PcSide> {
    tool: Option<E>,
    pc: P,
    holder: Holder,
    /// The last note sent about work waiting for the tool to leave.
    said: Option<String>,
    /// The tool's endpoint was taken away with a tool connected, and no check or poll has reported it yet.
    cut: bool,
}

impl<E: Endpoint, P: PcSide> Far<E, P> {
    /// The far end of a link: `tool` (the session listens for a PC tool there) and the PC's side `pc`.
    #[must_use]
    pub fn with(tool: Option<E>, pc: P) -> Far<E, P> {
        Far {
            tool,
            pc,
            holder: Holder::Nobody,
            said: None,
            cut: false,
        }
    }

    /// Puts `tool` in place of the tool's endpoint (`None`: no tool may connect any more). A tool that was connected is
    /// gone; the PC's side keeps its cable.
    pub fn set_tool(&mut self, tool: Option<E>) {
        if self.holder == Holder::Tool {
            self.holder = Holder::Nobody;
            self.cut = true;
        }
        self.tool = tool;
    }

    /// The tool's endpoint, if the session listens for one.
    #[must_use]
    pub const fn tool(&self) -> Option<&E> {
        self.tool.as_ref()
    }

    /// The tool's endpoint, to change (a test's scripted tool).
    pub const fn tool_mut(&mut self) -> Option<&mut E> {
        self.tool.as_mut()
    }

    /// The PC's side.
    #[must_use]
    pub const fn pc(&self) -> &P {
        &self.pc
    }

    /// The PC's side, to give it work.
    pub const fn pc_mut(&mut self) -> &mut P {
        &mut self.pc
    }

    /// Whether the PC's side has the cable.
    #[must_use]
    pub fn pc_holds(&self) -> bool {
        self.holder == Holder::Pc
    }

    /// The PC's side takes the free cable. With a tool's endpoint beside it, a note says that a tool connecting now
    /// waits.
    fn take_for_pc(&mut self, ev: &mut Polled) {
        if let Some(t) = &self.tool {
            let words = format!(
                "the virtual PC takes the {} cable: a PC tool connecting to {} waits until its jobs are done",
                self.pc.link_name(),
                t.addr()
            );
            self.pc.note_waiting(&words);
        }
        let p = self.pc.poll();
        if p.new {
            self.holder = Holder::Pc;
            self.said = None;
            ev.new = true;
        }
    }
}

impl<E: Endpoint, P: PcSide> Endpoint for Far<E, P> {
    fn poll(&mut self) -> Polled {
        let mut ev = Polled {
            gone: core::mem::take(&mut self.cut),
            new: false,
        };
        match self.holder {
            Holder::Tool => {
                let Some(t) = self.tool.as_mut() else {
                    self.holder = Holder::Nobody;
                    return ev;
                };
                if self.pc.busy() {
                    // the PC's side waits: the tool's client leaving frees the cable, and no other is taken
                    if t.check() {
                        self.holder = Holder::Nobody;
                        ev.gone = true;
                    } else {
                        let words = format!(
                            "waiting: a PC tool ({}) has the {} cable; the job starts when the tool disconnects",
                            t.peer(),
                            self.pc.link_name()
                        );
                        if self.said.as_deref() != Some(words.as_str()) {
                            self.pc.note_waiting(&words);
                            self.said = Some(words);
                        }
                    }
                } else {
                    let p = t.poll();
                    ev.gone |= p.gone;
                    if p.gone && !p.new {
                        self.holder = Holder::Nobody;
                    }
                    ev.new |= p.new;
                }
            }
            Holder::Pc => {
                let p = self.pc.poll();
                if p.gone {
                    self.holder = Holder::Nobody;
                    ev.gone = true;
                }
            }
            Holder::Nobody => {}
        }
        if self.holder == Holder::Nobody {
            if self.pc.busy() {
                self.take_for_pc(&mut ev);
            } else if let Some(t) = self.tool.as_mut() {
                let p = t.poll();
                ev.gone |= p.gone; // a client a read or a write dropped, reported now
                if p.new {
                    self.holder = Holder::Tool;
                    ev.new = true;
                }
            }
        }
        ev
    }

    fn check(&mut self) -> bool {
        if core::mem::take(&mut self.cut) {
            return true;
        }
        match (self.holder, self.tool.as_mut()) {
            (Holder::Tool, Some(t)) => {
                let gone = t.check();
                if gone {
                    self.holder = Holder::Nobody;
                }
                gone
            }
            (Holder::Nobody, Some(t)) => t.check(),
            _ => false,
        }
    }

    fn connected(&self) -> bool {
        self.holder != Holder::Nobody
    }

    fn read(&mut self, buf: &mut [u8]) -> usize {
        match (self.holder, self.tool.as_mut()) {
            (Holder::Pc, _) => self.pc.read(buf),
            // a tool's bytes, and those a tool sent before it closed (they were on the wire first)
            (_, Some(t)) => t.read(buf),
            (_, None) => 0,
        }
    }

    fn write(&mut self, bytes: &[u8]) -> usize {
        match (self.holder, self.tool.as_mut()) {
            (Holder::Pc, _) => self.pc.write(bytes),
            (_, Some(t)) => t.write(bytes),
            (_, None) => self.pc.write(bytes), // not connected: dropped and counted there
        }
    }

    fn addr(&self) -> &str {
        self.tool.as_ref().map_or(NAME, Endpoint::addr)
    }

    fn peer(&self) -> &str {
        match (self.holder, self.tool.as_ref()) {
            (Holder::Pc, _) => self.pc.peer(),
            (Holder::Tool, Some(t)) => t.peer(),
            _ => "",
        }
    }

    fn counts(&self) -> Counts {
        let a = self.tool.as_ref().map(Endpoint::counts).unwrap_or_default();
        let b = self.pc.counts();
        Counts {
            bytes_in: a.bytes_in + b.bytes_in,
            bytes_out: a.bytes_out + b.bytes_out,
            dropped: a.dropped + b.dropped,
            clients: a.clients + b.clients,
            refused: a.refused + b.refused,
            not_tools: a.not_tools + b.not_tools,
            stalled: a.stalled + b.stalled,
        }
    }

    fn lost(&self) -> bool {
        self.tool.as_ref().is_some_and(Endpoint::lost)
    }

    /// The PC's side first (a tool connecting now waits), then the tool's endpoint. A link opened for the PC alone has
    /// no tool's endpoint: off, as far as a person's PC tools go.
    fn state(&self, since: Counts) -> LinkState {
        match (&self.tool, self.holder) {
            (None, _) => LinkState::Off,
            (Some(t), Holder::Pc) if !t.lost() => LinkState::PcUsing,
            (Some(t), _) => t.state(since),
        }
    }

    fn tick(&mut self, guest: Duration) {
        self.pc.tick(guest);
        if let Some(t) = self.tool.as_mut() {
            t.tick(guest);
        }
    }

    fn paced(&self) -> bool {
        match (self.holder, self.tool.as_ref()) {
            (Holder::Tool, Some(t)) => t.paced(),
            _ => false,
        }
    }

    fn replug(&mut self) {
        self.pc.replug();
        if let Some(t) = self.tool.as_mut() {
            t.replug();
        }
    }

    /// The tool's endpoint by its own name (`tcp ADDR`), plus the virtual PC once it has connected, so a run that
    /// installed nothing reports its links as the tool's endpoint alone does.
    fn describe(&self) -> String {
        match &self.tool {
            Some(t) if self.pc.counts().clients > 0 => format!("{} and the virtual PC", t.describe()),
            Some(t) => t.describe(),
            None => self.pc.describe(),
        }
    }
}

impl<E: Endpoint, P: PcSide> Links<Far<E, P>> {
    /// Whether the PC's side has work on any link.
    #[must_use]
    pub fn pc_busy(&self) -> bool {
        LinkId::ALL
            .into_iter()
            .filter_map(|id| self.link_ref(id))
            .map(|l| l.endpoint().pc())
            .any(|pc| pc.busy() && !pc.idle())
    }

    /// Whether a port is open for a tool on any link.
    fn open_to_tools(&self) -> bool {
        LinkId::ALL
            .into_iter()
            .filter_map(|id| self.link_ref(id))
            .any(|l| l.endpoint().tool().is_some())
    }

    /// The next slice, for every frontend: a link pump's while a tool is connected (at full speed too) or ngfxe's own PC
    /// has work or a cable; an unpaced frontend's while a port is open. Without a tool the next one may follow at once.
    #[must_use]
    pub fn plan(&self, ask: SliceAsk) -> SlicePlan {
        let tool = self.pacing();
        SlicePlan {
            pump: tool || ask.pc_work || self.pc_busy() || self.pc_active() || (ask.unpaced && self.open_to_tools()),
            run_on: !tool,
        }
    }

    /// Whether the PC's side has a cable, and something is under way on it: the slices are then a link pump's (1 ms), unpaced.
    #[must_use]
    pub fn pc_active(&self) -> bool {
        LinkId::ALL
            .into_iter()
            .filter_map(|id| self.link_ref(id))
            .any(|l| l.endpoint().pc_holds() && !l.endpoint().pc().idle())
    }

    /// The tool's endpoint of `link` from now on: `tool`, or none. When the session has no such link yet its far end is
    /// made here, its PC's side by `pc`, and the command that opens it is returned for the frontend to give at once.
    pub fn set_tool(&mut self, link: LinkId, tool: Option<E>, pc: impl FnOnce() -> P) -> Option<Command> {
        if let Some(l) = self.link(link) {
            l.endpoint_mut().set_tool(tool);
            return None;
        }
        tool.as_ref()?;
        let open = self.open_for_pc(link, pc);
        if let Some(l) = self.link(link) {
            l.endpoint_mut().set_tool(tool);
        }
        open
    }

    /// Makes the far end of `link` with `pc` when the session was not opened with the link. Returns the command that
    /// opens it, for the frontend to give the session at once; `None` when the link is open already or does not exist.
    pub fn open_for_pc(&mut self, link: LinkId, pc: impl FnOnce() -> P) -> Option<Command> {
        let (name, kind) = crate::links::KINDS[link.index()?];
        if self.link(link).is_some() {
            return None;
        }
        let (log, quiet, hz) = self.settings();
        self.install(
            link,
            HostLink::new(name, Far::with(None, pc()), kind.filter(|_| log), quiet, hz),
        );
        Some(Command::OpenLink { link })
    }
}

/// How many polls the slices stay short after the phone's last bytes, though the PC is only there: 100 ms at a link
/// pump's, longer than a slot of a phone's search over infrared (77 ms \[C:run\]). So the PC hears a search as it is
/// sent, and its answer is over before the next slot.
const HEARD: u8 = 100;

/// The end of a cable lent to the apps' PC module (in the browser and natively). Its engine's output waits here for
/// the phone, and the phone's bytes wait for its input; the glue moves both once a slice, and only while
/// [`Far::pc_holds`], as the native virtual PC's engine runs only while it has the cable. It wants the cable while the
/// PC module has work.
#[derive(Debug, Default)]
pub struct PcCable {
    name: &'static str,
    wanted: bool,
    /// The PC module has the cable to be there for the phone, with no work on it.
    there: bool,
    connected: bool,
    /// The polls left of [`HEARD`].
    heard: u8,
    to_phone: VecDeque<u8>,
    from_phone: Vec<u8>,
    notes: Vec<String>,
    replugged: bool,
    n: Counts,
}

impl PcCable {
    /// The cable of the link named `name` (`FBUS`, `IrDA`), wanted by nobody yet.
    #[must_use]
    pub fn new(name: &'static str) -> PcCable {
        PcCable {
            name,
            ..PcCable::default()
        }
    }

    /// The PC module has work on the link (`true`), or none left (`false`: the cable is let go once its last bytes
    /// are out).
    pub fn want(&mut self, on: bool) {
        self.wanted = on;
        self.there = false;
    }

    /// The PC module wants the cable to be there for the phone, with no work on it: nothing is under way until the phone
    /// sends something.
    pub fn be_there(&mut self) {
        self.wanted = true;
        self.there = true;
    }

    /// Bytes the PC module wrote, for the phone.
    pub fn give(&mut self, bytes: &[u8]) {
        self.to_phone.extend(bytes);
    }

    /// The phone's bytes since the last call.
    pub fn take(&mut self) -> Vec<u8> {
        core::mem::take(&mut self.from_phone)
    }

    /// The notes on its waiting work since the last call (a tool has the cable).
    pub fn take_notes(&mut self) -> Vec<String> {
        core::mem::take(&mut self.notes)
    }

    /// Whether the phone went back to a snapshot since the last call (what the PC module was doing is over).
    pub fn take_replugged(&mut self) -> bool {
        core::mem::take(&mut self.replugged)
    }
}

impl Endpoint for PcCable {
    fn poll(&mut self) -> Polled {
        let mut ev = Polled::default();
        self.heard = self.heard.saturating_sub(1);
        if self.connected && !self.wanted && self.to_phone.is_empty() {
            self.connected = false;
            ev.gone = true;
        }
        if !self.connected && self.wanted {
            self.connected = true;
            self.n.clients += 1;
            ev.new = true;
        }
        ev
    }

    fn check(&mut self) -> bool {
        false
    }

    fn connected(&self) -> bool {
        self.connected
    }

    fn read(&mut self, buf: &mut [u8]) -> usize {
        if !self.connected {
            return 0;
        }
        let k = self.to_phone.len().min(buf.len());
        for (d, s) in buf.iter_mut().zip(self.to_phone.drain(..k)) {
            *d = s;
        }
        self.n.bytes_in += k as u64;
        k
    }

    fn write(&mut self, bytes: &[u8]) -> usize {
        if bytes.is_empty() {
            return 0;
        }
        if !self.connected {
            self.n.dropped += bytes.len() as u64;
            return 0;
        }
        self.from_phone.extend_from_slice(bytes);
        self.heard = HEARD;
        self.n.bytes_out += bytes.len() as u64;
        bytes.len()
    }

    fn addr(&self) -> &str {
        NAME
    }

    fn peer(&self) -> &str {
        if self.connected { NAME } else { "" }
    }

    fn counts(&self) -> Counts {
        self.n
    }

    fn paced(&self) -> bool {
        false
    }

    fn replug(&mut self) {
        self.to_phone.clear();
        self.from_phone.clear();
        self.heard = 0;
        self.replugged = true;
    }

    fn describe(&self) -> String {
        String::from("the virtual PC")
    }
}

impl PcSide for PcCable {
    fn busy(&self) -> bool {
        self.wanted || !self.to_phone.is_empty()
    }

    /// The cable has no news for the PC module that is only there, and had none of late (`HEARD`).
    fn idle(&self) -> bool {
        let news = self.replugged || !self.to_phone.is_empty() || !self.from_phone.is_empty();
        self.there && self.connected && !news && self.heard == 0
    }

    fn note_waiting(&mut self, text: &str) {
        self.notes.push(String::from(text));
    }

    fn link_name(&self) -> &'static str {
        self.name
    }
}

impl<E: Endpoint> Links<Far<E, PcCable>> {
    /// The cable of `link`, when the link is open.
    fn cable(&mut self, link: LinkId) -> Option<&mut PcCable> {
        Some(self.link(link)?.endpoint_mut().pc_mut())
    }

    /// The PC module has work on `link` (`pc_attach`): the cable is wanted. When the session was not opened with the
    /// link, its far end is made here and the command that opens it is returned.
    pub fn cable_attach(&mut self, link: LinkId) -> Option<Command> {
        let name = match link {
            LinkId::FBUS => "FBUS",
            LinkId::IR => "IrDA",
            LinkId::BT => "Bluetooth",
            _ => "USB",
        };
        let open = self.open_for_pc(link, || PcCable::new(name));
        if let Some(c) = self.cable(link) {
            c.want(true);
        }
        open
    }

    /// The PC module is there for the phone on `link`, with no work there: it has the cable while no tool may use it
    /// ([`Far::tool`]), and the slices stay as long as they are until the phone sends something. Returns the command that
    /// opens the link, as [`Links::cable_attach`] does.
    pub fn cable_there(&mut self, link: LinkId) -> Option<Command> {
        if self.link_ref(link).is_some_and(|l| l.endpoint().tool().is_some()) {
            self.cable_detach(link);
            return None;
        }
        let open = self.cable_attach(link);
        if let Some(c) = self.cable(link) {
            c.be_there();
        }
        open
    }

    /// The PC module has no work left on `link` (`pc_detach`): the cable is let go once its last bytes are out.
    pub fn cable_detach(&mut self, link: LinkId) {
        if let Some(c) = self.cable(link) {
            c.want(false);
        }
    }

    /// The phone's bytes on `link` since the last call (`pc_take`), the notes on the PC module's waiting work, and
    /// whether the phone went back to a snapshot.
    pub fn cable_take(&mut self, link: LinkId) -> (Vec<u8>, Vec<String>, bool) {
        match self.cable(link) {
            Some(c) => (c.take(), c.take_notes(), c.take_replugged()),
            None => (Vec::new(), Vec::new(), false),
        }
    }

    /// Bytes the PC module wrote for the phone on `link` (`pc_give`): its client's bytes at the next pump.
    pub fn cable_give(&mut self, link: LinkId, bytes: &[u8]) {
        if let Some(c) = self.cable(link) {
            c.give(bytes);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tool's endpoint scripted by the test.
    #[derive(Debug, Default)]
    struct Tool {
        waiting: bool,
        connected: bool,
        closing: bool,
        n: Counts,
    }

    impl Endpoint for Tool {
        fn poll(&mut self) -> Polled {
            let mut p = Polled {
                gone: self.check(),
                new: false,
            };
            if !self.connected && self.waiting {
                self.waiting = false;
                self.connected = true;
                self.n.clients += 1;
                p.new = true;
            }
            p
        }
        fn check(&mut self) -> bool {
            if self.connected && self.closing {
                self.connected = false;
                self.closing = false;
                return true;
            }
            false
        }
        fn connected(&self) -> bool {
            self.connected
        }
        fn read(&mut self, _: &mut [u8]) -> usize {
            0
        }
        fn write(&mut self, b: &[u8]) -> usize {
            b.len()
        }
        fn addr(&self) -> &str {
            "ws page"
        }
        fn peer(&self) -> &str {
            if self.connected { "a tool" } else { "" }
        }
        fn counts(&self) -> Counts {
            self.n
        }
    }

    /// The lent cable on a link the session was opened with and on one opened for it, bytes both ways.
    #[test]
    fn a_lent_cable_on_an_open_link_and_on_one_opened_for_it() {
        let end = PcCable::new("IrDA");
        assert_eq!((end.link_name(), end.describe().as_str()), ("IrDA", "the virtual PC"));
        let mut links: Links<Far<Tool, PcCable>> = Links::with(
            [Some(Far::with(None, PcCable::new("FBUS"))), None],
            false,
            true,
            26_000_000,
        );
        assert_eq!(links.cable_attach(LinkId::FBUS), None, "the session was opened with it");
        assert_eq!(
            links.cable_attach(LinkId::IR),
            Some(Command::OpenLink { link: LinkId::IR }),
            "a link the session was not opened with: opened, with a lent cable"
        );
        assert!(links.pc_busy() && !links.pc_active());
        links.cable_give(LinkId::FBUS, &[1, 2, 3]);
        let mut out = Vec::new();
        let cmds = links.after_slice(26_000, 26_000, 0, &mut out);
        assert!(links.pc_active() && !links.pacing());
        assert!(
            matches!(cmds.as_slice(), [Command::LinkBytes { link: LinkId::FBUS, bytes }] if bytes == &[1, 2, 3]),
            "{cmds:?}"
        );
        if let Some(l) = links.link(LinkId::FBUS) {
            l.from_phone(&[9, 8], 26_100, 26_100, &mut out);
        }
        assert_eq!(links.cable_take(LinkId::FBUS), (vec![9, 8], vec![], false));
        links.cable_detach(LinkId::FBUS);
        links.cable_detach(LinkId::IR);
        let _ = links.after_slice(52_000, 52_000, 0, &mut out);
        assert!(!links.pc_active() && !links.pc_busy());
    }

    #[test]
    fn the_browsers_cable_carries_both_ways_while_it_is_wanted() {
        let mut links: Links<Far<Tool, PcCable>> = Links::with([None, None], false, true, 26_000_000);
        assert_eq!(
            links.cable_attach(LinkId::FBUS),
            Some(Command::OpenLink { link: LinkId::FBUS }),
            "a link the session was not opened with: opened"
        );
        assert_eq!(links.cable_attach(LinkId::FBUS), None, "open already");
        assert!(links.pc_busy() && !links.pc_active());
        links.cable_give(LinkId::FBUS, &[1, 2, 3]);
        let mut out = Vec::new();
        let cmds = links.after_slice(26_000, 26_000, 0, &mut out);
        assert!(
            links.pc_active() && !links.pacing(),
            "the PC module's cable is never paced"
        );
        assert!(
            matches!(cmds.as_slice(), [Command::LinkBytes { link: LinkId::FBUS, bytes }] if bytes == &[1, 2, 3]),
            "{cmds:?}"
        );
        // the phone's bytes reach the PC module's side
        let from = ngfxe_emu_proto::api::Event::LinkBytes {
            link: LinkId::FBUS,
            to_phone: false,
            step: 27_000,
            tick: 27_000,
            bytes: vec![9, 8],
        };
        assert!(links.event(&from, &mut out));
        assert_eq!(links.cable_take(LinkId::FBUS), (vec![9, 8], vec![], false));
        // no work left: the cable is let go
        links.cable_detach(LinkId::FBUS);
        let _ = links.after_slice(28_000, 28_000, 0, &mut out);
        assert!(!links.pc_active() && !links.pc_busy());
        let r = links.reports();
        assert!(r[0].contains("the virtual PC: 1 client(s)"), "{r:?}");
    }

    /// The PC module only there for the phone: it has the cable, and the slices are as long as with nobody on it until
    /// the phone sends something, or goes back to a snapshot; a port open for tools is the tools'.
    #[test]
    fn a_pc_that_is_only_there_costs_no_short_slices() {
        let mut links: Links<Far<Tool, PcCable>> = Links::with([None, None], false, true, 26_000_000);
        let pump = |l: &Links<Far<Tool, PcCable>>| l.plan(SliceAsk::default()).pump;
        let mut out = Vec::new();
        assert_eq!(
            links.cable_there(LinkId::IR),
            Some(Command::OpenLink { link: LinkId::IR })
        );
        let _ = links.after_slice(1, 1, 0, &mut out);
        let holds = |l: &Links<Far<Tool, PcCable>>| l.link_ref(LinkId::IR).is_some_and(|l| l.endpoint().pc_holds());
        assert!(holds(&links) && !links.pc_busy() && !links.pc_active() && !pump(&links));
        // the phone looks for a PC
        if let Some(l) = links.link(LinkId::IR) {
            l.from_phone(&[0xC0, 0xFF], 2, 2, &mut out);
        }
        assert!(links.pc_busy() && pump(&links), "the PC module is asked");
        assert_eq!(links.cable_take(LinkId::IR).0, [0xC0, 0xFF]);
        assert!(
            links.pc_busy() && pump(&links),
            "the rest of its search is heard as it is sent"
        );
        for step in 3..3 + u64::from(HEARD) {
            let _ = links.after_slice(step, step, 0, &mut out);
        }
        assert!(!links.pc_busy() && !pump(&links), "it says no more");
        // work under way, and over
        assert_eq!(links.cable_attach(LinkId::IR), None);
        assert!(links.pc_active() && pump(&links));
        assert_eq!(links.cable_there(LinkId::IR), None);
        assert!(!links.pc_active() && !pump(&links));
        let restored = ngfxe_emu_proto::api::Event::Restored { epoch: 1 };
        let _ = links.event(&restored, &mut out);
        assert!(links.pc_busy(), "the PC module hears of the snapshot");
        assert!(links.cable_take(LinkId::IR).2);
        // a tool may use the link from now on: it is the tool's
        let tool = Tool {
            waiting: true,
            ..Tool::default()
        };
        let _ = links.set_tool(LinkId::IR, Some(tool), || PcCable::new("IrDA"));
        assert_eq!(links.cable_there(LinkId::IR), None);
        let _ = links.after_slice(203, 203, 0, &mut out);
        let _ = links.after_slice(204, 204, 0, &mut out);
        assert!(!holds(&links) && links.pacing(), "{out:?}");
        // and the PC's again once none may
        let _ = links.set_tool(LinkId::IR, None, || PcCable::new("IrDA"));
        assert_eq!(links.cable_there(LinkId::IR), None);
        let _ = links.after_slice(205, 205, 0, &mut out);
        let _ = links.after_slice(206, 206, 0, &mut out);
        assert!(holds(&links) && !pump(&links));
    }

    /// A link turned on and off while the phone runs: the first time it opens the session's, a tool on it is cut off
    /// when it is turned off, and the PC's side is not.
    #[test]
    fn a_tools_endpoint_comes_and_goes_on_a_running_phone() {
        let mut links: Links<Far<Tool, PcCable>> = Links::with([None, None], false, false, 26_000_000);
        let tool = || Tool {
            waiting: true,
            ..Tool::default()
        };
        assert_eq!(links.set_tool(LinkId::FBUS, None, || PcCable::new("FBUS")), None);
        assert!(!links.any(), "nothing to turn off, nothing opened");
        assert_eq!(
            links.set_tool(LinkId::FBUS, Some(tool()), || PcCable::new("FBUS")),
            Some(Command::OpenLink { link: LinkId::FBUS })
        );
        let mut out = Vec::new();
        let _ = links.after_slice(1, 1, 0, &mut out);
        assert!(links.pacing(), "{out:?}");
        out.clear();
        assert_eq!(links.set_tool(LinkId::FBUS, None, || PcCable::new("FBUS")), None);
        links.check(2, &mut out);
        assert_eq!(out, ["FBUS client gone at step 2"]);
        assert!(!links.pacing() && !links.active());
        assert_eq!(links.link_ref(LinkId::FBUS).map(HostLink::state), Some(LinkState::Off));
        // the PC still has its cable, and a tool's endpoint put back does not take it
        let _ = links.cable_attach(LinkId::FBUS);
        let _ = links.after_slice(3, 3, 0, &mut out);
        assert_eq!(
            links.set_tool(LinkId::FBUS, Some(tool()), || PcCable::new("FBUS")),
            None
        );
        assert!(links.pc_active());
        assert_eq!(
            links.link_ref(LinkId::FBUS).map(HostLink::state),
            Some(LinkState::PcUsing)
        );
    }

    /// One rule for every frontend: who is on the cable decides the slice, never the speed the person chose.
    #[test]
    fn the_next_slice_follows_who_is_on_the_cable() {
        let app = SliceAsk::default();
        let cli = SliceAsk {
            unpaced: true,
            ..SliceAsk::default()
        };
        let mut links: Links<Far<Tool, PcCable>> = Links::with([None, None], false, true, 26_000_000);
        for ask in [app, cli] {
            let want = SlicePlan {
                pump: false,
                run_on: true,
            };
            assert_eq!(links.plan(ask), want, "no link");
        }
        let _ = links.set_tool(LinkId::FBUS, Some(Tool::default()), || PcCable::new("FBUS"));
        assert!(
            !links.plan(app).pump && links.plan(cli).pump,
            "an open port, nobody on it"
        );
        // ngfxe's own PC: a pump's slices, one after another
        let _ = links.cable_attach(LinkId::FBUS);
        let _ = links.after_slice(1, 1, 0, &mut Vec::new());
        let want = SlicePlan {
            pump: true,
            run_on: true,
        };
        assert_eq!(links.plan(app), want);
        links.cable_detach(LinkId::FBUS);
        if let Some(t) = links.link(LinkId::FBUS).and_then(|l| l.endpoint_mut().tool_mut()) {
            t.waiting = true;
        }
        // a tool: a pump's slices, each after a turn of the loop its bytes come through
        for k in 2..4 {
            let _ = links.after_slice(k, k, 0, &mut Vec::new());
        }
        let want = SlicePlan {
            pump: true,
            run_on: false,
        };
        assert_eq!(links.plan(app), want);
        assert_eq!(links.plan(cli), want);
    }

    #[test]
    fn a_tool_keeps_the_cable_and_the_pc_module_waits_said_in_words() {
        let mut links: Links<Far<Tool, PcCable>> = Links::with(
            [
                Some(Far::with(
                    Some(Tool {
                        waiting: true,
                        ..Tool::default()
                    }),
                    PcCable::new("FBUS"),
                )),
                None,
            ],
            false,
            true,
            26_000_000,
        );
        let mut out = Vec::new();
        let _ = links.after_slice(1, 1, 0, &mut out);
        assert_eq!(links.cable_attach(LinkId::FBUS), None, "the session was opened with it");
        let _ = links.after_slice(2, 2, 0, &mut out);
        let (_, notes, _) = links.cable_take(LinkId::FBUS);
        assert_eq!(
            notes,
            ["waiting: a PC tool (a tool) has the FBUS cable; the job starts when the tool disconnects"]
        );
        assert!(!links.pc_active());
        // a restore: the PC module hears of it
        let restored = ngfxe_emu_proto::api::Event::Restored { epoch: 1 };
        let _ = links.event(&restored, &mut out);
        assert!(links.cable_take(LinkId::FBUS).2);
    }
}
