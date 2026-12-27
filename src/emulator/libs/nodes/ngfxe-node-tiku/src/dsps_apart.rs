// SPDX-License-Identifier: MPL-2.0

//! The two DSPs apart: with the switch `dsps-apart` on (`crate::levers`), the DSP batch (`crate::dsp_batch`) takes the
//! steps in which both DSPs run and the MCU waits as a window of many steps, each DSP through it alone, instead of a step
//! at a time by turns.
//!
//! By turns, each DSP runs a step's few cycles interpreted: no run crosses a step and neither translator runs \[C:run:
//! 86 % of a call's run endings and 57 % of its core worker's time in Chrome are these steps'\].
//!
//! Within a step the C-DSP runs before the A-DSP, and each can see the other only through an access: a write to the RAM
//! they share or the SDRAM window, a port, an access the bus counts or refuses. The C-DSP runs first and *privately*,
//! from its state saved at the window's top (`Agent::save`), interpreted, its plain writes journaled (the word each
//! replaced):
//! its bus stalls the first such access before it acts ([`ngfxe_cpu_c55x::BusFault::Stall`]), puts back the bundle's
//! writes and counts so far, and the run ends there, the bundle to run again whole (`Agent::run_apart`). Passed, and
//! journaled too: its own RHEA latch's cells and bridge (`crate::rhea_latch`: they reach no other master), and its quiet
//! ports of MFI, the coder and the SCU, blocks only it reaches (`devices`: the parts of the devices such an access can
//! change copied first; a quiet one stands, else they are put back and the bundle stalls). It ends before any other
//! such access in a step `f`, at the window's end, or idle.
//!
//! With `dsps-apart.first-blocks` the first run is in its blocks too, a run apart for its translator
//! (`Blocks::private_run`): before the run first writes a granule (32 words) of its own RAM, its bus saves the granule
//! whole (`Was::Granule`) and hands it to the translator, whose blocks write only granules so saved (their write guards
//! mind `SAVE` in such a run); every other write is an interpreted bundle's, which saves first. The internal RAM is the
//! DSP's alone (no other master writes it), so a granule put back is the window's top's in every word, as the word
//! entries would leave it. With `dsps-apart.recent` the granules such a run last wrote from the same place are saved as
//! it starts (`History`), and with `dsps-apart.reads` and `dsps-apart.radio` its blocks make the quiet port accesses
//! the interpreter makes there, by the same journal (`Fab::apart_block_io`).
//!
//! With `mcu-lead.pair-writes`, in a window beside a leading MCU, either DSP's write to its own block runs on
//! (`crate::quiet_writes`); the first run journals such a word by itself, never as a granule.
//!
//! The A-DSP runs second as a DSP alone runs, in its blocks, its quiet ports passed and an event ending its run at its
//! step's end (`TikuNode::run_dsp_to`), bounded by the first's stop: to the end of step `f - 1` (its slice of a step
//! follows the C-DSP's). It is never set back, so what it does stands.
//!
//! What the A-DSP does reaches the C-DSP from the step after its event (or stop), `t`: so does an event in its run's
//! last step (or in a bundle that ran past it), where the run ends at its bound, and one just before an `IDLE`, where
//! it ends gated, unless all it did was an access to its own RHEA latch, which reaches no other master. If the C-DSP
//! ran into `t`, it is set back to the window's top (its state, its view's two counts, its journal's words and cells
//! newest first, the decoded code over them dropped) and runs again, privately and in its blocks, to the end of
//! `t - 1`, the A-DSP's writes it could read put back for that run: nothing it can see has changed since its first run.
//! Its old lines come back with it; where the A-DSP's run sampled the DSPs with its step untouched (a line it raised by
//! a quiet post, `crate::quiet_writes`), no touch is left for the batch's step to sample them, so they are sampled
//! again there, the C-DSP at the end of `t - 1`, as the steps by turns sample them after the A-DSP's run.
//!
//! The batch then goes on from the first step either DSP did not finish, as any step: the DSP stopped in it runs its
//! stalled bundle again first, the C-DSP before the A-DSP, then the step's end (where the second's event was, its end).
//!
//! The C-DSP is first in every window: the A-DSP's events, which set it back, are the rarer \[C:run: a call's 10 guest
//! seconds of the DSP batch's steps in windows, 18 k set-backs with the C-DSP first against 120 k with the A-DSP
//! first\].
//!
//! A window starts at the top of a step in which both DSPs run, the MCU waits and nothing waits at the step's end, and
//! covers at most the steps to the quiet window's end, the batch's bound, the NOR's next edge and an adaptive cap
//! ([`APART_START`] to [`APART_MAX`] steps). With `dsps-apart.always-back` the first is set back in every window, to the
//! end of the last step both finished (for the tests).
//!
//! Not state: the saves, the journal and the counts are this process's, and every window leaves the machine where its
//! steps leave it, at a step's top.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_cpu_c55x::BusFault;
use ngfxe_emu_bus::words;
use ngfxe_emu_core::{RunExit, StoreId, Time};
use ngfxe_ip_lead3::rhea::Rhea;
use ngfxe_subsys_lead3::instance::{Ahead, IO, MEM, Role};

use crate::dsp_bus::{in_sdram, past_reach, sdram_byte};
use crate::fabric::{Fab, TPS, ticks};
use crate::node::TikuNode;

pub(crate) mod devices;

/// The least steps a window covers.
pub const APART_MIN: u64 = 2;
/// The cap's first value, and the least it falls to.
pub const APART_START: u64 = 16;
/// The cap's most.
pub const APART_MAX: u64 = 4_096;

/// What a first run met and stopped before: a port, a write another master reads (the RAM the DSPs share, the API
/// RAM), a write into the SDRAM window, a write the bus refuses or counts, a read the bus refuses, stalls or counts or
/// that raises a bus error.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum Meet {
    Port = 0,
    Shared = 1,
    Sdram = 2,
    Write = 3,
    Read = 4,
}

/// A change a first run made, kept to be put back: a plain write (the store and byte offset, the data word, the bytes it
/// replaced), a granule of the DSP's own RAM saved whole before a first run in its blocks first wrote it (the store and
/// byte offset of its 32 words, its first word; its 64 bytes in [`Private`]'s), an access to a cell of the DSP's own
/// RHEA latch (the cell and the latch's counts before it), one to its own RHEA bridge (the bridge and the I/O view's two
/// counts before it), or the first change in the run of parts of the devices (their bits, [`devices::MFI`] to
/// [`devices::CODER`]: their copies stand in [`Private`]'s).
#[derive(Clone, Debug)]
pub(crate) enum Was {
    Mem {
        store: StoreId,
        off: u32,
        word: u32,
        old: [u8; 2],
    },
    Granule {
        store: StoreId,
        off: u32,
        word: u32,
    },
    Latch {
        k: u8,
        port: u16,
        cell: u16,
        reads: u64,
        writes: u64,
    },
    Bridge(Box<(u8, Rhea, (u64, u64))>),
    Devs(u8),
}

