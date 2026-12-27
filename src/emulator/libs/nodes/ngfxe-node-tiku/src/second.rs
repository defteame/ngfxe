// SPDX-License-Identifier: MPL-2.0

//! The A-DSP's own node beside the machine's ([`crate::beside`]): a second [`TikuNode`] in which only the A-DSP runs,
//! on copies of the blocks its ports reach, ahead of the machine's node. It keeps a record of everything the core took
//! from outside its own memory and gave to it ([`Rec`]), in the core's order. The machine's node performs the same
//! accesses on the real blocks in their steps and compares; the first difference sets this node back
//! ([`Second::back`]): to its last kept point, over the known records with their values answered from the record, then
//! on from the true value on true copies of the blocks ([`Truth`]).
//!
//! Nothing here is state: what the machine saves is the machine's node's, which takes the A-DSP home first
//! ([`Second::home`]).

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::vec::Vec;

use ngfxe_bts::speech::{FarForm, Plan};
use ngfxe_bts::{Engine, Layout, Network};
use ngfxe_emu_bus::SpaceCounters;
use ngfxe_emu_bus::words;
use ngfxe_emu_core::surface::SoundContent;
use ngfxe_emu_core::{AddrRange, Effects, IrqInputs, Leaf, RunExit, StoreId, Time};
use ngfxe_emu_state::Visitor;
use ngfxe_ip_tiku::hwe::Hwe;
use ngfxe_ip_tiku::xfer::Xfer;
use ngfxe_subsys_lead3::agent::{AgentSave, Inputs};
use ngfxe_subsys_lead3::instance::{Foreign, IO, MEM};
use ngfxe_um::{AirClock, AirL2, L2Block, NOISE_DBM, UmBlock};

use crate::dsp_bus::{in_sdram, sdram_byte};
use crate::dsp_views::{API_RAM, BLOCK_BASE, FLASH_UNIT, RESET_IN_BLOCK, RESET_PAGE, SHARED_RAM};
use crate::ears::Ears;
use crate::fabric::{Fab, ticks};
use crate::node::TikuNode;
use crate::wiring;

/// The A-DSP's index.
const A: usize = 1;
/// A page of decoded code, in bytes.
const PAGE: u32 = 256;

/// What a record is.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// The core's lines given to it: before its run in the step, or (`after`) after it.
    Lines,
    /// A port read, its value.
    PortRead,
    /// A port written.
    PortWrite,
    /// A data word read outside its own memory.
    Read,
    /// A data word written there.
    Write,
    /// It cannot take this step itself: the machine's node runs it.
    Home,
}

/// Why it cannot go on ([`Kind::Home`]).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Why {
    /// Code fetched from a page of the RAM it shares not known before (`at` the page).
    Page = 1,
    /// Code fetched from the SDRAM.
    Sdram,
    /// Its transfer block started, where its moves are the machine's node's ([`How::transfers`], [`How::moves_in`]).
    Transfer,
    /// An access refused, stalled or past the shared RAM's reach, or a bus error.
    Access,
    /// The core stopped.
    Stop,
    /// The machine's node waits and nothing is to do here: something between the two went wrong.
    Still = 10,
    /// It has nothing to do ([`IDLE`]).
    Idle,
}

/// One record.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) struct Rec {
    /// The step.
    pub(crate) step: u64,
    /// The core's pc.
    pub(crate) pc: u32,
    /// What it is.
    pub(crate) kind: Kind,
    /// For [`Kind::Lines`]: after the run in the step.
    pub(crate) after: bool,
    /// The port or the data word.
    pub(crate) at: u32,
    /// The value.
    pub(crate) value: u64,
}

/// Where the core goes on after a set-back.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    /// Right after the last record kept, a read whose value is now the true one.
    Access,
    /// At the step's top, its lines given.
    Top(u64),
    /// After its run in the step, its lines given.
    Tail(u64),
}

/// The machine's blocks as the A-DSP finds them at one point, copied.
pub(crate) struct Truth {
    pub(crate) step: u64,
    pub(crate) ctsi: ngfxe_ip_upp::ctsi::tiku::TikuCtsi,
    pub(crate) codec: ngfxe_ip_upp::uif::codec::UifCodec,
    pub(crate) stereo: crate::codec::Stereo,
    pub(crate) pcm: ngfxe_ip_lead3::pcm::PcmPort,
    pub(crate) uif: ngfxe_ip_upp::uif::Uif,
    pub(crate) mmi: ngfxe_ip_upp::lead3mmi::Lead3Mmi,
    pub(crate) api: ngfxe_ip_lead3::api::Api,
    pub(crate) rhea: ngfxe_ip_lead3::rhea::Rhea,
    pub(crate) xfer: Xfer,
    pub(crate) latch: crate::rhea_latch::RheaLatch,
    pub(crate) mail: crate::mail::MailLines,
    pub(crate) dsps_mail: crate::mail::DspsLines,
    pub(crate) audio: u16,
    pub(crate) api_ram: Vec<u8>,
    pub(crate) shared: Vec<u8>,
    /// SDRAM bytes from an offset.
    pub(crate) sdram: (u32, Vec<u8>),
}

/// The counts of the A-DSP's side of the bus that go home with it.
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

