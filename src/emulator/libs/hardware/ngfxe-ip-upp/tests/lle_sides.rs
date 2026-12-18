// SPDX-License-Identifier: MPL-2.0

//! The DSP sides of LLE mode, block by block, through the device bracket with either master: the MCU's accesses at the
//! block's byte offset `o` (its data space), the DSP's at the same offset through its I/O space (port `p = o / 2`, the
//! RHEA dual view). HLE mode's blocks have no DSP side and answer a DSP-master access with HLE mode's rows.

mod support;

use ngfxe_device_bench::{Bench, round_trip};
use ngfxe_emu_bus::Device;
use ngfxe_emu_core::{ClockDomain, Effects, ResetKind, Timed, Width};
use ngfxe_ip_upp::accif::{self, Accif};
use ngfxe_ip_upp::cdma::{self, Cdma};
use ngfxe_ip_upp::clock::MASTER_HZ;
use ngfxe_ip_upp::coder::{self, Coder};
use ngfxe_ip_upp::dspmif::{self, DspMif, DspMifConfig, DspMifHook, DspMifLleConfig, DspNets, R1Rule};
use ngfxe_ip_upp::fixture;
use ngfxe_ip_upp::fixture::wiring::DSP;
use ngfxe_ip_upp::lead3mmi::{self, Lead3Mmi};
use ngfxe_ip_upp::lle;
use ngfxe_ip_upp::mdi::sm::{self, MdiSm, MdiSmConfig};
use ngfxe_ip_upp::mfi::{self, Mfi};
use ngfxe_ip_upp::pll::{self, Pll, PllLleConfig};
use ngfxe_ip_upp::rxm::{self, Rxm};
use ngfxe_ip_upp::scu::{self, Scu};
use ngfxe_ip_upp::sti::{self, Sti};
use ngfxe_ip_upp::testif::{self, TestIf};
use ngfxe_mdi as mdi;
use support::bench;

#[derive(Default)]
struct Heard(u32);

impl DspMifHook for Heard {
    fn dspmif_write(&mut self, _: u32, _: u32, _: u8, _: u64, _: &mut Effects) {
        self.0 += 1;
    }
}

fn dspmif(rule: R1Rule) -> DspMif {
    DspMif::with_lle(
        &DspMifConfig { asic_id: 0x1130 },
        &DspMifLleConfig {
            dsp: DSP,
            r1_rule: rule,
        },
    )
}

fn wr_mif(f: &mut Bench, m: &mut DspMif, h: &mut Heard, off: u32, v: u32) {
    f.wr_with(off, 2, v, |a, v, fx| m.write_with(a, v, fx, h));
}

#[test]
fn dspmif_the_start_releases_the_dsp_and_a_reset_holds_it() {
    let (mut f, mut m, mut h) = (bench("lle"), dspmif(R1Rule::Plain), Heard::default());
    assert_eq!(
        m.dsp_nets(),
        Some(DspNets { hold: true, resets: 0 }),
        "held from power-on"
    );
    // the firmware's hw_conf_start_dsp's DSPMIF writes, by the MCU
    wr_mif(&mut f, &mut m, &mut h, dspmif::CTRL2, 0);
    wr_mif(&mut f, &mut m, &mut h, dspmif::CTRL2, 0x50FC);
    assert!(m.dsp_nets().unwrap().hold, "the banks alone release nothing");
    wr_mif(&mut f, &mut m, &mut h, dspmif::CTRL1, u32::from(dspmif::START));
    assert_eq!(
        m.dsp_nets(),
        Some(DspNets { hold: false, resets: 0 }),
        "the start releases the hold"
    );
    assert_eq!(h.0, 0, "LLE mode never calls the DSPMIF hook");
    assert!(m.started() && m.n_starts == 1, "its own record of the start stands");
    // a second start while it runs changes nothing; another value latches and holds nothing
    wr_mif(&mut f, &mut m, &mut h, dspmif::CTRL1, u32::from(dspmif::START));
    wr_mif(&mut f, &mut m, &mut h, dspmif::CTRL1, 0x1234);
    let l = m.lle.as_deref().unwrap();
    assert_eq!((l.releases, l.starts_running, l.r1_other, l.hold), (1, 1, 1, false));
    assert!(
        f.lines().iter().any(|s| s.contains("DSP_DMIfCtrlR1")),
        "the block's L1c warning stands for the MCU's odd value"
    );
    // a UPP reset holds it again with a reset pulse, and the start releases it once more
    Device::reset(&mut m, ResetKind::PowerOn, &mut f.cx);
    assert_eq!(m.dsp_nets(), Some(DspNets { hold: true, resets: 1 }));
    assert!(!m.started());
    wr_mif(&mut f, &mut m, &mut h, dspmif::CTRL1, u32::from(dspmif::START));
    assert_eq!(m.dsp_nets(), Some(DspNets { hold: false, resets: 1 }));
    let mut r = String::new();
    m.report_lle(&mut r).unwrap();
    assert!(
        r.starts_with("dspmif.dsp  DSP released, 2 release(s), 1 reset pulse(s) (0 by a peer)"),
        "{r}"
    );
}

