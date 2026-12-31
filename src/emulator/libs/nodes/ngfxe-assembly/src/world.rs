// SPDX-License-Identifier: MPL-2.0

//! The world (`docs/architecture/machine.md#the-world`): the virtual network outside the phone, built here and reached
//! from the host's side here.
//!
//! [`upp_network`], `tiku_network` (with the feature `node-tiku`) and `wd2_network` (`node-wd2`) build it from
//! [`WorldOptions`] and the node's knobs. The node whose radio camps on it holds it as the radio layer's port (`ngfxe_bts::Network`) and names no
//! network crate.
//!
//! The network is not part of the user's surface (`PhoneIo`). The host reaches it through [`AnyNode::world`]:
//!
//! | What | [`World`] |
//! |---|---|
//! | the host's script and the network's pump | [`World::pump`], [`World::host_event`] |
//! | the internet port's requests and answers | [`World::internet_requests`], [`World::internet_answer`] |
//! | the relay's asks and answers | [`World::relay_asks`], [`World::relay_answer`] |
//! | the push-to-talk link's frames both ways | [`World::poc_frames`], [`World::poc_frame`] |
//! | the MMSC: messages in and out, those the phone would not take, the echo | [`World::mms_in`], [`World::mms_sent`], [`World::mms_refused`], [`World::mms_echo`] |
//! | the mail service: mails in and out, the phone's mailbox for a host that keeps it | [`World::mail_in`], [`World::mail_sent`], [`World::mailbox_back`], [`World::mailbox`] |
//! | the Sync service: entries in, its report | [`World::sync_in`], [`World::sync_report`] |
//! | the pictures the phone uploads | [`World::uploads`] |
//! | the Sync service lent to a computer, and back | [`World::sync_service`], [`World::sync_back`] |
//! | a suite offered over the air | [`World::ota_offer`] |
//!
//! The network as a person sees it (the cell, the registration, the call) is [`AnyNode::network`]; whether the phone has
//! yet to get the operator's settings is [`AnyNode::settings_due`]; the phone's own connections that the host carries are
//! [`AnyNode::relay_links`].
//!
//! The pump prints its lines (`NET …`, `VNET …`) into the node's own stream, through the effects the node lends with
//! its network.

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_emu_core::Effects;
use ngfxe_emu_core::internet::{Answer, Request};
use ngfxe_emu_core::mailbox::Mailbox;
use ngfxe_emu_core::mms::{MmsMessage, MmsRefused};
use ngfxe_emu_core::relay;
use ngfxe_emu_core::surface::{Call, HostEvent, Network};
use ngfxe_emu_core::sync::{SyncEntry, SyncReport};
use ngfxe_emu_core::upload::Upload;
#[cfg(feature = "node-tiku")]
use ngfxe_node_tiku::TikuOptions;
#[cfg(feature = "node-upp")]
use ngfxe_node_upp::config::UppOptions;
#[cfg(feature = "node-wd2")]
use ngfxe_node_wd2::Wd2Options;
use ngfxe_vnet::{CallState, Handset, HostEv, SyncService, Vnet, VnetCell};
#[cfg(any(feature = "node-upp", feature = "node-tiku", feature = "node-wd2"))]
use {
    alloc::boxed::Box,
    core::any::Any,
    ngfxe_emu_core::build::NodeRefusal,
    ngfxe_vnet::{Codec, Cs, Lines, NetConfig},
};

use crate::any::AnyNode;

/// The refusal of an MMS or an over-the-air suite on a phone with no network.
const NO_NETWORK: &str = "this phone has no network";

/// The session's network options, beside the node's knobs.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct WorldOptions {
    /// The cell; `None` is `--net off`: the network is still built and saves its sections, but no cell is on the air.
    pub cell: Option<VnetCell>,
    /// The host's script (`--sms-in`, `--call-in`, `--hangup`, `--settings-in`, `--service-in`,
    /// `--broadcast-in`, `--port-in`, `--smart-in`, `--flash-in`, `--position-in`, `--time-in`), in the order given.
    pub host_events: Vec<HostEv>,
    /// What the operator knows of the phone: the settings it is sent over the air.
    pub handset: Handset,
}

