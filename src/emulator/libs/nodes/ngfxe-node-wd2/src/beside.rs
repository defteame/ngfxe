// SPDX-License-Identifier: MPL-2.0

//! The DSP on a processor core of its own (the switch [`crate::levers::TWO_CORES`], off as built, on in the apps), run
//! ahead in a second node ([`crate::second`]) while this node stays the whole machine: what of it is the WD2 node's own.
//! The common half is `ngfxe_subsys_lead3::beside`, which says how the two stay one machine.
//!
//! The node's own: the DSP's memory as the MCU meets it ([`Fab::beside_meets`]: the window onto its large RAM, the DSP's
//! DMA, whose transfers move words of the memory it is out with, and the ports of a block that is with it), the SDRAM's
//! window, into which the MCU stores with nobody looking, and what must stand still before the DSP goes out
//! ([`NearNode::free`]).

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_cpu_c55x::C55xBus;
use ngfxe_desc::ResolvedNode;
use ngfxe_emu_core::build::{Accel, NodeBuildOptions, Spawner};
use ngfxe_emu_core::line::Lines;
use ngfxe_emu_core::{GateReasons, IrqInputs, Origin, PowerMode, Time};
use ngfxe_part_audio::Mic;
use ngfxe_subsys_lead3::ahead::{Kind, Pace, Rec, Second};
use ngfxe_subsys_lead3::beside::parts::{Body, PAGE};
use ngfxe_subsys_lead3::beside::{ApiRam, Beside, Came, For, Maker, Making, Near, NearNode, TwoCoresStats};
use ngfxe_subsys_lead3::instance::RINGS_READY;

use crate::config::Wd2Options;
use crate::dsp_views::{LARGE_RAM_BYTES, MCU_RAM_WINDOW, MCU_WINDOW_AT, SDRAM_WINDOW_AT, SDRAM_WINDOW_BYTES};
use crate::dsp_xlat::blocks_in;
use crate::fabric::{Fab, ticks};
use crate::node::Wd2Node;
use crate::room::{PLACES, Room};
use crate::second::{Start, Truth, Twin, goes_along, is_dma, mcu_alone, seen_at};
use crate::wire::{Make, Wire, wire};

/// What the second node is built of.
pub(crate) type MadeOf = (ResolvedNode, NodeBuildOptions, Wd2Options);

/// DSPPLL's facts the DSP's clock follows.
type PllMarks = (bool, u16, Option<(u64, u64, u32)>);

/// The common side of a node built of these.
///
/// A frame of its own: what it copies is large, and [`crate::Wd2Builder::build`]'s is large already.
#[inline(never)]
pub(crate) fn boxed(
    (node, machine, knobs): (&ResolvedNode, &NodeBuildOptions, &Wd2Options),
    accel: &Accel,
) -> Box<Beside<Fab>> {
    let own = (
        *node,
        NodeBuildOptions {
            trace: None,
            ..*machine
        },
        quiet_knobs(knobs),
    );
    let api = crate::builder::api_ram(node).map_or_else(
        |_| ApiRam::default(),
        |w| ApiRam {
            mcu: w.mcu,
            dsp: w.dsp.unwrap_or(0),
            bytes: w.bytes,
        },
    );
    Beside::boxed(own, api, PLACES, accel)
}

/// `knobs` for the second node: nothing printed, no part of the phone's that only the machine's node needs.
pub(crate) fn quiet_knobs(knobs: &Wd2Options) -> Wd2Options {
    let mut k = Wd2Options {
        dsp_log: false,
        landmarks: None,
        mic: None,
        mic_sample: false,
        camera: None,
        xlat_profile: None,
        ..knobs.clone()
    };
    k.run.quiet = true;
    k
}

/// Whether `bytes` bytes at `pa` meet the window onto the DSP's large RAM in the MCU's space.
#[inline(always)]
const fn in_window(pa: u32, bytes: u32) -> bool {
    pa.wrapping_sub(MCU_RAM_WINDOW) < LARGE_RAM_BYTES - MCU_WINDOW_AT || MCU_RAM_WINDOW.wrapping_sub(pa) < bytes
}

