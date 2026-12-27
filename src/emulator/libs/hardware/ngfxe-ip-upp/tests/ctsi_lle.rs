// SPDX-License-Identifier: MPL-2.0

//! The CTSI's DSP half and LLE mode's table on a two-view fabric shaped as the UPP8M's RHEA bus: the MCU's view places
//! the block at `0x06010000`, the DSP's I/O view at byte `0x10000` (port `0x8000`, `o = 2p`), both onto one `Ctsi`.

use ngfxe_digest::fnv::fnv1a64_of;
use ngfxe_emu_bus::{Bus, DevId, Device, DeviceSet, NoObserver, Region, Slot, Stores, View, kind, widths, words};
use ngfxe_emu_core::{
    Access, AccessAttrs, AccessCtx, AddrSpace, Ctx, Effects, FaultPolicy, MasterId, NetId, Origin, ViewId, Width,
};
use ngfxe_emu_state::{load, save};
use ngfxe_ip_upp::clock;
use ngfxe_ip_upp::ctsi::dsp::{self, DspHalf, Owner, ROWS, Rule};
use ngfxe_ip_upp::ctsi::{self, Ctsi, RegEvents};

/// `HW_M2DSMInt` (id 40, IIDR5 bit 0): the source the MDI's m2d state machine drives on the UPP8M (the node's wiring,
/// `ngfxe_node_upp::wiring::MDI_SM`).
const M2DSM: u32 = 0x428;

const MCU: MasterId = MasterId(0);
const DSP: MasterId = MasterId(2);
const CTSI_MCU: u32 = 0x0601_0000;
const CTSI_PORT: u32 = 0x8000;
const VIEW_MCU: usize = 0;
const VIEW_IO: usize = 1;
/// 32 machine ticks an input edge (the device tests' clock).
const EDGE: u64 = 32;

/// The block behind both views, with who reached it at which offset in which space.
struct Chip {
    ctsi: Ctsi,
    seen: Vec<(MasterId, AddrSpace, u32)>,
    regev: RegEvents,
}

impl DeviceSet for Chip {
    fn read(&mut self, _: DevId, a: &Access, _: &mut Stores, fx: &mut Effects) -> u32 {
        self.seen.push((a.master, a.space, a.off));
        self.ctsi.read_with(a, fx, &mut self.regev)
    }
    fn write(&mut self, _: DevId, a: &Access, v: u32, _: &mut Stores, fx: &mut Effects) {
        self.seen.push((a.master, a.space, a.off));
        self.ctsi.write_with(a, v, fx, &mut self.regev);
    }
    fn raise(&mut self, net: NetId) {
        let _ = self.ctsi.raise_source(u32::from(net.0));
    }
    fn lower(&mut self, net: NetId) {
        self.ctsi.lower_source(u32::from(net.0));
    }
}

struct Fab {
    views: [View; 2],
    stores: Stores,
    chip: Chip,
    ctx: Ctx,
    obs: NoObserver,
    /// The machine tick of the accesses.
    now: u64,
}

impl Fab {
    /// The block in HLE mode (`lle` false: HLE mode's table) or LLE mode, on 32 ticks an edge.
    fn new(lle: bool) -> Fab {
        let stores = Stores::new();
        let mut views = [View::new(ViewId(0)), View::with_space(ViewId(1), AddrSpace::Io)];
        let block = |base| Region {
            widths: widths::W16,
            dev: Some(DevId(0)),
            ..Region::new("CTSI", base, ctsi::SIZE, kind::MMIO)
        };
        views[VIEW_MCU].add(block(CTSI_MCU), &stores).unwrap();
        views[VIEW_IO].add(block(words::byte_of(CTSI_PORT)), &stores).unwrap();
        let mut c = Ctsi::new();
        c.set_clock(32_768 * EDGE, 32_768).unwrap();
        if lle {
            c.attach_dsp_half(DSP);
        }
        let mut ctx = Ctx::new("ctsi-lle");
        ctx.fx.set_fault_policy(FaultPolicy::Zero);
        Fab {
            views,
            stores,
            chip: Chip {
                ctsi: c,
                seen: Vec::new(),
                regev: RegEvents::default(),
            },
            ctx,
            obs: NoObserver,
            now: 0,
        }
    }

