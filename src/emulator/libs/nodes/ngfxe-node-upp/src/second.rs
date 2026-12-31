// SPDX-License-Identifier: MPL-2.0

//! The DSP's own node beside the machine's ([`crate::beside`]): a second [`UppNode`] in which only the DSP runs, on
//! copies of the blocks its ports reach, ahead of the machine's node (`ngfxe_subsys_lead3::ahead`).
//!
//! Its own memory goes with it: the internal RAM and every bank `DSP_DMIfCtrlR2` gives to it; a bank the MCU holds is
//! not here. So does the flash window as it was when the DSP went out: a command of the MCU's to the die brings the DSP
//! home first. Every access to the API RAM is recorded, as is every access to a port. The blocks that go with it are the
//! CTSI, those only the DSP reaches ([`LleDevs`], the RF die among them), the PLLs, DSPMIF, LEAD3MMI and a copy of the
//! network ([`ngfxe_bts::Network::twin`]), so it hears what the machine's receiver will hear. A port of any other block,
//! the megacell's DMA, a voice bus started and an access to a bank the MCU holds are the machine's node's to take
//! ([`Why`]).

use alloc::boxed::Box;
use alloc::vec::Vec;

use ngfxe_bts::Network;
use ngfxe_cpu_c55x::BusFault;
use ngfxe_emu_bus::{DevId, words};
use ngfxe_emu_core::lle::LlePart;
use ngfxe_emu_core::{AddrRange, IrqInputs, Origin, RunExit, StoreId, Time};
use ngfxe_ip_upp::ctsi::{self, Ctsi, GROUPS, dsp};
use ngfxe_ip_upp::dspmif::DspMif;
use ngfxe_ip_upp::lead3mmi::Lead3Mmi;
use ngfxe_ip_upp::pll::Pll;
use ngfxe_ip_upp::uif::codec;
use ngfxe_part_audio::Mic;
use ngfxe_subsys_lead3::agent::{AgentSave, Inputs};
use ngfxe_subsys_lead3::ahead::{Kind, Log, Rec, Replaced, Runner};
use ngfxe_subsys_lead3::beside::parts::{Body, Counts, Kept, PAGE, Taken, put};
use ngfxe_subsys_lead3::beside::{Ears, Near};

use crate::devs::id;
use crate::fabric::Fab;
use crate::lle::LleDevs;
use crate::lle::one_fabric::{CACHE_BURST_PORT, IO, MEM, Role};
use crate::node::{UppNode, ticks};

/// Why the second node cannot take a step (`ngfxe_subsys_lead3::ahead`'s reasons are above them; 2 is the WD2 node's
/// flash).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Why {
    /// Code fetched from a bank the MCU holds.
    Fetch = 1,
    /// A port of a block that is not with it.
    Port = 3,
    /// An access refused or stalled, a bus error, or a bank the MCU holds.
    Access = 4,
}

/// The machine's blocks as the DSP finds them at one point, copied.
pub struct Truth {
    pub(crate) step: u64,
    pub(crate) ctsi: Box<Ctsi>,
    pub(crate) lle: LlePart<LleDevs>,
    pub(crate) mmi: Lead3Mmi,
    pub(crate) dspmif: DspMif,
    pub(crate) pll: Box<[Pll; 3]>,
    pub(crate) net: Box<dyn Network>,
    /// The power chip's converters (`ngfxe_pmic_uem::Uem::codec_control`).
    pub(crate) audio: u16,
    pub(crate) api: Vec<u8>,
    /// The microphone, where it hears another sound than before.
    pub(crate) mic: Option<Mic>,
}

/// What it starts out with.
pub struct Start {
    pub(crate) body: Body,
    pub(crate) truth: Box<Truth>,
    pub(crate) steps: u64,
    /// The DSP's flash window.
    pub(crate) flash: Window,
}