impl Fab {
    /// The blocks are due at `due`, which may be sooner than they were: the quiet window ends there at the latest.
    pub(crate) fn window_ends_by(&mut self, due: u64) {
        let own = self.window().min(due);
        self.cut.1 = own;
        self.quiet_until = self.quiet_until.min(own);
    }

    /// Whether the MCU's plain access at `pa` has to take the full path, for the DSP is out ([`Fab::beside_meets`]).
    #[inline(always)]
    pub(crate) fn window_away(&self, pa: u32) -> bool {
        self.away && in_window(pa, 1)
    }

    /// Before the MCU's access through the bus to `bytes` bytes at `pa`, a `write` or a read, while the DSP is out. Its
    /// part of this step is still to come, so the access finds what it did in the steps before, as by turns. Where it
    /// meets the DSP's large RAM the DSP comes home first, for its memory is as it was when it left; before a block or
    /// memory the DSP reaches, what waited is performed.
    #[inline(never)]
    pub(crate) fn beside_meets(&mut self, pa: u32, bytes: u32, write: bool) {
        let now = self.cx.now;
        if in_window(pa, bytes) {
            self.beside_memory(now, For::Window as usize);
            self.cx.fx.touch();
            return;
        }
        let Some(api) = self.beside.as_deref().map(Beside::api) else {
            return;
        };
        let off = pa.wrapping_sub(api.mcu);
        if off < api.bytes {
            self.beside_flush(now);
            if write && self.beside.as_deref_mut().is_some_and(|b| b.wrote(off, bytes)) {
                self.cx.fx.touch();
            }
            return;
        }
        let Some(r) = self.dsp.as_deref().map(|d| d.rhea) else {
            return;
        };
        let at = pa.wrapping_sub(r.mcu_base);
        if at >= r.ports * u32::from(r.scale) {
            return;
        }
        let Some((dev, off)) = self.dsp_io(at) else { return };
        if is_dma(dev) {
            // a transfer started from here moves words of the memory the DSP is out with
            self.beside_memory(now, For::Window as usize);
            self.cx.fx.touch();
        } else if goes_along(dev, off) {
            self.beside_flush(now);
            if write
                && !mcu_alone(dev, off)
                && let Some(b) = self.beside.as_deref_mut()
            {
                b.moved();
            }
        }
    }

    /// Before a DMA channel moves `n` elements from or to `at` on, `step` bytes apart in the MCU's space, while the DSP is
    /// out: home first where one meets its large RAM or the API RAM. The SDRAM's words are each read in their step.
    pub(crate) fn beside_dma(&mut self, at: u32, step: u32, n: u64) {
        let Some(api) = self.beside.as_deref().filter(|_| self.away).map(Beside::api) else {
            return;
        };
        let last = at.wrapping_add(step.wrapping_mul(n.saturating_sub(1) as u32));
        let (lo, hi) = (at.min(last), at.max(last).saturating_add(4));
        if in_window(lo, hi - lo) || (lo < api.mcu + api.bytes && api.mcu < hi) {
            let now = self.cx.now;
            self.beside_memory(now, For::Window as usize);
            self.cx.fx.touch();
        }
    }
}

impl Near for Fab {
    type Far = Twin;
    type Own = MadeOf;
    type Marks = PllMarks;
    const STEP_HZ: u64 = crate::TIME_BASE.step_hz();
    /// At its first half millisecond of work.
    const AT_WORK_US: u64 = 0;

    #[inline]
    fn beside(&self) -> Option<&Beside<Fab>> {
        self.beside.as_deref()
    }

    #[inline]
    fn beside_at(&mut self) -> &mut Option<Box<Beside<Fab>>> {
        &mut self.beside
    }

    #[inline]
    fn away(&self) -> bool {
        self.away
    }

    fn set_away(&mut self, away: bool) {
        self.away = away;
    }