/// The A-DSP itself: its core, its memory, its coprocessor, its counts.
pub(crate) struct Body {
    pub(crate) agent: AgentSave,
    pub(crate) iram: Vec<u8>,
    pub(crate) block: Vec<u8>,
    pub(crate) counts: Counts,
    pub(crate) hwe: Hwe,
    /// The blocks its translator made there since the other node's was told of them, as a part of a phone's profile: that
    /// one is warm with them.
    pub(crate) blocks: Vec<u8>,
    /// The most places its translator there had taken, and the times it began anew since the A-DSP went out.
    pub(crate) places: (u32, u32),
}

/// What it starts out with.
pub(crate) struct Start {
    pub(crate) body: Body,
    pub(crate) truth: Truth,
    /// `SCR` and BRAIN's other outputs.
    pub(crate) scr: [u32; 1],
    pub(crate) steps: u64,
    pub(crate) pll: ngfxe_ip_upp::pll::Pll,
    pub(crate) dspmif: ngfxe_ip_upp::dspmif::DspMif,
    pub(crate) ears: Ears,
    /// The flash window's bytes, where they are not what it has.
    pub(crate) flash: Option<(u32, Vec<u8>)>,
}

/// The record and its answers, on the second node's bus.
pub(crate) struct Log {
    recs: VecDeque<Rec>,
    /// The index of the first record kept.
    base: u64,
    /// The next answer, while the core goes over known records.
    at: u64,
    /// It goes over known records.
    rerun: bool,
    /// The blocks to go on with at the last answer, and whether that answer is an access.
    truth: Option<Box<Truth>>,
    place: Place,
    /// The pages of shared memory it runs code in.
    pub(crate) pages: Vec<u32>,
    /// Bytes its writes outside its internal RAM replaced: the store, the offset, the two bytes.
    undo: VecDeque<(StoreId, u32, [u8; 2])>,
    undo_base: u64,
    home: Option<(Why, u32)>,
    /// [`How::transfers`].
    pub(crate) transfers: bool,
    /// [`How::moves_in`].
    pub(crate) moves_in: bool,
    /// The sampling in progress follows a run.
    pub(crate) after: bool,
    audio: u16,
    /// What the microphone will be heard as.
    pub(crate) ears: Ears,
}

impl Log {
    fn end(&self) -> u64 {
        self.base + self.recs.len() as u64
    }

    fn get(&self, i: u64) -> Option<&Rec> {
        self.recs.get(usize::try_from(i.checked_sub(self.base)?).ok()?)
    }
}

/// A point the core may be put back to: the top of a step, its lines given.
struct Kept {
    step: u64,
    at: u64,
    undo: u64,
    agent: AgentSave,
    iram: Vec<u8>,
    counts: Counts,
    hwe: Hwe,
    /// Its transfer block: over known records a channel moves its words again.
    xfer: Xfer,
}

/// What it did.
#[derive(Copy, Clone, Debug, Default)]
pub(crate) struct Work {
    pub(crate) kept: u64,
    pub(crate) backs: u64,
    pub(crate) rerun_steps: u64,
    /// Steps its core ran in.
    pub(crate) ran: u64,
    pub(crate) homes: u64,
}

/// How a second node is driven.
#[derive(Copy, Clone, Debug)]
pub(crate) struct How {
    /// Steps between two kept points.
    pub(crate) every: u64,
    /// It stays out where the A-DSP has nothing to do too.
    pub(crate) idle: bool,
    /// Its transfer block moves its words there; else each move brings it home.
    pub(crate) transfers: bool,
    /// Those that read the SDRAM too.
    pub(crate) moves_in: bool,
    /// Its work is worth its instructions too, not its steps alone (`crate::gain`).
    pub(crate) heavy: bool,
    /// The places its translator may take before it begins anew ([`PLACES`]).
    pub(crate) places: u32,
}

/// The places ([`TikuNode::dsp_places`]) at which the second node's translator begins anew: more than a call of eight
/// minutes takes \[C:run: 88,000 in the 6230's\]. A link takes 448 bytes, in tables that double as they grow, so with
/// so many these hold 56 to 112 MiB, and all of the node held 235 MiB at most \[C:run: ten calls in a row, and one of
/// ten minutes\].
pub(crate) const PLACES: u32 = 1 << 17;

/// The second node.
pub(crate) struct Second {
    pub(crate) node: Box<TikuNode>,
    kept: VecDeque<Kept>,
    spare: Vec<Vec<u8>>,
    how: How,
    front: u64,
    halted: bool,
    /// The step and the core's instructions when it was last seen at work ([`Second::idles`]).
    work_at: (u64, u64),
    pub(crate) work: Work,
    /// The blocks its translator made that the other node's has been told of.
    told: Option<usize>,
    /// [`Body::places`].
    places: (u32, u32),
}

/// The bytes of [`Body::blocks`] at most, as it goes out and as it comes home: a page's line has room for no more beside
/// the rest (`ngfxe-core`'s `src/second.ts`: `ORDER_BYTES`, `BODY_BYTES`). What is left over goes the next time.
pub(crate) const BLOCKS_OUT: usize = 1 << 20;
const BLOCKS_HOME: usize = 1 << 18;

/// The steps in which a core that ran fewer than [`BUSY`] instructions has nothing to do, ten milliseconds of the
/// phone's time. In a call it runs some 340,000 in them, with a key's tone 120,000, idle 2,500 \[I: counted in the
/// 6230's scenes\]. Kept out it would hold a second core of the host's awake for nothing.
const IDLE: u64 = 260_000;
const BUSY: u64 = 16_250;

