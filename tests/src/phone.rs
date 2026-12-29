// SPDX-License-Identifier: MPL-2.0

//! A phone in a session, as an app holds it: the firmware trials' hand on its keys and eye on its screen, for every
//! family whose phones run an operating system of their own (the WD2 phones, [`wd2::phone`](crate::wd2::phone), and the
//! phones with an application engine, [`omap1`](crate::omap1)). What a family's phones start from is its [`Made`]; what
//! their screens show is the family's.

use std::ops::Range;

use ngfxe_digest::sha256_hex;
use ngfxe_emu_proto::api::{Command, Event};
use ngfxe_emu_proto::common::{DisplayId, HostPath, LinkId, MediaSlot, RtcState};
use ngfxe_emu_proto::options::{DspChoice, ImageSource, Internet, NetTime, PdchCoding, SessionOptions};
use ngfxe_emu_proto::payload::PowerKind;
use ngfxe_emu_session::open::media::SIM;
use ngfxe_emu_session::{GuestDuration, RunStop, Session, SessionInputs};
use ngfxe_host::sounds::Sounds;
use ngfxe_hostlink::frontend::{guest_of, inputs};
use ngfxe_hostlink::links::pump_steps;
use ngfxe_testkit::trial::Failed;

use crate::dialup::way::Caller;
use crate::fail;
use crate::session::Frontend;
use crate::soak::{SECOND, secs};
use crate::wd2::pc::Computer;

/// Steps a slice runs at most before the trial looks at the session's events.
const SLICE: u64 = 4_000_000;
/// Steps between two looks at the screen while the trial waits for one.
pub const LOOK: u64 = SECOND / 20;
/// How long a screen stands unchanged before the trial takes it as drawn.
pub const STILL: u64 = SECOND / 2;
/// How long a key is held.
pub const HOLD: u64 = SECOND / 10;
/// How long the trial waits for each of S60's questions, and for the network to have a WD2 phone \[C:run: 16 s after
/// power-on\].
pub const ASKED_BY: u64 = 60 * SECOND;
/// A network that sends no time (`--net time=off`): the phone goes by its own clock.
pub const NO_TIME: NetTime = NetTime {
    on: false,
    clock: None,
    zone_q: 0,
    dst: 0,
};
/// A network whose clock is at nine in the morning on 1 January 2026, UTC, as the phone starts: the day's first hours are
/// over, midnight is far, and the clock of twelve hours offers an alarm's time as one of the morning.
pub const MORNING: NetTime = NetTime {
    on: true,
    clock: Some(1_767_258_000),
    zone_q: 0,
    dst: 0,
};
/// The seed of a caller's infrared addresses.
const CALLER: u64 = 1856;
/// The factory's SIM card, as `--sim` spells it: the built-in test card, no PIN asked.
pub const MINI: &str = "mini";

/// What a family's phone starts from, beside its die and what a trial asks ([`Start`]).
#[derive(Clone, Debug)]
pub struct Made {
    /// How long the start holds the power key, in steps; none: as the board's keypad says.
    pub power_hold: Option<u64>,
    /// How its DSP runs.
    pub dsp: DspChoice,
    /// The slot of its memory card.
    pub card: &'static str,
    /// The medium beside its die: the slot and the file.
    pub disk: Option<(&'static str, Vec<u8>)>,
}

/// What a phone starts with, beside its die.
#[derive(Clone, Debug, Default)]
pub struct Start {
    /// The machine to go on from.
    pub snapshot: Option<Vec<u8>>,
    /// Every speed switch off; otherwise on, as in an app.
    pub plain: bool,
    /// A kept phone's clock (`--rtc`), as an app gives it.
    pub clock: Option<RtcState>,
    /// The file of the memory card in its slot.
    pub card: Option<Vec<u8>>,
    /// The battery's charge in percent (`--battery`), as an app's Configuration gives it; none: always full.
    pub battery: Option<&'static str>,
    /// The full SIM card, as an app gives a phone, with what a kept phone's file has on it; otherwise the factory's.
    pub sim: Option<Vec<u8>>,
    /// Who calls is heard: the far end's sound is given when the machine asks for it, and no other (the microphone's own
    /// phrase would come back in the earpiece).
    pub heard: bool,
    /// With `heard`, the microphone hears its own phrase too.
    pub speaks: bool,
    /// The operator's GPRS with its own internet, in the coding scheme the apps give the phone, without the message that
    /// brings the operator's settings: its note would stand over the idle screen.
    pub packet_data: bool,
    /// The network answers the phone's service codes and menus, and brings it what others ask of it
    /// (`--net services=on`).
    pub services: bool,
    /// The network's time (`--net time=`, `clock=`).
    pub time: NetTime,
}

/// A line the trials follow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    /// The machine's `power` and `reset` lines.
    Power(PowerKind, String),
    /// The cellular software's own words, its `MTC:` messages.
    Software(String),
    /// The network's.
    Net(String),
    /// The DSP's core: its bus errors, and its stop.
    Dsp(String),
}

