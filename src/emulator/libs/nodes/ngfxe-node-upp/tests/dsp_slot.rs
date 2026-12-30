// SPDX-License-Identifier: MPL-2.0

//! The node's DSP slot (what sits behind the MDI, chosen at build), its masters, a gated agent 1 and the device-phase
//! counter.

mod support;

use ngfxe_digest::fnv::{FNV1A64_OFFSET, fnv1a64};
use ngfxe_emu_core::{AgentId, DspImpl, MasterId, Node, StepNode, Time};
use ngfxe_mdi::Transcript;
use ngfxe_node_upp::config::{DspSetup, UppOptions};
use ngfxe_node_upp::fabric::By;
use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_node_upp::masters;
use support::{facts, lay, node_from, reset_cpu, sections_of, step, words};

fn with(dsp: DspSetup) -> UppOptions {
    UppOptions {
        dsp,
        ..UppOptions::default()
    }
}

fn names(n: &ngfxe_node_upp::UppNode) -> Vec<(String, u32)> {
    n.sections().iter().map(|d| (d.name.to_string(), d.version)).collect()
}

/// The slot holds the HLE by default, its `dsp` section (v10) between `mdi` and `net`. Null and replay drop that
/// section and leave the rest unchanged.
#[test]
fn the_slot_holds_the_hle_by_default_and_each_mode_registers_its_own_sections() {
    let bf = facts("rh20-0901");
    let hle = node_from(&bf, &UppOptions::default(), 0x0100_0100);
    assert_eq!(hle.fab().devs().dsp().kind(), DspImpl::Hle);
    let h = names(&hle);
    let at = h.iter().position(|s| s.0 == "dsp").expect("the HLE's section");
    assert_eq!(h[at], (String::from("dsp"), 10));
    assert_eq!((h[at - 1].0.as_str(), h[at + 1].0.as_str()), ("mdi", "net"));
    for (setup, kind) in [
        (DspSetup::Null, DspImpl::Null),
        (DspSetup::Replay(Transcript::default()), DspImpl::Replay),
    ] {
        let n = node_from(&bf, &with(setup), 0x0100_0100);
        assert_eq!(n.fab().devs().dsp().kind(), kind);
        let mut want = h.clone();
        want.remove(at);
        assert_eq!(names(&n), want, "{kind:?}: the HLE's section alone goes");
        assert!(n.fab().devs().dsp().hle().is_none());
    }
}

/// With nothing behind the MDI the start write gets no answer, the device phases run (the slot is never due), and the
/// report names the empty slot.
#[test]
fn a_null_slot_answers_nothing() {
    let bf = facts("rh20-0901");
    let mut n = node_from(&bf, &with(DspSetup::Null), 0x0100_0100);
    let f = n.fab_mut();
    f.write(By::Runner(0), 2, 0x0600_B004, 0x50FC);
    f.write(By::Runner(0), 2, 0x0600_B002, 0x0AA9); // DSP_DMIfCtrlR1: the start
    assert!(f.devs().dspmif().started());
    for k in 1..=50u64 {
        let _ = n.run_agent(AgentId(0), Time(k * 90));
        n.device_phase(Time(k * 90));
    }
    let mut report = String::new();
    n.write_dsp_report(&mut report).unwrap();
    assert_eq!(report, "dsp       nothing behind the MDI (--dsp null)\n");
}

/// The node's masters: the MCU, BRAIN's DMA and the DSP agent (`cdsp`), which a gated agent 1 carries in HLE mode too.
#[test]
fn the_node_names_its_masters() {
    assert_eq!(masters::TABLE.map(|m| m.0), [MasterId(0), MasterId(1), MasterId(2)]);
    assert_eq!(masters::name(masters::DSP), "cdsp");
    assert_eq!(masters::name(MasterId::HARNESS), "?");
    let bf = facts("rh20-0901");
    let o = UppOptions {
        null_dsp_agent: true,
        ..UppOptions::default()
    };
    let n = node_from(&bf, &o, 0x0100_0100);
    let a = n.agents();
    assert_eq!(a.len(), 2);
    assert_eq!((a[0].master, a[1].master), (masters::MCU, masters::DSP));
    assert!(!a[1].gate().is_open(), "held for good until the slot runs one");
}

/// A gated agent 1 stands at the node's time, where a release would start it. The device-phase counter counts only
/// phases that did work: the first (the quiet window starts at 0) and those after an access.
#[test]
fn a_gated_agent_1_stands_at_the_node_s_time_and_the_phases_are_counted() {
    let bf = facts("rh20-0901");
    let o = UppOptions {
        null_dsp_agent: true,
        ..UppOptions::default()
    };
    let mut n = node_from(&bf, &o, 0x0100_0100);
    assert_eq!(n.device_phases(), 0);
    for _ in 0..20 {
        step(&mut n);
    }
    let t = n.clock().now;
    n.device_phase(Time(t.0 + 90));
    assert_eq!(n.agents()[1].local, Time(t.0 + 90), "the node's time");
    assert_eq!(n.device_phases(), 1, "the first phase does work");
    // a phase counts exactly when the node is due
    for k in 2..40u64 {
        let at = Time(t.0 + k * 90);
        let quiet = n.next_due() > at;
        let c = n.device_phases();
        n.device_phase(at);
        assert_eq!(n.device_phases(), c + u64::from(!quiet), "at {at}");
    }
    // a device access ends the quiet window: the next phase counts
    n.fab_mut().write(By::Runner(0), 2, 0x0601_0012, 0x0080); // CTSI
    let c = n.device_phases();
    n.device_phase(Time(t.0 + 40 * 90));
    assert_eq!(n.device_phases(), c + 1);
}

