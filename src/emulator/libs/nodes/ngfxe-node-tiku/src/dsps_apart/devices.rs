// SPDX-License-Identifier: MPL-2.0

//! The C-DSP's quiet ports of MFI, the coder, the SCU and the CTSI in its private runs (`crate::dsps_apart`). Such an
//! access is made with the parts of the devices it can change copied first, then judged by the quiet rule
//! (`crate::quiet`); a quiet one stands, else the copies are put back and the bundle stalls before it, as before any
//! other port. Only the C-DSP reaches MFI, the coder and the SCU; the CTSI is shared, and of it only the C-DSP's own
//! parts are copied (its masks, the timed state), the A-DSP going on beside them (below).
//!
//! What an access can change ([`MFI`] to [`CODER`], the parts copied):
//!
//! | Access | Rows | Parts |
//! |---|---|---|
//! | MFI read: `MFIRXSR`, a latch | `rx-fifo`, `mfi-latch` | MFI (its latches' counts, its receive FIFO) |
//! | MFI written: `MFITXSR`, the FSMs' program, the latches before a start | `tx-fifo`, `mfi-program` | MFI; what hearing to the access first moves: the cell's join (the receive side's samples, the transmit side's words) and the RF die; DBUS behind SIO-A |
//! | the SCU's `SCUAR` read | `coder-scu` | the SCU |
//! | the SCU's data latches written | `coder-scu` | the SCU; MFI, the join and the die, as hearing to the access first moves them |
//! | the coder's `CODERCR` read | `coder-scu` | the coder |
//! | the CTSI: its own masks written | `ctsi` | its masks (TIKU's part's `cdsp_mask`, [`CT_MASK`]) |
//! | the CTSI: the timing engine's registers either way, the RTC words written | `ctsi` | the timed state a sync moves, and the RTC word ([`CT_TIME`]) |
//! | the CTSI: its own masks, an `IIDR`, an `OSTCR` store read | `ctsi` | none |
//!
//! Every CTSI access also counts in the DSP half (a DSP's reads and writes, its accesses to the other side's
//! registers), the A-DSP's beside the window too: those counts are not copied but taken back by what the C-DSP's passed
//! accesses added ([`Copies::counts`]). For a bundle's stall, which comes while the C-DSP alone runs, the whole CTSI as
//! it stood at the bundle's first access to it is put back.
//!
//! Not copied, as nothing on these paths writes them: the burst front end (`ngfxe_bts::Bts`), which the node only
//! reads when it hears the air to an access (`Devs::before_rf_write` moves no frame), and the wires and the noise
//! floor, which move in device phases alone. An FSM entry due by a write's hearing would raise its interrupt there:
//! such a write is not made here.
//!
//! The access is made as the bus makes it (the I/O view's count, the device's callback) but what it queued is not
//! drained: one that queued anything (a raise, a post) is no quiet one, and what it queued is dropped as its copies
//! are put back, with the context's counts, its diagnostics and the step's touched mark.
//!
//! Each part is copied at its first change in a run (the window's top: journaled as [`Was::Devs`], put back by a
//! set-back, or by its own bundle's stall), and at its first change in each later bundle (put back by that bundle's
//! stall).
//!
//! The A-DSP's run beside the window comes after the C-DSP's private run, which went ahead of it: an access of the
//! A-DSP's to a block whose parts that run changed (MFI, the SCU, the coder, PUP for the RF die's reset, and of the
//! CTSI all but the A-DSP's own masks, the `IIDR`s and the `OSTCR` stores) would see them as the C-DSP left them later,
//! and a set-back would take back what it did there. The A-DSP's acknowledgements (`IIDR` writes) clear pending bits the
//! C-DSP's passed `IIDR` reads would see: each is an event, after which the C-DSP is set back past it, and its run
//! again reads the words as they were before them (kept, set aside for it, put back after). Such an access stalls (the
//! A-DSP's bundle runs again in the batch's step, after the C-DSP's part of it); its bundles keep what a stall undoes
//! while the C-DSP's changes stand. A bundle that already made an access, a write or a coprocessor's operation cannot
//! run again whole: there the access falls back instead. The C-DSP's changes are taken back to the window's top and
//! those of its steps up to the A-DSP's played again (its passed accesses are kept for that, [`Played`]), so the
//! devices stand as the steps one by one leave them for the access; the access is made, and is an event, which ends
//! the A-DSP's run in its step. The C-DSP is then set back past that step and runs again to it in lockstep with what
//! was played: each of its accesses there is the one played, its value taken, the devices not touched again. The
//! firmware's A-DSP reaches none of these blocks. Not state.

pub(crate) mod waits;

use alloc::boxed::Box;
use alloc::vec::Vec;

