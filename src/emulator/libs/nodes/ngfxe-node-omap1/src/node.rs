// SPDX-License-Identifier: MPL-2.0

//! [`Omap1Node`]: the MPU and the DSP on their fabric, the snapshot sections, and the node's run beside a step node.
//!
//! **The links** ([`crate::links`]). The run ends at whatever the node has to tell the board's other node, so that it
//! leaves with the node's time; what arrives acts at once.
//!
//! **The run** ([`NodeRun::run_to`]). The MPU runs until the next time a model has something due, or until right after
//! an instruction that reached a model. The device phase then runs at that time: the due one, or the instruction's own
//! ([`crate::fabric`]); an access that moved nothing a phase looks at ends nothing (`crate::quiet`). Neither depends on
//! how far the machine lets the node run, so the state at a time does not
//! either; an instruction that starts before the end of the run and reaches a model after it takes the node's time
//! past that end. A waiting MPU passes the time to the next due at once, and so does one whose clock the clock manager
//! stopped, which goes on from the interrupt that starts it.
//!
//! **The DSP** follows the MPU inside the device phase ([`crate::dsp_run`]).

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_cpu_arm::arch::UNITS;
use ngfxe_cpu_arm::{Arm, Ti925tPagesLe};
use ngfxe_emu_bus::SpaceState;
use ngfxe_emu_core::build::{Accel, NodeRefusal};
use ngfxe_emu_core::inspect::{Inspect, Inspection, InspectorInfo, InspectorKind, names};
use ngfxe_emu_core::surface::{
    Applied, Camera, CameraScene, HostPort, Input, MediaView, Panel, PhoneIo, PortKind, ReportAsk, ReportSection,
    SoundContent, SoundStream, SurfaceParts, Switch, Tone,
};
use ngfxe_emu_core::{
    AgentId, AgentInfo, DiagEvent, FrameSource, GateReasons, IrqInputs, Jump, Leaf, LinkItem, Node, NodeClock, NodeRun,
    Place, PortId, PowerMode, PowerNote, PowerWake, Processor, ResetKind, ResetNote, ResultCode, RunExit, RunOn,
    SectionDecl, SectionTable, Sections, StepNode, Time,
};
#[cfg(mpu_xlat)]
use ngfxe_emu_core::{XlatCaches, xlat::store::Key};
use ngfxe_emu_state::{Visit, Visitor};
use ngfxe_ip_omap::omap1::uart::sir::Sir;
use ngfxe_ip_omap::{omap1, w2fc};
use ngfxe_part_audio::{AUDIO_RATE, Lm4855, aic23b, lm4855, mixer, resample};
use ngfxe_part_display::{register, rgb, state as panel};
use ngfxe_part_input::{cop8, tsc2046};
use ngfxe_part_mem::{docg3, mmc};
use ngfxe_part_wireless::{Controller, bluecore2, tnetw};

use crate::beside::{TwoCoresStats, Why};
use crate::bluetooth::{self, AIR_WAITS};
use crate::boot::Boot;
use crate::camera::{self, CameraPins};
use crate::config::Start;
use crate::devs::Devs;
use crate::dsp;
use crate::fabric::{Fab, Needs};
use crate::infrared::{self, Infrared};
use crate::keys::{self, KeyLine};
use crate::levers;
use crate::line;
use crate::links::{self, Links, Purx, port};
use crate::map::KEPT;
use crate::screens::Port;
use crate::usb::{self, Socket};

/// The MPU's core.
pub type Mpu = Arm<Ti925tPagesLe, Fab>;

/// The node's snapshot sections, by role.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
enum Sec {
    Ctx,
    Space,
    Level1,
    Level2,
    Timer(u8),
    Timer32k,
    Rtc,
    Watchdog,
    Clkm,
    Dpll,
    Ulpd,
    Kept(u8),
    Gpio,
    Mpuio,
    Uart(u8),
    /// The infrared's mode of the UART that has it.
    Sir,
    Dma,
    Uwire,
    I2c,
    Usb,
    CameraPort,
    Mmc,
    Lcd,
    /// The panel on the LCD controller, where the board has one.
    Scanned,
    /// The display on the MicroWire alone, where the board has one.
    Serial,
    Mailbox,
    Mcbsp(u8),
    Mcsi(u8),
    /// The DSP's subsystem beside its blocks.
    Side,
    DspMmu,
    DspLevel2,
    DspTimer(u8),
    DspWatchdog,
    DspDma,
    /// The DSP core's extensions for image and video.
    DspHwe,
    DspKept(u8),
    /// The DiskOnChip, where the board has one.
    Doc,
    /// Its array: the node's medium.
    DocArray,
    /// The memory card, where one is in its slot.
    MmcCard,
    /// Its sectors: the node's medium.
    MmcMedium,
    /// The audio codec, where the board has one.
    Codec,
    /// The amplifier behind it, where the board has one.
    Amplifier,
    /// What the codec plays: the frames on their way, and the two mixers.
    Frames,
    Mean,
    Difference,
    /// The camera module, where one is fitted.
    Sensor,
    /// Its pictures' time and the one under way.
    Pictures,
    /// The keys on the keyboard's matrix, where the board has any.
    Keys,
    /// The keyboard's controller, where it has one.
    Keyboard,
    /// The touch screen's, where the board has one.
    Touch,
    /// The Bluetooth chip, where the board has one.
    Bluetooth,
    /// The characters between it and its UART.
    BluetoothLine,
    /// The infrared's light, where the board has a transceiver.
    Infrared,
    /// The PC's end of the USB cable, where the board has a connector for it.
    UsbPort,
    /// The wireless network's controller, where the board has one.
    Wlan,
    /// The links to the board's other node, where it has one.
    Links,
    /// What comes from it at the codec's line inputs, where the board wires them to it.
    LineIn,
    Sdram,
    Cpu,
    Dsp,
}

/// The sections of the parts that came after the first snapshots: one without them loads with each part at its reset, as
/// a phone has it that never used it, and the amplifier as its serial port last told it.
const LATER: [Sec; 10] = [
    Sec::Sir,
    Sec::Infrared,
    Sec::Bluetooth,
    Sec::BluetoothLine,
    Sec::Usb,
    Sec::UsbPort,
    Sec::Mcsi(0),
    Sec::Mcsi(1),
    Sec::Amplifier,
    Sec::LineIn,
];

/// The kept blocks' section places, in [`KEPT`]'s order.
const KEPT_PLACES: [&str; KEPT.len()] = [
    "config",
    "traffic",
    "bridge-private",
    "bridge-public",
    "mpui",
    "local-bus",
    "uart-switch",
    "dsp-clkm",
    "jtag-id",
    "die-id",
];

/// The section places of three of a kind.
const THREE: [&str; 3] = ["1", "2", "3"];
/// The DSP's timers'.
const DSP_THREE: [&str; 3] = ["dsp1", "dsp2", "dsp3"];
/// Its kept blocks', in [`dsp::KEPT`]'s order.
const DSP_KEPT_PLACES: [&str; dsp::KEPT.len()] = ["dsp-emif", "dsp-icache", "dsp-interface", "dsp-uart-switch"];

