// SPDX-License-Identifier: MPL-2.0

//! The virtual PC (`docs/architecture/apps.md#content-install`): a far end of a host link in process, `ngfxe-pc`'s
//! engines (sans-IO) on the session's guest time, beside the TCP and WebSocket far ends a PC tool connects to.
//!
//! - [`VirtualPc`] is an [`Endpoint`]: a queue of `ngfxe-pc` [`Job`]s on one link. It connects when it has work and
//!   leaves when its queue is empty and its last bytes are out, as a tool's client comes and goes. The phone's bytes
//!   are its input; what the running job writes is its client's bytes. The frontend ticks it with the session's guest
//!   time before each poll ([`crate::Links::tick`]), so its timeouts and retries mean the same at 1× and at full
//!   speed. It is never paced to the wall.
//! - [`FarEnd`] is a link's far end: a tool's endpoint and the virtual PC, one at a time ([`crate::far`]).
//! - [`Links::job`] queues a job on its link. When the session was not opened with that link, it makes the far end and
//!   returns the command that opens the link ([`Command::OpenLink`], logged, so a replay opens it at the same step) for
//!   the frontend to give.
//!
//! A restore re-plugs the cables ([`Endpoint::replug`]): a job that was talking to the phone before the restore is
//! stopped with the reason; the jobs queued behind it run on the restored phone.
//!
//! [`queue`] is how a frontend gives a job. The apps never host the virtual PC: they lend the cable to their PC module
//! ([`crate::far::PcCable`]).

use std::collections::VecDeque;
use std::time::Duration;

use ngfxe_emu_proto::api::Command;
use ngfxe_emu_proto::common::LinkId;
use ngfxe_emu_session::Session;
use ngfxe_pc::Pc;
pub use ngfxe_pc::job::JobError;
pub use ngfxe_pc::virtual_pc::line;
use ngfxe_pc::virtual_pc::{RESTORED, SEED};
/// What the virtual PC's jobs are made of and what they bring, for the frontends.
pub use ngfxe_pc::{Arrival, Job, JobId, Outcome, Transport, Update, bluetooth, files};

use crate::endpoint::{Counts, Endpoint, Polled};
/// What the virtual PC calls itself, as a tool's client is named by its address.
pub use crate::far::NAME;
use crate::far::{Far, PcSide};
use crate::links::Links;

/// The link a transport is.
#[must_use]
pub const fn link_of(t: Transport) -> LinkId {
    match t {
        Transport::Fbus => LinkId::FBUS,
        Transport::Irda => LinkId::IR,
        Transport::Bluetooth => LinkId::BT,
        Transport::Usb => LinkId::USB,
    }
}

/// The virtual PC on one link.
#[derive(Debug)]
pub struct VirtualPc {
    pc: Pc,
    now: Duration,
    connected: bool,
    to_phone: VecDeque<u8>,
    n: Counts,
}

impl VirtualPc {
    /// The virtual PC on `transport`'s link, its clock at `now`.
    #[must_use]
    pub fn new(transport: Transport, now: Duration) -> VirtualPc {
        VirtualPc {
            pc: Pc::new(transport, now, SEED),
            now,
            connected: false,
            to_phone: VecDeque::new(),
            n: Counts::default(),
        }
    }

    /// Its link.
    #[must_use]
    pub const fn transport(&self) -> Transport {
        self.pc.transport()
    }

    /// Queues `job`.
    ///
    /// # Errors
    ///
    /// The job back when it needs the other link.
    pub fn push(&mut self, job: Job) -> Result<JobId, Job> {
        self.pc.push(job)
    }

    /// Whether it has work: a job running or waiting.
    #[must_use]
    pub fn busy(&self) -> bool {
        self.pc.busy()
    }

    /// Everything its jobs did since the last call, in order.
    pub fn drain(&mut self, out: &mut Vec<Update>) {
        self.pc.drain(out);
    }

    /// Stops the job `id`, running or queued, with `why`; one that ended stays as it ended.
    pub fn stop(&mut self, id: JobId, why: &str) {
        self.pc.stop(id, why);
    }

    /// Stops every job, running and queued, with `why`.
    pub fn stop_all(&mut self, why: &str) {
        self.pc.stop_all(why);
        self.to_phone.clear();
    }

    /// A headset beside the PC, or none ([`Pc::set_headset`]).
    pub fn set_headset(&mut self, there: bool) -> bool {
        self.pc.set_headset(there, self.now)
    }

    /// The headset, when it is there.
    pub const fn headset(&mut self) -> Option<&mut bluetooth::Station> {
        self.pc.headset()
    }

