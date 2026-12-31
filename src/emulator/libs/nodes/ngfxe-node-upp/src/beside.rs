// SPDX-License-Identifier: MPL-2.0

//! The DSP on a processor core of its own (the switch [`crate::surface::speed::TWO_CORES`], off as built), run ahead in
//! a second node ([`crate::second`]) while this node stays the whole machine: what of it is the UPP node's own. The
//! common half is `ngfxe_subsys_lead3::beside`, which says how the two stay one machine.
//!
//! The apps turn it on where this node is one of several (`UppNode`'s `app_speed_switches`): there the DSP takes its
//! turns beside another processor's work, on a board of one node it has the machine's core nearly to itself.
//!
//! The node's own: the DSP's memory as the MCU meets it ([`Fab::beside_meets`]: a window onto a bank the DSP holds, the
//! word that hands banks over, a command to the flash the DSP executes from, the megacell's DMA, BRAIN's channels), and
//! what must stand still before the DSP goes out ([`NearNode::free`]). While the DSP is out the MCU's view has the API
//! RAM as a device's, so that its loads there take the full path too, and nothing passes them by. An instruction the MCU
//! fetches from a bank the DSP holds is not looked at: no program does it.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_bts::Network;
use ngfxe_cpu_c55x::C55xBus;
use ngfxe_emu_bus::kind;
use ngfxe_emu_core::build::{Accel, BootState, LaidMedia, NodeBuildOptions, Spawner};
use ngfxe_emu_core::line::Lines;
use ngfxe_emu_core::{GateReasons, IrqInputs, Origin, RegionKind, Time, Width};
use ngfxe_ip_upp::brain::BrainDma;
use ngfxe_part_audio::Mic;
use ngfxe_subsys_lead3::ahead::{Kind, Pace, Rec, Second};
use ngfxe_subsys_lead3::beside::parts::Body;
use ngfxe_subsys_lead3::beside::{ApiRam, Beside, Came, For, Maker, Making, Near, NearNode, TwoCoresStats};

use crate::board::BoardFacts;
use crate::config::{CameraChoice, MemoryMap, PanelChoice, UppOptions};
use crate::devs::id;
use crate::fabric::Fab;
use crate::lle::one_fabric::{DspTiming, RINGS_READY, RingsGate, Role};
use crate::node::{UppNode, ticks};
use crate::second::{Start, Truth, Twin, mcu_alone};
use crate::slot::DspSlot;
use crate::wire::{Make, Wire, wire};

/// What the second node is built of.
#[derive(Clone)]
pub struct MadeOf {
    pub(crate) facts: Box<BoardFacts>,
    pub(crate) knobs: Box<UppOptions>,
    /// Where the MCU's program starts; it never runs there.
    pub(crate) entry: u32,
    pub(crate) spawn: Option<Spawner>,
}

impl MadeOf {
    /// Of a node's own `facts` and `knobs`: nothing printed, no part of the phone's that only the machine's node needs.
    #[inline(never)]
    pub(crate) fn of(facts: &BoardFacts, knobs: &UppOptions, entry: u32, spawn: Option<Spawner>) -> MadeOf {
        let mut k = Box::new(knobs.clone());
        k.run = ngfxe_emu_instruments::knobs::RunKnobs::default();
        k.run.quiet = true;
        k.osmo = false;
        k.dsp_log = false;
        k.landmarks = None;
        k.panel = PanelChoice::None;
        k.camera = CameraChoice::None;
        k.cover = None;
        k.cover_suite = None;
        k.accessory = None;
        k.rtc = None;
        k.mic = None;
        k.mic_sample = false;
        k.null_dsp_agent = false;
        k.dsp_xlat_profile = None;
        MadeOf {
            facts: Box::new(facts.clone()),
            knobs: k,
            entry,
            spawn,
        }
    }
}

/// The switches of the machine's node the second one runs by.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) struct Ways {
    /// Its DSP's code is translated.
    pub(crate) xlat: bool,
    /// The quiet ports ([`UppNode::set_quiet_ports`]).
    pub(crate) quiet_ports: bool,
    /// The wait-loop skip ([`UppNode::set_spin_skip`]).
    pub(crate) spin_skip: bool,
}