    fn bus(&mut self, view: usize) -> Bus<'_, Chip, NoObserver> {
        Bus {
            views: &mut self.views,
            view,
            stores: &mut self.stores,
            devs: &mut self.chip,
            ctx: &mut self.ctx,
            obs: &mut self.obs,
        }
    }

    fn ac(&self, master: MasterId) -> AccessCtx {
        AccessCtx {
            master,
            origin: Origin {
                pc: if master == DSP { 0x01_E368 } else { 0x0135_138A },
                lr: 0,
                mode: 0,
            },
            attrs: AccessAttrs::CPU,
            time: clock::time(self.now),
        }
    }

    fn mcu_rd(&mut self, off: u32) -> u16 {
        let ac = self.ac(MCU);
        self.bus(VIEW_MCU).read16(&ac, CTSI_MCU + off)
    }

    fn mcu_wr(&mut self, off: u32, v: u16) {
        let ac = self.ac(MCU);
        self.bus(VIEW_MCU).write16(&ac, CTSI_MCU + off, v);
    }

    /// The DSP's port `0x8000 + off/2`.
    fn dsp_rd(&mut self, off: u32) -> u16 {
        let ac = self.ac(DSP);
        self.bus(VIEW_IO).read_word(&ac, CTSI_PORT + off / 2)
    }

    fn dsp_wr(&mut self, off: u32, v: u16) {
        let ac = self.ac(DSP);
        self.bus(VIEW_IO).write_word(&ac, CTSI_PORT + off / 2, v);
    }

    /// The block's tick at `now` (the device phase), its raises applied.
    fn tick(&mut self, now: u64) {
        self.now = now;
        let mut ev = RegEvents::default();
        self.chip.ctsi.tick(now, &mut self.ctx.fx, &mut ev);
        self.chip.regev.count += ev.count;
        self.bus(VIEW_MCU).drain();
    }

    fn lines(&mut self) -> Vec<String> {
        let mut out = Vec::new();
        self.ctx.fx.drain_diags(|d| out.push(format!("{d:?}")));
        out
    }
}

/// A table as text: every slot's facts in order (the handlers by presence), FNV-1a-64'd.
fn table_digest(t: &ngfxe_emu_bus::RegTable<Ctsi>) -> u64 {
    let mut s = String::new();
    for (i, slot) in t.slots.iter().enumerate() {
        match slot {
            Slot::Absent => {}
            Slot::Reserved => s.push_str(&format!("{i}:reserved\n")),
            Slot::Reg(r) => s.push_str(&format!(
                "{i}:{:#06x} {} {:?} {:?} {:#x} {} {}\n",
                r.off,
                r.name,
                r.rung,
                r.contract,
                r.legal_mask,
                r.read.is_some(),
                r.write.is_some()
            )),
        }
    }
    fnv1a64_of(format!("{} {}\n{s}", t.name, t.slots.len()).as_bytes())
}

/// `ctsi::REGS` is HLE mode's table (its digest pinned), and a CTSI without the DSP half dispatches through it: the
/// LLE-only registers are unknowns, counted as HLE mode's goldens count them. LLE mode's table digest is pinned too;
/// re-pin it only in a reviewed commit, as for LLE mode's goldens.
#[test]
fn the_hle_table_is_the_recorded_one_and_both_tables_are_pinned() {
    assert_eq!(table_digest(&ctsi::REGS), 0x46B3_58F2_FA48_B705, "HLE mode's table");
    assert_eq!(
        table_digest(&dsp::REGS_LLE),
        0x21BB_67A4_AE78_5C21,
        "LLE mode's table (the timing engine's rows L2 with its handlers)"
    );
    let mut f = Fab::new(false);
    f.mcu_wr(dsp::DSPCCSR1, 0x0008);
    assert_eq!(
        f.mcu_rd(dsp::DSPCCSR1),
        0,
        "absent in HLE mode: the write forgotten, the read 0"
    );
    assert_eq!(f.dsp_rd(dsp::dsp_imsr(4)), 0, "no DSP masks in HLE mode");
    let c = f.ctx.fx.counters_mut();
    assert_eq!(
        (c.n_unknown_writes, c.n_unknown_reads),
        (1, 2),
        "counted as HLE mode counts them"
    );
    assert!(f.chip.ctsi.dsp_half().is_none());
    assert_eq!(f.chip.ctsi.dsp_requests(), [0; ctsi::GROUPS]);
}