/// No network: the second node hears none.
pub(crate) struct NoNet;

impl AirL2 for NoNet {
    fn rxlev(&self, _: u16) -> i32 {
        NOISE_DBM
    }
    fn sync(&self, _: u16) -> Option<u8> {
        None
    }
    fn clock(&mut self, _: u64) -> AirClock {
        AirClock { frame: 0, start: 0 }
    }
    fn dl(&mut self, _: &mut Effects, _: &UmBlock, _: &mut L2Block) -> bool {
        false
    }
    fn ul(&mut self, _: &mut Effects, _: &UmBlock, _: &L2Block) {}
    fn rach(&mut self, _: &mut Effects, _: u16, _: u32, _: u8) {}
}

impl Engine for NoNet {
    fn layout(&self) -> Layout {
        Layout {
            arfcn: 62,
            bsic: 13,
            sdcch_tn: 1,
            tch_tn: 2,
            pdch_tn: None,
            pdch_more: 0,
            rxlev_dbm: -62,
            ticks_per_frame: ngfxe_gsm::tdma::ticks_per_frame(crate::TIME_BASE.step_hz()),
        }
    }
    fn tch_active(&self) -> bool {
        false
    }
}

impl Network for NoNet {
    fn on_air(&self) -> bool {
        false
    }
    fn call_active(&self) -> bool {
        false
    }
    fn call_active_at(&self) -> u64 {
        0
    }
    fn far_plan(&self) -> Option<Plan> {
        None
    }
    fn far_wants(&self, _: FarForm, _: &mut Vec<[u8; 32]>) {}
    fn far_give(&mut self, _: [u8; 32], _: &SoundContent) {}
    fn far_content(&self, _: &[u8; 32]) -> Option<&SoundContent> {
        None
    }
    fn sections(&self, _: &mut Vec<(u8, Leaf)>) {}
    fn visit_section(&mut self, _: u8, _: &mut dyn Visitor) {}
    fn report(&self, _: &mut dyn core::fmt::Write) -> core::fmt::Result {
        Ok(())
    }
}

/// Whether program byte `b` lies in memory the A-DSP shares (its API RAM, the DSPs' RAM, the SDRAM window).
fn outside(b: u32) -> bool {
    b.wrapping_sub(API_RAM) < crate::map::API_BYTES
        || b.wrapping_sub(SHARED_RAM) < crate::dsp_views::SHARED_BYTES
        || in_sdram(b)
}

/// Copies `new` over store `id` page by page where they differ; `f` takes each differing page's offset.
pub(crate) fn put(fab: &mut Fab, id: StoreId, new: &[u8], mut f: impl FnMut(u32)) {
    let old = fab.stores.bytes_mut(id);
    for (k, (o, n)) in old.chunks_mut(PAGE as usize).zip(new.chunks(PAGE as usize)).enumerate() {
        if o[..n.len()] != *n {
            o[..n.len()].copy_from_slice(n);
            f(k as u32 * PAGE);
        }
    }
}

/// The program bytes at which the A-DSP sees `[off, off + PAGE)` of store `id`: up to two places.
pub(crate) fn seen_at(fab: &Fab, id: StoreId, off: u32) -> [Option<AddrRange>; 2] {
    let at = |b: u32| {
        Some(AddrRange {
            start: u64::from(b),
            end: u64::from(b + PAGE),
        })
    };
    if id == fab.ids.adsp_iram {
        [at(off), None]
    } else if id == fab.ids.adsp {
        [
            at(BLOCK_BASE + off),
            if off == RESET_IN_BLOCK { at(RESET_PAGE) } else { None },
        ]
    } else if id == fab.ids.api_a {
        [at(API_RAM + off), None]
    } else if id == fab.ids.dsp_shared {
        [at(SHARED_RAM + off), None]
    } else {
        [None, None]
    }
}

impl Fab {
    /// The A-DSP's counts on its bus.
    pub(crate) fn a_counts(&self) -> Counts {
        let d = &self.dsps[A];
        Counts {
            mem: *d.views[MEM].counters(),
            io: *d.views[IO].counters(),
            foreign: d.foreign,
            announced: d.announced,
            n_stalled: d.n_stalled,
            fetch_busy: d.n_flash_fetch_busy,
            read_busy: d.n_flash_read_busy,
        }
    }

    pub(crate) fn set_a_counts(&mut self, c: &Counts) {
        let d = &mut self.dsps[A];
        *d.views[MEM].counters_mut() = c.mem;
        *d.views[IO].counters_mut() = c.io;
        d.foreign = c.foreign;
        d.announced = c.announced;
        d.n_stalled = c.n_stalled;
        d.n_flash_fetch_busy = c.fetch_busy;
        d.n_flash_read_busy = c.read_busy;
    }

