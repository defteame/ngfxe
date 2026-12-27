// SPDX-License-Identifier: MPL-2.0

//! The burst front end's section, [`SECTION`] version [`STATE_VERSION`]: LLE only, beside `net` (the node registers it
//! with the burst front end; HLE mode never lists it).
//!
//! **Layout.** The layout and settings as build facts, of which a load takes the timeslots of packet data and their
//! coding scheme from the snapshot, and the codec of a call under way ([`Bts::codec`]); the far end's speech is this
//! machine's; whether a frame was pushed, the next frame's count, the frame on
//! the air; mark `AIR\x01`; the nine held blocks (content, block, octets, the PDCH block whole in its scheme, the four
//! bursts' coded bits); mark `AIR\x02`; the TCH/F (up, interleaver, deinterleaver, uplink group, where the block the
//! next group completes began); the nine uplink gatherers; mark `AIR\x03`; the far end (frames heard with their tags,
//! the host's frames waiting); the channel's generator; mark `AIR\x04`; the counts. The bursts on the air are derived,
//! rebuilt on load from the held blocks and the frame. The last access verdict, the last burst heard as samples, the
//! uplink block logs and the uplink timing range are transient diagnostics.
//!
//! Loads refuse what would index past a table or put an unknown value on the air: an unknown `Carried`, channel or
//! PDCH coding scheme, a gathered-burst mask past four bursts, sequence ring positions past [`SEQ_MAX`], a coded bit
//! other than 0 or 1.

use alloc::format;

use ngfxe_emu_core::ResultCode;
use ngfxe_emu_state::{Fact, Skip, Visit, Visitor};
use ngfxe_um::burst::{AirBurst, Link, Slot};
use ngfxe_um::{Cs, UmBlock, UmChan, level};

use super::schedule;
use super::speech::{Codec, SEQ_MAX, Speech};
use super::{Bts, Carried, Gather, Network, OnAir};

/// The section's leaf (`net.air` on the UPP node). Version 4 names its fields and saves the same bytes as 3, so it
/// reads 3's sections as its own (0.4.5's snapshots).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("net.air", STATE_VERSION).reading_from(3);
/// The section's version.
pub const STATE_VERSION: u32 = 4;

/// How a cell without GPRS saves its PDCH's timeslot.
const NO_PDCH: u64 = 0xFFFF;
/// The timeslot of the PDCH of a cell with one (`ngfxe-vnet`'s `VnetCell::with_pdchs`).
const ONE_PDCH: u64 = 3;

/// Refuses the load with `why`.
fn refuse(v: &mut dyn Visitor, why: &str) {
    let why = format!("section {}: {why}", v.section());
    v.fail(ResultCode::ErrFormat, why);
}

/// A channel saved as a `u8` of `UmChan` (`ngfxe_um`'s values); an unknown value refuses.
fn visit_chan(v: &mut dyn Visitor, chan: &mut UmChan) {
    let mut c = *chan as u8;
    v.u8(&mut c);
    if v.ok() && v.loading() {
        *chan = match c {
            0 => UmChan::None,
            1 => UmChan::Bcch,
            2 => UmChan::Ccch,
            3 => UmChan::Sdcch,
            4 => UmChan::Sacch,
            5 => UmChan::Facch,
            6 => UmChan::Pdch,
            _ => return refuse(v, &format!("a channel reads {c}")),
        };
    }
}

fn visit_block(v: &mut dyn Visitor, b: &mut UmBlock) {
    v.field("block.arfcn");
    v.u16(&mut b.arfcn);
    v.field("block.tn");
    v.u8(&mut b.tn);
    v.field("block.chan");
    visit_chan(v, &mut b.chan);
    v.field("block.sub");
    v.u8(&mut b.sub);
    v.field("block.frame");
    v.u32(&mut b.frame);
}

/// Four bursts' coded bits, 116 each as bytes; on load a byte past 1 refuses.
fn visit_bursts(v: &mut dyn Visitor, e: &mut [[u8; 116]; 4]) {
    v.field("e");
    for b in e.iter_mut() {
        v.bytes(b);
    }
    if v.ok() && v.loading() && e.iter().flatten().any(|&x| x > 1) {
        refuse(v, "a coded bit is neither 0 nor 1");
    }
}

fn visit_held(v: &mut dyn Visitor, o: &mut OnAir) {
    let mut w = o.what as u8;
    v.field("held.what");
    v.u8(&mut w);
    if v.ok() && v.loading() {
        o.what = match w {
            0 => Carried::Nothing,
            1 => Carried::Block,
            2 => Carried::Speech,
            _ => return refuse(v, &format!("a held block's content reads {w}")),
        };
    }
    visit_block(v, &mut o.block);
    v.field("held.l2");
    v.bytes(&mut o.l2);
    // the PDCH block whole: its scheme (0 CS-1 … 3 CS-4), its octets
    let mut cs = Cs::ALL.iter().position(|&c| c == o.pdch.cs).unwrap_or(0) as u8;
    v.field("held.pdch.cs");
    v.u8(&mut cs);
    if v.ok() && v.loading() {
        match Cs::ALL.get(usize::from(cs)) {
            Some(&c) => o.pdch.cs = c,
            None => return refuse(v, &format!("a held PDCH block's scheme reads {cs}")),
        }
    }
    v.field("held.pdch.octets");
    v.bytes(&mut o.pdch.octets);
    visit_bursts(v, &mut o.e);
}