/// `o = 2p` over every row of LLE mode's table: the MCU at `0x06010000 + o` and the DSP at port `0x8000 + o/2` reach
/// one block at offset `o`, each in its own space, and by the row's write rule the same register.
#[test]
fn o_equals_2p_over_every_lle_row() {
    for row in &ROWS {
        let off = u32::from(row.off);
        let mut f = Fab::new(true);
        let _ = f.mcu_rd(off);
        let _ = f.dsp_rd(off);
        assert_eq!(
            f.chip.seen,
            [(MCU, AddrSpace::Data, off), (DSP, AddrSpace::Io, off)],
            "{}: one register, two masters",
            row.name
        );
        let what = row.name;
        match row.rule {
            Rule::Latch { bits } => {
                f.mcu_wr(off, 0x5A3C);
                assert_eq!(f.dsp_rd(off), 0x5A3C & bits, "{what}: the MCU's write, read by the DSP");
                f.dsp_wr(off, 0xC3A5);
                assert_eq!(f.mcu_rd(off), 0xC3A5 & bits, "{what}: the DSP's write, read by the MCU");
            }
            Rule::Set => {
                let cr = off + 2;
                let Some(next) = dsp::row_at(cr) else {
                    panic!("{what}: no clear half")
                };
                let Rule::Clear { complement } = next.rule else {
                    panic!("{what}")
                };
                f.dsp_wr(cr, 0xFFFF);
                assert_eq!(f.mcu_rd(off), 0, "{what}: the DSP cleared every bit");
                f.mcu_wr(off, 0x0A05);
                assert_eq!(f.dsp_rd(off), 0x0A05, "{what}: the MCU's set, read by the DSP");
                let want = if complement { !0x0A05 } else { 0x0A05 };
                assert_eq!(f.dsp_rd(cr), want, "{what}: the clear half's read");
                f.dsp_wr(cr, 0x0005);
                assert_eq!(f.mcu_rd(off), 0x0A00, "{what}: the DSP's clear, read by the MCU");
            }
            Rule::Clear { .. } => {} // with its set half
            Rule::W1c => {
                let g = (0..ctsi::GROUPS as u32).find(|&g| ctsi::iidr_off(g) == off).unwrap();
                let id = (0..ctsi::IRQ_AMOUNT).find(|&id| ctsi::src_lookup(id).is_some_and(|x| x.0 == g));
                let (id, bit) = (id.unwrap(), ctsi::src_lookup(id.unwrap()).unwrap().1);
                f.chip.ctsi.raise_source(id).unwrap();
                let (m, d) = (f.mcu_rd(off), f.dsp_rd(off));
                assert!(
                    m == d && m & (1 << bit) != 0,
                    "{what}: one pending word ({m:#06x}, {d:#06x})"
                );
                f.dsp_wr(off, 1 << bit);
                assert_eq!(
                    f.mcu_rd(off) & (1 << bit),
                    0,
                    "{what}: the DSP's acknowledge, seen by the MCU"
                );
            }
            Rule::ReadOnly => assert_eq!(f.mcu_rd(off), f.dsp_rd(off), "{what}: one value"),
            Rule::Command => {}
            // the timing engine's: a counter loads and reads back while no quarter bit passes; a capture reads what
            // the last registered event captured, for both masters, whatever was written
            Rule::Counter => {
                f.mcu_wr(off, 0x0123);
                assert_eq!(f.dsp_rd(off), 0x0123, "{what}: the MCU's load, read by the DSP");
                f.dsp_wr(off, 0x0321);
                assert_eq!(f.mcu_rd(off), 0x0321, "{what}: the DSP's load, read by the MCU");
            }
            Rule::Capture => {
                let before = f.mcu_rd(off);
                f.dsp_wr(off, 0x0055);
                assert_eq!((f.mcu_rd(off), f.dsp_rd(off)), (before, before), "{what}: one capture");
            }
        }
    }
}

/// Both masters on one register: the DSP registers its next event in RET and the MCU reads it; the DSP writes DSPGPTR
/// (uncounted, as by the sleep port) and the MCU reads it; the MCU's DMA routing (`+0x10A`) and the DSP's
/// `CTSISCSBFTCR` are latches either side reads. Every DSP access counts as the DSP's.
#[test]
fn both_masters_reach_one_register() {
    let mut f = Fab::new(true);
    f.dsp_wr(ctsi::RETHR, 0x1234);
    f.dsp_wr(ctsi::RETLR, 0x0005);
    assert_eq!((f.mcu_rd(ctsi::RETHR), f.mcu_rd(ctsi::RETLR)), (0x1234, 0x0005));
    assert_eq!(f.chip.ctsi.ret, 0x1_2345);
    assert_eq!((f.chip.ctsi.n_ret_dsp_writes, f.chip.ctsi.n_ret_mcu_writes), (2, 0));
    f.dsp_wr(ctsi::DSPGPTR, 0x0042);
    assert_eq!(f.mcu_rd(ctsi::DSPGPTR), 0x0042);
    assert_eq!(f.chip.ctsi.n_gptr_mcu_writes, 0, "the DSP's write is not the MCU's");
    f.mcu_wr(ctsi::DSPGPTR, 0xFFFF);
    assert_eq!((f.dsp_rd(ctsi::DSPGPTR), f.chip.ctsi.n_gptr_mcu_writes), (0xFFFF, 1));
    f.mcu_wr(0x10A, 0x8003);
    assert_eq!(f.dsp_rd(0x10A), 0x8003);
    assert_eq!(f.mcu_rd(0x10C), 0x8000, "CTSIMCUDMAIRSR2's reset");
    f.dsp_wr(ctsi::tdma::SCSBFTCR, 0x0100);
    assert_eq!(f.mcu_rd(ctsi::tdma::SCSBFTCR), 0x0100);
    let h = f.chip.ctsi.dsp_half().unwrap();
    assert_eq!((h.n_dsp_reads, h.n_dsp_writes), (2, 4));
}