/// The OMAP1 node.
pub struct Omap1Node {
    pub(crate) cpu: Box<Mpu>,
    pub(crate) fab: Box<Fab>,
    agents: [AgentInfo; 2],
    decls: Vec<SectionDecl>,
    secs: Vec<Sec>,
    /// The MPU's translator, where it is on ([`crate::mpu_xlat`]). Not state.
    #[cfg_attr(not(mpu_xlat), allow(dead_code, reason = "no translator in this build"))]
    pub(crate) mpu_xlat: Option<Box<crate::mpu_xlat::MpuXlat>>,
    /// What another machine or a store left for it while it is off.
    #[cfg(mpu_xlat)]
    pub(crate) mpu_ahead: crate::mpu_xlat::Ahead,
    /// What another machine or a store left for the DSP's while it is off.
    #[cfg(mpu_xlat)]
    pub(crate) dsp_ahead: crate::xlat_carry::DspAhead,
    /// Why the switch that was to turn it on made none ([`crate::levers::MPU_XLAT`]).
    pub(crate) mpu_refused: Option<String>,
    /// Why the DSP's code is interpreted though its translator was switched on.
    pub(crate) dsp_refused: Option<String>,
    /// The translators made from here on follow links into other functions in a browser
    /// ([`crate::levers::XLAT_JUMPS`]).
    #[cfg_attr(not(mpu_xlat), allow(dead_code, reason = "no translator in this build"))]
    pub(crate) xlat_jumps: bool,
    /// The host's threads, for the translators' makings, and the core or the line it lends the DSP ([`crate::beside`]).
    pub(crate) accel: Accel,
    /// Which of [`LATER`] the load under way has brought.
    came: [bool; LATER.len()],
    /// The board's keys on the node: each key's index in the board's set and its wire.
    pub(crate) keys: Vec<(u16, KeyLine)>,
    /// How long the MPU has stood waiting ([`PhoneIo::waited_us`]).
    rest: Rest,
}

/// How long a core has stood waiting: a count, not state. It costs nothing while the core runs, for it is asked where a
/// gate was closed, before the clock changes and after a load.
#[derive(Default)]
struct Rest {
    /// The waiting so far, in the time base's ticks.
    waited: u64,
    /// The time the core's instructions and waits counted here reach.
    to: Time,
    /// The core's census then: the eighths of a cycle it had run.
    units: u64,
}

impl Rest {
    /// Takes in what the core ran since the last look, all of it at the clock it still has.
    fn ran(&mut self, cpu: &Mpu) {
        let units = cpu.census().units;
        let (num, den) = cpu.clock().ratio();
        let ran = units.wrapping_sub(self.units).saturating_mul(num) / (den * u64::from(UNITS));
        self.to = self.to.saturating_add(ran);
        self.units = units;
    }

    /// The core's gate was closed at `limit`: what it did not run until then it waited.
    fn gated(&mut self, cpu: &Mpu, limit: Time) {
        self.ran(cpu);
        self.waited += limit.0.saturating_sub(self.to.0);
        self.to = self.to.max(limit);
    }

    /// The core was loaded at `now`: the count goes on from there.
    fn loaded(&mut self, cpu: &Mpu, now: Time) {
        self.to = now;
        self.units = cpu.census().units;
    }
}

impl Omap1Node {
    /// The node of a built core and fabric, its sections registered.
    pub(crate) fn of(
        cpu: Box<Mpu>,
        fab: Box<Fab>,
        agents: [AgentInfo; 2],
        keys: Vec<(u16, KeyLine)>,
        accel: Accel,
    ) -> Result<Omap1Node, NodeRefusal> {
        let (secs, mut decls) = sections(&fab.d)
            .finish()
            .map_err(|e| NodeRefusal(format!("the node's sections: {e}")))?;
        for (_, d) in secs.iter().zip(&mut decls).filter(|(s, _)| LATER.contains(s)) {
            *d = d.or_absent();
        }
        let mut n = Omap1Node {
            cpu,
            fab,
            agents,
            decls,
            secs,
            mpu_xlat: None,
            #[cfg(mpu_xlat)]
            mpu_ahead: Default::default(),
            #[cfg(mpu_xlat)]
            dsp_ahead: Default::default(),
            mpu_refused: None,
            xlat_jumps: false,
            dsp_refused: None,
            accel,
            came: [false; LATER.len()],
            keys,
            rest: Rest::default(),
        };
        n.fab.device_phase(Time::ZERO);
        n.sync();
        Ok(n)
    }

    /// The part of a section of [`LATER`] at its reset, for a snapshot that has nothing of it. The software tells the
    /// amplifier only what changes, and its port still holds the word it sent last: with that the amplifier stands as if
    /// it had been there.
    fn renew(&mut self, s: Sec) {
        let d = &mut *self.fab.d;
        match s {
            Sec::Sir => d.uarts[infrared::UART].sir = Sir::new(),
            Sec::Usb => d.usb = usb::controller(),
            Sec::Infrared => {
                if let Some(i) = d.infrared.as_deref_mut() {
                    *i = Infrared::new();
                }
            }
            Sec::Bluetooth | Sec::BluetoothLine => {
                if let Some(b) = d.bluetooth.as_deref_mut() {
                    b.renew();
                }
            }
            Sec::UsbPort => {
                if let Some(s) = d.socket.as_deref_mut() {
                    s.renew();
                }
            }
            Sec::Mcsi(_) => d.mcsis = crate::devs::mcsis(),
            Sec::Amplifier => {
                if let Some((port, chip)) = &mut d.amplifier {
                    *chip = Lm4855::default();
                    if let Some((data, bits)) = d.mcbsps[usize::from(*port) % 3].last_word() {
                        chip.framed(data, bits);
                    }
                }
            }
            Sec::LineIn => {
                if let Some(l) = d.line.as_deref_mut() {
                    l.renew();
                }
            }
            _ => {}
        }
    }

    /// The MPU's core.
    #[must_use]
    pub fn core(&self) -> &Mpu {
        &self.cpu
    }

    /// The MPU's core, mutably, for a harness: its registers and its breakpoints.
    pub fn core_mut(&mut self) -> &mut Mpu {
        &mut self.cpu
    }

    /// The fabric.
    #[must_use]
    pub fn fab(&self) -> &Fab {
        &self.fab
    }

    /// The fabric, mutably.
    pub fn fab_mut(&mut self) -> &mut Fab {
        self.fab.out_whole(Why::Whole);
        self.stirs()
    }

    /// The fabric for who changes a model the DSP does not reach.
    fn stirs(&mut self) -> &mut Fab {
        self.fab.d.stirred = true;
        &mut self.fab
    }

    /// The host lends `line` from here on ([`Accel::with_line`]), where [`crate::levers::TWO_CORES`] is turned on after it.
    pub fn lend_line(&mut self, line: Option<ngfxe_emu_core::line::Lines>) {
        self.accel.line = line;
    }

    /// What the DSP did on a second fabric ([`crate::levers::TWO_CORES`]); `None` where that is off.
    #[must_use]
    pub fn two_cores_stats(&self) -> Option<TwoCoresStats> {
        self.fab.out.as_deref().map(|o| o.stats(self.fab.dsp_woke))
    }

