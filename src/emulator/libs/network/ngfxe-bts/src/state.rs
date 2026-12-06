// SPDX-License-Identifier: MPL-2.0

//! The burst front end's section, [`SECTION`] version [`STATE_VERSION`]: LLE only, beside `net` (the node registers it
//! with the burst front end; HLE mode never lists it).
//!
//! **Layout.** The layout and settings as build facts; whether a frame was pushed, the next frame's count, the frame on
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
use super::speech::SEQ_MAX;
use super::{Bts, Carried, Gather, OnAir};

/// The section's leaf (`net.air` on the UPP node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("net.air", STATE_VERSION);
/// The section's version.
pub const STATE_VERSION: u32 = 3;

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
    v.u16(&mut b.arfcn);
    v.u8(&mut b.tn);
    visit_chan(v, &mut b.chan);
    v.u8(&mut b.sub);
    v.u32(&mut b.frame);
}

/// Four bursts' coded bits, 116 each as bytes; on load a byte past 1 refuses.
fn visit_bursts(v: &mut dyn Visitor, e: &mut [[u8; 116]; 4]) {
    for b in e.iter_mut() {
        v.bytes(b);
    }
    if v.ok() && v.loading() && e.iter().flatten().any(|&x| x > 1) {
        refuse(v, "a coded bit is neither 0 nor 1");
    }
}

fn visit_held(v: &mut dyn Visitor, o: &mut OnAir) {
    let mut w = o.what as u8;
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
    v.bytes(&mut o.l2);
    // the PDCH block whole: its scheme (0 CS-1 … 3 CS-4), its octets
    let mut cs = Cs::ALL.iter().position(|&c| c == o.pdch.cs).unwrap_or(0) as u8;
    v.u8(&mut cs);
    if v.ok() && v.loading() {
        match Cs::ALL.get(usize::from(cs)) {
            Some(&c) => o.pdch.cs = c,
            None => return refuse(v, &format!("a held PDCH block's scheme reads {cs}")),
        }
    }
    v.bytes(&mut o.pdch.octets);
    visit_bursts(v, &mut o.e);
}

fn visit_gather(v: &mut dyn Visitor, g: &mut Gather) {
    v.bool(&mut g.live);
    visit_block(v, &mut g.block);
    v.u32(&mut g.last);
    v.u8(&mut g.have);
    if v.ok() && v.loading() && g.have > 0xF {
        return refuse(v, &format!("a gathered block's bursts read 0x{:X}", g.have));
    }
    visit_bursts(v, &mut g.e);
}

impl Bts {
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
        v.fact(l.arfcn.fact_bits(), "the cell's ARFCN (--net)");
        v.fact(l.bsic.fact_bits(), "the cell's BSIC (--net)");
        v.fact(l.sdcch_tn.fact_bits(), "the cell's SDCCH timeslot");
        v.fact(l.tch_tn.fact_bits(), "the cell's TCH timeslot");
        v.fact(
            l.pdch_tn.map_or(0xFFFF, u64::from),
            "the cell's PDCH timeslot (--net gprs)",
        );
        v.fact(l.rxlev_dbm.fact_bits(), "the cell's level (--net)");
        v.fact(l.ticks_per_frame, "the machine's ticks per TDMA frame");
        let c = self.cfg;
        v.fact(c.ber_ppm.fact_bits(), "the injected bit-error rate (--net ber)");
        v.fact(c.seed, "the channel's seed (--net seed)");
        v.fact(u64::from(c.speech as u8), "the far end's speech (--net speech)");
        v.fact(
            u64::from(c.codec.to_u8()),
            "the codec the network assigns (AirConfig::codec)",
        );
        v.fact(c.noise_floor.fact_bits(), "the noise floor");
        v.fact(
            Cs::ALL.iter().position(|&x| x == c.cs).unwrap_or(0) as u64,
            "the PDCH's coding scheme (--net cs)",
        );
        v.bool(&mut self.started);
        v.u64(&mut self.next);
        v.u32(&mut self.frame);
        v.mark(0x4149_5201); // "AIR\x01"
        for o in self.held.iter_mut() {
            if !v.ok() {
                return;
            }
            visit_held(v, o);
        }
        v.mark(0x4149_5202);
        v.bool(&mut self.tch.active);
        self.tch.tx.visit(v);
        self.tch.rx.visit(v);
        visit_gather(v, &mut self.tch.group);
        let mut has_prev = self.tch.prev.is_some();
        let mut prev = self.tch.prev.unwrap_or(0);
        v.bool(&mut has_prev);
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
        for r in &mut f.ring {
            v.bytes(r);
        }
        for t in &mut f.tags {
            v.u32(t);
        }
        for s in &mut f.seq {
            v.bytes(s);
        }
        v.u16(&mut f.seq_r);
        v.u16(&mut f.seq_n);
        if v.ok() && v.loading() && (usize::from(f.seq_r) >= SEQ_MAX || usize::from(f.seq_n) > SEQ_MAX) {
            return refuse(v, "the far end's sequence runs past its ring");
        }
        v.u64(&mut self.channel.rng.0);
        v.mark(0x4149_5204);
        let s = &mut self.stats;
        for n in [
            &mut s.frames,
            &mut s.dl_blocks,
            &mut s.dl_facch,
            &mut s.dl_speech,
            &mut s.dl_dummy,
            &mut s.ul_bursts,
            &mut s.ul_blocks,
            &mut s.ul_bad,
            &mut s.ul_lost,
            &mut s.rach,
            &mut s.rach_11,
            &mut s.rach_colour,
            &mut s.ul_speech,
            &mut s.ul_speech_bad,
            &mut s.ul_pdch_cs,
            &mut s.dl_pdch_cs,
        ] {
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