/// The two-sided clock control (`+0x4A/+0x4C`): the MCU sets its bits 3 (the IrDA clock) and 4 (FBUS's sleep clock);
/// the DSP sets and clears its own and also sets bit 4, as its FBUS handler does. No master's write moves another's
/// bit. The clear half reads the word's complement, and the half records who wrote which bits. `CTSIDSPCC2` and
/// `CTSIRTC` follow the same rule.
#[test]
fn the_two_sided_pairs_keep_each_master_s_bits() {
    let mut f = Fab::new(true);
    assert_eq!(f.mcu_rd(dsp::DSPCCSR1), 0x0001, "the reset word");
    f.mcu_wr(dsp::DSPCCSR1, dsp::DSPCC1_MCU_BITS);
    f.dsp_wr(dsp::DSPCCSR1, 0x0104);
    f.dsp_wr(dsp::DSPCCCR1, 0x0001);
    f.dsp_wr(dsp::DSPCCSR1, 0x0010);
    assert_eq!(f.mcu_rd(dsp::DSPCCSR1), 0x011C);
    f.mcu_wr(dsp::DSPCCCR1, 0x0008);
    assert_eq!(f.dsp_rd(dsp::DSPCCSR1), 0x0114, "the MCU's clear moved its bit 3 alone");
    assert_eq!(f.dsp_rd(dsp::DSPCCCR1), !0x0114);
    let h = f.chip.ctsi.dsp_half().unwrap();
    assert_eq!(h.cc1_by, [0x0018, 0x0115], "who wrote which bits (bit 4 both)");
    for (sr, cr) in [(dsp::DSPCCSR2, dsp::DSPCCCR2), (dsp::RTCSR, dsp::RTCCR)] {
        f.dsp_wr(sr, 0x4000);
        f.mcu_wr(sr, 0x0002);
        f.dsp_wr(cr, 0x4000);
        assert_eq!((f.mcu_rd(sr), f.mcu_rd(cr)), (0x0002, !0x0002), "+0x{sr:03X}");
    }
}

/// One pending latch, two mask sets: with `HW_M2DSMInt` (IIDR5 bit 0) raised, the DSP unmasks it at its IMCR5 and has
/// a request while the MCU's line stays low; the MCU unmasks it at its own and gets its IRQ; the DSP masks it again at
/// IMSR5 and only its request drops; the DSP's acknowledge clears the latch for both.
#[test]
fn per_destination_interrupts() {
    let mut f = Fab::new(true);
    f.chip.ctsi.raise_source(M2DSM).unwrap();
    assert_eq!(f.chip.ctsi.dsp_requests()[4], 0, "masked on both sides at reset");
    f.dsp_wr(dsp::dsp_imcr(4), 0x0001);
    assert_eq!(f.chip.ctsi.dsp_requests()[4], 0x0001);
    assert!(!f.chip.ctsi.irq_active(), "the MCU's masks are its own");
    assert_eq!(
        f.dsp_rd(dsp::dsp_imcr(4)),
        0x0001,
        "the clear half reads the enable mask"
    );
    f.mcu_wr(ctsi::imcr(4), 0x0001);
    assert!(f.chip.ctsi.irq_active());
    assert_eq!(f.chip.ctsi.poll_irq(), M2DSM);
    f.dsp_wr(dsp::dsp_imsr(4), 0x0001);
    assert_eq!(f.chip.ctsi.dsp_requests()[4], 0);
    assert!(f.chip.ctsi.irq_active(), "the DSP's mask does not reach the MCU's line");
    f.dsp_wr(dsp::dsp_imcr(4), 0x0001);
    f.dsp_wr(ctsi::iidr_off(4), 0x0001);
    assert_eq!((f.chip.ctsi.dsp_requests()[4], f.chip.ctsi.irq_active()), (0, false));
    let h = f.chip.ctsi.dsp_half().unwrap();
    assert_eq!(h.ever_unmasked[4], 0x0001);
}