/// DSPPLL's facts the DSP's clock follows.
type PllMarks = (bool, u16, Option<(u64, u64, u32)>);

/// The most places the second node's translator fills before it begins anew: no bound of its own on this node.
const PLACES: u32 = u32::MAX;

/// The common side of the node `n`, just built of `knobs`.
#[inline(never)]
pub(crate) fn boxed(n: &UppNode, knobs: &UppOptions, accel: &Accel) -> Box<Beside<Fab>> {
    let own = MadeOf::of(&n.facts, knobs, n.boot.entry, accel.spawn.clone());
    Beside::boxed(own, n.fab.api_ram(), PLACES, accel)
}

impl Fab {
    /// The API RAM as both processors have it.
    fn api_ram(&self) -> ApiRam {
        let at = |d: &crate::lle::one_fabric::Lead3Instance| {
            let (i, (r, _)) = d.regions().enumerate().find(|(_, (_, role))| *role == Role::Api)?;
            Some(ApiRam {
                mcu: d.mcu_of(i as u8, r.base)?,
                dsp: r.base,
                bytes: r.size,
            })
        };
        self.dsp.as_deref().and_then(at).unwrap_or_default()
    }

    /// Puts the API RAM's region in the MCU's view to `kind`.
    fn lend_api(&mut self, kind: RegionKind) {
        let api = self.ids.mdi;
        let at = |r: &ngfxe_emu_bus::Region| r.backing.is_some_and(|b| b.store == api);
        for i in 0..self.view.regions().len() {
            if at(&self.view.regions()[i]) {
                self.view.lend_kind(i as u8, kind);
            }
        }
    }

    /// Whether MCU address `pa` lies in the API RAM.
    #[inline]
    fn in_api(&self, pa: u32) -> bool {
        self.beside.as_deref().is_some_and(|b| {
            let api = b.api();
            pa.wrapping_sub(api.mcu) < api.bytes
        })
    }

    /// Before the MCU's access through the bus to `bytes` bytes at `pa`, a `write` or a read, while the DSP is out. Its
    /// part of this step is still to come, so the access finds what it did in the steps before, as by turns. Where it
    /// meets the DSP's own memory, or what hands that over, the DSP comes home first, for its memory is as it was when it
    /// left; before a block or memory the DSP reaches, what waited is performed.
    #[inline(never)]
    pub(crate) fn beside_meets(&mut self, pa: u32, bytes: u32, write: bool) {
        let now = self.cx.now;
        if self.in_api(pa) {
            let off = self.beside.as_deref().map_or(0, |b| pa.wrapping_sub(b.api().mcu));
            self.beside_flush(now);
            if write && self.beside.as_deref_mut().is_some_and(|b| b.wrote(off, bytes)) {
                self.cx.fx.touch();
            }
            return;
        }
        let Some((dev, off)) = self
            .view
            .region_at(pa)
            .and_then(|i| self.view.region(i))
            .and_then(|r| Some((r.dev?, pa.wrapping_sub(r.base))))
        else {
            return;
        };
        let home = match dev {
            id::DSP_BANKS_BIG | id::DSP_BANKS_SMALL => self.held_at(pa).is_none(),
            id::NOR | id::DSPMIF => write,
            // a transfer started from here moves words of the memory the DSP is out with
            id::LLE_DMA => true,
            _ => false,
        };
        if home {
            self.beside_memory(now, For::Window as usize);
            self.cx.fx.touch();
            return;
        }
        let shared = match dev {
            id::CTSI | id::LEAD3MMI | id::DSPMIF => true,
            id::UIF => ngfxe_ip_upp::uif::codec::owns(off),
            d => id::is_lle(d) || id::PLL.contains(&d),
        };
        if shared {
            self.beside_flush(now);
            if write
                && !mcu_alone(dev, off)
                && let Some(b) = self.beside.as_deref_mut()
            {
                b.moved();
            }
        }
    }