/// A write of the second run another master could read: where, the bytes it replaced, and those it left (filled when
/// it is put back for the first's run again).
#[derive(Copy, Clone, Debug)]
pub(crate) struct Seen {
    store: StoreId,
    off: u32,
    old: [u8; 2],
    new: [u8; 2],
}

/// The runs' modes on the bus (not state).
#[derive(Debug, Default)]
pub(crate) struct Private {
    /// A first run (or its run again) is in progress.
    pub(crate) on: bool,
    /// The journal is kept across bundles (a first run), else a bundle's only.
    keep: bool,
    /// The changes, oldest first.
    journal: Vec<Was>,
    /// At the bundle's start: the journal's length, the memory view's reads and writes, the I/O view's.
    bundle: (usize, [u64; 4]),
    /// The copies of the devices' parts the run's passed accesses changed ([`devices`]).
    pub(crate) copies: devices::Copies,
    /// What the run stopped before.
    pub(crate) met: Option<Meet>,
    /// The port it stopped before, where it was one.
    pub(crate) port: u16,
    /// A second run is in progress: its writes another master could read are logged, and a stop is left latched for the
    /// batch's step.
    pub(crate) second: bool,
    /// Those writes, oldest first.
    seen: Vec<Seen>,
    /// The second runs' accesses to their own RHEA latch (`crate::rhea_latch`): events that reach no other master.
    pub(crate) latch: u64,
    /// A first run in its blocks ([`crate::levers::DSPS_APART_FIRST_BLOCKS`]): each granule of the DSP's own RAM saved
    /// whole before the run first writes it ([`Was::Granule`]), and handed to its translator ([`Fab::apart_take_saved`]),
    /// whose blocks then write it.
    pub(crate) granules: bool,
    /// The granules saved in this first run (data word over 32), oldest first; those before `told` handed over.
    saved: Vec<u32>,
    /// How many of `saved` the translator has taken.
    told: usize,
    /// Which granules are saved: bit `g % 64` of word `g / 64`.
    saved_bits: Vec<u64>,
    /// The saved granules' bytes, 64 each, in their entries' order.
    granule_bytes: Vec<u8>,
    /// With `dsps-apart.recent`: what the first runs in their blocks wrote, by where they began.
    history: Vec<History>,
    /// Whether such runs still need granules nobody saved ahead.
    demand: RecentSaves,
}

/// **The granules a first run wrote**, by where it began (its pc and SP): taken from a run with nothing saved ahead, used
/// for the next [`History::USES`] from there, then taken anew, so a guess never confirms itself.
#[derive(Clone, Copy, Debug, Default)]
struct History {
    /// Where it began ([`TikuNode::run_first`]).
    key: u64,
    /// The granules, the first `len` of them.
    words: [u16; 12],
    len: u8,
    /// How many more runs may use it.
    left: u8,
}

impl History {
    /// How many there are, one a slot of the key's hash.
    const SLOTS: usize = 1 << Self::BITS;
    const BITS: u32 = 12;
    /// The runs one sample serves.
    const USES: u8 = 7;

    /// `key`'s slot (Fibonacci hashing).
    const fn slot(key: u64) -> usize {
        (key.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> (64 - Self::BITS)) as usize
    }
}

/// A granule's data words.
const GRANULE_WORDS: u32 = 32;
/// Its bytes.
const GRANULE_BYTES: usize = 2 * GRANULE_WORDS as usize;

impl Fab {
    /// The running DSP's first run starts: the journal kept across bundles (`keep`) or a bundle's only. A stall comes
    /// only from an interpreted bundle, which notes its start first (`apart_bundle`); a block's access the bus would
    /// stall leaves the block with nothing done (`crate::dsp_xlat`).
    fn apart_on(&mut self, keep: bool) {
        let counts = self.apart_counts(self.dsp_index());
        let p = &mut self.apart;
        p.on = true;
        p.keep = keep;
        p.journal.clear();
        p.met = None;
        p.bundle = (0, counts);
        p.granules = false;
        p.granule_bytes.clear();
        for g in p.saved.drain(..) {
            if let Some(w) = p.saved_bits.get_mut((g / 64) as usize) {
                *w = 0;
            }
        }
        p.told = 0;
        if keep {
            p.copies.start();
        } else {
            p.copies.start_again();
        }
    }

    /// The memory view's reads and writes of DSP `k`, then its I/O view's.
    pub(crate) fn apart_counts(&self, k: usize) -> [u64; 4] {
        let (m, io) = (self.dsps[k].views[MEM].counters(), self.dsps[k].views[IO].counters());
        [m.n_reads, m.n_writes, io.n_reads, io.n_writes]
    }

    /// Sets DSP `k`'s views' counts as [`Fab::apart_counts`] gave them.
    fn apart_set_counts(&mut self, k: usize, [mr, mw, ir, iw]: [u64; 4]) {
        let m = self.dsps[k].views[MEM].counters_mut();
        (m.n_reads, m.n_writes) = (mr, mw);
        let io = self.dsps[k].views[IO].counters_mut();
        (io.n_reads, io.n_writes) = (ir, iw);
    }

    /// Before a bundle of a first run: the journal's length and the views' counts the bundle starts from, the journal
    /// emptied first where it is kept a bundle only; the last bundle's copies of the devices let go.
    pub(crate) fn apart_bundle(&mut self) {
        let counts = self.apart_counts(self.dsp_index());
        let p = &mut self.apart;
        if !p.keep {
            p.journal.clear();
        }
        p.bundle = (p.journal.len(), counts);
        p.copies.bundle_starts();
    }

    /// Ends the bundle before an access another master could see: its changes (the devices' among them) and counts put
    /// back, what it met noted.
    pub(crate) fn apart_meet(&mut self, m: Meet) -> BusFault {
        let (len, counts) = self.apart.bundle;
        self.apart.copies.bundle_stalls(&mut self.d);
        let _ = self.apart_undo(len);
        self.apart_set_counts(self.dsp_index(), counts);
        self.apart.met = Some(m);
        BusFault::Stall
    }

    /// The store and place behind data word `word` of the running DSP, and its region's span, where the word is the
    /// DSP's own internal RAM, writable now.
    fn apart_ram(&self, word: u32) -> Option<(StoreId, u32, (u32, u32))> {
        let b = words::byte_of(word);
        if in_sdram(b) || past_reach(word) {
            return None;
        }
        let d = &self.dsps[self.dsp_index()];
        let i = d.mem_region_peek(b)?;
        let r = d.views[MEM].region(i)?;
        let back = r.backing?;
        if !matches!(d.role(i), Some(Role::Iram)) || !r.writable {
            return None;
        }
        Some((back.store, back.offset.wrapping_add(b - r.base), (r.base, r.size)))
    }