#[test]
fn dspmif_the_dsps_rows_share_the_latches_and_count_apart() {
    let (mut f, mut m, mut h) = (bench("lle"), dspmif(R1Rule::Plain), Heard::default());
    wr_mif(&mut f, &mut m, &mut h, dspmif::CTRL2, 0x50FC);
    wr_mif(&mut f, &mut m, &mut h, dspmif::CTRL1, u32::from(dspmif::START));
    let hle_counts = (m.n_wr, m.n_id_reads, m.n_to_dsp, m.n_to_mcu);
    f.as_dsp(DSP);
    assert_eq!(f.rd16(&mut m, dspmif::UPPID), 0x1130, "the die's id to the DSP too");
    // the reset handler's four R3 writes; init's R2 read-modify-write handing bank 8 over and back
    for v in [0x3A, 0x1A, 0x0A, 0x02] {
        wr_mif(&mut f, &mut m, &mut h, dspmif::CTRL3, v);
    }
    assert_eq!(f.rd16(&mut m, dspmif::CTRL2), 0x50FC);
    wr_mif(&mut f, &mut m, &mut h, dspmif::CTRL2, 0x51FC);
    assert!(m.dsp_owns(8), "the DSP's R2 write gives bank 8 to the DSP");
    wr_mif(&mut f, &mut m, &mut h, dspmif::CTRL2, 0x50FC);
    // the DSP's own R1 write: the rule's store, no net moves
    wr_mif(&mut f, &mut m, &mut h, dspmif::CTRL1, 0x0002);
    assert_eq!(m.reg[1], 0x0002, "the plain rule stores");
    assert!(!m.dsp_nets().unwrap().hold, "the DSP's R1 write holds nothing");
    // its write of the read-only id is refused and counted, as the MCU's
    wr_mif(&mut f, &mut m, &mut h, dspmif::UPPID, 0x5555);
    assert_eq!(f.cx.fx.counters_mut().n_ro_writes, 1);
    let l = m.lle.as_deref().unwrap();
    assert_eq!(l.n_rd, [1, 0, 1, 0]);
    assert_eq!(l.n_wr, [0, 1, 2, 4], "the refused id write is not the DSP's store");
    assert_eq!((l.dsp_to_dsp, l.dsp_to_mcu), (1, 1));
    assert_eq!(
        (m.n_wr, m.n_id_reads, m.n_to_dsp, m.n_to_mcu),
        hle_counts,
        "the block's own counters are the MCU's alone"
    );
    // the MCU reads the DSP's R3 at the same offset: one latch, two masters (o = 2p)
    f.as_mcu();
    assert_eq!(f.rd16(&mut m, dspmif::CTRL3), 0x02);
    assert_eq!(h.0, 0);
}

#[test]
fn dspmif_r1s_write_rule_slot() {
    assert_eq!(R1Rule::Plain.apply(0x0AA9, 0x0002), (0x0002, false));
    // ESIM's paired rule [R]: from its reset value 0x00A9 the start value lands as it is
    assert_eq!(R1Rule::PairedBits.apply(0x00A9, 0x0AA9), (0x0AA9, false));
    assert_eq!(R1Rule::PairedBits.apply(0, 0x0AA9), (0x0AA9, false));
    // a 1 to bit 1 sets it and clears its partner, bit 0; the other pairs are kept
    assert_eq!(R1Rule::PairedBits.apply(0x0AA9, 0x0002), (0x0AAA, false));
    // a pair written 11 is kept and reported
    assert_eq!(R1Rule::PairedBits.apply(0x0AA9, 0x0003), (0x0AA9, true));
    let (mut f, mut m, mut h) = (bench("lle"), dspmif(R1Rule::PairedBits), Heard::default());
    wr_mif(&mut f, &mut m, &mut h, dspmif::CTRL1, u32::from(dspmif::START));
    f.as_dsp(DSP);
    wr_mif(&mut f, &mut m, &mut h, dspmif::CTRL1, 0x0003);
    assert_eq!((m.reg[1], m.lle.as_deref().unwrap().r1_both), (0x0AA9, 1));
    // one register, one rule for both masters: the DSP flips pair 0, the MCU's odd value flips pair 4 and keeps the rest
    wr_mif(&mut f, &mut m, &mut h, dspmif::CTRL1, 0x0002);
    assert_eq!(m.reg[1], 0x0AAA);
    f.as_mcu();
    wr_mif(&mut f, &mut m, &mut h, dspmif::CTRL1, 0x0100);
    assert_eq!(m.reg[1], 0x09AA, "the paired rule for the MCU's write too");
    let (mut f, mut m, mut h) = (bench("lle"), dspmif(R1Rule::Plain), Heard::default());
    wr_mif(&mut f, &mut m, &mut h, dspmif::CTRL1, u32::from(dspmif::START));
    wr_mif(&mut f, &mut m, &mut h, dspmif::CTRL1, 0x0100);
    assert_eq!(m.reg[1], 0x0100, "the block's plain store under the plain rule");
}

#[test]
fn hle_mode_blocks_have_no_dsp_side() {
    // HLE mode's blocks: a DSP-master access meets their rows, the DSPMIF hook runs, nothing is counted apart
    let mut f = bench("hle");
    let mut m = DspMif::new(&DspMifConfig { asic_id: 0x1130 });
    let mut h = Heard::default();
    f.as_dsp(DSP);
    wr_mif(&mut f, &mut m, &mut h, dspmif::CTRL1, u32::from(dspmif::START));
    assert_eq!((m.started(), h.0, m.dsp_nets()), (true, 1, None));
    let mut mmi = Lead3Mmi::new();
    f.wr16(&mut mmi, lead3mmi::ACR1, 2);
    assert_eq!((mmi.n_wr[4], mmi.lle.is_none()), (1, true));
    let mut p = Pll::new(&fixture::wiring::plls(64)[1]).unwrap();
    let _ = f.rd16(&mut p, 0x24);
    assert_eq!(p.dsp_domain(MASTER_HZ), None);
    assert_eq!(f.cx.fx.counters_mut().n_unknown_reads, 1, "the HLE table has no +0x24");
}

#[test]
fn lead3mmi_one_latch_two_masters() {
    let mut f = bench("lle");
    let mut m = Lead3Mmi::with_lle(DSP);
    for (off, v) in [
        (lead3mmi::CR, 0),
        (lead3mmi::ACR0, 2),
        (lead3mmi::ACR1, 2),
        (lead3mmi::ACR2, 0),
        (lead3mmi::ACR3, 0),
    ] {
        f.wr16(&mut m, off, v);
    }
    f.as_dsp(DSP);
    f.wr16(&mut m, lead3mmi::ACR1, 0x0005);
    f.wr16(&mut m, lead3mmi::CR, 0x0001);
    assert_eq!(f.rd16(&mut m, lead3mmi::BSR), 0, "MMI_BSR reads 0 to the DSP");
    f.wr16(&mut m, lead3mmi::BSR, 7);
    assert_eq!(f.cx.fx.counters_mut().n_ro_writes, 1);
    let _ = f.rd16(&mut m, lead3mmi::DUMMY);
    assert_eq!(
        f.cx.fx.counters_mut().n_reserved_access,
        1,
        "the dummy slot is declared reserved"
    );
    f.as_mcu();
    assert_eq!(f.rd16(&mut m, lead3mmi::ACR1), 5, "the MCU reads the DSP's write");
    assert_eq!(m.n_wr, [0, 1, 0, 1, 1, 1, 1], "its counters: the MCU's burst alone");
    let l = m.lle.as_deref().unwrap();
    assert_eq!((l.n_wr, l.n_rd), ([0, 1, 0, 0, 1, 0, 0], [0, 0, 1, 0, 0, 0, 0]));
    let (mut lle, mut hle) = (String::new(), String::new());
    m.report(&mut lle).unwrap();
    Lead3Mmi::new().report(&mut hle).unwrap();
    assert!(lle.ends_with("(DSP-side configuration)\n"), "{lle}");
    assert!(hle.ends_with("(DSP-side configuration; no DSP executes)\n"), "{hle}");
}

