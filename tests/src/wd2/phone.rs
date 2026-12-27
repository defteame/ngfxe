// SPDX-License-Identifier: MPL-2.0

//! A WD2 phone in a session, as an app holds it: the firmware trials' hand on its keys and eye on its screen
//! (`wd2_battery`, `wd2_clock`, `wd2_infrared`, `wd2_bluetooth`, `wd2_headset`, `wd2_modem`, `wd2_mrouter`,
//! `wd2_restart`, `wd2_panel`), and what every trial that looks at the screen asks of the panel at its end
//! ([`panel_took_all`]).

use std::ops::Range;

use ngfxe_assembly::any::AnyNode;
use ngfxe_digest::sha256_hex;
use ngfxe_emu_factory::procedure::dct4_wd2;
use ngfxe_emu_proto::api::{Command, Event};
use ngfxe_emu_proto::common::{HostPath, LinkId, MediaSlot, RtcState};
use ngfxe_emu_proto::options::{ImageSource, Internet, NetTime, PdchCoding, SessionOptions};
use ngfxe_emu_proto::payload::PowerKind;
use ngfxe_emu_session::open::media::SIM;
use ngfxe_emu_session::{GuestDuration, RunStop, Session, SessionInputs};
use ngfxe_host::sounds::Sounds;
use ngfxe_hostlink::frontend::{guest_of, inputs};
use ngfxe_hostlink::links::pump_steps;
use ngfxe_node_wd2::Wd2Node;
use ngfxe_node_wd2::panel::PanelOnDif;
use ngfxe_testkit::trial::{Checks, Failed, say};

use super::pc::Computer;
use super::{ASKED_SHA256, PHONES, SCREEN, SCREEN_BUFFERS};
use crate::dialup::way::Caller;
use crate::fail;
use crate::session::Frontend;
use crate::soak::{SECOND, secs};

/// Steps a slice runs at most before the trial looks at the session's events.
const SLICE: u64 = 4_000_000;
/// Steps between two looks at the screen while the trial waits for one.
const LOOK: u64 = SECOND / 20;
/// How long a screen stands unchanged before the trial takes it as drawn.
const STILL: u64 = SECOND / 2;
/// How long a key is held.
pub const HOLD: u64 = SECOND / 10;
/// How long S60 takes at most to draw a view after a key, a program's start included.
const DRAWN_BY: u64 = 20 * SECOND;
/// How long the trial waits for each of S60's questions, and for the network to have the phone \[C:run: 16 s after
/// power-on\].
pub const ASKED_BY: u64 = 60 * SECOND;
/// How long the trial waits for the idle screen from the start \[C:run: it stands by 25 s\], and how long that stands
/// before a key: S60 draws a view in parts, and a key before it stands is lost.
const IDLE: [u64; 2] = [60 * SECOND, 2 * SECOND];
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
/// How long the power key is held at most to switch the phone off \[C:run: about 2.4 s\].
const OFF_BY: u64 = 6 * SECOND;
/// How long the Bluetooth view is read before On, clear of the timer that can keep a 7610's Bluetooth off: one that runs
/// out at the kernel's next tick keeps the processor awake, and the chip's ready message can then meet the known fault.
/// The memory card driver's comes every 65 ticks from the trial's first key on; this is the middle of its third turn.
const READ: u64 = 5 * SECOND / 2;
/// The seed of a caller's infrared addresses.
const CALLER: u64 = 1856;
/// The soft keys' rows of the display.
pub const SOFT_KEYS: Range<usize> = 190..208;
/// The kernel's time at its virtual addresses, the same in both phones' kernels \[C:fw\]: its base in microseconds since
/// the year 0, and the ticks counted since, 64 bits each.
const TIME: (u32, u32) = (0x8000_17EC, 0x8000_0508);
/// The kernel's tick in microseconds.
const TICK_US: u64 = 15_625;
/// When the phone's time is over its first minute, in steps from power-on, with room: it is set by 32 s \[C:run\], and
/// its chip's clock is loaded with it, whole minutes alone, at the minute after.
pub const MINUTE_OVER: u64 = 100 * SECOND;