    /// The same as lines for a report: nothing where it never went out.
    #[must_use]
    pub fn two_cores_lines(&self) -> Vec<String> {
        let out = self.fab.out.as_deref();
        out.map(|o| o.lines(self.fab.dsp_woke)).unwrap_or_default()
    }

    /// What a device phase leaves for the core: its clock, its interrupt inputs; and the agents' records.
    fn sync(&mut self) {
        let f = &mut *self.fab;
        if let Some(clock) = f.mpu_clock.take() {
            self.rest.ran(&self.cpu);
            self.cpu.set_clock(clock);
        }
        if core::mem::take(&mut f.woken) && self.cpu.local() < f.now() {
            self.cpu.set_local(f.now());
        }
        if core::mem::take(&mut f.restarted) {
            Processor::reset(&mut *self.cpu, ResetKind::Software);
            if let Boot::Known(s) = &f.boot {
                // the build found each to be a register of the start's own
                let _ = enter(&mut self.cpu, s);
            }
            if self.cpu.local() < f.now() {
                self.cpu.set_local(f.now());
            }
        }
        Processor::set_irq_inputs(&mut *self.cpu, f.lines());
        for a in &mut self.agents {
            a.local = f.now();
        }
        let mpu = &mut self.agents[0];
        mpu.local = self.cpu.local().max(f.now());
        mpu.domain = f.tree.mpu;
        if f.d.clkm.sleeps() {
            mpu.domain.gate.hold(GateReasons::CLOCK_CONTROL);
        }
        // an input that stands ends the wait with the next instruction, so only a quiet one gates it
        if self.cpu.waiting() && f.lines() == IrqInputs(0) {
            mpu.domain.gate.hold(GateReasons::IDLE);
        }
        if f.held() {
            mpu.domain.gate.hold(GateReasons::RESET);
        }
        self.dsp_gate();
    }

    /// The DSP's agent as the DSP stands.
    fn dsp_gate(&mut self) {
        let f = &*self.fab;
        let side = &f.d.side;
        let agent = &mut self.agents[1];
        agent.domain = f.tree.dsp.unwrap_or(f.tree.mpu);
        if !side.runs() {
            agent.domain.gate.hold(GateReasons::HOLD);
        } else if side.s.asleep {
            agent.domain.gate.hold(GateReasons::IDLE);
        }
    }

    /// An item at one of the node's link ports ([`crate::links::port`]), at the node's time.
    #[inline(never)]
    fn link_in(&mut self, at: PortId, item: LinkItem) {
        let now = self.fab.now();
        let f = &mut *self.fab;
        match (at, &item) {
            (port::PURX, _) => f.out_whole(Why::Whole),
            (port::VOICE, LinkItem::Word(word)) if f.d.links.as_deref().is_some_and(Links::hears) => {
                f.out_voice(now, *word as u16);
            }
            _ => {}
        }
        let d = &mut *f.d;
        let Some(l) = d.links.as_deref_mut() else { return };
        let fx = &mut f.cx.fx;
        match (at, item) {
            (port::PURX, LinkItem::Level(level)) => match l.purx(level) {
                Purx::Same => return,
                Purx::Starts => {
                    d.start(None, &mut f.cx);
                    self.cpu.set_local(now);
                }
                Purx::Stops => {}
                Purx::Again => f.restart(None, "the reset line (PURX) rose a second time"),
            },
            (port::CTS, LinkItem::Level(level)) => d.uarts[links::UART].drive_cts(level, now, fx),
            (port::WAKE_IN, LinkItem::Level(level)) => {
                let pin = l.wake_in();
                d.mpuio.drive(pin, level, now, fx);
            }
            // in reset the receiver hears nothing
            (port::DATA, LinkItem::Char { data, flags, .. }) if !l.held() => {
                d.uarts[links::UART].receive(data, flags, now, fx);
            }
            (port::VOICE, LinkItem::Word(word)) if !l.held() => {
                l.voice_frame(&mut d.mcsis[links::VOICE], word, now, fx);
            }
            (port::LINE_LEFT | port::LINE_RIGHT, LinkItem::Word(word)) => {
                // a sound at the codec, which the chip does not hear
                if let Some(line) = d.line.as_deref_mut() {
                    line.told(usize::from(at == port::LINE_RIGHT), word as u16);
                    d.line_way(now);
                }
                return;
            }
            _ => return,
        }
        self.settle();
    }

    /// Something outside the chip moved its pins at the node's time: the models and the core take it in.
    pub(crate) fn settle(&mut self) {
        self.fab.cx.fx.touch();
        self.fab.drain();
        self.phase(self.fab.now());
    }

    /// The device phase at `now` and what it leaves for the core.
    #[inline(never)]
    fn phase(&mut self, now: Time) {
        self.fab.device_phase(now);
        self.sync();
    }

    /// The report's lines.
    fn lines(&self) -> Vec<String> {
        let f = &*self.fab;
        let mut lines = alloc::vec![format!(
            "mpu       pc 0x{:08X}, {} instruction(s){}",
            self.cpu.regs().r[15],
            self.cpu.counts().steps,
            if f.d.clkm.sleeps() { ", its clock stopped" } else { "" }
        )];
        if let Some(why) = &self.mpu_refused {
            lines.push(format!("mpu       its code is interpreted: {why}"));
        }
        if let Some(n) = self.mpu_xlat_ran() {
            lines.push(format!("mpuxlat   {n} of them translated"));
        }
        if f.console.n_chars != 0 {
            lines.push(format!(
                "uart3     {} character(s) sent{}{}",
                f.console.n_chars,
                if f.console.unfinished().is_empty() {
                    ""
                } else {
                    "; the line under way: "
                },
                f.console.unfinished()
            ));
        }
        dsp::lines(&f.d, f.dsp.as_deref(), &mut lines);
        if let Some(why) = &self.dsp_refused {
            lines.push(format!("dsp       its code is interpreted: {why}"));
        }
        lines.extend(self.two_cores_lines());
        if let Some(doc) = &f.d.doc {
            lines.push(format!(
                "mdoc      {} page read(s), {} program(s), {} erase(s), {} command(s) not modelled",
                doc.n_reads, doc.n_programs, doc.n_erases, doc.n_unmodelled
            ));
        }
        if let Some(codec) = &f.d.codec {
            lines.push(format!(
                "aic23b    {} control word(s), {} frame(s) played",
                codec.n_words, codec.n_frames
            ));
        }
        if let Some((_, chip)) = &f.d.amplifier {
            let on = |x: bool| if x { "on" } else { "off" };
            let p = chip.paths();
            lines.push(format!(
                "lm4855    loudspeaker {}, headset {}, the headset's pair {}, volume step {}",
                on(p.loudspeaker),
                on(p.headset),
                on(p.pair),
                chip.step()
            ));
        }
        if let Some(sound) = &f.d.sound {
            let mut said = String::new();
            // a String takes every line
            let _ = sound.report(&mut said);
            lines.extend(said.lines().map(String::from));
        }
        if let Some(k) = &f.d.keyboard
            && k.n_bytes != 0
        {
            lines.push(format!("cop8      {} byte(s) read, {} lost", k.n_bytes, k.n_lost));
        }
        if let Some(t) = &f.d.touch
            && t.chip.n_results + t.chip.n_unmodelled != 0
        {
            lines.push(format!(
                "tsc2046   {} measurement(s), {} transfer(s) not modelled",
                t.chip.n_results, t.chip.n_unmodelled
            ));
        }
        if let Some(c) = f.d.camera.as_deref()
            && c.time.n_pictures != 0
        {
            let mut s = String::new();
            // writing to a string does not fail
            let _ = c.report(&f.d.camera_port, &mut s);
            lines.extend(s.lines().map(String::from));
        }
        if let Some(w) = f.d.wlan.as_deref()
            && w.chip.n_starts + w.chip.n_unmodelled != 0
        {
            let mut s = String::new();
            // writing to a string does not fail
            let _ = w.chip.report(&mut s);
            lines.extend(s.lines().map(String::from));
        }
        lines.extend(usb::line(&f.d));
        lines.extend(f.d.slot.line(f.d.mmc.n_commands));
        f.d.screens.lines(&mut lines);
        lines.extend(f.d.catch.line());
        lines
    }
}

