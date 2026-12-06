// SPDX-License-Identifier: MPL-2.0

//! LLE mode's DSP sides on a bare RHEA bus (`ngfxe_tests::lle`), through the DSP's and the MCU's views.

use ngfxe_tests::lle;

use lle::{BareRig, DspBus};
use ngfxe_cpu_c55x::{BareBus, Config, Lead3, Step};
use ngfxe_emu_core::{Processor, ResetKind};
use ngfxe_ip_lead3::pages::PAGES;
use ngfxe_ip_lead3::rhea;
use ngfxe_ip_upp::{accif, dspmif, lead3mmi, mfi, pll, scu, sti};
use ngfxe_isa_c55x::encode::{encode, row_of};

/// DSP port of an MCU byte on the RHEA bus.
fn port(mcu: u32) -> u16 {
    ngfxe_ip_upp::lle::port_of(mcu).expect("an MCU byte on the RHEA bus")
}

/// The DSP writes `v` at the port of MCU byte `mcu`; the MCU reads it back there.
fn round(rig: &mut BareRig, mcu: u32, v: u16) -> (u16, u16) {
    rig.dsp_write(port(mcu), v, 0x0001_0000);
    let dsp = rig.dsp_read(port(mcu), 0x0001_0000);
    (dsp, rig.mcu_read(mcu))
}

/// The rig's blocks are the node's: each MCU window a row of the node's block table (`ngfxe_node_upp::BLOCKS`), its
/// base and size, under the same name, except RxM's and SCU's, each in the window the table names for the other
/// (`ngfxe_ip_upp::rxm`: where RxM lies is \[S\]).
#[test]
fn the_rig_s_blocks_are_rows_of_the_node_s_table() {
    for &(name, base, size, _) in &lle::BLOCKS {
        let Some(row) = ngfxe_node_upp::BLOCKS.iter().find(|r| r.base == base) else {
            panic!("{name} at 0x{base:08X}: no block of the node's there");
        };
        assert_eq!(size, row.size, "{name} at 0x{base:08X}: its window's size");
        let named = match name {
            "RxM" => "SCU",
            "SCU" => "RxM",
            n => n,
        };
        assert_eq!(row.name, named, "the block at 0x{base:08X}");
    }
}