/// A phone in a session, with what it said of its power and its start.
pub struct Phone {
    /// The session.
    pub f: Frontend,
    /// What was said, each with its step.
    pub said: Vec<(u64, Said)>,
    /// The computer beside it ([`Phone::meets`]).
    pub pc: Option<Box<Computer>>,
    /// The PC that dials up through its modem, in the computer's place ([`Phone::is_dialled`]).
    pub caller: Option<Box<Caller>>,
    /// What it sent the computer since the last slice.
    air: Vec<u8>,
    /// The far end's sounds.
    sounds: Option<Sounds>,
    /// The microphone's too.
    speaks: bool,
}

/// The session `what` on `die`, the built-in SIM card in and the default cell on the air.
fn session(what: &str, die: Vec<u8>, start: Start, made: Made) -> Result<Session, Failed> {
    let mut o = SessionOptions::default();
    o.media.image = Some(ImageSource::Flash(HostPath(String::from("final.nor"))));
    // off, it waits for its keys as in an app
    o.run.interactive = true;
    o.machine.power_hold = made.power_hold;
    o.machine.dsp = made.dsp;
    o.sim.spec = String::from(if start.sim.is_some() { "full" } else { MINI });
    o.snapshots.restore = start.snapshot.is_some().then(|| HostPath(String::from("idle.snap")));
    o.battery.cell = start.battery.map(String::from);
    o.rtc.file = start.clock.is_some().then(|| HostPath(String::from("rtc.txt")));
    o.net.cell.services = start.services;
    o.net.cell.time = start.time;
    if start.packet_data {
        o.net.cell.gprs = true;
        o.net.cell.internet = Internet::Operator;
        o.net.cell.settings = false;
        o.net.cell.air.cs = PdchCoding::Cs4;
    }
    let inputs = SessionInputs {
        image: Some(Ok(die)),
        restore: start.snapshot.map(Ok),
        rtc: start.clock.map(|c| Ok(Some(c))),
        media: [(made.card, start.card), (SIM, start.sim)]
            .into_iter()
            .chain(made.disk.map(|(slot, file)| (slot, Some(file))))
            .filter_map(|(slot, file)| Some((MediaSlot(String::from(slot)), Ok(file?))))
            .collect(),
        sounds: start.heard,
        ..SessionInputs::default()
    };
    // the speed switches as an app sets them, or none: the node starts with them off
    let opened = if start.plain {
        Session::open(o, inputs)
    } else {
        Session::open_app(o, inputs)
    };
    opened.map_err(|e| fail(format!("{what}: the session: {:?}", e.lines)))
}

impl Phone {
    /// The session `what` on `die`, a family's phone as `made` says, the built-in SIM card in and the default cell on
    /// the air.
    ///
    /// # Errors
    ///
    /// It does not open.
    pub fn open_made(what: &str, die: Vec<u8>, start: Start, made: Made) -> Result<Phone, Failed> {
        let sounds = start
            .heard
            .then(|| Sounds::find(None).ok_or_else(|| fail("no built-in sounds' folder")));
        let (sounds, speaks) = (sounds.transpose()?, start.speaks);
        let s = session(what, die, start, made)?;
        let mut p = Phone {
            f: Frontend::new(what, s),
            said: Vec::new(),
            pc: None,
            caller: None,
            air: Vec::new(),
            sounds,
            speaks,
        };
        p.take();
        Ok(p)
    }

    /// The step.
    #[must_use]
    pub fn at(&self) -> u64 {
        self.f.s.steps()
    }