/// The DSP's flash window, as a start has it.
pub(crate) enum Window {
    /// The second node has it as it is.
    Had,
    /// It has not: the window is still the machine's die's to give.
    Owed,
    /// Its bytes.
    Here(Vec<u8>),
}

/// The bytes of the window that cross a line at a time: whole pages.
pub(crate) const WINDOW_PIECE: usize = 256 << 10;

/// The second node's place on its bus: its record and what it holds of the machine's.
#[derive(Default)]
pub(crate) struct Side {
    pub(crate) log: Log<Truth>,
    audio: u16,
    /// The frame its receiver heard last ([`Near::air`]).
    air: Option<u64>,
}

/// A part of the DSP's own memory: its store, where it begins there, its bytes, and the bank it is, if one.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) struct Part {
    pub(crate) store: StoreId,
    pub(crate) at: u32,
    pub(crate) bytes: u32,
    pub(crate) bank: Option<u8>,
}

impl Part {
    fn holds(&self, o: &Part) -> bool {
        self.store == o.store && self.at <= o.at && o.at + o.bytes <= self.at + self.bytes
    }
}

impl Fab {
    /// The parts of the DSP's own memory: its internal RAM, then each bank it can hold once, in its view's order.
    pub(crate) fn own_parts(&self) -> Vec<Part> {
        let Some(d) = self.dsp.as_deref() else {
            return Vec::new();
        };
        let mut all = alloc::vec![Part {
            store: d.iram,
            at: 0,
            bytes: self.stores.bytes(d.iram).len() as u32,
            bank: None,
        }];
        for (r, role) in d.regions() {
            let (Role::Bank(n), Some(b)) = (role, r.backing) else {
                continue;
            };
            let p = Part {
                store: b.store,
                at: b.offset,
                bytes: r.size,
                bank: Some(n),
            };
            // the boot window shows a bank a second time
            if !all.iter().any(|q| q.holds(&p)) {
                all.retain(|q| q.bank.is_none() || !p.holds(q));
                all.push(p);
            }
        }
        all
    }

    /// Where the DSP's flash window lies in the die: its store, where it begins there, its bytes.
    pub(crate) fn flash_part(&self) -> Option<(StoreId, u32, u32)> {
        let (r, _) = self.dsp.as_deref()?.regions().find(|(_, role)| *role == Role::Flash)?;
        let b = r.backing?;
        let there = self.stores.bytes(b.store).len() as u32;
        Some((b.store, b.offset, r.size.min(there.saturating_sub(b.offset))))
    }

    /// The bytes of the DSP's flash window.
    pub(crate) fn flash_window(&self) -> &[u8] {
        self.flash_part()
            .map_or(&[], |(s, at, n)| &self.stores.bytes(s)[at as usize..(at + n) as usize])
    }

    /// Takes `b` for the bytes of the DSP's flash window from its byte `from` on, a page's first; returns where the DSP
    /// sees the pages that differed.
    pub(crate) fn take_window(&mut self, from: u32, b: &[u8]) -> Vec<AddrRange> {
        let mut seen = Vec::new();
        if let Some((store, at, n)) = self.flash_part() {
            let mut pages = Vec::new();
            put(&mut self.stores, (store, at + from), b, |off| pages.push(from + off));
            for off in pages {
                self.dsp_sees(store, (at + off, at + (off + PAGE).min(n)), |r| seen.push(r));
            }
        }
        seen
    }

    /// The program bytes at which the DSP sees `pages` of `parts`, each by its part and its offset there.
    pub(crate) fn seen_at(&self, parts: &[Part], pages: &[(usize, u32)]) -> Vec<AddrRange> {
        let mut out = Vec::new();
        for &(k, off) in pages {
            let p = parts[k];
            self.dsp_sees(p.store, (p.at + off, p.at + (off + PAGE).min(p.bytes)), |r| out.push(r));
        }
        out
    }

    /// The DSP's counts on its bus.
    pub(crate) fn dsp_counts(&self) -> Option<Counts> {
        self.dsp.as_deref().map(Counts::of)
    }