fn dsppll() -> Pll {
    Pll::with_lle(
        &fixture::wiring::plls(64)[0],
        &PllLleConfig {
            dsp: DSP,
            ref_hz: 13_000_000,
        },
    )
    .unwrap()
}

#[test]
fn dsppll_the_lock_the_dsp_polls_and_the_rate_at_lock() {
    let mut f = bench("lle");
    let mut p = dsppll();
    assert_eq!(p.dsp_domain(MASTER_HZ), None, "no rate before a rated lock");
    // the MCU programs (10, 0): 13 MHz × 10 = 130 MHz, 18 master ticks a cycle
    f.cx.now = 100;
    f.wr16(&mut p, pll::REG_PLLCR, u32::from(pll::pllcr_encode(10, 0, false)));
    p.tick(164);
    assert!(p.locked);
    assert_eq!(p.dsp_domain(MASTER_HZ), ClockDomain::new(18, 1));
    // the DSP's init: its write, then a poll until LOCK reads 0 and one until it reads 1
    f.as_dsp(DSP);
    f.cx.now = 200;
    f.wr16(&mut p, pll::REG_PLLCR, u32::from(pll::pllcr_encode(9, 0, false)));
    assert_eq!(
        f.rd16(&mut p, pll::REG_PLLCR) & 1,
        0,
        "the first read after its write: unlocked"
    );
    p.tick(263);
    assert_eq!(f.rd16(&mut p, pll::REG_PLLCR) & 1, 0, "still settling");
    p.tick(264);
    assert_eq!(
        f.rd16(&mut p, pll::REG_PLLCR) & 1,
        1,
        "locked after the programmed interval"
    );
    assert_eq!(
        p.dsp_domain(MASTER_HZ),
        ClockDomain::new(20, 1),
        "(9, 0): 117 MHz, 20 ticks"
    );
    let l = p.lle.as_deref().unwrap();
    assert_eq!((l.n_dsp_writes, l.n_dsp_reads, l.n_dsp_unlocked_reads), (1, 3, 2));
    assert_eq!((l.rate_hz(), l.locks_rated, l.locks_unrated), (Some(117_000_000), 2, 0));
    assert_eq!(
        (p.n_pllcr_writes, p.n_pllcr_reads),
        (1, 0),
        "the block's own counters: the MCU's alone"
    );
    // the formula over other fields: (15, 0) 195 MHz, 12 ticks; (9, 1) 58.5 MHz, 40 ticks
    for (mult, div, ticks) in [(15u8, 0u8, 12u64), (9, 1, 40)] {
        f.cx.now = 300;
        f.wr16(&mut p, pll::REG_PLLCR, u32::from(pll::pllcr_encode(mult, div, false)));
        p.tick(364);
        assert_eq!(p.dsp_domain(MASTER_HZ), ClockDomain::new(ticks, 1), "({mult}, {div})");
    }
    // the programmer's idle step (mult 0) locks and sets no rate: the last rated one stands
    f.wr16(&mut p, pll::REG_PLLCR, u32::from(pll::PLLCR_IDLE));
    p.tick(364);
    assert_eq!(p.dsp_domain(MASTER_HZ), ClockDomain::new(40, 1));
    assert_eq!(p.lle.as_deref().unwrap().locks_unrated, 1);
    let mut r = String::new();
    p.report_lle(&mut r).unwrap();
    assert!(r.contains("rate 58500000 Hz"), "{r}");
}

/// The DSP's current clock (the bypass, `Pll::dsp_clock`) is the reference (13 MHz, 180 master ticks a cycle) from
/// reset until the first rated lock, while the PLL settles after either master's write, and after a lock at multiplier
/// 0. While locked at a rated multiplier it is the formula's rate. HLE mode's instance has none.
#[test]
fn dsppll_the_clock_now_is_the_reference_while_unlocked() {
    let mut f = bench("lle");
    let mut p = dsppll();
    let reference = ClockDomain::new(180, 1);
    assert_eq!(p.dsp_clock(MASTER_HZ), reference, "from reset");
    f.cx.now = 100;
    f.wr16(&mut p, pll::REG_PLLCR, u32::from(pll::pllcr_encode(10, 0, false)));
    assert_eq!(p.dsp_clock(MASTER_HZ), reference, "settling");
    p.tick(164);
    assert_eq!(p.dsp_clock(MASTER_HZ), ClockDomain::new(18, 1), "locked at (10, 0)");
    f.as_dsp(DSP);
    f.cx.now = 200;
    f.wr16(&mut p, pll::REG_PLLCR, u32::from(pll::pllcr_encode(15, 0, false)));
    assert_eq!(p.dsp_clock(MASTER_HZ), reference, "the DSP's own write: settling");
    assert_eq!(
        p.dsp_domain(MASTER_HZ),
        ClockDomain::new(18, 1),
        "the last rated lock's rate stands in dsp_domain"
    );
    p.tick(264);
    assert_eq!(p.dsp_clock(MASTER_HZ), ClockDomain::new(12, 1), "locked at (15, 0)");
    f.wr16(&mut p, pll::REG_PLLCR, u32::from(pll::PLLCR_IDLE));
    p.tick(364);
    assert!(p.locked);
    assert_eq!(p.dsp_clock(MASTER_HZ), reference, "locked at multiplier 0");
    let h = Pll::new(&fixture::wiring::plls(64)[0]).unwrap();
    assert_eq!(h.dsp_clock(MASTER_HZ), None, "HLE mode");
}

