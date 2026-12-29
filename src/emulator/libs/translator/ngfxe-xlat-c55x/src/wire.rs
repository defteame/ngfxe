// SPDX-License-Identifier: MPL-2.0

//! **A C55x block's making as bytes** (the guest's part of the engine's wire, [`ngfxe_xlat::wire::Wire`]): what a making
//! off the machine's thread closes over ([`ngfxe_xlat::exec::Job`]), as data that can cross to another worker (a
//! decoded bundle cannot: its semantics are function pointers into the core's module), and the result ([`Made`]) back.
//!
//! - **The copies** ([`Copied`]): everything the frontend reads, taken on the machine's thread.
//! - **The making** ([`Maker::make`]): each bundle decoded again from its bytes by a core of the machine's bus type and
//!   page model, over a bus that answers as the machine's did ([`CopyBus`]); then the frontend exactly as the closure
//!   runs it (`dispatch::make_job`). A bundle the copies lack is [`Made::More`].
//! - **The answer**: the whole block and the hash of its bytes, a failure's reason, or the bundles a further round
//!   asks for. A reason comes back as the same `&'static str` each time ([`Reasons`]).
//!
//! **Exact** \[D, the tests and `ngfxe-xlat-testkit`'s `sched::Scheduled` wire check hold it\]: the decode is a
//! function of the bytes, the two answers and the page model (the frontend does not read the semantics table); the
//! frontend is a function of the bundles, the registers and its options; the codec carries every field of each type (a
//! struct literal on the way back, so a field added to a type fails to compile here until it crosses). One field does
//! not cross: [`ngfxe_xlat::build::ExitSite::why`], a diagnostic's source line (`front::FrontOptions::split_guards`),
//! comes back `None`.
//!
//! The format is this build's own (both ends are one module): little-endian, LEB128 lengths, the engine's version and
//! this guest's tag first.

use alloc::boxed::Box;
use alloc::vec::Vec;

use ngfxe_cpu_c55x::cost::CostModel;
use ngfxe_cpu_c55x::regs::{FlowState, Regs, StackMode};
use ngfxe_cpu_c55x::xlat::{Bundle, FETCH};
use ngfxe_cpu_c55x::{BusFault, C55xBus, Lead3, PageModel};
use ngfxe_emu_core::Origin;

use crate::field::COUNT;
use crate::frame::Geometry;
use crate::front::{self, Block, IoMode, Key, ResumeSite, Unit};
use crate::{C55x, Made};
use ngfxe_xlat::wire::{
    BAD, Got, In, Make, Out, Reasons, Wire, check_header, get_checks, get_code, get_counts, get_spans, header,
    put_checks, put_code, put_counts, put_spans, same_exits,
};

/// A bundle as its decode saw the bus ([`Copied::bundles`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BundleCopy {
    /// Its address.
    pub pc: u32,
    /// The bytes the bus's fetch gave (at most [`FETCH`]).
    pub bytes: Vec<u8>,
    /// The bus's [`C55xBus::fetch_wait`] for its bytes.
    pub fetch_wait: u32,
    /// The bus's [`C55xBus::cacheable`] at it.
    pub cacheable: bool,
}

/// A making's copies as data: everything its frontend reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Copied {
    /// The core's page model.
    pub page: PageModel,
    /// The frontend's options.
    pub opts: front::FrontOptions,
    /// The registers the block is made from.
    pub snap: Regs,
    /// The bundles the core decoded for it, by address.
    pub bundles: Vec<BundleCopy>,
    /// The runs of program bytes the content hash reads, each from its address.
    pub copies: Vec<(u32, Vec<u8>)>,
    /// The last round: a bundle the copies lack ends the block instead of asking for more.
    pub last: bool,
}

/// The bus a making's decode runs over: it answers the fetch, its wait and cacheability as the machine's bus did, with
/// no data and no I/O.
#[derive(Clone, Debug, Default)]
pub struct CopyBus {
    pc: u32,
    buf: [u8; FETCH],
    n: usize,
    wait: u32,
    cacheable: bool,
}

impl CopyBus {
    fn set(&mut self, b: &BundleCopy) {
        self.pc = b.pc;
        self.n = b.bytes.len().min(FETCH);
        self.buf[..self.n].copy_from_slice(&b.bytes[..self.n]);
        self.wait = b.fetch_wait;
        self.cacheable = b.cacheable;
    }
}