    /// Before a first run that begins at `key`: saves the granules the last sampled run from there wrote, each checked
    /// as the DSP's RAM stands now and its bytes taken now. The blocks' write guards mind every other. The slot, where
    /// the run is to be sampled instead ([`Fab::apart_learn`]), nothing saved.
    fn apart_prepare(&mut self, key: u64) -> Option<usize> {
        if self.apart.history.is_empty() {
            self.apart.history.resize(History::SLOTS, History::default());
        }
        let slot = History::slot(key);
        let h = &mut self.apart.history[slot];
        if h.key != key || h.left == 0 {
            return Some(slot);
        }
        h.left -= 1;
        let list = *h;
        for &g in &list.words[..usize::from(list.len)] {
            let word = u32::from(g) * GRANULE_WORDS;
            if let Some((store, off, span)) = self.apart_ram(word) {
                self.apart_save_granule(store, off, word, span);
            }
        }
        None
    }

    /// Keeps the granules the first run just ended wrote as `slot`'s sample for `key`.
    fn apart_learn(&mut self, slot: usize, key: u64) {
        let p = &mut self.apart;
        let h = &mut p.history[slot];
        h.key = key;
        h.left = History::USES;
        h.len = 0;
        for (dst, &src) in h.words.iter_mut().zip(&p.saved) {
            let Ok(g) = u16::try_from(src) else { break };
            *dst = g;
            h.len += 1;
        }
    }

    /// A first run's data write at `word`, before it acts: journaled where it is plain (the DSP's own RAM, writable,
    /// counted by nothing but the view) or its own block's in a lead (`mcu-lead.pair-writes`), else the stall that ends
    /// the bundle before it.
    pub(crate) fn apart_write(&mut self, word: u32) -> Result<(), BusFault> {
        let b = words::byte_of(word);
        if in_sdram(b) {
            return Err(self.apart_meet(Meet::Sdram));
        }
        let k = self.dsp_index();
        let d = &self.dsps[k];
        let plain = d.mem_region_peek(b).and_then(|i| {
            let r = d.views[MEM].region(i)?;
            let back = r.backing?;
            let role = d.role(i)?;
            Some((
                role,
                r.writable,
                back.store,
                back.offset.wrapping_add(b - r.base),
                (r.base, r.size),
            ))
        });
        let (store, off, span, internal) = match plain {
            Some((Role::Iram, true, store, off, span)) if !past_reach(word) => (store, off, span, true),
            Some((Role::Bank(_), true, store, off, span)) if self.lead_block_write(k, word, d.events) => {
                (store, off, span, false)
            }
            Some((role, ..)) if role.shared() => return Err(self.apart_meet(Meet::Shared)),
            _ => return Err(self.apart_meet(Meet::Write)),
        };
        if internal && self.apart.granules && self.apart_save_granule(store, off, word, span) {
            return Ok(());
        }
        let at = off as usize;
        let Some(&[hi, lo]) = self.stores.bytes(store).get(at..at + 2) else {
            return Err(self.apart_meet(Meet::Write));
        };
        self.apart.journal.push(Was::Mem {
            store,
            off,
            word,
            old: [hi, lo],
        });
        Ok(())
    }

    /// A first run in its blocks writes plain word `word` (its byte `off` in `store`, in the region of program bytes
    /// `span`: its first and its size): its granule saved whole first, once in the run ([`Was::Granule`]), and kept to
    /// hand to the translator. Whether it is saved (now or before); `false` leaves the write to the word's own entry: a
    /// granule not wholly in the word's region (its store bytes then not all its words'), which the translator is never
    /// told of, so its blocks never write it.
    fn apart_save_granule(&mut self, store: StoreId, off: u32, word: u32, span: (u32, u32)) -> bool {
        let g = word / GRANULE_WORDS;
        let (i, bit) = ((g / 64) as usize, 1u64 << (g % 64));
        let Fab {
            stores,
            apart: p,
            apart_w,
            ..
        } = self;
        if p.saved_bits.get(i).is_some_and(|w| w & bit != 0) {
            return true;
        }
        let (lo, (base, size)) = (words::byte_of(g * GRANULE_WORDS), span);
        if lo < base || u64::from(lo) + GRANULE_BYTES as u64 > u64::from(base) + u64::from(size) {
            apart_w.stats.granules_split += 1;
            return false;
        }
        let at = (off - 2 * (word % GRANULE_WORDS)) as usize;
        let Some(bytes) = stores.bytes(store).get(at..at + GRANULE_BYTES) else {
            return false;
        };
        p.granule_bytes.extend_from_slice(bytes);
        p.journal.push(Was::Granule {
            store,
            off: at as u32,
            word: g * GRANULE_WORDS,
        });
        if p.saved_bits.len() <= i {
            p.saved_bits.resize(i + 1, 0);
        }
        p.saved_bits[i] |= bit;
        p.saved.push(g);
        true
    }

    /// The granules this first run saved since the translator last asked, handed to `saved` (`C55xBus::take_saved`).
    pub(crate) fn apart_take_saved(&mut self, saved: &mut dyn FnMut(u32)) {
        let p = &mut self.apart;
        for &g in &p.saved[p.told..] {
            saved(g);
        }
        p.told = p.saved.len();
    }

    /// A first run's access to port `port` (`value` `None` reads) at `pc`: one to its own RHEA bridge (the idle
    /// configuration written around `IDLE` among them; a quiet port whose access moves nothing a step's end looks at,
    /// `crate::quiet`), where nothing waits and no trace is kept (as for the devices' ports; in a run again, what its
    /// first run met), or to a cell its own RHEA latch already holds is passed and journaled; anything else is the
    /// stall that ends the bundle before it.
    pub(crate) fn apart_port(&mut self, port: u16, value: Option<u16>, pc: u32) -> Result<u16, BusFault> {
        let k = self.dsp_index();
        let bridge = ngfxe_ip_lead3::rhea::PORT..ngfxe_ip_lead3::rhea::PORT + ngfxe_ip_lead3::rhea::NREGS as u16;
        if bridge.contains(&port)
            && self.levers.quiet_rows & crate::quiet::Port::Rhea.bit() != 0
            && !(self.apart.keep && (self.cx.fx.tracing() || !self.nothing_pending()))
        {
            let c = self.dsps[k].views[IO].counters();
            let io = (c.n_reads, c.n_writes);
            self.apart
                .journal
                .push(Was::Bridge(Box::new((k as u8, self.d.rhea[k].clone(), io))));
            let before = self.dsps[k].events;
            let v = self.dsp_port(port, value, pc).ok_or(BusFault::Unmapped)?;
            // the bridge's latches move nothing a step's end looks at: no event
            debug_assert_eq!(self.dsps[k].events, before, "a RHEA bridge access that was an event");
            self.apart_w.stats.bridge += 1;
            return Ok(v);
        }
        if let Some(r) = self.apart_device(port, value, pc, false) {
            return r;
        }
        let latch = self.dsps[k].io_region(words::byte_of(u32::from(port))).is_none();
        if let Some(&cell) = self.rhea_latch[k].cells.get(&port).filter(|_| latch) {
            let l = &self.rhea_latch[k];
            let was = Was::Latch {
                k: k as u8,
                port,
                cell,
                reads: l.reads,
                writes: l.writes,
            };
            self.apart.journal.push(was);
            let who = crate::AGENTS[1 + k];
            return Ok(self.rhea_latch[k].access(&mut self.cx.fx, who, port, value, pc));
        }
        self.apart.port = port;
        Err(self.apart_meet(Meet::Port))
    }