    /// The blocks as the A-DSP finds them now, with the SDRAM's pages around `n` data words from `word` on where they are
    /// named.
    pub(crate) fn truth(&self, read: Option<(u32, u32)>) -> Truth {
        let d = &*self.d;
        let pages = read
            .map(|(word, n)| (words::byte_of(word), words::byte_of(word.wrapping_add(n.max(1) - 1))))
            .filter(|&(a, b)| a <= b && in_sdram(a) && in_sdram(b))
            .map(|(a, b)| (sdram_byte(a) & !(PAGE - 1), (sdram_byte(b) & !(PAGE - 1)) + PAGE));
        Truth {
            step: self.cx.now,
            ctsi: d.ctsi.clone(),
            codec: d.codec.clone(),
            stereo: d.stereo,
            pcm: d.pcm.clone(),
            uif: d.uif.clone(),
            mmi: d.mmi[A].clone(),
            api: d.api[A].clone(),
            rhea: d.rhea[A].clone(),
            xfer: d.xfer.clone(),
            latch: self.rhea_latch[A].clone(),
            mail: d.mail[A],
            dsps_mail: d.dsps_mail[A],
            audio: d.codec_control(),
            api_ram: self.stores.bytes(self.ids.api_a).to_vec(),
            shared: self.stores.bytes(self.ids.dsp_shared).to_vec(),
            sdram: pages.map_or((0, Vec::new()), |(p, end)| {
                (p, self.stores.bytes(self.ids.sdram)[p as usize..end as usize].to_vec())
            }),
        }
    }

    /// Takes the machine's blocks for this node's own.
    fn take_truth(&mut self, t: Truth) {
        let d = &mut *self.d;
        d.ctsi = t.ctsi;
        d.codec = t.codec;
        d.stereo = t.stereo;
        d.pcm = t.pcm;
        d.uif = t.uif;
        d.mmi[A] = t.mmi;
        d.api[A] = t.api;
        d.rhea[A] = t.rhea;
        d.xfer = t.xfer;
        self.rhea_latch[A] = t.latch;
        d.mail[A] = t.mail;
        d.dsps_mail[A] = t.dsps_mail;
        if let Some(s) = self.second.as_deref_mut() {
            s.audio = t.audio;
        }
        for (id, bytes) in [(self.ids.api_a, t.api_ram), (self.ids.dsp_shared, t.shared)] {
            let mut moved = Vec::new();
            put(self, id, &bytes, |off| moved.push(off));
            for off in moved {
                for r in seen_at(self, id, off).into_iter().flatten() {
                    self.dsps[A].dsp_code.push(r.start as u32, r.end as u32);
                }
            }
        }
        let (at, bytes) = t.sdram;
        self.stores.bytes_mut(self.ids.sdram)[at as usize..at as usize + bytes.len()].copy_from_slice(&bytes);
        self.quiet_until = self.second_due();
        self.levers.dsp_stale = true;
        self.cx.fx.touch();
        self.dsps[A].events += 1;
    }

    fn second_due(&self) -> u64 {
        let d = &*self.d;
        d.ctsi.ctsi.acting_due().min(d.codec.due()).min(d.pcm.due())
    }

    /// One of the core's accesses outside its own memory, done with value `v`: recorded, or, over known records, answered
    /// from them. Returns the value the core takes.
    pub(crate) fn second_access(&mut self, kind: Kind, at: u32, v: u16, pc: u32) -> u16 {
        let step = self.cx.now;
        // no waiting loop that makes one is passed over
        self.quiet_accesses = self.quiet_accesses.wrapping_add(1);
        let Some(s) = self.second.as_deref_mut() else { return v };
        if !s.rerun {
            s.recs.push_back(Rec {
                step,
                pc,
                kind,
                after: false,
                at,
                value: u64::from(v),
            });
            return v;
        }
        let r = s.get(s.at).copied();
        let Some(r) = r.filter(|r| r.step == step && r.pc == pc && r.kind == kind && r.at == at) else {
            panic!("the second node leaves its record: {kind:?} {at:06X} at step {step} pc {pc:06X}, known {r:?}");
        };
        let write = matches!(kind, Kind::PortWrite | Kind::Write);
        assert!(
            !write || r.value == u64::from(v),
            "the second node writes another value: {r:?}, {v:04X}"
        );
        s.at += 1;
        if s.at == s.end() && s.place == Place::Access {
            s.rerun = false;
            if let Some(t) = s.truth.take() {
                assert_eq!(t.step, step, "the blocks' step");
                self.take_truth(*t);
            }
        }
        r.value as u16
    }

    /// The core cannot take this step here.
    #[cold]
    pub(crate) fn second_home(&mut self, why: Why, at: u32) {
        self.dsps[A].events += 1;
        if let Some(s) = self.second.as_deref_mut()
            && s.home.is_none()
        {
            s.home = Some((why, at));
        }
    }

    /// Before a data write of the core at `word`, `v` its value: the bytes it replaces kept, and whether it goes to
    /// memory others see.
    pub(crate) fn second_write(&mut self, word: u32) -> bool {
        let b = words::byte_of(word);
        let place = if b.wrapping_sub(API_RAM) < crate::map::API_BYTES {
            Some((self.ids.api_a, b - API_RAM, true))
        } else if b.wrapping_sub(SHARED_RAM) < crate::dsp_views::SHARED_BYTES {
            Some((self.ids.dsp_shared, b - SHARED_RAM, true))
        } else if in_sdram(b) {
            Some((self.ids.sdram, sdram_byte(b), true))
        } else if b.wrapping_sub(BLOCK_BASE) < crate::dsp_views::BLOCK_BYTES[A] {
            Some((self.ids.adsp, b - BLOCK_BASE, false))
        } else if b >= RESET_PAGE {
            Some((self.ids.adsp, RESET_IN_BLOCK + (b - RESET_PAGE), false))
        } else {
            None
        };
        let Some((id, off, out)) = place else { return false };
        let at = off as usize;
        if let Some(&[x, y]) = self.stores.bytes(id).get(at..at + 2)
            && let Some(s) = self.second.as_deref_mut()
        {
            s.undo.push_back((id, off, [x, y]));
        }
        out
    }