impl C55xBus for CopyBus {
    fn fetch(&mut self, addr: u32, buf: &mut [u8]) -> usize {
        if addr != self.pc {
            return 0;
        }
        let n = self.n.min(buf.len());
        buf[..n].copy_from_slice(&self.buf[..n]);
        n
    }
    fn read(&mut self, _word: u32, _at: Origin) -> Result<u16, BusFault> {
        Err(BusFault::Unmapped)
    }
    fn write(&mut self, _word: u32, _value: u16, _at: Origin) -> Result<(), BusFault> {
        Err(BusFault::Unmapped)
    }
    fn io_read(&mut self, _port: u16, _at: Origin) -> Result<u16, BusFault> {
        Err(BusFault::Unmapped)
    }
    fn io_write(&mut self, _port: u16, _value: u16, _at: Origin) -> Result<(), BusFault> {
        Err(BusFault::Unmapped)
    }
    fn fetch_wait(&mut self, _addr: u32, _len: u32) -> u64 {
        u64::from(self.wait)
    }
    fn cacheable(&mut self, _addr: u32) -> bool {
        self.cacheable
    }
}

/// The maker for a machine whose core runs on bus `B`: a core per page model, for its decode (never run).
pub struct Maker<B: C55xBus> {
    cores: Vec<(PageModel, Box<Lead3<B>>)>,
    bus: CopyBus,
}

impl<B: C55xBus> Default for Maker<B> {
    fn default() -> Maker<B> {
        Maker {
            cores: Vec::new(),
            bus: CopyBus::default(),
        }
    }
}

/// The maker whatever its bus, as an executor holds it (the engine's [`Make`]).
impl<B: C55xBus, R: Geometry> Make<C55x<R>> for Maker<B> {
    fn make(&mut self, c: &Copied) -> Made {
        Maker::make(self, c)
    }
}

impl<B: C55xBus> Maker<B> {
    /// A maker with no core yet.
    #[must_use]
    pub fn new() -> Maker<B> {
        Maker::default()
    }

    /// Makes the block from `c`'s copies, as the dispatcher's own job makes it from the core's bundles.
    pub fn make(&mut self, c: &Copied) -> Made {
        let i = match self.cores.iter().position(|(p, _)| *p == c.page) {
            Some(i) => i,
            None => {
                let cfg = front::CoreModel::of_page(c.page).config();
                self.cores.push((c.page, Box::new(Lead3::new(cfg))));
                self.cores.len() - 1
            }
        };
        let core = &self.cores[i].1;
        let mut bundles: Vec<(u32, Bundle<B>)> = Vec::with_capacity(c.bundles.len());
        for b in &c.bundles {
            self.bus.set(b);
            bundles.push((b.pc, core.decode_from(&mut self.bus, b.pc)));
        }
        // the core's list is already by address; sort any other so the lookup can search it
        bundles.sort_by_key(|e| e.0);
        crate::dispatch::make_job(c.opts, &c.snap, &bundles, &c.copies, c.last)
    }
}

// ---- the copies --------------------------------------------------------------------------------------------------------

fn put_regs(o: &mut Out<'_>, r: &Regs) {
    for a in r.ac {
        o.u64(a);
    }
    o.u16s(&r.t);
    o.u16s(&r.ar);
    o.0.extend_from_slice(&r.arh);
    o.u16(r.cdp);
    o.u8(r.cdph);
    o.u16(r.dp);
    o.u8(r.dph);
    o.u8(r.mdp05);
    o.u8(r.mdp67);
    o.u16(r.pdp);
    o.u16(r.sp);
    o.u16(r.ssp);
    o.u8(r.sph);
    o.u16s(&r.bk);
    o.u16s(&r.bsa);
    o.u16s(&r.trn);
    o.u16s(&r.brc);
    o.u16(r.brs1);
    for v in r.rsa.iter().chain(&r.rea) {
        o.u32(*v);
    }
    o.u16(r.csr);
    o.u16(r.rptc);
    o.u16s(&r.ier);
    o.u16s(&r.ifr);
    o.u16s(&r.dbier);
    o.u16(r.ivpd);
    o.u16(r.ivph);
    o.u16s(&r.st);
    o.u16(r.xpc);
    o.u16(r.mmr37);
    o.u16(r.mmr5c);
    o.u32(r.pc);
    o.u32(r.reta);
    o.u8(r.cfct);
    o.u16(r.dbstat);
    o.u8(r.loop_ctx);
    o.u8(r.stack as u8);
    o.bool(r.sp_init);
    o.bool(r.ssp_init);
    o.bool(r.idle);
    o.u8(r.intm_window);
    o.bool(r.nmi_pending);
    o.u64(r.lines);
    let f = &r.flow;
    o.bool(f.rpt_new);
    o.u8(f.xcc);
    o.u8(f.loop_back);
    o.u8(f.branch_cat);
    o.bool(f.st3_bit);
    o.u16s(&f.brc_seen);
    o.0.extend_from_slice(&f.brc_age);
    o.bool(f.mpnmc_seen);
    o.u8(f.mpnmc_age);
    o.bool(f.mpnmc_mmr);
    o.u32(f.ibq[0]);
    o.u32(f.ibq[1]);
}

