// SPDX-License-Identifier: MPL-2.0

//! The `lead3` section: the core's architectural registers and hidden state through `ngfxe-emu-core`'s [`Visitor`].
//! Fixed-width little-endian fields in a fixed order, marks between the groups, no `usize`, no float: the bytes are
//! the same on every host. Any layout change bumps [`LEAD3_STATE_VERSION`], so a snapshot of another layout is
//! refused, never misread. The node registers it for the modes that run the core.
//!
//! | Group | Fields |
//! |---|---|
//! | mark `L3K1` | the knobs as build facts (page model, status layout, INTM window, unmapped policy, the cost model's cycles, the instruction cache); a snapshot taken under other knobs is refused (MISMATCH) |
//! | mark `L3R1` | the registers of [`crate::Regs`], in its field order |
//! | mark `L3H1` | the hidden state: loop context, stack mode, the stack pointers' initialisation, the gate, the INTM window, the NMI request, the sampled lines, the program-flow unit's bookkeeping ([`crate::regs::FlowState`]), the pending work: a reset, a pc write or a stalled bundle (tag 3: a value, not a layout, so the version stays; a build without it refuses it as FORMAT) |
//! | mark `L3T1` | the local time, its remainder and the rate; instructions retired; cycles; the tripwires' counters |
//! | mark `L3C1` | the instruction cache ([`crate::icache`]): each block's tag and validity bits, then the counts (lines hit, missed and filled, the fills' master ticks) |
//!
//! Not state: the pre-decode cache (dropped on load, rebuilt on demand), the semantics table (a build fact of the
//! crate), the breakpoints, a latched stop report, the lines the node sets (it sets them again after the load,
//! [`ngfxe_emu_core::Node::loaded`]). Loading refuses as FORMAT a value the core would otherwise trust and masks every
//! narrow register to its width.

use alloc::format;

use ngfxe_emu_core::ResultCode;
use ngfxe_emu_state::{Skip, Visit, Visitor};

use crate::bus::C55xBus;
use crate::cpu::{Lead3, Pending};
use crate::regs::{FlowState, Regs, StackMode};
use crate::tripwire::N_TRIPS;

/// The core's section leaf, `c55x` (the instruction set) for every C55x core this crate runs. A node composes the name
/// under its DSP (`cdsp.c55x`, `adsp.c55x`; `tiku.cdsp.c55x` under the node's id); the UPP node's format names it
/// flat, `lead3`.
pub const LEAD3_SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("c55x", LEAD3_STATE_VERSION);
/// The section's version: any layout change bumps it.
pub const LEAD3_STATE_VERSION: u32 = 6;

const MARK_KNOBS: u32 = 0x314B_334C; // "L3K1"
const MARK_REGS: u32 = 0x3152_334C; // "L3R1"
const MARK_HIDDEN: u32 = 0x3148_334C; // "L3H1"
const MARK_TIME: u32 = 0x3154_334C; // "L3T1"
const MARK_CACHE: u32 = 0x3143_334C; // "L3C1"

