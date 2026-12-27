// SPDX-License-Identifier: MPL-2.0

//! The DSP's own node beside the machine's ([`crate::beside`]): a second [`Wd2Node`] in which only the DSP runs, on
//! copies of the blocks its ports reach, ahead of the machine's node (`ngfxe_subsys_lead3::ahead`).
//!
//! Its own memory goes with it: the internal RAM, the 32 KiB, the whole large RAM, whose top the MCU's software leaves
//! alone once the DSP runs; an access of the MCU's there brings the DSP home first. Every access to the API RAM and to
//! the SDRAM's window is recorded, as is every access to a port. The blocks that go with it are the CTSI, those only
//! the DSP reaches ([`DspSide`], its serial port among them), DSPMIF, LEAD3MMI, the codec interface, the accessory
//! interface's port for a Bluetooth module's voice and a copy of the network ([`ngfxe_bts::Network::twin`]), so it hears
//! what the machine's receiver will hear. A port of any other block, a read of the flash and code fetched from memory
//! others write are the machine's node's to take ([`Why`]).

use alloc::boxed::Box;
use alloc::vec::Vec;

use ngfxe_bts::Network;
use ngfxe_cpu_c55x::BusFault;
use ngfxe_emu_bus::{DevId, SpaceCounters, words};
use ngfxe_emu_core::{AddrRange, IrqInputs, Origin, RunExit, StoreId, Time};
use ngfxe_ip_lead3::rhea;
use ngfxe_ip_upp::ctsi::{self, Ctsi, GROUPS, dsp};
use ngfxe_ip_upp::dspmif::DspMif;
use ngfxe_ip_upp::lead3mmi::Lead3Mmi;
use ngfxe_ip_upp::uif::codec::UifCodec;
use ngfxe_subsys_lead3::agent::{AgentSave, Inputs};
use ngfxe_subsys_lead3::ahead::{Kind, Log, Rec, Replaced, Runner};
use ngfxe_subsys_lead3::bus as lead3;
use ngfxe_subsys_lead3::instance::{Foreign, IO, MEM};

use crate::answer::{Answer, of_row};
use crate::devs::DspSide;
use crate::dsp_views::{LARGE_RAM, LARGE_RAM_BYTES, RAM40, RESET_IN_RAM, RESET_PAGE, SDRAM_WINDOW, in_sdram};
use crate::fabric::{Fab, ticks};
use crate::node::Wd2Node;
use crate::room::Taken;
use crate::voice::VoicePort;

/// A page of memory that is compared and copied at a time, in bytes.
pub(crate) const PAGE: u32 = 256;

/// Why the second node cannot take a step (`ngfxe_subsys_lead3::ahead`'s reasons are above them).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Why {
    /// Code fetched from memory others write, or from the flash.
    Fetch = 1,
    /// A read of the flash window.
    Flash,
    /// A port of a block that is not with it.
    Port,
    /// An access refused or stalled, or a bus error.
    Access,
}

/// The machine's blocks as the DSP finds them at one point, copied.
pub(crate) struct Truth {
    pub(crate) step: u64,
    pub(crate) ctsi: Box<Ctsi>,
    pub(crate) side: Box<DspSide>,
    pub(crate) mmi: Lead3Mmi,
    pub(crate) dspmif: DspMif,
    pub(crate) codec: UifCodec,
    pub(crate) net: Box<dyn Network>,
    /// The power chip's converters (`ngfxe_pmic_uem::Uem::codec_control`); the codec interface's clock is in the CTSI.
    pub(crate) audio: u16,
    /// Whether a Bluetooth headset is at the serial port ([`Fab::voice_link`]).
    pub(crate) voice: bool,
    /// The accessory interface's third port, the voice's on the 6600.
    pub(crate) lport: VoicePort,
    pub(crate) api: Vec<u8>,
    /// The SDRAM's bytes from an offset.
    pub(crate) sdram: (u32, Vec<u8>),
    /// The microphone, where it hears another sound than before.
    pub(crate) mic: Option<ngfxe_part_audio::Mic>,
}

/// The counts of the DSP's side of the bus that go home with it.
#[derive(Clone)]
pub(crate) struct Counts {
    pub(crate) mem: SpaceCounters,
    pub(crate) io: SpaceCounters,
    pub(crate) foreign: [Foreign; 16],
    pub(crate) announced: u32,
    pub(crate) n_stalled: u64,
    pub(crate) fetch_busy: u64,
    pub(crate) read_busy: u64,
}