    /// The MCU's load of `w` at `pa` while the DSP is out, before the bus: answered here where it is the API RAM's, plain
    /// memory the view has as a device's meanwhile.
    #[cold]
    #[inline(never)]
    pub(crate) fn beside_read(&mut self, pa: u32, w: Width) -> Option<u32> {
        self.beside_meets(pa, u32::from(w.bytes()), false);
        if !self.away || !self.in_api(pa) {
            return None;
        }
        // no waiting loop rests on a word the DSP writes
        self.watch.foul |= self.watch.on;
        let r = self.view.region_at(pa).and_then(|i| self.view.region(i))?;
        let b = r.backing?;
        let n = usize::from(w.bytes());
        let at = b.offset.wrapping_add((pa & !(n as u32 - 1)).wrapping_sub(r.base)) as usize;
        let v = self
            .stores
            .bytes(b.store)
            .get(at..at + n)
            .map_or(0, |b| b.iter().fold(0, |v, &x| (v << 8) | u32::from(x)));
        self.view.counters_mut().n_reads += 1;
        Some(v)
    }

    /// Before the MCU's store of `w` at `pa` while the DSP is out ([`Fab::beside_meets`]); the API RAM is memory again
    /// for it. Returns the RF die's reset pin's level, for [`Fab::beside_wrote`].
    #[cold]
    #[inline(never)]
    pub(crate) fn beside_writes(&mut self, pa: u32, w: Width) -> Option<bool> {
        self.beside_meets(pa, u32::from(w.bytes()), true);
        if self.away && self.in_api(pa) {
            self.lend_api(kind::RAM);
        }
        self.rf_reset()
    }

    /// After that store: a pin that reset the RF die, or a channel of BRAIN's started over memory the DSP is out with.
    #[cold]
    #[inline(never)]
    pub(crate) fn beside_wrote(&mut self, pa: u32, reset: Option<bool>) {
        if !self.away {
            return;
        }
        if self.in_api(pa) {
            self.lend_api(kind::MMIO);
            return;
        }
        if self.rf_reset() != reset
            && let Some(b) = self.beside.as_deref_mut()
        {
            b.moved();
        }
        if self.brain_shares() {
            let now = self.cx.now;
            self.beside_memory(now, For::Window as usize);
            self.cx.fx.touch();
        }
    }

    /// Where another master or an instrument reaches the space while the DSP is out: it comes home first.
    #[inline]
    pub(crate) fn beside_whole(&mut self) {
        if self.away {
            let now = self.cx.now;
            self.beside_memory(now, For::Settle as usize);
            self.cx.fx.touch();
        }
    }

    /// The level of the pin that resets the RF die, on a board with one.
    fn rf_reset(&self) -> Option<bool> {
        let (pin, _) = self.d.lle.as_deref()?.rf.reset?;
        Some(self.d.pup.out(pin))
    }

    /// Whether a channel of BRAIN's DMA moves bytes of the API RAM or of a bank the DSP holds.
    fn brain_shares(&self) -> bool {
        self.brain.dma.iter().filter(|c| c.active).any(|c| {
            let (lo, hi) = reach(c);
            [lo, hi].into_iter().any(|pa| {
                self.in_api(pa)
                    || (self.held_at(pa).is_none()
                        && self
                            .view
                            .region_at(pa)
                            .and_then(|i| self.view.region(i))
                            .is_some_and(|r| matches!(r.dev, Some(id::DSP_BANKS_BIG | id::DSP_BANKS_SMALL))))
            })
        })
    }
}

/// The first and the last byte of memory channel `c` moves in all.
fn reach(c: &BrainDma) -> (u32, u32) {
    let w = u32::from(c.width);
    let from = c.ram.wrapping_sub(c.done.wrapping_mul(w));
    (from, from.wrapping_add(c.total.max(1).wrapping_mul(w)).wrapping_sub(1))
}