    /// Done with the cable: nothing to run, nothing left to send.
    fn done(&self) -> bool {
        !PcSide::busy(self) && !self.pc.has_output() && self.to_phone.is_empty()
    }
}

impl Endpoint for VirtualPc {
    fn poll(&mut self) -> Polled {
        let mut ev = Polled::default();
        if self.connected && self.done() {
            self.connected = false;
            ev.gone = true;
        }
        if !self.connected && PcSide::busy(self) {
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
        let out = self.pc.output(self.now);
        self.to_phone.extend(out);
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
        self.pc.input(self.now, bytes);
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

    fn tick(&mut self, guest: Duration) {
        if guest < self.now {
            // the session went back (a snapshot loaded): the running job's exchange with the phone is lost
            self.pc.restored(RESTORED);
            self.to_phone.clear();
        }
        self.now = guest;
        if self.connected {
            self.pc.tick(guest);
        }
    }

    fn paced(&self) -> bool {
        false
    }

    fn replug(&mut self) {
        self.pc.restored(RESTORED);
        self.to_phone.clear();
    }

    fn describe(&self) -> String {
        String::from("the virtual PC")
    }
}

impl PcSide for VirtualPc {
    /// Over Bluetooth it is there for the phone though it has no job.
    fn busy(&self) -> bool {
        self.pc.busy() || self.pc.present()
    }

    fn idle(&self) -> bool {
        !self.pc.active() && !self.pc.has_output() && self.to_phone.is_empty()
    }

    fn note_waiting(&mut self, text: &str) {
        self.pc.note_waiting(text);
    }

    fn link_name(&self) -> &'static str {
        self.pc.transport().name()
    }
}

/// A link's far end: a tool's endpoint and the virtual PC, one at a time ([`crate::far`]).
pub type FarEnd<E> = Far<E, VirtualPc>;

impl<E: Endpoint> Far<E, VirtualPc> {
    /// The far end of `transport`'s link: `tool` (the session listens for a PC tool there) and the virtual PC, its
    /// clock at `now`.
    #[must_use]
    pub fn new(tool: Option<E>, transport: Transport, now: Duration) -> FarEnd<E> {
        Far::with(tool, VirtualPc::new(transport, now))
    }
}

impl<E: Endpoint> Links<FarEnd<E>> {
    /// Queues `job` for the virtual PC on its link. Returns its number and, when the link was not open, the command
    /// that opens it, for the frontend to give the session at once. The far end is made here with its clock at `now`,
    /// the session's guest time ([`crate::frontend::guest_of`]).
    ///
    /// # Errors
    ///
    /// The job back when the board has no such link.
    pub fn job(&mut self, job: Job, now: Duration) -> Result<(JobId, Option<Command>), Job> {
        let t = job.transport();
        let link = link_of(t);
        let open = self.open_for_pc(link, || VirtualPc::new(t, now));
        let Some(l) = self.link(link) else {
            return Err(job);
        };
        let pc = l.endpoint_mut().pc_mut();
        let id = pc.push(job)?;
        Ok((id, open))
    }

    /// The virtual PC with its Bluetooth on, in the phone's reach though it has no job: the phone finds it, pairs with it
    /// and sends it files. Returns the command that opens the link, when it was not open, for the frontend to give the
    /// session at once.
    pub fn near(&mut self, now: Duration) -> Option<Command> {
        self.open_for_pc(LinkId::BT, || VirtualPc::new(Transport::Bluetooth, now))
    }

    /// The virtual PC on the Bluetooth link, when that is open.
    pub fn air(&mut self) -> Option<&mut VirtualPc> {
        Some(self.link(LinkId::BT)?.endpoint_mut().pc_mut())
    }

    /// Stops the virtual PC's job `id` on the link of `t` with `why`, running or queued; one that ended stays as it ended.
    pub fn stop_job(&mut self, t: Transport, id: JobId, why: &str) {
        if let Some(l) = self.link(link_of(t)) {
            l.endpoint_mut().pc_mut().stop(id, why);
        }
    }

    /// Everything the virtual PC's jobs did since the last call, each with its link, FBUS's first.
    pub fn updates(&mut self, out: &mut Vec<(LinkId, Update)>) {
        for id in LinkId::ALL {
            self.updates_of(id, out);
        }
    }