    /// Puts the journal back down to `len` entries, newest first; the data words put back, as program byte ranges.
    fn apart_undo(&mut self, len: usize) -> Vec<(u32, u32)> {
        let mut out = Vec::new();
        while self.apart.journal.len() > len {
            let Some(w) = self.apart.journal.pop() else { break };
            match w {
                Was::Mem { store, off, word, old } => {
                    let at = off as usize;
                    if let Some(dst) = self.stores.bytes_mut(store).get_mut(at..at + 2) {
                        dst.copy_from_slice(&old);
                    }
                    let lo = words::byte_of(word);
                    out.push((lo, lo + 2));
                }
                Was::Granule { store, off, word } => {
                    let Fab { stores, apart: p, .. } = &mut *self;
                    let n = p.granule_bytes.len().saturating_sub(GRANULE_BYTES);
                    let at = off as usize;
                    if let Some(dst) = stores.bytes_mut(store).get_mut(at..at + GRANULE_BYTES) {
                        dst.copy_from_slice(&p.granule_bytes[n..]);
                    }
                    p.granule_bytes.truncate(n);
                    let g = word / GRANULE_WORDS;
                    if let Some(w) = p.saved_bits.get_mut((g / 64) as usize) {
                        *w &= !(1u64 << (g % 64));
                    }
                    // one the translator has not taken (a stalled bundle's own) leaves the list; one it has is held
                    // again at the run's end (`Blocks::private_run`)
                    if p.saved.len() > p.told && p.saved.last() == Some(&g) {
                        p.saved.pop();
                    }
                    let lo = words::byte_of(word);
                    out.push((lo, lo + GRANULE_BYTES as u32));
                }
                Was::Latch {
                    k,
                    port,
                    cell,
                    reads,
                    writes,
                } => {
                    let l = &mut self.rhea_latch[usize::from(k) & 1];
                    l.cells.insert(port, cell);
                    l.reads = reads;
                    l.writes = writes;
                }
                Was::Bridge(b) => {
                    let (k, dev, (reads, writes)) = *b;
                    let k = usize::from(k) & 1;
                    self.d.rhea[k] = dev;
                    let c = self.dsps[k].views[IO].counters_mut();
                    c.n_reads = reads;
                    c.n_writes = writes;
                }
                Was::Devs(parts) => self.apart.copies.undo(&mut self.d, parts),
            }
        }
        out
    }

    /// A second run's data write at `word`, before it acts: logged where the first could read it (the SDRAM window, the
    /// memory a DSP shares).
    pub(crate) fn apart_seen(&mut self, word: u32) {
        let b = words::byte_of(word);
        let at = if in_sdram(b) {
            Some((self.ids.sdram, sdram_byte(b)))
        } else {
            let d = &self.dsps[self.dsp_index()];
            d.mem_region_peek(b).and_then(|i| {
                let r = d.views[MEM].region(i)?;
                let back = r.backing?;
                matches!(d.role(i)?, Role::Bank(_)).then(|| (back.store, back.offset.wrapping_add(b - r.base)))
            })
        };
        if let Some((store, off)) = at
            && let Some(&[x, y]) = self.stores.bytes(store).get(off as usize..off as usize + 2)
        {
            self.apart.seen.push(Seen {
                store,
                off,
                old: [x, y],
                new: [x, y],
            });
        }
    }

    /// The second run's logged writes taken back (`back`: their old bytes, newest first, what they left kept) or made
    /// again (oldest first).
    fn apart_seen_swap(&mut self, back: bool) {
        let mut seen = core::mem::take(&mut self.apart.seen);
        let put = |s: &mut Seen, stores: &mut ngfxe_emu_bus::Stores| {
            let at = s.off as usize;
            if let Some(dst) = stores.bytes_mut(s.store).get_mut(at..at + 2) {
                if back {
                    s.new.copy_from_slice(dst);
                    dst.copy_from_slice(&s.old);
                } else {
                    dst.copy_from_slice(&s.new);
                }
            }
        };
        if back {
            for s in seen.iter_mut().rev() {
                put(s, &mut self.stores);
            }
        } else {
            for s in &mut seen {
                put(s, &mut self.stores);
            }
        }
        self.apart.seen = seen;
    }
}

/// How a run in a window ended.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Ended {
    /// A first run inside the step given, before an access (its bundle to run again): what it met, or `None` for a stop
    /// latched there.
    Met(u64, Option<Meet>),
    /// A second run at the end of the step given, after an event in it (or short of its bound there), or inside it at a
    /// stop left latched or gated after an event: the batch's step there finishes it.
    Event(u64),
    /// At the end of the step given: the run's last, or (a first run again) one it ran to.
    Done(u64),
    /// Idle in the step given, to stay so through the window.
    Idle(u64),
}

impl Ended {
    /// The first step the batch must run whole after the window: the step the run stopped in or whose end it left, the
    /// one after its last; none for an idle run.
    fn open_step(self) -> u64 {
        match self {
            Ended::Met(t, _) | Ended::Event(t) => t,
            Ended::Done(t) => t.saturating_add(1),
            Ended::Idle(_) => u64::MAX,
        }
    }

    /// The last step whose instructions the run reached into.
    fn reached(self) -> u64 {
        match self {
            Ended::Met(t, _) | Ended::Event(t) | Ended::Done(t) | Ended::Idle(t) => t,
        }
    }

    /// The census's index: what it met, else 5 its last step's end, 6 idle, 7 a stop, 8 an event.
    fn index(self) -> usize {
        match self {
            Ended::Met(_, Some(m)) => m as usize,
            Ended::Met(_, None) => 7,
            Ended::Done(_) => 5,
            Ended::Idle(_) => 6,
            Ended::Event(_) => 8,
        }
    }
}