/// What S60 writes over the soft keys, by the SHA-256 of their rows ([`SOFT_KEYS`]).
pub struct Soft {
    /// "Camera", "Go to": the idle screen. No clock, date or sign changes these rows.
    pub idle: &'static str,
    /// "OK", "Cancel": a line to enter stands there.
    pub ok: &'static str,
    /// "Cancel" alone: nothing is entered in it yet.
    pub empty: &'static str,
    /// "Yes", "No": a question.
    pub yes: &'static str,
    /// "Show", "Exit": a new message.
    pub show: &'static str,
    /// "Stop": it searches for Bluetooth devices.
    pub stop: &'static str,
    /// "Select", "Cancel": that search is over and devices stand in the list.
    pub found: &'static str,
}

/// Each of [`PHONES`]' soft keys.
pub const SOFT: [Soft; 2] = [
    Soft {
        idle: "4320ec875147fa5059df589ede3d40f11d6a34664340c67836be6377af785710",
        ok: "ae532c7325a28bd87c741be4fb1cd174c0d414156cf5012c7eb8c0e0b8be3f23",
        empty: "07258feb407e0604060d731588dd259b99f980038f2dc7a27c5b9c7f5be67768",
        yes: "f0d1e601cd527995877c472ce03a15d0615fa024b72e1a73660600e55d726f97",
        show: "cc5a3e506432439c1d5779e23f6cfc49905e4334336aede1bbef70f6c41956d9",
        stop: "22f56700ab42856a96853af65f056c322eadff5b045bd6eba0462dc0fecd0684",
        found: "1000711e78347dc23249a549487f5ebf8b96b96b492061cb9b98a61659bd5ed1",
    },
    Soft {
        idle: "63922e2016e923a238aee48eca43b1bf8e2694d7a35a1fbdce5f5a0caa7bca7c",
        ok: "06ae91cca0f705ac2f466475b3036be83b22aed57df56f772c018aa987bb1b00",
        empty: "b544a9f9a7e675ddc2543a1bf311ef6f6fe6a7b7cc8139ea193aa22d959e16c5",
        yes: "b8d76cfb2232548675db3804d091087f788cb93ccdce4d56da7d58b523fb71d5",
        show: "9840c72d8a23a954ce07dc8b89a75cc6d1cabd649f6cf55e58bc30f99c8ca53f",
        stop: "1857ad1c35e9f0e22214586055d5469a34c1b9dd8418c24d9b38d3078e19d75f",
        found: "bc82b257e4945dda9e5daa88efeaf6ddfe9c6bf648c2058ad13416ba4cd23f37",
    },
];
/// The keys from the idle screen to each of [`PHONES`]' *Bluetooth*, in *Connect.*
const TO_BLUETOOTH: [&str; 2] = [
    "menu down down down down down right right select",
    "menu down down down down right right select",
];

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

/// `build`'s place in [`PHONES`].
///
/// # Errors
///
/// It is none of them.
pub fn place(build: &str) -> Result<usize, Failed> {
    PHONES
        .iter()
        .position(|&(b, _)| b == build)
        .ok_or_else(|| fail("no such phone"))
}

/// The WD2 node `s` holds.
fn node(s: &Session) -> Result<&Wd2Node, Failed> {
    match s.assembled().machine.nodes().first() {
        Some(AnyNode::Wd2(n)) => Ok(n.as_ref()),
        _ => Err(fail("the session's machine holds no WD2 node")),
    }
}

/// The panel of `s`'s phone, with its transport.
///
/// # Errors
///
/// The session's machine is no WD2 phone.
pub fn panel(s: &Session) -> Result<&PanelOnDif, Failed> {
    Ok(&node(s)?.fab().devs().panel)
}