    /// Whether a data read at `word` goes to memory others write.
    pub(crate) fn second_reads(&self, word: u32) -> bool {
        outside(words::byte_of(word))
    }

    /// After a fetch of `n` program bytes at `a`: code in memory others write is known by page.
    pub(crate) fn second_fetched(&mut self, a: u32, n: u32) {
        let (mut p, end) = (a & !(PAGE - 1), a + n);
        while p < end {
            if outside(p) {
                if in_sdram(p) {
                    self.second_home(Why::Sdram, p);
                } else if let Some(s) = self.second.as_deref_mut()
                    && !s.pages.contains(&p)
                {
                    s.pages.push(p);
                    self.second_home(Why::Page, p);
                }
            }
            p += PAGE;
        }
    }
}

impl TikuNode {
    /// The second node's sampling of the A-DSP: the lines its own blocks give, recorded where they moved.
    pub(crate) fn second_sample(&mut self) {
        self.fab.levers.dsp_stale = false;
        self.fab.seen.dsps = Some(crate::marks::dsps_of(&self.fab.d));
        let now = self.fab.cx.now;
        let lines = crate::dsp::lines(&self.fab.d, A);
        let Some(s) = self.fab.second.as_deref_mut() else {
            return;
        };
        if s.rerun {
            self.follow_dsp(A);
            return;
        }
        if self.dsps.as_deref().is_some_and(|d| d[A].agent.lines() != lines) {
            s.recs.push_back(Rec {
                step: now,
                pc: 0,
                kind: Kind::Lines,
                after: s.after,
                at: 0,
                value: lines.0,
            });
        }
        self.second_give(lines);
    }

    /// Gives the A-DSP its lines at the node's time.
    fn second_give(&mut self, lines: IrqInputs) {
        let t = Time(ticks(self.fab.cx.now));
        let Some(d) = self.dsps.as_deref_mut() else { return };
        let a = &mut d[A];
        let i = Inputs {
            hold: false,
            resets: a.agent.resets_seen(),
            clock_stopped: false,
            powered: true,
            lines,
            bus_held: false,
        };
        a.agent.sample(&i, t);
        a.follow(&mut self.agents[1 + A], t);
    }

    /// The second node's device phase: the CTSI, the codec interface and the A-DSP's serial port, whose dues are all it
    /// has.
    fn second_phase(&mut self) {
        let f = &mut *self.fab;
        let now = f.cx.now;
        {
            let mut ports = ngfxe_ip_upp::ctsi::Ports {
                ack: (),
                sim_clock: (),
                regevent: (),
                resetpath: (),
            };
            f.d.ctsi.ctsi.settle(now, &mut f.cx.fx, &mut ports);
            f.d.ctsi.ctsi.tick(now, &mut f.cx.fx, &mut ports);
        }
        f.drain();
        let audio = f.second.as_deref().map_or(0, |s| s.audio);
        while f.d.codec.due() <= now {
            // the second node plays nothing: the clip is the phone's to make
            let _ = f.d.stereo.end_frame(f.d.codec.clip_frames);
            let (at, k) = (f.d.codec.due(), f.d.codec.mic_sample());
            let heard = f.second.as_deref().map_or(0, |s| s.ears.heard(at, k));
            let word = ngfxe_ip_upp::uif::codec::mic_word(heard, audio);
            let _ = f.d.codec.end_frame(word);
            f.d.raise(wiring::UIF_CODEC);
        }
        let (sound, mic) = ngfxe_pmic_uem::audio::paths(audio);
        f.d.codec.set_paths_beside(now, sound, mic);
        // a headset's voice link stands as the last truth had it (`crate::voice`)
        while f.d.pcm.due() <= now {
            let (at, k) = (f.d.pcm.due(), f.d.pcm.frames);
            let heard = f.second.as_deref().map_or(0, |s| s.ears.heard(at, k));
            let _ = f.d.voice_frame(heard);
        }
        f.drain();
        let _ = f.cx.fx.take_touched();
        f.d.due_moved = 0;
        f.quiet_until = f.second_due();
        let (_, dsps) = crate::marks::moved(&f.seen, &f.d, crate::marks::ADSP_LINES);
        f.levers.dsp_stale |= dsps;
    }

    /// Drops what the second node's blocks printed or queued.
    fn second_hush(&mut self) {
        let f = &mut *self.fab;
        f.flush_lines();
        if f.cx.fx.has_diags() {
            f.cx.drain_diags(|_| {});
        }
        f.d.refused = None;
    }
}

impl Second {
    /// The second node over `node`, just built.
    pub(crate) fn new(mut node: Box<TikuNode>, how: How) -> Second {
        node.fab.second = Some(Box::new(Log {
            recs: VecDeque::new(),
            base: 0,
            at: 0,
            rerun: false,
            truth: None,
            place: Place::Access,
            pages: Vec::new(),
            undo: VecDeque::new(),
            undo_base: 0,
            home: None,
            transfers: how.transfers,
            moves_in: how.moves_in,
            after: false,
            audio: 0,
            ears: Ears::default(),
        }));
        Second {
            node,
            kept: VecDeque::new(),
            spare: Vec::new(),
            how,
            front: 0,
            halted: false,
            work_at: (0, 0),
            work: Work::default(),
            told: Some(0),
            places: (0, 0),
        }
    }

