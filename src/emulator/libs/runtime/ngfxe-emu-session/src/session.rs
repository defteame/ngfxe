// SPDX-License-Identifier: MPL-2.0

//! The runtime: [`Session`]. It holds the machine `ngfxe-assembly` built (its only way to a concrete machine,
//! `docs/architecture/overview.md#generic-machine-rule`), the drivers of item 17 ([`crate::drivers`]), and what a
//! frontend drains: events, trace bytes, sound and frames.
//!
//! Inputs are data at [`Session::open`]; outputs are events and drains. A frontend paces; the session only runs guest
//! time. A command given at a stop goes to the driver of its scripted twin and lands in its slot ([`Command`];
//! [`Session::command`] applies each by its part, `crate::command`).
//!
//! [`Session::end`] does what follows the run's loop: the `--snapshot-out` snapshot at the step the run stopped on,
//! the last sound, the report and every end-of-run line, as events in their fixed order. The files written after that
//! (`--rtc`, `--nor-out`, the `snapshot … (end of run)` line) are the frontend's, from [`Session::finish`]'s media and
//! the snapshot event.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_assembly::Assembled;
use ngfxe_assembly::config::SyncService;
use ngfxe_desc::content::{SettingsNote, SettingsOta};
use ngfxe_desc::{KeyFunction, Keypad, PowerKey, TelephoneStart};
use ngfxe_emu_core::inspect::{Inspect, TraceStart, names};
use ngfxe_emu_core::surface::{self as io, BuzzerTone, FrameSource, Light, LightKind, PhoneIo, SurfaceParts};
use ngfxe_emu_core::{ResultCode, StepNode};
use ngfxe_emu_machine::RunStop as MachineStop;
use ngfxe_emu_proto::api::{Event, ReplayHeader, Report};
use ngfxe_emu_proto::common::{DisplayId, KeyId, LinkId};
use ngfxe_emu_proto::options::SessionOptions;
use ngfxe_emu_proto::payload::{
    BatteryStatus, CallState, ExitKind, Line, NetworkStatus, Plugs, PowerState, ReportSection, ReportValue, RunEnd,
    SnapshotCause, SnapshotTaken,
};
use ngfxe_emu_script::fbus::FbusReceived;
use ngfxe_emu_script::scenario::Scenario;
use ngfxe_emu_spec::{Apart, TakenBy};
use ngfxe_emu_state::SectionSource;
use ngfxe_emu_state::Visitor;
use ngfxe_fw_mcu::ident::FwIdent;
// what the link and snapshot docs link to
#[cfg(doc)]
use ngfxe_emu_proto::api::Command;

use crate::api::{Finish, GuestDuration, RunStop, Status};
use crate::drivers::{Drivers, line_event};
use crate::live::{Live, LiveStatus};
use crate::screen::Screen;

/// The phone's mixer rate: the session's sound is mono at this rate.
pub const AUDIO_RATE: u32 = 16_000;

/// One display's frame: RGB888, row-major, top row first, and its generation counter.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Frame<'a> {
    /// The display.
    pub display: DisplayId,
    /// Pixels per row.
    pub width: u16,
    /// Rows.
    pub height: u16,
    /// The panel's frame generation it was copied at.
    pub generation: u64,
    /// `width × height × 3` bytes.
    pub rgb: &'a [u8],
}

/// The scenario as the machine's extra section (the optional `scenario`).
pub(crate) struct ScnSection<'a>(pub(crate) Option<&'a mut Scenario>);

impl SectionSource for ScnSection<'_> {
    fn visit_section(&mut self, index: usize, v: &mut dyn Visitor) {
        match (index, self.0.as_deref_mut()) {
            (0, Some(s)) => ngfxe_emu_state::Visit::visit(s, v),
            _ => v.fail(ResultCode::ErrInval, format!("no extra section {index}")),
        }
    }
}

/// A snapshot file's name for a point taken at `step`: `FILE-<step>` before a `.snap` extension.
#[must_use]
pub fn snap_path(base: &str, step: u64) -> String {
    match base.strip_suffix(".snap") {
        Some(stem) if base.len() > 5 => format!("{stem}-{step}.snap"),
        _ => format!("{base}-{step}"),
    }
}

/// A running phone: the machine, its drivers and what a frontend drains.
pub struct Session {
    pub(crate) options: Box<SessionOptions>,
    pub(crate) assembled: Box<Assembled>,
    /// The identity block of the opened image, as its opener read it, when it carries one.
    pub(crate) ident: Option<FwIdent>,
    /// The phone as the network's operator knows it, by the image as opened.
    pub(crate) handset: ngfxe_assembly::config::Handset,
    pub(crate) drivers: Box<Drivers>,
    /// The live camera and microphone.
    pub(crate) live: Box<Live>,
    /// The step the run started from (a restored run's: the snapshot's).
    pub(crate) start_steps: u64,
    /// The run is over, and why.
    pub(crate) ended: Option<RunEnd>,
    /// The run ended because the phone switched off with nothing to wake it.
    pub(crate) powered_off: bool,
    pub(crate) paused: bool,
    pub(crate) broken: Option<String>,
    /// What took the last snapshot a load refused, where that is why ([`Session::load_taken_by`]).
    pub(crate) load_taken_by: Option<TakenBy>,
    /// What the identities of the last snapshot a load refused say of it ([`Session::load_apart`]).
    pub(crate) load_apart: Option<Apart>,
    /// Key-ups for keys the session does not hold, dropped.
    pub(crate) dropped_ups: u64,
    /// DR4T bytes not yet drained.
    pub(crate) trace: Vec<u8>,
    /// LST1 bytes not yet drained, and the capture's counts and first step.
    pub(crate) lst1: Vec<u8>,
    pub(crate) lst1_counts: [u64; 3],
    pub(crate) lst1_from: Option<u64>,
    /// The displays' pictures, as last copied: one for each the machine has, in its order, the main one first.
    pub(crate) screens: Vec<Screen>,
    /// The replay header's contents.
    pub(crate) header: Box<ReplayHeader>,
    /// The end-of-run work is done.
    pub(crate) ended_run: bool,
    /// The report the end of the run produced.
    pub(crate) report: Report,
    /// The run's exit.
    pub(crate) exit: ExitKind,
    /// The step the `--snapshot-out` snapshot was taken at.
    pub(crate) end_snapshot_step: Option<u64>,
    /// Why it could not be taken, when it could not.
    pub(crate) end_snapshot_error: Option<String>,
    /// The node's speed switches as the frontend set them ([`SessionInputs::speed`](crate::SessionInputs::speed)): set again after every load.
    pub(crate) speed: Vec<(String, bool)>,
    /// What the SIM card held as made ([`Session::sim_card`]), before a kept one was laid on it.
    pub(crate) sim_made: Option<Vec<u8>>,
    /// The machine's counts sampled for the quiet signal ([`Session::mcu_asleep_share`]).
    pub(crate) asleep: crate::xlat::Asleep,
}

