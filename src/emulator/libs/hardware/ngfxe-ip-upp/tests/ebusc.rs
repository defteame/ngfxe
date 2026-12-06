// SPDX-License-Identifier: MPL-2.0

//! EBUSC and LEAD3MMI device tests: the external bus controller and the DSP memory interface driven as the RH-20
//! firmware drives them, with the recorded values, and both state round trips.

mod support;

use ngfxe_device_bench::{Bench, round_trip};
use ngfxe_emu_bus::Device;
use ngfxe_emu_core::{ResetKind, Width};
use ngfxe_ip_upp::ebusc::{self, Ebusc};
use ngfxe_ip_upp::lead3mmi::{self, Lead3Mmi};
use support::bench;

fn setup() -> (Bench, Ebusc, Lead3Mmi) {
    let mut f = bench("ebusc");
    f.pc = 0x0100_0000;
    (f, Ebusc::new(), Lead3Mmi::new())
}

#[test]
fn test_boot_sequence() {
    let (mut f, mut e, _) = setup();
    // Every register is named from Nokia's block map.
    assert_eq!(ebusc::REGS.name_at(ebusc::FCR), Some("EBCFCR"));
    assert_eq!(ebusc::REGS.name_at(ebusc::FWER), Some("EBCFWER"));
    assert_eq!(ebusc::REGS.name_at(ebusc::AESR), Some("EBCAESR"));
    assert_eq!(ebusc::REGS.name_at(ebusc::BSR), Some("EBCBSR"));
    assert_eq!(ebusc::REGS.name_at(ebusc::SPAN), None);

    // hw_init: the probe held, EBCRCR <- 3 (04.08 0x013F1182).
    f.wr16(&mut e, ebusc::RCR, 0x0003);
    assert_eq!(f.rd16(&mut e, ebusc::RCR), 0x0003);

    // hw_conf, 04.08's Samsung 00EC/22F0 row: script 0x016E0EAC.
    f.wr16(&mut e, ebusc::FWER, 0x0100); // enable(0), 0x013F12FE
    f.wr16(&mut e, ebusc::FWER, 0x0200); // enable(1), 0x013F1304
    assert!(
        e.fwe(0) && e.fwe(1),
        "enable(1) must not undo enable(0): the script then commands device 0"
    );
    f.wr16(&mut e, ebusc::FCR, 0xDC01);
    f.wr16(&mut e, ebusc::FWR, 0x2084);
    f.wr16(&mut e, ebusc::RCR, 0x0023);
    f.wr16(&mut e, ebusc::APR, 0x225D);
    f.wr16(&mut e, ebusc::PCR, 0x040F);
    f.wr16(&mut e, ebusc::FWER, 0x200C);
    // The only read of EBCFCR: a read-modify-write that must see the script.
    let fcr = f.rd16(&mut e, ebusc::FCR);
    assert_eq!(fcr, 0xDC01);
    f.wr16(&mut e, ebusc::FCR, fcr | 0x0020);
    assert_eq!(f.rd16(&mut e, ebusc::FCR), 0xDC21);
    f.wr16(&mut e, ebusc::FWER, 0x1000); // after the PLL reprogram
    f.wr16(&mut e, ebusc::FWER, 0x0001); // disable(0)
    f.wr16(&mut e, ebusc::FWER, 0x0002); // disable(1)

    // Accumulated: fields 4/5 ON (0x1000, and 0x200C's bit 13), 0-3 OFF.
    assert!(!e.fwe(0));
    assert!(!e.fwe(2));
    assert!(e.fwe(4));
    assert!(e.fwe(5));
    assert_eq!(f.rd16(&mut e, ebusc::FWER), 0x300F);
    let c = f.cx.fx.counters();
    assert_eq!(c.n_unknown_reads + c.n_unknown_writes, 0);
}

#[test]
fn test_flash_brackets() {
    let (mut f, mut e, _) = setup();
    // [S] ESIM's power-on pair state: fields 0-4 OFF, field 5 ON.
    assert_eq!(f.rd16(&mut e, ebusc::FWER), 0x201F);
    // hw_flash.c: 0x0100 << dev, <command>, 0x0001 << dev, three times.
    for _ in 0..3 {
        f.wr16(&mut e, ebusc::FWER, 0x0100);
        assert!(e.fwe(0));
        f.wr16(&mut e, ebusc::FWER, 0x0001);
        assert!(!e.fwe(0));
    }
    assert_eq!(e.n_fwe_on[0], 3);
    assert_eq!(e.n_fwe_off[0], 3);
    // A write that repeats the current state is not a transition.
    f.wr16(&mut e, ebusc::FWER, 0x0001);
    assert_eq!(e.n_fwe_off[0], 3);
    // Field 5 was never named: untouched throughout.
    assert!(e.fwe(5));
    assert_eq!(e.n_fwe_on[5] + e.n_fwe_off[5], 0);
    // A reset restores the pair state; the counts survive.
    e.reset(ResetKind::PowerOn, &mut f.cx);
    assert_eq!(f.rd16(&mut e, ebusc::FWER), 0x201F);
    assert_eq!(e.n_fwe_on[0], 3);
}

