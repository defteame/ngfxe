// SPDX-License-Identifier: MPL-2.0

//! WD2's interrupt controllers driven as the 7610's 4.0421.4 drives them: its kernel's enable and disable helpers, its
//! dispatchers' reads of each bank's `SOURCE` until all read 0, its boot's handler disabling Timer0, and the cellular
//! software's tests of `ATTN`.

use ngfxe_device_bench::{Bench, round_trip};
use ngfxe_emu_bus::Device;
use ngfxe_emu_core::{Ctx, ResetKind, Width};
use ngfxe_ip_wd2::sysicv::{self, BANK, NoSuchLine, REGS, SysIcv, reg};

/// Bank `b`'s word `off`.
const fn at(b: u32, off: u32) -> u32 {
    b * BANK + off
}

/// The kernel's dispatcher (`0x5031A194`) once: bank 0's `SOURCE`, then bank 1's and bank 2's plus 32 and 64; the
/// source it would serve, `None` when all three read 0.
fn dispatch(b: &mut Bench, c: &mut SysIcv) -> Option<u32> {
    for bank in 0..3 {
        let s = b.rd32(c, at(bank, reg::SOURCE));
        if s != 0 {
            return Some(s - 1 + 32 * bank);
        }
    }
    None
}

#[test]
fn the_table_has_four_words_a_bank() {
    let rows: Vec<(u32, &str)> = REGS.rows().map(|r| (r.off, r.name)).collect();
    let want: Vec<(u32, &str)> = vec![
        (0x08, "[0].ENABLE"),
        (0x0C, "[0].DISABLE"),
        (0x10, "[0].ATTN"),
        (0x14, "[0].SOURCE"),
        (0x48, "[1].ENABLE"),
        (0x4C, "[1].DISABLE"),
        (0x50, "[1].ATTN"),
        (0x54, "[1].SOURCE"),
        (0x88, "[2].ENABLE"),
        (0x8C, "[2].DISABLE"),
        (0x90, "[2].ATTN"),
        (0x94, "[2].SOURCE"),
    ];
    assert_eq!(rows, want);
    assert_eq!(
        (sysicv::IRQ_BASE, sysicv::FIQ_BASE, sysicv::SIZE),
        (0x0C12_0100, 0x0C12_01C0, 0xC0)
    );
    assert_eq!(
        sysicv::FIQ_BASE - sysicv::IRQ_BASE,
        sysicv::SIZE,
        "the FIQ side follows the IRQ side's three banks"
    );
}

#[test]
fn the_kernel_tick_is_served_and_falls_at_its_timer() {
    let mut b = Bench::new("sysicv-tick").strict();
    let mut c = SysIcv::new();
    // Timer0, source 0: its line high before the kernel enables it (the boot left STATE 1)
    c.raise(0, 0).expect("Timer0");
    assert!(!c.line(), "a disabled source does not request");
    assert_eq!((b.rd32(&mut c, at(0, reg::ATTN)), dispatch(&mut b, &mut c)), (0, None));
    // 0x5031C06C: enable source 0
    b.wr32(&mut c, at(0, reg::ENABLE), 1);
    assert!(c.line());
    assert_eq!(b.rd32(&mut c, at(0, reg::ATTN)), 1);
    assert_eq!(dispatch(&mut b, &mut c), Some(0), "SOURCE reads 1: source 0");
    assert_eq!(dispatch(&mut b, &mut c), Some(0), "a read takes nothing away");
    // the tick's handler clears its timer's STATE: the line falls, the dispatcher's loop ends
    c.lower(0, 0);
    assert!(!c.line());
    assert_eq!(dispatch(&mut b, &mut c), None);
    assert_eq!(c.n_served, 2);
    assert_eq!(b.refused(), (0, 0, 0, 0, 0));
}

#[test]
fn the_boot_handler_disables_timer0_with_its_line_still_high() {
    let mut b = Bench::new("sysicv-boot").strict();
    let mut c = SysIcv::new();
    // 0x3A30: enable source 0; the power-on wait's zero raises it
    b.wr32(&mut c, at(0, reg::ENABLE), 1);
    c.raise(0, 0).expect("Timer0");
    assert!(c.line());
    // 0x38D8: its handler writes STATE 1 (the line stays high) and disables source 0
    b.wr32(&mut c, at(0, reg::DISABLE), 1);
    assert!(!c.line(), "no request reaches the core once disabled");
    assert_eq!((c.input[0], c.enable[0]), (1, 0));
    assert_eq!(b.refused(), (0, 0, 0, 0, 0));
}