    /// Whether the DSP holds bank `n`.
    #[inline(always)]
    fn holds(&self, n: u8) -> bool {
        self.d.dspmif.dsp_owns(u32::from(n))
    }

    /// Takes the machine's blocks for this node's own.
    pub(crate) fn take_truth(&mut self, t: Truth) {
        assert_eq!(t.step, self.cx.now, "the blocks' step");
        let Truth { mut ctsi, mut pll, .. } = t;
        let d = &mut *self.d;
        core::mem::swap(&mut d.ctsi, &mut *ctsi);
        core::mem::swap(&mut d.pll, &mut *pll);
        d.lle = Some(t.lle);
        d.mmi = t.mmi;
        d.dspmif = t.dspmif;
        d.net = t.net;
        if let Some(mic) = t.mic {
            d.mic = mic;
        }
        let air = self.air();
        if let Some(s) = self.second.as_deref_mut() {
            s.audio = t.audio;
            s.air = air;
        }
        self.stores.bytes_mut(self.ids.mdi).copy_from_slice(&t.api);
        self.st.quiet_until = self.second_due();
        self.cx.fx.touch();
        if let Some(d) = self.dsp.as_deref_mut() {
            d.events += 1;
        }
    }

    fn second_due(&self) -> u64 {
        let d = &*self.d;
        let own = d.lle.as_deref().map_or(u64::MAX, |l| l.rx_due().min(l.codec_due()));
        d.pll
            .iter()
            .fold(d.ctsi.tick_due().min(own), |n, p| n.min(p.tick_due()))
    }

    /// The second node's device phase: the blocks that go with the DSP, in the order of the machine's
    /// ([`Fab::device_phase`]).
    fn second_phase(&mut self) {
        let now = self.cx.now;
        for p in &mut self.d.pll {
            p.tick(now);
        }
        self.ctsi_tick(now);
        self.radio_phase(now);
        let audio = self.second.as_deref().map_or(0, |s| s.audio);
        {
            let d = &mut *self.d;
            if let Some(l) = d.lle.as_deref_mut() {
                l.codec_unheard(now, audio, &d.mic, &mut self.cx.fx);
            }
        }
        self.drain();
        let _ = self.cx.fx.take_touched();
        self.st.quiet_until = self.second_due();
        // what its receiver heard of a new frame: the machine's hears the network as the host left it
        let air = self.air();
        if self.second.as_deref().is_some_and(|s| s.air != air) {
            let sum = self.air_sum();
            if let Some(s) = self.second.as_deref_mut() {
                s.air = air;
                s.log.note(Rec::heard(now, sum));
            }
        }
    }

    /// One of the core's accesses outside its own memory, done with value `v` (`quiet`: [`Rec::quiet`]): recorded, or,
    /// over known records, answered from them. Returns the value the core takes.
    fn second_access(&mut self, kind: Kind, at: u32, v: u16, pc: u32, quiet: bool) -> u16 {
        let step = self.cx.now;
        // no waiting loop that makes one is passed over
        self.quiet_accesses = self.quiet_accesses.wrapping_add(1);
        let Some(s) = self.second.as_deref_mut() else { return v };
        let (v, truth) = s.log.access((step, pc), kind, at, v, quiet);
        if let Some(t) = truth {
            self.take_truth(*t);
        }
        v
    }

    /// The core cannot take this step here.
    #[cold]
    pub(crate) fn second_home(&mut self, why: Why, at: u32) {
        if let Some(d) = self.dsp.as_deref_mut() {
            d.events += 1;
        }
        if let Some(s) = self.second.as_deref_mut() {
            s.log.home(why as u8, at);
        }
    }

    /// The core's read of the API RAM's word `word` in the second node: `v`, as this node has it, counted.
    #[inline(never)]
    pub(crate) fn second_read(&mut self, word: u32, v: u16, at: Origin) -> u16 {
        self.second_access(Kind::Read, word, v, at.pc, true)
    }