use ngfxe_cpu_c55x::BusFault;
use ngfxe_emu_bus::view::kind;
use ngfxe_emu_bus::{DevId, DeviceSet, words};
use ngfxe_emu_core::{Access, AccessAttrs, AccessCtx, AccessKind, Origin, Time, Width};
use ngfxe_ip_upp::coder::Coder;
use ngfxe_ip_upp::ctsi::tdma::{self, Tdma};
use ngfxe_ip_upp::ctsi::tiku::{self, TikuCtsi};
use ngfxe_ip_upp::mfi::Mfi;
use ngfxe_ip_upp::scu::Scu;
use ngfxe_part_rf::Helgo;
use ngfxe_pmic_uem::dbus::Dbus;
use ngfxe_subsys_lead3::instance::IO;
use ngfxe_subsys_radio::RxDelay;

use super::{Meet, Was};
use crate::devs::Devs;
use crate::dsp_bus::MASTERS;
use crate::fabric::{Fab, ticks};
use crate::map::{Answer, BLOCKS};
use crate::radio::{CellRx, CellTx};

/// MFI: its latches, its receive and transmit paths, its FSMs.
pub(crate) const MFI: u8 = 1;
/// The cell's join, with a cell on the air: the receive side's staged samples and the transmit side's words.
pub(crate) const CELL: u8 = 2;
/// The board's RF die, where one is fitted.
pub(crate) const DIE: u8 = 4;
/// DBUS behind MFI's SIO-A.
pub(crate) const DBUS: u8 = 8;
/// The SCU.
pub(crate) const SCU: u8 = 16;
/// The coder.
pub(crate) const CODER: u8 = 32;
/// The C-DSP's masks in the CTSI (TIKU's part, `cdsp_mask`).
pub(crate) const CT_MASK: u8 = 64;
/// The CTSI's timed state, which a timing row's sync brings to the access: the MCU timer, the sleep clock and the DSP
/// half's timing engine with its latches; and the RTC word ([`Timed`]).
pub(crate) const CT_TIME: u8 = 128;

/// The C-DSP's mask pairs in TIKU's CTSI (`CTSIDSPIMSR`/`IMCR` 1 to 9), by byte offset.
fn cdsp_mask_reg(off: u32) -> bool {
    (tiku::cdsp_imsr(0)..=tiku::cdsp_imsr(6) + 2).contains(&off)
        || (tiku::cdsp_imsr(7)..=tiku::cdsp_imsr(8) + 2).contains(&off)
}

/// The A-DSP's mask pairs.
fn adsp_mask_reg(off: u32) -> bool {
    (tiku::adsp_imsr(0)..=tiku::adsp_imsr(8) + 2).contains(&off)
}

/// The nine banks' `IIDR` words.
fn iidr_reg(off: u32) -> Option<usize> {
    (0..tiku::BANKS).find(|&b| tiku::iidr_off(b as u32) == off)
}

/// The OS timers' `OSTCR` stores (`+0x142` to `+0x148`).
fn ostcr_reg(off: u32) -> bool {
    (0x142..=0x148).contains(&off)
}

/// The parts an access at byte offset `off` of block `answer` can change, a write or a read, where its quiet ports are
/// the C-DSP's to pass: MFI's, the SCU's and the coder's, which it alone reaches; of the CTSI, its own masks (a read
/// changes nothing but the access counts), the `IIDR` and `OSTCR` reads (likewise), the RTC words and the timing
/// engine's registers (synced to the access). Not the A-DSP's masks.
fn parts_of(answer: Answer, off: u32, write: bool) -> Option<u8> {
    Some(match (answer, write) {
        (Answer::Mfi, false) => MFI,
        (Answer::Mfi, true) => MFI | CELL | DIE | DBUS,
        (Answer::Scu, false) => SCU,
        (Answer::Scu, true) => SCU | MFI | CELL | DIE,
        (Answer::Coder, false) => CODER,
        (Answer::Ctsi, _) if cdsp_mask_reg(off) => {
            if write {
                CT_MASK
            } else {
                0
            }
        }
        (Answer::Ctsi, _) if adsp_mask_reg(off) => return None,
        (Answer::Ctsi, false) if iidr_reg(off).is_some() || ostcr_reg(off) => 0,
        (Answer::Ctsi, _) if off == ngfxe_ip_upp::ctsi::dsp::RTCSR || off == ngfxe_ip_upp::ctsi::dsp::RTCCR => {
            if write { CT_TIME } else { 0 }
        }
        (Answer::Ctsi, _) if tdma::owns(off) && off != 0x0F0 => CT_TIME,
        _ => return None,
    })
}

/// The parts an access at byte offset `off` of block `answer` can reach, either way: what the A-DSP must not reach
/// beside the C-DSP's changes. Of the CTSI, all but its own masks, the `IIDR`s and the `OSTCR` stores, which no part
/// of the C-DSP's holds (the shared access counts are taken back by the C-DSP's own, [`Copies::counts`]).
fn reaches(answer: Answer, off: u32) -> u8 {
    match answer {
        Answer::Mfi | Answer::Scu => MFI | CELL | DIE | DBUS | SCU,
        Answer::Coder => CODER,
        Answer::Pup => DIE,
        Answer::Ctsi if adsp_mask_reg(off) || iidr_reg(off).is_some() || ostcr_reg(off) => 0,
        Answer::Ctsi => CT_MASK | CT_TIME,
        _ => 0,
    }
}