/// The registers `s` enters with, into the core; `Err`: the number of one that is none of r0 to r14.
pub(crate) fn enter(cpu: &mut Mpu, s: &Start) -> Result<(), u8> {
    for &(n, v) in &s.regs {
        *cpu.regs_mut().r[..15].get_mut(usize::from(n)).ok_or(n)? = v;
    }
    Ok(())
}

/// The sections, in their order: the chip's, and those of what the board has.
fn sections(d: &Devs) -> SectionTable<Sec> {
    let mut t = SectionTable::new(Sections::new());
    let mut only = |sec: Sec, leaf: &Leaf| t.add_at(sec, Place::ONLY, leaf);
    only(Sec::Ctx, &ngfxe_emu_core::ctx::SECTION);
    only(Sec::Space, &ngfxe_emu_bus::SPACE_SECTION);
    t.add_at(Sec::Level1, Place::instance("level1"), &omap1::intc::SECTION);
    t.add_at(Sec::Level2, Place::instance("level2"), &omap1::intc::SECTION);
    for (n, place) in THREE.into_iter().enumerate() {
        t.add_at(Sec::Timer(n as u8), Place::instance(place), &omap1::timer::SECTION);
    }
    let mut only = |sec: Sec, leaf: &Leaf| t.add_at(sec, Place::ONLY, leaf);
    only(Sec::Timer32k, &omap1::timer32k::SECTION);
    only(Sec::Rtc, &omap1::rtc::SECTION);
    only(Sec::Watchdog, &omap1::watchdog::SECTION);
    only(Sec::Clkm, &omap1::clocks::CLKM_SECTION);
    only(Sec::Dpll, &omap1::clocks::DPLL_SECTION);
    only(Sec::Ulpd, &omap1::ulpd::SECTION);
    only(Sec::Gpio, &omap1::gpio::SECTION);
    only(Sec::Mpuio, &omap1::mpuio::SECTION);
    only(Sec::Sir, &omap1::uart::sir::SECTION);
    only(Sec::Dma, &omap1::dma::SECTION);
    only(Sec::Uwire, &omap1::uwire::SECTION);
    only(Sec::I2c, &omap1::i2c::SECTION);
    only(Sec::Usb, &w2fc::SECTION);
    only(Sec::CameraPort, &omap1::camera::SECTION);
    only(Sec::Mmc, &omap1::mmc::SECTION);
    only(Sec::Lcd, &omap1::lcd::SECTION);
    only(Sec::Mailbox, &omap1::mailbox::SECTION);
    for (n, place) in THREE.into_iter().enumerate() {
        t.add_at(Sec::Uart(n as u8), Place::instance(place), &omap1::uart::SECTION);
        t.add_at(Sec::Mcbsp(n as u8), Place::instance(place), &omap1::mcbsp::SECTION);
    }
    for (n, place) in THREE[..d.mcsis.len()].iter().copied().enumerate() {
        t.add_at(Sec::Mcsi(n as u8), Place::instance(place), &omap1::mcsi::SECTION);
    }
    for (n, place) in KEPT_PLACES.into_iter().enumerate() {
        t.add_at(Sec::Kept(n as u8), Place::instance(place), &omap1::latches::SECTION);
    }
    if d.doc.is_some() {
        t.add_at(Sec::Doc, Place::ONLY, &docg3::SECTION);
        t.add_at(Sec::DocArray, Place::ONLY, &docg3::array::SECTION);
    }
    if d.slot.card.is_some() {
        t.add_at(Sec::MmcCard, Place::ONLY, &mmc::CARD_SECTION);
        t.add_at(Sec::MmcMedium, Place::ONLY, &mmc::MEDIUM_SECTION);
    }
    if let Some(s) = &d.screens.scanned {
        let leaf = match s.panel {
            Port::Commands(_) => &rgb::SECTION,
            Port::Registers(_) => &register::SECTION,
        };
        t.add_at(Sec::Scanned, Place::ONLY, leaf);
    }
    if d.screens.serial.is_some() {
        t.add_at(Sec::Serial, Place::instance("serial"), &panel::SECTION);
    }
    if d.codec.is_some() {
        t.add_at(Sec::Codec, Place::ONLY, &aic23b::SECTION);
    }
    if d.amplifier.is_some() {
        t.add_at(Sec::Amplifier, Place::ONLY, &lm4855::SECTION);
    }
    if d.sound.is_some() {
        t.add_at(Sec::Frames, Place::ONLY, &resample::SECTION);
        t.add_at(Sec::Mean, Place::ONLY, &mixer::SECTION);
        t.add_at(Sec::Difference, Place::ONLY, &crate::sound::SIDE_SECTION);
    }
    if let Some(c) = &d.camera {
        t.add_at(Sec::Sensor, Place::ONLY, &c.sensor.section());
        t.add_at(Sec::Pictures, Place::ONLY, &camera::SECTION);
    }
    if d.matrix.is_some() {
        t.add_at(Sec::Keys, Place::ONLY, &keys::SECTION);
    }
    if d.keyboard.is_some() {
        t.add_at(Sec::Keyboard, Place::ONLY, &cop8::SECTION);
    }
    if d.touch.is_some() {
        t.add_at(Sec::Touch, Place::ONLY, &tsc2046::SECTION);
    }
    if d.bluetooth.is_some() {
        t.add_at(Sec::Bluetooth, Place::ONLY, &bluecore2::SECTION);
        t.add_at(Sec::BluetoothLine, Place::ONLY, &bluetooth::SECTION);
    }
    if d.infrared.is_some() {
        t.add_at(Sec::Infrared, Place::ONLY, &infrared::SECTION);
    }
    if d.socket.is_some() {
        t.add_at(Sec::UsbPort, Place::ONLY, &ngfxe_part_usb::port::SECTION);
    }
    if d.wlan.is_some() {
        t.add_at(Sec::Wlan, Place::ONLY, &tnetw::SECTION);
    }
    if d.links.is_some() {
        t.add_at(Sec::Links, Place::ONLY, &links::SECTION);
    }
    if d.line.is_some() {
        t.add_at(Sec::LineIn, Place::ONLY, &line::SECTION);
    }
    t.add_at(Sec::Sdram, Place::ONLY, &crate::sdram::SECTION);
    t.add_at(Sec::Cpu, Place::core(crate::AGENTS[0]), &ngfxe_cpu_arm::arch::SECTION);
    t.add_at(Sec::Side, Place::ONLY, &dsp::SECTION);
    t.add_at(Sec::DspMmu, Place::ONLY, &omap1::dsp::mmu::SECTION);
    t.add_at(Sec::DspLevel2, Place::instance("dsp"), &omap1::intc::SECTION);
    for (n, place) in DSP_THREE.into_iter().enumerate() {
        t.add_at(
            Sec::DspTimer(n as u8),
            Place::instance(place),
            &omap1::dsp::timer::SECTION,
        );
    }
    t.add_at(Sec::DspWatchdog, Place::instance("dsp"), &omap1::watchdog::SECTION);
    t.add_at(Sec::DspDma, Place::ONLY, &omap1::dsp::dma::SECTION);
    t.add_at(Sec::DspHwe, Place::core(crate::AGENTS[1]), &ngfxe_ip_tiku::hwe::SECTION);
    for (n, place) in DSP_KEPT_PLACES.into_iter().enumerate() {
        t.add_at(Sec::DspKept(n as u8), Place::instance(place), &omap1::latches::SECTION);
    }
    t.add_at(Sec::Dsp, Place::core(crate::AGENTS[1]), &ngfxe_cpu_c55x::LEAD3_SECTION);
    t
}