fn visit_gather(v: &mut dyn Visitor, g: &mut Gather) {
    v.field("gather.live");
    v.bool(&mut g.live);
    visit_block(v, &mut g.block);
    v.field("gather.last");
    v.u32(&mut g.last);
    v.field("gather.have");
    v.u8(&mut g.have);
    if v.ok() && v.loading() && g.have > 0xF {
        return refuse(v, &format!("a gathered block's bursts read 0x{:X}", g.have));
    }
    visit_bursts(v, &mut g.e);
}

impl Bts {
    /// Visits the section with the network `net` behind the front end, which goes on in the coding scheme a load took: it
    /// saves none of its own.
    pub fn visit_with(&mut self, net: &mut dyn Network, v: &mut dyn Visitor) {
        self.visit(v);
        if v.loading() && v.ok() {
            net.set_coding(self.cfg.cs);
            // assigned already, the channel up from the next traffic group on: `net` loads before this section
            if !self.tch.active && !net.tch_active() {
                self.call_codec = None;
            }
        }
    }

    /// The cell's timeslots of packet data. A load takes the snapshot's, as `net` does: the handset sends on the one it
    /// was given. A cell with one saves none further, and has it on [`ONE_PDCH`]; of several the uplink's is that one
    /// only on a cell with two, so these two refuse each other's.
    fn pdchs(&mut self, v: &mut dyn Visitor) {
        let l = self.layout;
        let free = |tn: u64| tn < 8 && ![0, u64::from(l.sdcch_tn), u64::from(l.tch_tn)].contains(&tn);
        let own = l.pdch_tn.map_or(NO_PDCH, u64::from);
        v.field("layout.pdch_tn");
        let tn = v.fact_or(own, "the cell's PDCH timeslot (--net gprs)", |tn| {
            own != NO_PDCH && free(tn)
        });
        let mut more = u64::from(l.pdch_more);
        if tn != own {
            more = if tn == ONE_PDCH { 0 } else { more.max(1) };
        }
        if more != 0 {
            v.field("layout.pdch_more");
            let beside = |m: u64| m != 0 && m < 0x100 && (0..8).all(|k| m >> k & 1 == 0 || free(k) && k != tn);
            more = v.fact_or(more, "the cell's further PDCH timeslots (--net slots)", |m| {
                tn != own && beside(m)
            });
        }
        if v.loading() && v.ok() && tn != own {
            self.layout.pdch_tn = Some(tn as u8);
            self.layout.pdch_more = more as u8;
            self.cfg.pdchs = 1 + self.layout.pdch_more.count_ones() as u8;
        }
    }

    /// Rebuilds the bursts on the air from the held blocks without asking the engine (every block of this frame's
    /// bursts was taken at or before it).
    fn rebuild_air(&mut self) {
        let (arfcn, tsc) = (self.layout.arfcn, self.layout.tsc());
        let power = level::centre_cdbm(self.layout.rxlev_dbm);
        for tn in 0..8u8 {
            let comb = self.layout.combination(tn);
            let slot = Slot {
                arfcn,
                tn,
                frame: self.frame,
                link: Link::Downlink,
            };
            let burst = if !self.started {
                AirBurst::dummy(slot)
            } else {
                self.burst_at(comb, tn, schedule::down(comb, tn, self.frame), slot, tsc)
            };
            self.air[usize::from(tn)] = AirBurst {
                power_cdbm: if self.started { power } else { 0 },
                ..burst
            };
        }
    }
}