#[test]
fn mcupll_the_dsps_high_latches() {
    let mut f = bench("lle");
    let mut p = Pll::with_lle(
        &fixture::wiring::plls(64)[1],
        &PllLleConfig {
            dsp: DSP,
            ref_hz: 13_000_000,
        },
    )
    .unwrap();
    f.as_dsp(DSP);
    f.wr16(&mut p, 0x26, 0x00C3);
    assert_eq!(
        f.rd16(&mut p, 0x26),
        0x00C3,
        "MCUPLL +0x26, the DSP's port 0x4813, latches"
    );
    assert_eq!(f.rd16(&mut p, 0x24), 0);
    assert_eq!(f.cx.fx.counters_mut().n_unknown_reads, 0);
    let _ = f.rd16(&mut p, 0x02);
    assert_eq!(f.cx.fx.counters_mut().n_reserved_access, 1, "the holes stay holes");
    f.as_mcu();
    let _ = f.rd16(&mut p, 0x26);
    assert_eq!(
        f.cx.fx.counters_mut().n_unknown_reads,
        1,
        "the MCU's rows are HLE mode's: +0x26 is absent"
    );
}

#[test]
fn the_pll_adds_no_due_time_the_mcu_would_not_see() {
    // the same MCU script on an HLE and an LLE instance names the same due times
    let run = |mut p: Pll| {
        let mut f = bench("h7");
        let mut dues = Vec::new();
        for now in [0u64, 10, 50, 73, 74, 200] {
            f.cx.now = now;
            if now == 10 || now == 200 {
                f.wr16(&mut p, pll::REG_PLLCR, u32::from(pll::pllcr_encode(10, 0, false)));
            }
            p.tick(now);
            dues.push((p.tick_due(), Timed::next_due(&p)));
        }
        dues
    };
    let hle = run(Pll::new(&fixture::wiring::plls(64)[0]).unwrap());
    assert_eq!(hle, run(dsppll()));
}

#[test]
fn sti_the_dsps_trace_and_the_decoders_negative_control() {
    let mut f = bench("lle");
    let mut s = Sti::with_lle(DSP);
    f.as_dsp(DSP);
    assert_eq!(
        f.rd16(&mut s, 0) & 0x0100,
        0x0100,
        "STICR0 bit 8 reads the model's to the DSP too"
    );
    assert_eq!(s.n_sti_reads, 0, "the poll count is the MCU's alone");
    // a well-formed message: an address, three words, closed by the next address; an empty one after it
    f.wr16(&mut s, sti::STIDOAR, 0x0102);
    for w in [1, 2, 3] {
        f.wr16(&mut s, sti::STIDODR, w);
    }
    f.wr16(&mut s, sti::STIDOAR, 0x0200);
    f.wr16(&mut s, sti::STIDOAR, 0x0300);
    f.wr16(&mut s, sti::STIDODR, 9);
    s.flush_trace(&mut f.cx.fx);
    let d = s.decoder().unwrap();
    assert_eq!((d.well_formed, d.empty, d.orphans, d.any()), (2, 1, 0, true));
    let lines = f.lines();
    assert_eq!(
        lines,
        [
            "STI  dsp trace 0x0102 [3] 0001 0002 0003",
            "STI  dsp trace 0x0200: an address with no word (malformed)",
            "STI  dsp trace 0x0300 [1] 0009",
        ]
    );
    // the negative control: a word with no address is malformed, and a long message is kept truncated
    let mut s = Sti::with_lle(DSP);
    f.wr16(&mut s, sti::STIDODR, 0x7777);
    f.wr16(&mut s, sti::STIDOAR, 0x0400);
    for w in 0..20 {
        f.wr16(&mut s, sti::STIDODR, w);
    }
    s.flush_trace(&mut f.cx.fx);
    let d = s.decoder().unwrap();
    assert_eq!((d.orphans, d.well_formed, d.truncated), (1, 1, 1));
    assert!(f.lines()[0].contains("with no address (malformed)"));
    // the list's read-only registers refuse the DSP's writes
    f.wr16(&mut s, 0x10, 0x55);
    assert_eq!((s.store[8], s.lle.as_deref().unwrap().refused), (0, 1));
    // at most STI_PRINTED lines, the rest counted
    let mut s = Sti::with_lle(DSP);
    for k in 0..40 {
        f.wr16(&mut s, sti::STIDOAR, k);
        f.wr16(&mut s, sti::STIDODR, k);
    }
    assert_eq!(f.lines().len() as u64, sti::STI_PRINTED);
    assert_eq!(s.decoder().unwrap().well_formed, 39);
}

#[test]
fn testif_the_dsps_pin_function_writes() {
    let mut f = bench("lle");
    let mut t = TestIf::with_lle(DSP);
    f.as_dsp(DSP);
    f.wr16(&mut t, 0x06, 0x00A5);
    f.wr16(&mut t, 0x00, 0x0001);
    f.as_mcu();
    assert_eq!(
        (f.rd16(&mut t, 0x06), f.rd16(&mut t, 0x00)),
        (0x00A5, 0x0001),
        "one latch, two masters"
    );
    let l = t.lle.as_deref().unwrap();
    assert_eq!((l.n_wr[0], l.n_wr[3], l.n_rd[3]), (1, 1, 0));
    assert_eq!(testif::DSP_REGS.name_at(0x06), Some("TIFPFMSR4"));
}

#[test]
fn accif_the_dsp_side_reports_concurrent_use() {
    let mut f = bench("lle");
    let mut a = Accif::with_lle(&fixture::wiring::accif(26_000_000), DSP);
    f.cx.now = 1000;
    f.wr16(&mut a, accif::FBRSR, 0x000D);
    f.wr16(&mut a, accif::FTXR, 0x4142);
    assert!(a.tx_busy);
    f.as_dsp(DSP);
    let _ = f.rd16(&mut a, accif::FSSR);
    f.wr16(&mut a, accif::FTXR, 0x4344);
    let l = a.lle.as_deref().unwrap();
    assert_eq!((l.tx_by, l.tx_crossed, l.tx_dsp), ([1, 1], 1, true));
    assert_eq!((l.f[0], l.f[2]), ([0, 0, 1, 1], [0, 1, 0, 0]));
    assert_eq!(a.n_tx_writes, 2, "one UART: both words count as the block's TX writes");
    let mut r = String::new();
    a.report_lle(&mut r).unwrap();
    assert!(r.contains("crossed (concurrent use) 1"), "{r}");
}