/// The CTSI's timed state ([`CT_TIME`]): the fields a sync moves (the MCU timer's counters and edges, the sleep clock,
/// its arrivals' count) and the DSP half's timing engine, its latches and the RTC word.
#[derive(Clone, Debug)]
struct Timed {
    mtpcr: u16,
    mtcr: u16,
    edges_done: u64,
    next_edge: u64,
    n_input_edges: u64,
    n_mtcr_incs: u64,
    n_match: u64,
    scc: u32,
    n_regev: u64,
    tdma: Tdma,
    latch: [u16; ngfxe_ip_upp::ctsi::NREGS as usize],
    rtc: u16,
}

impl Timed {
    /// `c`'s, where its DSP half is attached (LLE mode).
    fn of(c: &TikuCtsi) -> Option<Timed> {
        let (b, h) = (&c.ctsi, c.ctsi.dsp_half()?);
        Some(Timed {
            mtpcr: b.mtpcr,
            mtcr: b.mtcr,
            edges_done: b.edges_done,
            next_edge: b.next_edge,
            n_input_edges: b.n_input_edges,
            n_mtcr_incs: b.n_mtcr_incs,
            n_match: b.n_match,
            scc: b.scc,
            n_regev: b.n_regev,
            tdma: h.tdma.clone(),
            latch: h.latch,
            rtc: h.rtc,
        })
    }

    /// Exchanged with `c`'s.
    fn swap(&mut self, c: &mut TikuCtsi) {
        let b = &mut c.ctsi;
        core::mem::swap(&mut self.mtpcr, &mut b.mtpcr);
        core::mem::swap(&mut self.mtcr, &mut b.mtcr);
        core::mem::swap(&mut self.edges_done, &mut b.edges_done);
        core::mem::swap(&mut self.next_edge, &mut b.next_edge);
        core::mem::swap(&mut self.n_input_edges, &mut b.n_input_edges);
        core::mem::swap(&mut self.n_mtcr_incs, &mut b.n_mtcr_incs);
        core::mem::swap(&mut self.n_match, &mut b.n_match);
        core::mem::swap(&mut self.scc, &mut b.scc);
        core::mem::swap(&mut self.n_regev, &mut b.n_regev);
        if let Some(h) = b.dsp_half_mut() {
            core::mem::swap(&mut self.tdma, &mut h.tdma);
            core::mem::swap(&mut self.latch, &mut h.latch);
            core::mem::swap(&mut self.rtc, &mut h.rtc);
        }
    }
}

/// Bank `bank`'s pending word (0 to 8): the UPP block's seven, then TIKU's part's two.
fn pending_mut(c: &mut TikuCtsi, bank: usize) -> &mut u16 {
    if bank < ngfxe_ip_upp::ctsi::GROUPS {
        &mut c.ctsi.pending[bank]
    } else {
        &mut c.part.pending[(bank - ngfxe_ip_upp::ctsi::GROUPS) & 1]
    }
}

/// The DSP half's access counts (a DSP's reads, its writes, its accesses to the other side's registers).
fn counts_of(c: &TikuCtsi) -> [u64; 3] {
    c.ctsi
        .dsp_half()
        .map_or([0; 3], |h| [h.n_dsp_reads, h.n_dsp_writes, h.n_foreign])
}

/// The DSP half's access counts and what its accesses to the other side's registers were: all a CTSI read that changes
/// no part ([`parts_of`]) moves.
type Counted = ([u64; 3], [u32; 5]);

/// `c`'s ([`Counted`]).
fn counted_of(c: &TikuCtsi) -> Counted {
    (counts_of(c), c.ctsi.dsp_half().map_or([0; 5], |h| h.foreign_seen))
}

/// `c`'s set to `counted` ([`counted_of`]).
fn set_counted(c: &mut TikuCtsi, (counts, seen): Counted) {
    if let Some(h) = c.ctsi.dsp_half_mut() {
        [h.n_dsp_reads, h.n_dsp_writes, h.n_foreign] = counts;
        h.foreign_seen = seen;
    }
}

/// Copies of parts of the devices, those [`DevsCopy::held`] names standing (not state).
#[derive(Debug, Default)]
pub(crate) struct DevsCopy {
    /// The parts whose copies stand.
    held: u8,
    mfi: Option<Box<Mfi>>,
    rx: Option<CellRx>,
    tx: Option<Box<CellTx>>,
    delay: Option<Box<RxDelay>>,
    die: Option<Helgo>,
    dbus: Option<Dbus>,
    scu: Option<Scu>,
    coder: Option<Coder>,
    cmask: Option<[u16; tiku::BANKS]>,
    timed: Option<Box<Timed>>,
}

/// `from` into `slot`, its room reused.
fn keep<T: Clone>(slot: &mut Option<T>, from: &T) {
    match slot {
        Some(s) => s.clone_from(from),
        None => *slot = Some(from.clone()),
    }
}