    /// Takes the session's events.
    fn take(&mut self) {
        let (said, air, mut asked) = (&mut self.said, &mut self.air, Vec::new());
        self.f.drain_with(|e| match e {
            Event::LinkBytes {
                link: LinkId::IR | LinkId::BT | LinkId::USB,
                to_phone: false,
                bytes,
                ..
            } => air.extend(bytes),
            Event::Power(p) => said.push((p.step, Said::Power(p.kind, p.line.text.clone()))),
            Event::Osmo(o) if o.line.text.contains("\"MTC:") => {
                said.push((o.step, Said::Software(o.line.text.clone())));
            }
            Event::Net(n) => said.push((n.step, Said::Net(n.line.text.clone()))),
            Event::Diagnostic(d) if d.line.text.starts_with("lead3     dsp ") => {
                said.push((d.step, Said::Dsp(d.line.text.clone())));
            }
            Event::SoundRequest { sha256 } => asked.push(*sha256),
            _ => {}
        });
        let Some(sounds) = &mut self.sounds else { return };
        for sha256 in asked {
            if (self.speaks || matches!(ngfxe_sounds::find(&sha256), Some(ngfxe_sounds::Want::Frames { .. })))
                && let Ok(d) = sounds.answer(&sha256)
            {
                let a = inputs::sound_answer(sha256, d);
                self.f.s.command(Command::SoundAnswer(Box::new(a)));
            }
        }
    }

    /// A computer comes beside it, and stays: while the phone runs, so does the computer.
    pub fn meets(&mut self, pc: Computer) {
        self.pc = Some(Box::new(pc));
        self.join();
    }

    /// Opens the computer's link once the phone can be met on it, as the apps do.
    fn join(&mut self) {
        let Some(link) = self.pc.as_deref().map(Computer::link) else {
            return;
        };
        if !self.f.s.link_open(link) && self.f.s.link_live(link) {
            self.give(Command::OpenLink { link });
        }
    }

    /// A PC in front of its infrared begins a call through its modem.
    pub fn is_dialled(&mut self) {
        self.dials(Caller::by_infrared(guest_of(&self.f.s), CALLER));
    }

    /// A PC on its USB cable begins a call through its modem.
    pub fn is_dialled_by_usb(&mut self) {
        self.dials(Caller::by_usb(guest_of(&self.f.s)));
    }

    /// `caller` begins its call.
    fn dials(&mut self, caller: Caller) {
        self.give(Command::OpenLink { link: caller.link });
        self.caller = Some(Box::new(caller));
    }

    /// The bytes between it and the computer.
    fn cross(&mut self) {
        self.join();
        let (now, heard) = (guest_of(&self.f.s), std::mem::take(&mut self.air));
        let (link, bytes) = match (&mut self.caller, &mut self.pc) {
            (Some(caller), _) => (caller.link, caller.meet(now, &heard)),
            (None, Some(pc)) => (pc.link(), pc.meet(now, &heard)),
            (None, None) => return,
        };
        if !bytes.is_empty() {
            self.give(Command::LinkBytes { link, bytes });
        }
    }

    /// Gives the session `c`.
    pub fn give(&mut self, c: Command) {
        self.f.s.command(c);
        self.take();
    }

    /// Runs to step `to`, on or off.
    ///
    /// # Errors
    ///
    /// The session stops for anything else.
    pub fn run_to(&mut self, to: u64) -> Result<(), Failed> {
        while self.at() < to {
            let slice = if self.pc.is_some() || self.caller.is_some() {
                pump_steps(self.f.s.machine_hz())
            } else {
                SLICE
            };
            let stop = self.f.s.run(GuestDuration::Steps((to - self.at()).min(slice)));
            self.take();
            self.cross();
            if !matches!(stop, RunStop::Budget | RunStop::Off) {
                return Err(fail(format!(
                    "{}: step {}: the session stopped: {stop:?}",
                    self.f.test,
                    self.at()
                )));
            }
        }
        Ok(())
    }

    /// Runs `steps` on.
    ///
    /// # Errors
    ///
    /// As [`Phone::run_to`]'s.
    pub fn on(&mut self, steps: u64) -> Result<(), Failed> {
        self.run_to(self.at() + steps)
    }

    /// The key `name`, down or up.
    pub fn key(&mut self, name: &str, down: bool) {
        let key = self.f.key(name);
        self.give(Command::Key { key, down });
    }

