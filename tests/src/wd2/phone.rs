// SPDX-License-Identifier: MPL-2.0

//! A WD2 phone in a session, as an app holds it: the firmware trials' hand on its keys and eye on its screen
//! (`wd2_battery`, `wd2_clock`, `wd2_infrared`, `wd2_bluetooth`, `wd2_mrouter`, `wd2_restart`, `wd2_panel`), and what
//! every trial that looks at the screen asks of the panel at its end ([`panel_took_all`]).

use std::ops::Range;

use ngfxe_assembly::any::AnyNode;
use ngfxe_digest::sha256_hex;
use ngfxe_emu_factory::procedure::dct4_wd2;
use ngfxe_emu_proto::api::{Command, Event};
use ngfxe_emu_proto::common::{HostPath, LinkId, MediaSlot, RtcState};
use ngfxe_emu_proto::options::{ImageSource, SessionOptions};
use ngfxe_emu_proto::payload::PowerKind;
use ngfxe_emu_session::open::media::SIM;
use ngfxe_emu_session::{GuestDuration, RunStop, Session, SessionInputs};
use ngfxe_hostlink::frontend::guest_of;
use ngfxe_hostlink::links::pump_steps;
use ngfxe_node_wd2::Wd2Node;
use ngfxe_node_wd2::panel::PanelOnDif;
use ngfxe_testkit::trial::{Checks, Failed};

use super::pc::Computer;
use super::{ASKED_SHA256, PHONES, SCREEN, SCREEN_BUFFERS};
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
/// How long the power key is held at most to switch the phone off \[C:run: about 2.4 s\].
const OFF_BY: u64 = 6 * SECOND;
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
}

/// A phone in a session, with what it said of its power and its start.
pub struct Phone {
    /// The session.
    pub f: Frontend,
    /// What was said, each with its step.
    pub said: Vec<(u64, Said)>,
    /// The computer beside it ([`Phone::meets`]).
    pub pc: Option<Box<Computer>>,
    /// What it sent the computer since the last slice.
    air: Vec<u8>,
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
    let inputs = SessionInputs {
        image: Some(Ok(die)),
        restore: start.snapshot.map(Ok),
        rtc: start.clock.map(|c| Ok(Some(c))),
        media: [("wd2.mmc", start.card), (SIM, start.sim)]
            .into_iter()
            .filter_map(|(slot, file)| Some((MediaSlot(String::from(slot)), Ok(file?))))
            .collect(),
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
        let s = session(what, die, start)?;
        let mut p = Phone {
            f: Frontend::new(what, s),
            said: Vec::new(),
            pc: None,
            air: Vec::new(),
        };
        p.take();
        Ok(p)
    }

    /// `build`'s `die` started for the first time, as [`Phone::answers`] leaves it.
    ///
    /// # Errors
    ///
    /// As [`Phone::answers`]'s.
    pub fn first_start(what: &str, build: &str, die: Vec<u8>) -> Result<Phone, Failed> {
        let mut p = Phone::open(what, die, Start::default())?;
        p.answers(build)?;
        Ok(p)
    }

    /// The phone, `build`'s, answers S60's two questions of a first start as they stand (09:00 on 1 January 2004), the
    /// network has it, and it stands five seconds at its idle screen.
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
        let (said, air) = (&mut self.said, &mut self.air);
        self.f.drain_with(|e| match e {
            Event::LinkBytes {
                link: LinkId::IR | LinkId::BT,
                to_phone: false,
                bytes,
                ..
            } => air.extend(bytes),
            Event::Power(p) => said.push((p.step, Said::Power(p.kind, p.line.text.clone()))),
            Event::Osmo(o) if o.line.text.contains("\"MTC:") => {
                said.push((o.step, Said::Software(o.line.text.clone())));
            }
            Event::Net(n) => said.push((n.step, Said::Net(n.line.text.clone()))),
            _ => {}
        });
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

    /// The bytes between it and the computer.
    fn cross(&mut self) {
        self.join();
        let Some(pc) = self.pc.as_mut() else { return };
        let bytes = pc.meet(guest_of(&self.f.s), &std::mem::take(&mut self.air));
        let link = pc.link();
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
            let slice = match self.pc {
                Some(_) => pump_steps(self.f.s.machine_hz()),
                None => SLICE,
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
                     lines {:?}",
                    self.f.test,
                    secs(by),
                    self.rows(0..208),
                    self.rows(SOFT_KEYS),
                    self.said.iter().rev().take(4).collect::<Vec<_>>()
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