impl DevsCopy {
    /// Copies `parts` of `d` (each present in it), which then stand.
    fn take(&mut self, d: &Devs, parts: u8) {
        if parts & MFI != 0 {
            match &mut self.mfi {
                Some(m) => (**m).clone_from(&d.mfi),
                None => self.mfi = Some(d.mfi.clone()),
            }
        }
        if parts & CELL != 0
            && let Some(c) = d.radio.cell.as_deref()
        {
            keep(&mut self.rx, &c.rx);
            match &mut self.tx {
                Some(t) => (**t).clone_from(&c.tx),
                None => self.tx = Some(Box::new(c.tx.clone())),
            }
            // a block a write's hearing completes goes onto the delay line, where the board has one
            if let Some(l) = d.radio.delay.as_deref() {
                match &mut self.delay {
                    Some(s) => (**s).clone_from(l),
                    None => self.delay = Some(Box::new(l.clone())),
                }
            }
        }
        if parts & DIE != 0
            && let Some(h) = d.radio.helgo.as_ref()
        {
            keep(&mut self.die, h);
        }
        if parts & DBUS != 0 {
            keep(&mut self.dbus, &d.dbus);
        }
        if parts & SCU != 0 {
            keep(&mut self.scu, &d.scu);
        }
        if parts & CODER != 0 {
            keep(&mut self.coder, &d.coder);
        }
        if parts & CT_MASK != 0 {
            self.cmask = Some(d.ctsi.part.cdsp_mask);
        }
        if parts & CT_TIME != 0 {
            self.timed = Timed::of(&d.ctsi).map(Box::new);
        }
        self.held |= parts;
    }

    /// Puts the standing copies of `parts` back into `d` (exchanged: the copies then hold what they replaced, and no
    /// longer stand).
    pub(crate) fn put_back(&mut self, d: &mut Devs, parts: u8) {
        let p = parts & self.held;
        if p == 0 {
            return;
        }
        if p & MFI != 0
            && let Some(m) = self.mfi.as_mut()
        {
            core::mem::swap(&mut d.mfi, m);
        }
        if p & CELL != 0
            && let Some(c) = d.radio.cell.as_deref_mut()
            && let (Some(rx), Some(tx)) = (self.rx.as_mut(), self.tx.as_mut())
        {
            core::mem::swap(&mut c.rx, rx);
            core::mem::swap(&mut c.tx, &mut **tx);
            if let (Some(l), Some(s)) = (d.radio.delay.as_deref_mut(), self.delay.as_deref_mut()) {
                core::mem::swap(l, s);
            }
        }
        if p & DIE != 0
            && let (Some(h), Some(s)) = (d.radio.helgo.as_mut(), self.die.as_mut())
        {
            core::mem::swap(h, s);
        }
        if p & DBUS != 0
            && let Some(s) = self.dbus.as_mut()
        {
            core::mem::swap(&mut d.dbus, s);
        }
        if p & SCU != 0
            && let Some(s) = self.scu.as_mut()
        {
            core::mem::swap(&mut d.scu, s);
        }
        if p & CODER != 0
            && let Some(s) = self.coder.as_mut()
        {
            core::mem::swap(&mut d.coder, s);
        }
        if p & CT_MASK != 0
            && let Some(s) = self.cmask.as_mut()
        {
            core::mem::swap(&mut d.ctsi.part.cdsp_mask, s);
        }
        if p & CT_TIME != 0
            && let Some(s) = self.timed.as_mut()
        {
            s.swap(&mut d.ctsi);
        }
        self.held &= !p;
    }

    /// No copy stands.
    pub(crate) fn clear(&mut self) {
        self.held = 0;
    }

    /// The parts whose copies stand.
    pub(crate) const fn held(&self) -> u8 {
        self.held
    }
}

/// A C-DSP access passed in its first run, kept to be played again (the module doc).
#[derive(Copy, Clone, Debug)]
pub(crate) struct Played {
    /// The step it was made in.
    step: u64,
    /// The port, and the value written (`None`: a read).
    port: u16,
    value: Option<u16>,
    /// Its block and byte offset there, and its pc.
    dev: DevId,
    off: u32,
    pc: u32,
    /// The value it read or wrote.
    v: u16,
}