/// The `o = 2p` test on every LLE table: each register of each DSP side written by the DSP at its port `p` through
/// the DSP's I/O view and read back by the MCU at `0x06000000 + 2p` through the MCU's view (one device, two masters).
/// The rows the two sides do not share are checked on their own terms.
#[test]
fn every_dsp_side_through_both_views() {
    let mut rig = BareRig::new(0x1130);
    let mut n = 0u32;
    let mut same = |rig: &mut BareRig, mcu: u32, v: u16, want: u16| {
        let (dsp, mcu_v) = round(rig, mcu, v);
        assert_eq!((dsp, mcu_v), (want, want), "port {:04X} (MCU 0x{mcu:08X})", port(mcu));
        n += 1;
    };
    // DSPMIF: the id; R1-R3, one latch each, both masters (R1's plain rule; the DSP's write holds nothing)
    assert_eq!(rig.dsp_read(0x5800, 0), 0x1130);
    assert_eq!(rig.mcu_read(dspmif::BASE), 0x1130);
    for off in [dspmif::CTRL1, dspmif::CTRL2, dspmif::CTRL3] {
        same(&mut rig, dspmif::BASE + off, 0x0100 | off as u16, 0x0100 | off as u16);
    }
    // LEAD3MMI: CR and the four access-control latches; BSR reads 0 to both
    for off in [
        lead3mmi::CR,
        lead3mmi::ACR0,
        lead3mmi::ACR1,
        lead3mmi::ACR2,
        lead3mmi::ACR3,
    ] {
        same(&mut rig, lead3mmi::BASE + off, 0x2200 | off as u16, 0x2200 | off as u16);
    }
    assert_eq!(
        (rig.dsp_read(0x1002, 0), rig.mcu_read(lead3mmi::BASE + lead3mmi::BSR)),
        (0, 0)
    );
    // the PLLs: PLLCR written by the DSP reads back with LOCK clear on both sides; FDIVR and FDIVENR; the high latches
    // are the DSP's alone (the MCU's register table has no +0x018..+0x026: its read there is an unknown access)
    for base in [pll::DSPPLL_BASE, pll::MCUPLL_BASE, pll::ACCPLL_BASE] {
        same(&mut rig, base, 0x2511, 0x2510);
        same(&mut rig, base + pll::REG_PLLFDIVR, 0x0033, 0x0033);
        same(&mut rig, base + pll::REG_PLLFDIVENR, 0x0001, 0x0001);
        for off in (pll::LLE_HIGH_BASE..pll::WINDOW_BYTES).step_by(2) {
            let (dsp, mcu) = round(&mut rig, base + off, 0x0E00 | off as u16);
            assert_eq!((dsp, mcu), (0x0E00 | off as u16, 0), "PLL +0x{off:03X}");
        }
    }
    assert_eq!(
        rig.d.pll[1].lle.as_deref().unwrap().high[7],
        0x0E26,
        "MCUPLL +0x026, the DSP's port 4813"
    );
    // STI: the store both sides share; STICR0's bit 8 the model's; the list's read-only registers refuse the DSP
    same(&mut rig, sti::STI_BASE, 0x0001, 0x0101);
    for off in [0x02, 0x04, 0x06, 0x08, 0x0A, 0x0C, 0x14] {
        same(&mut rig, sti::STI_BASE + off, 0x6800 | off as u16, 0x6800 | off as u16);
    }
    for off in [0x0E, 0x10, 0x12] {
        let (dsp, mcu) = round(&mut rig, sti::STI_BASE + off, 0x7777);
        assert_eq!((dsp, mcu), (0, 0), "STI +0x{off:02X} is read-only to the DSP");
    }
    // TESTIF: ten latches
    for off in (0..0x14).step_by(2) {
        same(&mut rig, 0x0600_F000 + off, 0x7800 | off as u16, 0x7800 | off as u16);
    }
    // ACCIF: the F-UART's divisor and control (one UART; its TX and RX have their own tests)
    same(&mut rig, accif::BASE + accif::FBRSR, 0x000D, 0x000D);
    // the named latches: every read-write register of every block, the idle flags set on both sides
    for b in [
        &ngfxe_ip_upp::coder::BLOCK,
        &scu::BLOCK,
        &ngfxe_ip_upp::rxm::BLOCK,
        &mfi::BLOCK,
        &ngfxe_ip_upp::cdma::BLOCK,
    ] {
        for r in b.regs {
            let v = 0x0A00 | r.off;
            // MFIRXSR is the DSP's read port of the RX FIFO (`mfi::MfiRx`): its read takes a word, none queued here,
            // so 0; the MCU reads the latch the DSP's write set
            if b.base == mfi::BASE && u32::from(r.off) == mfi::RXSR {
                let (dsp, mcu) = round(&mut rig, b.base + u32::from(r.off), v);
                assert_eq!((dsp, mcu), (0, v), "MFIRXSR: the DSP's read takes the FIFO's");
                continue;
            }
            // CODERDR is the DSP's data port of the fire-code unit (`coder::CoderUnit`): its read takes a word out,
            // none here, so 0; the MCU reads the latch the DSP's write set
            if b.base == ngfxe_ip_upp::coder::BASE && u32::from(r.off) == ngfxe_ip_upp::coder::DR {
                let (dsp, mcu) = round(&mut rig, b.base + u32::from(r.off), v);
                assert_eq!((dsp, mcu), (0, v), "CODERDR: the DSP's read takes the unit's output");
                continue;
            }
            match r.class {
                ngfxe_ip_upp::lle::Class::Rw => same(&mut rig, b.base + u32::from(r.off), v, v | r.ones),
                ngfxe_ip_upp::lle::Class::Ro => {
                    let (dsp, mcu) = round(&mut rig, b.base + u32::from(r.off), v);
                    assert_eq!((dsp, mcu), (0, 0), "{} is read-only", r.name);
                }
                ngfxe_ip_upp::lle::Class::Wo => {
                    let (_, mcu) = round(&mut rig, b.base + u32::from(r.off), v);
                    assert_eq!(mcu, 0, "{} is write-only", r.name);
                    assert_eq!(rig.d.mfi.latches.latch(r.name), Some(v), "{}", r.name);
                }
            }
        }
    }
    // RHEA: seven named latches
    for off in (0..0x0E).step_by(2) {
        same(&mut rig, rhea::MCU_BASE + off, 0x0F00 | off as u16, 0x0F00 | off as u16);
    }
    assert_eq!(rig.d.rhea.icr(), 0x0F02);
    // the private pages: the DSP's alone (no MCU block maps them)
    for (k, &p) in PAGES.iter().enumerate() {
        rig.dsp_write(p + 3, 0x5000 | k as u16, 0);
        assert_eq!(rig.dsp_read(p + 3, 0), 0x5000 | k as u16);
        assert_eq!(rig.d.pages[k].counts(p + 3), Some([0, 1, 0, 1]));
    }
    // a port no block declares logs and latches (UIF's first port, whose DSP side is the codec interface's)
    rig.dsp_write(0x8200, 0xABCD, 0);
    assert_eq!(rig.dsp_read(0x8200, 0), 0xABCD);
    assert_eq!(rig.loose[&0x8200].writes, 1);
    assert!(n > 100, "{n} registers through both views");
    // one device, two masters: the DSP's accesses were counted on the DSP's side of each block
    assert_eq!(rig.d.dspmif.lle.as_deref().unwrap().n_wr, [0, 1, 1, 1]);
    assert_eq!(rig.d.mmi.lle.as_deref().unwrap().n_wr[4], 1);
    assert_eq!(rig.d.scu.latches.counts("SCUAR"), Some([1, 1, 0, 1]));
    assert!(
        rig.lines().iter().all(|l| !l.starts_with("LATCH")),
        "every register the rig reached is named"
    );
}