/// The DSP's start clears a group whole; the F-UART's transmit interrupt, waiting there for the MCU, which alone has
/// unmasked it, stays and is the MCU's to clear. A source the MCU hasn't unmasked goes, and so does one both have; the
/// MCU's own write clears every bit it names, the DSP's sources too.
#[test]
fn the_dsp_s_clearing_leaves_what_is_the_mcu_s_alone() {
    /// The F-UART's transmit interrupt (FIQ `0x16`, IIDR2 bit 1).
    const FUART_TX: u32 = 0x016;
    /// What the DSP's start writes to IIDR2 \[C:run\].
    const CLEAR: u16 = 0x0FFF;
    let iidr2 = ctsi::iidr_off(1);
    let mut f = Fab::new(true);

    f.chip.ctsi.raise_source(FUART_TX).unwrap();
    f.dsp_wr(iidr2, CLEAR);
    assert_eq!(f.mcu_rd(iidr2), 0, "nobody has unmasked it");

    f.mcu_wr(ctsi::imcr(1), 0x0002);
    f.chip.ctsi.raise_source(FUART_TX).unwrap();
    f.dsp_wr(iidr2, CLEAR);
    assert_eq!(f.mcu_rd(iidr2), 0x0002, "the MCU's alone");
    assert!(f.chip.ctsi.fiq_active());
    f.mcu_wr(iidr2, 0x0002);
    assert_eq!((f.mcu_rd(iidr2), f.chip.ctsi.fiq_active()), (0, false));

    f.dsp_wr(dsp::dsp_imcr(1), 0x0002);
    f.dsp_wr(dsp::dsp_imsr(1), 0x0002);
    f.chip.ctsi.raise_source(FUART_TX).unwrap();
    f.dsp_wr(iidr2, 0x0002);
    assert_eq!(
        f.mcu_rd(iidr2),
        0,
        "both have unmasked it, the DSP's masked while its handler runs"
    );

    f.dsp_wr(dsp::dsp_imcr(4), 0x0001);
    f.chip.ctsi.raise_source(M2DSM).unwrap();
    f.mcu_wr(ctsi::iidr_off(4), 0xFFFF);
    assert_eq!(f.chip.ctsi.dsp_requests()[4], 0, "the MCU's write clears the DSP's too");
}

/// SCC arriving at RET raises `0x407` for the MCU in both modes, and in LLE mode also `HW_DSPRegEventTimeInt`
/// (`0x41F`, IIDR5 bit 9) for the DSP.
#[test]
fn scc_at_ret_raises_the_dsp_s_twin_in_lle_mode_only() {
    for lle in [false, true] {
        let mut f = Fab::new(lle);
        let mut fx = Effects::new(FaultPolicy::Zero);
        let _ = f.chip.ctsi.dsp_write_ret(0, &mut fx, 5);
        f.tick(5 * EDGE);
        let c = &f.chip.ctsi;
        assert_eq!((c.n_regev, c.pending[2] & 0x0100), (1, 0x0100), "lle {lle}: 0x407");
        assert_eq!(c.pending[4] & 0x0200 != 0, lle, "lle {lle}: 0x41F");
        assert_eq!(ctsi::src_lookup(dsp::IRQ_DSP_REG_EVENT), Some((4, 9)));
    }
}

/// The sleep-port back door as accesses: the DSP's writes of RET through its view leave the sleep controller as the
/// private call does, and its SCC reads return the private read's value: the same arrival at the same edge, delivered
/// to the same port.
#[test]
fn the_back_door_as_register_accesses_equals_the_private_calls() {
    let mut private = Fab::new(true);
    let mut access = Fab::new(true);
    for f in [&mut private, &mut access] {
        f.tick(1000 * EDGE + 7);
    }
    let ret = 0x0_1402;
    let mut fx = Effects::new(FaultPolicy::Zero);
    let ev = private.chip.ctsi.dsp_write_ret(1000 * EDGE + 7, &mut fx, ret);
    access.now = 1000 * EDGE + 7;
    access.dsp_wr(ctsi::RETHR, (ret >> 4) as u16);
    access.dsp_wr(ctsi::RETLR, (ret & 0xF) as u16);
    assert_eq!((ev.count, access.chip.regev.count), (0, 0));
    assert_eq!(private.chip.ctsi.ret, access.chip.ctsi.ret);
    let t = 0x0_1402 * EDGE + 3;
    let (scc, ev) = private.chip.ctsi.dsp_read_scc(t, &mut fx);
    access.now = t;
    let hr = access.dsp_rd(ctsi::SCCHR);
    let lr = access.dsp_rd(ctsi::SCCLR);
    assert_eq!(scc, (u32::from(hr) << 4) | u32::from(lr), "one SCC");
    assert_eq!((ev.count, access.chip.regev.count), (1, 1), "one arrival, to the port");
    assert_eq!(access.chip.ctsi.n_regev, 1);
}