/// The copies of a private run, and what it played (not state).
#[derive(Debug, Default)]
pub(crate) struct Copies {
    /// Each part as it was at its first change in the run.
    top: DevsCopy,
    /// Each part as it was at its first change in the bundle in progress, where its first change in the run came in an
    /// earlier bundle.
    bundle: DevsCopy,
    /// The parts whose first change in the run came in the bundle in progress.
    new: u8,
    /// The accesses a first run passed, oldest first.
    played: Vec<Played>,
    /// Their count at the bundle's start.
    played_bundle: usize,
    /// A run again after a fallback: the next of [`Copies::played`] to take in place of the access, and the end of those
    /// to take.
    replay: Option<(usize, usize)>,
    /// The A-DSP's bundle beside the window has made an access, a write or a coprocessor's operation.
    pub(crate) a_committed: bool,
    /// The CTSI's counts as they stood at the bundle's first access to it, put back if the bundle stalls (only the
    /// C-DSP runs then); and the CTSI whole as it stood there, while [`Copies::ctsi_held`]: from the bundle's first
    /// access that can change more than the counts.
    ctsi_counted: Option<Counted>,
    ctsi: Option<Box<TikuCtsi>>,
    ctsi_held: bool,
    /// What the run's passed CTSI accesses added to the DSP half's counts ([`counts_of`]), which the A-DSP's add to
    /// as well: a set-back or a fallback takes these back rather than a copy. And their sum at the bundle's start.
    counts: [u64; 3],
    counts_bundle: [u64; 3],
    /// The A-DSP's acknowledgements beside the window: the bank, its pending word before and after. The C-DSP's run
    /// again reads the words as they were before ([`Fab::apart_acks_swap`]).
    acks: Vec<(usize, u16, u16)>,
}

impl Copies {
    /// A first run starts: no copy stands, nothing played.
    pub(crate) fn start(&mut self) {
        self.top.clear();
        self.bundle.clear();
        self.new = 0;
        self.played.clear();
        self.played_bundle = 0;
        self.replay = None;
        self.ctsi_let_go();
        self.counts = [0; 3];
        self.counts_bundle = [0; 3];
    }

    /// A run again starts: no copy stands; what was played kept for it.
    pub(crate) fn start_again(&mut self) {
        self.top.clear();
        self.bundle.clear();
        self.new = 0;
        self.played_bundle = self.played.len();
        self.ctsi_let_go();
        self.counts = [0; 3];
        self.counts_bundle = [0; 3];
    }

    /// The A-DSP's run beside the window starts: no acknowledgement of its kept.
    pub(crate) fn second_starts(&mut self) {
        self.a_committed = false;
        self.acks.clear();
    }

    /// The window is over: nothing left to take.
    pub(crate) fn window_ends(&mut self) {
        self.replay = None;
    }

    /// A bundle starts: the last one's copies let go.
    pub(crate) fn bundle_starts(&mut self) {
        self.bundle.clear();
        self.new = 0;
        self.played_bundle = self.played.len();
        self.ctsi_let_go();
        self.counts_bundle = self.counts;
    }

    /// The CTSI's copies of the bundle let go.
    fn ctsi_let_go(&mut self) {
        self.ctsi_counted = None;
        self.ctsi_held = false;
    }

    /// Keeps `c` for the bundle's stall before an access to it that can change `parts`: its counts at the bundle's
    /// first, all of it at the first that can change more.
    fn ctsi_keep(&mut self, c: &TikuCtsi, parts: u8) {
        let counted = *self.ctsi_counted.get_or_insert_with(|| counted_of(c));
        if self.ctsi_held || parts == 0 {
            return;
        }
        let k = match &mut self.ctsi {
            Some(k) => {
                (**k).clone_from(c);
                k
            }
            none => none.insert(Box::new(c.clone())),
        };
        set_counted(k, counted);
        self.ctsi_held = true;
    }

    /// The bundle in progress stalls: the parts it changed first in this bundle that an earlier bundle had changed put
    /// back (those it changed first in the run come back with their journal's entries), and what it played forgotten.
    pub(crate) fn bundle_stalls(&mut self, d: &mut Devs) {
        let held = self.bundle.held();
        self.bundle.put_back(d, held);
        if self.replay.is_none() {
            self.played.truncate(self.played_bundle);
        }
        if self.ctsi_held
            && let Some(c) = self.ctsi.as_mut()
        {
            core::mem::swap(&mut d.ctsi, &mut **c);
        } else if let Some(counted) = self.ctsi_counted {
            set_counted(&mut d.ctsi, counted);
        }
        self.ctsi_let_go();
        self.counts = self.counts_bundle;
    }

    /// A journal's [`Was::Devs`] undone: `parts` as they were at their first change in the run.
    pub(crate) fn undo(&mut self, d: &mut Devs, parts: u8) {
        self.top.put_back(d, parts);
        self.new &= !parts;
    }

    /// The parts the run changed whose copies from its first change stand.
    pub(crate) const fn changed(&self) -> u8 {
        self.top.held()
    }
}