impl<B: C55xBus> Visit for Lead3<B> {
    fn visit(&mut self, v: &mut dyn Visitor) {
        // the poll wait's record is not state: a load's core goes round its loop again before it passes one
        self.poll_forget();
        let cfg = self.core.cfg;
        v.mark(MARK_KNOBS);
        v.field("cfg.page");
        v.fact(cfg.page as u64, "the page model");
        v.field("cfg.status");
        v.fact(cfg.status as u64, "the status-register layout");
        v.field("cfg.intm");
        v.fact(cfg.intm as u64, "the INTM window");
        v.field("cfg.unmapped");
        v.fact(cfg.unmapped as u64, "the unmapped-access policy");
        v.field("cfg.cost.cycles");
        v.fact_bytes(&cfg.cost.cycles, "the cost model");
        v.field("cfg.icache");
        v.fact(cfg.icache as u64, "the instruction cache");

        v.mark(MARK_REGS);
        // every register named, none left to a `..`: a register added to `Regs` (or to its flow bookkeeping) does not
        // compile here until the section saves it and its version moves; the translator's wire (`ngfxe-xlat-c55x`'s
        // `get_regs`) does the same
        let Regs {
            ac,
            t,
            ar,
            arh,
            cdp,
            cdph,
            dp,
            dph,
            mdp05,
            mdp67,
            pdp,
            sp,
            ssp,
            sph,
            bk,
            bsa,
            trn,
            brc,
            brs1,
            rsa,
            rea,
            csr,
            rptc,
            ier,
            ifr,
            dbier,
            ivpd,
            ivph,
            st,
            xpc,
            mmr37,
            mmr5c,
            pc,
            reta,
            cfct,
            dbstat,
            loop_ctx,
            stack: stack_mode,
            sp_init,
            ssp_init,
            idle,
            intm_window,
            nmi_pending,
            lines,
            flow,
        } = &mut self.core.regs;
        for a in ac {
            v.field("regs.ac");
            v.u64(a);
        }
        v.field("regs.t");
        v.u16s(t);
        v.field("regs.ar");
        v.u16s(ar);
        v.field("regs.arh");
        v.bytes(arh);
        v.field("regs.cdp");
        v.u16(cdp);
        v.field("regs.cdph");
        v.u8(cdph);
        v.field("regs.dp");
        v.u16(dp);
        v.field("regs.dph");
        v.u8(dph);
        v.field("regs.mdp05");
        v.u8(mdp05);
        v.field("regs.mdp67");
        v.u8(mdp67);
        v.field("regs.pdp");
        v.u16(pdp);
        v.field("regs.sp");
        v.u16(sp);
        v.field("regs.ssp");
        v.u16(ssp);
        v.field("regs.sph");
        v.u8(sph);
        v.field("regs.bk");
        v.u16s(bk);
        v.field("regs.bsa");
        v.u16s(bsa);
        v.field("regs.trn");
        v.u16s(trn);
        v.field("regs.brc");
        v.u16s(brc);
        v.field("regs.brs1");
        v.u16(brs1);
        for x in rsa.iter_mut().chain(rea.iter_mut()) {
            v.field("regs.rsa, regs.rea");
            v.u32(x);
        }
        v.field("regs.csr");
        v.u16(csr);
        v.field("regs.rptc");
        v.u16(rptc);
        v.field("regs.ier");
        v.u16s(ier);
        v.field("regs.ifr");
        v.u16s(ifr);
        v.field("regs.dbier");
        v.u16s(dbier);
        v.field("regs.ivpd");
        v.u16(ivpd);
        v.field("regs.ivph");
        v.u16(ivph);
        v.field("regs.st");
        v.u16s(st);
        v.field("regs.xpc");
        v.u16(xpc);
        v.field("regs.mmr37");
        v.u16(mmr37);
        v.field("regs.mmr5c");
        v.u16(mmr5c);
        v.field("regs.pc");
        v.u32(pc);
        v.field("regs.reta");
        v.u32(reta);
        v.field("regs.cfct");
        v.u8(cfct);
        v.field("regs.dbstat");
        v.u16(dbstat);

        v.mark(MARK_HIDDEN);
        v.field("regs.loop_ctx");
        v.u8(loop_ctx);
        let mut stack = *stack_mode as u8;
        v.field("regs.stack");
        v.u8(&mut stack);
        v.field("regs.sp_init");
        v.bool(sp_init);
        v.field("regs.ssp_init");
        v.bool(ssp_init);
        v.field("regs.idle");
        v.bool(idle);
        v.field("regs.intm_window");
        v.u8(intm_window);
        v.field("regs.nmi_pending");
        v.bool(nmi_pending);
        v.field("regs.lines");
        v.u64(lines);
        let FlowState {
            rpt_new,
            xcc,
            loop_back,
            branch_cat,
            st3_bit,
            brc_seen,
            brc_age,
            mpnmc_seen,
            mpnmc_age,
            mpnmc_mmr,
            ibq,
        } = flow;
        v.field("regs.flow.rpt_new");
        v.bool(rpt_new);
        v.field("regs.flow.xcc");
        v.u8(xcc);
        v.field("regs.flow.loop_back");
        v.u8(loop_back);
        v.field("regs.flow.branch_cat");
        v.u8(branch_cat);
        v.field("regs.flow.st3_bit");
        v.bool(st3_bit);
        v.field("regs.flow.brc_seen");
        v.u16s(brc_seen);
        v.field("regs.flow.brc_age");
        v.bytes(brc_age);
        v.field("regs.flow.mpnmc_seen");
        v.bool(mpnmc_seen);
        v.field("regs.flow.mpnmc_age");
        v.u8(mpnmc_age);
        v.field("regs.flow.mpnmc_mmr");
        v.bool(mpnmc_mmr);
        v.field("regs.flow.ibq[0]");
        v.u32(&mut ibq[0]);
        v.field("regs.flow.ibq[1]");
        v.u32(&mut ibq[1]);
        let (mut tag, mut at) = match self.run.pending {
            Pending::None => (0u8, 0u32),
            Pending::ResetVector => (1, 0),
            Pending::Branch(pc) => (2, pc),
            // a bundle the bus stalled, to run again
            Pending::Stalled => (3, 0),
        };
        v.field("run.pending");
        v.u8(&mut tag);
        v.field("run.pending.pc");
        v.u32(&mut at);

        v.mark(MARK_TIME);
        let c = &mut self.clock;
        v.field("clock.local");
        v.u64(&mut c.local);
        v.field("clock.frac");
        v.u64(&mut c.frac);
        v.field("clock.num");
        v.u64(&mut c.num);
        v.field("clock.den");
        v.u64(&mut c.den);
        v.field("core.instret");
        v.u64(&mut self.core.instret);
        v.field("core.cycles");
        v.u64(&mut self.core.cycles);
        let t = &mut self.core.trips;
        for i in 0..N_TRIPS {
            v.field("core.trips.hits[i]");
            v.u64(&mut t.hits[i]);
            v.field("core.trips.first_pc[i]");
            v.u32(&mut t.first_pc[i]);
        }
        v.mark(MARK_CACHE);
        let ic = &mut self.icache;
        v.field("icache.tags");
        v.u16s(&mut ic.tags);
        v.field("icache.valid");
        v.bytes(&mut ic.valid);
        v.field("icache.hits");
        v.u64(&mut ic.hits);
        v.field("icache.misses");
        v.u64(&mut ic.misses);
        v.field("icache.filled");
        v.u64(&mut ic.filled);
        v.field("icache.fill_ticks");
        v.u64(&mut ic.fill_ticks);
        v.mark(MARK_TIME ^ 0xFFFF_FFFF);
        v.skip(Skip::Derived); // the pre-decode cache
        v.skip(Skip::Wiring); // the semantics table
        v.skip(Skip::Transient); // breakpoints, a latched stop

        if v.loading() && v.ok() {
            let Some(mode) = StackMode::from_vector_bits(stack) else {
                let why = format!("section {}: the stack mode reads {stack}", v.section());
                v.fail(ResultCode::ErrFormat, why);
                return;
            };
            self.core.regs.stack = mode;
            self.run.pending = match tag {
                0 => Pending::None,
                1 => Pending::ResetVector,
                2 => Pending::Branch(at),
                3 => Pending::Stalled,
                _ => {
                    let why = format!("section {}: the pending work reads {tag}", v.section());
                    v.fail(ResultCode::ErrFormat, why);
                    return;
                }
            };
            if self.clock.den == 0 {
                let why = format!("section {}: the clock's denominator reads 0", v.section());
                v.fail(ResultCode::ErrFormat, why);
                return;
            }
            if let Some(bad) = self.icache.bad_block() {
                let why = format!(
                    "section {}: the instruction cache's block {bad} reads a tag no address has",
                    v.section()
                );
                v.fail(ResultCode::ErrFormat, why);
                return;
            }
            if !self.core.regs.flow.valid() {
                let why = format!(
                    "section {}: the program-flow bookkeeping reads a value no core leaves",
                    v.section()
                );
                v.fail(ResultCode::ErrFormat, why);
                return;
            }
            self.core.regs.mask();
            self.run.stop = None;
            self.run.bps.clear_resume();
            // the cache's lines loaded: a change for whatever mirrors them (the process's count)
            self.icache.changed_all();
            self.flush_code();
        }
    }
}