    /// Presses `name` for `hold` steps.
    ///
    /// # Errors
    ///
    /// As [`Phone::run_to`]'s.
    pub fn press(&mut self, name: &str, hold: u64) -> Result<(), Failed> {
        self.key(name, true);
        self.on(hold)?;
        self.key(name, false);
        Ok(())
    }

    /// The SHA-256 of the display's `rows`.
    #[must_use]
    pub fn rows(&self, rows: Range<usize>) -> String {
        self.f.s.frames().first().map_or_else(String::new, |f| {
            let row = f.rgb.len() / f.height as usize;
            sha256_hex(&f.rgb[rows.start * row..rows.end * row]).to_string()
        })
    }

    /// The main display's picture as RGB888, `columns` of its `rows`, row after row.
    #[must_use]
    pub fn part(&self, columns: Range<usize>, rows: Range<usize>) -> Vec<u8> {
        self.part_of(DisplayId(0), columns, rows)
    }

    /// The picture of `display` as RGB888, `columns` of its `rows`, row after row; empty where it shows none yet.
    #[must_use]
    pub fn part_of(&self, display: DisplayId, columns: Range<usize>, rows: Range<usize>) -> Vec<u8> {
        self.f
            .s
            .frames()
            .iter()
            .find(|f| f.display == display)
            .map_or_else(Vec::new, |f| {
                let row = f.rgb.len() / f.height as usize;
                let of = |y: usize| y * row + columns.start * 3..y * row + columns.end * 3;
                rows.flat_map(|y| f.rgb[of(y)].iter().copied()).collect()
            })
    }

    /// Runs until `is` holds, for at most `within` steps from now, a look every 50 ms; `what` names what is awaited.
    ///
    /// # Errors
    ///
    /// It does not come, and what stands there.
    pub fn until(&mut self, what: &str, within: u64, mut is: impl FnMut(&Phone) -> bool) -> Result<(), Failed> {
        let by = self.at() + within;
        while !is(self) {
            if self.at() >= by {
                let high = self.f.s.frames().first().map_or(0, |f| usize::from(f.height));
                return Err(fail(format!(
                    "{}: by step {by} ({}), not {what}: the display's sha256 is {}, its last 18 rows' {}, the last \
                     lines {:?}, the computer's {:?}",
                    self.f.test,
                    secs(by),
                    self.rows(0..high),
                    self.rows(high.saturating_sub(18)..high),
                    self.said.iter().rev().take(4).collect::<Vec<_>>(),
                    self.pc
                        .iter()
                        .flat_map(|pc| pc.said.iter().rev().take(6))
                        .collect::<Vec<_>>()
                )));
            }
            self.on(LOOK)?;
        }
        Ok(())
    }

    /// Runs until `rows` of the display are the picture `sha256` and have stood for half a second.
    ///
    /// # Errors
    ///
    /// As [`Phone::until`]'s.
    pub fn until_drawn(&mut self, what: &str, within: u64, rows: Range<usize>, sha256: &str) -> Result<(), Failed> {
        let mut stood = 0;
        self.until(what, within, |p| {
            stood = if p.rows(rows.clone()) == sha256 {
                stood + LOOK
            } else {
                0
            };
            stood > STILL
        })
    }

    /// Runs until the network has the phone.
    ///
    /// # Errors
    ///
    /// As [`Phone::until`]'s.
    pub fn registers(&mut self) -> Result<(), Failed> {
        self.until("the network's", ASKED_BY, |p| p.f.s.status().network.registered)
    }

    /// Whether a line `is` was said from step `from` on.
    pub fn heard(&self, from: u64, is: impl Fn(&Said) -> bool) -> bool {
        self.said.iter().any(|(step, s)| *step >= from && is(s))
    }

    /// The power and reset lines from step `from` on.
    #[must_use]
    pub fn power(&self, from: u64) -> Vec<(PowerKind, &str)> {
        let all = self.said.iter().filter(|(step, _)| *step >= from);
        all.filter_map(|(_, s)| match s {
            Said::Power(kind, line) => Some((*kind, line.as_str())),
            _ => None,
        })
        .collect()
    }

    /// The whole machine now.
    ///
    /// # Errors
    ///
    /// No snapshot came.
    pub fn save(&mut self) -> Result<Vec<u8>, Failed> {
        self.f.saves.clear();
        self.give(Command::SaveSnapshot);
        let saved = self.f.saves.pop();
        saved.map(|(_, b)| b).ok_or_else(|| fail("no snapshot"))
    }
}
