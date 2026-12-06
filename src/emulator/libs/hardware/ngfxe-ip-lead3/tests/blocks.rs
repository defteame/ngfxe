// SPDX-License-Identifier: MPL-2.0

//! The RHEA bridge's named latches and the private pages' latches by port: reached by both masters and counted by
//! side, the idle configuration exported, what a UPP reset keeps, and the sections' round trips.

use ngfxe_device_bench::Bench;
use ngfxe_emu_bus::Device;
use ngfxe_emu_core::{AccessAttrs, MasterId, ResetKind};
use ngfxe_ip_lead3::pages::{self, PAGE_WORDS, Page};
use ngfxe_ip_lead3::rhea::{self, Rhea};

/// The DSP agent's bus master on the UPP node.
const DSP: MasterId = MasterId(2);

/// A bench whose accesses come from the DSP's call site with no attributes, by either master.
fn bench(name: &'static str) -> Bench {
    let mut b = Bench::new(name).origin(0x0082_FEB4, 0, 0);
    b.attrs = AccessAttrs::NONE;
    b
}

/// The bench from `master`: the DSP through its I/O space (the RHEA dual view), the MCU through its data space.
fn from(b: &mut Bench, master: MasterId) -> &mut Bench {
    if master == DSP { b.as_dsp(DSP) } else { b.as_mcu() }
}

fn rd<D: Device>(b: &mut Bench, d: &mut D, master: MasterId, off: u32) -> u32 {
    from(b, master).rd16(d, off)
}

fn wr<D: Device>(b: &mut Bench, d: &mut D, master: MasterId, off: u32, v: u32) {
    from(b, master).wr16(d, off, v);
}

#[test]
fn the_rhea_bridge_names_and_latches() {
    let mut b = bench("lead3");
    let mut r = Rhea::new(DSP);
    // the reset handler's first I/O access, then the idle routine's ICR values around IDLE
    wr(&mut b, &mut r, DSP, rhea::CMR, 0x0005);
    for v in [0x1F, 0x0F, 0x0A, 0] {
        wr(&mut b, &mut r, DSP, rhea::ICR, v);
        assert_eq!(r.icr(), v as u16);
    }
    wr(&mut b, &mut r, DSP, rhea::ICR, 0x1F);
    assert_eq!(
        rd(&mut b, &mut r, DSP, rhea::ICR),
        0x1F,
        "the core reads ICR back as IDLE executes"
    );
    // one latch, both masters: the MCU at the same offset (o = 2p), counted apart
    assert_eq!(rd(&mut b, &mut r, MasterId::MCU, rhea::CMR), 5);
    assert_eq!(
        (r.n_wr[0], r.n_wr[1], r.n_rd[1], r.n_rd[0]),
        ([0, 1], [0, 5], [0, 1], [1, 0])
    );
    for (off, name) in [
        (0x00, "RHEA_CMR"),
        (0x02, "RHEA_ICR"),
        (0x04, "RHEA_ISTR"),
        (0x06, "RHEA_PESR1"),
        (0x0C, "RHEA_PESR4"),
    ] {
        assert_eq!(rhea::REGS.name_at(off), Some(name));
    }
    assert_eq!((rhea::REGS.slots.len() as u32) * 2, rhea::SIZE);
    // past the block: an unknown access
    let _ = rd(&mut b, &mut r, DSP, 0x0E);
    assert_eq!(b.cx.fx.counters_mut().n_unknown_reads, 1);
    // the UPP reset: the latches to 0, the counters kept
    Device::reset(&mut r, ResetKind::PowerOn, &mut b.cx);
    assert_eq!((r.icr(), r.n_wr[1][1]), (0, 5));
    let mut line = String::new();
    r.report(&mut line).unwrap();
    assert!(line.starts_with("rhea       CMR=0x0000 ICR=0x0000"), "{line}");
    // the section round trip
    let mut r2 = Rhea::new(DSP);
    let s = ngfxe_emu_state::save(rhea::SECTION.name, &mut r).unwrap();
    ngfxe_emu_state::load(rhea::SECTION.name, &mut r2, &s).unwrap();
    assert_eq!(r, r2);
}

#[test]
fn the_private_pages_latch_by_port() {
    let mut b = bench("lead3");
    let mut p = Page::all(DSP);
    assert_eq!(pages::PAGES, [0x0800, 0x1800, 0x2800, 0x3800]);
    // main's initialisation, in its order: reads 1802 and 1804, writes 1803, 1805 and 1801
    let off = |port: u16| 2 * u32::from(port - 0x1800);
    assert_eq!(rd(&mut b, &mut p[1], DSP, off(0x1802)), 0);
    assert_eq!(rd(&mut b, &mut p[1], DSP, off(0x1804)), 0);
    for (port, v) in [(0x1803, 3), (0x1805, 5), (0x1801, 1)] {
        wr(&mut b, &mut p[1], DSP, off(port), v);
    }
    assert_eq!((p[1].latch(0x1805), p[1].counts(0x1802)), (Some(5), Some([0, 1, 0, 0])));
    assert_eq!(p[1].counts(0x1801), Some([0, 0, 0, 1]));
    wr(&mut b, &mut p[0], DSP, 2, 0x0801);
    assert_eq!(rd(&mut b, &mut p[0], DSP, 2), 0x0801);
    // a port past the page's latches is refused, counted and logged
    wr(&mut b, &mut p[2], DSP, 2 * PAGE_WORDS as u32, 1);
    assert_eq!((p[2].n_past, b.cx.fx.counters_mut().n_unknown_writes), (1, 1));
    let lines = b.lines();
    assert_eq!(lines.len(), 1);
    assert!(lines[0].starts_with("LATCH  page 2800+0x020"), "{}", lines[0]);
    let mut line = String::new();
    p[1].report(&mut line).unwrap();
    assert!(line.contains("1805=0x0005 (dsp r0 w1, mcu r0 w0)"), "{line}");
    // its section is the pages' leaf with the page as its instance (`lead3.page.3800` on the UPP node)
    assert_eq!(
        (pages::SECTION.name, p[3].instance(), p[3].base),
        ("lead3.page", "3800", 0x3800)
    );
    // the UPP reset and the section: another page's section is refused (its first port is a fact)
    Device::reset(&mut p[1], ResetKind::PowerOn, &mut b.cx);
    assert_eq!(p[1].latch(0x1805), Some(0));
    let s = ngfxe_emu_state::save("lead3.page.1800", &mut p[1]).unwrap();
    let mut twin = Page::new(0x1800, DSP);
    ngfxe_emu_state::load("lead3.page.1800", &mut twin, &s).unwrap();
    assert_eq!(twin, p[1]);
    assert!(ngfxe_emu_state::load("lead3.page.1800", &mut Page::new(0x2800, DSP), &s).is_err());
}