#[test]
fn the_named_latch_blocks() {
    let mut f = bench("lle");
    // SCU's and MFI's idle flags read set whatever the latch holds (the bare rules for ports 0x8381 and 0x8490)
    let mut s = Scu::new(DSP);
    f.as_dsp(DSP);
    assert_eq!(f.rd16(&mut s, 0x002) & 0x1000, 0x1000);
    f.wr16(&mut s, 0x002, 0x0123);
    assert_eq!(
        (f.rd16(&mut s, 0x002), s.latches.latch("SCUAR")),
        (0x1123, Some(0x0123))
    );
    let mut m = Mfi::new(DSP);
    assert_eq!(f.rd16(&mut m, mfi::SIOAAR), u32::from(mfi::SIOA_IDLE));
    // a read of a write-only register and a write to a read-only one: refused, counted, logged
    let _ = f.rd16(&mut m, 0x03E);
    let mut c = Coder::new(DSP);
    f.wr16(&mut c, 0x004, 0x55);
    assert_eq!(c.latches.latch("CODERBEPR"), Some(0));
    assert_eq!((m.latches.refused, c.latches.refused), (1, 1));
    let lines = f.lines();
    assert!(lines.iter().any(|l| l.contains("MFIFPRAR")) && lines.iter().any(|l| l.contains("CODERBEPR")));
    // an unnamed halfword logs and latches, announced once with its master
    let mut d = Cdma::new(DSP);
    f.wr16(&mut d, 0x300, 0xBEEF);
    f.wr16(&mut d, 0x302, 0x1);
    assert_eq!(f.rd16(&mut d, 0x300), 0xBEEF);
    let lines = f.lines();
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0].starts_with("LATCH  CDMA+0x300 write by the dsp"),
        "{}",
        lines[0]
    );
    assert_eq!(d.latches.unnamed, [0, 1, 0, 2]);
    // named registers by side
    f.wr16(&mut d, 0x110, 0x0F0F);
    f.as_mcu();
    assert_eq!(f.rd16(&mut d, 0x110), 0x0F0F);
    assert_eq!(d.latches.counts("CDMAVITERBIMASKR"), Some([1, 0, 0, 1]));
    // the UPP reset clears the latches, keeps the counts and the idle flags
    Device::reset(&mut s, ResetKind::PowerOn, &mut f.cx);
    assert_eq!(
        (s.latches.latch("SCUAR"), Device::peek(&s, 2, Width::W16)),
        (Some(0), Some(0x1000))
    );
    let mut r = Rxm::new(DSP);
    f.wr16(&mut r, 0x012, 3);
    assert_eq!(r.latches.counts("RXMODEMFDRB"), Some([0, 0, 1, 0]));
    let mut line = String::new();
    d.latches.report(&mut line).unwrap();
    assert!(line.starts_with("CDMA      0x06011000 (DSP port 8800)"), "{line}");
}

/// What a serial unit's far end heard, and the answer it gives a read.
#[derive(Default)]
struct Wire {
    heard: Vec<(u8, u8, u32)>,
    answer: u32,
}

impl scu::RfBusTarget for Wire {
    fn transfer(&mut self, addr: u8, bits: u8, data: u32) -> Option<u32> {
        self.heard.push((addr, bits, data));
        Some(if addr & 1 != 0 { self.answer } else { 0 })
    }
}

impl mfi::DbusTarget for Wire {
    fn transfer(&mut self, addr: u8, bits: u8, data: u32) -> Option<u32> {
        scu::RfBusTarget::transfer(self, addr, bits, data)
    }
}

/// A far end that takes whole 24-bit words: what it heard.
#[derive(Default)]
struct Words(Vec<u32>);

impl scu::RfBusTarget for Words {
    fn transfer(&mut self, addr: u8, bits: u8, data: u32) -> Option<u32> {
        panic!("a frame with an address field: {addr:02X}, {bits} bits, {data:06X}")
    }

    fn takes_words(&self) -> bool {
        true
    }

    fn word(&mut self, word: u32) {
        self.0.push(word);
    }
}

/// A die that takes whole words hears the same 24 bits by each of the three ways RH-64 7.02 sends them: at once through
/// the SCU, at a time through its scheduled slot, and from a radio program.
#[test]
fn a_whole_word_is_the_same_by_all_three_ways() {
    let mut f = bench("lle");
    let mut s = Scu::new(DSP);
    f.as_dsp(DSP);
    // the receive word of ARFCN 62, the gain of the AGC's setting 8, the synthesiser's off word, the receiver's mode
    for w in [0x96_19DCu32, 0xC0_28DA, 0x20_0004, 0x84_0330] {
        let mut heard = Words::default();
        let mut wr = |f: &mut Bench, s: &mut Scu, off: u32, v: u32| {
            f.wr_with(off, 2, v, |a, v, fx| s.write_bus(a, v, fx, &mut heard));
        };
        // 25 bits: the word's first three, a 0, its other 21; then the write that starts it
        wr(&mut f, &mut s, scu::DLR, 24);
        wr(&mut f, &mut s, scu::LDR, w & 0xFFFF);
        wr(&mut f, &mut s, scu::HDR, ((w >> 21) << 6) | ((w >> 16) & 0x1F));
        wr(&mut f, &mut s, scu::AR, 0);
        // another length is no word
        wr(&mut f, &mut s, scu::DLR, 15);
        wr(&mut f, &mut s, scu::AR, 0x0408);
        assert_eq!(heard.0, [w], "at once");

        f.wr16(&mut s, scu::SCLDR, w & 0xFFFF);
        f.wr16(&mut s, scu::SCAR, 0x1E00 | (w >> 16));
        assert_eq!(s.scheduled_word(), Some(w), "at a time");

        let entry = (1 << 31) | (w << 5) | 0x1E;
        assert_eq!(
            mfi::fsm::Op::of_words(entry),
            mfi::fsm::Op::RfWord { word: w },
            "in a program"
        );
    }
    // a slot never written holds no word
    assert_eq!(Scu::new(DSP).scheduled_word(), None);
}