impl Fab {
    /// The A-DSP's access to port `port` in its run beside the C-DSP's window, where the block it reaches holds parts
    /// the C-DSP's private run changed (the module doc): the stall, or where its bundle cannot run again whole (or
    /// `dsps-apart.fall-back` asks it, for the tests) the fallback, `true`: the access then made is an event.
    pub(crate) fn apart_reach(&mut self, port: u16) -> Result<bool, BusFault> {
        let changed = self.apart.copies.changed();
        if changed == 0 {
            return Ok(false);
        }
        let b = words::byte_of(u32::from(port));
        let d = &mut self.dsps[1];
        let Some((dev, base)) = d
            .io_region(b)
            .and_then(|ri| d.views[IO].region(ri))
            .and_then(|r| Some((r.dev?, r.base)))
        else {
            return Ok(false);
        };
        let parts = BLOCKS
            .get(usize::from(dev.0))
            .map_or(0, |k| reaches(k.answer, b.wrapping_sub(base)));
        if parts == 0 {
            return Ok(false);
        }
        self.apart_w.stats.a_reached += 1;
        if parts & changed == 0 {
            return Ok(false);
        }
        if !self.apart.copies.a_committed && !self.levers.apart_fall_back {
            self.apart_w.stats.a_stalled += 1;
            return Err(BusFault::Stall);
        }
        self.apart_fall_back();
        Ok(true)
    }

    /// After an A-DSP's access beside a window (`fell_back`: its fallback's): its bundle has made one, and a fallback's
    /// is an event, which ends its run in its step.
    pub(crate) fn apart_made(&mut self, fell_back: bool) {
        if self.apart.second {
            self.apart.copies.a_committed = true;
            if fell_back {
                self.dsps[1].events += 1;
            }
        }
    }

    /// The A-DSP's fallback at its step (the module doc): the C-DSP's changes taken back to the window's top, those of
    /// its steps up to this one played again, and its run again to take them.
    fn apart_fall_back(&mut self) {
        let t = self.cx.now;
        let c = &mut self.apart.copies;
        let held = c.top.held();
        c.top.put_back(&mut self.d, held);
        let n = c.played.iter().take_while(|p| p.step <= t).count();
        self.apart_uncount();
        for i in 0..n {
            let p = self.apart.copies.played[i];
            if self.apart_play(&p) != p.v {
                self.apart_w.stats.replay_differs += 1;
            }
        }
        self.apart.copies.replay = Some((0, n));
        self.apart_w.stats.a_fell_back += 1;
    }

    /// Takes back what the run's passed CTSI accesses added to the DSP half's access counts ([`Copies::counts`]).
    pub(crate) fn apart_uncount(&mut self) {
        let n = core::mem::take(&mut self.apart.copies.counts);
        self.apart.copies.counts_bundle = [0; 3];
        if let Some(h) = self.d.ctsi.ctsi.dsp_half_mut() {
            h.n_dsp_reads = h.n_dsp_reads.wrapping_sub(n[0]);
            h.n_dsp_writes = h.n_dsp_writes.wrapping_sub(n[1]);
            h.n_foreign = h.n_foreign.wrapping_sub(n[2]);
        }
    }

    /// Before an A-DSP write beside a window to port `port`: where it is a CTSI `IIDR` (an acknowledgement), the bank
    /// and its pending word now.
    pub(crate) fn apart_ack_before(&mut self, port: u16) -> Option<(usize, u16)> {
        let b = words::byte_of(u32::from(port));
        let d = &mut self.dsps[1];
        let r = d.io_region(b).and_then(|ri| d.views[IO].region(ri))?;
        let (dev, off) = (r.dev?, b.wrapping_sub(r.base));
        if !matches!(BLOCKS.get(usize::from(dev.0))?.answer, Answer::Ctsi) {
            return None;
        }
        let bank = iidr_reg(off)?;
        Some((bank, *pending_mut(&mut self.d.ctsi, bank)))
    }

    /// After that write: the bank's word before and now kept, for the C-DSP's run again.
    pub(crate) fn apart_ack_after(&mut self, (bank, before): (usize, u16)) {
        let after = *pending_mut(&mut self.d.ctsi, bank);
        self.apart.copies.acks.push((bank, before, after));
    }

    /// The A-DSP's acknowledgements beside the window set aside for the C-DSP's run again (`back`: each bank's word as
    /// before the first) and put back after it (as after the last).
    pub(crate) fn apart_acks_swap(&mut self, back: bool) {
        let acks = core::mem::take(&mut self.apart.copies.acks);
        if back {
            for &(bank, before, _) in acks.iter().rev() {
                *pending_mut(&mut self.d.ctsi, bank) = before;
            }
        } else {
            for &(bank, _, after) in &acks {
                *pending_mut(&mut self.d.ctsi, bank) = after;
            }
        }
        self.apart.copies.acks = acks;
    }

    /// Makes the C-DSP's access `p` again on the devices, as it was made: the value read or written.
    fn apart_play(&mut self, p: &Played) -> u16 {
        let ac = AccessCtx {
            master: MASTERS[0],
            origin: Origin {
                pc: p.pc,
                lr: 0,
                mode: 0,
            },
            attrs: AccessAttrs::CPU,
            time: Time(ticks(p.step)),
        };
        let space = self.dsps[0].views[IO].space();
        let kind = if p.value.is_some() {
            AccessKind::Write
        } else {
            AccessKind::Read
        };
        let a = Access::new(&ac, space, p.off, Width::W16, kind);
        let touched = self.cx.fx.touched();
        let cb = self.cx.fx.enter_callback(p.value.is_some());
        let v = match p.value {
            Some(v) => {
                DeviceSet::write(&mut *self.d, p.dev, &a, u32::from(v), &mut self.stores, &mut self.cx.fx);
                v
            }
            None => DeviceSet::read(&mut *self.d, p.dev, &a, &mut self.stores, &mut self.cx.fx) as u16,
        };
        let _ = self.cx.fx.leave_callback(cb);
        if !touched {
            let _ = self.cx.fx.take_touched();
        }
        v
    }