impl Default for WorldOptions {
    /// The default cell on the air, no script, a phone whose form is not known.
    fn default() -> Self {
        WorldOptions {
            cell: Some(VnetCell::default()),
            host_events: Vec::new(),
            handset: Handset::default(),
        }
    }
}

/// The cell of `w` with the timeslots of packet data `air` names, one without it.
#[cfg(any(feature = "node-upp", feature = "node-tiku", feature = "node-wd2"))]
fn cell_of(w: &WorldOptions, air: Option<&ngfxe_vnet::AirConfig>) -> VnetCell {
    w.cell.unwrap_or_default().with_pdchs(air.map_or(1, |a| a.pdchs))
}

/// The network a UPP node's radio camps on, from `w` and the node's knobs `o`, on a machine clocked at `hz`. `--net off`
/// builds the default cell off the air. The air's TCH/F codec, PDCH coding scheme and packet timeslots apply in LLE
/// mode with a cell on the air; HLE mode keeps the full rate, CS-1 and one timeslot.
///
/// # Errors
///
/// A host's script longer than the network holds.
#[cfg(feature = "node-upp")]
pub fn upp_network(w: &WorldOptions, o: &UppOptions, hz: u64) -> Result<Box<Vnet>, NodeRefusal> {
    let lle = o.dsp.runs_own_code();
    let air = (lle && w.cell.is_some()).then_some(&o.air);
    let mut net = Box::new(Vnet::new(&NetConfig {
        lines: Lines {
            trace: o.dsp_log,
            host: !o.run.quiet,
        },
        // `--net speech=`, in both modes
        speech: o.air.speech,
        // HLE mode's layer 1 exchanges 23-octet blocks (CS-1)
        codec: air.map_or(Codec::Fr, |a| a.codec),
        cs: air.map_or(Cs::Cs1, |a| a.cs),
        on_air: w.cell.is_some(),
        handset: w.handset,
        ..NetConfig::new(cell_of(w, air), hz)
    }));
    for e in &w.host_events {
        net.host_add(e).map_err(|_| {
            NodeRefusal(String::from(
                "too many --sms-in/--call-in/--hangup/--settings-in/--service-in/--broadcast-in/--port-in/--smart-in/\
                 --flash-in/--position-in/--time-in",
            ))
        })?;
    }
    Ok(net)
}

/// The network a TIKU node's radio camps on, from `w` and the node's knobs `o`, on a machine clocked at `hz`, as
/// [`upp_network`] builds the UPP's in LLE mode: the air's TCH/F codec, PDCH coding scheme and packet timeslots with a
/// cell on the air.
///
/// # Errors
///
/// A host's script longer than the network holds.
#[cfg(feature = "node-tiku")]
pub fn tiku_network(w: &WorldOptions, o: &TikuOptions, hz: u64) -> Result<Box<Vnet>, NodeRefusal> {
    own_code_network(
        w,
        &o.air,
        Lines {
            trace: false,
            host: !o.run.quiet,
        },
        hz,
    )
}

/// The network a WD2 node's radio camps on, from `w` and the node's knobs `o`, on a machine clocked at `hz`, as
/// `tiku_network` builds TIKU's.
///
/// # Errors
///
/// A host's script longer than the network holds.
#[cfg(feature = "node-wd2")]
pub fn wd2_network(w: &WorldOptions, o: &Wd2Options, hz: u64) -> Result<Box<Vnet>, NodeRefusal> {
    own_code_network(
        w,
        &o.air,
        Lines {
            trace: o.dsp_log,
            host: !o.run.quiet,
        },
        hz,
    )
}

/// The network of a line whose DSP always runs its own code: the air's settings with a cell on the air, and what it
/// prints (`lines`).
#[cfg(any(feature = "node-tiku", feature = "node-wd2"))]
fn own_code_network(
    w: &WorldOptions,
    settings: &ngfxe_vnet::AirConfig,
    lines: Lines,
    hz: u64,
) -> Result<Box<Vnet>, NodeRefusal> {
    let air = w.cell.is_some().then_some(settings);
    let mut net = Box::new(Vnet::new(&NetConfig {
        lines,
        speech: settings.speech,
        codec: air.map_or(Codec::Fr, |a| a.codec),
        cs: air.map_or(Cs::Cs1, |a| a.cs),
        on_air: w.cell.is_some(),
        handset: w.handset,
        ..NetConfig::new(cell_of(w, air), hz)
    }));
    for e in &w.host_events {
        net.host_add(e).map_err(|_| {
            NodeRefusal(String::from(
                "too many --sms-in/--call-in/--hangup/--settings-in/--service-in/--broadcast-in/--port-in/--smart-in/\
                 --flash-in/--position-in/--time-in",
            ))
        })?;
    }
    Ok(net)
}