impl Near for Fab {
    type Far = Twin;
    type Own = MadeOf;
    type Marks = PllMarks;
    const STEP_HZ: u64 = crate::TIME_BASE.step_hz();
    /// The work of a call goes on without a rest from before its ringing to its end. What a person does is shorter: a
    /// tap's or a key's click takes up to 164 ms, a digit's tone on the closed 9500 up to 302, the longest after any
    /// press, and at rest the network's pages take 30 ms each, two a second \[I: counted in the 7710's and the 9500's
    /// scenes\].
    const AT_WORK_US: u64 = 350_000;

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
        if self.away != away {
            self.lend_api(if away { kind::MMIO } else { kind::RAM });
        }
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
        if self.st.quiet_until == self.cut.0 {
            self.cut.1
        } else {
            self.st.quiet_until
        }
    }

    #[inline]
    fn cut(&mut self, due: u64) {
        let own = self.window();
        if due < own {
            self.cut = (due, own);
            self.st.quiet_until = due;
        } else {
            self.cut = (u64::MAX, u64::MAX);
            self.st.quiet_until = own;
        }
    }

    fn access(&mut self, r: &Rec) -> u16 {
        let at = Origin {
            pc: r.pc,
            lr: 0,
            mode: 0,
        };
        let v = match r.kind {
            Kind::PortRead => self.dsp_port(r.at as u16, None, r.pc),
            Kind::PortWrite => self.dsp_port(r.at as u16, Some(r.value as u16), r.pc),
            Kind::Read => C55xBus::read(self, r.at, at).ok(),
            _ => C55xBus::write(self, r.at, r.value as u16, at).ok().map(|()| 0),
        };
        if let Some(d) = self.dsp.as_deref_mut() {
            d.wait = 0;
        }
        v.expect("an access the core made")
    }

    /// None: the MCU's stores to a bank the DSP holds bring it home.
    #[inline]
    fn unseen(_: u32) -> bool {
        false
    }

    fn truth(&self, _: Option<u32>) -> Option<Box<Truth>> {
        let d = &*self.d;
        Some(Box::new(Truth {
            step: self.cx.now,
            ctsi: Box::new(d.ctsi.clone()),
            lle: d.lle.clone()?,
            mmi: d.mmi.clone(),
            dspmif: d.dspmif.clone(),
            pll: Box::new(d.pll.clone()),
            net: d.net.twin()?,
            audio: d.uem.codec_control(),
            api: self.stores.bytes(self.ids.mdi).to_vec(),
            mic: None,
        }))
    }

    fn with_mic(&self, truth: &mut Truth) {
        truth.mic = Some(self.d.mic.clone());
    }

    fn take_body(&mut self, body: Body) -> Came {
        let own = self.own_parts();
        let pages = self.second_memory(&own, &body);
        // the MCU executes from a bank it is handed: what the DSP wrote there meanwhile is code owed to it
        for &(k, off) in &pages {
            let p = own[k];
            let to = (off + ngfxe_subsys_lead3::beside::parts::PAGE).min(p.bytes);
            self.owe_arm_code(p.store, (p.at + off, p.at + to));
        }
        Came {
            agent: body.agent,
            pages,
            made: 0,
            blocks: body.blocks,
            taken: body.taken,
        }
    }

    fn dsp_lines(&self) -> IrqInputs {
        crate::lle::dsp_lines(self)
    }

    fn marks(&self) -> PllMarks {
        let p = &self.d.pll[0];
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

impl NearNode for UppNode {
    type Bus = Fab;
    /// The MDI's cursors before the run.
    type Before = (u16, u16);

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
        Some(self.lle.as_deref()?.agent.gate())
    }

    #[inline]
    fn dsp_done(&self) -> Option<u64> {
        Some(self.lle.as_deref()?.agent.core().instret())
    }

    fn dsp_given(&self) -> IrqInputs {
        self.lle.as_deref().map_or(IrqInputs::NONE, |a| a.agent.lines())
    }

    #[inline]
    fn blocks_phase(&mut self) {
        let _ = self.fab.device_phase(false);
    }

    /// With power, its rings on, not held, no reset it has not seen.
    fn fits(&self) -> bool {
        let f = &*self.fab;
        f.power.on
            && f.d.ctsi.system_select() & RINGS_READY != 0
            && f.d
                .dspmif
                .dsp_nets()
                .is_some_and(|n| !n.hold && self.lle.as_deref().is_some_and(|a| n.resets == a.agent.resets_seen()))
    }

    /// The megacell's DMA and the voice bus are the machine's node's, which move words of the memory it goes out with or
    /// another node's; the die answers as its array; the DSP runs as every phone's does, with no instrument on it.
    fn free(&self) -> bool {
        let f = &*self.fab;
        let (Some(a), Some(d), Some(l)) = (self.lle.as_deref(), f.dsp.as_deref(), f.d.lle.as_deref()) else {
            return false;
        };
        !f.lead.on
            && l.dma_due() == u64::MAX
            && l.voice.as_deref().is_none_or(|p| p.due() == u64::MAX)
            && f.d.pll[0].locked
            && !f.nor_busy()
            && f.d.nor.transparent()
            && !f.brain_shares()
            && !d.code_owed()
            && !a.agent.stalled()
            && f.cx.fx.pending_abort().is_none()
            && !f.qp.armed()
            && self.plain_dsp()
    }

    fn sample_dsp(&mut self) {
        let t = Time(ticks(self.fab.cx.now));
        self.unpark_nops();
        self.sample_lle(t);
    }

    fn refresh(&mut self) {
        self.refresh_agents();
    }

    fn before_run(&mut self) -> (u16, u16) {
        let f = &mut *self.fab;
        let before = f.d.mdi.dsp_cursors(f.stores.bytes(f.ids.mdi));
        let now = f.cx.now;
        f.tap_bracket(now, false);
        before
    }

    fn after_run(&mut self, before: (u16, u16)) {
        let f = &mut *self.fab;
        let now = f.cx.now;
        f.tap_bracket(now, true);
        f.mdi_after(before, now);
        f.drain();
        f.take_trace();
    }

    fn run_step(&mut self, step: u64) {
        let _ = self.run_lle(Time(ticks(step + 1)));
        self.refresh_agents();
    }

    fn second_order(&self, own: &MadeOf, m: Making) -> Option<Vec<u8>> {
        let mut made = Make {
            board: String::from(own.facts.board_id),
            ways: self.ways(),
            making: m,
            mailbox: own.knobs.mailbox,
            fabric: match own.knobs.memory {
                MemoryMap::OneFabric(c) => (c.boot_alias, c.top_bank),
                MemoryMap::Hle => return None,
            },
            air: own.knobs.air,
            net: self.fab.d.net.facts()?,
        };
        Some(made.bytes())
    }

    fn second_wire(&self) -> Wire {
        wire()
    }

    fn second_maker(&self, own: &MadeOf, m: Making) -> Option<Maker<Fab>> {
        let (made_of, net, ways) = (own.clone(), self.fab.d.net.twin()?, self.ways());
        Some(Box::new(move || UppNode::twin(&made_of, net, ways, m.pace())))
    }

    #[inline(never)]
    fn start(&self, list: bool) -> Option<(Box<Start>, u64)> {
        let f = &*self.fab;
        let _ = self.lle.as_deref()?;
        let mut truth = f.truth(None)?;
        f.with_mic(&mut truth);
        let flash = if list || f.flash_stale {
            f.flash_window()
        } else {
            Vec::new()
        };
        Some((
            Box::new(Start {
                body: self.second_body(),
                truth,
                steps: f.cx.steps,
                flash,
            }),
            0,
        ))
    }

    fn gone(&mut self) {
        self.fab.flash_stale = false;
        let a = &mut self.agents[1];
        a.domain.gate.hold(GateReasons::IDLE);
        a.local = Time(ticks(self.fab.cx.now));
    }

    fn take_core(&mut self, came: Came) {
        let f = &mut *self.fab;
        let seen = f.seen_at(&f.own_parts(), &came.pages);
        if let Some(d) = f.dsp.as_deref_mut() {
            d.wait = 0;
        }
        let t = Time(ticks(f.cx.now));
        let Some(a) = self.lle.as_deref_mut() else { return };
        for r in seen {
            a.agent.invalidate_code(r);
        }
        a.agent.restore(&came.agent);
        a.follow(&mut self.agents[1], t);
    }
}