// The session moves whole to a session thread or a worker, so it is `Send`. Natively only: on wasm32 it is made in its
// worker's thread and never moves, and LLE mode's translator there holds the engine's handles.
#[cfg(not(target_arch = "wasm32"))]
const _: () = {
    const fn send<T: Send>() {}
    send::<Session>();
};

impl Session {
    /// The machine's step count.
    #[must_use]
    pub fn steps(&self) -> u64 {
        self.assembled.machine.steps()
    }

    /// Sets the machine's audit: each skip the machine takes (a quiet device phase, a sleep skip, a plain batch) is
    /// checked against the work it replaces, in full or sampled. A finding ends the run as a model stop that names it;
    /// without one, the run's lines, files and state equal the unaudited run's.
    pub fn audit_mode(&mut self, audit: ngfxe_emu_machine::Audit) {
        self.assembled.machine.audit_mode(audit);
    }

    /// The step clock's rate: ticks (and steps) a guest second.
    #[must_use]
    pub fn machine_hz(&self) -> u64 {
        self.assembled.facts.machine_hz
    }

    /// The board's keypad.
    #[must_use]
    pub fn keypad(&self) -> Option<&'static Keypad> {
        self.drivers.pad
    }

    /// How long a person holds the power key to switch the board's phone on, ms: its key set's time
    /// (`Keypad::start_hold_ms`), a second where it says none.
    #[must_use]
    pub fn start_hold_ms(&self) -> u64 {
        self.keypad()
            .and_then(|k| k.start_hold_ms.value())
            .map_or(1_000, u64::from)
    }

    /// How long a person holds the power key to switch the board's phone off, ms: its key set's time
    /// (`Keypad::off_hold_ms`), a second and a half where it says none.
    #[must_use]
    pub fn off_hold_ms(&self) -> u64 {
        self.keypad()
            .and_then(|k| k.off_hold_ms.value())
            .map_or(1_500, u64::from)
    }

    /// How long after the press that takes a photo the board's phone may first write it, microseconds of its own time
    /// (`Keypad::photo_within_ms`). `None` on a phone that writes it at once.
    #[must_use]
    pub fn photo_within_us(&self) -> Option<u64> {
        let ms = self.keypad()?.photo_within_ms?.value()?;
        Some(u64::from(ms) * 1_000)
    }

    /// How a start switches the telephone on, on a phone whose power key switches that alone
    /// (`Keypad::telephone_start`): the key and its times. `None` on every other phone.
    #[must_use]
    pub fn telephone_start(&self) -> Option<(KeyId, TelephoneStart)> {
        let pad = self.keypad()?;
        let (key, _) = pad.with(KeyFunction::Power)?;
        Some((KeyId(u16::try_from(key).ok()?), pad.telephone_start?.value()?))
    }

    /// Whether the telephone is on, on a phone whose power key switches that alone ([`PowerKey::Telephone`]), as its
    /// modem told last; `None` until it has told, and on a phone the key switches whole.
    #[must_use]
    pub fn telephone(&self) -> Option<bool> {
        let apart = self.keypad().and_then(|k| k.power.value()) == Some(PowerKey::Telephone);
        self.panel().telephone.filter(|_| apart)
    }

    /// Whether the phone is switched off with its processors running on, on a phone that a person switches off in the
    /// list its power key opens ([`PowerKey::List`]): its software has put its display to sleep. `None` on every other
    /// phone, as the panel's own `powered` says whether it is on. One that shows its battery as it charges has its
    /// display awake for it, and reads as on.
    #[must_use]
    pub fn switched_off(&self) -> Option<bool> {
        let by_list = self.keypad().and_then(|k| k.power.value()) == Some(PowerKey::List);
        self.panel().display_asleep.filter(|_| by_list)
    }

    /// While the start's own hold still holds the power key (its release queued at a step the machine has not reached),
    /// the machine millisecond it lets go at; `None` once it has, and where the start held none.
    #[must_use]
    pub fn start_held_until_ms(&self) -> Option<u64> {
        let (at, now) = (self.assembled.power_hold, self.steps());
        let hz = self.machine_hz().max(1);
        (at != 0 && now < at).then(|| self.tick() * 1_000 / hz + (at - now) * 1_000 / hz)
    }

    /// The options the session was opened with.
    #[must_use]
    pub fn options(&self) -> &SessionOptions {
        &self.options
    }

    /// Whether host link `link` is open: named by the options (`--fbus-tcp`, `--ir-tcp`) or opened since
    /// ([`Command::OpenLink`]).
    #[must_use]
    pub fn link_open(&self, link: LinkId) -> bool {
        link.index().is_some_and(|i| self.drivers.links.on[i])
    }

    /// Whether the board has host link `link`: the FBUS cable always, the others with the part they reach.
    #[must_use]
    pub fn link_available(&self, link: LinkId) -> bool {
        link.port().is_some_and(|p| self.assembled.surface.link(p).is_some())
    }

    /// Whether anybody at host link `link`'s far end can meet the phone now: over a cable always, over infrared or
    /// Bluetooth once the phone has switched it on. Who is only there for the phone opens the link no sooner, so a run
    /// in which the phone never does is the run it has with nobody there, its recording too.
    #[must_use]
    pub fn link_live(&self, link: LinkId) -> bool {
        link.port()
            .and_then(|p| self.assembled.surface.link(p))
            .and_then(|l| Some(self.assembled.machine.nodes().get(l.node)?.port_live(l.port)))
            .unwrap_or(false)
    }

    /// The machine as assembled, for tools and tests; a frontend uses the accessors ([`Session::machine_hz`] and the
    /// rest).
    #[must_use]
    pub fn assembled(&self) -> &Assembled {
        &self.assembled
    }

    /// The machine, taken out of the session as it opened it (built from its options, its `--keys` queued, its
    /// `--snapshot-in` restored, its speed switches set), for a tool that runs it with a runner of its own, as the speed
    /// bench does: the machine a person's session runs. The tool answers its built-in sounds as a frontend does, those
    /// a restored state calls for first (`PhoneIo::sounds_waiting`).
    #[must_use]
    pub fn into_assembled(self) -> Box<Assembled> {
        self.assembled
    }

    /// The machine-behaviour number of the machine this session runs (its node kind's): what a kept phone's state is
    /// written under.
    #[must_use]
    pub fn behaviour(&self) -> u32 {
        self.assembled.behaviour()
    }

    /// How the opened build takes the operator's settings over the air; `None` for an image no registered build names,
    /// or a build whose form is not measured.
    #[must_use]
    pub fn settings_ota(&self) -> Option<SettingsOta> {
        self.assembled
            .resolved
            .build
            .and_then(|b| b.content)
            .and_then(|c| c.settings_ota.value())
    }

    /// The note the opened build shows when the operator's settings arrive, and how to save them, in its own words;
    /// `None` for an image no registered build names, or a build whose words nobody read.
    #[must_use]
    pub fn settings_note(&self) -> Option<SettingsNote> {
        self.assembled
            .resolved
            .build
            .and_then(|b| b.content)
            .and_then(|c| c.settings_note.value())
    }

    /// Whether the phone keeps files: a model without a file system does not. One nobody has read counts as keeping some,
    /// and its flash says.
    #[must_use]
    pub fn keeps_files(&self) -> bool {
        let product = self.assembled.resolved.product;
        product.and_then(|p| p.abilities.files.value()).unwrap_or(true)
    }

    /// Where in its flash the phone keeps its contacts, for one an app reads them from there
    /// ([`ngfxe_desc::Abilities::contacts_in`]).
    #[must_use]
    pub fn contacts_in(&self) -> Option<ngfxe_desc::StoreArea> {
        self.assembled.resolved.product?.abilities.contacts_in.value()?
    }

    /// What a person has to know at the first opening of the phone's e-mail program, where there is something
    /// ([`ngfxe_desc::NetProgram::first_opening`]).
    #[must_use]
    pub fn mail_first_opening(&self) -> Option<&'static str> {
        let product = self.assembled.resolved.product;
        product.and_then(|p| p.abilities.mail.value())?.first_opening()
    }

    /// What a person does on the phone once its Sync program's settings are saved, where it takes more than that
    /// ([`ngfxe_desc::NetProgram::once_saved`]).
    #[must_use]
    pub fn sync_once_saved(&self) -> Option<&'static str> {
        let product = self.assembled.resolved.product;
        product.and_then(|p| p.abilities.sync.value())?.once_saved()
    }

    /// The phone as the network's operator knows it: the form of settings it takes and whether it has a push-to-talk
    /// client, which decide the settings it is sent.
    #[must_use]
    pub fn handset(&self) -> ngfxe_assembly::config::Handset {
        self.handset
    }

    /// The title of the accessory `accessory` among those the board's connector `connector` takes, both by id; `None`
    /// where the board has no such connector or it takes no such accessory.
    #[must_use]
    pub fn accessory_title(&self, connector: &str, accessory: &str) -> Option<&'static str> {
        ngfxe_desc::connector::find(self.assembled.resolved.board.connectors, connector)
            .and_then(|c| c.option(accessory))
            .map(|a| a.title)
    }

    /// The identity word of the identified accessory `accessory` at the board's connector `connector`, where the
    /// build's own table holds it: the rule a plug command is applied by.
    ///
    /// # Errors
    ///
    /// Why not, as a dropped plug's line ends: no such connector, an accessory it does not take or one that does not
    /// identify itself, an image of no registered build, a build whose table is not read or does not hold the
    /// identity.
    pub fn accessory_identified(&self, connector: &str, accessory: &str) -> Result<u16, &'static str> {
        let r = &self.assembled.resolved;
        crate::accessory::identified(r.board.connectors, r.build, connector, accessory)
    }

    /// The opened image's identity block (product, version, date), as its opener read it, when it carries one.
    #[must_use]
    pub fn image_identity(&self) -> Option<&FwIdent> {
        self.ident.as_ref()
    }

    /// Runs until `budget` of guest time has passed or the run ends. Stops only at the top of a step; a `--snapshot-at`
    /// point on the way is taken ([`Event::Snapshot`] and its `snapshot` line) and the run goes on.
    pub fn run(&mut self, budget: GuestDuration) -> RunStop {
        if let Some(b) = &self.broken {
            return RunStop::Broken(b.clone());
        }
        if self.paused {
            return RunStop::Paused;
        }
        if let Some(e) = &self.ended {
            return RunStop::Ended(e.clone());
        }
        let hz = self.assembled.facts.machine_hz;
        let n = match budget {
            GuestDuration::Steps(n) => n,
            GuestDuration::Micros(us) => u64::try_from(u128::from(us) * u128::from(hz) / 1_000_000).unwrap_or(u64::MAX),
        };
        let until = self.steps().saturating_add(n);
        let stop = loop {
            let stop = self.assembled.machine.run(&mut *self.drivers, until);
            self.after_slice();
            self.note_asleep();
            match stop {
                MachineStop::Point(p) => self.take_point(p.0),
                MachineStop::Rewind => self.capture(),
                other => break other,
            }
        };
        match stop {
            MachineStop::Reached => {
                if self.options.run.interactive && !self.assembled.machine.powered() {
                    RunStop::Off
                } else {
                    RunStop::Budget
                }
            }
            MachineStop::PoweredOff => {
                self.powered_off = true;
                self.finish_run(RunEnd::NothingWakes)
            }
            MachineStop::Ended => {
                let why = self
                    .drivers
                    .end
                    .take()
                    .unwrap_or(RunEnd::Halted(String::from("a driver ended the run")));
                self.finish_run(why)
            }
            MachineStop::ModelStop => {
                let why = self.drivers.end.take().unwrap_or(RunEnd::ModelStop(String::new()));
                self.finish_run(why)
            }
            MachineStop::Halted(_) => self.finish_run(RunEnd::Halted(String::from("the step agent halted"))),
            // a stop another agent (the DSP) raised in the step before this top; only LLE mode runs one
            MachineStop::AgentHalted { agent, exit } => {
                self.finish_run(RunEnd::Halted(format!("agent {} halted ({exit:?})", agent.0)))
            }
            // a node beside the step node stopped; only a joined machine runs one
            MachineStop::NodeHalted { node, exit } => {
                self.finish_run(RunEnd::Halted(format!("node {} halted ({exit:?})", node.0)))
            }
            MachineStop::Broken => {
                let why = String::from(self.assembled.machine.broken().unwrap_or("the machine is broken"));
                self.broken = Some(why.clone());
                RunStop::Broken(why)
            }
            MachineStop::Audit(f) => self.finish_run(RunEnd::ModelStop(format!("{f}"))),
            MachineStop::WrongRun | MachineStop::Point(_) | MachineStop::Rewind => {
                self.finish_run(RunEnd::Halted(format!("the machine stopped: {stop:?}")))
            }
        }
    }

    /// The lights' changes since the last stretch, as one [`Event::Lights`] (none when nothing changed).
    fn light_changes(&mut self) {
        let mut edges = Vec::new();
        self.assembled.machine.light_edges(&mut edges);
        if !edges.is_empty() {
            let changes = edges
                .iter()
                .map(|(_, e)| ngfxe_emu_proto::common::LightChange {
                    step: e.step,
                    light: String::from(e.light),
                    level: e.level,
                })
                .collect();
            self.drivers.events.push(Event::Lights(changes));
        }
    }

    fn finish_run(&mut self, why: RunEnd) -> RunStop {
        self.ended = Some(why.clone());
        RunStop::Ended(why)
    }

    /// After each stretch of the machine: its trace bytes taken, a display's frame copied when the display changed, the
    /// lights' changes reported.
    fn after_slice(&mut self) {
        self.light_changes();
        let mut t = core::mem::take(&mut self.trace);
        let mut l = core::mem::take(&mut self.lst1);
        for n in self.assembled.machine.nodes_mut() {
            let _ = Inspect::drain_trace(n, names::BUS_TRACE, &mut t);
        }
        if self.options.instruments.lstrace.is_some() {
            let before = l.len();
            for n in self.assembled.machine.nodes_mut() {
                if let Some(c) = Inspect::drain_trace(n, names::CORE_TRACE, &mut l) {
                    self.lst1_counts = [c.steps, c.records, c.events];
                }
            }
            if self.lst1_from.is_none() && l.len() > before {
                self.lst1_from = Some(self.options.instruments.lstrace_from.max(self.start_steps));
            }
        }
        self.trace = t;
        self.lst1 = l;
        self.copy_frames(Screen::follow);
        // the live sources: a frame the camera read logged, the next asked for; the phone's listening announced
        if let Some((n, c)) = self.camera_at() {
            self.live
                .camera_look(&self.assembled.machine.nodes()[n], c, &mut self.drivers.events);
        }
        if let Some((n, m)) = self.mic_at() {
            self.live
                .mic_look((&self.assembled.machine.nodes()[n], m), &mut self.drivers.events);
        }
        self.internet_requests();
        self.poc_frames();
        self.mms_sent();
        self.mail_sent();
        self.mailbox();
        self.sync_report();
        self.uploads();
        self.mms_refused();
        self.sound_requests();
        self.relay_asks();
    }

    /// Asks the host for the built-in sounds a loaded or restored machine's state needs and lacks. Answered before its
    /// first step, the machine hears what the unbroken run heard.
    pub(crate) fn sounds_after_load(&mut self) {
        let mut waiting = Vec::new();
        for n in self.assembled.machine.nodes_mut() {
            n.sounds_waiting(&mut waiting);
        }
        self.drivers
            .events
            .extend(waiting.into_iter().map(|sha256| Event::SoundRequest { sha256 }));
    }

    /// The built-in sounds the machine first asked for during the slice, for the host.
    fn sound_requests(&mut self) {
        let mut asked = Vec::new();
        for n in self.assembled.machine.nodes_mut() {
            n.sound_wants(&mut asked);
        }
        self.drivers
            .events
            .extend(asked.into_iter().map(|sha256| Event::SoundRequest { sha256 }));
    }

    /// The camera the live sources feed (the machine's first): its node and its index there.
    pub(crate) fn camera_at(&self) -> Option<(usize, usize)> {
        self.assembled.machine.camera(0).map(|(n, i, _)| (n, i))
    }

    /// The microphone the live sources feed (the machine's first): its node and its index there.
    pub(crate) fn mic_at(&self) -> Option<(usize, usize)> {
        self.assembled.machine.microphone(0).map(|(n, i, _)| (n, i))
    }

    /// The node that answers the network on the board's surface.
    pub(crate) fn network_node(&self) -> Option<usize> {
        self.assembled.surface.answering(SurfaceParts::NETWORK)
    }

    /// The internet port's new requests, for the host (none without `--net internet=host`).
    pub(crate) fn internet_requests(&mut self) {
        let mut asked = Vec::new();
        for n in self.assembled.machine.nodes_mut() {
            n.world().internet_requests(&mut asked);
        }
        for r in asked {
            self.drivers
                .events
                .push(Event::InternetRequest(Box::new(crate::internet::request(&r))));
        }
    }

    /// The relay's asks, for the host (none without `--net relay=on`).
    fn relay_asks(&mut self) {
        let mut asked = Vec::new();
        for n in self.assembled.machine.nodes_mut() {
            n.world().relay_asks(&mut asked);
        }
        for a in asked {
            self.drivers
                .events
                .push(Event::RelayAsk(Box::new(crate::relay::ask(&a))));
        }
    }

    /// The messages the phone sent through the network's MMSC (none without one).
    fn mms_sent(&mut self) {
        let mut sent = Vec::new();
        for n in self.assembled.machine.nodes_mut() {
            n.world().mms_sent(&mut sent);
        }
        self.drivers.events.extend(sent.into_iter().map(crate::mms::sent));
    }

    /// The mails the phone sent through the operator's mail service (none without one).
    fn mail_sent(&mut self) {
        let mut sent = Vec::new();
        for n in self.assembled.machine.nodes_mut() {
            n.world().mail_sent(&mut sent);
        }
        self.drivers.events.extend(sent.into_iter().map(crate::mms::mail_sent));
    }

    /// The phone's mailbox where it changed, for a host that keeps it (nothing for another).
    pub(crate) fn mailbox(&mut self) {
        if !self.options.net.cell.mailbox_on() {
            return;
        }
        for n in self.assembled.machine.nodes_mut() {
            if let Some(m) = n.world().mailbox() {
                self.drivers.events.push(Event::Mailbox(crate::mailbox::held(m)));
            }
        }
    }

    /// A copy of the operator's Sync service, for a computer that synchronises the phone with its entries
    /// ([`Command::SyncBack`]); none without one.
    pub fn sync_service(&mut self) -> Option<SyncService> {
        let mut nodes = self.assembled.machine.nodes_mut().iter_mut();
        nodes.find_map(|n| n.world().sync_service())
    }

    /// The pictures the phone uploads, as far as they came.
    fn uploads(&mut self) {
        let mut all = Vec::new();
        for n in self.assembled.machine.nodes_mut() {
            n.world().uploads(&mut all);
        }
        self.drivers.events.extend(all.into_iter().map(crate::upload::event));
    }

    /// What the operator's Sync service has to tell (nothing without one).
    pub(crate) fn sync_report(&mut self) {
        for n in self.assembled.machine.nodes_mut() {
            if let Some(r) = n.world().sync_report() {
                self.drivers.events.push(Event::Sync(crate::sync::report(r)));
            }
        }
    }

    /// The messages the phone would not take, as it told the network's MMSC (none without one).
    fn mms_refused(&mut self) {
        let mut refused = Vec::new();
        for n in self.assembled.machine.nodes_mut() {
            n.world().mms_refused(&mut refused);
        }
        self.drivers
            .events
            .extend(refused.into_iter().map(|r| Event::MmsRefused {
                id: r.id,
                octets: r.octets,
                unknown: r.unknown,
            }));
    }

    /// The push-to-talk service's frames for the link (none without `--net poc=on`, or before the far side's hello).
    fn poc_frames(&mut self) {
        let mut frames = Vec::new();
        for n in self.assembled.machine.nodes_mut() {
            n.world().poc_frames(&mut frames);
        }
        self.drivers.events.extend(frames.into_iter().map(Event::PocFrame));
    }

    /// Every display's picture taken as `take` does ([`Screen::follow`] or [`Screen::copy`]) through `PhoneIo`'s read side,
    /// with a `FrameReady` for each that changed.
    pub(crate) fn copy_frames(&mut self, take: fn(&mut Screen, &dyn FrameSource) -> bool) {
        for (id, screen) in (0u8..).zip(&mut self.screens) {
            let Some((_, d)) = self.assembled.machine.display(usize::from(id)) else {
                continue;
            };
            if take(screen, d) {
                self.drivers.events.push(Event::FrameReady { display: DisplayId(id) });
            }
        }
    }

    /// Item 2: a `--snapshot-at` point due at this step's top: the file's bytes as an event, then its line, then a
    /// flush.
    fn take_point(&mut self, k: u16) {
        let steps = self.steps();
        let bytes = self.snapshot_bytes();
        let kind = self
            .assembled
            .machine
            .points()
            .get(usize::from(k))
            .and_then(|p| p.event)
            .and_then(|e| {
                self.assembled
                    .machine
                    .step_node()
                    .event_names()
                    .get(usize::from(e))
                    .copied()
            })
            .unwrap_or("step");
        match bytes {
            Ok(b) => {
                self.drivers.events.push(Event::Snapshot(SnapshotTaken {
                    step: steps,
                    cause: SnapshotCause::Point(k),
                    bytes: b,
                }));
                let path = snap_path(self.options.snapshots.out.as_ref().map_or("", |p| p.as_str()), steps);
                let (audio, records) = (sound_samples(&self.assembled), trace_records(&self.assembled));
                self.drivers.say(
                    steps,
                    format!("snapshot  step {steps} -> {path} ({kind})  audio-samples {audio} trace-records {records}"),
                );
                self.drivers.events.push(Event::Flush);
            }
            Err(why) => {
                self.drivers.events.push(line_event(
                    steps,
                    ngfxe_emu_proto::common::Stream::Stderr,
                    format!("ngfxe: snapshot at step {steps}: {why}"),
                ));
                self.exit = ExitKind::SnapshotRefused;
                self.ended = Some(RunEnd::Halted(why));
            }
        }
    }

    /// Item 3: the rewind ring's capture due at this step's top: the whole machine, as the registry saves it, into the
    /// ring. A capture the registry refuses stops the ring with a line rather than being retried every step; the ring
    /// and its watchdog trigger stay.
    fn capture(&mut self) {
        let steps = self.steps();
        let tick = self.tick();
        let Some(rw) = self.drivers.ring.as_deref_mut() else {
            self.assembled.machine.set_rewind_due(None);
            return;
        };
        let m = &mut self.assembled.machine;
        let mut x = ScnSection(self.drivers.scenario.as_deref_mut());
        // the machine is asked first, as the buffer given may be the oldest capture's
        let asked = m.measure(&mut x);
        match asked.and_then(|_| m.save_packed(&mut x, rw.take_buffer())) {
            Ok(buf) => rw.push(buf, steps, tick),
            Err(e) => {
                self.drivers.events.push(line_event(
                    steps,
                    ngfxe_emu_proto::common::Stream::Stderr,
                    format!("ngfxe: --rewind at step {steps}: {} -- the ring stops", e.why),
                ));
                rw.refused();
                rw.set_interval(0, 0);
            }
        }
        let due = rw.next_due();
        self.assembled.machine.set_rewind_due(Some(due));
    }

    /// The step clock's tick (the machine clock's `now`), which a pacer compares with the wall clock. Guest seconds are
    /// ticks over [`Session::machine_hz`].
    #[must_use]
    pub fn tick(&self) -> u64 {
        self.assembled.machine.tick()
    }

    /// What the ring an app gives a phone of more than one node may hold, about ([`Session::fit_rewind`]).
    pub const APP_REWIND_BYTES: u64 = ngfxe_emu_state::rewind::APP_BYTES;

    /// Makes the rewind ring of a machine of more than one node hold about `bytes` at most
    /// ([`ngfxe_emu_state::rewind::Rewind::fit`]): for a host that gives every phone a ring, before the first slice. A
    /// phone of one node keeps the ring it was given whatever its captures take, one started from a snapshot in which
    /// much of its flash has changed too. Nothing without a ring.
    pub fn fit_rewind(&mut self, bytes: u64) {
        if self.assembled.machine.nodes().len() < 2 {
            return;
        }
        let Some(rw) = self.drivers.ring.as_deref_mut() else {
            return;
        };
        rw.fit(bytes);
        self.assembled.machine.set_rewind_due(Some(rw.next_due()));
    }

    /// Whether the phone's machine is one of several nodes, as an application engine beside its modem.
    #[must_use]
    pub fn joined(&self) -> bool {
        self.assembled.machine.nodes().len() > 1
    }

    /// The speed switches the phone's nodes ask the apps to turn on ([`Session::open_app`]), in node order.
    #[must_use]
    pub fn app_speed(&self) -> Vec<&'static str> {
        let nodes = self.assembled.machine.nodes().iter();
        nodes.flat_map(PhoneIo::app_speed_switches).copied().collect()
    }

    /// The speed switches as they were set, at the open and since ([`Session::set_speed`]).
    #[must_use]
    pub fn speed(&self) -> &[(String, bool)] {
        &self.speed
    }

    /// Turns the speed switch `name` on or off on every node that has it, now and again after every load; false where
    /// none has. The machine is the same either way. An application engine's DSP stays on the main thread.
    pub fn set_speed(&mut self, name: &str, on: bool) -> bool {
        let (name, on) = crate::open::at_home(name, on);
        let mut taken = false;
        for n in self.assembled.machine.nodes_mut() {
            taken |= PhoneIo::set_speed(n, name, on);
        }
        if taken {
            self.speed.retain(|(n, _)| n != name);
            self.speed.push((String::from(name), on));
        }
        taken
    }

    /// The rewind ring's end-of-run line (printed after the `--snapshot-out` line unless `--quiet`), with the captures
    /// the frontend wrote (`written`) and a capture time of 0 ms: the session reads no clock. `None` without a ring.
    pub fn rewind_report(&mut self, written: u64) -> Option<String> {
        let rw = self.drivers.ring.as_deref_mut()?;
        let asked = core::mem::replace(&mut rw.n_written, written);
        let line = rw.report(0);
        rw.n_written = asked;
        Some(line)
    }

    /// The rewind ring's newest capture: its number (each has the next one, whatever a load does to the step) and its
    /// step. `None` without a ring.
    #[must_use]
    pub fn newest_capture(&self) -> Option<(u64, u64)> {
        let rw = self.drivers.ring.as_deref()?;
        rw.newest().and_then(|r| rw.slot(r)).map(|s| (s.capture, s.step))
    }

    /// The ring's capture `number` as the snapshot file it is, the ring and the run untouched; `None` once a newer one
    /// took its place.
    #[must_use]
    pub fn capture_file(&self, number: u64) -> Option<Vec<u8>> {
        self.drivers.ring.as_deref()?.file(number)
    }

    /// The whole machine now as a snapshot file, for a host that keeps the moment of its own accord: no event, no line
    /// and no replay record, since nothing of the run depends on it. Between two slices, paused or not.
    ///
    /// # Errors
    /// Why a section would not be saved here (the machine stands inside something no snapshot holds: a little later it
    /// may be taken).
    pub fn capture_now(&mut self) -> Result<Vec<u8>, String> {
        self.snapshot_bytes()
    }

    /// The whole machine as a D4SN file now: the scenario's section included when one runs.
    pub(crate) fn snapshot_bytes(&mut self) -> Result<Vec<u8>, String> {
        let id = self.assembled.id;
        let mut x = ScnSection(self.drivers.scenario.as_deref_mut());
        self.assembled.machine.snapshot_with(id, &mut x).map_err(|e| e.why)
    }

    /// The whole machine now as a D4SN file (byte for byte the file a `--snapshot-at` point or
    /// [`Command::SaveSnapshot`] takes here) and its schema: a row per primitive call of every section's visit, named
    /// as the visit names its field, the scenario's section included when one runs
    /// ([`ngfxe_emu_state::schema::record`]).
    /// `ngfxe snapshot schema` calls it after a zero-step restore.
    ///
    /// # Errors
    ///
    /// A section's refusal to save; a build without the field names (the web module: `ngfxe-emu-core`'s
    /// `schema-names`, which this crate turns on natively).
    pub fn schema(&mut self) -> Result<(Vec<u8>, ngfxe_emu_state::schema::Schema), String> {
        let id = self.assembled.id;
        let mut x = ScnSection(self.drivers.scenario.as_deref_mut());
        self.assembled.machine.schema_with(id, &mut x).map_err(|e| e.why)
    }

    /// Whether the session hands out every live input it logs ([`Event::LiveInput`]): on only when the user asked for a
    /// replay log with its live media (personal data); off by default.
    pub fn keep_live_inputs(&mut self, keep: bool) {
        self.live.keep = keep;
    }

    /// Whether the session hands over each camera picture it would log ([`Event::Supplied`]), so that the frontend makes
    /// the record, away from the machine or not at all; off by default, and without effect while live inputs are kept.
    pub fn hand_over_pictures(&mut self, on: bool) {
        self.live.hand_over = on;
    }

    /// The live camera's and microphone's counters.
    #[must_use]
    pub fn live_status(&self) -> LiveStatus {
        let nodes = self.assembled.machine.nodes();
        self.live.status(
            self.camera_at().map(|(n, c)| (&nodes[n], c)),
            self.mic_at().map(|(n, m)| (&nodes[n], m)),
        )
    }

    /// The pictures the phone's camera has taken since the machine was built, and whether those it gives now have a
    /// photo's size ([`LiveStatus::camera_reads`], [`LiveStatus::camera_large`]).
    #[must_use]
    pub fn camera_pictures(&self) -> (u64, bool) {
        let nodes = self.assembled.machine.nodes();
        self.camera_at().map_or((0, false), |(n, c)| {
            (PhoneIo::camera_reads(&nodes[n], c), PhoneIo::camera_large(&nodes[n], c))
        })
    }

    /// What is in front of the machine's first camera, as its next picture would show it, at `width × height`
    /// (RGB888): a frontend's preview, read only; `None` without a camera.
    #[must_use]
    pub fn camera_preview(&self, width: u16, height: u16) -> Option<Vec<u8>> {
        let (n, c) = self.camera_at()?;
        let mut rgb = alloc::vec![0u8; usize::from(width) * usize::from(height) * 3];
        PhoneIo::camera_preview(
            &self.assembled.machine.nodes()[n],
            c,
            u32::from(width),
            u32::from(height),
            &mut rgb,
        )
        .then_some(rgb)
    }

    /// How the phone's buzzer sounds; `None` for a phone without one whose sound is described
    /// (`ngfxe_desc::Board::buzzer`).
    #[must_use]
    pub fn buzzer_tone(&self) -> Option<BuzzerTone> {
        self.assembled.machine.nodes().iter().find_map(PhoneIo::buzzer_tone)
    }

    /// Makes the phone's buzzer sound as `tone` says, at once, in the middle of a note too; `false`, and nothing
    /// changes, for a phone without one. The host's setting: a new session has the default, and no snapshot and no
    /// replay log holds it.
    pub fn set_buzzer_tone(&mut self, tone: BuzzerTone) -> bool {
        let mut set = false;
        for n in self.assembled.machine.nodes_mut() {
            set |= PhoneIo::set_buzzer_tone(n, tone);
        }
        set
    }

    /// Every event since the last drain, in order.
    pub fn drain_events(&mut self, out: &mut Vec<Event>) {
        out.append(&mut self.drivers.events);
    }

    /// Whether the scripted PC on the FBUS cable (`--fbus-send`, `--fbus-until`, `--fbus-walk`, `--fbus-log`) keeps
    /// the messages it receives from here on, for [`Session::drain_fbus_received`]. Off by default: they are printed
    /// (`FBUS <<`) and counted. Does nothing without a scripted PC.
    pub fn keep_fbus_received(&mut self, keep: bool) {
        if let Some((script, _)) = self.drivers.fbus.as_deref_mut() {
            script.keep = keep;
        }
    }

    /// The messages the scripted PC received from the phone since the last drain, oldest first, while it keeps them
    /// ([`Session::keep_fbus_received`]): each as data, what its `FBUS <<` line prints.
    pub fn drain_fbus_received(&mut self, out: &mut Vec<FbusReceived>) {
        if let Some((script, _)) = self.drivers.fbus.as_deref_mut() {
            out.append(&mut script.received);
        }
    }

    /// The DR4T bytes (`--trace`) written since the last drain, the header first: the frontend appends them to its
    /// file.
    pub fn drain_trace(&mut self, out: &mut Vec<u8>) {
        out.append(&mut self.trace);
    }

    /// Writes the MDI transcript from here on (`ngfxe-mdi`'s `mdit`): every record the DSP takes and posts, the ring
    /// resets, and in LLE mode the DSP's MCU-visible register writes, after a header naming the mode. Call it right
    /// after the open, before the first run, for a file that covers the whole run. An output, not an input: the
    /// options, their identity and the machine are the same either way.
    pub fn record_mdi_transcript(&mut self) {
        let firmware = self.assembled.id.firmware;
        for n in self.assembled.machine.nodes_mut() {
            let _ = Inspect::start_trace(n, names::DSP_TRANSCRIPT, TraceStart::Header { firmware });
        }
    }

    /// The MDI transcript's bytes ([`Session::record_mdi_transcript`]) written since the last drain, the header first:
    /// the frontend appends them to its file. Returns the items written so far (0 without a transcript).
    pub fn drain_mdi_transcript(&mut self, out: &mut Vec<u8>) -> u64 {
        let mut items = 0;
        for n in self.assembled.machine.nodes_mut() {
            items += Inspect::drain_trace(n, names::DSP_TRANSCRIPT, out).map_or(0, |c| c.records);
        }
        items
    }

    /// The LST1 bytes (`--lstrace`) written since the last drain, the header first (nothing before the capture starts).
    pub fn drain_lst1(&mut self, out: &mut Vec<u8>) {
        out.append(&mut self.lst1);
    }

    /// The LST1 capture's counts (`S` steps, data records, events) and the step it started at, for the `lstrace` end
    /// line; `None` before it starts.
    #[must_use]
    pub fn lst1_counts(&self) -> Option<([u64; 3], u64)> {
        self.lst1_from.map(|f| (self.lst1_counts, f))
    }

    /// The displays' frames as last copied at a stop, the main display's first, a clamshell's cover after it.
    #[must_use]
    pub fn frames(&self) -> Vec<Frame<'_>> {
        (0u8..)
            .zip(&self.screens)
            .filter(|(_, screen)| !screen.rgb.is_empty())
            .map(|(id, screen)| Frame {
                display: DisplayId(id),
                width: screen.size.0,
                height: screen.size.1,
                generation: screen.generation,
                rgb: &screen.rgb,
            })
            .collect()
    }

    /// The phone's sound since the last drain (kept for a frontend that plays or writes it: an interactive session,
    /// `--audio-out`), mono at [`AUDIO_RATE`]: a phone in stereo gives the mean of its channels.
    pub fn drain_audio(&mut self, out: &mut Vec<i16>) {
        out.extend(self.drivers.sound.pcm.drain(..));
        self.drivers.sound.side.clear();
    }

    /// The phone's sound since the last drain, as [`Session::drain_audio`] gives it, and into `side` half its left
    /// channel less the right, sample for sample: `mean + side` is the left, `mean - side` the right. A mono phone
    /// adds nothing to `side`.
    pub fn drain_sound(&mut self, mean: &mut Vec<i16>, side: &mut Vec<i16>) {
        mean.extend(self.drivers.sound.pcm.drain(..));
        side.extend(self.drivers.sound.side.drain(..));
    }

    /// Which other version of ngfxe or `--dsp` mode took the snapshot the last [`Command::LoadSnapshot`] refused, where
    /// that is why. `None` after a load that went well or was refused for something else.
    #[must_use]
    pub fn load_taken_by(&self) -> Option<TakenBy> {
        self.load_taken_by
    }

    /// What the identities of the snapshot the last [`Command::LoadSnapshot`] refused say of it: whose it is, or what was
    /// otherwise then. `None` after a load that went well, or where they are this session's or don't read.
    #[must_use]
    pub fn load_apart(&self) -> Option<Apart> {
        self.load_apart
    }

    /// Why a start of this phone from the snapshot whose head is `head` ([`crate::snapshot::HEAD`]) would be refused by
    /// how the phone was made when it was taken, for a phone made with the options `next`: its other `--dsp` mode, or
    /// other settings. `None` where that start goes on. For a snapshot of this very phone from another run, which a load
    /// refuses: a start takes the flash it names, so only the options are compared.
    #[must_use]
    pub fn start_refused_by(&self, next: &SessionOptions, head: &[u8]) -> Option<TakenBy> {
        crate::settings_then::start_refused_by(next, &self.assembled, head)
    }

    /// The session at a glance: the step node's clock and power mode, and the user's surface as the nodes report it
    /// ([`Session::panel`], [`Session::lights`], [`Session::network`]).
    #[must_use]
    pub fn status(&self) -> Status {
        let node = self.assembled.machine.step_node();
        let (steps, tick) = (self.steps(), self.tick());
        let hz = self.assembled.facts.machine_hz.max(1);
        let panel = self.panel();
        let lights = self.lights();
        let lit = |kind| Light::level_of(&lights, kind).is_some_and(|level| level != 0);
        let supply = panel.supply.unwrap_or_default();
        Status {
            steps,
            guest_us: u64::try_from(u128::from(tick) * 1_000_000 / u128::from(hz)).unwrap_or(u64::MAX),
            epoch: self.drivers.epoch,
            power: match node.power_mode() {
                ngfxe_emu_core::PowerMode::On if supply.rails => PowerState::On,
                ngfxe_emu_core::PowerMode::Off => PowerState::Off,
                _ => PowerState::PoweringUp,
            },
            lights: ngfxe_emu_proto::common::Lights {
                display: lit(LightKind::Display),
                keypad: lit(LightKind::Keypad),
            },
            vibra: panel.vibra.is_some_and(|v| v.on),
            battery: BatteryStatus::default(),
            plugs: Plugs {
                charger: supply.charger,
                headset: panel.headset.is_some_and(|h| h.present),
                usb: panel.usb == Some(true),
                sim: panel.sim == Some(crate::surface::SimHolder::In),
            },
            network: NetworkStatus {
                cell: self.options.net.cell.on,
                registered: self.network().is_some_and(|n| n.registered),
                gprs: self.options.net.cell.gprs,
            },
            call: CallState::Idle,
            paused: self.paused,
            broken: self.broken.clone(),
        }
    }

    /// Key-ups the session dropped for keys it did not hold.
    #[must_use]
    pub fn dropped_key_ups(&self) -> u64 {
        self.dropped_ups
    }

    /// The replay log's header: the canonical options, the start media's and host blobs' SHA-256s, the RTC used.
    #[must_use]
    pub fn replay_header(&self) -> ReplayHeader {
        (*self.header).clone()
    }

    /// The run's exit, as it stands so far.
    #[must_use]
    pub fn exit(&self) -> ExitKind {
        self.exit
    }

    /// The step the `--snapshot-out` snapshot was taken at, once [`Session::end`] took it.
    #[must_use]
    pub fn end_snapshot_step(&self) -> Option<u64> {
        self.end_snapshot_step
    }

    /// The RTC's backup domain now, from the first node that keeps an RTC (`PhoneIo::rtc`: the power chip): what a
    /// kept phone saves beside its media ([`Finish::rtc`]).
    #[must_use]
    pub fn rtc(&self) -> ngfxe_emu_proto::common::RtcState {
        let r = self
            .assembled
            .machine
            .nodes()
            .iter()
            .find_map(PhoneIo::rtc)
            .unwrap_or_default();
        ngfxe_emu_proto::common::RtcState {
            seconds: r.seconds,
            mar: r.mar,
            har: r.har,
            cal: r.cal,
        }
    }

    /// A number that is another after each change of the memory card, from the first node whose slot has one
    /// (`PhoneIo::memory_card_changes`): while it stays, the card's file is what it was. `None` with the slot empty.
    #[must_use]
    pub fn memory_card_changes(&self) -> Option<u64> {
        let nodes = self.assembled.machine.nodes();
        nodes.iter().find_map(PhoneIo::memory_card_changes)
    }

    /// The memory card now, whose file a kept phone has beside its die ([`crate::open::media::MMC`]). `None` with the slot
    /// empty.
    #[must_use]
    pub fn memory_card(&self) -> Option<ngfxe_card::Image> {
        self.assembled.machine.nodes().iter().find_map(PhoneIo::memory_card)
    }

    /// A number that is another after each change of the DiskOnChip, from the first node that has one
    /// (`PhoneIo::disk_changes`): while it stays, the chip's file is what it was. `None` on a phone without one.
    #[must_use]
    pub fn disk_changes(&self) -> Option<u64> {
        self.assembled.machine.nodes().iter().find_map(PhoneIo::disk_changes)
    }

    /// The DiskOnChip now, whose file a kept phone has beside its die (`ngfxe_card::disk`). `None` on a phone without one.
    #[must_use]
    pub fn disk(&self) -> Option<ngfxe_card::disk::Disk> {
        self.assembled.machine.nodes().iter().find_map(PhoneIo::disk)
    }

    /// What is on the SIM card now, from the first node whose holder has one (`PhoneIo::sim_card`): what a kept phone
    /// saves beside its die ([`crate::open::media::SIM`]). `None` with the holder empty.
    #[must_use]
    pub fn sim_card(&self) -> Option<Vec<u8>> {
        self.assembled.machine.nodes().iter().find_map(PhoneIo::sim_card)
    }

    /// What a finished session leaves: the die as the guest left it, the RTC's backup domain, the SIM card where
    /// something was put on it, the report, the exit.
    /// Runs the end of the run first when [`Session::end`] has not (its events are then dropped).
    #[must_use]
    pub fn finish(mut self) -> Finish {
        if !self.ended_run {
            self.end();
        }
        let broken = self.broken.clone();
        Finish {
            media: if broken.is_some() {
                Vec::new()
            } else {
                // a handle to each, read on demand once the machine is gone (a medium that cannot be read is left out);
                // a DiskOnChip's as its file, which begins with the chip as the phone was made with it
                let disk = || -> Option<io::MediaHandle> {
                    let file = self.disk()?.to_file();
                    Some(alloc::sync::Arc::new(ngfxe_bytes::Memory::new(file)))
                };
                self.media()
                    .into_iter()
                    .filter_map(|(slot, m)| {
                        let handle = if m.made().is_some() { disk() } else { m.to_handle().ok() };
                        Some((slot, handle?))
                    })
                    .collect()
            },
            rtc: broken.is_none().then(|| self.rtc()),
            sim: self
                .sim_card()
                .filter(|c| broken.is_none() && self.sim_made.as_ref() != Some(c)),
            card: self.memory_card().filter(|_| broken.is_none()).map(|c| c.to_file()),
            report: self.report,
            exit: self.exit,
            broken,
        }
    }
}

