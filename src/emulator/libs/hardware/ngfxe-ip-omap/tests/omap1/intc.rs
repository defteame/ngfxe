// SPDX-License-Identifier: MPL-2.0

//! The interrupt handlers.

use ngfxe_device_bench::{Bench, round_trip};
use ngfxe_emu_bus::Device;
use ngfxe_emu_core::ResetKind;
use ngfxe_ip_omap::omap1::intc::{CONTROL, FIQ, ILR0, IRQ, ISR, ITR, Intc, MIR, SIR_FIQ, SIR_IRQ};

/// `ILRn`: a level.
const LEVEL: u32 = 1 << 1;

fn handler() -> (Bench, Intc) {
    (Bench::new("omap1"), Intc::new())
}

fn ilr(n: u32) -> u32 {
    ILR0 + 4 * n
}

#[test]
fn an_edge_waits_masked_and_its_number_takes_it() {
    let (mut b, mut i) = handler();
    i.drive(7, true);
    i.drive(7, false);
    assert_eq!(
        b.rd32(&mut i, ITR),
        1 << 7,
        "an edge is kept while its line is idle again"
    );
    assert_eq!(i.n_out, [0; 2], "every source is masked at reset");
    b.wr32(&mut i, MIR, !(1 << 7));
    assert!(i.out(IRQ));
    assert_eq!(b.rd32(&mut i, SIR_IRQ), 7);
    assert_eq!(b.rd32(&mut i, ITR), 0, "the number's read takes an edge's request");
    assert!(i.out(IRQ), "the output stands until software agrees to the next");
    b.wr32(&mut i, CONTROL, 1);
    assert!(!i.out(IRQ));
    assert_eq!(b.rd32(&mut i, SIR_IRQ), 0);
}

#[test]
fn a_zero_written_to_itr_drops_an_edge_and_a_one_changes_nothing() {
    let (mut b, mut i) = handler();
    for n in [3, 4] {
        i.pulse(n);
    }
    b.wr32(&mut i, ITR, !(1 << 3));
    assert_eq!(b.rd32(&mut i, ITR), 1 << 4);
}

#[test]
fn a_level_requests_again_while_its_line_stands() {
    let (mut b, mut i) = handler();
    b.wr32(&mut i, ilr(15), LEVEL);
    b.wr32(&mut i, MIR, 0);
    i.drive(15, true);
    assert_eq!(b.rd32(&mut i, SIR_IRQ), 15);
    assert_eq!(b.rd32(&mut i, ITR), 1 << 15, "a level's bit is its line");
    b.wr32(&mut i, CONTROL, 1);
    assert_eq!(i.n_out[IRQ], 2);
    i.drive(15, false);
    b.wr32(&mut i, CONTROL, 1);
    assert_eq!(i.n_out[IRQ], 2);
    assert!(!i.out(IRQ));
}

#[test]
fn priority_zero_is_served_first_and_the_higher_of_equals() {
    let (mut b, mut i) = handler();
    b.wr32(&mut i, ilr(2), 5 << 2);
    b.wr32(&mut i, ilr(9), 5 << 2);
    b.wr32(&mut i, ilr(20), 6 << 2);
    b.wr32(&mut i, ilr(30), 1 << 2);
    for n in [2, 9, 20, 30] {
        i.pulse(n);
    }
    b.wr32(&mut i, MIR, 0);
    let mut served = Vec::new();
    while i.out(IRQ) {
        served.push(b.rd32(&mut i, SIR_IRQ));
        b.wr32(&mut i, CONTROL, 1);
    }
    assert_eq!(served, [30, 9, 2, 20]);
}

#[test]
fn the_two_outputs_are_apart() {
    let (mut b, mut i) = handler();
    b.wr32(&mut i, ilr(1), 1);
    b.wr32(&mut i, MIR, 0);
    i.pulse(1);
    i.pulse(6);
    assert_eq!((b.rd32(&mut i, SIR_IRQ), b.rd32(&mut i, SIR_FIQ)), (6, 1));
    b.wr32(&mut i, CONTROL, 2);
    assert!(i.out(IRQ) && !i.out(FIQ));
}

#[test]
fn software_requests_through_isr() {
    let (mut b, mut i) = handler();
    b.wr32(&mut i, MIR, !(1 << 28));
    b.wr32(&mut i, ISR, 1 << 28);
    assert_eq!(b.rd32(&mut i, SIR_IRQ), 28);
    assert_eq!(b.rd32(&mut i, ISR), 0);
}

#[test]
fn a_mask_does_not_drop_an_output_and_a_reset_does() {
    let (mut b, mut i) = handler();
    b.wr32(&mut i, ilr(4), LEVEL);
    b.wr32(&mut i, MIR, 0);
    i.drive(4, true);
    b.wr32(&mut i, MIR, u32::MAX);
    assert!(i.out(IRQ));
    assert_eq!(b.rd32(&mut i, SIR_IRQ), 4);
    let mut twin = handler().1;
    round_trip("intc", &mut i, &mut twin);
    i.reset(ResetKind::PowerOn, &mut b.cx);
    assert!(!i.out(IRQ));
    assert_eq!(b.rd32(&mut i, MIR), u32::MAX);
    assert!(!i.wakes());
    b.wr32(&mut i, ilr(4), LEVEL);
    b.wr32(&mut i, MIR, 0);
    assert!(i.wakes(), "the source's line outlives the handler's reset");
}