impl UppNode {
    /// What the second node takes of this one's switches.
    fn ways(&self) -> Ways {
        Ways {
            xlat: self.lle.as_deref().is_some_and(|a| a.xlat.is_some()),
            quiet_ports: self.fab.quiet_ports,
            spin_skip: self.spin_skip,
        }
    }

    /// Whether the DSP runs as a phone's does: no instrument on it, its accesses untraced, its timing and its rings' gate
    /// the die's.
    fn plain_dsp(&self) -> bool {
        let f = &*self.fab;
        let (Some(a), Some(d)) = (self.lle.as_deref(), f.dsp.as_deref()) else {
            return false;
        };
        a.observer.is_none()
            && d.steps.is_none()
            && d.reg_log.is_none()
            && d.timing == DspTiming::UPP8M
            && d.rings == RingsGate::Run
            && f.tap.as_deref().is_none_or(|t| t.file.is_none())
            && !f.cx.fx.tracing()
            && f.obs.probe.get().is_none()
            && f.d.inject.is_none()
            && f.ctsi_due_late == 0
            && matches!(f.d.dsp, DspSlot::Lle)
    }

    /// What the DSP on a core of its own did, for the report: nothing where it never went out.
    #[must_use]
    pub fn two_cores_lines(&self) -> Vec<String> {
        self.beside_lines()
    }

