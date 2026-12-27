// SPDX-License-Identifier: MPL-2.0

//! The virtual PC at a running phone's far ends: the cable lent to the PC's module, and the exchange with it once a
//! slice ([`PcIn`], [`PcOut`]).

use ngfxe_app_model::accessory;
use ngfxe_app_model::content::cable::{Exchanged, LINKS, PcIdent, Seen, Upload};
use ngfxe_emu_proto::api::Command;
use ngfxe_emu_proto::common::{LinkId, PlugAction, PlugAt};
use ngfxe_emu_session::surface::SimHolder;
use ngfxe_hostlink::frontend::guest_of;
use ngfxe_hostlink::{Opens, PcCable};

use super::host::Host;
use super::{Next, Phone};

/// The links the PC's module may have, in its order.
const IDS: [LinkId; LINKS] = [LinkId::FBUS, LinkId::IR, LinkId::BT, LinkId::USB];
/// Their names in the log.
const NAMES: [&str; LINKS] = ["FBUS", "IrDA", "Bluetooth", "USB"];

/// Those a person turns on in the phone: infrared and Bluetooth.
const TURNED: [usize; 2] = [1, 2];

/// How long one of them is off before the PC is told, guest nanoseconds. The 6230 has its Bluetooth off for some 30 ms once
/// a connection has ended \[C:run\], and nobody turned it off then.
const OFF_FOR: u64 = 250_000_000;

/// The USB cable among a connector's accessories.
const USB_CABLE: &str = "usb-cable";
/// How long the cable is out where the phone has not noticed it ([`Exchanged::cable_again`]), guest nanoseconds.
const OUT_FOR: u64 = 1_000_000_000;