/// The panel of `s`'s phone took all it was sent: every command known, every pixel drawn, every operand in its place,
/// no read without an answer, no chunk cut short. A part the panel leaves out shows on the screen or not; its counts
/// show it always, so every trial that looks at the screen ends with this.
///
/// # Errors
///
/// It left something out, or the session's machine is no WD2 phone.
pub fn panel_took_all(c: &mut Checks, s: &Session) -> Result<(), Failed> {
    let p = panel(s)?;
    let l = &p.lcd;
    c.ok(
        &format!(
            "the panel took all it was sent: {} pixels drawn, {} dropped; {} commands unknown; {} operands past their \
             command's count or before any; {} reads without an answer; {} chunks cut",
            l.n_pixels,
            l.n_pixels_dropped,
            l.n_unknown_cmds,
            l.n_param_overrun + l.n_orphan_params,
            l.n_starved_reads,
            p.bus.n_cut
        ),
        l.n_pixels != 0
            && (
                l.n_pixels_dropped,
                l.n_unknown_cmds,
                l.n_param_overrun,
                l.n_orphan_params,
            ) == (0, 0, 0, 0)
            && (l.n_starved_reads, p.bus.n_cut) == (0, 0),
    )
}

/// Whether the phone of `s`, the `at`-th of [`PHONES`], shows its idle screen ([`Soft::idle`]).
#[must_use]
pub fn idles(s: &Session, at: usize) -> bool {
    s.frames().first().is_some_and(|f| {
        let row = f.rgb.len() / usize::from(f.height);
        sha256_hex(&f.rgb[SOFT_KEYS.start * row..SOFT_KEYS.end * row]) == SOFT[at].idle
    })
}

/// Runs a phone from its start to its idle screen, which comes by itself ([`IDLE`]): `on` runs it so many steps and
/// says whether that stands ([`idles`]).
///
/// # Errors
///
/// `on`'s, or it does not come.
pub fn to_idle(mut on: impl FnMut(u64) -> Result<bool, Failed>) -> Result<(), Failed> {
    let ([by, stands], mut ran, mut stood) = (IDLE, 0, 0);
    while stood < stands {
        if ran >= by {
            return Err(fail(format!("the idle screen does not stand after {}", secs(by))));
        }
        stood = if on(LOOK)? { stood + LOOK } else { 0 };
        ran += LOOK;
    }
    Ok(())
}

/// S60's frame buffer in `s`'s phone, `build`'s, a halfword a pixel.
///
/// # Errors
///
/// It lies off the SDRAM, or the session's machine is no WD2 phone of [`PHONES`].
pub fn s60_frame_buffer(s: &Session, build: &str) -> Result<Vec<u16>, Failed> {
    let (cols, rows) = SCREEN;
    let b = node(s)?
        .fab()
        .peek(SCREEN_BUFFERS[place(build)?], u32::from(cols) * u32::from(rows) * 2)
        .ok_or_else(|| fail("S60's frame buffer lies off the SDRAM"))?;
    Ok(b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect())
}