/// What the windows did since the node was built (this process's work, not state).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub struct DspsApartStats {
    /// The quiet port accesses of MFI, the coder and the SCU private runs' blocks made (`dsps-apart.radio`): reads,
    /// writes.
    pub port_blocks: [u64; 2],
    /// The granules saved as a first run started (`dsps-apart.recent`).
    pub prepared: u64,
    /// The timing controller's quiet reads first runs' blocks made (`dsps-apart.reads`).
    pub private_reads: u64,
    /// The same in runs again after a set-back.
    pub retry_reads: u64,
    /// Those of both known quiet before they were made, so without a copy for their bundle's stall.
    pub sure_reads: u64,
    /// The timing counter's reads passed as time (`dsp-waits`), and the passes.
    pub waited: [u64; 2],
    /// Each DSP's writes to its own block that ran on in a lead (`mcu-lead.pair-writes`, `mcu-lead.lone-writes`), those
    /// later undone too.
    pub block_writes: [u64; 2],
    /// Windows taken.
    pub windows: u64,
    /// Steps both DSPs finished in them.
    pub steps: u64,
    /// The C-DSP's first runs by how they ended: before a port, a write the other master reads, a write into the SDRAM
    /// window, a write the bus refuses or counts, a read the bus refuses, stalls or counts; at the window's end; idle; a
    /// stop.
    pub first: [u64; 9],
    /// The A-DSP's second runs by how they ended: at their bound, idle, at an event, at a stop (the indexes 5 to 8 of
    /// [`DspsApartStats::first`]'s order).
    pub second: [u64; 9],
    /// Windows whose C-DSP stopped in their first step (the A-DSP not run).
    pub short: u64,
    /// Windows whose C-DSP was set back and run again.
    pub back: u64,
    /// Windows that were the DSPs' part of the MCU's lead over both (`mcu-lead.dsps`).
    pub in_leads: u64,
    /// The steps those runs again covered.
    pub again: u64,
    /// The C-DSP's steps they dropped.
    pub dropped: u64,
    /// Step tops with both DSPs running where no window was taken: its bound short, something waiting at the step's end
    /// or an instrument, the NOR busy, a DSP behind the clock, the MCU in a held waiting loop, the windows resting after
    /// short ones.
    pub no: [u64; 6],
    /// Accesses of the C-DSP's first runs to its own RHEA bridge, passed.
    pub bridge: u64,
    /// Accesses of its private runs to its quiet ports of MFI, the coder, the SCU and the CTSI, passed, by the rule's
    /// row (`crate::quiet::Port`'s order: `rx-fifo`, `tx-fifo`, `mfi-program`, `mfi-latch`, `coder-scu`, `codec`,
    /// `ctsi`, `rhea`).
    pub devices: [u64; 8],
    /// Those made and put back, no quiet ones (the bundle stalled).
    pub devices_back: u64,
    /// Set-backs that put back each part of the devices (`devices::MFI` to `devices::CT_TIME`, by bit).
    pub back_parts: [u64; 8],
    /// The A-DSP's accesses beside a window to a block those parts belong to.
    pub a_reached: u64,
    /// Those stalled, the C-DSP's private run having changed what they reach.
    pub a_stalled: u64,
    /// Those that fell back, their bundle having made an access first (or for the tests).
    pub a_fell_back: u64,
    /// Accesses played again, or taken in the C-DSP's run again, that were not as played (none: the runs are the same).
    pub replay_differs: u64,
    /// The A-DSP's runs beside a window that met an event and still ended at their bound: the event in their last step,
    /// or in a bundle that ran past it.
    pub event_at_bound: u64,
    /// Those that ended gated after an event in their step (an `IDLE` after it), or every one that ended gated with
    /// `dsps-apart.idle-reaches`.
    pub event_then_idle: u64,
    /// Set-backs after a second run that sampled the DSPs with its step untouched (a line it raised by a quiet post,
    /// `crate::quiet_writes`): the DSPs sampled again where the C-DSP then stands.
    pub resampled: u64,
    /// Runs again that met a store watch's hit the second's run left, which their first runs did not meet (none is
    /// expected: a debug build stops there).
    pub again_hits: u64,
    /// The C-DSP's first runs that ran in its blocks (`dsps-apart.first-blocks`), from the window's top or, with
    /// `dsps-apart.first-blocks.after`, once past its steps.
    pub blocks_runs: u64,
    /// The granules of the C-DSP's own RAM its first runs in their blocks saved whole before first writing them
    /// (`dsps-apart.first-blocks`).
    pub granules: u64,
    /// Those runs' writes into a granule not wholly in the written word's region (its bytes in the store then not all
    /// its words'), each kept as its word's own entry: such a granule is never saved whole nor handed to the translator.
    pub granules_split: u64,
}

/// The census's names of how a run ended.
const ENDS: [&str; 9] = [
    "a port",
    "a shared write",
    "an SDRAM write",
    "another write",
    "a read",
    "its bound",
    "idle",
    "a stop",
    "an event",
];

impl DspsApartStats {
    /// The run report's lines.
    #[must_use]
    pub fn lines(&self) -> Vec<String> {
        let s = self;
        let ends = |e: &[u64; 9]| {
            ENDS.iter()
                .zip(e.iter())
                .filter(|(_, v)| **v != 0)
                .map(|(n, v)| format!("{n} {v}"))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let mut out = alloc::vec![format!(
            "dsps-apart {} window(s) over {} step(s), {} of them in the MCU's leads; the C-DSP set back {} time(s), {} \
             step(s) run again, {} dropped; {} short (the C-DSP stopped in its first step); {} access(es) to its own RHEA \
             bridge passed; no window at {} step top(s): its bound short {}, something waiting {}, the NOR busy {}, a \
             DSP behind {}, the MCU virtual {}, resting {}",
            s.windows,
            s.steps,
            s.in_leads,
            s.back,
            s.again,
            s.dropped,
            s.short,
            s.bridge,
            s.no.iter().sum::<u64>(),
            s.no[0],
            s.no[1],
            s.no[2],
            s.no[3],
            s.no[4],
            s.no[5]
        )];
        if s.port_blocks != [0, 0] || s.prepared != 0 {
            out.push(format!(
                "dsps-apart radio ports in blocks {} read, {} written; {} granules saved ahead",
                s.port_blocks[0], s.port_blocks[1], s.prepared
            ));
        }
        if s.private_reads > 0 || s.retry_reads > 0 {
            out.push(format!(
                "dsps-apart timing reads in blocks {}, {} in runs again; {} known quiet beforehand",
                s.private_reads, s.retry_reads, s.sure_reads
            ));
        }
        if s.waited != [0; 2] {
            let [n, passes] = s.waited;
            out.push(format!("dsp-waits {n} reads of the timing counter passed in {passes}"));
        }
        if s.block_writes != [0; 2] {
            let [c, a] = s.block_writes;
            out.push(format!(
                "dsps-apart writes to their own blocks run on: C-DSP {c}, A-DSP {a}"
            ));
        }
        if s.windows != 0 {
            out.push(format!(
                "dsps-apart the C-DSP's first runs ended before {}; the A-DSP's at {}",
                ends(&s.first),
                ends(&s.second)
            ));
            let [rx, tx, program, latch, coder_scu, _, ctsi, _] = s.devices;
            let [mfi, cell, die, dbus, scu, coder, cmask, timed] = s.back_parts;
            out.push(format!(
                "dsps-apart the C-DSP's quiet ports of MFI, the coder, the SCU and the CTSI passed in its private runs: \
                 rx-fifo {rx}, tx-fifo {tx}, mfi-program {program}, mfi-latch {latch}, coder-scu {coder_scu}, ctsi \
                 {ctsi}; {} made and put back, no quiet ones; set-backs putting back MFI {mfi}, the cell's join {cell}, \
                 the RF die {die}, DBUS {dbus}, the SCU {scu}, the coder {coder}, the C-DSP's CTSI masks {cmask}, the \
                 CTSI's timed state {timed}; the A-DSP's accesses beside a window to those blocks {}, stalled {}, \
                 fallen back {}; played again or taken not as played {}",
                s.devices_back, s.a_reached, s.a_stalled, s.a_fell_back, s.replay_differs
            ));
        }
        if s.windows != 0 {
            out.push(format!(
                "dsps-apart the A-DSP's runs ended by an event at their bound {}, gated after one {}; the DSPs sampled \
                 again after a set-back {}; runs again with a store watch's hit waiting {}; first runs in their blocks \
                 {}, granules saved by first runs in their blocks {}, their writes into a granule across two regions kept \
                 as their own entries {}",
                s.event_at_bound, s.event_then_idle, s.resampled, s.again_hits, s.blocks_runs, s.granules,
                s.granules_split
            ));
        }
        out
    }
}

/// The windows' cap, their rest after short ones and their census (not state).
#[derive(Debug)]
pub(crate) struct DspsApart {
    /// The most steps the next window covers.
    cap: u64,
    /// No window before this step count (after short windows).
    rest_until: u64,
    /// The rest the next short window sets, in steps.
    rest: u64,
    /// The census (boxed: no build frame holds it by value).
    pub(crate) stats: Box<DspsApartStats>,
    /// The ports the C-DSP's first runs stopped before, by port.
    ports: BTreeMap<u16, u64>,
}

impl Default for DspsApart {
    fn default() -> DspsApart {
        DspsApart {
            cap: APART_START,
            rest_until: 0,
            rest: 1,
            stats: Box::default(),
            ports: BTreeMap::new(),
        }
    }
}

/// The ports a line of the census names, the most met first.
const PORTS_SHOWN: usize = 12;

/// The longest rest after short windows, in steps.
const REST_MAX: u64 = 64;

impl TikuNode {
    /// The windows' census.
    #[must_use]
    pub fn dsps_apart_stats(&self) -> DspsApartStats {
        *self.fab.apart_w.stats
    }