/// The world from the host's side on one node: its network, lent with the node's effects and step count for one call.
/// On a node whose network the assembly did not build (a test's) the lists stay empty, nothing is taken (false), and an
/// MMS or a suite is refused.
pub struct World<'a>(Option<Lent<'a>>);

/// The network a node lends, and what its pump prints into.
#[cfg_attr(
    not(any(feature = "node-upp", feature = "node-tiku", feature = "node-wd2")),
    allow(dead_code, reason = "a build without a node crate holds no node with a network")
)]
struct Lent<'a> {
    /// The network.
    net: &'a mut Vnet,
    /// The node's effects.
    fx: &'a mut Effects,
    /// The node's step count, for the script's due events.
    steps: u64,
}

impl World<'_> {
    /// Pumps the network at the runner's network cadence (item 17, every 4,096 steps): the script's due events, then
    /// the far end's timed actions, the operator's network, the MMSC's notifications and the service centre's tries.
    pub fn pump(&mut self) {
        if let Some(l) = &mut self.0 {
            l.net.pump(l.fx, l.steps);
        }
    }

    /// Adds an event to the host script; false when the script is full.
    pub fn host_event(&mut self, event: &HostEvent<'_>) -> bool {
        self.0
            .as_mut()
            .is_some_and(|l| l.net.host_add(&HostEv::from(event)).is_ok())
    }

    /// Pushes the internet requests not yet handed over onto `out`, once each (all waiting ones again after a load).
    pub fn internet_requests(&mut self, out: &mut Vec<Request>) {
        if let Some(l) = &mut self.0 {
            out.extend(l.net.internet_requests());
        }
    }

    /// The host's answer to an internet request; false when nothing waits for it.
    pub fn internet_answer(&mut self, answer: &Answer) -> bool {
        self.0.as_mut().is_some_and(|l| l.net.internet_answer(answer))
    }

    /// Pushes the relay's new asks onto `out`, oldest first.
    pub fn relay_asks(&mut self, out: &mut Vec<relay::Ask>) {
        if let Some(l) = &mut self.0 {
            out.extend(l.net.relay_asks());
        }
    }

    /// The host's relay answer, into the link it names; false when no link waits for it.
    pub fn relay_answer(&mut self, answer: &relay::Answer) -> bool {
        self.0.as_mut().is_some_and(|l| l.net.relay_answer(answer))
    }

    /// Pushes the push-to-talk link's new frames onto `out`, oldest first.
    pub fn poc_frames(&mut self, out: &mut Vec<Vec<u8>>) {
        if let Some(l) = &mut self.0 {
            out.extend(l.net.poc_frames());
        }
    }

    /// A push-to-talk frame into the network's service; false without one.
    pub fn poc_frame(&mut self, frame: &[u8]) -> bool {
        self.0.as_mut().is_some_and(|l| l.net.poc_frame(frame))
    }

    /// Puts a message for the phone into the MMSC; returns the MMSC's number for it.
    ///
    /// # Errors
    ///
    /// No MMSC ("this phone has no network" when there is no network), or the MMSC's refusal.
    pub fn mms_in(&mut self, message: &MmsMessage) -> Result<u32, String> {
        match &mut self.0 {
            Some(l) => l.net.mms_in(message),
            None => Err(String::from(NO_NETWORK)),
        }
    }

    /// Offers a MIDlet suite (descriptor `jad`, archive `jar`) over the air; returns the descriptor's address.
    ///
    /// # Errors
    ///
    /// No internet for the phone ("this phone has no network" when there is no network), or the suite's refusal.
    pub fn ota_offer(&mut self, jad: &[u8], jar: &[u8]) -> Result<String, String> {
        match &mut self.0 {
            Some(l) => l.net.ota_offer(jad, jar),
            None => Err(String::from(NO_NETWORK)),
        }
    }

    /// Turns the MMSC's echo (what the phone sends comes back) on or off; false without an MMSC.
    pub fn mms_echo(&mut self, on: bool) -> bool {
        self.0.as_mut().is_some_and(|l| l.net.mms_echo(on))
    }

    /// Pushes the messages the phone sent through the MMSC since the last call onto `out`, oldest first.
    pub fn mms_sent(&mut self, out: &mut Vec<MmsMessage>) {
        if let Some(l) = &mut self.0 {
            out.extend(l.net.mms_sent());
        }
    }

    /// Puts a mail for the phone into its mailbox at the operator's mail service; returns the service's number for it.
    ///
    /// # Errors
    ///
    /// No mail service ("this phone has no network" when there is no network), or the service's refusal.
    pub fn mail_in(&mut self, mail: &MmsMessage) -> Result<u32, String> {
        match &mut self.0 {
            Some(l) => l.net.mail_in(mail),
            None => Err(String::from(NO_NETWORK)),
        }
    }

    /// Pushes the mails the phone sent through the mail service since the last call onto `out`, oldest first.
    pub fn mail_sent(&mut self, out: &mut Vec<MmsMessage>) {
        if let Some(l) = &mut self.0 {
            out.extend(l.net.mail_sent());
        }
    }

    /// Puts the phone's mailbox back as the host kept it from an earlier start.
    ///
    /// # Errors
    ///
    /// No mail service ("this phone has no network" when there is no network), or the service's refusal.
    pub fn mailbox_back(&mut self, kept: &Mailbox) -> Result<(), String> {
        match &mut self.0 {
            Some(l) => l.net.mailbox_back(kept),
            None => Err(String::from(NO_NETWORK)),
        }
    }

    /// The phone's mailbox for a host that keeps it, where it changed since the last call.
    pub fn mailbox(&mut self) -> Option<Mailbox> {
        self.0.as_mut()?.net.mailbox()
    }

    /// Puts entries into the operator's Sync service for the phone's next synchronisation; returns how many it had not
    /// yet. `again`: what may be at the phone already goes to it too.
    ///
    /// # Errors
    ///
    /// No Sync service ("this phone has no network" when there is no network), or the service's refusal.
    pub fn sync_in(&mut self, entries: &[SyncEntry], again: bool) -> Result<u32, String> {
        match &mut self.0 {
            Some(l) => l.net.sync_in(entries, again),
            None => Err(String::from(NO_NETWORK)),
        }
    }

    /// A copy of the operator's Sync service, for a computer that synchronises the phone with its entries; none without
    /// one.
    #[must_use]
    pub fn sync_service(&self) -> Option<SyncService> {
        self.0.as_ref()?.net.sync_service()
    }

    /// Puts the Sync service in `octets` (`SyncService::octets`) in place of the operator's: what became of the copy.
    ///
    /// # Errors
    ///
    /// No Sync service ("this phone has no network" when there is no network), or the octets are none.
    pub fn sync_back(&mut self, octets: &[u8]) -> Result<(), String> {
        match &mut self.0 {
            Some(l) => l.net.sync_back(octets),
            None => Err(String::from(NO_NETWORK)),
        }
    }

    /// What the Sync service has to tell since the last call.
    pub fn sync_report(&mut self) -> Option<SyncReport> {
        self.0.as_mut()?.net.sync_report()
    }

    /// Pushes the pictures the phone uploads onto `out`, as far as they came since the last call.
    pub fn uploads(&mut self, out: &mut Vec<Upload>) {
        if let Some(l) = &mut self.0 {
            out.extend(l.net.uploads());
        }
    }

    /// Pushes the messages the phone would not take since the last call onto `out`, oldest first.
    pub fn mms_refused(&mut self, out: &mut Vec<MmsRefused>) {
        if let Some(l) = &mut self.0 {
            out.extend(l.net.mms_refused());
        }
    }
}