impl Node for Omap1Node {
    fn agents(&self) -> &[AgentInfo] {
        &self.agents
    }

    fn kind(&self) -> &'static str {
        "omap1"
    }

    /// The MPU alone, with no device phase: a machine runs the node by [`NodeRun::run_to`].
    fn run_agent(&mut self, a: AgentId, limit: Time) -> RunExit {
        if a.0 != 0 || self.fab.held() || self.fab.d.clkm.sleeps() {
            return RunExit::Gated;
        }
        RunOn::run(&mut *self.cpu, &mut *self.fab, limit)
    }

    fn device_phase(&mut self, now: Time) {
        self.phase(now);
    }

    fn next_due(&self) -> Time {
        if self.fab.cx.fx.touched() || self.fab.needs != Needs::Nothing {
            self.fab.now()
        } else {
            self.fab.due
        }
    }

    fn sections(&self) -> &[SectionDecl] {
        &self.decls
    }

    fn visit_section(&mut self, index: usize, v: &mut dyn Visitor) {
        let Some(&s) = self.secs.get(index) else {
            v.fail(ResultCode::ErrInval, format!("no section {index}"));
            return;
        };
        if v.loading()
            && let Some(n) = LATER.iter().position(|&l| l == s)
        {
            self.came[n] = true;
        }
        let f = &mut *self.fab;
        f.out_whole(Why::Whole);
        let d = &mut *f.d;
        match s {
            Sec::Ctx => f.cx.visit(v),
            Sec::Space => SpaceState {
                view: &mut f.view,
                stores: &mut f.stores,
            }
            .visit(v),
            Sec::Level1 => d.level1.visit(v),
            Sec::Level2 => d.level2.visit(v),
            Sec::Timer(n) => d.timers[usize::from(n) % 3].visit(v),
            Sec::Timer32k => d.timer32k.visit(v),
            Sec::Rtc => d.rtc.visit(v),
            Sec::Watchdog => d.watchdog.visit(v),
            Sec::Clkm => d.clkm.visit(v),
            Sec::Dpll => d.dpll.visit(v),
            Sec::Ulpd => d.ulpd.visit(v),
            Sec::Kept(n) => d.kept[usize::from(n) % KEPT.len()].visit(v),
            Sec::Gpio => d.gpio.visit(v),
            Sec::Mpuio => d.mpuio.visit(v),
            Sec::Uart(n) => d.uarts[usize::from(n) % 3].visit(v),
            Sec::Sir => d.uarts[infrared::UART].sir.visit(v),
            Sec::Dma => d.dma.visit(v),
            Sec::Uwire => d.uwire.visit(v),
            Sec::I2c => d.i2c.visit(v),
            Sec::Usb => d.usb.visit(v),
            Sec::CameraPort => d.camera_port.visit(v),
            Sec::Mmc => d.mmc.visit(v),
            Sec::Lcd => d.lcd.visit(v),
            Sec::Scanned => {
                if let Some(s) = &mut d.screens.scanned {
                    match &mut s.panel {
                        Port::Commands(p) => p.visit(v),
                        Port::Registers(p) => p.visit(v),
                    }
                }
            }
            Sec::Serial => {
                if let Some(s) = &mut d.screens.serial {
                    s.lcd.visit(v);
                }
            }
            Sec::Mailbox => d.mailbox.visit(v),
            Sec::Mcbsp(n) => d.mcbsps[usize::from(n) % 3].visit(v),
            Sec::Mcsi(n) => d.mcsis[usize::from(n) % 2].visit(v),
            Sec::Doc => {
                if let Some(doc) = &mut d.doc {
                    doc.visit(v);
                }
            }
            Sec::DocArray => {
                if let Some(doc) = &mut d.doc {
                    doc.array.visit(v);
                }
            }
            Sec::MmcCard => {
                if let Some(c) = &mut d.slot.card {
                    c.visit(v);
                }
            }
            Sec::MmcMedium => {
                if let Some(c) = &mut d.slot.card {
                    c.medium().visit(v);
                }
            }
            Sec::Codec => {
                if let Some(codec) = &mut d.codec {
                    codec.visit(v);
                }
            }
            Sec::Amplifier => {
                if let Some((_, chip)) = &mut d.amplifier {
                    chip.visit(v);
                }
            }
            Sec::Frames | Sec::Mean | Sec::Difference => {
                if let Some(sound) = d.sound.as_deref_mut() {
                    match s {
                        Sec::Frames => sound.frames.visit(v),
                        Sec::Mean => sound.mean.visit(v),
                        _ => sound.side.visit(v),
                    }
                }
            }
            Sec::Sensor => {
                if let Some(c) = d.camera.as_deref_mut() {
                    c.sensor.visit(v);
                }
            }
            Sec::Pictures => {
                if let Some(c) = d.camera.as_deref_mut() {
                    c.visit(v);
                }
            }
            Sec::Keys => {
                if let Some(m) = &mut d.matrix {
                    m.visit(v);
                }
            }
            Sec::Keyboard => {
                if let Some(k) = &mut d.keyboard {
                    k.visit(v);
                }
            }
            Sec::Touch => {
                if let Some(t) = &mut d.touch {
                    t.chip.visit(v);
                }
            }
            Sec::Bluetooth => {
                if let Some(b) = d.bluetooth.as_deref_mut() {
                    b.chip.visit(v);
                }
            }
            Sec::BluetoothLine => {
                if let Some(b) = d.bluetooth.as_deref_mut() {
                    b.visit(v);
                }
            }
            Sec::Infrared => {
                if let Some(i) = d.infrared.as_deref_mut() {
                    i.visit(v);
                }
            }
            Sec::UsbPort => {
                if let Some(s) = d.socket.as_deref_mut() {
                    s.port.visit(v);
                }
            }
            Sec::Wlan => {
                if let Some(w) = d.wlan.as_deref_mut() {
                    w.chip.visit(v);
                }
            }
            Sec::Links => {
                if let Some(l) = d.links.as_deref_mut() {
                    l.visit(v);
                }
            }
            Sec::LineIn => {
                if let Some(l) = d.line.as_deref_mut() {
                    l.visit(v);
                }
            }
            Sec::Sdram => f.rows.visit(v),
            Sec::Cpu => Processor::visit(&mut *self.cpu, v),
            Sec::Side => d.side.s.read(v),
            Sec::DspMmu => d.side.mmu.visit(v),
            Sec::DspLevel2 => d.side.level2.handler.visit(v),
            Sec::DspTimer(n) => d.side.timers[usize::from(n) % 3].visit(v),
            Sec::DspWatchdog => d.side.watchdog.visit(v),
            Sec::DspDma => d.side.dma.visit(v),
            Sec::DspHwe => d.side.hwe.visit(v),
            Sec::DspKept(n) => d.side.kept[usize::from(n) % dsp::KEPT.len()].visit(v),
            Sec::Dsp => {
                if let Some(core) = f.dsp.as_deref_mut() {
                    Processor::visit(core, v);
                }
            }
        }
    }

    fn settle(&mut self) {
        if self.fab.dsp_out {
            self.fab.out_whole(Why::Whole);
            self.dsp_gate();
        }
    }

    fn keep_whole(&mut self, on: bool) {
        Node::settle(self);
        if let Some(o) = self.fab.out.as_deref_mut() {
            o.whole = on;
        }
    }

    fn loaded(&mut self) {
        let came = core::mem::take(&mut self.came);
        for (s, _) in LATER.into_iter().zip(came).filter(|(_, came)| !came) {
            self.renew(s);
        }
        let now = self.fab.now();
        let d = &mut *self.fab.d;
        if let Some(l) = d.line.as_deref_mut() {
            l.loaded();
        }
        d.line_way(now);
        self.cpu.set_rate(d.tree().mpu);
        // a wait that begins after the node's time, by the core's own rate, has not stopped the clock yet
        let waits = d.clkm.timers_idle() && self.cpu.waiting() && self.fab.lines() == IrqInputs(0);
        self.fab.d.waits = waits && self.cpu.local() <= self.fab.now();
        self.fab.loaded();
        self.cpu.drop_window();
        self.rest.loaded(&self.cpu, self.fab.now());
        self.mpu_xlat_loaded();
        self.sync();
    }

    fn take_diags(&mut self, out: &mut Vec<DiagEvent>) {
        let f = &mut self.fab;
        if f.cx.fx.has_diags() {
            f.cx.drain_diags(|d| out.push(d));
        }
    }

    fn take_sends(&mut self, out: &mut Vec<(PortId, LinkItem)>) {
        links::sends(&mut self.fab.d, out);
    }

    fn deliver(&mut self, port: PortId, item: LinkItem) {
        self.link_in(port, item);
    }
}

