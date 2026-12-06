// SPDX-License-Identifier: MPL-2.0

//! The SoC's blocks and the companion as the node assembles them, read through the CPU's address space, with the
//! recorded values. The CTSI, PLL and scratch blocks on their own are tested in `ngfxe-ip-upp`'s `blocks_on_a_bus.rs`.

mod support;

use ngfxe_emu_bus::BusFaultKind;
use ngfxe_emu_core::StepNode;
use ngfxe_node_upp::config::UppOptions;
use ngfxe_node_upp::devs::upp8m_bus_fault;
use ngfxe_node_upp::fabric::By;
use ngfxe_node_upp::inspect::Insides as _;
use support::{carry, facts, node, node_from};

/// The runner's own access (no pc).
const HARNESS: By = By::Runner(0);
/// A non-CPU access with a pc.
const AT: By = By::Runner(0x0123_4568);
/// A CPU access at the same pc (`from_cpu`).
const CPU: By = By::Cpu(0x0123_4568);

/// DSPMIF+0 reads the configured ASIC id through the bus, and the id passes the firmware's two checks; an id of 0
/// leaves the block blank.
#[test]
fn dspmif_reads_the_asic_id_through_the_bus() {
    let bf = facts("rh20-0901");
    assert_eq!(bf.asic_id, 0x1130, "the board's ASIC id");
    let mut n = node_from(&bf, &UppOptions::default(), 0x0100_0100);
    let f = n.fab_mut();
    let id = f.read(HARNESS, 2, 0x0600_B000);
    assert_eq!(id, 0x1130, "DSPMIF+0 must read the configured ASIC id through the bus");
    assert_eq!(id & 0x0FF0, 0x0130, "the id readers' family check, 0x01357604");
    assert_eq!((id >> 12) & 0xF, 1);
    assert_eq!((id >> 8) & 0xF, 1);
    assert_eq!(f.read(HARNESS, 2, 0x0600_B002), 0);
    // an id of 0: the block left blank
    let mut blank = bf.clone();
    blank.asic_id = 0;
    let mut n = node_from(&blank, &UppOptions::default(), 0x0100_0100);
    assert_eq!(n.fab_mut().read(HARNESS, 2, 0x0600_B000), 0);
}

/// EBUSC, LEAD3MMI and DSPMIF are models, not scratch; TESTIF is scratch only without the self-test wiring.
#[test]
fn the_modelled_blocks_are_not_scratch() {
    let names = |n: &ngfxe_node_upp::UppNode| -> Vec<&'static str> {
        n.fab().devs().scratch().iter().map(|s| s.name).collect()
    };
    let mut bf = facts("rh20-0901");
    assert!(bf.wiring.is_some(), "rh20-0901 fits the self-test wiring");
    let wired = node_from(&bf, &UppOptions::default(), 0x0100_0100);
    assert_eq!(
        names(&wired),
        ["RHEA", "CODER", "SCU", "RxM", "MFI", "BIF", "GPRSCIP", "CDMA"]
    );
    bf.wiring = None;
    let bare = node_from(&bf, &UppOptions::default(), 0x0100_0100);
    let s = names(&bare);
    for m in ["EBUSC", "LEAD3MMI", "DSPMIF"] {
        assert!(!s.contains(&m), "{m} is a model");
    }
    assert!(s.contains(&"TESTIF"), "without the wiring TESTIF stays scratch");
    assert_eq!(s.len(), 9);
}

/// DSPMIF starts the DSP and hands over a bank; a software reset holds the DSP again and keeps the id. EBUSC's pair
/// register reads its power-on state, and LEAD3MMI keeps what is written.
#[test]
fn dspmif_ebusc_and_lead3mmi_through_the_bus() {
    let mut n = node("rh20-0901", 0x0100_0100);
    let f = n.fab_mut();
    f.write(HARNESS, 2, 0x0600_B004, 0x50FC);
    f.write(HARNESS, 2, 0x0600_B002, 0x0AA9);
    assert!(f.devs().dspmif().started());
    assert!(f.devs().dspmif().dsp_owns(7));
    assert!(!f.devs().dspmif().dsp_owns(8));
    assert_eq!(f.read(HARNESS, 2, 0x0600_B004), 0x50FC);
    // a software reset through CTSIARR, taken as the runner takes it
    f.write(CPU, 2, 0x0601_0000, 4);
    let note = n.sw_reset().expect("the reset path latched a reset");
    assert_eq!(note.what, "CTSIARR=4");
    let f = n.fab_mut();
    assert!(!f.devs().dspmif().started());
    assert_eq!(f.read(HARNESS, 2, 0x0600_B004), 0);
    assert_eq!(f.read(HARNESS, 2, 0x0600_B000), 0x1130);
    assert_eq!(f.read(HARNESS, 2, 0x0600_C006), 0x201F);
    f.write(HARNESS, 2, 0x0600_C006, 0x0100);
    assert!(f.devs().ebusc().fwe(0));
    f.write(HARNESS, 2, 0x0600_2006, 0x0002);
    assert_eq!(f.read(HARNESS, 2, 0x0600_2006), 2);
}