    #[inline]
    fn now(&self) -> u64 {
        self.cx.now
    }

    #[inline]
    fn set_now(&mut self, step: u64) {
        self.cx.now = step;
    }

    #[inline]
    fn touched(&self) -> bool {
        self.cx.fx.touched()
    }

    #[inline]
    fn untouch(&mut self) {
        let _ = self.cx.fx.take_touched();
    }

    #[inline]
    fn clean(&self) -> bool {
        self.nothing_pending()
    }

    #[inline]
    fn window(&self) -> u64 {
        if self.quiet_until == self.cut.0 {
            self.cut.1
        } else {
            self.quiet_until
        }
    }

    #[inline]
    fn cut(&mut self, due: u64) {
        let own = self.window();
        if due < own {
            self.cut = (due, own);
            self.quiet_until = due;
        } else {
            self.cut = (u64::MAX, u64::MAX);
            self.quiet_until = own;
        }
    }

    fn access(&mut self, r: &Rec) -> u16 {
        let at = Origin {
            pc: r.pc,
            lr: 0,
            mode: 0,
        };
        self.running = true;
        let v = match r.kind {
            Kind::PortRead => self.dsp_port(r.at as u16, None, r.pc),
            Kind::PortWrite => self.dsp_port(r.at as u16, Some(r.value as u16), r.pc),
            Kind::Read => C55xBus::read(self, r.at, at).ok(),
            _ => C55xBus::write(self, r.at, r.value as u16, at).ok().map(|()| 0),
        };
        if let Some(d) = self.dsp.as_deref_mut() {
            d.wait = 0;
        }
        self.running = false;
        v.expect("an access the core made")
    }

    #[inline]
    fn unseen(word: u32) -> bool {
        crate::dsp_views::in_sdram(ngfxe_emu_bus::words::byte_of(word))
    }

    fn truth(&self, word: Option<u32>) -> Option<Box<Truth>> {
        let d = &*self.d;
        let page = word
            .map(ngfxe_emu_bus::words::byte_of)
            .filter(|b| crate::dsp_views::in_sdram(*b))
            .and_then(|b| self.dsp_place(b));
        Some(Box::new(Truth {
            step: self.cx.now,
            ctsi: d.ctsi.clone(),
            side: d.lle.clone()?,
            mmi: d.lead3mmi.clone(),
            dspmif: d.dspmif.clone(),
            codec: d.sound.codec.clone(),
            net: d.net.twin()?,
            audio: d.uem.codec_control(),
            voice: self.voice_link(),
            lport: d.voice_port(),
            api: self.mem.stores.bytes(d.api_ram).to_vec(),
            sdram: page.map_or((0, Vec::new()), |(s, off)| {
                let at = off & !(PAGE - 1);
                (at, self.mem.stores.bytes(s)[at as usize..(at + PAGE) as usize].to_vec())
            }),
            mic: None,
        }))
    }

    fn with_mic(&self, truth: &mut Truth) {
        truth.mic = Some(self.d.mic.clone());
    }

    fn take_body(&mut self, body: Body) -> Came {
        let pages = self.second_memory(&body);
        Came {
            agent: body.agent,
            pages,
            made: blocks_in(&body.blocks),
            blocks: body.blocks,
            taken: body.taken,
        }
    }

    fn dsp_lines(&self) -> IrqInputs {
        crate::dsp::lines(self)
    }

    fn marks(&self) -> PllMarks {
        let p = &self.d.dsppll;
        (
            p.locked,
            p.pllcr,
            p.lle.as_deref().map(|l| (l.rate_num, l.rate_den, l.ref_hz)),
        )
    }

    fn air(&self) -> Option<u64> {
        self.d.lle.as_deref()?.cell.as_deref()?.bts.next_due()
    }

