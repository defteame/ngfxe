// SPDX-License-Identifier: MPL-2.0

//! The virtual PC at a running phone's far ends: the cable lent to the PC's module, and the exchange with it once a
//! slice ([`PcIn`], [`PcOut`]).

use ngfxe_app_model::content::cable::{Exchanged, LINKS, PcIdent, Seen};
use ngfxe_emu_proto::common::LinkId;
use ngfxe_emu_session::surface::SimHolder;
use ngfxe_hostlink::frontend::guest_of;
use ngfxe_hostlink::{Opens, PcCable};

use super::host::Host;
use super::{Next, Phone};

/// The links the PC's module may have, in its order.
const IDS: [LinkId; LINKS] = [LinkId::FBUS, LinkId::IR, LinkId::BT];
/// Their names in the log.
const NAMES: [&str; LINKS] = ["FBUS", "IrDA", "Bluetooth"];

/// A link's far end in the driver: a tool's endpoint `E` and the cable lent to the PC's module, one at a time.
pub type Far<E> = ngfxe_hostlink::Far<E, PcCable>;

/// What the running phone's cables hand the PC module once a slice (`docs/architecture/apps.md#content-install`): the
/// machine's guest time and step, and each link's news.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PcIn {
    /// The guest time at the step the slice ended at, nanoseconds (`ngfxe_hostlink::frontend::guest_of`): the PC
    /// module's clock.
    pub guest_ns: u64,
    /// The machine's step (the PC module's lines say it).
    pub steps: u64,
    /// Each link's news since the last exchange.
    pub links: [Seen; LINKS],
    /// There is a SIM card in the phone.
    pub card: bool,
    /// The phone switched on a link the PC is there on, and it is opened now: what the phone has for the PC may follow.
    pub opens: bool,
}

/// What the PC module answers an exchange: its bytes for the phone, the links whose cable it wants, its step lines, and
/// whether it has work.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PcOut {
    /// The exchange's answer.
    pub exchanged: Exchanged,
    /// It has work: the next slice exchanges again.
    pub busy: bool,
    /// The PC is still being made (a page loads its module when the phone first has something for it) and took nothing:
    /// the phone stands still until it has, so it hears its answer when a PC that was there would give it.
    pub late: bool,
}

/// How long the phone stands still before a PC still being made is asked again, microseconds: the host's loop, which
/// makes it, has its turn.
const LATE_US: u64 = 4_000;

/// At how many slices' ends in a row the phone has to have a link on before a PC that is only there for it opens it. The
/// infrared drivers' own test as a phone starts has the port look switched on for some 60 µs \[C:run\]: that is nobody
/// looking for a PC, and no two slices end in it.
const MET: u8 = 2;

impl<E: Opens> Phone<E> {
    /// The running phone as the browser's PC module needs it: its image's identity and the links its board has.
    #[must_use]
    pub fn pc_ident(&self) -> PcIdent {
        let (product, version) = self.s.image_identity().map_or_else(
            || (String::new(), String::new()),
            |id| (id.product.clone(), id.version.clone()),
        );
        PcIdent {
            product,
            version,
            links: IDS.map(|id| self.s.link_available(id)),
        }
    }

    /// The PC's module was given work (files, a command): the next slice exchanges with it, whether or not a cable has
    /// news.
    pub fn pc_wake(&mut self) {
        self.pc_awake = true;
    }

    /// The exchange with the PC's module: between a slice's events (the phone's bytes are in the cables) and its poll,
    /// which takes the PC's bytes out as the session's commands. A PC that is only there for the phone has its link opened
    /// once the phone can be met on it: until then the phone runs as with no PC, and its recording holds no more.
    pub(super) fn pc_exchange<H: Host>(&mut self, h: &mut H) {
        for (n, id) in self.pc_live.iter_mut().zip(IDS) {
            *n = if self.s.link_live(id) { n.saturating_add(1) } else { 0 };
        }
        let met = (0..LINKS).any(|k| self.pc_there[k] && !self.pc_on(IDS[k]) && self.pc_live[k] >= MET);
        if !(met || self.pc_awake || self.links.pc_busy() || self.links.pc_active()) {
            return;
        }
        let x = PcIn {
            opens: met,
            ..self.pc_news()
        };
        self.pc_hand(x, h);
    }

    /// What the phone does instead of its next slice while the PC is still being made: it stands still, and the PC is given
    /// what it could not take. Once it took it, the poll that follows an exchange, at the same step.
    pub(super) fn pc_awaited<H: Host>(&mut self, h: &mut H) -> Option<Next> {
        let x = self.pc_late.take()?;
        self.pc_hand(*x, h);
        self.step_end = None;
        if self.pc_late.is_some() {
            return Some(Next::Sleep(LATE_US));
        }
        let mut lines = Vec::new();
        self.links.after_events(&mut self.s, h.wall_us(), &mut lines);
        self.log(h, lines);
        self.anchor(h);
        None
    }

    /// What the cables have for the PC since the last exchange.
    fn pc_news(&mut self) -> PcIn {
        let guest_ns = u64::try_from(guest_of(&self.s).as_nanos()).unwrap_or(u64::MAX);
        let mut x = PcIn {
            guest_ns,
            steps: self.s.steps(),
            links: Default::default(),
            card: self.s.panel().sim == Some(SimHolder::In),
            opens: false,
        };
        for (l, id) in x.links.iter_mut().zip(IDS) {
            l.held = self.links.link_ref(id).is_some_and(|link| link.endpoint().pc_holds());
            (l.bytes, l.notes, l.replugged) = self.links.cable_take(id);
        }
        x
    }

    /// Gives the PC `x`, and does what it answers.
    fn pc_hand<H: Host>(&mut self, x: PcIn, h: &mut H) {
        let Some(out) = h.pc(&x) else {
            (self.pc_awake, self.pc_there) = (false, Default::default());
            return;
        };
        if out.late {
            self.pc_late = Some(Box::new(x));
            return;
        }
        let steps = self.s.steps();
        let Exchanged {
            out: bytes,
            want,
            there,
            mut lines,
        } = out.exchanged;
        for (k, id) in IDS.into_iter().enumerate() {
            let there = there[k] && (self.pc_on(id) || self.pc_live[k] >= MET);
            if (want[k] || there) && self.s.link_available(id) {
                let open = if want[k] {
                    self.links.cable_attach(id)
                } else {
                    self.links.cable_there(id)
                };
                if let Some(c) = open {
                    self.s.command(c);
                    lines.push(format!(
                        "PC        step {steps} the {} link opened for the virtual PC",
                        NAMES[k]
                    ));
                }
            } else {
                self.links.cable_detach(id);
            }
            if !bytes[k].is_empty() {
                self.links.cable_give(id, &bytes[k]);
            }
        }
        (self.pc_awake, self.pc_there) = (out.busy, there);
        self.log(h, lines);
    }

    /// The phone has its infrared on beside the PC. It counts the milliseconds until it is answered, so full speed's slices
    /// are no longer than real time's.
    pub(super) fn pc_listens(&self) -> bool {
        self.pc_there[1] && self.s.link_live(IDS[1])
    }

    /// Whether `link` has a far end already, a tool's or the PC's.
    fn pc_on(&self, link: LinkId) -> bool {
        self.links.link_ref(link).is_some()
    }
}