/// A report section's lines, on stdout.
pub(crate) fn section(name: &str, lines: Vec<String>) -> ReportSection {
    ReportSection {
        name: String::from(name),
        lines: lines.into_iter().map(Line::out).collect(),
        values: Vec::new(),
    }
}

/// A part of the nodes' report (`PhoneIo::report`), every node's in the machine's order, as the protocol's sections:
/// the lines on stdout, the values as named.
pub(crate) fn node_report(a: &mut Assembled, ask: &io::ReportAsk<'_>) -> Vec<ReportSection> {
    let mut sections = Vec::new();
    for n in a.machine.nodes_mut() {
        n.report(ask, &mut sections);
    }
    sections
        .into_iter()
        .map(|s| ReportSection {
            name: String::from(s.name),
            lines: s.lines.into_iter().map(Line::out).collect(),
            values: s
                .values
                .into_iter()
                .map(|(k, v)| {
                    let v = match v {
                        io::ReportValue::Bool(b) => ReportValue::Bool(b),
                        io::ReportValue::U64(x) => ReportValue::U64(x),
                        io::ReportValue::Text(t) => ReportValue::Text(t),
                    };
                    (k, v)
                })
                .collect(),
        })
        .collect()
}

/// A part of the nodes' report as its lines alone, in order, for the session to print among its own.
pub(crate) fn node_lines(a: &mut Assembled, ask: &io::ReportAsk<'_>) -> Vec<String> {
    node_report(a, ask)
        .into_iter()
        .flat_map(|s| s.lines.into_iter().map(|l| l.text))
        .collect()
}

/// The samples the nodes' sound streams have rendered (the `snapshot` and `restored` lines' `audio-samples`).
pub(crate) fn sound_samples(a: &Assembled) -> u64 {
    a.machine
        .nodes()
        .iter()
        .map(|n| (0..n.sounds()).map(|s| n.sound_samples(s)).sum::<u64>())
        .sum()
}

/// The bus trace's records the nodes wrote (the `snapshot` and `restored` lines' `trace-records`).
pub(crate) fn trace_records(a: &Assembled) -> u64 {
    a.machine
        .nodes()
        .iter()
        .filter_map(|n| Inspect::trace_counts(n, names::BUS_TRACE))
        .map(|c| c.records)
        .sum()
}