/// The serial units as bus masters (see `ngfxe_ip_upp::scu` and `mfi`): a DSP write of the address register with its
/// start bit sends the frame (the address field, `DLR + 1` bits of `HDR:LDR`), and a read's answer lands in the data
/// registers. The idle flag reads 1 throughout. A write without the start bit, or by the MCU, only latches; with
/// nothing behind the port a read leaves the data as it stands.
#[test]
fn the_serial_units_transfer() {
    let mut f = bench("lle");
    let mut s = Scu::new(DSP);
    let mut w = Wire {
        answer: 0xA000,
        ..Wire::default()
    };
    f.as_dsp(DSP);
    let wr = |f: &mut Bench, s: &mut Scu, w: &mut Wire, off: u32, v: u32| {
        f.wr_with(off, 2, v, |a, v, fx| s.write_bus(a, v, fx, w));
    };
    // a 16-bit write (the synthesiser's shape), a 22-bit one (register 22's), a 16-bit read (the version's)
    wr(&mut f, &mut s, &mut w, scu::DLR, 0x000F);
    wr(&mut f, &mut s, &mut w, scu::LDR, 0x4906);
    wr(&mut f, &mut s, &mut w, scu::AR, 0x0410);
    wr(&mut f, &mut s, &mut w, scu::DLR, 0x0015);
    wr(&mut f, &mut s, &mut w, scu::HDR, 0x000C);
    wr(&mut f, &mut s, &mut w, scu::LDR, 0x5C00);
    wr(&mut f, &mut s, &mut w, scu::AR, 0x042C);
    assert_eq!(f.rd16(&mut s, scu::AR) & 0x1000, 0x1000, "idle at once");
    wr(&mut f, &mut s, &mut w, scu::DLR, 0x000F);
    wr(&mut f, &mut s, &mut w, scu::AR, 0x041D);
    assert_eq!(
        w.heard,
        vec![(0x10, 16, 0x4906), (0x2C, 22, 0x000C_5C00), (0x1D, 16, 0x5C00)],
        "a frame's data is its own bits of HDR:LDR"
    );
    assert_eq!((f.rd16(&mut s, scu::LDR), f.rd16(&mut s, scu::HDR)), (0xA000, 0));
    // no start bit, or the MCU's write: a latch, no frame
    wr(&mut f, &mut s, &mut w, scu::AR, 0x0010);
    f.as_mcu();
    wr(&mut f, &mut s, &mut w, scu::AR, 0x0410);
    assert_eq!(w.heard.len(), 3);
    // Device::write alone latches too
    f.as_dsp(DSP);
    f.wr16(&mut s, scu::AR, 0x0410);
    assert_eq!(w.heard.len(), 3);
    // nothing behind the port: the read's data registers stay as they stand
    f.wr_with(scu::AR, 2, 0x041D, |a, v, fx| s.write_bus(a, v, fx, &mut scu::NoDie));
    assert_eq!(f.rd16(&mut s, scu::LDR), 0xA000);

    // The NHM-7 schedules its divider through SCUSC*. Only the compare clocks the word onto the bus.
    wr(&mut f, &mut s, &mut w, scu::SCHDR, 0xFFFF);
    wr(&mut f, &mut s, &mut w, scu::SCLDR, 0x49C2);
    wr(&mut f, &mut s, &mut w, scu::SCAR, 0x1E48);
    assert_eq!(w.heard.len(), 3);
    s.scheduled_write(&mut w);
    assert_eq!(w.heard.pop(), Some((0x10, 16, 0x49C2)));
    wr(&mut f, &mut s, &mut w, scu::SCAR, 0);
    s.scheduled_write(&mut w);
    assert_eq!(w.heard.len(), 3);

    // SIO-A: an 8-bit write (register 1), a 16-bit write, a 16-bit read
    let mut m = Mfi::new(DSP);
    let mut d = Wire {
        answer: 0x0100,
        ..Wire::default()
    };
    let wm = |f: &mut Bench, m: &mut Mfi, d: &mut Wire, off: u32, v: u32| {
        f.wr_with(off, 2, v, |a, v, fx| m.write_bus(a, v, fx, d));
    };
    wm(&mut f, &mut m, &mut d, mfi::SIOADLR, 0x0007);
    wm(&mut f, &mut m, &mut d, mfi::SIOALDR, 0x0006);
    wm(&mut f, &mut m, &mut d, mfi::SIOAAR, 0x0202);
    wm(&mut f, &mut m, &mut d, mfi::SIOADLR, 0x000F);
    wm(&mut f, &mut m, &mut d, mfi::SIOALDR, 0x0100);
    wm(&mut f, &mut m, &mut d, mfi::SIOAAR, 0x021A);
    wm(&mut f, &mut m, &mut d, mfi::SIOAAR, 0x021B);
    assert_eq!(d.heard, vec![(0x02, 8, 0x06), (0x1A, 16, 0x0100), (0x1B, 16, 0x0100)]);
    assert_eq!(f.rd16(&mut m, mfi::SIOALDR), 0x0100, "the read's answer");
    assert_eq!(f.rd16(&mut m, mfi::SIOAAR) & 0x1000, 0x1000);
    wm(&mut f, &mut m, &mut d, mfi::SIOAAR, 0x001B);
    assert_eq!(d.heard.len(), 3, "no start bit: no frame");
    f.wr_with(mfi::SIOAAR, 2, 0x021B, |a, v, fx| {
        m.write_bus(a, v, fx, &mut mfi::NoTarget)
    });
    assert_eq!(f.rd16(&mut m, mfi::SIOALDR), 0x0100);
}

