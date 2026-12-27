// SPDX-License-Identifier: MPL-2.0

//! The mailboxes and the buffered serial ports.

use ngfxe_device_bench::{Bench, round_trip};
use ngfxe_emu_bus::Device;
use ngfxe_emu_core::{ClockDomain, NetId, ResetKind, Time, Timed};
use ngfxe_ip_omap::omap1::mailbox::{Mailbox, Part, TO_MPU};
use ngfxe_ip_omap::omap1::mcbsp::{
    CLKSTP, CLKXM, DRR1, DXR1, DXR2, FULL, GRST, Mcbsp, McbspNets, PCR, RDY, RST, SPCR1, SPCR2, SRGR1, Word, XCR1,
};

const FIRST: u16 = 1;
const SECOND: u16 = 2;

fn boxes() -> Mailbox {
    Mailbox::new([Some(NetId(FIRST)), Some(NetId(SECOND))])
}

#[test]
fn a_command_to_the_dsp_flags_until_the_dsp_reads_it() {
    let mut b = Bench::new("omap1");
    let mut m = boxes();
    b.wr16(&mut m, 0x24, 0x1234);
    assert_eq!(b.rd16(&mut m, 0x2C), 0, "the data word flags nothing");
    b.wr16(&mut m, 0x28, 0x5678);
    assert_eq!((b.rd16(&mut m, 0x2C), b.rd16(&mut m, 0x18)), (1, 0));
    b.rd16(&mut m, 0x28);
    assert_eq!(b.rd16(&mut m, 0x2C), 1, "the sender's own read takes nothing");
    assert_eq!(m.dsp_read(1, Part::Data, &mut b.cx.fx), 0x1234);
    assert_eq!(m.dsp_read(1, Part::Command, &mut b.cx.fx), 0x5678);
    assert_eq!(b.rd16(&mut m, 0x2C), 0);
    assert!(b.fab.log.is_empty(), "the DSP's interrupts are not the MPU's");
}

#[test]
fn a_command_from_the_dsp_holds_the_mpus_interrupt_until_it_is_read() {
    let mut b = Bench::new("omap1");
    let mut m = boxes();
    m.dsp_write(TO_MPU, Part::Data, 0xBEEF, &mut b.cx.fx);
    m.dsp_write(TO_MPU, Part::Command, 0x0100, &mut b.cx.fx);
    b.drain();
    assert!(b.fab.is_pending(FIRST) && !b.fab.is_pending(SECOND));
    assert_eq!(m.dsp_read(TO_MPU, Part::Flag, &mut b.cx.fx), 1);
    assert_eq!(b.rd16(&mut m, 0x1C), 0, "the flag is the sender's to read");
    let mut twin = boxes();
    round_trip("mailbox", &mut m, &mut twin);
    assert_eq!(b.rd16(&mut m, 0x08), 0xBEEF);
    assert!(b.fab.is_pending(FIRST));
    assert_eq!(b.rd16(&mut m, 0x0C), 0x0100);
    assert!(!b.fab.is_pending(FIRST));
    b.wr16(&mut m, 0x08, 1);
    assert_eq!(
        (b.rd16(&mut m, 0x08), b.refused().4),
        (0xBEEF, 1),
        "the word is the DSP's to write"
    );
    m.dsp_write(TO_MPU + 1, Part::Command, 1, &mut b.cx.fx);
    m.reset(ResetKind::PowerOn, &mut b.cx);
    b.drain();
    assert!(!b.fab.is_pending(SECOND));
}

const TX: u16 = 1;
const RX: u16 = 2;

/// A port on a clock a tick, the clock's master at a fifth of it, words of 16 bits.
fn port(b: &mut Bench) -> Mcbsp {
    let mut p = Mcbsp::new(McbspNets {
        tx_irq: Some(NetId(TX)),
        rx_irq: Some(NetId(RX)),
        ..McbspNets::default()
    });
    p.clock = ClockDomain::new(1, 1);
    b.wr16(&mut p, PCR, u32::from(CLKXM));
    b.wr16(&mut p, XCR1, 0x0040);
    b.wr16(&mut p, SRGR1, 4);
    p
}