fn get_regs(i: &mut In<'_>) -> Got<Regs> {
    let mut ac = [0u64; 4];
    for a in &mut ac {
        *a = i.u64()?;
    }
    let t = i.u16s::<4>()?;
    let ar = i.u16s::<8>()?;
    let mut arh = [0u8; 8];
    for a in &mut arh {
        *a = i.u8()?;
    }
    let cdp = i.u16()?;
    let cdph = i.u8()?;
    let dp = i.u16()?;
    let dph = i.u8()?;
    let mdp05 = i.u8()?;
    let mdp67 = i.u8()?;
    let pdp = i.u16()?;
    let sp = i.u16()?;
    let ssp = i.u16()?;
    let sph = i.u8()?;
    let bk = i.u16s::<3>()?;
    let bsa = i.u16s::<5>()?;
    let trn = i.u16s::<2>()?;
    let brc = i.u16s::<2>()?;
    let brs1 = i.u16()?;
    let rsa = [i.u32()?, i.u32()?];
    let rea = [i.u32()?, i.u32()?];
    let csr = i.u16()?;
    let rptc = i.u16()?;
    let ier = i.u16s::<2>()?;
    let ifr = i.u16s::<2>()?;
    let dbier = i.u16s::<2>()?;
    let ivpd = i.u16()?;
    let ivph = i.u16()?;
    let st = i.u16s::<4>()?;
    let xpc = i.u16()?;
    let mmr37 = i.u16()?;
    let mmr5c = i.u16()?;
    let pc = i.u32()?;
    let reta = i.u32()?;
    let cfct = i.u8()?;
    let dbstat = i.u16()?;
    let loop_ctx = i.u8()?;
    let stack = match i.u8()? {
        0 => StackMode::DualFast,
        1 => StackMode::DualSlow,
        2 => StackMode::Single32,
        _ => return Err(BAD),
    };
    let sp_init = i.bool()?;
    let ssp_init = i.bool()?;
    let idle = i.bool()?;
    let intm_window = i.u8()?;
    let nmi_pending = i.bool()?;
    let lines = i.u64()?;
    let flow = FlowState {
        rpt_new: i.bool()?,
        xcc: i.u8()?,
        loop_back: i.u8()?,
        branch_cat: i.u8()?,
        st3_bit: i.bool()?,
        brc_seen: i.u16s::<2>()?,
        brc_age: [i.u8()?, i.u8()?],
        mpnmc_seen: i.bool()?,
        mpnmc_age: i.u8()?,
        mpnmc_mmr: i.bool()?,
        ibq: [i.u32()?, i.u32()?],
    };
    Ok(Regs {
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
        stack,
        sp_init,
        ssp_init,
        idle,
        intm_window,
        nmi_pending,
        lines,
        flow,
    })
}