#[test]
fn the_banks_number_their_sources_and_the_lowest_is_named() {
    let mut b = Bench::new("sysicv-banks").strict();
    let mut c = SysIcv::new();
    for bank in 0..3 {
        b.wr32(&mut c, at(bank, reg::ENABLE), 0xFFFF_FFFF);
    }
    // GPIO1High (source 32: bank 1 bit 0), Timer4 (source 4), RTCWBStatus (source 92: bank 2 bit 28)
    c.raise(1, 0).expect("source 32");
    c.raise(0, 4).expect("source 4");
    c.raise(2, 28).expect("source 92");
    assert_eq!(
        b.rd32(&mut c, at(0, reg::SOURCE)),
        5,
        "Timer4: the dispatcher's special case reads 5"
    );
    assert_eq!(b.rd32(&mut c, at(1, reg::SOURCE)), 1);
    assert_eq!(b.rd32(&mut c, at(2, reg::SOURCE)), 29);
    assert_eq!(dispatch(&mut b, &mut c), Some(4));
    c.lower(0, 4);
    assert_eq!(dispatch(&mut b, &mut c), Some(32));
    c.lower(1, 0);
    assert_eq!(dispatch(&mut b, &mut c), Some(92));
    // two of one bank: the lower bit first
    c.raise(0, 9).expect("DMA channel 3");
    c.raise(0, 6).expect("DMA channel 0");
    assert_eq!(b.rd32(&mut c, at(0, reg::SOURCE)), 7);
    // the cellular software's test of every bank's ATTN before it sleeps
    assert_eq!(
        [0, 1, 2].map(|k| b.rd32(&mut c, at(k, reg::ATTN))),
        [(1 << 9) | (1 << 6), 0, 1 << 28]
    );
    assert_eq!(b.refused(), (0, 0, 0, 0, 0));
}

#[test]
fn only_the_ninety_three_sources_have_lines() {
    let mut c = SysIcv::new();
    assert!(c.raise(2, 28).is_ok(), "source 92, the last");
    assert_eq!(c.raise(2, 29), Err(NoSuchLine { bank: 2, bit: 29 }));
    assert_eq!(c.raise(3, 0), Err(NoSuchLine { bank: 3, bit: 0 }));
    assert_eq!(c.raise(0, 32), Err(NoSuchLine { bank: 0, bit: 32 }));
    c.lower(3, 0);
    assert_eq!(c.input, [0, 0, 1 << 28]);
}

#[test]
fn no_other_word_is_answered() {
    let mut b = Bench::new("sysicv-other");
    let mut c = SysIcv::new();
    for off in [0x00, 0x04, 0x18, 0x1C, 0x20, 0x28, 0x3C, 0x40, 0x44, 0x80] {
        assert_eq!(b.rd32(&mut c, off), 0, "{off:#x}");
    }
    b.wr32(&mut c, 0x04, 0xFFFF_FFFF);
    assert_eq!(c.enable, [0; 3], "no MASK word: nothing enabled");
    let (ur, uw, _, _, _) = b.refused();
    assert_eq!((ur, uw), (10, 1));
    // the write-only words read as a debugger sees them, and ATTN and SOURCE as they stand
    c.raise(0, 0).expect("Timer0");
    c.enable[0] = 1;
    assert_eq!(c.peek(at(0, reg::ENABLE), Width::W32), Some(0));
    assert_eq!(c.peek(at(0, reg::ATTN), Width::W32), Some(1));
    assert_eq!(c.peek(at(0, reg::SOURCE), Width::W32), Some(1));
}

#[test]
fn a_reset_disables_every_source_and_keeps_the_lines() {
    let mut c = SysIcv::new();
    c.enable = [1, 2, 4];
    c.raise(0, 0).expect("Timer0");
    let mut cx = Ctx::new("sysicv-reset");
    Device::reset(&mut c, ResetKind::PowerOn, &mut cx);
    assert_eq!((c.enable, c.input), ([0; 3], [1, 0, 0]));
    assert!(!c.line());
}

#[test]
fn the_section_round_trips() {
    let mut a = SysIcv::new();
    a.enable = [0x0200_0001, 0x10, 0x0400_0000];
    a.raise(0, 0).expect("Timer0");
    a.raise(2, 26).expect("source 90");
    a.n_served = 7;
    let mut twin = SysIcv::new();
    let bytes = round_trip("sysicv", &mut a, &mut twin);
    assert!(!bytes.is_empty());
}