    /// The core's write at `word` of memory the MCU can reach too, in the second node: `role`'s region `i`, `to` its store
    /// and offset. What it replaces is kept, and a word of the API RAM recorded.
    #[inline(never)]
    pub(crate) fn second_write(
        &mut self,
        (word, value): (u32, u16),
        (role, i): (Role, u8),
        (store, off): (StoreId, u32),
        at: Origin,
    ) -> Result<(), BusFault> {
        if let Role::Bank(n) = role
            && !self.holds(n)
        {
            self.second_home(Why::Access, word);
            return Ok(());
        }
        let k = off as usize;
        let Some(dst) = self.stores.bytes_mut(store).get_mut(k..k + 2) else {
            self.second_home(Why::Access, word);
            return Err(BusFault::Unmapped);
        };
        let was = [dst[0], dst[1]];
        dst.copy_from_slice(&value.to_be_bytes());
        if let Some(d) = self.dsp.as_deref_mut() {
            d.views[MEM].counters_mut().n_writes += 1;
            d.wait += d.wait_of(i);
        }
        if let Some(s) = self.second.as_deref_mut() {
            s.log.replaced((store, off, was));
        }
        if role == Role::Api {
            let seen = self.is_cursor(off);
            let _ = self.second_access(Kind::Write, word, value, at.pc, !seen);
            if seen {
                // the MDI's state machine looks at it at the step's end
                if let Some(d) = self.dsp.as_deref_mut() {
                    d.events += 1;
                }
                self.cx.fx.touch();
            }
        }
        Ok(())
    }

    /// Whether the API RAM's byte `off` is a cell of the MDI's cursors, which the device phase looks at.
    fn is_cursor(&self, off: u32) -> bool {
        let l = &self.d.mdi.layout;
        (off & l.mask()).wrapping_sub(l.cursors & l.mask()) < 8
    }

    /// The core's access to `port` in the second node, a write of `value` or a read.
    #[inline(never)]
    pub(crate) fn second_port(&mut self, port: u16, value: Option<u16>, pc: u32) -> u16 {
        let write = value.is_some();
        let kind = if write { Kind::PortWrite } else { Kind::PortRead };
        let b = words::byte_of(u32::from(port));
        let Some((dev, off)) = self.dsp_io(b).filter(|&(dev, off)| self.goes_along(dev, off, write)) else {
            self.second_home(Why::Port, u32::from(port));
            return 0;
        };
        // how the cache fills is read at every fill, one made again too, whose blocks stand elsewhere by then
        if write && port == CACHE_BURST_PORT {
            self.second_home(Why::Port, u32::from(port));
            return 0;
        }
        let mut quiet = false;
        let v = if self.second.as_deref().is_some_and(|s| s.log.rerun()) {
            // its blocks stand elsewhere: the record answers, and the access is counted
            if let Some(d) = self.dsp.as_deref_mut() {
                let c = d.views[IO].counters_mut();
                if write {
                    c.n_writes += 1;
                } else {
                    c.n_reads += 1;
                }
            }
            value.unwrap_or(0)
        } else {
            let before = self.quiet_accesses;
            let asks = asks_pending(dev, off, write);
            // the sources that wait are the machine's to know: none is seen to, so one raised tells; but one the core
            // acknowledges goes here too
            let acks = write && dev == id::CTSI && is_source(off & !1);
            let waits = (dev == id::CTSI && !asks && !acks)
                .then(|| (core::mem::take(&mut self.d.ctsi.pending), self.d.ctsi.n_lower));
            let v = self.dsp_port(port, value, pc).unwrap_or(0);
            let mut lowered = false;
            if let Some((words, n)) = waits {
                let c = &mut self.d.ctsi;
                lowered = c.n_lower != n;
                for (w, was) in c.pending.iter_mut().zip(words) {
                    *w |= was;
                }
            }
            quiet = self.quiet_accesses != before && !lowered && !asks;
            v
        };
        self.second_access(kind, u32::from(port), v, pc, quiet)
    }