fn put_opts(o: &mut Out<'_>, f: &front::FrontOptions) {
    o.u32(f.max_bundles);
    o.u32(f.segment);
    o.bytes(&f.cost.cycles);
    // the slow pages' flag in bit 0, the fast path's pages past the first in bit 1, the recheck ends checked in the
    // block in bit 2 (the hardware extensions' coprocessor on the bus in bit 3, with the feature `copr`), the far reads
    // in bit 4, the waited ends taken in the block in bit 5, the far writes in bit 6, blocks for runs apart in bit 7
    let rules = (f.bus.bits() & 0x0f) << 4;
    #[cfg(not(feature = "copr"))]
    o.u8(u8::from(f.slow_pages) | (f.pages - 1) << 1 | u8::from(f.link_rechecks) << 2 | rules);
    #[cfg(feature = "copr")]
    o.u8(u8::from(f.slow_pages) | (f.pages - 1) << 1 | u8::from(f.link_rechecks) << 2 | u8::from(f.copr) << 3 | rules);
    // the flags' byte is full: the plain fetches are the I/O byte's bit 7, the ports written beside a far read its bit 6,
    // a conditional repeat's failing pass its bit 5, a far word written beside a far read its bit 4
    o.u8(u8::from(f.bus.has(front::BusRules::PLAIN_FETCH)) << 7
        | u8::from(f.bus.has(front::BusRules::PORT_BESIDE_READ)) << 6
        | u8::from(f.bus.has(front::BusRules::FAILING_PASS)) << 5
        | u8::from(f.bus.has(front::BusRules::WORD_BESIDE_READ)) << 4
        | match f.io {
            IoMode::Never => 0,
            IoMode::FirstBundle => 1,
            IoMode::Any => 2,
        });
    o.u8(match f.unit {
        Unit::Bundles => 0,
        Unit::Cycles => 1,
    });
    o.bool(f.icache);
    o.bool(f.split_guards);
    o.bool(f.resumes);
    o.bool(f.clean);
    o.bool(f.widths);
    // the polled port: u32::MAX for none
    o.u32(f.poll_port.map_or(u32::MAX, u32::from));
}

fn get_opts(i: &mut In<'_>) -> Got<front::FrontOptions> {
    let max_bundles = i.u32()?;
    let segment = i.u32()?;
    let cost = CostModel {
        cycles: i.bytes()?.try_into().map_err(|_| BAD)?,
    };
    let flags = i.u8()?;
    let mut bus = front::BusRules::from_bits(flags >> 4 & 0xF).ok_or(BAD)?;
    #[cfg(not(feature = "copr"))]
    let (slow_pages, pages, link_rechecks) = match flags & !0xF0 {
        b @ 0..=7 => (b & 1 != 0, (b >> 1 & 1) + 1, b & 4 != 0),
        _ => return Err(BAD),
    };
    #[cfg(feature = "copr")]
    let (slow_pages, pages, link_rechecks, copr) = match flags & !0xF0 {
        b @ 0..=15 => (b & 1 != 0, (b >> 1 & 1) + 1, b & 4 != 0, b & 8 != 0),
        _ => return Err(BAD),
    };
    let mode = i.u8()?;
    for (bit, rule) in [
        (0x80, front::BusRules::PLAIN_FETCH),
        (0x40, front::BusRules::PORT_BESIDE_READ),
        (0x20, front::BusRules::FAILING_PASS),
        (0x10, front::BusRules::WORD_BESIDE_READ),
    ] {
        if mode & bit != 0 {
            bus = bus.with(rule);
        }
    }
    let io = match mode & 0x0F {
        0 => IoMode::Never,
        1 => IoMode::FirstBundle,
        2 => IoMode::Any,
        _ => return Err(BAD),
    };
    let unit = match i.u8()? {
        0 => Unit::Bundles,
        1 => Unit::Cycles,
        _ => return Err(BAD),
    };
    Ok(front::FrontOptions {
        max_bundles,
        segment,
        cost,
        slow_pages,
        io,
        unit,
        icache: i.bool()?,
        split_guards: i.bool()?,
        resumes: i.bool()?,
        clean: i.bool()?,
        widths: i.bool()?,
        poll_port: match i.u32()? {
            u32::MAX => None,
            p => Some(u16::try_from(p).map_err(|_| BAD)?),
        },
        pages,
        model: front::CoreModel::LEAD3,
        link_rechecks,
        #[cfg(feature = "copr")]
        copr,
        bus,
    })
}

impl Copied {
    /// Its message for a DSP of geometry `R`, appended to `out`.
    pub fn put<R: Geometry>(&self, out: &mut Vec<u8>) {
        let o = &mut Out(out);
        header::<C55x<R>>(o);
        o.u8(self.page as u8);
        put_opts(o, &self.opts);
        put_regs(o, &self.snap);
        o.list(&self.bundles, |o, b| {
            o.u32(b.pc);
            o.bytes(&b.bytes);
            o.u32(b.fetch_wait);
            o.bool(b.cacheable);
        });
        o.list(&self.copies, |o, (at, bytes)| {
            o.u32(*at);
            o.bytes(bytes);
        });
        o.bool(self.last);
    }