/// A hash of the node's `next_due` at every step, while the MCU spins in PDRAM after starting the DSP through DSPMIF.
fn dues(setup: DspSetup, steps: u64) -> u64 {
    const LOOP: u32 = 0x0000_1000;
    let bf = facts("rh20-0901");
    let mut n = node_from(&bf, &with(setup), 0x0100_0100);
    lay(&mut n, LOOP, &words(&[0xEAFF_FFFE])); // b .
    reset_cpu(&mut n, LOOP);
    let f = n.fab_mut();
    f.write(By::Runner(0), 2, 0x0600_B004, 0x50FC);
    f.write(By::Runner(0), 2, 0x0600_B002, 0x0AA9); // DSP_DMIfCtrlR1: the start
    let mut h = FNV1A64_OFFSET;
    for k in 1..=steps {
        let _ = n.run_agent(AgentId(0), Time(k * 90));
        n.device_phase(Time(k * 90));
        h = fnv1a64(h, &n.next_due().0.to_le_bytes());
    }
    h
}

/// The node's due times over 3.2 M steps with the DSP started are pinned, with the HLE and with nothing behind the MDI.
/// LLE blocks' due sources (the timing engine, DSPTIM, the DSP's DMA, `MdiIrq`, the burst push) register in LLE mode
/// only.
#[test]
fn no_new_due_time_in_hle_mode() {
    let hle = dues(DspSetup::Hle, 3_200_000);
    let null = dues(DspSetup::Null, 3_200_000);
    assert_ne!(hle, null, "the HLE adds due times");
    assert_eq!(
        (hle, null),
        (PINNED_DUES_HLE, PINNED_DUES_NULL),
        "{hle:#018x} {null:#018x}"
    );
}

const PINNED_DUES_HLE: u64 = 0x3C5B_7319_ED90_CC59;
const PINNED_DUES_NULL: u64 = 0x6AAD_73AD_1E7E_C5ED;

/// The panel's frame sent with the HLE behind the MDI: each unit is a device phase of BRAIN's alone, and with the quiet
/// phases off a whole one. The due after every step and every section at each cut are the same.
#[test]
fn a_screen_refresh_s_unit_is_brain_s_alone_with_the_hle_too() {
    const LOOP: u32 = 0x0000_1000;
    const FRAME: u32 = 0x0000_2000;
    const BRAIN: u32 = 0x0610_0000;
    const LCDTDR: u32 = 0x0601_041C;
    let bf = facts("rh20-0901");
    let sending = |quiet: bool| {
        let mut n = node_from(&bf, &with(DspSetup::Hle), 0x0100_0100);
        lay(&mut n, LOOP, &words(&[0xEAFF_FFFE])); // b .
        lay(
            &mut n,
            FRAME,
            &(0..2048u32).map(|i| (i * 7 + 3) as u8).collect::<Vec<u8>>(),
        );
        reset_cpu(&mut n, LOOP);
        n.set_quiet_phases(quiet);
        let f = n.fab_mut();
        f.write(By::Runner(0), 2, 0x0600_B004, 0x50FC);
        f.write(By::Runner(0), 2, 0x0600_B002, 0x0AA9); // DSP_DMIfCtrlR1: the start
        f.write(By::Cpu(LOOP), 2, 0x0601_041A, 0x2C); // UIFLCDCR
        // BRAIN's channel 0: from the frame to the LCD's data register, 600 units of a byte, started
        for (off, v) in [
            (0x018, LCDTDR >> 16),
            (0x01A, LCDTDR & 0xFFFF),
            (0x01C, FRAME >> 16),
            (0x01E, FRAME & 0xFFFF),
            (0x014, 600),
            (0x010, 0x0009),
        ] {
            f.write(By::Cpu(LOOP), 2, BRAIN + off, v);
        }
        f.write(By::Cpu(LOOP), 2, LCDTDR, 0x5A);
        n
    };
    let (mut a, mut b) = (sending(true), sending(false));
    for k in 1..=40_000u64 {
        for n in [&mut a, &mut b] {
            let _ = n.run_agent(AgentId(0), Time(k * 90));
            n.device_phase(Time(k * 90));
        }
        assert_eq!(a.next_due(), b.next_due(), "step {k}");
        if k % 997 == 0 {
            assert!(
                sections_of(&mut a) == sections_of(&mut b),
                "step {k}: every section the whole phases'"
            );
        }
    }
    let d = &a.fab().brain().dma[0];
    assert!(!d.active && d.n_completed == 1, "the transfer completed ({d:?})");
    assert!(a.quiet_phases().lcd_alone > 500, "{:?}", a.quiet_phases());
    assert_eq!(b.quiet_phases().lcd_alone, 0);
    assert_eq!(a.device_phases(), b.device_phases());
}