    /// A private run's access to port `port` from a block (`value` `None` reads), its bundle's last guard: made by the
    /// interpreter's journal ([`Fab::apart_device`]) where the port is one its switch lets in, the timing controller's
    /// reads (`dsps-apart.reads`), MFI, the coder and the SCU (`dsps-apart.radio`). `None` refuses, everything put back,
    /// what stopped the run too: the interpreter's bundle decides. It needs none of the DSP's RAM, which the executor
    /// holds.
    #[cfg(dsp_xlat)]
    pub(crate) fn apart_block_io(&mut self, port: u16, value: Option<u16>, pc: u32) -> Option<u16> {
        // a run again that must get the first run's answers is the interpreter's
        if self.apart.copies.replay.is_some() || self.apart.met.is_some() || self.dsp_index() != 0 {
            return None;
        }
        let d = &mut self.dsps[0];
        let ri = d.io_region(words::byte_of(u32::from(port)))?;
        let dev = d.views[IO].region(ri)?.dev?;
        let radio = match BLOCKS.get(usize::from(dev.0))?.answer {
            Answer::Ctsi if value.is_none() && self.levers.apart_reads => false,
            Answer::Mfi | Answer::Scu | Answer::Coder if self.levers.apart_radio => true,
            _ => return None,
        };
        let old_port = self.apart.port;
        self.apart_bundle();
        match self.apart_device(port, value, pc, true)? {
            Ok(v) => {
                match value {
                    None => ngfxe_subsys_lead3::bus::io_read_done(self, port, v),
                    Some(x) => ngfxe_subsys_lead3::bus::io_write_done(self, port, x),
                }
                if radio {
                    self.apart_w.stats.port_blocks[usize::from(value.is_some())] += 1;
                } else if self.apart.keep {
                    self.apart_w.stats.private_reads += 1;
                } else {
                    self.apart_w.stats.retry_reads += 1;
                }
                Some(v)
            }
            Err(_) => {
                self.apart.met = None;
                self.apart.port = old_port;
                None
            }
        }
    }