    /// The census's line of the ports the C-DSP's first runs stopped before, the most met first, each with the runs
    /// that stopped before it.
    #[must_use]
    pub fn dsps_apart_ports(&self) -> String {
        let mut v: Vec<(u16, u64)> = self.fab.apart_w.ports.iter().map(|(p, n)| (*p, *n)).collect();
        v.sort_by_key(|(p, n)| (core::cmp::Reverse(*n), *p));
        let shown: Vec<String> = v
            .iter()
            .take(PORTS_SHOWN)
            .map(|(p, n)| format!("0x{p:04X} {n}"))
            .collect();
        format!(
            "dsps-apart the ports the C-DSP's first runs stopped before, {} in all: {}",
            v.len(),
            shown.join(", ")
        )
    }

    /// Why no window may start at this step's top, both DSPs running: the census's index ([`DspsApartStats::no`]).
    fn apart_calm(&self) -> Option<usize> {
        let f = &*self.fab;
        let fx = &f.cx.fx;
        if f.levers.dsp_stale
            || !f.levers.dsp_sample
            || fx.touched()
            || fx.has_diags()
            || fx.has_trace()
            || fx.is_live()
            || fx.pending_abort().is_some()
            || !f.d.lines.is_empty()
            || f.stores.has_hits()
            || f.stop.is_some()
            || f.dsps
                .iter()
                .any(|d| d.steps.is_some() || d.reg_log.is_some() || d.arm_code.owed())
            || self
                .dsps
                .as_deref()
                .is_none_or(|ag| ag.iter().any(|a| a.observer.is_some()))
        {
            return Some(1);
        }
        if !f.d.nor.transparent() && !self.chip_stays_busy() {
            return Some(2);
        }
        if self.dsp_step(0) < f.cx.now || self.dsp_step(1) < f.cx.now {
            return Some(3);
        }
        None
    }

    /// At the top of a step of the DSP batch (its count not yet moved) in which both DSPs run and the MCU waits: a
    /// window of the steps from here (the module's doc), within the batch's bound `until_step`. The steps both DSPs
    /// finished, the node left at the top of the first one the batch must run whole (0: nothing done, or the C-DSP
    /// stopped in this step's first bundles, which it runs again in it).
    pub(crate) fn dsps_apart(&mut self, until_step: u64) -> u64 {
        self.dsps_apart_to(until_step, None)
    }

    /// [`TikuNode::dsps_apart`], or in the MCU's lead over both DSPs (`crate::mcu_lead`) a window to the end of step
    /// `lead` at most, the lead's own bounds having been taken: no rest after short windows, the cap neither bounding
    /// it nor learning from it.
    pub(crate) fn dsps_apart_to(&mut self, until_step: u64, lead: Option<u64>) -> u64 {
        if lead.is_none() && self.fab.cx.steps < self.fab.apart_w.rest_until {
            self.fab.apart_w.stats.no[5] += 1;
            return 0;
        }
        if let Some(why) = self.apart_calm() {
            self.fab.apart_w.stats.no[why] += 1;
            return 0;
        }
        let f = &*self.fab;
        let (s, n0) = (f.cx.now, f.cx.steps);
        let next = s.saturating_add(1);
        let steady = f.d.nor.nor.next_edge(s).map_or(u64::MAX, |e| e.saturating_sub(next));
        let j = until_step
            .saturating_sub(n0)
            .saturating_sub(1)
            .min(steady)
            .min(f.quiet_until.saturating_sub(next))
            .min(lead.map_or(f.apart_w.cap - 1, |l| l.saturating_sub(s)));
        if j + 1 < APART_MIN {
            self.fab.apart_w.stats.no[0] += 1;
            return 0;
        }
        let e = s + j;
        let back = f.levers.apart_back;
        let counts = f.apart_counts(0);
        let Some(save) = self.dsps.as_deref().map(|ag| ag[0].agent.save()) else {
            return 0;
        };
        // the C-DSP, privately, its changes journaled: interpreted, or in its blocks with `dsps-apart.first-blocks`
        self.fab.cx.steps = n0 + 1;
        let blocks = self.fab.levers.apart_first_blocks;
        let a = self.run_first(0, e, true, blocks);
        if let Ended::Met(_, Some(Meet::Port)) = a {
            let f = &mut *self.fab;
            *f.apart_w.ports.entry(f.apart.port).or_default() += 1;
        }
        let journal = core::mem::take(&mut self.fab.apart.journal);
        // the A-DSP, as a DSP alone, from the window's top to the end of the step before the C-DSP's stop
        (self.fab.cx.now, self.fab.cx.steps) = (s, n0 + 1);
        let last = match a {
            Ended::Met(t, _) => t.checked_sub(1).filter(|&l| l >= s),
            _ => Some(e),
        };
        let samplings = self.fab.ends.samplings[2];
        let b = last.map(|l| self.run_second(1, l));
        // the A-DSP's run sampled the DSPs with its step untouched, as after a line it raised by a quiet post
        // (`crate::quiet_writes`): the C-DSP, ahead of it then, takes back its old lines if set back, and no touch is
        // left to have the batch's step sample it where the steps by turns do
        let sampled = self.fab.ends.samplings[2] != samplings && !self.fab.cx.fx.touched();
        let st = &mut self.fab.apart_w.stats;
        st.windows += 1;
        st.in_leads += u64::from(lead.is_some());
        st.first[a.index()] += 1;
        match b {
            Some(x) => st.second[x.index()] += 1,
            None => st.short += 1,
        }
        // where the A-DSP's doings reach the C-DSP: the step after its event's; the C-DSP set back to the end of the
        // step before if it ran into it (always-back: wherever both finished)
        let reach = match b {
            Some(Ended::Event(t)) => Some(t + 1),
            _ => None,
        };
        // an idle C-DSP, which the A-DSP's event may have woken there, is set back all the same: set back, it idles
        // again where it did and the batch's step wakes it after its turn, as the steps by turns do
        let to = match (reach, b) {
            (Some(r), _) if a.reached() >= r || back || matches!(a, Ended::Idle(_)) => Some(r),
            (None, Some(x)) if back => Some(x.open_step().min(a.open_step()).min(e + 1)),
            _ => None,
        };
        let a_open = match to {
            Some(r) => {
                let dropped = (a.reached() + 1).saturating_sub(r);
                self.apart_back(0, &save, counts, journal, (s, n0), dropped);
                if r > s {
                    self.fab.apart_w.stats.again += r - s;
                    self.run_again(0, r - 1);
                }
                r
            }
            None => a.open_step(),
        };
        self.fab.apart.seen.clear();
        self.fab.apart.copies.window_ends();
        let b_open = b.map_or(s, Ended::open_step);
        let t = a_open.min(b_open).min(e);
        (self.fab.cx.now, self.fab.cx.steps) = (t, n0 + (t - s));
        self.follow_dsp(0);
        self.follow_dsp(1);
        // set back after such a run: the DSPs sampled again, the C-DSP at the end of the A-DSP's event's step, as the
        // steps by turns sample them there
        if sampled && to.is_some() {
            self.fab.apart_w.stats.resampled += 1;
            self.sample_dsps();
        }
        let w = &mut self.fab.apart_w;
        let done = t - s;
        w.stats.steps += done;
        if lead.is_some() {
            return done;
        }
        // the cap: after a set-back twice the steps to where the A-DSP reached the C-DSP (what a window may run before
        // it is likely set back), up by half after a window the C-DSP ran through; a rest after a window of nothing
        let cap = &mut w.cap;
        match to {
            Some(r) if !back => *cap = (2 * (r - s)).clamp(APART_START, APART_MAX),
            _ if a == Ended::Done(e) => *cap = (*cap + *cap / 2).min(APART_MAX),
            _ => {}
        }
        if done == 0 {
            w.rest_until = n0 + w.rest;
            w.rest = (w.rest * 2).min(REST_MAX);
        } else {
            w.rest = 1;
        }
        done
    }