/// A scratch block records its first access, counts every access and the range touched, prints one line, and stays
/// store-and-return.
#[test]
fn a_scratch_block_is_loud_and_counted() {
    let mut n = node("rh20-0901", 0x0100_0100);
    let f = n.fab_mut();
    let coder = |f: &ngfxe_node_upp::fabric::Fab| {
        f.devs()
            .scratch()
            .iter()
            .find(|s| s.name == "CODER")
            .cloned()
            .expect("CODER")
    };
    assert!(!coder(f).any);
    let _ = f.read(AT, 2, 0x0601_0304);
    f.write(AT, 2, 0x0601_0308, 0xBEEF);
    let _ = f.read(AT, 2, 0x0601_0302);
    let c = coder(f);
    assert!(c.any);
    assert_eq!(c.first_pc, 0x0123_4568);
    assert_eq!(c.first_off, 0x004);
    assert!(!c.first_is_write);
    assert_eq!((c.reads, c.writes), (2, 1));
    assert_eq!((c.touched_lo, c.touched_hi), (0x002, 0x008));
    assert_eq!(
        f.read(AT, 2, 0x0601_0308),
        0xBEEF,
        "store-and-return: the lie is declared, not changed"
    );
    // announced once, on stderr
    let mut lines = Vec::new();
    f.ctx_mut().drain_diags(|d| lines.push(d));
    assert_eq!(lines.len(), 1, "one SCRATCH line: {lines:?}");
}

/// Which faulting CPU accesses the UPP8M aborts, and the region each abort names (`upp8m_bus_fault`), under fault
/// policy zero.
#[test]
fn the_part_s_bus_errors() {
    let o = UppOptions {
        osmo: false,
        ..UppOptions::default()
    };
    let mut n = node_from(&facts("rh20-0901"), &o, 0x0100_0100);
    let f = n.fab_mut();
    // nothing decodes it, on the peripheral bus (past RHEA's 0xE bytes)...
    assert_eq!(f.read(CPU, 2, 0x0600_0010), 0);
    let a = f.ctx_mut().fx.take_abort().expect("a pending abort");
    assert!(a.bus);
    assert_eq!(a.region, "no UPP block decodes it (MIf source [U])");
    // ... or anywhere else
    f.write(CPU, 4, 0x0A00_0000, 1);
    let a = f.ctx_mut().fx.take_abort().expect("a pending abort");
    assert!(a.bus && a.is_write);
    assert_eq!(a.region, "no memory or chip select decodes it (MIf source [U])");
    // the silicon decodes the OSMO trace window: with no decoder there, a trace write is lost, not refused
    f.write(CPU, 2, 0x0400_0000 + 0xEC0, 0x1234);
    assert!(f.ctx().fx.pending_abort().is_none());
    // a harness access never raises a CPU abort
    let _ = f.read(HARNESS, 2, 0x0600_0010);
    assert!(f.ctx().fx.pending_abort().is_none());
    // a write the region refuses, a width it refuses: no answer [U]
    assert!(upp8m_bus_fault(BusFaultKind::ReadOnly, 0x0084_0000).is_none());
    assert!(upp8m_bus_fault(BusFaultKind::Width, 0x0601_0000).is_none());
    // a fetch nothing backs aborts
    let bf = f.fetch_fault(CPU, 0x0601_0000, 4);
    assert!(bf.abort);
    assert_eq!(bf.source, "a fetch from the peripheral bus (MIf source [U])");
    let bf = f.fetch_fault(CPU, 0x0A00_0000, 2);
    assert!(bf.abort);
    assert_eq!(bf.source, "a fetch nothing executable decodes (MIf source [U])");
}

/// The whole SoC (every block, the UEM and the self-test wiring) carried into a twin reads back the same through the
/// twin's bus.
#[test]
fn the_chipset_s_state_carries_into_a_twin() {
    let mut a = node("rh20-0901", 0x0100_0100);
    let mut b = node("rh20-0901", 0x0100_0100);
    {
        let f = a.fab_mut();
        f.write(AT, 2, 0x0601_0308, 0xBEEF); // CODER, scratch
        f.write(AT, 2, 0x0601_0012, 0x0080); // CTSI: unmask
        f.write(AT, 2, 0x0600_C006, 0x0100); // EBUSC
        f.write(AT, 2, 0x0600_9000, 0x0111); // MCUPLL settling
        f.devs_mut().uem_mut().set_adc(6, 0x155);
        f.ctx_mut().now = 26_000_000 / 8 + 17;
        f.ctx_mut().drain_diags(|_| {});
    }
    carry(&mut a, &mut b);
    let scc_a = a.fab_mut().read(AT, 2, 0x0601_0038);
    let settling = a.fab().devs().pll()[1].settling;
    let fb = b.fab_mut();
    assert_eq!(fb.read(AT, 2, 0x0601_0308), 0xBEEF);
    assert_eq!(fb.read(AT, 2, 0x0601_0038), scc_a, "SCC");
    assert!(fb.devs().ebusc().fwe(0));
    assert_eq!(fb.devs().uem().adc_read(6), 0x155);
    assert_eq!(fb.devs().pll()[1].settling, settling);
    assert_eq!(fb.read(AT, 2, 0x0600_B000), 0x1130);
}