/// The DSP itself: its core, its memory, its counts.
pub(crate) struct Body {
    pub(crate) agent: AgentSave,
    /// Its internal RAM, its 32 KiB, its large RAM ([`Fab::own_stores`]).
    pub(crate) memory: [Vec<u8>; 3],
    pub(crate) counts: Counts,
    /// What its translator took so far.
    pub(crate) taken: Taken,
    /// The blocks its translator made, as the DSP's part of a profile: as it first goes out those the phone kept from earlier
    /// sessions, as it comes home those made out there since it last did.
    pub(crate) blocks: Vec<u8>,
}

/// The bytes of [`Body::blocks`] at most as it comes home: a page's line has room for no more beside the rest
/// (`ngfxe-core`'s `src/second.ts`: `BODY_BYTES`). What is left over comes the next time.
const BLOCKS_HOME: usize = 1 << 18;

/// What a live microphone has queued ([`ngfxe_part_audio::Mic::live_queued`]); `None` where none is live.
pub(crate) type Ears = Option<(u64, Vec<i16>)>;

/// What it starts out with.
pub(crate) struct Start {
    pub(crate) body: Body,
    pub(crate) truth: Box<Truth>,
    pub(crate) steps: u64,
}

/// What a kept point holds of the DSP's beside its core.
pub(crate) struct Kept {
    iram: Vec<u8>,
    counts: Counts,
}

/// The second node's place on its bus: its record and what it holds of the machine's.
#[derive(Default)]
pub(crate) struct Side {
    pub(crate) log: Log<Truth>,
    audio: u16,
    pub(crate) voice: bool,
    /// The frame its receiver heard last ([`Fab::air`]).
    air: Option<u64>,
    /// The last quiet port access brought its block's due nearer: the machine's quiet window may have to end there.
    pub(crate) nearer: bool,
}

/// Copies `new` over store `id` page by page where they differ; `f` takes each differing page's offset.
pub(crate) fn put(fab: &mut Fab, id: StoreId, new: &[u8], mut f: impl FnMut(u32)) {
    let old = fab.mem.stores.bytes_mut(id);
    for (k, (o, n)) in old.chunks_mut(PAGE as usize).zip(new.chunks(PAGE as usize)).enumerate() {
        if o[..n.len()] != *n {
            o[..n.len()].copy_from_slice(n);
            f(k as u32 * PAGE);
        }
    }
}

/// The program bytes at which the DSP sees the page at `off` of its own store `k` ([`Fab::own_stores`]): up to two
/// places.
pub(crate) fn seen_at(k: usize, off: u32) -> [Option<AddrRange>; 2] {
    let at = |b: u32| {
        Some(AddrRange {
            start: u64::from(b),
            end: u64::from(b + PAGE),
        })
    };
    match k {
        0 => [at(off), None],
        1 => [at(RAM40 + off), None],
        _ => [
            at(LARGE_RAM + off),
            if off == RESET_IN_RAM { at(RESET_PAGE) } else { None },
        ],
    }
}

impl Fab {
    /// The stores of the DSP's own memory: its internal RAM, its 32 KiB, its large RAM.
    pub(crate) fn own_stores(&self) -> [StoreId; 3] {
        let iram = self.dsp.as_deref().map_or(self.dsp_ram, |d| d.iram);
        let ram40 = self.dsp_place(RAM40).map_or(self.dsp_ram, |p| p.0);
        [iram, ram40, self.dsp_ram]
    }

    /// The SDRAM's store.
    pub(crate) fn sdram_store(&self) -> StoreId {
        self.dsp_place(SDRAM_WINDOW).map_or(self.dsp_ram, |p| p.0)
    }

    /// The DSP's counts on its bus.
    pub(crate) fn dsp_counts(&self) -> Option<Counts> {
        let d = self.dsp.as_deref()?;
        Some(Counts {
            mem: *d.views[MEM].counters(),
            io: *d.views[IO].counters(),
            foreign: d.foreign,
            announced: d.announced,
            n_stalled: d.n_stalled,
            fetch_busy: d.n_flash_fetch_busy,
            read_busy: d.n_flash_read_busy,
        })
    }

    pub(crate) fn set_dsp_counts(&mut self, c: &Counts) {
        let Some(d) = self.dsp.as_deref_mut() else { return };
        *d.views[MEM].counters_mut() = c.mem;
        *d.views[IO].counters_mut() = c.io;
        d.foreign = c.foreign;
        d.announced = c.announced;
        d.n_stalled = c.n_stalled;
        d.n_flash_fetch_busy = c.fetch_busy;
        d.n_flash_read_busy = c.read_busy;
    }