/// The DSP half adds a due time only through its timing engine, and only while a compare can match. With the same MCU
/// traffic, and the DSP writing every latch the engine does not use and disarming every compare (a frame's limit,
/// every compare past it, as the DSP's timing initialisation does), the block's due stays where HLE mode's block has
/// it. One armed compare moves it to that compare's edge.
#[test]
fn the_dsp_half_adds_a_due_time_only_through_its_engine() {
    let mut hle = Fab::new(false);
    let mut lle = Fab::new(true);
    for f in [&mut hle, &mut lle] {
        f.mcu_wr(ctsi::MTPLR, ctsi::PRESCALER_9F);
        f.mcu_wr(ctsi::MTITR, 0x0003);
        f.mcu_wr(0x030, 0x0800); // CTSIMCUCCSR1 bit 11: the call timer runs
    }
    for row in ROWS
        .iter()
        .filter(|r| r.reset.is_some() && matches!(r.rule, Rule::Latch { .. }) && !ctsi::tdma::owns(u32::from(r.off)))
    {
        lle.dsp_wr(u32::from(row.off), 0x0010);
    }
    let frame = 5_000u16; // 45.002: 1,250 bits, 5,000 quarter bits
    lle.dsp_wr(ctsi::tdma::FTCLR, frame - 1);
    for c in &ctsi::tdma::CHANNELS {
        lle.dsp_wr(u32::from(c.off), 0xFFFF);
    }
    for k in 0..400u64 {
        let now = k * 997;
        hle.tick(now);
        lle.tick(now);
        assert_eq!(hle.chip.ctsi.tick_due(), lle.chip.ctsi.tick_due(), "at {now}");
    }
    lle.dsp_wr(ctsi::tdma::gpftcitr(1), 0x0100);
    let h = lle.chip.ctsi.dsp_half().unwrap();
    let edge = h.tdma.due(&h.latch);
    assert!(edge < u64::MAX, "an armed compare is due");
    let mut now = lle.now;
    while now < edge {
        now = lle.chip.ctsi.tick_due().min(edge);
        lle.tick(now);
        let pending = lle.chip.ctsi.pending[6] & 0x0002 != 0;
        assert_eq!(pending, now == edge, "HW_GenFTCInt1 at its edge only ({now})");
    }
    assert!(hle.chip.ctsi.dsp_half().is_none());
}

/// The DSP half is its own section: `upp.ctsi` saves the same bytes with it attached, and `upp.ctsi.dsp` round-trips.
#[test]
fn the_dsp_half_is_its_own_section() {
    let mut hle = Fab::new(false);
    let mut lle = Fab::new(true);
    for f in [&mut hle, &mut lle] {
        f.mcu_wr(ctsi::imcr(2), 0x0480);
        f.mcu_wr(ctsi::MTPLR, ctsi::PRESCALER_9F);
        f.chip.ctsi.raise_source(0x405).unwrap();
        f.tick(12_345);
    }
    lle.dsp_wr(dsp::dsp_imcr(4), 0x0003);
    lle.dsp_wr(0x0C4, 0x1234);
    let a = save(ctsi::SECTION.name, &mut hle.chip.ctsi).unwrap();
    let b = save(ctsi::SECTION.name, &mut lle.chip.ctsi).unwrap();
    assert_eq!(a, b, "upp.ctsi does not see the DSP half");
    let h = lle.chip.ctsi.dsp_half_mut().unwrap();
    let bytes = save(dsp::SECTION.name, h).unwrap();
    assert_eq!(bytes.len(), 603, "the section's size (the crate's README)");
    let mut back = DspHalf::new(DSP);
    load(dsp::SECTION.name, &mut back, &bytes).unwrap();
    assert_eq!(&back, &*h);
    assert_eq!(back.latch[0x0C4 >> 1], 0x1234);
}

/// An access to the other side's register is legal, counted and announced once per register (the DSP writing the
/// MCU's mask twice gives one line); the report lines show the counts.
#[test]
fn a_foreign_access_is_counted_and_announced_once() {
    let mut f = Fab::new(true);
    assert_eq!(dsp::row_at(ctsi::imsr(0)).unwrap().owner, Owner::Mcu);
    f.dsp_wr(ctsi::imsr(0), 0x0001);
    f.dsp_wr(ctsi::imsr(0), 0x0001);
    f.mcu_wr(0x0C2, 0x0001); // CTSIGPFTCITR0: the DSP's
    let lines = f.lines();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(
        lines[0].contains("CTSIMCUIMSR1 written by the DSP (master 2)"),
        "{}",
        lines[0]
    );
    assert!(lines[1].contains("CTSIGPFTCITR0 written by the MCU"), "{}", lines[1]);
    assert_eq!(f.chip.ctsi.dsp_half().unwrap().n_foreign, 3);
    let mut r = String::new();
    f.chip.ctsi.report_lle(&mut r).unwrap();
    assert!(
        r.starts_with("ctsi.dsp: masks FFFF FFFF FFFF FFFF FFFF FFFF FFFF  requests 0000"),
        "{r}"
    );
    assert!(r.contains("foreign=3"), "{r}");
    let mut none = String::new();
    Fab::new(false).chip.ctsi.report_lle(&mut none).unwrap();
    assert!(none.is_empty(), "HLE mode prints nothing more");
}