    /// The copies a message holds; the rest of the bytes after it.
    ///
    /// # Errors
    /// [`BAD`] where the bytes are not one.
    pub fn get<R: Geometry>(bytes: &[u8]) -> Got<(Copied, &[u8])> {
        let i = &mut In(bytes);
        check_header::<C55x<R>>(i)?;
        let page = match i.u8()? {
            0 => PageModel::Rev2,
            1 => PageModel::Lead3Mdp,
            _ => return Err(BAD),
        };
        // the options' model is the page's: the message holds it once
        let opts = front::FrontOptions {
            model: front::CoreModel::of_page(page),
            ..get_opts(i)?
        };
        let snap = get_regs(i)?;
        let bundles = i.list(|i| {
            let pc = i.u32()?;
            let b = i.bytes()?;
            if b.len() > FETCH {
                return Err(BAD);
            }
            Ok(BundleCopy {
                pc,
                bytes: b.to_vec(),
                fetch_wait: i.u32()?,
                cacheable: i.bool()?,
            })
        })?;
        let copies = i.list(|i| {
            let at = i.u32()?;
            Ok((at, i.bytes()?.to_vec()))
        })?;
        let last = i.bool()?;
        Ok((
            Copied {
                page,
                opts,
                snap,
                bundles,
                copies,
                last,
            },
            i.0,
        ))
    }
}

// ---- the block ---------------------------------------------------------------------------------------------------------

pub(crate) fn put_key(o: &mut Out<'_>, k: Key) {
    for w in k.words() {
        o.u64(w);
    }
}

pub(crate) fn get_key(i: &mut In<'_>) -> Got<Key> {
    Ok(Key::from_words([i.u64()?, i.u64()?, i.u64()?, i.u64()?, i.u64()?]))
}

fn put_resume(o: &mut Out<'_>, r: &ResumeSite) {
    o.u32(r.pc);
    put_key(o, r.key);
    put_key(o, r.mask);
    put_checks(o, &r.checks);
    put_counts(o, &r.counts);
    o.u32(r.need);
    o.list(&r.fetched, |o, (b, t, l)| {
        o.u8(*b);
        o.u16(*t);
        o.u8(*l);
    });
}

fn get_resume(i: &mut In<'_>) -> Got<ResumeSite> {
    let pc = i.u32()?;
    let key = get_key(i)?;
    let mask = get_key(i)?;
    let checks = get_checks(i, COUNT)?;
    let counts = get_counts(i)?;
    let need = i.u32()?;
    let fetched = i.list(|i| Ok((i.u8()?, i.u16()?, i.u8()?)))?;
    Ok(ResumeSite {
        pc,
        key,
        mask,
        checks,
        counts,
        need,
        fetched,
    })
}

pub(crate) fn put_block(o: &mut Out<'_>, b: &Block) {
    put_code(o, &b.func, &b.exits);
    o.u32(b.pc);
    put_spans(o, &b.span);
    o.u32(b.bundles);
    o.u64(b.instrs);
    o.str(b.end);
    o.list(&b.rows, |o, r| o.u16(*r));
    o.u32(b.need);
    o.bool(b.io);
    put_checks(o, &b.checks);
    o.list(&b.resumes, |o, r| match r {
        Some(r) => {
            o.u8(1);
            put_resume(o, r);
        }
        None => o.u8(0),
    });
    put_checks(o, &b.hints);
    put_key(o, b.mask);
    o.list(&b.exit_keys, |o, (k, m)| {
        put_key(o, *k);
        put_key(o, *m);
    });
}

pub(crate) fn get_block(i: &mut In<'_>, reasons: &mut Reasons) -> Got<Block> {
    let (func, exits) = get_code(i, COUNT)?;
    let pc = i.u32()?;
    let span = get_spans(i)?;
    let bundles = i.u32()?;
    let instrs = i.u64()?;
    let end = reasons.get(core::str::from_utf8(i.bytes()?).map_err(|_| BAD)?);
    let rows = i.list(In::u16)?;
    let need = i.u32()?;
    let io = i.bool()?;
    let checks = get_checks(i, COUNT)?;
    let resumes = i.list(|i| match i.u8()? {
        0 => Ok(None),
        1 => Ok(Some(get_resume(i)?)),
        _ => Err(BAD),
    })?;
    let hints = get_checks(i, COUNT)?;
    let mask = get_key(i)?;
    let exit_keys = i.list(|i| Ok((get_key(i)?, get_key(i)?)))?;
    Ok(Block {
        func,
        exits,
        pc,
        span,
        bundles,
        instrs,
        end,
        rows,
        need,
        io,
        checks,
        resumes,
        hints,
        mask,
        exit_keys,
    })
}