    /// The blocks as the DSP finds them now, with the SDRAM's page around data word `word` where one is named; `None`
    /// where they cannot be copied.
    pub(crate) fn truth(&self, word: Option<u32>) -> Option<Box<Truth>> {
        let d = &*self.d;
        let page = word
            .map(words::byte_of)
            .filter(|b| in_sdram(*b))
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

    /// Takes the machine's blocks for this node's own.
    pub(crate) fn take_truth(&mut self, t: Truth) {
        assert_eq!(t.step, self.cx.now, "the blocks' step");
        let sdram = self.sdram_store();
        let d = &mut *self.d;
        d.ctsi = t.ctsi;
        d.lle = Some(t.side);
        d.lead3mmi = t.mmi;
        d.dspmif = t.dspmif;
        d.sound.codec = t.codec;
        d.set_voice_port(t.lport);
        d.net = t.net;
        if let Some(mic) = t.mic {
            d.mic = mic;
        }
        let api = d.api_ram;
        let air = self.air();
        if let Some(s) = self.second.as_deref_mut() {
            s.audio = t.audio;
            s.voice = t.voice;
            s.air = air;
        }
        self.mem.stores.bytes_mut(api).copy_from_slice(&t.api);
        let (at, bytes) = t.sdram;
        self.mem.stores.bytes_mut(sdram)[at as usize..at as usize + bytes.len()].copy_from_slice(&bytes);
        self.quiet_until = self.second_due();
        self.cx.fx.touch();
        if let Some(d) = self.dsp.as_deref_mut() {
            d.events += 1;
        }
    }

    /// The frame on the air at the receiver, by the due of the one after it.
    pub(crate) fn air(&self) -> Option<u64> {
        self.d.lle.as_deref()?.cell.as_deref()?.bts.next_due()
    }

    /// A sum of what every timeslot of that frame sends.
    pub(crate) fn air_sum(&self) -> u64 {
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

    fn second_due(&self) -> u64 {
        let d = &*self.d;
        let own = d.lle.as_deref().map_or(u64::MAX, |l| l.radio_due().min(l.pcm.due()));
        let ctsi = if self.levers.ctsi_edges {
            d.ctsi.acting_due()
        } else {
            d.ctsi.tick_due()
        };
        let words = d.bluetooth.as_deref().map_or(u64::MAX, |b| b.voice.due());
        ctsi.min(own).min(d.sound.due()).min(words)
    }

    /// The second node's device phase: the blocks that go with the DSP, in the order of the machine's
    /// ([`Fab::device_phase`]).
    fn second_phase(&mut self) {
        let now = self.cx.now;
        {
            let d = &mut *self.d;
            if self.levers.ctsi_edges {
                d.ctsi.settle(now, &mut self.cx.fx, &mut d.chip_reset);
            }
            d.ctsi.tick(now, &mut self.cx.fx, &mut d.chip_reset);
        }
        self.drain();
        {
            let d = &mut *self.d;
            if let Some(l) = d.lle.as_deref_mut() {
                let _ = l.radio_tick(&mut d.ctsi, now, Some(&mut *d.net), &mut self.cx.fx);
            }
        }
        self.drain();
        let audio = self.second.as_deref().map_or(0, |s| s.audio);
        {
            let d = &mut *self.d;
            let control = crate::codec::control(audio, &d.ctsi);
            // nobody hears this node's mixer
            d.sound.tick(now, control, None, &d.mic, &mut self.cx.fx);
        }
        self.drain();
        self.voice_tick(now);
        let api = self.d.api_ram;
        if let Some(sm) = self.d.lle.as_deref_mut().and_then(|l| l.sm.as_mut()) {
            sm.look(self.mem.stores.bytes(api), &mut self.cx.fx);
        }
        self.drain();
        let _ = self.cx.fx.take_touched();
        self.quiet_until = self.second_due();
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
        self.ports.0 = self.ports.0.wrapping_add(1);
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

    /// The core's data read at `word` in the second node.
    #[inline(never)]
    pub(crate) fn second_read(&mut self, word: u32, at: Origin) -> Result<u16, BusFault> {
        let b = words::byte_of(word);
        if self.in_flash(b) {
            self.second_home(Why::Flash, word);
            return Ok(0);
        }
        let shared = in_sdram(b);
        let r = if shared {
            lead3::read_le(self, word, at)
        } else {
            lead3::read(self, word, at)
        };
        match r {
            // the MCU stores into the SDRAM with nobody looking; into the API RAM the machine's node sees it
            Ok(v) if shared || self.in_api(b) => Ok(self.second_access(Kind::Read, word, v, at.pc, !shared)),
            Ok(v) => Ok(v),
            Err(e) => {
                self.second_home(Why::Access, word);
                Err(e)
            }
        }
    }

    /// Whether program byte `b` lies in the API RAM.
    #[inline(always)]
    fn in_api(&self, b: u32) -> bool {
        self.dsp_place(b).is_some_and(|p| p.0 == self.d.api_ram)
    }

    /// The core's data write at `word` in the second node: what it replaces kept, and it recorded where others see it.
    #[inline(never)]
    pub(crate) fn second_write(&mut self, word: u32, value: u16, at: Origin) -> Result<(), BusFault> {
        let b = words::byte_of(word);
        let shared = in_sdram(b);
        let place = self.dsp_place(b);
        let iram = self.dsp.as_deref().map(|d| d.iram);
        if let Some((id, off)) = place.filter(|p| Some(p.0) != iram)
            && let Some(&[x, y]) = self.mem.stores.bytes(id).get(off as usize..off as usize + 2)
            && let Some(s) = self.second.as_deref_mut()
        {
            s.log.replaced((id, off, [x, y]));
        }
        let held = if self.levers.quiet_writes {
            self.api_holds(b, value)
        } else {
            None
        };
        let r = if shared {
            lead3::write_le(self, word, value, at)
        } else {
            lead3::write(self, word, value, at)
        };
        if let Some((events, touched)) = held.filter(|_| r.is_ok())
            && let Some(d) = self.dsp.as_deref_mut()
        {
            d.events = events;
            if !touched {
                let _ = self.cx.fx.take_touched();
            }
        }
        if r.is_err() {
            self.second_home(Why::Access, word);
        } else if shared {
            let _ = self.second_access(Kind::Write, word, value, at.pc, false);
        } else if let Some((_, off)) = place.filter(|p| p.0 == self.d.api_ram) {
            let quiet = !self.is_cursor(off);
            let _ = self.second_access(Kind::Write, word, value, at.pc, quiet);
        }
        r
    }

    /// Whether the API RAM's byte `off` is a cell of the MDI's cursors, which the device phase looks at.
    fn is_cursor(&self, off: u32) -> bool {
        self.d.lle.as_deref().is_none_or(|l| {
            let first = l.layout.cursors & l.layout.mask();
            (off & l.layout.mask()).wrapping_sub(first) < 8
        })
    }

    /// The core's access to `port` in the second node, a write of `value` or a read.
    #[inline(never)]
    pub(crate) fn second_port(&mut self, port: u16, value: Option<u16>, pc: u32) -> u16 {
        let kind = if value.is_some() {
            Kind::PortWrite
        } else {
            Kind::PortRead
        };
        let b = words::byte_of(u32::from(port));
        let taken = |&(dev, off): &(DevId, u32)| goes_along(dev, off) && !(value.is_some() && is_waits(dev, off));
        let Some((dev, off)) = self.dsp_io(b).filter(taken) else {
            self.second_home(Why::Port, u32::from(port));
            return 0;
        };
        let mut quiet = false;
        let v = if self.second.as_deref().is_some_and(|s| s.log.rerun()) {
            // its blocks stand elsewhere: the record answers, and the access is counted
            if let Some(d) = self.dsp.as_deref_mut() {
                let c = d.views[IO].counters_mut();
                if value.is_some() {
                    c.n_writes += 1;
                } else {
                    c.n_reads += 1;
                }
            }
            value.unwrap_or(0)
        } else {
            let v = self.dsp_port(port, value, pc).unwrap_or(0);
            quiet = self.ports.1
                && !self.second.as_deref().is_some_and(|s| s.nearer)
                && !asks_pending(dev, off, value.is_some());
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

    /// After a fetch of `n` program bytes at `a` in the second node: code in memory others write, or in the flash, is the
    /// machine's node's.
    pub(crate) fn second_fetched(&mut self, a: u32, n: u32) {
        let last = a + n.saturating_sub(1);
        if [a, last]
            .into_iter()
            .any(|b| self.in_flash(b) || in_sdram(b) || self.in_api(b))
        {
            self.second_home(Why::Fetch, a);
        }
    }
}

/// Whether the block `dev`'s register at `off` is one of those that go with the DSP ([`Truth`]).
pub(crate) fn goes_along(dev: DevId, off: u32) -> bool {
    match of_row(usize::from(dev.0)) {
        Some(
            Answer::Ctsi
            | Answer::Mfi
            | Answer::Coder
            | Answer::Scu
            | Answer::Rhea
            | Answer::Lead3Mmi
            | Answer::DspMif
            | Answer::DspSio,
        ) => true,
        Some(Answer::Uif) => crate::codec::owns(off),
        Some(Answer::Accif) => crate::voice::owns(off),
        _ => false,
    }
}

/// Whether the register at `off` of block `dev` holds the bridge's wait states. Every access to a port costs by them
/// (`Fab::port_waits`), one made again too, whose blocks stand elsewhere by then: so the DSP sets them at home. Its
/// programs do once, at their start.
fn is_waits(dev: DevId, off: u32) -> bool {
    matches!(of_row(usize::from(dev.0)), Some(Answer::Rhea)) && off & !1 == rhea::CMR
}

/// Whether block `dev` is the DSP's own DMA (`crate::dma`).
pub(crate) fn is_dma(dev: DevId) -> bool {
    matches!(of_row(usize::from(dev.0)), Some(Answer::DspDma))
}

/// Whether what the access does or reads hangs on the CTSI's pending words, which other blocks and the MCU move too: a
/// source word read, a mask written.
fn asks_pending(dev: DevId, off: u32, write: bool) -> bool {
    let off = off & !1;
    matches!(of_row(usize::from(dev.0)), Some(Answer::Ctsi))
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
/// source word or its lines: the CTSI's masks and timer of the MCU's own, a source acknowledged.
pub(crate) fn mcu_alone(dev: DevId, off: u32) -> bool {
    let off = off & !1;
    matches!(of_row(usize::from(dev.0)), Some(Answer::Ctsi))
        && (is_source(off) || off == ctsi::MTITR || (off >= ctsi::imsr(0) && off <= ctsi::imcr(GROUPS as u32 - 1)))
}

/// The second node.
pub(crate) struct Twin(pub(crate) Wd2Node);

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
        self.0.fab.quiet_until
    }

    fn set_due(&mut self, step: u64) {
        self.0.fab.quiet_until = step;
    }

    fn touched(&self) -> bool {
        self.0.fab.cx.fx.touched()
    }

    fn untouch(&mut self) {
        let _ = self.0.fab.cx.fx.take_touched();
    }

    fn lines(&self) -> IrqInputs {
        crate::dsp::lines(&self.0.fab)
    }

    fn given(&self) -> IrqInputs {
        self.0.dsp.lead3().map_or(IrqInputs::NONE, |a| a.agent.lines())
    }

    fn give(&mut self, lines: IrqInputs) {
        let t = Time(ticks(self.0.fab.cx.now));
        let Some(a) = self.0.dsp.lead3_mut() else { return };
        let i = Inputs {
            hold: false,
            resets: a.agent.resets_seen(),
            clock_stopped: false,
            powered: true,
            lines,
            bus_held: false,
        };
        a.agent.sample(&i, t);
        self.0.dsp.follow(&mut self.0.agents[1], t);
    }

    fn open(&self) -> bool {
        self.0.agents[1].gate().is_open()
    }

    fn done(&self) -> u64 {
        self.0.dsp.lead3().map_or(0, |a| a.agent.core().instret())
    }

    fn run(&mut self, to: u64) -> RunExit {
        let f = &mut *self.0.fab;
        let edge = Time(ticks(f.cx.now + 1));
        let exit = if self.0.dsp.lead3().is_some_and(|a| a.agent.local() < edge) {
            let before = f.mdi_before();
            self.0.dsp.go(f, edge, Time(ticks(to)).max(edge), before)
        } else {
            RunExit::Limit
        };
        let t = Time(ticks(self.0.fab.cx.now));
        self.0.dsp.follow(&mut self.0.agents[1], t);
        exit
    }

    fn phase(&mut self) {
        self.0.fab.second_phase();
    }

    fn hush(&mut self) {
        let f = &mut *self.0.fab;
        if f.cx.fx.has_diags() {
            f.cx.drain_diags(|_| {});
        }
    }

    fn take_stop(&mut self) -> bool {
        self.0.fab.stop.take().is_some()
    }

    fn save(&self) -> AgentSave {
        self.0.dsp.lead3().expect("the DSP").agent.save()
    }

    fn keep(&self, spare: Option<Kept>) -> Kept {
        let f = &*self.0.fab;
        let mut iram = spare.map(|k| k.iram).unwrap_or_default();
        iram.clear();
        iram.extend_from_slice(f.mem.stores.bytes(f.own_stores()[0]));
        Kept {
            iram,
            counts: f.dsp_counts().expect("the DSP"),
        }
    }

    fn put_back(&mut self, step: u64, agent: &AgentSave, kept: &Kept, undo: &[Replaced]) {
        let f = &mut *self.0.fab;
        let own = f.own_stores();
        let mut pages: Vec<(usize, u32)> = Vec::new();
        for &(id, off, was) in undo {
            f.mem.stores.bytes_mut(id)[off as usize..off as usize + 2].copy_from_slice(&was);
            if let Some(k) = own.iter().position(|&s| s == id) {
                let p = (k, off & !(PAGE - 1));
                if pages.last() != Some(&p) {
                    pages.push(p);
                }
            }
        }
        put(f, own[0], &kept.iram, |off| pages.push((0, off)));
        f.set_dsp_counts(&kept.counts);
        if let Some(d) = f.dsp.as_deref_mut() {
            d.wait = 0;
        }
        f.cx.steps = f.cx.steps.wrapping_sub(f.cx.now.wrapping_sub(step));
        f.cx.now = step;
        f.stop = None;
        let a = self.0.dsp.lead3_mut().expect("the DSP");
        for (k, off) in pages {
            for r in seen_at(k, off).into_iter().flatten() {
                a.agent.invalidate_code(r);
            }
        }
        a.agent.restore(agent);
        self.0.dsp.follow(&mut self.0.agents[1], Time(ticks(step)));
    }

    fn take(&mut self, truth: Box<Truth>) {
        self.0.fab.take_truth(*truth);
    }

    fn start(&mut self, start: Box<Start>) {
        self.0.second_start(start);
    }

    fn body(&mut self) -> Body {
        let blocks = self.0.room_made(BLOCKS_HOME);
        Body {
            blocks,
            ..self.0.second_body()
        }
    }

    fn tidy(&mut self) {
        self.0.tidy_room();
    }

    fn hear(&mut self, ears: Ears) {
        self.0.fab.d.mic.live_take(crate::TIME_BASE.step_hz(), ears);
    }
}

impl Wd2Node {
    /// The second node takes the DSP as `s` has it, at the top of its step with its lines given.
    pub(crate) fn second_start(&mut self, s: Box<Start>) {
        let Start { body, truth, steps } = *s;
        let f = &mut *self.fab;
        f.cx.now = truth.step;
        f.cx.steps = steps;
        f.stop = None;
        if let Some(d) = f.dsp.as_deref_mut() {
            d.wait = 0;
        }
        let pages = f.second_memory(&body);
        f.take_truth(*truth);
        let a = self.dsp.lead3_mut().expect("the DSP");
        for (k, off) in pages {
            for r in seen_at(k, off).into_iter().flatten() {
                a.agent.invalidate_code(r);
            }
        }
        // what it fetched of the flash, which is not here
        a.agent.invalidate_code(AddrRange {
            start: u64::from(SDRAM_WINDOW),
            end: u64::from(RESET_PAGE),
        });
        a.agent.restore(&body.agent);
        let t = Time(ticks(self.fab.cx.now));
        self.dsp.follow(&mut self.agents[1], t);
        if !body.blocks.is_empty() {
            self.dsp_warm(&body.blocks);
        }
    }

    /// The DSP as it stands, for the other node.
    pub(crate) fn second_body(&self) -> Body {
        let f = &*self.fab;
        Body {
            agent: self.dsp.lead3().expect("the DSP").agent.save(),
            memory: f.own_stores().map(|s| f.mem.stores.bytes(s).to_vec()),
            counts: f.dsp_counts().expect("the DSP"),
            taken: self.room_taken(),
            blocks: Vec::new(),
        }
    }
}

impl Fab {
    /// Takes the DSP's memory and counts of `b`; returns the pages that differed, by their store
    /// ([`Fab::own_stores`]) and offset.
    pub(crate) fn second_memory(&mut self, b: &Body) -> Vec<(usize, u32)> {
        let mut pages = Vec::new();
        for (k, (id, bytes)) in self.own_stores().into_iter().zip(&b.memory).enumerate() {
            put(self, id, bytes, |off| pages.push((k, off)));
        }
        self.set_dsp_counts(&b.counts);
        pages
    }
}

const _: () = assert!(RESET_IN_RAM.is_multiple_of(PAGE) && RESET_IN_RAM < LARGE_RAM_BYTES);