    /// The block at byte `b` of the DSP's I/O, and the offset there.
    pub(crate) fn dsp_io(&mut self, b: u32) -> Option<(DevId, u32)> {
        let d = self.dsp.as_deref_mut()?;
        let r = d.io_region(b).and_then(|i| d.views[IO].region(i))?;
        Some((r.dev?, b.wrapping_sub(r.base)))
    }

    /// Whether an access to the block `dev`'s register at `off`, a `write` or a read, is one that goes with the DSP
    /// ([`Truth`]).
    pub(crate) fn goes_along(&self, dev: DevId, off: u32, write: bool) -> bool {
        let l = self.d.lle.as_deref();
        match dev {
            id::CTSI | id::LEAD3MMI => true,
            // its banks change hands in memory that is out
            id::DSPMIF => !write,
            id::UIF => codec::owns(off) && l.is_some_and(|l| !l.codec_unfitted),
            id::LLE_DMA => false,
            // the voice's frames are another node's
            d if id::is_lle(d) => !(write && l.is_some_and(|l| l.voice.is_some()) && LleDevs::at_voice(d, off)),
            d => !write && id::PLL.contains(&d),
        }
    }
}

/// Whether what the access does or reads hangs on the CTSI's pending words, which other blocks and the MCU move too: a
/// source word read, a mask written.
fn asks_pending(dev: DevId, off: u32, write: bool) -> bool {
    let off = off & !1;
    dev == id::CTSI
        && if write {
            off >= dsp::dsp_imsr(0) && off <= dsp::dsp_imcr(GROUPS as u32 - 1)
        } else {
            is_source(off)
        }
}

/// Whether the CTSI's register at `off` is a word of sources that wait.
fn is_source(off: u32) -> bool {
    (0..GROUPS as u32).any(|g| ctsi::iidr_off(g) == off)
}

/// Whether the MCU's store at `off` of block `dev`, one that goes with the DSP, moves nothing the DSP can see but by a
/// source word or its lines: the CTSI's masks, depths and timer of the MCU's own, a source acknowledged, a request of the
/// MCU's DMA routed (a latch, and a DSP that reads it is told as of any register), a halfword with no register.
pub(crate) fn mcu_alone(dev: DevId, off: u32) -> bool {
    let off = off & !1;
    dev == id::CTSI
        && (is_source(off)
            || off == ctsi::MTITR
            || off == ctsi::IMMR
            || off == ctsi::FMMR
            || off == dsp::MCUDMAIRSR1
            || off == dsp::MCUDMAIRSR2
            || dsp::row_at(off).is_none()
            || (off >= ctsi::imsr(0) && off <= ctsi::imcr(GROUPS as u32 - 1)))
}

/// The second node.
pub struct Twin(pub(crate) UppNode);

impl Twin {
    fn follow(&mut self) {
        let t = Time(ticks(self.0.fab.cx.now));
        if let Some(a) = self.0.lle.as_deref() {
            a.follow(&mut self.0.agents[1], t);
        }
    }
}

impl Runner for Twin {
    type Truth = Truth;
    type Kept = Kept;
    type Start = Start;
    type Body = Body;
    type Ears = Ears;

    fn log(&mut self) -> &mut Log<Truth> {
        &mut self.0.fab.second.as_deref_mut().expect("the second node's record").log
    }

    fn log_ref(&self) -> &Log<Truth> {
        &self.0.fab.second.as_deref().expect("the second node's record").log
    }

    fn now(&self) -> u64 {
        self.0.fab.cx.now
    }

    fn set_now(&mut self, step: u64) {
        let f = &mut *self.0.fab;
        f.cx.steps = f.cx.steps.wrapping_add(step.wrapping_sub(f.cx.now));
        f.cx.now = step;
    }