impl NodeRun for Omap1Node {
    fn now(&self) -> Time {
        self.fab.now()
    }

    #[inline(never)]
    fn run_to(&mut self, h: Time) -> RunExit {
        loop {
            let now = self.fab.now();
            if self.fab.stop.is_some() {
                return RunExit::Stop;
            }
            if links::pending(&self.fab.d) {
                return RunExit::Yield;
            }
            if now >= h {
                return RunExit::Limit;
            }
            let mut limit = h.min(self.fab.due.max(Time(now.0 + 1)));
            let exit = if self.fab.held() {
                RunExit::Gated
            } else if self.fab.d.clkm.sleeps() {
                limit = self.fab.dsp_alone(h);
                RunExit::Gated
            } else if self.cpu.waiting() && self.cpu.irq_lines() == IrqInputs(0) && self.may_wait().is_none() {
                // the core would only count the time up to each beat
                limit = self.fab.dsp_alone(h);
                self.cpu.wait_to(limit);
                RunExit::Gated
            } else {
                self.fab.until = limit;
                let from = self.may_wait();
                let exit = self.mpu_code(limit);
                if from.is_some_and(|from| self.waits(from, limit)) {
                    continue;
                }
                exit
            };
            match exit {
                RunExit::Limit => self.phase(limit),
                RunExit::Gated => {
                    self.rest.gated(&self.cpu, limit);
                    self.phase(limit);
                }
                // the access's own time, past `limit` where the instruction started before it: a cut moves nothing
                RunExit::Yield => self.phase(self.fab.reached().max(now)),
                stop => {
                    self.phase(self.cpu.local().max(now).min(limit));
                    return stop;
                }
            }
        }
    }

    fn take_halt(&mut self) -> Option<String> {
        self.fab.stop.take()
    }
}

impl Omap1Node {
    /// Where a wait for an interrupt would have the timers' clock stand ([`Fab::wait`]) and does not yet: the core's count
    /// and the eighths of a cycle it has run.
    #[inline]
    fn may_wait(&self) -> Option<(u64, u64)> {
        let d = &self.fab.d;
        (d.clkm.timers_idle() && !d.waits).then(|| (self.cpu.count(), self.cpu.census().units))
    }

    /// After the core ran from `count` and `units` to `limit`: whether it waits by then with no interrupt out, the chip
    /// brought to where the wait began. The core's count alone does not tell, for a run moves it on to its end; it stays
    /// there, as nothing of the chip's was due before `limit`.
    #[inline(never)]
    fn waits(&mut self, (count, units): (u64, u64), limit: Time) -> bool {
        if !self.cpu.waiting() || self.fab.lines() != IrqInputs(0) {
            return false;
        }
        let ran = self.cpu.census().units.wrapping_sub(units);
        let at = self.cpu.end_of(count + ran).max(self.fab.now());
        if at > limit {
            return false;
        }
        self.fab.wait(at);
        self.sync();
        true
    }

    /// The names of the host ports the board has, in their order.
    fn port_names(&self) -> impl Iterator<Item = &'static str> {
        let d = &self.fab.d;
        let ports = [
            d.infrared.is_some().then_some(crate::IR_PORT),
            d.bluetooth.is_some().then_some(crate::BT_PORT),
            d.socket.is_some().then_some(crate::USB_PORT),
        ];
        ports.into_iter().flatten()
    }

    /// The light, if it is what the host port `port` is.
    fn light(&mut self, port: usize) -> Option<&mut Infrared> {
        if self.port_names().nth(port) != Some(crate::IR_PORT) {
            return None;
        }
        self.stirs().d.infrared.as_deref_mut()
    }

    /// The Bluetooth controller whose air the host port `port` is.
    fn air(&mut self, port: usize) -> Option<&mut Controller> {
        if self.port_names().nth(port) != Some(crate::BT_PORT) {
            return None;
        }
        self.stirs().d.bluetooth.as_deref_mut().map(|b| &mut b.chip.controller)
    }

    /// The PC's end of the USB cable, if it is what the host port `port` is.
    fn socket(&mut self, port: usize) -> Option<&mut Socket> {
        if self.port_names().nth(port) != Some(crate::USB_PORT) {
            return None;
        }
        self.stirs().d.socket.as_deref_mut()
    }
}