impl AnyNode {
    /// The world on this node: the network the assembly built, downcast from the node's port. Empty on a node whose
    /// radio binds no network, or whose network the assembly did not build (a test's).
    pub fn world(&mut self) -> World<'_> {
        match self {
            #[cfg(feature = "node-upp")]
            AnyNode::Upp(n) => {
                let (net, fx, steps) = n.network_lent();
                let net: &mut dyn Any = net;
                World(net.downcast_mut::<Vnet>().map(|net| Lent { net, fx, steps }))
            }
            #[cfg(feature = "node-tiku")]
            AnyNode::Tiku(n) => {
                let (net, fx, steps) = n.network_lent();
                let net: &mut dyn Any = net;
                World(net.downcast_mut::<Vnet>().map(|net| Lent { net, fx, steps }))
            }
            #[cfg(feature = "node-wd2")]
            AnyNode::Wd2(n) => {
                let (net, fx, steps) = n.network_lent();
                let net: &mut dyn Any = net;
                World(net.downcast_mut::<Vnet>().map(|net| Lent { net, fx, steps }))
            }
            #[cfg(feature = "joined")]
            AnyNode::Absent(_) => World(None),
            #[cfg(feature = "node-omap1")]
            AnyNode::Omap1(_) => World(None),
            #[cfg(not(any(feature = "node-upp", feature = "node-tiku", feature = "node-wd2")))]
            AnyNode::None(never) => match *never {},
        }
    }

    /// The network the assembly built on this node's radio, and whether its cell is on the air; `None` on a node whose
    /// network it did not build.
    fn bound(&self) -> Option<(&Vnet, bool)> {
        match self {
            #[cfg(feature = "node-upp")]
            AnyNode::Upp(n) => {
                let port = n.network();
                let on = port.on_air();
                let net: &dyn Any = port;
                net.downcast_ref::<Vnet>().map(|net| (net, on))
            }
            #[cfg(feature = "node-tiku")]
            AnyNode::Tiku(n) => {
                let port = n.network();
                let on = port.on_air();
                let net: &dyn Any = port;
                net.downcast_ref::<Vnet>().map(|net| (net, on))
            }
            #[cfg(feature = "node-wd2")]
            AnyNode::Wd2(n) => {
                let port = n.network();
                let on = port.on_air();
                let net: &dyn Any = port;
                net.downcast_ref::<Vnet>().map(|net| (net, on))
            }
            #[cfg(feature = "joined")]
            AnyNode::Absent(_) => None,
            #[cfg(feature = "node-omap1")]
            AnyNode::Omap1(_) => None,
            #[cfg(not(any(feature = "node-upp", feature = "node-tiku", feature = "node-wd2")))]
            AnyNode::None(never) => match *never {},
        }
    }

    /// The network as a person sees it on this node's radio: the cell, the registration, the signal, the call. `None`
    /// on a node whose network the assembly did not build.
    #[must_use]
    pub fn network(&self) -> Option<Network> {
        let (net, on) = self.bound()?;
        let s = net.status();
        let seen = |c: CallState, held: bool| match c.into() {
            Call::Active if held => Call::Held,
            c => c,
        };
        Some(Network {
            cell: on,
            registered: s.registered,
            rx_dbm: s.rxlev_dbm,
            name: String::from_utf8_lossy(s.name).into_owned(),
            call: seen(s.call, s.held),
            peer: String::from_utf8_lossy(s.peer).into_owned(),
            other: s.other.map_or(Call::None, |o| seen(o.call, o.held)),
            other_peer: s
                .other
                .map_or_else(String::new, |o| String::from_utf8_lossy(o.peer).into_owned()),
            calls_lost: s.calls_lost,
            takes_positions: s.takes_positions,
            programs_wait: s.programs_wait,
            time_due: s.time_due,
            data: s.data,
            position: s.position.into(),
        })
    }

    /// Whether the phone on this node has yet to get the operator's settings (`Vnet::settings_due`); `None` where there
    /// is no internet to set up.
    #[must_use]
    pub fn settings_due(&self) -> Option<bool> {
        self.bound()?.0.settings_due()
    }

    /// The relay's links that the host carries for the phone on this node, by id (`Vnet::relay_links`); none without a
    /// relay.
    #[must_use]
    pub fn relay_links(&self) -> Vec<u32> {
        self.bound().map(|(net, _)| net.relay_links()).unwrap_or_default()
    }
}
