// SPDX-License-Identifier: MPL-2.0

//! The MMC/SD controller with an empty slot.

use ngfxe_device_bench::{Bench, round_trip};
use ngfxe_emu_bus::Device;
use ngfxe_emu_core::{ClockDomain, NetId, ResetKind, Time, Timed};
use ngfxe_ip_omap::omap1::mmc::{
    ARGH, ARGL, BUF, CMD, CMD_TIMEOUT, CON, CTO, DATA, END_OF_CMD, IE, INIT, Mmc, POWER_UP, REV, RSP0, SPI, STAT, SYST,
    VERSION,
};

const IRQ: u16 = 1;
/// A divider of 128 of the reference: 375 kHz of 48 MHz.
const SLOW: u32 = 0x80;
/// Every flag.
const ALL: u32 = 0x7DFD;

/// The controller on a reference of a clock a tick, powered up as a driver leaves it.
fn mmc(b: &mut Bench) -> Mmc {
    let mut m = Mmc::new(Some(NetId(IRQ)));
    m.clock = ClockDomain::new(1, 1);
    b.wr16(&mut m, CON, SLOW);
    b.wr16(&mut m, CON, SLOW | u32::from(POWER_UP));
    b.wr16(&mut m, CTO, 0x40);
    b.wr16(&mut m, IE, ALL);
    m
}

#[test]
fn a_command_without_a_response_ends_after_its_bits() {
    let mut b = Bench::new("omap1");
    let mut m = mmc(&mut b);
    // GO_IDLE_STATE behind its 80 clocks, in open drain
    b.wr16(&mut m, CMD, u32::from(INIT) | 1 << 6);
    assert_eq!((b.rd16(&mut m, STAT), m.next_due()), (0, Time((80 + 48) * 128)));
    let mut twin = mmc(&mut b);
    round_trip("mmc", &mut m, &mut twin);
    b.advance(&mut m, 128 * 128 - 1);
    assert!(!b.fab.is_pending(IRQ));
    b.advance(&mut m, 128 * 128);
    assert_eq!((b.fab.raises(IRQ), b.rd16(&mut m, STAT)), (1, u32::from(END_OF_CMD)));
    assert_eq!(m.next_due(), Time::NEVER);
    b.wr16(&mut m, STAT, ALL);
    assert_eq!((b.fab.is_pending(IRQ), b.rd16(&mut m, STAT)), (false, 0));
}

#[test]
fn a_command_that_wants_a_response_times_out() {
    let mut b = Bench::new("omap1");
    let mut m = mmc(&mut b);
    // SEND_OP_COND, whose response is an R3
    b.wr16(&mut m, ARGL, 0x8000);
    b.wr16(&mut m, ARGH, 0x00FF);
    b.wr16(&mut m, CMD, 1 << 12 | 3 << 8 | 1);
    assert_eq!(m.next_due(), Time((48 + 0x40) * 128));
    b.advance(&mut m, (48 + 0x40) * 128);
    assert_eq!(
        b.rd16(&mut m, STAT),
        u32::from(CMD_TIMEOUT),
        "and no end of the command"
    );
    for n in 0..8 {
        assert_eq!(b.rd16(&mut m, RSP0 + n * 4), 0);
    }
    assert_eq!((b.fab.raises(IRQ), m.n_commands), (1, 1));
}

#[test]
fn a_wait_with_no_time_out_has_no_end() {
    let mut b = Bench::new("omap1");
    let mut m = mmc(&mut b);
    b.wr16(&mut m, CMD, 1 << 12 | 5 << 8 | 40);
    assert_eq!(m.next_due(), Time::NEVER, "an R5");
    b.wr16(&mut m, CTO, 0);
    b.wr16(&mut m, CMD, 2 << 12 | 1 << 8 | 13);
    assert_eq!(m.next_due(), Time::NEVER, "MMC_CTO 0");
    b.wr16(&mut m, CMD, 0);
    assert_eq!(m.next_due(), Time(48 * 128), "the next command takes its place");
}

#[test]
fn nothing_goes_out_without_power_a_clock_or_the_mode() {
    let mut b = Bench::new("omap1");
    let mut m = mmc(&mut b);
    let on = u32::from(POWER_UP);
    for con in [SLOW, on, on | SLOW | 1 << 12] {
        b.wr16(&mut m, CON, con);
        b.wr16(&mut m, CMD, 0);
        assert_eq!(m.next_due(), Time::NEVER, "MMC_CON {con:#X}");
    }
    b.wr16(&mut m, CON, on | SLOW);
    m.clock = None;
    b.wr16(&mut m, CMD, 0);
    assert_eq!((m.next_due(), m.n_commands), (Time::NEVER, 0));
}

#[test]
fn power_off_drops_the_flags_and_the_command() {
    let mut b = Bench::new("omap1");
    let mut m = mmc(&mut b);
    b.wr16(&mut m, CMD, 0);
    b.advance(&mut m, 48 * 128);
    b.wr16(&mut m, CMD, 0);
    assert!(b.fab.is_pending(IRQ) && m.busy);
    b.wr16(&mut m, CON, SLOW);
    assert_eq!((b.fab.is_pending(IRQ), m.busy, b.rd16(&mut m, STAT)), (false, false, 0));
    assert_eq!(b.rd16(&mut m, IE), ALL, "the registers stay");
}

#[test]
fn the_interrupt_follows_the_mask() {
    let mut b = Bench::new("omap1");
    let mut m = mmc(&mut b);
    b.wr16(&mut m, IE, 0);
    b.wr16(&mut m, CMD, 0);
    b.advance(&mut m, 48 * 128);
    assert_eq!((b.fab.raises(IRQ), b.rd16(&mut m, STAT)), (0, 1));
    b.wr16(&mut m, IE, 1);
    assert!(b.fab.is_pending(IRQ));
    b.wr16(&mut m, IE, 0);
    assert!(!b.fab.is_pending(IRQ));
}

#[test]
fn a_command_written_by_bytes_goes_with_its_low_one() {
    let mut b = Bench::new("omap1");
    let mut m = mmc(&mut b);
    b.wr(&mut m, CMD + 1, 1, 0x13);
    assert_eq!(m.n_commands, 0);
    b.wr(&mut m, CMD, 1, 0x01);
    assert_eq!((m.n_commands, b.rd16(&mut m, CMD)), (1, 0x1301));
}

#[test]
fn its_reset_leaves_what_ti_gives() {
    let mut b = Bench::new("omap1");
    let mut m = mmc(&mut b);
    b.wr16(&mut m, CMD, 0);
    b.advance(&mut m, 48 * 128);
    b.wr16(&mut m, DATA, 0x1234);
    b.wr16(&mut m, SPI, 0xFFFF);
    assert_eq!(
        (b.rd16(&mut m, DATA), b.rd16(&mut m, SPI)),
        (0, 0x4F3F),
        "no FIFO; the start reads 0"
    );
    m.reset(ResetKind::Block, &mut b.cx);
    b.drain();
    assert!(!b.fab.is_pending(IRQ));
    let read = [CMD, CON, STAT, IE, CTO, BUF, SPI, SYST, REV].map(|off| b.rd16(&mut m, off));
    assert_eq!(read, [0, 0, 0, 0, 0, 0x1F00, 0, 0x2000, u32::from(VERSION)]);
}