    /// Its translator begun anew once it has taken its places ([`How::places`]). It keeps what a block took when the
    /// block is dropped, so it grows for as long as the phone is used, and a page's worker refused memory ends the
    /// phone's run, for the A-DSP's state is there. The core stands between two runs and is not touched.
    fn renew(&mut self) {
        let n = self.node.dsp_places(A);
        self.places.0 = self.places.0.max(n);
        if n >= self.how.places {
            self.node.dsp_xlat_afresh(A);
            // the other node's knows most of those it makes from now on
            self.told = Some(0);
            self.places.1 += 1;
        }
    }

    /// The A-DSP's knobs.
    pub(crate) fn config(&self) -> Option<ngfxe_cpu_c55x::Config> {
        Some(*self.node.dsps.as_deref()?[A].agent.core().config())
    }

    fn log(&mut self) -> &mut Log {
        self.node.fab.second.as_deref_mut().expect("the second node's record")
    }

    /// Every step below it is done, its records made, and the lines at its top given.
    pub(crate) fn front(&self) -> u64 {
        self.front
    }

    /// The front and the core's instructions so far.
    pub(crate) fn work(&self) -> (u64, u64) {
        (self.front, if self.how.heavy { self.done() } else { 0 })
    }

    /// The core cannot go on here: its last record says why.
    pub(crate) fn halted(&self) -> bool {
        self.halted
    }

    /// Record `i`, where it is made and its step done.
    pub(crate) fn get(&self, i: u64) -> Option<Rec> {
        self.node.fab.second.as_deref()?.get(i).copied()
    }

    /// What the microphone will be heard as from now.
    pub(crate) fn hear(&mut self, e: Ears) {
        if let Some(l) = self.node.fab.second.as_deref_mut() {
            l.ears = e;
        }
    }

    /// Takes the A-DSP as `s` has it, at the top of its step with its lines given. Its records count from 0 again.
    pub(crate) fn start(&mut self, s: Box<Start>) {
        let n = &mut *self.node;
        self.spare.extend(self.kept.drain(..).map(|k| k.iram));
        self.halted = false;
        let f = &mut *n.fab;
        if let Some(l) = f.second.as_deref_mut() {
            l.recs.clear();
            l.base = 0;
            l.at = 0;
            l.rerun = false;
            l.truth = None;
            l.undo.clear();
            l.undo_base = 0;
            l.home = None;
            l.after = false;
            l.ears = s.ears;
        }
        f.cx.now = s.truth.step;
        f.cx.steps = s.steps;
        f.stop = None;
        f.d.brain.out[ngfxe_ip_wd2::brain::Row::Scr as usize] = s.scr[0];
        f.d.pll[0] = s.pll;
        f.d.dspmif[A] = s.dspmif;
        f.sync_flash();
        let agent = &mut n.dsps.as_deref_mut().expect("the DSPs")[A];
        if let Some((off, bytes)) = s.flash {
            let at = off as usize;
            f.stores.bytes_mut(f.ids.nor)[at..at + bytes.len()].copy_from_slice(&bytes);
            agent.agent.core_mut().flush_code();
        }
        f.dsps[A].wait = 0;
        let mut moved = Vec::new();
        for (id, bytes) in [(f.ids.adsp_iram, &s.body.iram), (f.ids.adsp, &s.body.block)] {
            put(f, id, bytes, |off| moved.push((id, off)));
        }
        for (id, off) in moved {
            for r in seen_at(f, id, off).into_iter().flatten() {
                agent.agent.invalidate_code(r);
            }
        }
        f.set_a_counts(&s.body.counts);
        f.d.hwe = s.body.hwe;
        agent.agent.restore(&s.body.agent);
        f.take_truth(s.truth);
        let _ = f.cx.fx.take_touched();
        f.seen.dsps = Some(crate::marks::dsps_of(&f.d));
        f.levers.dsp_stale = false;
        let t = Time(ticks(f.cx.now));
        agent.follow(&mut n.agents[1 + A], t);
        self.places = (0, 0);
        self.renew();
        let n = &mut *self.node;
        let _ = n.warm_dsp(A, &s.body.blocks);
        self.front = n.fab.cx.now;
        self.work_at = (self.front, self.done());
        self.keep();
    }

    /// The core's instructions.
    fn done(&self) -> u64 {
        let d = self.node.dsps.as_deref().expect("the DSPs");
        d[A].agent.core().instret()
    }

    /// Whether the core has had nothing to do for [`IDLE`] steps.
    fn idles(&mut self) -> bool {
        let (now, done) = (self.front, self.done());
        let (at, from) = self.work_at;
        // a set-back may take both below what they were
        if now < at || done < from || done - from >= BUSY {
            self.work_at = (now, done);
            return false;
        }
        !self.how.idle && now - at >= IDLE
    }

    /// Keeps the point it stands at: the top of a step, its lines given.
    fn keep(&mut self) {
        let mut iram = self.spare.pop().unwrap_or_default();
        let f = &*self.node.fab;
        iram.clear();
        iram.extend_from_slice(f.stores.bytes(f.ids.adsp_iram));
        let l = f.second.as_deref().expect("the record");
        let k = Kept {
            step: f.cx.now,
            at: l.end(),
            undo: l.undo_base + l.undo.len() as u64,
            agent: self.node.dsps.as_deref().expect("the DSPs")[A].agent.save(),
            iram,
            counts: f.a_counts(),
            hwe: f.d.hwe.clone(),
            xfer: f.d.xfer.clone(),
        };
        self.kept.push_back(k);
        self.work.kept += 1;
    }