/// Of the chip the user has the displays, the DiskOnChip's medium, a memory card, the camera, the keys, the lid, the
/// battery's door and the touch screen.
impl PhoneIo for Omap1Node {
    /// The tone, where the board has a codec.
    fn answers(&self) -> SurfaceParts {
        if self.fab.d.sound.is_some() {
            SurfaceParts::TONE
        } else {
            SurfaceParts::NONE
        }
    }

    /// Of the front panel the chip has its codec's sound, the display's sleep ([`crate::screens`]) and, on a board with
    /// a connector for it, whether the USB cable is in; the rest is the other node's.
    fn panel(&self) -> Panel {
        let d = &self.fab.d;
        let sound = d.sound.as_deref();
        Panel {
            tone: sound.map(|s| Tone {
                on: s.sounding(d.line.as_deref()),
            }),
            display_asleep: d.screens.asleep(),
            usb: d.socket.is_some().then_some(d.usb.cable),
            ..Panel::default()
        }
    }

    fn displays(&self) -> usize {
        let s = &self.fab.d.screens;
        usize::from(s.scanned.is_some()) + usize::from(s.serial.is_some())
    }

    /// The display on the LCD controller, then the one on the MicroWire alone ([`crate::screens`]).
    fn display(&self, i: usize) -> Option<&dyn FrameSource> {
        let s = &self.fab.d.screens;
        let scanned = s.scanned.is_some().then_some(&*self.fab as &dyn FrameSource);
        let serial = s.serial.as_ref().map(|s| &s.lcd as &dyn FrameSource);
        scanned.into_iter().chain(serial).nth(i)
    }

    /// The codec's, where the board has one, in stereo ([`crate::sound`]).
    fn sounds(&self) -> usize {
        usize::from(self.fab.d.sound.is_some())
    }

    fn sound(&self, i: usize) -> Option<SoundStream> {
        (i < self.sounds()).then_some(SoundStream {
            name: "sound",
            rate: AUDIO_RATE,
            channels: 2,
        })
    }

    /// Renders the mixers up to the node's time.
    fn render_sound(&mut self, stream: usize, sink: &mut dyn FnMut(&[i16])) {
        let now = self.fab.now();
        let d = &mut *self.fab.d;
        if let (0, Some(sound)) = (stream, d.sound.as_deref_mut()) {
            sound.render(now, d.line.as_deref_mut(), sink);
        }
    }

    fn sound_samples(&self, stream: usize) -> u64 {
        match (stream, self.fab.d.sound.as_deref()) {
            (0, Some(sound)) => sound.mean.pos(),
            _ => 0,
        }
    }

    fn sound_wants(&mut self, out: &mut Vec<[u8; 32]>) {
        if let Some(l) = self.fab.d.line.as_deref_mut() {
            l.wants(out);
        }
    }

    fn sounds_waiting(&mut self, out: &mut Vec<[u8; 32]>) {
        let now = self.fab.now();
        let d = &mut *self.fab.d;
        if let (Some(l), Some(sound)) = (d.line.as_deref_mut(), &d.sound) {
            l.waiting(sound.sample_of(now), out);
        }
    }

    fn sound_supply(&mut self, sha256: [u8; 32], content: &SoundContent) -> bool {
        let line = self.fab.d.line.as_deref_mut();
        line.is_some_and(|l| l.given(sha256, content))
    }

    fn media(&self) -> usize {
        let d = &self.fab.d;
        usize::from(d.doc.is_some()) + usize::from(d.slot.card.is_some())
    }