/// The C55x's part of the engine's wire ([`Wire`]).
impl<R: Geometry> Wire for C55x<R> {
    fn put_copied(c: &Copied, out: &mut Vec<u8>) {
        c.put::<R>(out);
    }

    fn get_copied(bytes: &[u8]) -> Got<(Copied, &[u8])> {
        Copied::get::<R>(bytes)
    }

    fn put_block(o: &mut Out<'_>, b: &Block) {
        put_block(o, b);
    }

    fn get_block(i: &mut In<'_>, reasons: &mut Reasons) -> Got<Block> {
        get_block(i, reasons)
    }

    fn same_block(x: &Block, y: &Block) -> bool {
        same_exits(&x.exits, &y.exits)
            && x.func == y.func
            && x.pc == y.pc
            && x.span == y.span
            && x.bundles == y.bundles
            && x.instrs == y.instrs
            && x.end == y.end
            && x.rows == y.rows
            && x.need == y.need
            && x.io == y.io
            && x.checks == y.checks
            && x.resumes == y.resumes
            && x.hints == y.hints
            && x.mask == y.mask
            && x.exit_keys == y.exit_keys
    }
}

impl ngfxe_emu_core::StepCrossing for CopyBus {}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::String;
    use ngfxe_xlat::wire::{get_made, put_made, same};

    /// A register file with every field set to something not zero, for the round trip.
    fn busy_regs() -> Regs {
        let mut r = Regs::zero();
        r.ac = [0xFF_1234_5678, 1, 2, 0x80_0000_0000];
        r.t = [1, 2, 3, 0xFFFF];
        r.ar = [9, 8, 7, 6, 5, 4, 3, 2];
        r.arh = [1, 2, 3, 4, 5, 6, 7, 0x7F];
        r.cdp = 0x1234;
        r.cdph = 3;
        r.dp = 0x4000;
        r.dph = 1;
        r.mdp05 = 2;
        r.mdp67 = 3;
        r.pdp = 0x1FF;
        r.sp = 0x3000;
        r.ssp = 0x3100;
        r.sph = 4;
        r.bk = [16, 32, 64];
        r.bsa = [1, 2, 3, 4, 5];
        r.trn = [0xAAAA, 0x5555];
        r.brc = [10, 20];
        r.brs1 = 30;
        r.rsa = [0x12_3456, 0xFF_FFFF];
        r.rea = [0x12_3460, 0];
        r.csr = 7;
        r.rptc = 99;
        r.ier = [0xF0F0, 0x0F0F];
        r.ifr = [1, 2];
        r.dbier = [3, 4];
        r.ivpd = 0xFFFF;
        r.ivph = 0xFFFE;
        r.st = [0x1800, 0x6900, 0x7000, 0x1C04];
        r.xpc = 5;
        r.mmr37 = 6;
        r.mmr5c = 7;
        r.pc = 0x10_2030;
        r.reta = 0x20_3040;
        r.cfct = 0x81;
        r.dbstat = 0x55;
        r.loop_ctx = 0x83;
        r.stack = StackMode::DualSlow;
        r.sp_init = true;
        r.ssp_init = true;
        r.idle = false;
        r.intm_window = 3;
        r.nmi_pending = true;
        r.lines = 0x8000_0000_0000_0001;
        r.flow = FlowState {
            rpt_new: true,
            xcc: 2,
            loop_back: 1,
            branch_cat: 3,
            st3_bit: true,
            brc_seen: [10, 20],
            brc_age: [5, 255],
            mpnmc_seen: true,
            mpnmc_age: 17,
            mpnmc_mmr: true,
            ibq: [0x100, 0x140],
        };
        r
    }

    #[test]
    fn copies_cross_whole() {
        let c = Copied {
            page: PageModel::Lead3Mdp,
            opts: front::FrontOptions {
                unit: Unit::Cycles,
                io: IoMode::FirstBundle,
                icache: true,
                poll_port: Some(0x821F),
                // every rule, whichever DSP takes it: the round trip carries each one's bit
                bus: front::BusRules::ALL
                    .with(front::BusRules::PRIVATE_RUNS)
                    .with(front::BusRules::PLAIN_FETCH)
                    .with(front::BusRules::PORT_BESIDE_READ)
                    .with(front::BusRules::FAILING_PASS)
                    .with(front::BusRules::WORD_BESIDE_READ),
                ..front::FrontOptions::default()
            },
            snap: busy_regs(),
            bundles: alloc::vec![
                BundleCopy {
                    pc: 0x2000,
                    bytes: alloc::vec![0x20, 0x20, 0x20],
                    fetch_wait: 7,
                    cacheable: true,
                },
                BundleCopy {
                    pc: 0x2001,
                    bytes: Vec::new(),
                    fetch_wait: 0,
                    cacheable: false,
                },
            ],
            copies: alloc::vec![(0x2000, alloc::vec![0x20, 0x20, 0x20, 0x20])],
            last: true,
        };
        let mut out = Vec::new();
        c.put::<crate::frame::Ram64K>(&mut out);
        out.push(0xAB);
        let (back, rest) = Copied::get::<crate::frame::Ram64K>(&out).expect("the copies read back");
        assert_eq!(back, c);
        assert!(back.opts.bus.has(front::BusRules::PRIVATE_RUNS), "runs apart read back");
        assert_eq!(rest, &[0xAB]);
        // the page model's byte carries the core's model
        let rev2 = Copied {
            page: PageModel::Rev2,
            opts: front::FrontOptions {
                model: front::CoreModel::REV2,
                ..c.opts
            },
            ..c
        };
        let mut other = Vec::new();
        rev2.put::<crate::frame::Ram64K>(&mut other);
        let (back, _) = Copied::get::<crate::frame::Ram64K>(&other).expect("the copies read back");
        assert_eq!(back, rev2);
        assert_eq!(other.len() + 1, out.len());
        // every truncation is refused, never misread
        for n in 0..out.len() - 1 {
            assert!(
                Copied::get::<crate::frame::Ram64K>(&out[..n]).is_err(),
                "{n} bytes read as copies"
            );
        }
    }

    /// Every set of the bus rules crosses as it is, so a block made in another worker keeps them.
    #[test]
    fn every_bus_rule_crosses() {
        for bus in (0..=u8::MAX).filter_map(front::BusRules::from_bits) {
            let opts = front::FrontOptions {
                bus,
                ..front::FrontOptions::default()
            };
            let mut bytes = Vec::new();
            put_opts(&mut Out(&mut bytes), &opts);
            assert_eq!(get_opts(&mut In(&bytes)).map(|o| o.bus), Ok(bus));
        }
    }

    /// Copies stamped with another version are refused (version 9's frontend options were one byte longer).
    #[test]
    fn copies_of_the_version_before_are_refused() {
        let c = Copied {
            page: PageModel::Lead3Mdp,
            opts: front::FrontOptions::default(),
            snap: busy_regs(),
            bundles: Vec::new(),
            copies: Vec::new(),
            last: true,
        };
        let mut out = Vec::new();
        c.put::<crate::frame::Ram64K>(&mut out);
        assert!(Copied::get::<crate::frame::Ram64K>(&out).is_ok());
        out[0] = 9;
        assert_eq!(Copied::get::<crate::frame::Ram64K>(&out).map(|_| ()), Err(BAD));
    }

    #[test]
    fn a_making_s_answer_crosses_whole() {
        let mut reasons = Reasons::default();
        for m in [
            Made::Failed("a reason"),
            Made::Failed(front::LOUD),
            Made::More(alloc::vec![1, 0xFF_FFFF, 7]),
            Made::Lost,
        ] {
            let mut out = Vec::new();
            put_made::<C55x>(&m, &mut out);
            let (back, rest) = get_made::<C55x>(&out, &mut reasons).expect("the answer reads back");
            assert!(same::<C55x>(&back, &m), "{m:?} came back {back:?}");
            assert!(rest.is_empty());
        }
        // a reason comes back as the same text at the same address each time
        let a = reasons.get("again");
        let b = reasons.get(&String::from("again"));
        assert!(core::ptr::eq(a, b));
    }
}