    /// [`Links::updates`] of the link `id` alone.
    pub fn updates_of(&mut self, id: LinkId, out: &mut Vec<(LinkId, Update)>) {
        if let Some(l) = self.link(id) {
            let mut ups = Vec::new();
            l.endpoint_mut().pc_mut().drain(&mut ups);
            out.extend(ups.into_iter().map(|u| (id, u)));
        }
    }
}

/// Puts the virtual PC in reach of the phone's Bluetooth ([`Links::near`]).
///
/// # Errors
/// The board has no Bluetooth.
pub fn near<E: Endpoint>(s: &mut Session, links: &mut Links<FarEnd<E>>) -> Result<(), String> {
    if !s.link_available(LinkId::BT) {
        return Err(String::from("this phone has no Bluetooth"));
    }
    if let Some(c) = links.near(crate::frontend::guest_of(s)) {
        s.command(c);
    }
    Ok(())
}

/// Gives the virtual PC `job` on the link the job names, which the board must have. When the session was not opened
/// with that link, opens it by giving the session its command at once (logged, so a replay opens it at the same
/// step). Returns the job's number and whether the link was opened for it.
///
/// # Errors
/// Why not: the board has no such link, or the link cannot take the job.
pub fn queue<E: Endpoint>(s: &mut Session, links: &mut Links<FarEnd<E>>, job: Job) -> Result<(JobId, bool), String> {
    let t = job.transport();
    if !s.link_available(link_of(t)) {
        return Err(format!("this phone has no {} link", t.name()));
    }
    let (id, open) = links
        .job(job, crate::frontend::guest_of(s))
        .map_err(|j| format!("the {} link cannot take {}", t.name(), j.what()))?;
    let opened = open.is_some();
    if let Some(c) = open {
        s.command(c);
    }
    Ok((id, opened))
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
        polls: u32,
        inbox: Vec<u8>,
        sent: Vec<u8>,
        n: Counts,
    }

    impl Endpoint for Tool {
        fn poll(&mut self) -> Polled {
            self.polls += 1;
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
        fn read(&mut self, buf: &mut [u8]) -> usize {
            let k = self.inbox.len().min(buf.len());
            buf[..k].copy_from_slice(&self.inbox[..k]);
            self.inbox.drain(..k);
            k
        }
        fn write(&mut self, b: &[u8]) -> usize {
            if !self.connected {
                self.n.dropped += b.len() as u64;
                return 0;
            }
            self.sent.extend_from_slice(b);
            b.len()
        }
        fn addr(&self) -> &str {
            "127.0.0.1:5555"
        }
        fn peer(&self) -> &str {
            if self.connected { "127.0.0.1:61234" } else { "" }
        }
        fn counts(&self) -> Counts {
            self.n
        }
    }

    fn read_all(e: &mut impl Endpoint) -> Vec<u8> {
        let mut buf = [0u8; 4096];
        let n = e.read(&mut buf);
        buf[..n].to_vec()
    }

    #[test]
    fn the_virtual_pc_comes_with_work_and_goes_when_done() {
        let mut v = VirtualPc::new(Transport::Fbus, Duration::ZERO);
        assert_eq!(v.poll(), Polled::default(), "no work: no client");
        assert_eq!(v.write(&[1, 2]), 0, "nobody listens: an open cable");
        let id = v
            .push(Job::Exchange {
                typ: 0x1B,
                payload: vec![0x00, 0x01, 0x00, 0x07, 0x01, 0x00],
            })
            .unwrap();
        assert_eq!(v.poll(), Polled { gone: false, new: true });
        assert!(!v.paced());
        let req = read_all(&mut v);
        assert_eq!(&req[..4], &[0x1E, 0x00, 0x0C, 0x1B], "the request, framed");
        // the phone's answer, 2 ms of guest time later: ACKed, and the job is done
        v.tick(Duration::from_millis(2));
        let answer = ngfxe_pc::fbus::frame::build_frame_to(0x1B, &[0x01, 0x39, 0x00, 0x08, 0x01, 0x40], 0x0C, 0x00);
        assert_eq!(v.write(&answer), answer.len());
        let mut ups = Vec::new();
        v.drain(&mut ups);
        assert!(
            ups.iter()
                .any(|u| matches!(u, Update::Finished { id: i, result: Ok(_) } if *i == id)),
            "{ups:?}"
        );
        assert_eq!(v.poll(), Polled::default(), "its ACK still to go");
        let ack = read_all(&mut v);
        assert_eq!(&ack[..4], &[0x1E, 0x00, 0x0C, 0x7F]);
        assert_eq!(v.poll(), Polled { gone: true, new: false });
        assert_eq!(v.counts().clients, 1);
        assert_eq!(v.counts().dropped, 2);
    }