/// `MOV #k8, port(#p)` then `B $`, the bytes of a program (SPRU374G's rows through the encoder).
fn write_port_then_park(k: u8, p: u16) -> Vec<u8> {
    let mov = encode(
        row_of("11100110 MMMMMMMM KKKKKKKK").unwrap(),
        &[(b'M', 0x51), (b'K', u32::from(k))],
        false,
        Some(u32::from(p)),
        &[],
    )
    .unwrap();
    let park = encode(row_of("0100101E 0LLLLLLL").unwrap(), &[(b'L', 0x7E)], false, None, &[]).unwrap();
    [mov.bytes(), park.bytes()].concat()
}

/// What a run of the harness ended in.
#[derive(Debug, PartialEq, Eq)]
enum Ran {
    /// The DSPMIF holds the DSP.
    Held,
    /// The budget ran out with the core running.
    Budget,
}

/// The node's agent 1 in miniature: DSPMIF's nets applied before each step (a reset pulse resets the core, the hold
/// keeps it from running), then the step, then the device phase.
fn run(core: &mut Lead3<DspBus>, bus: &mut DspBus, seen: &mut u64, steps: usize) -> Ran {
    for _ in 0..steps {
        let nets = bus.rig.d.dspmif.dsp_nets().unwrap();
        if nets.resets != *seen {
            core.reset(ResetKind::PowerOn);
            *seen = nets.resets;
        }
        if nets.hold {
            return Ran::Held;
        }
        assert_eq!(core.step(bus), Step::Ran, "{:?}", core.stopped());
        let now = core.local();
        bus.rig.settle(now, core);
    }
    Ran::Budget
}

/// The MCU's `hw_conf_start_dsp` around a boot window the harness lays.
fn mcu_start(bus: &mut DspBus, window: &[u8], r2: u16) {
    for (off, v) in [
        (lead3mmi::CR, 0),
        (lead3mmi::ACR0, 2),
        (lead3mmi::ACR1, 2),
        (lead3mmi::ACR2, 0),
        (lead3mmi::ACR3, 0),
    ] {
        bus.rig.mcu_write(lead3mmi::BASE + off, v);
    }
    bus.rig.mcu_write(dspmif::BASE + dspmif::CTRL2, 0);
    bus.mem.load(ngfxe_c55x_kit::dct4::BOOT_WINDOW, window);
    bus.rig.mcu_write(dspmif::BASE + dspmif::CTRL2, r2);
    bus.rig.mcu_write(dspmif::BASE + dspmif::CTRL1, dspmif::START);
}