    /// Sets the first DSP `k` back to the window's top `s` (its state `save`, its views' `counts`, the `journal`'s
    /// changes newest first, the decoded code over its words dropped), the node's count `n0 + 1`, for a run again: the
    /// steps it first ran that the set-back drops, `dropped`, to the census.
    fn apart_back(
        &mut self,
        k: usize,
        save: &ngfxe_subsys_lead3::agent::AgentSave,
        counts: [u64; 4],
        journal: Vec<Was>,
        (s, n0): (u64, u64),
        dropped: u64,
    ) {
        let f = &mut *self.fab;
        let parts = journal.iter().fold(0, |p, w| match w {
            Was::Devs(d) => p | d,
            _ => p,
        });
        for (i, n) in f.apart_w.stats.back_parts.iter_mut().enumerate() {
            *n += u64::from(parts >> i & 1);
        }
        f.apart.journal = journal;
        let words = f.apart_undo(0);
        f.apart_uncount();
        f.apart_set_counts(k, counts);
        (f.cx.now, f.cx.steps) = (s, n0 + 1);
        let st = &mut f.apart_w.stats;
        st.back += 1;
        st.dropped += dropped;
        if let Some(ag) = self.dsps.as_deref_mut() {
            let a = &mut ag[k].agent;
            a.restore(save);
            // as for a write the core did not make: a page with no decoded code costs a look at its bit
            for (lo, hi) in words {
                a.core_mut().invalidate(lo, hi);
            }
        }
    }

    /// The first DSP `k` set back, run again to the end of step `t`, privately and in its blocks, the second's writes it
    /// could read put back for the run and the step's marks the second left (touched, printed) out of its way: a step's
    /// end it may not cross is crossed as the batch's step would cross it, nothing being due.
    fn run_again(&mut self, k: usize, t: u64) {
        let f = &mut *self.fab;
        f.apart_seen_swap(true);
        f.apart_acks_swap(true);
        let touched = f.cx.fx.take_touched();
        // what the second printed (its lines and the devices'), which the first's first run did not meet: its bridge's
        // accesses quiet again, as they were then
        let mut printed = Vec::new();
        f.cx.fx.drain_diags(|d| printed.push(d));
        let lines = core::mem::take(&mut f.d.lines);
        // a store watch's hit the second left, which cannot be put out of the way: the run again would meet it where
        // its first run met nothing; none is expected, so it is counted and a debug build stops
        let hits = f.stores.has_hits();
        f.apart_w.stats.again_hits += u64::from(hits);
        debug_assert!(
            !hits,
            "a store watch's hit the A-DSP's run left, at the C-DSP's run again"
        );
        let horizon = Time(ticks(t + 1));
        loop {
            match self.run_first(k, t, false, true) {
                Ended::Done(at) if at < t => {
                    // a step's end the bus would not cross: the DSP at its end, the next step taken as the batch takes it
                    let f = &mut *self.fab;
                    let local = self.dsps.as_deref().map_or(horizon.0, |ag| ag[k].agent.local().0);
                    let to = (local / TPS).clamp(at + 1, t);
                    f.cx.steps += to - f.cx.now;
                    f.cx.now = to;
                }
                _ => break,
            }
        }
        let f = &mut *self.fab;
        if touched {
            f.cx.fx.touch();
        }
        // the second's lines back, in front of any the run again made
        let mut again = Vec::new();
        f.cx.fx.drain_diags(|d| again.push(d));
        for d in printed.into_iter().chain(again) {
            f.cx.fx.diag(d);
        }
        let more = core::mem::replace(&mut f.d.lines, lines);
        f.d.lines.extend(more);
        f.apart_seen_swap(false);
        f.apart_acks_swap(false);
        // the second's writes into the memory both reach stand again: the first's code decoded from the words they
        // replaced is owed once more, for its next run (`crate::dsp_bus`'s peer writes)
        if !f.levers.code_own {
            for i in 0..f.apart.seen.len() {
                let s = &f.apart.seen[i];
                if let Some(b) = f.peer_byte(s.store, s.off) {
                    f.peer_code[k].push(b, b + 2);
                }
            }
        }
    }