    /// The DiskOnChip, then a card in the slot.
    fn medium(&self, i: usize) -> Option<MediaView<'_>> {
        let d = &self.fab.d;
        let doc = d.doc.as_ref();
        let doc = doc.map(|x| MediaView::over(crate::DOC_SLOT, &x.array, x.array.disk().made()));
        let card = d.slot.card.as_ref();
        let card = card.map(|x| MediaView::new(crate::MMC_SLOT, x.image()));
        doc.into_iter().chain(card).nth(i)
    }

    fn memory_card_changes(&self) -> Option<u64> {
        self.fab.d.slot.card.as_ref().map(mmc::MmcCard::changes)
    }

    fn memory_card(&self) -> Option<ngfxe_card::Image> {
        self.fab.d.slot.card.as_ref().map(|c| c.image().clone())
    }

    fn disk_changes(&self) -> Option<u64> {
        self.fab.d.doc.as_ref().map(|d| d.array.changes())
    }

    fn disk(&self) -> Option<ngfxe_card::disk::Disk> {
        self.fab.d.doc.as_ref().map(|d| d.array.disk().clone())
    }

    /// The infrared's light, where the board fits a transceiver ([`crate::IR_PORT`]): the characters of its frames.
    /// Then the air of the Bluetooth chip, where it fits one ([`crate::BT_PORT`]): the frames of `ngfxe_bluetooth::air`.
    /// Then the USB connector's, where it has one ([`crate::USB_PORT`]): the frames of `ngfxe_usb::cable`.
    fn host_ports(&self, out: &mut Vec<HostPort>) {
        out.extend(self.port_names().map(|name| HostPort {
            name,
            kind: if name == crate::USB_PORT {
                PortKind::Usb
            } else {
                PortKind::Uart
            },
        }));
    }

    fn port_send(&mut self, port: usize, bytes: &[u8]) -> usize {
        let n = if let Some(light) = self.light(port) {
            light.send(bytes)
        } else if let Some(air) = self.air(port) {
            air.air_in(bytes)
        } else if let Some(pc) = self.socket(port) {
            pc.port.offer(bytes)
        } else {
            return 0;
        };
        self.settle();
        n
    }

    fn port_recv(&mut self, port: usize, out: &mut [u8]) -> usize {
        if let Some(light) = self.light(port) {
            light.recv(out)
        } else if let Some(pc) = self.socket(port) {
            pc.port.collect(out)
        } else {
            self.air(port).map_or(0, |air| air.air_out(out))
        }
    }

    /// The characters the phone has yet to see; for the air `AIR_WAITS` while a frame waits for the chip's time, before
    /// which it takes no other.
    fn port_pending(&self, port: usize) -> u32 {
        let d = &self.fab.d;
        match (self.port_names().nth(port), &d.infrared, &d.bluetooth) {
            (Some(crate::IR_PORT), Some(light), _) => light.pending(),
            (Some(crate::BT_PORT), _, Some(b)) if b.chip.controller.air_waits() => AIR_WAITS,
            _ => 0,
        }
    }

    /// The light while the phone listens to it, the air once the phone has switched its Bluetooth on
    /// ([`Controller::on_air`]).
    fn port_live(&self, port: usize) -> bool {
        let d = &self.fab.d;
        match (self.port_names().nth(port), &d.bluetooth) {
            (Some(crate::IR_PORT), _) => infrared::hears(&d.uarts[infrared::UART]),
            (Some(crate::BT_PORT), Some(b)) => b.chip.controller.on_air(),
            _ => true,
        }
    }

    /// The camera module, where one is fitted ([`mod@crate::camera`]).
    fn cameras(&self) -> usize {
        usize::from(self.fab.d.camera.is_some())
    }

    fn camera(&self, i: usize) -> Option<Camera> {
        let c = self.fab.d.camera.as_deref().filter(|_| i == 0);
        c.map(CameraPins::surface)
    }

    fn set_camera_scene(&mut self, camera: usize, scene: CameraScene) -> bool {
        match self.fab.d.camera.as_deref_mut() {
            Some(c) if camera == 0 => c.sensor.show(scene),
            _ => false,
        }
    }

    fn camera_reads(&self, camera: usize) -> u64 {
        let c = self.fab.d.camera.as_deref().filter(|_| camera == 0);
        c.map_or(0, |c| c.sensor.scene_reads())
    }

    fn camera_large(&self, camera: usize) -> bool {
        let c = self.fab.d.camera.as_deref().filter(|_| camera == 0);
        c.is_some_and(|c| c.sensor.large())
    }

    fn camera_preview(&self, camera: usize, width: u32, height: u32, rgb: &mut [u8]) -> bool {
        let fits = u64::from(width) * u64::from(height) * 3 == rgb.len() as u64 && width > 0 && height > 0;
        match self.fab.d.camera.as_deref().filter(|_| camera == 0 && fits) {
            Some(c) => {
                c.sensor.preview(width, height, rgb);
                true
            }
            None => false,
        }
    }

    fn input(&mut self, input: &Input) -> Applied {
        self.moved(input)
    }

    fn switch(&self, id: u16) -> Option<u8> {
        self.switch_at(id)
    }

    fn waited_us(&self) -> Option<u64> {
        Some(self.rest.waited / (crate::TIME_BASE.master_hz() / 1_000_000))
    }

    fn left_out(&self) -> Option<u64> {
        Some(self.fab.d.side.s.left_out)
    }

    fn sound_stopped(&self) -> bool {
        self.fab.dsp_ended
    }

    fn set_switch(&mut self, switch: Switch) -> bool {
        let Switch::DspLeavesOut(on) = switch else {
            return false;
        };
        self.fab.out_whole(Why::Whole);
        self.fab.dsp_leaves_out = on;
        true
    }

    fn speed_switches(&self) -> &'static [&'static str] {
        &levers::ALL
    }

    fn app_speed_switches(&self) -> &'static [&'static str] {
        &levers::APP
    }

    fn set_speed(&mut self, name: &str, on: bool) -> bool {
        self.set_lever(name, on)
    }

    #[cfg(mpu_xlat)]
    fn take_xlat_caches(&mut self) -> Option<XlatCaches> {
        self.xlat_give()
    }

    #[cfg(mpu_xlat)]
    fn put_xlat_caches(&mut self, caches: XlatCaches) -> Result<(), XlatCaches> {
        self.xlat_put(caches)
    }

    #[cfg(mpu_xlat)]
    fn xlat_queued(&self) -> usize {
        self.xlat_in_flight()
    }

    #[cfg(mpu_xlat)]
    fn xlat_settle(&mut self, budget_us: u64) -> usize {
        self.xlat_wait(budget_us)
    }

    #[cfg(mpu_xlat)]
    fn set_xlat_recording(&mut self, on: bool) {
        self.xlat_record(on);
    }

    #[cfg(mpu_xlat)]
    fn xlat_records(&self) -> usize {
        self.xlat_recorded()
    }

    #[cfg(mpu_xlat)]
    fn xlat_store(&self, key: &Key) -> Option<Vec<u8>> {
        self.xlat_store_out(key)
    }

    #[cfg(mpu_xlat)]
    fn put_xlat_store(&mut self, bytes: &[u8], key: &Key) -> Result<(), &'static str> {
        self.xlat_store_in(bytes, key)
    }

    fn report(&mut self, ask: &ReportAsk<'_>, out: &mut Vec<ReportSection>) {
        if matches!(ask, ReportAsk::Run { .. }) {
            self.fab.out_whole(Why::Whole);
            out.push(ReportSection::of(crate::NODE, self.lines()));
        }
    }
}

/// The DSP's place, for its inspectors.
const DSP_AT: &str = "ape.dsp";

/// What the DSP did on a core of its own ([`crate::beside`]), listed once it went out: how long, and the whole of it.
const SECOND_CORE: [InspectorInfo; 2] = [
    InspectorInfo {
        at: DSP_AT,
        name: names::SECOND_CORE,
        kind: InspectorKind::Counters,
        about: "the engine's DSP on a second core of the host's: how long it ran there",
    },
    InspectorInfo {
        at: DSP_AT,
        name: names::XLAT_REPORT,
        kind: InspectorKind::Report,
        about: "the engine's DSP on a second core of the host's: why it came home, what the line carried",
    },
];

impl Inspect for Omap1Node {
    fn inspectors(&self, out: &mut Vec<InspectorInfo>) {
        if self.two_cores_stats().is_some_and(|s| s.outs != 0) {
            out.extend(SECOND_CORE);
        }
    }

    fn inspect(&self, at: &str, name: &str) -> Option<Inspection> {
        let s = self.two_cores_stats().filter(|s| s.outs != 0 && at == DSP_AT)?;
        match name {
            names::SECOND_CORE => Some(Inspection::Counters(alloc::vec![
                (names::SECOND_CORE_MS, s.away / (crate::TIME_BASE.master_hz() / 1000)),
                (names::SECOND_CORE_LOST, u64::from(s.lost)),
            ])),
            names::XLAT_REPORT => Some(Inspection::Text(self.two_cores_lines().join("\n"))),
            _ => None,
        }
    }
}

/// The machine's node type steps, so this one has the calls; the machine makes them on its first node alone, which
/// this one never is (the assembly refuses it).
impl StepNode for Omap1Node {
    fn clock(&self) -> NodeClock {
        NodeClock {
            steps: self.fab.cx.steps,
            now: self.fab.now(),
        }
    }
    fn end_quiet(&mut self, _lines_stale: bool) {}
    fn may_sleep(&self) -> bool {
        false
    }
    fn jump(&mut self, _k: u64, _why: Jump) {}
    fn powered(&self) -> bool {
        true
    }
    fn power_mode(&self) -> PowerMode {
        PowerMode::On
    }
    fn power_wake(&self) -> PowerWake {
        PowerWake::Never
    }
    fn off_tick(&mut self) -> Option<&'static str> {
        None
    }
    fn power_off(&mut self) -> PowerNote {
        PowerNote::default()
    }
    fn sw_reset(&mut self) -> Option<ResetNote> {
        None
    }
    fn take_stop(&mut self) -> Option<String> {
        None
    }
}