/// DSPMIF on a bare Lead3: held until the MCU's `DSP_DMIfCtrlR1 ← 0x0AA9`, then running a program from the boot window
/// that writes DSPMIF through its I/O view; held again with a reset pulse by a UPP reset; started once more on
/// `hw_conf_start_dsp`'s second mode, an 8-byte stop stub, which it runs and stays in. The harness applies DSPMIF's
/// nets as the node's agent 1 does (`run`).
#[test]
fn the_start_releases_a_bare_dsp_a_reset_holds_it_and_the_stop_stub_parks_it() {
    let mut mem = BareBus::new();
    mem.map_ram("boot window", ngfxe_c55x_kit::dct4::BOOT_WINDOW, 256);
    mem.map_ram("internal RAM", 0, 0x2_0000);
    let code = 0x00_1000;
    let prog = write_port_then_park(0x42, 0x5803);
    mem.load(code, &prog);
    let park_at = code + prog.len() as u32 - 2;
    let mut bus = DspBus {
        mem,
        // no die: the first layout's MDI (with a die, the bare rig takes the die's own)
        mdi: lle::MdiWords::of(ngfxe_mdi::Layout::RINGS_250_250),
        rig: BareRig::new(0x1130),
        cursor_reads: [0; 4],
    };
    let mut core: Lead3<DspBus> = Lead3::new(Config::lead3());
    let mut seen = 0u64;
    // held from power-on: nothing runs
    assert_eq!(run(&mut core, &mut bus, &mut seen, 100), Ran::Held);
    assert_eq!(core.instret(), 0);
    // the start: a vector table whose reset record points at the program (the firmware's own copies 254 bytes)
    let mut window = vec![0x20u8; 256];
    window[..8].copy_from_slice(&[0x6A, 0x00, 0x10, 0x00, 0x20, 0x20, 0x20, 0x20]);
    mcu_start(&mut bus, &window, 0x50FC);
    assert_eq!(run(&mut core, &mut bus, &mut seen, 50), Ran::Budget);
    assert_eq!(core.regs().pc, park_at, "the DSP ran the program and parked");
    assert_eq!(
        bus.rig.mcu_read(dspmif::BASE + dspmif::CTRL3),
        0x42,
        "its DSPMIF write, seen by the MCU (o = 2p)"
    );
    assert_eq!(bus.rig.d.dspmif.lle.as_deref().unwrap().n_wr[3], 1);
    // a UPP reset: held again, with a reset pulse
    bus.rig.upp_reset();
    let at = core.instret();
    assert_eq!(run(&mut core, &mut bus, &mut seen, 100), Ran::Held);
    assert_eq!((core.instret(), seen), (at, 1), "held: nothing runs after the reset");
    // hw_conf_start_dsp's second mode: an 8-byte stop stub whose reset record points into itself, at a branch to self
    let stub = [0x6A, 0xFF, 0xFF, 0x04, 0x4A, 0x7E, 0x20, 0x20];
    mcu_start(&mut bus, &stub, 0x50FC);
    assert_eq!(run(&mut core, &mut bus, &mut seen, 30), Ran::Budget);
    assert_eq!(core.regs().pc, 0xFF_FF04, "the DSP runs the stub and stays in it");
    assert_eq!(
        bus.rig.mcu_read(dspmif::BASE + dspmif::CTRL3),
        0,
        "the reset cleared R3, and the stub writes nothing"
    );
    let l = bus.rig.d.dspmif.lle.as_deref().unwrap();
    assert_eq!((l.releases, l.resets, l.hold), (2, 1, false));
    assert_eq!(bus.rig.d.dspmif.n_starts, 2, "the count of the MCU's starts");
}