/// The debugger's peek reads the DSP half's registers in LLE mode and nothing new in HLE mode; a UPP reset keeps the
/// half and resets it.
#[test]
fn peek_and_reset() {
    let mut f = Fab::new(true);
    f.dsp_wr(dsp::DSPCCSR1, 0x0010);
    f.dsp_wr(0x0E6, 0x0271);
    let c = &f.chip.ctsi;
    assert_eq!(Device::peek(c, dsp::DSPCCSR1, Width::W16), Some(0x0011));
    assert_eq!(Device::peek(c, dsp::DSPCCCR1, Width::W16), Some(u32::from(!0x0011u16)));
    assert_eq!(Device::peek(c, 0x0E6, Width::W16), Some(0x0271));
    assert_eq!(Device::peek(&Fab::new(false).chip.ctsi, 0x0E6, Width::W16), Some(0));
    f.chip.ctsi.reset_at(0);
    let h = f.chip.ctsi.dsp_half().unwrap();
    assert_eq!((h.cc1, h.latch[0x0E6 >> 1], h.n_dsp_writes), (0x0001, 0xFFFF, 0));
}

impl Fab {
    /// A tick at `now` as a node that skips the ticks between the block's acting ones makes it: the edges left taken
    /// first ([`Ctsi::settle`]).
    fn settled_tick(&mut self, now: u64) {
        let mut ev = RegEvents::default();
        self.chip.ctsi.settle(now, &mut self.ctx.fx, &mut ev);
        self.chip.regev.count += ev.count;
        self.tick(now);
    }

    /// The block's sections as a save holds them, after the edges by `now` a skipping node left ([`Ctsi::settle`]).
    fn saved(&mut self, now: u64) -> (Vec<u8>, Vec<u8>) {
        let mut ev = RegEvents::default();
        self.chip.ctsi.settle(now, &mut self.ctx.fx, &mut ev);
        self.chip.regev.count += ev.count;
        self.bus(VIEW_MCU).drain();
        let a = save(ctsi::SECTION.name, &mut self.chip.ctsi).unwrap();
        let b = self
            .chip
            .ctsi
            .dsp_half_mut()
            .map(|h| save(dsp::SECTION.name, h).unwrap())
            .unwrap_or_default();
        (a, b)
    }
}

/// The MCU timer (an increment every 3 input edges, its match 7 increments on), the call timer, the registered event
/// 50 edges on, and in LLE mode the timing engine's frame and one compare: the dues of every kind.
fn busy(f: &mut Fab, lle: bool) {
    f.mcu_wr(ctsi::MTPLR, 2);
    f.mcu_wr(ctsi::MTITR, 7);
    f.mcu_wr(0x030, 0x0800); // CTSIMCUCCSR1 bit 11: the call timer runs
    f.mcu_wr(ctsi::RETHR, 50 >> 4);
    f.mcu_wr(ctsi::RETLR, 50 & 0xF);
    if lle {
        f.dsp_wr(ctsi::tdma::FTCLR, 4_999);
        f.dsp_wr(ctsi::tdma::gpftcitr(1), 0x0100);
    }
}