    /// The machine's node has taken the records below `at` and passed step `step`: no set-back goes below either.
    pub(crate) fn passed(&mut self, at: u64, step: u64) {
        let mut moved = false;
        while self.kept.len() > 1 && self.kept[1].at <= at && self.kept[1].step <= step {
            if let Some(k) = self.kept.pop_front() {
                self.spare.push(k.iram);
            }
            moved = true;
        }
        if moved && let Some((at, undo)) = self.kept.front().map(|k| (k.at, k.undo)) {
            let l = self.log();
            let n = (at - l.base) as usize;
            l.recs.drain(..n);
            l.base = at;
            let n = (undo - l.undo_base) as usize;
            l.undo.drain(..n);
            l.undo_base = undo;
        }
    }

    /// Runs the steps below `limit`; `each`, asked at every run's top, may end it.
    pub(crate) fn run(&mut self, limit: u64, mut each: impl FnMut(&mut Second) -> bool) {
        while !self.halted {
            if self.node.fab.levers.dsp_stale {
                self.node.second_sample();
            }
            let now = self.node.fab.cx.now;
            self.front = now;
            if each(self) || now >= limit {
                break;
            }
            if self.idles() {
                self.give_up(Why::Idle);
                break;
            }
            if self.kept.back().is_none_or(|k| now >= k.step + self.how.every) {
                self.renew();
                self.keep();
            }
            let n = &mut *self.node;
            if n.agents[1 + A].gate().is_open() {
                n.fab.cx.steps = n.fab.cx.steps.wrapping_add(1);
                let b = Time(ticks(now + 1));
                let h = Time(ticks(n.fab.quiet_until.min(limit).max(now + 1)));
                let exit = n.run_dsp_to(A, b, h);
                self.work.ran += n.fab.cx.now + 1 - now;
                self.ran(exit);
            } else {
                let to = n.fab.quiet_until.max(now + 1).min(limit);
                n.fab.cx.steps = n.fab.cx.steps.wrapping_add(to - now);
                n.fab.cx.now = to;
                if to >= n.fab.quiet_until {
                    n.second_phase();
                }
                n.second_hush();
            }
        }
    }

    /// After the core's run, in the step it ended in.
    fn ran(&mut self, exit: RunExit) {
        let n = &mut *self.node;
        n.second_hush();
        let step = n.fab.cx.now;
        if n.fab.stop.take().is_some() || exit == RunExit::Stop {
            n.fab.second_home(Why::Stop, 0);
        }
        let l = self.log();
        if let Some((why, at)) = l.home.take() {
            // the step is the machine's node's: its records go
            while l
                .recs
                .back()
                .is_some_and(|r| r.step >= step && (r.kind != Kind::Lines || r.after))
            {
                l.recs.pop_back();
            }
            l.recs.push_back(Rec {
                step,
                pc: 0,
                kind: Kind::Home,
                after: false,
                at,
                value: why as u64,
            });
            self.halted = true;
            self.front = step;
            self.work.homes += 1;
            return;
        }
        let n = &mut *self.node;
        n.fab.cx.now = step + 1;
        if n.fab.cx.fx.touched() || step + 1 >= n.fab.quiet_until {
            n.second_phase();
            n.second_hush();
        }
    }

    /// The core goes home at the step it stands at.
    pub(crate) fn give_up(&mut self, why: Why) {
        let step = self.front;
        self.log().recs.push_back(Rec {
            step,
            pc: 0,
            kind: Kind::Home,
            after: false,
            at: 0,
            value: why as u64,
        });
        self.halted = true;
        self.work.homes += 1;
    }

    /// Back to the newest kept point at or before record `at` and step `step`.
    fn go_back(&mut self, at: u64, step: u64) {
        while self.kept.len() > 1 && self.kept.back().is_some_and(|k| k.at > at || k.step > step) {
            if let Some(k) = self.kept.pop_back() {
                self.spare.push(k.iram);
            }
        }
        let k = self.kept.back().expect("a kept point");
        assert!(k.at <= at && k.step <= step, "a set-back below the first kept point");
        let n = &mut *self.node;
        let f = &mut *n.fab;
        let agent = &mut n.dsps.as_deref_mut().expect("the DSPs")[A];
        let l = f.second.as_deref_mut().expect("the record");
        l.home = None;
        l.after = false;
        let mut pages: Vec<(StoreId, u32)> = Vec::new();
        while l.undo_base + l.undo.len() as u64 > k.undo {
            let Some((id, off, was)) = l.undo.pop_back() else { break };
            f.stores.bytes_mut(id)[off as usize..off as usize + 2].copy_from_slice(&was);
            let p = (id, off & !(PAGE - 1));
            if pages.last() != Some(&p) {
                pages.push(p);
            }
        }
        l.at = k.at;
        let id = f.ids.adsp_iram;
        put(f, id, &k.iram, |off| pages.push((id, off)));
        for (id, off) in pages {
            for r in seen_at(f, id, off).into_iter().flatten() {
                agent.agent.invalidate_code(r);
            }
        }
        agent.agent.restore(&k.agent);
        f.set_a_counts(&k.counts);
        f.d.hwe = k.hwe.clone();
        f.d.xfer = k.xfer.clone();
        f.dsps[A].wait = 0;
        f.cx.now = k.step;
        f.stop = None;
        let _ = f.cx.fx.take_touched();
        f.levers.dsp_stale = false;
        let t = Time(ticks(k.step));
        agent.follow(&mut n.agents[1 + A], t);
        self.halted = false;
    }