impl Visit for Bts {
    fn visit(&mut self, v: &mut dyn Visitor) {
        let l = self.layout;
        v.field("layout.arfcn");
        v.fact(l.arfcn.fact_bits(), "the cell's ARFCN (--net)");
        v.field("layout.bsic");
        v.fact(l.bsic.fact_bits(), "the cell's BSIC (--net)");
        v.field("layout.sdcch_tn");
        v.fact(l.sdcch_tn.fact_bits(), "the cell's SDCCH timeslot");
        v.field("layout.tch_tn");
        v.fact(l.tch_tn.fact_bits(), "the cell's TCH timeslot");
        self.pdchs(v);
        v.field("layout.rxlev_dbm");
        v.fact(l.rxlev_dbm.fact_bits(), "the cell's level (--net)");
        v.field("layout.ticks_per_frame");
        v.fact(l.ticks_per_frame, "the machine's ticks per TDMA frame");
        let c = self.cfg;
        v.field("cfg.ber_ppm");
        v.fact(c.ber_ppm.fact_bits(), "the injected bit-error rate (--net ber)");
        v.field("cfg.seed");
        v.fact(c.seed, "the channel's seed (--net seed)");
        v.field("cfg.speech");
        let known = |s| u8::try_from(s).is_ok_and(|s| Speech::from_u8(s).is_some());
        v.fact_or(u64::from(c.speech as u8), "the far end's speech (--net speech)", known);
        // the snapshot's for a call under way, which goes on in the codec it was assigned
        v.field("cfg.codec");
        let of = |k| u8::try_from(k).ok().and_then(Codec::from_u8);
        let codec = v.fact_or(
            u64::from(self.codec().to_u8()),
            "the codec the network assigns (AirConfig::codec)",
            |k| of(k).is_some(),
        );
        if v.loading() && v.ok() {
            self.call_codec = of(codec).filter(|&k| k != c.codec);
        }
        v.field("cfg.noise_floor");
        v.fact(c.noise_floor.fact_bits(), "the noise floor");
        // the scheme too: what is under way was begun in it. The network is told it ([`Bts::visit_with`])
        v.field("cfg.cs");
        let cs = v.fact_or(
            Cs::ALL.iter().position(|&x| x == c.cs).unwrap_or(0) as u64,
            "the PDCH's coding scheme (--net cs)",
            |cs| cs < Cs::ALL.len() as u64,
        );
        if v.loading()
            && v.ok()
            && let Some(&cs) = Cs::ALL.get(cs as usize)
        {
            self.cfg.cs = cs;
        }
        v.field("started");
        v.bool(&mut self.started);
        v.field("next");
        v.u64(&mut self.next);
        v.field("frame");
        v.u32(&mut self.frame);
        v.mark(0x4149_5201); // "AIR\x01"
        for o in self.held.iter_mut() {
            if !v.ok() {
                return;
            }
            visit_held(v, o);
        }
        v.mark(0x4149_5202);
        v.field("tch.active");
        v.bool(&mut self.tch.active);
        v.field("tch.tx");
        self.tch.tx.visit(v);
        v.field("tch.rx");
        self.tch.rx.visit(v);
        visit_gather(v, &mut self.tch.group);
        let mut has_prev = self.tch.prev.is_some();
        let mut prev = self.tch.prev.unwrap_or(0);
        v.field("tch.prev.is_some");
        v.bool(&mut has_prev);
        v.field("tch.prev");
        v.u32(&mut prev);
        if v.ok() && v.loading() {
            self.tch.prev = has_prev.then_some(prev);
        }
        for g in self.gather.iter_mut() {
            if !v.ok() {
                return;
            }
            visit_gather(v, g);
        }
        v.mark(0x4149_5203);
        let f = &mut self.far;
        v.field("far.ring");
        for r in &mut f.ring {
            v.bytes(r);
        }
        v.field("far.tags");
        for t in &mut f.tags {
            v.u32(t);
        }
        v.field("far.seq");
        for s in &mut f.seq {
            v.bytes(s);
        }
        v.field("far.seq_r");
        v.u16(&mut f.seq_r);
        v.field("far.seq_n");
        v.u16(&mut f.seq_n);
        if v.ok() && v.loading() && (usize::from(f.seq_r) >= SEQ_MAX || usize::from(f.seq_n) > SEQ_MAX) {
            return refuse(v, "the far end's sequence runs past its ring");
        }
        v.field("channel.rng");
        v.u64(&mut self.channel.rng.0);
        v.mark(0x4149_5204);
        let s = &mut self.stats;
        for (name, n) in [
            ("stats.frames", &mut s.frames),
            ("stats.dl_blocks", &mut s.dl_blocks),
            ("stats.dl_facch", &mut s.dl_facch),
            ("stats.dl_speech", &mut s.dl_speech),
            ("stats.dl_dummy", &mut s.dl_dummy),
            ("stats.ul_bursts", &mut s.ul_bursts),
            ("stats.ul_blocks", &mut s.ul_blocks),
            ("stats.ul_bad", &mut s.ul_bad),
            ("stats.ul_lost", &mut s.ul_lost),
            ("stats.rach", &mut s.rach),
            ("stats.rach_11", &mut s.rach_11),
            ("stats.rach_colour", &mut s.rach_colour),
            ("stats.ul_speech", &mut s.ul_speech),
            ("stats.ul_speech_bad", &mut s.ul_speech_bad),
            ("stats.ul_pdch_cs", &mut s.ul_pdch_cs),
            ("stats.dl_pdch_cs", &mut s.dl_pdch_cs),
        ] {
            v.field(name);
            v.u32(n);
        }
        v.skip(Skip::Derived); // the bursts on the air
        v.skip(Skip::Transient); // the last access burst's verdict
        v.skip(Skip::Transient); // the last burst heard on the uplink as samples
        v.skip(Skip::Transient); // the uplink block log
        v.skip(Skip::Transient); // the uplink CS-2 to CS-4 PDCH block log
        v.skip(Skip::Transient); // the uplink bursts' timing range
        if v.ok() && v.loading() {
            self.last_access = None;
            self.last_up = None;
            self.up_timing = None;
            self.ul_log.clear();
            self.ul_pdch_log.clear();
            self.rebuild_air();
        }
    }
}