/// A node that ticks the block only at its acting ticks ([`Ctsi::acting_due`]), taking the input edges between as their
/// own ticks would have ([`Ctsi::settle`]) before each tick and each save, saves at every point the bytes of a block
/// ticked at every due ([`Ctsi::tick_due`]): in HLE and LLE mode, the MCU timer's matches, the sleep clock's arrivals and
/// loads, the call timer and the timing engine's events among them. And the edges it passes over are most of them.
#[test]
fn a_block_ticked_at_its_acting_ticks_saves_as_one_ticked_at_every_edge() {
    for lle in [false, true] {
        let mut every = Fab::new(lle);
        let mut acting = Fab::new(lle);
        busy(&mut every, lle);
        busy(&mut acting, lle);
        let (mut ticks, mut skipping) = (0u64, 0u64);
        for k in 1..400u64 {
            // a save's point, between edges and on them
            let at = k * 1_013 + (k % 7) * 5;
            loop {
                let d = every.chip.ctsi.tick_due();
                if d > at {
                    break;
                }
                every.tick(d);
                ticks += 1;
            }
            loop {
                let d = acting.chip.ctsi.acting_due();
                if d > at {
                    break;
                }
                acting.settled_tick(d);
                skipping += 1;
            }
            assert_eq!(every.saved(at), acting.saved(at), "LLE mode {lle}: the saves at {at}");
            assert_eq!(
                every.chip.ctsi.pending, acting.chip.ctsi.pending,
                "LLE mode {lle}: at {at}"
            );
            // now and then, as a firmware does, the match and the registered event set again a little ahead, both
            // blocks written at the same tick
            if k % 40 == 0 {
                for f in [&mut every, &mut acting] {
                    f.now = at;
                    let (mtcr, scc) = (f.chip.ctsi.timer_peek(at).1, f.chip.ctsi.scc_peek(at));
                    let ret = (scc + 40) & ctsi::SCC_MASK;
                    f.mcu_wr(ctsi::MTITR, mtcr.wrapping_add(5));
                    f.mcu_wr(ctsi::RETHR, (ret >> 4) as u16);
                    f.mcu_wr(ctsi::RETLR, (ret & 0xF) as u16);
                }
            }
        }
        let c = &acting.chip.ctsi;
        assert!(
            c.n_match > 2 && c.n_regev > 2,
            "LLE mode {lle}: matches {}, arrivals {}",
            c.n_match,
            c.n_regev
        );
        assert!(skipping * 4 < ticks, "LLE mode {lle}: {skipping} ticks against {ticks}");
    }
}

/// A read of a timing register is known quiet beforehand from the timing engine's start on, while the block acts on
/// nothing by the read nor before the window's end, by either due ([`Ctsi::read_quiet_until`]): made at the last such
/// tick it leaves the outputs and the due as they were.
#[test]
fn a_timing_read_is_known_quiet_up_to_the_block_s_next_act() {
    let known = |f: &Fab, now, end| [false, true].map(|acting| f.chip.ctsi.read_quiet_until(acting, now, end));
    let mut f = Fab::new(true);
    assert_eq!(known(&f, 0, 1), [None; 2], "the first access starts the engine");
    f.mcu_wr(ctsi::MTPLR, 2);
    f.mcu_wr(ctsi::MTITR, 7);
    let _ = f.dsp_rd(ctsi::tdma::FTC);
    let dues = [f.chip.ctsi.tick_due(), f.chip.ctsi.acting_due()];
    assert!(dues[0] < dues[1], "an input edge comes before the timer's match");
    assert_eq!(known(&f, dues[0] - 1, dues[0]), dues.map(Some));
    assert_eq!(known(&f, dues[0], dues[0]), [None, Some(dues[1])], "at its due");
    assert_eq!(
        known(&f, dues[0] - 1, dues[0] + 1),
        [None, Some(dues[1])],
        "a window past its due"
    );
    assert_eq!(known(&f, dues[1] - 1, dues[1]), [None, Some(dues[1])]);
    assert_eq!(known(&f, dues[1], dues[1]), [None; 2]);
    assert_eq!(known(&f, dues[1] - 1, dues[1] + 1), [None; 2]);
    let was = f.chip.ctsi.outputs();
    f.now = dues[1] - 1;
    let _ = f.dsp_rd(ctsi::tdma::FTC);
    assert!(f.chip.ctsi.outputs() == was && f.chip.ctsi.acting_due() == dues[1]);
    let h = Fab::new(false);
    assert_eq!(known(&h, 0, 1), [None; 2], "no engine in HLE mode");
}

/// Settled across the MCU timer's match, the block raises it once, as the tick at its edge does, and saves the same
/// bytes; the match's edge is the next acting tick before it.
#[test]
fn a_settle_across_the_timer_s_match_raises_it_once() {
    let mut every = Fab::new(true);
    let mut once = Fab::new(true);
    for f in [&mut every, &mut once] {
        f.mcu_wr(ctsi::MTPLR, 2);
        f.mcu_wr(ctsi::MTITR, 7);
    }
    let due = once.chip.ctsi.acting_due();
    let mut n = 0;
    while every.chip.ctsi.n_match == 0 {
        let d = every.chip.ctsi.tick_due();
        every.tick(d);
        n += 1;
    }
    assert_eq!(every.now, due, "the match's edge is the acting tick ({n} edges)");
    let at = due + 3 * EDGE + 5;
    loop {
        let d = every.chip.ctsi.tick_due();
        if d > at {
            break;
        }
        every.tick(d);
    }
    once.now = at;
    assert_eq!(every.saved(at), once.saved(at));
    assert_eq!(
        (once.chip.ctsi.n_match, once.chip.ctsi.pending),
        (1, every.chip.ctsi.pending)
    );
}