    /// The core over its known records to `place` (or to the last one's access), where `truth`'s blocks take over.
    fn over(&mut self, place: Place, truth: Option<Box<Truth>>) {
        let from = self.node.fab.cx.now;
        {
            let l = self.log();
            l.rerun = true;
            l.place = place;
            l.truth = truth;
        }
        let last = match place {
            Place::Access => {
                let l = self.log();
                l.get(l.end() - 1).map_or(from, |r| r.step) + 1
            }
            Place::Top(s) => s,
            Place::Tail(s) => s + 1,
        };
        loop {
            self.given(false);
            let now = self.node.fab.cx.now;
            if place == Place::Top(now) {
                self.arrive();
                break;
            }
            // to the next step whose lines move, or the last
            let l = self.log();
            let mut stop = last;
            let mut i = l.at;
            while let Some(r) = l.get(i) {
                if r.kind == Kind::Lines {
                    stop = stop.min(if r.after { r.step + 1 } else { r.step });
                    break;
                }
                i += 1;
            }
            let l = self.log();
            assert!(stop > now, "a record left behind at step {now}: {:?}", l.get(l.at));
            let n = &mut *self.node;
            if !n.agents[1 + A].gate().is_open() {
                n.fab.cx.now = stop;
                continue;
            }
            n.fab.quiet_until = stop;
            let _ = n.fab.cx.fx.take_touched();
            let exit = n.run_dsp_to(A, Time(ticks(now + 1)), Time(ticks(stop)));
            if !self.log().rerun {
                // the true value taken in this step: on from here as in a first run
                self.ran(exit);
                break;
            }
            self.node.second_hush();
            self.node.fab.stop = None;
            self.log().home = None;
            self.given(true);
            let s = self.node.fab.cx.now;
            if place == Place::Tail(s) {
                self.arrive();
                self.ran(exit);
                break;
            }
            self.node.fab.cx.now = s + 1;
        }
        self.work.rerun_steps += self.node.fab.cx.now - from;
    }

    /// Gives the core the lines the record has at the node's step, before or after its run there.
    fn given(&mut self, after: bool) {
        let now = self.node.fab.cx.now;
        loop {
            let l = self.log();
            let Some(r) = l
                .get(l.at)
                .copied()
                .filter(|r| r.kind == Kind::Lines && r.step == now && r.after == after)
            else {
                break;
            };
            l.at += 1;
            self.node.second_give(IrqInputs(r.value));
        }
    }

    /// The last known record passed: the true blocks take over.
    fn arrive(&mut self) {
        let now = self.node.fab.cx.now;
        let l = self.log();
        assert_eq!(l.at, l.end(), "records left at the set-back's end");
        l.rerun = false;
        if let Some(t) = l.truth.take() {
            assert_eq!(t.step, now, "the blocks' step");
            self.node.fab.take_truth(*t);
        }
    }

    /// Sets the core back: the records from `at` go, `last` comes after them where given, and it goes on at `place` with
    /// `truth`.
    pub(crate) fn back(&mut self, at: u64, last: Option<Rec>, place: Place, truth: Truth) {
        self.work.backs += 1;
        let step = match place {
            Place::Access => truth.step,
            Place::Top(s) | Place::Tail(s) => s,
        };
        self.go_back(at, step);
        let l = self.log();
        l.recs.truncate((at - l.base) as usize);
        l.recs.extend(last);
        self.over(place, Some(Box::new(truth)));
        if !self.halted {
            if self.node.fab.levers.dsp_stale {
                self.node.second_sample();
            }
            self.front = self.node.fab.cx.now;
        }
    }

    /// Takes the A-DSP home: at the top of step `step` with the records below `at` behind it.
    pub(crate) fn home(&mut self, at: u64, step: u64) -> Body {
        self.go_back(at, step);
        let l = self.log();
        l.recs.truncate((at - l.base) as usize);
        self.over(Place::Top(step), None);
        self.halted = true;
        self.places.0 = self.places.0.max(self.node.dsp_places(A));
        let n = &*self.node;
        let f = &*n.fab;
        Body {
            agent: n.dsps.as_deref().expect("the DSPs")[A].agent.save(),
            iram: f.stores.bytes(f.ids.adsp_iram).to_vec(),
            block: f.stores.bytes(f.ids.adsp).to_vec(),
            counts: f.a_counts(),
            hwe: f.d.hwe.clone(),
            blocks: n.dsp_profile_since(A, &mut self.told, BLOCKS_HOME),
            places: self.places,
        }
    }
}

/// The flash window's bytes in the NOR from `off`.
pub(crate) fn flash_window(fab: &Fab, off: u32) -> Vec<u8> {
    let b = fab.stores.bytes(fab.ids.nor);
    let at = (off as usize).min(b.len());
    b[at..(at + FLASH_UNIT as usize).min(b.len())].to_vec()
}