    fn air_sum(&self) -> u64 {
        let Some(c) = self.d.lle.as_deref().and_then(|l| l.cell.as_deref()) else {
            return 0;
        };
        // FNV-1a
        let mut h = 0xCBF2_9CE4_8422_2325_u64;
        for tn in 0..8 {
            for &bit in &c.bts.burst(tn).bits {
                h = (h ^ u64::from(bit)).wrapping_mul(0x0100_0000_01B3);
            }
        }
        h
    }

    fn converters(&self) -> u16 {
        self.d.uem.codec_control()
    }

    #[inline]
    fn mic(&self) -> &Mic {
        &self.d.mic
    }

    fn mic_mut(&mut self) -> &mut Mic {
        &mut self.d.mic
    }
}

impl NearNode for Wd2Node {
    type Bus = Fab;
    /// The MDI's cursors before the run.
    type Before = Option<(u16, u16)>;

    #[inline]
    fn bus(&self) -> &Fab {
        &self.fab
    }

    #[inline]
    fn bus_mut(&mut self) -> &mut Fab {
        &mut self.fab
    }

    #[inline]
    fn dsp_gate(&self) -> Option<GateReasons> {
        Some(self.dsp.lead3()?.agent.gate())
    }

    #[inline]
    fn dsp_done(&self) -> Option<u64> {
        Some(self.dsp.lead3()?.agent.core().instret())
    }

    fn dsp_given(&self) -> IrqInputs {
        self.dsp.lead3().map_or(IrqInputs::NONE, |a| a.agent.lines())
    }

    #[inline]
    fn blocks_phase(&mut self) {
        self.fab.device_phase(false);
    }

    /// With power, its rings on, not held, no reset of the chip asked.
    fn fits(&self) -> bool {
        let d = &self.fab.d;
        d.uem.power_state() == PowerMode::On
            && !d.chip_reset.asked
            && d.ctsi.system_select() & RINGS_READY != 0
            && !d.dsp_hold.held()
    }

    /// Its own DMA is the machine's node's (`crate::dma`), which moves words of the memory it goes out with: a port of the
    /// DMA's brings it home, and there it stays while a transfer runs.
    fn free(&self) -> bool {
        let f = &*self.fab;
        let (Some(a), Some(d)) = (self.dsp.lead3(), f.dsp.as_deref()) else {
            return false;
        };
        !f.lead.busy
            && f.d.lle.as_deref().is_some_and(|l| l.dma.due() == u64::MAX)
            && f.d.dsppll.locked
            && !f.cx.fx.tracing()
            && d.steps.is_none()
            && d.reg_log.is_none()
            && !d.code_owed()
            && a.observer.is_none()
            && !a.agent.core().stalled()
            && f.stop.is_none()
            && f.tap.as_deref().is_none_or(|t| t.file.is_none())
    }

    fn sample_dsp(&mut self) {
        self.dsp.sample(&self.fab);
        self.dsp.follow(&mut self.agents[1], Time(ticks(self.fab.cx.now)));
    }

    fn refresh(&mut self) {
        self.refresh_agents();
    }

    fn before_run(&mut self) -> Option<(u16, u16)> {
        self.fab.mdi_before()
    }

    fn after_run(&mut self, before: Option<(u16, u16)>) {
        self.fab.mdi_after(before);
        self.fab.drain();
    }

    fn run_step(&mut self, step: u64) {
        let end = Time(ticks(step + 1));
        let _ = self.dsp.run_to(&mut self.fab, end, end);
        self.refresh_agents();
    }

    fn second_order(&self, own: &MadeOf, m: Making) -> Option<Vec<u8>> {
        let mut made = Make {
            board: String::from(own.0.board.id),
            xlat: self.dsp.lead3().is_some_and(|a| a.xlat.is_some()),
            levers: self.fab.levers,
            making: m,
            mailbox: own.2.mailbox,
            air: own.2.air,
            net: self.fab.d.net.facts()?,
        };
        Some(made.bytes())
    }

    fn second_wire(&self) -> Wire {
        wire()
    }