#[test]
fn words_go_out_one_after_another_and_the_status_follows() {
    let mut b = Bench::new("omap1");
    let mut p = port(&mut b);
    assert_eq!(b.rd16(&mut p, SPCR2) & u32::from(RDY | FULL), 0, "in reset");
    b.wr16(&mut p, SPCR2, u32::from(GRST | RST));
    assert_eq!(
        (b.rd16(&mut p, SPCR2) & u32::from(RDY | FULL), b.fab.raises(TX)),
        (u32::from(RDY), 1)
    );
    b.wr16(&mut p, DXR1, 0xA5F0);
    assert_eq!(p.take_out(), Some(Word { data: 0xA5F0, bits: 16 }));
    assert_eq!(b.rd16(&mut p, SPCR2) & u32::from(RDY | FULL), u32::from(RDY | FULL));
    b.wr16(&mut p, DXR1, 0x0001);
    assert_eq!(
        b.rd16(&mut p, SPCR2) & u32::from(RDY | FULL),
        u32::from(FULL),
        "one waits behind it"
    );
    assert_eq!(p.next_due(), Time(16 * 5));
    let mut twin = port(&mut b);
    round_trip("mcbsp", &mut p, &mut twin);
    b.advance(&mut p, 80);
    assert_eq!(p.take_out(), Some(Word { data: 1, bits: 16 }));
    b.advance(&mut p, 160);
    assert_eq!(
        (b.rd16(&mut p, SPCR2) & u32::from(RDY | FULL), p.next_due()),
        (u32::from(RDY), Time::NEVER)
    );
}

#[test]
fn a_long_word_takes_both_halves() {
    let mut b = Bench::new("omap1");
    let mut p = port(&mut b);
    b.wr16(&mut p, XCR1, 4 << 5);
    b.wr16(&mut p, SPCR2, u32::from(GRST | RST));
    b.wr16(&mut p, DXR2, 0xFF12);
    b.wr16(&mut p, DXR1, 0x3456);
    assert_eq!(
        p.take_out(),
        Some(Word {
            data: 0x12_3456,
            bits: 24
        })
    );
}

#[test]
fn a_port_without_its_clock_or_in_reset_sends_nothing() {
    let mut b = Bench::new("omap1");
    let mut p = port(&mut b);
    b.wr16(&mut p, PCR, 0);
    b.wr16(&mut p, SPCR2, u32::from(GRST | RST));
    b.wr16(&mut p, DXR1, 7);
    assert_eq!(p.take_out(), None);
    b.wr16(&mut p, PCR, u32::from(CLKXM));
    assert_eq!(
        p.take_out(),
        Some(Word { data: 7, bits: 16 }),
        "it waited for the clock"
    );
}

#[test]
fn a_serial_master_gets_the_devices_word_as_its_own_ends() {
    let mut b = Bench::new("omap1");
    let mut p = port(&mut b);
    b.wr16(&mut p, SPCR1, u32::from(CLKSTP | RST));
    b.wr16(&mut p, SPCR2, u32::from(GRST | RST));
    for (out, back) in [(0x8001, 0x1111), (0x8002, 0x2222)] {
        b.wr16(&mut p, DXR1, out);
        assert!(p.take_out().is_some());
        p.answer(back);
        let due = p.next_due().0;
        b.advance(&mut p, due);
    }
    assert_eq!(b.fab.raises(RX), 1);
    assert_eq!(
        b.rd16(&mut p, SPCR1) & u32::from(RDY | FULL),
        u32::from(RDY | FULL),
        "the second one was lost"
    );
    assert_eq!(b.rd16(&mut p, DRR1), 0x1111);
    assert_eq!(b.rd16(&mut p, SPCR1) & u32::from(RDY | FULL), 0);
}