    /// What the DSP on a core of its own did so far ([`crate::surface::speed::TWO_CORES`]).
    #[must_use]
    pub fn two_cores_stats(&self) -> TwoCoresStats {
        self.beside_stats()
    }

    /// The host lends the DSP `lines` to a core with memory of its own, as `Accel`'s at the build. False in a node whose
    /// DSP has no core of its own.
    pub fn lend_line(&mut self, lines: Lines) -> bool {
        let Some(b) = self.fab.beside.as_deref_mut() else {
            return false;
        };
        b.lend(lines);
        true
    }

    /// The second node of `made_of`, with `net` for its network; `None` where none can be.
    #[inline(never)]
    pub(crate) fn twin(made_of: &MadeOf, net: Box<dyn Network>, ways: Ways, pace: Pace) -> Option<Second<Twin>> {
        let mut knobs = made_of.knobs.clone();
        knobs.dsp_xlat = ways.xlat;
        let die = alloc::vec![0xFF; made_of.facts.flash_bytes as usize].into_boxed_slice();
        let accel = Accel {
            spawn: made_of.spawn.clone(),
            core: None,
            line: None,
        };
        let mut twin = UppNode::build(
            &made_of.facts,
            &NodeBuildOptions::default(),
            &knobs,
            net,
            LaidMedia::one(crate::surface::NOR, die),
            BootState::at(made_of.entry),
            &accel,
        )
        .ok()?;
        let _ = twin.set_mcu_xlat(crate::mcu_xlat::McuXlatMode::Off);
        twin.fab.beside = None;
        twin.fab.second = Some(Box::default());
        twin.fab.quiet_ports = ways.quiet_ports;
        twin.spin_skip = ways.spin_skip;
        // it waits for what the machine's node does, never for a step
        twin.lle.as_deref_mut()?.parking = false;
        Some(Second::new(Box::new(Twin(twin)), pace))
    }

    /// The device phase at the step's end, the DSP's part of it too where it may go out ([`NearNode::beside_phase`]).
    #[inline(always)]
    pub(crate) fn step_phase(&mut self) -> crate::fabric::Moved {
        if self.fab.split {
            self.beside_phase();
            return crate::fabric::Moved::Any;
        }
        self.fab.device_phase(false)
    }

    /// Turns the switch, or a part of it for the tests ([`NearNode::beside_set`]), and the quiet window begins anew.
    pub(crate) fn set_beside(&mut self, part: &str, on: bool) -> bool {
        let known = self.beside_set(part, on);
        if known {
            let f = &mut *self.fab;
            f.st.quiet_until = 0;
            f.cut = (u64::MAX, u64::MAX);
            if part.is_empty() {
                f.split = on;
            }
        }
        known
    }
}