/// The USB cable put in for the PC's work, and what came out of its connector for it. Once nothing needs the cable, the
/// connector is as before, unless a person moved something in it meanwhile.
#[derive(Copy, Clone, Debug)]
pub(super) struct MadeRoom {
    connector: &'static str,
    accessory: Option<&'static str>,
    /// The cable was seen in there since.
    cable: bool,
}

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
    /// The part of its flash that has its contacts, where the last exchange asked for it ([`Exchanged::memory`]).
    pub memory: Option<Vec<u8>>,
    /// The phone switched on a link the PC is there on, and it is opened now: what the phone has for the PC may follow.
    pub opens: bool,
    /// The operator's Sync service in its octets, where the PC asked for it (`SyncTurn::asks`); empty: there is none.
    pub service: Option<Vec<u8>>,
    /// The pictures the phone uploads to the operator's picture server, as far as they came since the last exchange.
    pub uploads: Vec<Upload>,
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
            memory: self.s.contacts_in().is_some(),
        }
    }

    /// The part of the phone's flash that has its contacts, of a phone they are read from there; nothing where its flash
    /// ends before it.
    fn contacts_memory(&self) -> Option<Vec<u8>> {
        let area = self.s.contacts_in()?;
        let at = area.at as usize;
        let flash = crate::kept::medium(&self.s);
        Some(flash.get(at..at + area.len as usize).unwrap_or_default().to_vec())
    }

    /// The PC's module was given work (files, a command): the next slice exchanges with it, whether or not a cable has
    /// news.
    pub fn pc_wake(&mut self) {
        self.pc_awake = true;
    }

    /// A picture the phone uploads: the PC's module has it with this slice's exchange.
    pub(super) fn uploaded(&mut self, u: Upload) {
        self.uploading = matches!(u, Upload::Coming { .. });
        self.uploads.push(u);
        self.pc_wake();
    }

    /// The phone went off or began anew, or the machine went back to another time: a picture that was coming has broken
    /// off.
    pub(super) fn upload_left(&mut self) {
        if self.uploading {
            self.uploaded(Upload::Broken);
        }
    }

    /// The exchange with the PC's module: between a slice's events (the phone's bytes are in the cables) and its poll,
    /// which takes the PC's bytes out as the session's commands. A PC that is only there for the phone has its link opened
    /// once the phone can be met on it: until then the phone runs as with no PC, and its recording holds no more. It is told
    /// too that a link went off in the phone, and that it is on again.
    pub(super) fn pc_exchange<H: Host>(&mut self, h: &mut H) {
        for (k, id) in IDS.into_iter().enumerate() {
            if self.s.link_live(id) {
                self.pc_live[k] = self.pc_live[k].saturating_add(1);
            } else if self.pc_live[k] > 0 {
                (self.pc_live[k], self.pc_off_at[k]) = (0, self.guest_ns());
            }
        }
        let met = (0..LINKS).any(|k| self.pc_there[k] && !self.pc_on(IDS[k]) && self.pc_live[k] >= MET);
        let off = (0..LINKS).any(|k| self.pc_seen[k] && self.pc_live[k] == 0 && !self.off_for_a_moment(k));
        let back = TURNED
            .into_iter()
            .any(|k| self.pc_there[k] && !self.pc_seen[k] && self.pc_live[k] >= MET && self.pc_on(IDS[k]));
        let cable = self.made_room.is_some() || self.cable_back.is_some();
        if !(met || off || back || self.pc_awake || cable || self.links.pc_busy() || self.links.pc_active()) {
            return;
        }
        let x = PcIn {
            opens: met,
            ..self.pc_news()
        };
        if x.links.iter().any(|l| l.replugged) {
            // the phone as it was then: with what it had in
            (self.made_room, self.cable_back) = (None, None);
        }
        if self.cable_back.take_if(|at| x.guest_ns >= *at).is_some() {
            self.usb_cable_back();
        } else if self.cable_back.is_none() {
            self.room_kept();
        }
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

    /// The phone's own time, nanoseconds.
    fn guest_ns(&self) -> u64 {
        u64::try_from(guest_of(&self.s).as_nanos()).unwrap_or(u64::MAX)
    }

    /// Whether the link `k`, one a person turns on, went off only just now: to the PC it is on still.
    fn off_for_a_moment(&self, k: usize) -> bool {
        let since = || self.guest_ns().checked_sub(self.pc_off_at[k]);
        TURNED.contains(&k) && self.pc_seen[k] && self.pc_live[k] == 0 && since().is_some_and(|d| d < OFF_FOR)
    }

    /// What the cables have for the PC since the last exchange.
    fn pc_news(&mut self) -> PcIn {
        let guest_ns = self.guest_ns();
        let mut x = PcIn {
            guest_ns,
            steps: self.s.steps(),
            links: Default::default(),
            card: self.s.panel().sim == Some(SimHolder::In),
            memory: None,
            opens: false,
            service: None,
            uploads: core::mem::take(&mut self.uploads),
        };
        if core::mem::take(&mut self.pc_sync.asks) {
            x.service = Some(self.s.sync_service().map_or_else(Vec::new, |s| s.octets()));
        }
        if core::mem::take(&mut self.pc_memory) {
            x.memory = self.contacts_memory();
        }
        for (l, id) in x.links.iter_mut().zip(IDS) {
            // the connector has the USB cable: the FBUS cable has no room there
            let taken = id == IDS[0] && self.s.panel().usb == Some(true);
            l.live = self.s.link_live(id) && !taken;
            l.held = self.links.link_ref(id).is_some_and(|link| link.endpoint().pc_holds());
            (l.bytes, l.notes, l.replugged) = self.links.cable_take(id);
        }
        for k in TURNED {
            x.links[k].live |= self.off_for_a_moment(k);
        }
        self.pc_seen = core::array::from_fn(|k| x.links[k].live);
        x
    }

    /// Gives the PC `x`, and does what it answers.
    fn pc_hand<H: Host>(&mut self, x: PcIn, h: &mut H) {
        let Some(out) = h.pc(&x) else {
            (self.pc_awake, self.pc_there, self.pc_sync) = Default::default();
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
            cable_in,
            cable_again,
            cable_free,
            mut sync,
            memory,
            mut lines,
        } = out.exchanged;
        if let Some(octets) = sync.back.take() {
            self.s.command(Command::SyncBack(octets));
        }
        self.pc_sync = sync;
        self.pc_memory = memory;
        // while it is out for a moment, it comes back by itself
        if self.cable_back.is_none() {
            if cable_in {
                self.usb_cable_in(h);
            } else if cable_again && self.s.panel().usb == Some(true) {
                lines.push(format!(
                    "PC        step {steps} the USB cable goes out and in again: the phone has not noticed it"
                ));
                self.usb_cable(PlugAction::Out);
                self.cable_back = Some(x.guest_ns.saturating_add(OUT_FOR));
            } else if cable_free {
                self.room_given_back();
            }
        }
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

    /// Puts the USB cable into the phone for the PC's work over it. What is in its connector comes out for it, and that is
    /// said. Nothing where the cable is in already, or the phone takes none.
    fn usb_cable_in<H: Host>(&mut self, h: &mut H) {
        if self.s.panel().usb != Some(false) {
            return;
        }
        let Some(c) = self.s.connectors().iter().find(|c| c.takes(USB_CABLE)) else {
            return;
        };
        let accessory = self.inside(c.id);
        if let Some(there) = accessory {
            self.s.command(Command::Plug {
                what: PlugAt::new(c.id, there),
                action: PlugAction::Out,
            });
            let title = c.option(there).map_or(there, |a| a.title);
            Self::notice(h, accessory::made_room(title));
        }
        // asked again before the cable shows, what came out is still known
        let before = self.made_room.and_then(|r| r.accessory);
        self.made_room = Some(MadeRoom {
            connector: c.id,
            accessory: accessory.or(before),
            cable: false,
        });
        self.usb_cable(PlugAction::In);
    }

    /// Puts the cable in again after its moment out, unless a person put something in its place.
    fn usb_cable_back(&mut self) {
        let c = self.s.connectors().iter().find(|c| c.takes(USB_CABLE));
        if c.is_some_and(|c| self.inside(c.id).is_none()) {
            self.usb_cable(PlugAction::In);
        }
    }

    /// Puts the USB cable into its connector, or takes it out.
    fn usb_cable(&mut self, action: PlugAction) {
        let Some(c) = self.s.connectors().iter().find(|c| c.takes(USB_CABLE)) else {
            return;
        };
        self.s.command(Command::Plug {
            what: PlugAt::new(c.id, USB_CABLE),
            action,
        });
    }

    /// What is in `connector` now.
    fn inside(&self, connector: &str) -> Option<&'static str> {
        let attached = self.s.attached();
        attached.iter().find(|(id, _)| *id == connector).and_then(|(_, a)| *a)
    }

    /// Whether the cable still has the place made for it: what a person put in or pulled out since stays as they left it.
    fn room_kept(&mut self) {
        let Some(room) = self.made_room else { return };
        let cable = self.inside(room.connector) == Some(USB_CABLE);
        self.made_room = (cable || !room.cable).then_some(MadeRoom { cable, ..room });
    }

    /// Nothing needs the USB cable any more: it comes out, and what came out for it goes back in its place.
    fn room_given_back(&mut self) {
        let Some(room) = self.made_room.take_if(|r| r.cable) else {
            return;
        };
        let back = room.accessory.map(|a| (a, PlugAction::In));
        for (accessory, action) in [(USB_CABLE, PlugAction::Out)].into_iter().chain(back) {
            self.s.command(Command::Plug {
                what: PlugAt::new(room.connector, accessory),
                action,
            });
        }
    }
}