#[test]
fn test_aesr_w1c_and_contracts() {
    let (mut f, mut e, _) = setup();
    // hw_abort_init reads and writes the value back. Nothing is set, so it reads 0 and the write-back clears nothing.
    let s = f.rd16(&mut e, ebusc::AESR);
    assert_eq!(s, 0);
    f.wr16(&mut e, ebusc::AESR, s);
    assert_eq!(f.rd16(&mut e, ebusc::AESR), 0);
    assert_eq!(e.n_aesr_cleared, 0);
    // Write-one-to-clear, not store: a 1 written to a clear bit sets nothing.
    f.wr16(&mut e, ebusc::AESR, 0xFFFF);
    assert_eq!(f.rd16(&mut e, ebusc::AESR), 0);
    let _ = f.lines();

    // L1c: a bit outside the corpus's union warns, and is still stored.
    f.wr16(&mut e, ebusc::APR, 0x225D | 0x8000);
    assert_eq!(f.rd16(&mut e, ebusc::APR), 0xA25D);
    let l1c = f.lines();
    assert_eq!(l1c.len(), 1, "one [L1c] line: {l1c:?}");
    assert!(l1c[0].contains("EBCAPR"), "{l1c:?}");

    // A register no RH-20 build writes: announced once, stored.
    f.wr16(&mut e, ebusc::BSR, 0x0005);
    f.wr16(&mut e, ebusc::BSR, 0x0006);
    assert_eq!(f.rd16(&mut e, ebusc::BSR), 0x0006);
    assert_eq!(e.unknown_written, 1u16 << (ebusc::BSR >> 1));
    let once = f.lines();
    assert_eq!(once.len(), 1, "announced once: {once:?}");
    assert!(once[0].starts_with("EBUSC    EBCBSR (+0x18) <- 0x0005"), "{once:?}");
    // A register the firmware writes is not announced.
    f.wr16(&mut e, ebusc::RCR, 0x0023);
    assert_eq!(e.unknown_written, 1u16 << (ebusc::BSR >> 1));
    assert!(f.lines().is_empty());
    // peek is the read without the accounting.
    let before = e.n_rd[(ebusc::RCR >> 1) as usize];
    assert_eq!(e.peek(ebusc::RCR, Width::W16), Some(0x0023));
    assert_eq!(e.n_rd[(ebusc::RCR >> 1) as usize], before);
}

#[test]
fn test_lead3mmi() {
    let (mut f, _, mut m) = setup();
    // hw_conf_start_dsp, both builds: CR 0, ACR0 2, ACR1 2, ACR2 0, ACR3 0.
    f.wr16(&mut m, lead3mmi::CR, 0);
    f.wr16(&mut m, lead3mmi::ACR0, 2);
    f.wr16(&mut m, lead3mmi::ACR1, 2);
    f.wr16(&mut m, lead3mmi::ACR2, 0);
    f.wr16(&mut m, lead3mmi::ACR3, 0);
    assert_eq!(f.rd16(&mut m, lead3mmi::ACR0), 2);
    assert_eq!(f.rd16(&mut m, lead3mmi::ACR1), 2);
    assert_eq!(f.rd16(&mut m, lead3mmi::ACR3), 0);
    assert_eq!(lead3mmi::REGS.name_at(lead3mmi::ACR3), Some("MMI_ACR3"));

    // MMI_BSR: a status register, read-only, idle.
    f.wr16(&mut m, lead3mmi::BSR, 0x1234);
    assert_eq!(f.rd16(&mut m, lead3mmi::BSR), 0);
    assert_eq!(f.cx.fx.counters().n_ro_writes, 1);

    // +0x00, ESIM's "dummy": a declared hole, loud rather than quiet.
    assert_eq!(f.rd16(&mut m, lead3mmi::DUMMY), 0);
    let c = f.cx.fx.counters();
    assert_eq!(c.n_reserved_access, 1);
    assert_eq!(c.n_unknown_reads + c.n_unknown_writes, 0);
}

/// The boot's programming survives a state round trip into fresh blocks.
#[test]
fn test_state_roundtrip() {
    let (mut f, mut e, mut m) = setup();
    f.wr16(&mut e, ebusc::RCR, 0x0003);
    f.wr16(&mut e, ebusc::FWER, 0x0100);
    f.wr16(&mut e, ebusc::FWER, 0x0200);
    f.wr16(&mut e, ebusc::FCR, 0xDC01);
    f.wr16(&mut e, ebusc::APR, 0x225D);
    f.wr16(&mut m, lead3mmi::ACR0, 2);
    f.wr16(&mut m, lead3mmi::ACR1, 2);
    let mut te = Ebusc::new();
    let mut tm = Lead3Mmi::new();
    round_trip("upp.ebusc", &mut e, &mut te);
    round_trip("upp.lead3mmi", &mut m, &mut tm);
    assert!(te.fwe(0) && te.fwe(1));
    assert_eq!(f.rd16(&mut te, ebusc::FCR), 0xDC01);
    let (a, b) = (f.rd16(&mut te, ebusc::FWER), f.rd16(&mut e, ebusc::FWER));
    assert_eq!(a, b);
    assert_eq!(f.rd16(&mut tm, lead3mmi::ACR1), 2);
}