#[test]
fn the_latch_blocks_are_the_census_by_o_2p() {
    // every block's registers where the DSP's census finds them: port = (MCU byte - 0x06000000) / 2
    let at = |b: &lle::LatchBlock, name: &str| lle::port_of(b.base + u32::from(b.named(name).unwrap().off));
    assert_eq!(at(&coder::BLOCK, "CODERCR"), Some(0x8180));
    assert_eq!(at(&coder::BLOCK, "CODERRCR"), Some(0x8184));
    assert_eq!(at(&scu::BLOCK, "SCUAR"), Some(0x8381));
    assert_eq!(at(&scu::BLOCK, "SCUSCLDR"), Some(0x8388));
    assert_eq!(at(&rxm::BLOCK, "RXMODEMDAR"), Some(0x8300));
    assert_eq!(at(&mfi::BLOCK, "MFISIOAAR"), Some(0x8490));
    assert_eq!(at(&mfi::BLOCK, "MFIRXQOFFR"), Some(0x84AD));
    assert_eq!(at(&cdma::BLOCK, "CDMASRCTRLR"), Some(0x882F));
    assert_eq!(at(&cdma::BLOCK, "CDMACHANCTRLR"), Some(0x8880));
    assert_eq!(at(&cdma::BLOCK, "CDMAMAXSTATER"), Some(0x8886));
    assert_eq!(at(&cdma::BLOCK, "CDMA+0x200"), Some(0x8900));
    for b in [&coder::BLOCK, &scu::BLOCK, &rxm::BLOCK, &mfi::BLOCK, &cdma::BLOCK] {
        let mut last = None;
        for r in b.regs {
            assert!(u32::from(r.off) < b.size && r.off % 2 == 0, "{} {}", b.device, r.name);
            assert!(last < Some(r.off), "{}: offsets in order", b.device);
            last = Some(r.off);
        }
        assert_eq!(lle::mcu_of(b.port()), b.base);
        // the coverage table's rows: one per register, at the rung given, read unless write-only, written unless
        // read-only
        let rows: Vec<_> = b.rows(ngfxe_emu_bus::Rung::L1).collect();
        assert_eq!(rows.len(), b.regs.len(), "{}", b.device);
        for (row, r) in rows.iter().zip(b.regs) {
            assert_eq!(
                (row.off, row.name, row.rung),
                (u32::from(r.off), r.name, ngfxe_emu_bus::Rung::L1)
            );
            assert_eq!(
                (row.read, row.write),
                (r.class != lle::Class::Wo, r.class != lle::Class::Ro),
                "{} {}",
                b.device,
                r.name
            );
        }
    }
    assert_eq!(
        (mfi::REGS.len(), scu::REGS.len(), rxm::REGS.len(), coder::REGS.len()),
        (46, 11, 11, 6)
    );
    // the DSP rows of the two-sided blocks sit where the census has their ports
    assert_eq!(lle::port_of(dspmif::BASE + dspmif::CTRL3), Some(0x5803));
    assert_eq!(lle::port_of(lead3mmi::BASE + lead3mmi::ACR1), Some(0x1004));
    assert_eq!(lle::port_of(pll::DSPPLL_BASE), Some(0x4000));
    assert_eq!(lle::port_of(pll::MCUPLL_BASE + 0x26), Some(0x4813));
    assert_eq!(lle::port_of(sti::STI_BASE + sti::STIDODR), Some(0x6806));
    assert_eq!(lle::port_of(testif::BASE + 0x06), Some(0x7803));
    assert_eq!(lle::port_of(accif::BASE + accif::CCR), Some(0x829E));
    // the bus's window: its 64 K ports and nothing either side, either byte of a port its port
    assert_eq!(
        [0x05FF_FFFF, 0x0600_0000, 0x0600_0001, 0x0601_FFFF, 0x0602_0000].map(lle::port_of),
        [None, Some(0), Some(0), Some(0xFFFF), None]
    );
    assert_eq!(
        [0, 0x8025, 0xFFFF].map(lle::mcu_of),
        [0x0600_0000, 0x0601_004A, 0x0601_FFFE]
    );
    for (off, name) in [
        (0, "DSP_UPPIdR"),
        (2, "DSP_DMIfCtrlR1"),
        (4, "DSP_DMIfCtrlR2"),
        (6, "DSP_DMIfCtrlR3"),
    ] {
        assert_eq!(dspmif::DSP_REGS.name_at(off), Some(name));
    }
    for (off, name) in [
        (0x0A, "STIDOAR"),
        (0x0C, "STIDODR"),
        (0x02, "STITER0"),
        (0x06, "STIDBWR"),
    ] {
        assert_eq!(sti::DSP_STI_REGS.name_at(off), Some(name));
    }
}

#[test]
fn the_m2d_state_machine_raises_v14s_source() {
    let mut f = bench("lle");
    let mut ram = vec![0u8; mdi::STORE_BYTES];
    let head = mdi::M2D_HEAD - mdi::WIN_BASE;
    let tail = mdi::M2D_TAIL - mdi::WIN_BASE;
    let mut sm = MdiSm::new(fixture::wiring::mdi_sm(), &ram);
    sm.look(&ram, &mut f.cx.fx);
    assert_eq!(sm.n_m2d, 0, "nothing posted");
    // the MCU posts a record: its head moves; one raise of 0x428
    mdi::wr16(&mut ram, u32::MAX, head, 5);
    sm.look(&ram, &mut f.cx.fx);
    sm.look(&ram, &mut f.cx.fx);
    f.cx.drain(&mut f.fab);
    assert_eq!(
        f.fab.raises(fixture::wiring::MDI_SM.m2d.0),
        1,
        "an edge per post, not a level"
    );
    // the DSP drains it: its tail moves, nothing is raised; the next post raises again
    mdi::wr16(&mut ram, u32::MAX, tail, 5);
    sm.look(&ram, &mut f.cx.fx);
    mdi::wr16(&mut ram, u32::MAX, head, 9);
    sm.look(&ram, &mut f.cx.fx);
    // hw_mdi_reset zeroes the cursors: the head moves to the tail it now equals, nothing is posted
    mdi::wr16(&mut ram, u32::MAX, head, 0);
    mdi::wr16(&mut ram, u32::MAX, tail, 0);
    sm.look(&ram, &mut f.cx.fx);
    f.cx.drain(&mut f.fab);
    assert_eq!(f.fab.raises(0x428), 2);
    // the d2m twin is off by default; on, it raises 0x427 on the DSP's post
    let d2m_head = mdi::D2M_HEAD - mdi::WIN_BASE;
    mdi::wr16(&mut ram, u32::MAX, d2m_head, 3);
    sm.look(&ram, &mut f.cx.fx);
    let mut on = MdiSm::new(
        MdiSmConfig {
            d2m: true,
            ..fixture::wiring::mdi_sm()
        },
        &[0; mdi::STORE_BYTES],
    );
    on.look(&ram, &mut f.cx.fx);
    f.cx.drain(&mut f.fab);
    assert_eq!((f.fab.raises(0x427), sm.n_d2m, on.n_d2m), (1, 0, 1));
    let mut r = String::new();
    sm.report(&mut r).unwrap();
    assert!(
        r.contains("0x428 (m2d, v14's source) 2 raise(s)") && r.contains("0x427 (d2m) off"),
        "{r}"
    );
}