    /// DSP `k`'s second run: as a DSP alone runs (`TikuNode::run_dsp_to`), from the step in progress to the end of step
    /// `last`, its writes the first could read logged, a stop left latched for the batch's step.
    fn run_second(&mut self, k: usize, last: u64) -> Ended {
        let f = &mut *self.fab;
        f.apart.second = true;
        f.apart.seen.clear();
        f.apart.copies.second_starts();
        let limit = Time(ticks(f.cx.now.saturating_add(1)));
        let horizon = Time(ticks(last.saturating_add(1)));
        let (events, latch) = (f.dsps[k].events, f.apart.latch);
        let exit = self.run_dsp_to(k, limit, horizon);
        self.fab.apart.second = false;
        let step = self.fab.cx.now;
        let local = self.dsps.as_deref().map_or(horizon, |ag| ag[k].agent.local());
        let stalled = self.dsps.as_deref().is_some_and(|ag| ag[k].agent.core().stalled());
        // an event ends the run in its step: one in its last step (or in a bundle that ran past it) at its bound, one
        // before an IDLE in its step gated there; either reaches the C-DSP all the same, unless it was only an access to
        // its own latch
        let f = &mut *self.fab;
        let reaches = f.dsps[k].events.wrapping_sub(events) > f.apart.latch.wrapping_sub(latch);
        match exit {
            // stopped before a bundle it runs again in the batch's step (`devices`)
            RunExit::Gated if stalled => Ended::Event(step),
            RunExit::Gated if reaches || f.levers.apart_idle_reaches => {
                f.apart_w.stats.event_then_idle += 1;
                Ended::Event(step)
            }
            RunExit::Gated => Ended::Idle(step),
            RunExit::Limit if local >= horizon && reaches => {
                f.apart_w.stats.event_at_bound += 1;
                Ended::Event(step)
            }
            RunExit::Limit if local >= horizon => Ended::Done(last),
            _ => Ended::Event(step),
        }
    }

    /// DSP `k`'s first run from the step in progress to the end of step `last` (its blocks with `blocks`), its changes
    /// journaled across its bundles with `keep`: how it ended, the node's clock where its crossings left it. A first run
    /// (`keep`) in its blocks is a run apart for its translator (`Blocks::private_run`): each granule of the DSP's own RAM
    /// saved whole before it is first written ([`Fab::apart_write`]), its blocks writing only those saved.
    fn run_first(&mut self, k: usize, last: u64, keep: bool, blocks: bool) -> Ended {
        let (Some(ag), f) = (self.dsps.as_deref_mut(), &mut *self.fab) else {
            return Ended::Done(last);
        };
        let a = &mut ag[k];
        f.sync_flash();
        f.running = 1 + k as u8;
        f.d.running = f.running;
        f.dsps[k].ahead = Some(Ahead {
            events: f.dsps[k].events,
            cut: false,
            spin: true,
        });
        f.apart_on(keep);
        // a first run in its blocks is a run apart for its translator: from the window's top, or with
        // `dsps-apart.first-blocks.after` only once it is still going that many steps on, a shorter run interpreted
        // throughout and paying none of a run apart's costs; a first run never runs blocks outside a run apart
        let can = keep && blocks && a.xlat.as_deref().is_some_and(|x| x.private_runs());
        let after = u64::from(f.levers.apart_blocks_after);
        let mut switch = can.then(|| Time(ticks(f.cx.now.saturating_add(after))));
        let mut private = false;
        let mut learn = None;
        let mut prepared = 0;
        let horizon = Time(ticks(last.saturating_add(1)));
        let exit = loop {
            if let Some(at) = switch
                && (after == 0 || a.agent.local() >= at)
            {
                switch = None;
                private = true;
                f.apart.granules = true;
                if f.levers.apart_recent && f.apart.demand.active() {
                    let regs = a.agent.core().regs();
                    let key = u64::from(regs.pc) | (u64::from(regs.sp) << 32) | ((k as u64) << 48);
                    learn = f.apart_prepare(key).map(|slot| (slot, key));
                    f.apart_w.stats.prepared += f.apart.saved.len() as u64;
                    prepared = f.apart.saved.len();
                }
                f.apart_w.stats.blocks_runs += 1;
                if let Some(x) = a.xlat.as_deref_mut() {
                    x.private_run(true);
                }
            }
            f.hand_code(k, &mut a.agent);
            let edge = Time(ticks(f.cx.now.saturating_add(1)));
            // a first run interpreted to its switch's step, then in its blocks; a run again as `blocks` says
            let (x, limit) = if !keep {
                (if blocks { a.xlat.as_deref_mut() } else { None }, horizon)
            } else if private {
                (a.xlat.as_deref_mut(), horizon)
            } else {
                (None, switch.map_or(horizon, |at| at.min(horizon)))
            };
            let e = a.agent.run_apart(
                f,
                limit,
                edge,
                x.map(|x| x as &mut dyn ngfxe_cpu_c55x::xlat::Blocks<Fab>),
            );
            f.note_code();
            match e {
                RunExit::Yield if a.agent.local() < horizon && f.stop.is_none() => {}
                // the switch's step reached, the run going on: in its blocks from here
                RunExit::Limit if limit < horizon && f.stop.is_none() => {}
                RunExit::Yield => break RunExit::Limit,
                e => break e,
            }
        };
        if private {
            if let Some(x) = a.xlat.as_deref_mut() {
                x.private_run(false);
            }
            if let Some((slot, key)) = learn {
                f.apart_learn(slot, key);
            }
            if f.levers.apart_recent {
                f.apart.demand.observe(f.apart.saved.len(), prepared);
            }
            f.apart.granules = false;
            f.apart_w.stats.granules += f.apart.saved.len() as u64;
        }
        f.apart.on = false;
        f.dsps[k].ahead = None;
        f.running = 0;
        f.d.running = 0;
        let step = f.cx.now;
        match exit {
            RunExit::Gated if a.agent.core().stalled() => Ended::Met(step, f.apart.met),
            RunExit::Gated => Ended::Idle(step),
            // its last step's end, or one it could not cross: the rest of the window left
            RunExit::Limit => Ended::Done(step),
            _ => Ended::Met(step, None),
        }
    }
}

/// Whether one of the last eight first runs in blocks saved a granule itself, one nobody had saved ahead: a run that
/// wrote only granules saved ahead does not keep the saving going.
#[derive(Debug, Default)]
struct RecentSaves(u8);
impl RecentSaves {
    fn active(&self) -> bool {
        self.0 != 0
    }
    fn observe(&mut self, total: usize, prepared: usize) {
        self.0 = (self.0 << 1) | u8::from(total > prepared);
    }
}
#[cfg(test)]
mod demand_tests {
    use super::RecentSaves;

    #[test]
    fn predictions_cannot_keep_a_history_alive() {
        let mut v = RecentSaves::default();
        assert!(!v.active());
        v.observe(1, 0);
        for _ in 0..8 {
            assert!(v.active());
            v.observe(2, 2);
        }
        assert!(!v.active(), "preparation fed itself");
        v.observe(0, 0);
        assert!(!v.active());
        v.observe(3, 2);
        assert!(v.active());
        for _ in 0..7 {
            v.observe(0, 0);
        }
        v.observe(5, 4);
        for _ in 0..7 {
            v.observe(0, 0);
        }
        assert!(v.active());
        v.observe(0, 0);
        assert!(!v.active());
    }
}