    fn due(&self) -> u64 {
        self.0.fab.st.quiet_until
    }

    fn set_due(&mut self, step: u64) {
        self.0.fab.st.quiet_until = step;
    }

    fn touched(&self) -> bool {
        self.0.fab.cx.fx.touched()
    }

    fn untouch(&mut self) {
        let _ = self.0.fab.cx.fx.take_touched();
    }

    fn lines(&self) -> IrqInputs {
        crate::lle::dsp_lines(&self.0.fab)
    }

    fn given(&self) -> IrqInputs {
        self.0.lle.as_deref().map_or(IrqInputs::NONE, |a| a.agent.lines())
    }

    fn give(&mut self, lines: IrqInputs) {
        let t = Time(ticks(self.0.fab.cx.now));
        let Some(a) = self.0.lle.as_deref_mut() else { return };
        let i = Inputs {
            hold: false,
            resets: a.agent.resets_seen(),
            clock_stopped: false,
            powered: true,
            lines,
            bus_held: false,
        };
        a.agent.sample(&i, t);
        self.follow();
    }

    fn open(&self) -> bool {
        self.0.agents[1].domain.gate.is_open()
    }

    fn done(&self) -> u64 {
        self.0.lle.as_deref().map_or(0, |a| a.agent.core().instret())
    }

    fn run(&mut self, to: u64) -> RunExit {
        let edge = Time(ticks(self.0.fab.cx.now + 1));
        let exit = if self.0.lle.as_deref().is_some_and(|a| a.agent.local() < edge) {
            self.0
                .run_lle_bracketed(edge, Time(ticks(to)).max(edge))
                .unwrap_or(RunExit::Gated)
        } else {
            RunExit::Limit
        };
        self.follow();
        exit
    }

    fn phase(&mut self) {
        self.0.fab.second_phase();
    }

    fn hush(&mut self) {
        let f = &mut *self.0.fab;
        f.d.lines.clear();
        if f.cx.fx.has_diags() {
            f.cx.drain_diags(|_| {});
        }
    }

    fn take_stop(&mut self) -> bool {
        self.0.fab.cx.fx.take_abort().is_some()
    }

    fn save(&self) -> AgentSave {
        self.0.lle.as_deref().expect("the DSP").agent.save()
    }

    fn keep(&self, spare: Option<Kept>) -> Kept {
        let f = &*self.0.fab;
        let d = f.dsp.as_deref().expect("the DSP");
        let mut iram = spare.map(|k| k.iram).unwrap_or_default();
        iram.clear();
        iram.extend_from_slice(f.stores.bytes(d.iram));
        Kept {
            iram,
            counts: Counts::of(d),
        }
    }

    fn put_back(&mut self, step: u64, agent: &AgentSave, kept: &Kept, undo: &[Replaced]) {
        let f = &mut *self.0.fab;
        let own = f.own_parts();
        let mut pages: Vec<(usize, u32)> = Vec::new();
        for &(store, off, was) in undo {
            f.stores.bytes_mut(store)[off as usize..off as usize + 2].copy_from_slice(&was);
            let part = |p: &Part| p.store == store && off >= p.at && off < p.at + p.bytes;
            if let Some(k) = own.iter().position(part) {
                let p = (k, (off - own[k].at) & !(PAGE - 1));
                if pages.last() != Some(&p) {
                    pages.push(p);
                }
            }
        }
        put(&mut f.stores, (own[0].store, 0), &kept.iram, |off| pages.push((0, off)));
        if let Some(d) = f.dsp.as_deref_mut() {
            kept.counts.put(d);
            d.wait = 0;
        }
        f.cx.steps = f.cx.steps.wrapping_sub(f.cx.now.wrapping_sub(step));
        f.cx.now = step;
        let _ = f.cx.fx.take_abort();
        let seen = f.seen_at(&own, &pages);
        let a = self.0.lle.as_deref_mut().expect("the DSP");
        for r in seen {
            a.agent.invalidate_code(r);
        }
        a.agent.restore(agent);
        self.follow();
    }