    #[test]
    fn a_tool_and_the_virtual_pc_wait_for_each_other() {
        let mut f = FarEnd::new(
            Some(Tool {
                waiting: true,
                ..Tool::default()
            }),
            Transport::Fbus,
            Duration::ZERO,
        );
        // the tool comes first and keeps the cable; the report names the tool alone while the virtual PC did nothing
        assert_eq!(f.poll(), Polled { gone: false, new: true });
        assert!(f.paced() && !f.pc_holds());
        assert_eq!(f.describe(), "tcp 127.0.0.1:5555");
        let id = f.pc_mut().push(Job::ReadSms).unwrap();
        assert_eq!(f.poll(), Polled::default());
        assert_eq!(f.poll(), Polled::default());
        let mut ups = Vec::new();
        f.pc_mut().drain(&mut ups);
        let notes: Vec<&Update> = ups.iter().filter(|u| matches!(u, Update::Note { .. })).collect();
        assert_eq!(notes.len(), 1, "noted once: {ups:?}");
        assert!(
            matches!(notes[0], Update::Note { id: i, text } if *i == id && text.contains("127.0.0.1:61234") && text.contains("FBUS cable")),
            "{ups:?}"
        );
        // the tool leaves: the virtual PC takes the cable at the same poll; a second tool waiting is not taken
        f.tool_mut().unwrap().closing = true;
        f.tool_mut().unwrap().waiting = true;
        let polls = f.tool().unwrap().polls;
        assert_eq!(f.poll(), Polled { gone: true, new: true });
        assert!(f.pc_holds() && !f.paced());
        assert_eq!(f.peer(), NAME);
        ups.clear();
        f.pc_mut().drain(&mut ups);
        assert!(
            matches!(ups.first(), Some(Update::Note { id: i, text }) if *i == id && text.contains("a PC tool connecting to 127.0.0.1:5555 waits")),
            "the tool's wait noted: {ups:?}"
        );
        assert!(!read_all(&mut f).is_empty(), "the virtual PC's request");
        assert_eq!(f.poll(), Polled::default());
        assert_eq!(
            f.tool().unwrap().polls,
            polls,
            "the tool is not polled while the virtual PC has the cable"
        );
        // its job ends (stopped here): once its closing frame is out it releases the cable, and the waiting tool is
        // taken at the same poll
        f.pc_mut().stop_all("done");
        assert_eq!(f.poll(), Polled::default(), "its last frame first");
        assert_eq!(read_all(&mut f), ngfxe_pc::fbus::link::closing_frame());
        assert_eq!(f.poll(), Polled { gone: true, new: true });
        assert!(f.connected() && !f.pc_holds());
        assert_eq!(f.peer(), "127.0.0.1:61234");
        assert_eq!(f.counts().clients, 3, "two tools and the virtual PC");
        assert_eq!(f.describe(), "tcp 127.0.0.1:5555 and the virtual PC");
    }

    #[test]
    fn a_job_opens_a_link_the_session_did_not_name() {
        let mut links: Links<FarEnd<Tool>> = Links::with([None, None], false, true, 26_000_000);
        assert!(!links.any());
        let (id, open) = links
            .job(
                Job::Discover {
                    timeout: Duration::from_secs(10),
                },
                Duration::from_secs(5),
            )
            .unwrap();
        assert_eq!(open, Some(Command::OpenLink { link: LinkId::IR }));
        assert!(links.any() && links.pc_busy() && !links.pc_active());
        let (id2, open2) = links
            .job(
                Job::ObexConnect {
                    timeout: Duration::from_secs(10),
                },
                Duration::from_secs(5),
            )
            .unwrap();
        assert_eq!(open2, None, "open already");
        assert_ne!(id, id2);
        let mut out = Vec::new();
        let cmds = links.after_slice(130_000_000, 130_000_000, 0, &mut out);
        assert!(links.pc_active());
        assert!(!links.pacing(), "the virtual PC runs on guest time");
        assert!(
            matches!(cmds.as_slice(), [Command::LinkBytes { link: LinkId::IR, bytes }] if !bytes.is_empty()),
            "its first XID: {cmds:?}"
        );
        assert!(out.is_empty(), "quiet");
        let mut ups = Vec::new();
        links.updates(&mut ups);
        assert!(
            matches!(&ups[0], (LinkId::IR, Update::Queued { id: i, .. }) if *i == id2),
            "{ups:?}"
        );
        assert!(
            matches!(&ups[1], (LinkId::IR, Update::Started { id: i, .. }) if *i == id),
            "{ups:?}"
        );
    }
}