/// The session `what` on `die`, the built-in SIM card in and the default cell on the air.
fn session(what: &str, die: Vec<u8>, start: Start) -> Result<Session, Failed> {
    let mut o = SessionOptions::default();
    o.media.image = Some(ImageSource::Flash(HostPath(String::from("final.nor"))));
    // off, it waits for its keys as in an app
    o.run.interactive = true;
    o.machine.power_hold = Some(dct4_wd2::POWER_PRESS);
    o.sim.spec = String::from(if start.sim.is_some() { "full" } else { dct4_wd2::SIM });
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
        media: [("wd2.mmc", start.card), (SIM, start.sim)]
            .into_iter()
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
    /// The session `what` on `die`, the built-in SIM card in and the default cell on the air.
    ///
    /// # Errors
    ///
    /// It does not open.
    pub fn open(what: &str, die: Vec<u8>, start: Start) -> Result<Phone, Failed> {
        let sounds = start
            .heard
            .then(|| Sounds::find(None).ok_or_else(|| fail("no built-in sounds' folder")));
        let (sounds, speaks) = (sounds.transpose()?, start.speaks);
        let s = session(what, die, start)?;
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

    /// `build`'s `die` started for the first time, as [`Phone::starts`] leaves it.
    ///
    /// # Errors
    ///
    /// As [`Phone::starts`]'s.
    pub fn first_start(what: &str, build: &str, die: Vec<u8>) -> Result<Phone, Failed> {
        let mut p = Phone::open(what, die, Start::default())?;
        p.starts(build)?;
        Ok(p)
    }

    /// The phone, `build`'s, comes to its idle screen by itself, the network has it and gives it the time, and it
    /// stands five seconds there.
    ///
    /// # Errors
    ///
    /// One of these does not come.
    pub fn starts(&mut self, build: &str) -> Result<(), Failed> {
        let at = place(build)?;
        to_idle(|steps| {
            self.on(steps)?;
            Ok(idles(&self.f.s, at))
        })?;
        self.registers()?;
        self.on(5 * SECOND)
    }

    /// The phone, `build`'s, one that lost its clock, answers S60's two questions as they stand (09:00 on 1 January
    /// 2004), the network has it, and it stands five seconds at its idle screen.
    ///
    /// # Errors
    ///
    /// One of these does not come.
    pub fn answers(&mut self, build: &str) -> Result<(), Failed> {
        for asked in ASKED_SHA256[place(build)?] {
            self.until_drawn("the first start's question", ASKED_BY, 0..208, asked)?;
            self.press("lsk", HOLD)?;
        }
        self.registers()?;
        self.on(5 * SECOND)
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

    /// The display's picture as RGB888, `columns` of its `rows`, row after row.
    #[must_use]
    pub fn part(&self, columns: Range<usize>, rows: Range<usize>) -> Vec<u8> {
        self.f.s.frames().first().map_or_else(Vec::new, |f| {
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
                return Err(fail(format!(
                    "{}: by step {by} ({}), not {what}: the display's sha256 is {}, its last 18 rows' {}, the last \
                     lines {:?}, the computer's {:?}",
                    self.f.test,
                    secs(by),
                    self.rows(0..208),
                    self.rows(SOFT_KEYS),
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

    /// Presses `name` and runs until what it draws stands: the display below the title is another than before, and still
    /// for a second (a program's window may stand empty for half of one before its content comes). The title's rows are left
    /// out, for a sign may blink there; on the idle screen it blinks below them, so no key that ends there goes this way.
    ///
    /// # Errors
    ///
    /// As [`Phone::until`]'s.
    pub fn press_drawn(&mut self, name: &str) -> Result<(), Failed> {
        let before = self.rows(48..208);
        self.press(name, HOLD)?;
        let (mut last, mut stood) = (String::new(), 0);
        self.until(&format!("a view after {name}"), DRAWN_BY, |p| {
            let now = p.rows(48..208);
            stood = if now == last { stood + LOOK } else { 0 };
            let drawn = now != before && stood > 2 * STILL;
            last = now;
            drawn
        })
    }

    /// Presses each of `keys`, a word each, once the view before it is drawn.
    ///
    /// # Errors
    ///
    /// As [`Phone::press_drawn`]'s.
    pub fn keys(&mut self, keys: &str) -> Result<(), Failed> {
        keys.split(' ').try_for_each(|k| self.press_drawn(k))
    }

    /// Chooses On in the Bluetooth menu of `build`'s phone, from the idle screen, and leaves it at the Bluetooth view;
    /// what that view was before, with Bluetooth off. The first time it asks for its name, and OK takes the one it
    /// stands with; the view is left alone for `rest` steps before On.
    fn choose_on(&mut self, build: &str, rest: u64) -> Result<String, Failed> {
        let at = place(build)?;
        self.keys(TO_BLUETOOTH[at])?;
        self.press("select", HOLD)?;
        // a cursor blinks in the name: the view never stands still
        self.until_drawn("the question for its name", DRAWN_BY, SOFT_KEYS, SOFT[at].ok)?;
        self.keys("lsk")?;
        let off = self.rows(48..208);
        self.on(rest)?;
        self.keys("select")?;
        Ok(off)
    }

    /// Runs until the phone is on the air.
    fn on_the_air(&mut self) -> Result<(), Failed> {
        self.until("the phone on the air", DRAWN_BY, |p| p.f.s.link_live(LinkId::BT))
    }

    /// Switches the Bluetooth of `build`'s phone on by its menu, from the idle screen, and leaves it at the Bluetooth
    /// view.
    ///
    /// # Errors
    ///
    /// A view does not come.
    pub fn bluetooth_on(&mut self, build: &str) -> Result<(), Failed> {
        self.choose_on(build, 0)?;
        self.on_the_air()
    }

    /// As [`Phone::bluetooth_on`], round a known fault: a 7610's Bluetooth can stay off there (known-limitations.md,
    /// the row `ngfxe-node-wd2::lport`). On comes after [`READ`]. Where it still stays off, and the phone shows the
    /// view it had before, On is chosen once more, as a person does, and a line says so with its step.
    ///
    /// # Errors
    ///
    /// A view does not come, or Bluetooth stays off a second time.
    pub fn bluetooth_on_or_again(&mut self, build: &str) -> Result<(), Failed> {
        let off = self.choose_on(build, READ)?;
        let Err(why) = self.on_the_air() else {
            return Ok(());
        };
        if self.rows(48..208) != off {
            return Err(why);
        }
        say(&format!(
            "{}: Bluetooth stayed off, On chosen a second time at step {}",
            self.f.test,
            self.at()
        ));
        self.keys("select")?;
        self.on_the_air()
    }

    /// Searches for Bluetooth devices after `key`, to the end of the search.
    ///
    /// # Errors
    ///
    /// It does not search, or finds none.
    pub fn finds(&mut self, build: &str, key: &str) -> Result<(), Failed> {
        let soft = &SOFT[place(build)?];
        self.press(key, HOLD)?;
        self.until_drawn("a search for devices", DRAWN_BY, SOFT_KEYS, soft.stop)?;
        self.until_drawn("the devices found", ASKED_BY, SOFT_KEYS, soft.found)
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

    /// Holds the power key until the phone falls: it switches itself off, or its software resets the chip.
    ///
    /// # Errors
    ///
    /// It does neither.
    pub fn falls(&mut self) -> Result<(), Failed> {
        let from = self.at();
        self.key("power", true);
        self.until("off or reset", OFF_BY, |p| !p.power(from).is_empty())?;
        self.key("power", false);
        Ok(())
    }

    /// Whether the phone is on.
    #[must_use]
    pub fn powered(&self) -> bool {
        use ngfxe_emu_core::StepNode as _;
        self.f.s.assembled().machine.nodes()[0].powered()
    }

    /// The word at the MCU's virtual address `at`, through its tables as they stand.
    #[must_use]
    pub fn word(&self, at: u32) -> Option<u32> {
        let AnyNode::Wd2(n) = self.f.s.assembled().machine.nodes().first()? else {
            return None;
        };
        let pa = n.core().mmu().peek_pa(at, |pa| n.fab().word(pa))?;
        n.fab().word(pa)
    }

    /// The phone's own time in microseconds, as its kernel keeps it.
    ///
    /// # Errors
    ///
    /// Its kernel's memory is not mapped.
    pub fn time(&self) -> Result<u64, Failed> {
        let (base, ticks) = TIME;
        let long = |at| Some(u64::from(self.word(at)?) | u64::from(self.word(at + 4)?) << 32);
        match (long(base), long(ticks)) {
            (Some(base), Some(ticks)) => Ok(base.wrapping_add(ticks.wrapping_mul(TICK_US))),
            _ => Err(fail("the kernel's time is not mapped")),
        }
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