    fn take(&mut self, truth: Box<Truth>) {
        self.0.fab.take_truth(*truth);
    }

    fn start(&mut self, start: Box<Start>) {
        self.0.second_start(start);
    }

    fn body(&mut self) -> Body {
        self.0.second_body()
    }

    fn body_at(&self, agent: &AgentSave, kept: &Kept, undo: &mut dyn Iterator<Item = &Replaced>) -> Body {
        let own = self.0.fab.own_parts();
        let mut b = self.0.second_body();
        b.agent = agent.clone();
        b.counts = kept.counts.clone();
        b.memory[0].clone_from(&kept.iram);
        for &(store, off, was) in undo {
            let part = |p: &Part| p.store == store && off >= p.at && off < p.at + p.bytes;
            if let Some(k) = own.iter().position(part) {
                let at = (off - own[k].at) as usize;
                if let Some(m) = b.memory[k].get_mut(at..at + 2) {
                    m.copy_from_slice(&was);
                }
            }
        }
        b
    }

    fn hear(&mut self, ears: Ears) {
        self.0.fab.d.mic.live_take(<Fab as Near>::STEP_HZ, ears);
    }
}

impl UppNode {
    /// The second node takes the DSP as `s` has it, at the top of its step with its lines given.
    pub(crate) fn second_start(&mut self, s: Box<Start>) {
        let Start {
            body,
            truth,
            steps,
            flash,
        } = *s;
        let f = &mut *self.fab;
        f.cx.now = truth.step;
        f.cx.steps = steps;
        let _ = f.cx.fx.take_abort();
        let own = f.own_parts();
        let pages = f.second_memory(&own, &body);
        let mut seen = f.seen_at(&own, &pages);
        if let Window::Here(b) = &flash {
            seen.extend(f.take_window(0, b));
        }
        if let Some(d) = f.dsp.as_deref_mut() {
            d.wait = 0;
        }
        f.take_truth(*truth);
        let a = self.lle.as_deref_mut().expect("the DSP");
        for r in seen {
            a.agent.invalidate_code(r);
        }
        a.agent.restore(&body.agent);
        let t = Time(ticks(self.fab.cx.now));
        a.follow(&mut self.agents[1], t);
    }

    /// The second node takes the piece `b` of the DSP's flash window from its byte `at` on, the DSP not out.
    pub(crate) fn second_window(&mut self, at: u32, b: &[u8]) {
        let seen = self.fab.take_window(at, b);
        let a = self.lle.as_deref_mut().expect("the DSP");
        for r in seen {
            a.agent.invalidate_code(r);
        }
    }

    /// The DSP as it stands, for the other node.
    pub(crate) fn second_body(&self) -> Body {
        let f = &*self.fab;
        let bytes = |p: &Part| {
            if p.bank.is_some_and(|n| !f.holds(n)) {
                Vec::new()
            } else {
                f.stores.bytes(p.store)[p.at as usize..(p.at + p.bytes) as usize].to_vec()
            }
        };
        Body {
            agent: self.lle.as_deref().expect("the DSP").agent.save(),
            memory: f.own_parts().iter().map(bytes).collect(),
            counts: f.dsp_counts().expect("the DSP"),
            taken: Taken::default(),
            blocks: Vec::new(),
        }
    }
}

impl Fab {
    /// Takes the DSP's memory and counts of `b`; returns the pages that differed, by their part of `own` and offset.
    pub(crate) fn second_memory(&mut self, own: &[Part], b: &Body) -> Vec<(usize, u32)> {
        let at: Vec<(StoreId, u32)> = own.iter().map(|p| (p.store, p.at)).collect();
        let pages = b.put_memory(&mut self.stores, &at);
        if let Some(d) = self.dsp.as_deref_mut() {
            b.counts.put(d);
        }
        pages
    }
}