/// In the later layout the MCU's post moves its m2d head at `+0x5DC`: the machine looks there, not at the first
/// layout's cell, which this layout puts inside the d2m ring.
#[test]
fn the_m2d_state_machine_looks_at_the_layout_s_cursors() {
    let mut f = bench("lle");
    let later = mdi::Layout::RINGS_250_500;
    let mut ram = vec![0u8; later.store_bytes()];
    let mut sm = MdiSm::new(fixture::wiring::mdi_sm().with_layout(later), &ram);
    mdi::wr16(&mut ram, later.mask(), mdi::M2D_HEAD, 5);
    sm.look(&ram, &mut f.cx.fx);
    assert_eq!(sm.n_m2d, 0, "the first layout's m2d head: d2m data here");
    mdi::wr16(&mut ram, later.mask(), later.m2d().head_addr, 5);
    sm.look(&ram, &mut f.cx.fx);
    f.cx.drain(&mut f.fab);
    assert_eq!((sm.n_m2d, f.fab.raises(0x428)), (1, 1));
    // the DSP takes it at its tail, +0x5DE; the next post raises again
    mdi::wr16(&mut ram, later.mask(), later.m2d().tail_addr, 5);
    mdi::wr16(&mut ram, later.mask(), later.m2d().head_addr, 9);
    sm.look(&ram, &mut f.cx.fx);
    assert_eq!(sm.n_m2d, 2);
}

#[test]
fn every_dsp_sides_section_round_trips() {
    let mut f = bench("rt");
    let mut h = Heard::default();
    // each built as LLE mode builds it, driven a little from both sides, saved, loaded into a twin, saved again
    let (mut a, mut b) = (dspmif(R1Rule::PairedBits), dspmif(R1Rule::PairedBits));
    wr_mif(&mut f, &mut a, &mut h, dspmif::CTRL1, u32::from(dspmif::START));
    f.as_dsp(DSP);
    wr_mif(&mut f, &mut a, &mut h, dspmif::CTRL3, 7);
    round_trip(
        dspmif::LLE_SECTION.name,
        a.lle.as_deref_mut().unwrap(),
        b.lle.as_deref_mut().unwrap(),
    );
    let (mut a, mut b) = (Lead3Mmi::with_lle(DSP), Lead3Mmi::with_lle(DSP));
    f.wr16(&mut a, lead3mmi::ACR1, 3);
    round_trip(
        lead3mmi::LLE_SECTION.name,
        a.lle.as_deref_mut().unwrap(),
        b.lle.as_deref_mut().unwrap(),
    );
    let (mut a, mut b) = (dsppll(), dsppll());
    f.wr16(&mut a, pll::REG_PLLCR, u32::from(pll::pllcr_encode(9, 0, false)));
    a.tick(100);
    f.wr16(&mut a, 0x20, 0x44);
    round_trip(
        "upp.pll.DSPPLL.lle",
        a.lle.as_deref_mut().unwrap(),
        b.lle.as_deref_mut().unwrap(),
    );
    let (mut a, mut b) = (Sti::with_lle(DSP), Sti::with_lle(DSP));
    f.wr16(&mut a, sti::STIDOAR, 1);
    f.wr16(&mut a, sti::STIDODR, 2);
    round_trip(
        sti::LLE_SECTION.name,
        a.lle.as_deref_mut().unwrap(),
        b.lle.as_deref_mut().unwrap(),
    );
    let (mut a, mut b) = (TestIf::with_lle(DSP), TestIf::with_lle(DSP));
    f.wr16(&mut a, 2, 1);
    round_trip(
        testif::LLE_SECTION.name,
        a.lle.as_deref_mut().unwrap(),
        b.lle.as_deref_mut().unwrap(),
    );
    let cfg = fixture::wiring::accif(26_000_000);
    let (mut a, mut b) = (Accif::with_lle(&cfg, DSP), Accif::with_lle(&cfg, DSP));
    f.wr16(&mut a, accif::FSCR, 1);
    round_trip(
        accif::LLE_SECTION.name,
        a.lle.as_deref_mut().unwrap(),
        b.lle.as_deref_mut().unwrap(),
    );
    let (mut a, mut b) = (Mfi::new(DSP), Mfi::new(DSP));
    f.wr16(&mut a, 0x28, 0x77);
    f.wr16(&mut a, 0x5C - 2, 0x78);
    round_trip(mfi::SECTION.name, &mut a, &mut b);
    let (mut a, mut b) = (Cdma::new(DSP), Cdma::new(DSP));
    f.wr16(&mut a, 0x400, 1);
    round_trip(cdma::SECTION.name, &mut a, &mut b);
    let ram = [0u8; mdi::STORE_BYTES];
    let (mut a, mut b) = (
        MdiSm::new(fixture::wiring::mdi_sm(), &ram),
        MdiSm::new(fixture::wiring::mdi_sm(), &ram),
    );
    a.n_m2d = 3;
    round_trip(sm::SECTION.name, &mut a, &mut b);
    // a latch block built for another window refuses the section
    let s = ngfxe_emu_state::save(coder::SECTION.name, &mut Coder::new(DSP)).unwrap();
    assert!(ngfxe_emu_state::load(coder::SECTION.name, &mut Scu::new(DSP), &s).is_err());
}