    fn second_maker(&self, own: &MadeOf, m: Making) -> Option<Maker<Fab>> {
        let (made_of, net) = (own.clone(), self.fab.d.net.twin()?);
        let xlat = self.dsp.lead3().is_some_and(|a| a.xlat.is_some());
        let (levers, spawn) = (self.fab.levers, self.spawn.clone());
        Some(Box::new(move || {
            Wd2Node::twin(&made_of, net, levers, (xlat, spawn, m.places), m.pace())
        }))
    }

    #[inline(never)]
    fn start(&self, list: bool) -> Option<(Box<Start>, u64)> {
        let f = &*self.fab;
        let _ = self.dsp.lead3()?;
        let mut truth = f.truth(None)?;
        f.with_mic(&mut truth);
        let at = SDRAM_WINDOW_AT as usize;
        truth.sdram = (
            SDRAM_WINDOW_AT,
            f.mem.stores.bytes(f.sdram_store())[at..at + SDRAM_WINDOW_BYTES as usize].to_vec(),
        );
        let blocks = if list { self.second_list() } else { Vec::new() };
        let told = blocks_in(&blocks);
        let body = Body {
            blocks,
            ..self.second_body()
        };
        Some((
            Box::new(Start {
                body,
                truth,
                steps: f.cx.steps,
            }),
            told,
        ))
    }

    fn gone(&mut self) {
        let a = &mut self.agents[1];
        a.domain.gate.hold(GateReasons::IDLE);
        a.local = Time(ticks(self.fab.cx.now));
    }

    fn take_core(&mut self, came: Came) {
        let Some(a) = self.dsp.lead3_mut() else { return };
        for (k, off) in came.pages {
            for r in seen_at(k, off).into_iter().flatten() {
                a.agent.invalidate_code(r);
            }
        }
        a.agent.restore(&came.agent);
        self.keep_second(&came.blocks);
        if let Some(d) = self.fab.dsp.as_deref_mut() {
            d.wait = 0;
        }
        let t = Time(ticks(self.fab.cx.now));
        self.dsp.follow(&mut self.agents[1], t);
    }
}

impl Wd2Node {
    /// What the DSP on a core of its own did, for the report: nothing where it never went out.
    #[must_use]
    pub fn two_cores_lines(&self) -> Vec<String> {
        self.beside_lines()
    }

    /// What the DSP on a core of its own did so far ([`crate::levers::TWO_CORES`]).
    #[must_use]
    pub fn two_cores_stats(&self) -> TwoCoresStats {
        self.beside_stats()
    }

    /// The host lends the DSP `lines` to a core with memory of its own, as `Accel`'s at the build. False in a node whose DSP
    /// has no core of its own.
    pub fn lend_line(&mut self, lines: Lines) -> bool {
        let Some(b) = self.fab.beside.as_deref_mut() else {
            return false;
        };
        b.lend(lines);
        true
    }

    /// The second node of `made_of`, just built, with `net` for its network; `None` where none can be.
    pub(crate) fn twin(
        (node, machine, knobs): &MadeOf,
        net: Box<dyn ngfxe_bts::Network>,
        levers: crate::levers::Levers,
        (xlat, spawn, places): (bool, Option<Spawner>, u32),
        pace: Pace,
    ) -> Option<Second<Twin>> {
        let mut twin = crate::Wd2Builder::second(node, machine, knobs, net).ok()?;
        twin.fab.beside = None;
        twin.fab.second = Some(Box::default());
        twin.spawn = spawn;
        twin.fab.levers = levers;
        twin.room = Room::new(places);
        if xlat {
            let _ = twin.set_dsp_xlat(true);
        }
        Some(Second::new(Box::new(Twin(twin)), pace))
    }

    /// Turns the switch, or a part of it for the tests ([`NearNode::beside_set`]), and the quiet window begins anew.
    pub(crate) fn set_beside(&mut self, part: &str, on: bool) -> bool {
        let known = self.beside_set(part, on);
        if known {
            self.fab.quiet_until = 0;
            self.fab.cut = (u64::MAX, u64::MAX);
        }
        known
    }
}