    /// A private run's access to port `port` (`value` `None` reads) at `pc`, where it is a quiet port of MFI, the coder
    /// or the SCU on the C-DSP (the module doc): the value it read or wrote where it stands; the stall where it was no
    /// quiet one, what it did put back. `None` where the port is no such one or the access may not be made here, nothing
    /// done. `last` says that nothing after it can stall its bundle.
    pub(crate) fn apart_device(
        &mut self,
        port: u16,
        value: Option<u16>,
        pc: u32,
        last: bool,
    ) -> Option<Result<u16, BusFault>> {
        let k = self.dsp_index();
        // a run again after the A-DSP's fallback: each access there the one played, its value taken
        if k == 0
            && let Some((i, end)) = self.apart.copies.replay
            && i < end
        {
            let p = self.apart.copies.played[i];
            if p.port == port && p.value == value {
                self.apart.copies.replay = Some((i + 1, end));
                let c = self.dsps[0].views[IO].counters_mut();
                if value.is_some() {
                    c.n_writes += 1;
                } else {
                    c.n_reads += 1;
                }
                return Some(Ok(p.v));
            }
            // not the access played (its run again is the same run): made as any, counted
            self.apart_w.stats.replay_differs += 1;
            self.apart.copies.replay = None;
        }
        if k != 0 || self.cx.fx.tracing() || !self.nothing_pending() {
            return None;
        }
        let write = value.is_some();
        let b = words::byte_of(u32::from(port));
        let d = &mut self.dsps[k];
        let ri = d.io_region(b)?;
        let r = d.views[IO].region(ri)?;
        if r.kind != kind::MMIO || !r.accepts(Width::W16) {
            return None;
        }
        let (dev, off) = (r.dev?, b.wrapping_sub(r.base));
        let (row, moves) = crate::quiet::port(dev, off, write)?;
        let answer = BLOCKS.get(usize::from(dev.0))?.answer;
        let mut parts = parts_of(answer, off, write)?;
        if self.levers.quiet_rows & row.bit() == 0 {
            return None;
        }
        let ctsi = matches!(answer, Answer::Ctsi);
        let ac = AccessCtx {
            master: MASTERS[k],
            origin: Origin { pc, lr: 0, mode: 0 },
            attrs: AccessAttrs::CPU,
            time: Time(ticks(self.cx.now)),
        };
        // a write's hearing would run an FSM entry due by it, which raises its interrupt
        if write
            && !ctsi
            && self
                .d
                .mfi
                .fsm
                .next()
                .is_some_and(|t| t <= ngfxe_ip_upp::clock::ticks(ac.time))
        {
            return None;
        }
        if self.d.radio.cell.is_none() {
            parts &= !CELL;
        }
        if self.d.radio.helgo.is_none() {
            parts &= !DIE;
        }
        // A timing register read while the CTSI acts on nothing by now nor before the window's end is quiet before it is
        // made: its sync takes edges that raise nothing and move no output, and the due stays; not before the timing
        // engine runs, which the first such read starts. Where nothing after it can stall its bundle either, it needs no
        // copy for that.
        let sure = last && !write && moves == crate::quiet::Moves::Ctsi && {
            let (now, end) = (ngfxe_ip_upp::clock::ticks(ac.time), self.window());
            self.d
                .ctsi
                .ctsi
                .read_quiet_until(self.levers.ctsi_edges, now, end)
                .is_some()
        };
        // the copies: a part's first change in the run journaled, a later bundle's first kept for its stall
        let c = &mut self.apart.copies;
        let first = parts & !c.top.held();
        if first != 0 {
            c.top.take(&self.d, first);
            c.new |= first;
            self.apart.journal.push(Was::Devs(first));
        }
        let c = &mut self.apart.copies;
        // the CTSI for the bundle's stall by itself, its parts' later bundles' copies besides
        let later = parts & !c.new & !c.bundle.held() & !(CT_MASK | CT_TIME);
        if later != 0 {
            c.bundle.take(&self.d, later);
        }
        if ctsi && !sure {
            c.ctsi_keep(&self.d.ctsi, parts);
        }
        let ctsi_counts = counts_of(&self.d.ctsi);
        #[cfg(debug_assertions)]
        let was = (ctsi && parts == 0).then(|| self.d.ctsi.clone());
        // the access as the bus makes it, what it queues left undrained
        let judged = !sure || cfg!(debug_assertions);
        let marks = judged.then(|| crate::quiet::marks(moves, &self.d));
        let counters = *self.cx.fx.counters();
        let touched = self.cx.fx.touched();
        let view = &mut self.dsps[k].views[IO];
        let space = view.space();
        let counts = view.counters_mut();
        let a = if write {
            counts.n_writes += 1;
            Access::new(&ac, space, off, Width::W16, AccessKind::Write)
        } else {
            counts.n_reads += 1;
            Access::new(&ac, space, off, Width::W16, AccessKind::Read)
        };
        let cb = self.cx.fx.enter_callback(write);
        let v = match value {
            Some(v) => {
                DeviceSet::write(&mut *self.d, dev, &a, u32::from(v), &mut self.stores, &mut self.cx.fx);
                v
            }
            None => DeviceSet::read(&mut *self.d, dev, &a, &mut self.stores, &mut self.cx.fx) as u16,
        };
        let _ = self.cx.fx.leave_callback(cb);
        #[cfg(debug_assertions)]
        if let Some(mut was) = was {
            set_counted(&mut was, counted_of(&self.d.ctsi));
            assert!(
                was == self.d.ctsi,
                "a read at {off:#x} of the CTSI moved more than its counts"
            );
        }
        let quiet = marks.is_none_or(|marks| {
            !self.cx.fx.is_live()
                && self.cx.fx.counters() == &counters
                && crate::quiet::marks(moves, &self.d) == marks
                && crate::quiet::due(moves, &self.d, self.levers.ctsi_edges) >= self.window()
                && self.nothing_pending()
        });
        debug_assert!(quiet || !sure, "a read at {off:#x} of the CTSI, known quiet, was not");
        if !touched {
            let _ = self.cx.fx.take_touched();
        }
        if quiet {
            if ctsi {
                let now = counts_of(&self.d.ctsi);
                let c = &mut self.apart.copies.counts;
                for i in 0..3 {
                    c[i] = c[i].wrapping_add(now[i].wrapping_sub(ctsi_counts[i]));
                }
            }
            if self.apart.keep {
                self.apart.copies.played.push(Played {
                    step: self.cx.now,
                    port,
                    value,
                    dev,
                    off,
                    pc,
                    v,
                });
            }
            self.quiet_accesses = self.quiet_accesses.wrapping_add(1);
            let events = self.dsps[k].events;
            self.ends.port(k, crate::run_ends::class(port, write), false, events);
            self.apart_w.stats.devices[row as usize] += 1;
            self.apart_w.stats.sure_reads += u64::from(sure);
            return Some(Ok(v));
        }
        // no quiet one: what it queued dropped, the context's counts and diagnostics as they were; its parts, the
        // view's counts and the bundle's other changes put back by the stall
        let fx = &mut self.cx.fx;
        fx.reset();
        *fx.counters_mut() = counters;
        fx.drain_diags(|_| {});
        self.apart_w.stats.devices_back += 1;
        self.apart.port = port;
        Some(Err(self.apart_meet(Meet::Port)))
    }
}
