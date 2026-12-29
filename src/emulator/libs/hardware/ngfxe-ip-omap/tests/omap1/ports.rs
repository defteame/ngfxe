// SPDX-License-Identifier: MPL-2.0

//! The mailboxes and the buffered serial ports.

use ngfxe_device_bench::{Bench, round_trip};
use ngfxe_emu_bus::Device;
use ngfxe_emu_core::{ClockDomain, NetId, ResetKind, Time, Timed};
use ngfxe_ip_omap::omap1::mailbox::{Mailbox, Part, TO_MPU};
use ngfxe_ip_omap::omap1::mcbsp::{
    CLKSTP, CLKXM, DRR1, DXR1, DXR2, FULL, Far, GRST, Mcbsp, McbspNets, PCR, PHASE, RCR1, RCR2, RDY, RST, SPCR1, SPCR2,
    SRGR1, Word, XCR1, XCR2,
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

/// A word that begins a frame, at `at`.
const fn word(data: u32, bits: u8, at: u64) -> Word {
    Word {
        data,
        bits,
        first: true,
        at: Time(at),
    }
}

/// The word that went out and its length.
fn sent(p: &mut Mcbsp) -> Option<(u32, u8)> {
    p.take_out().map(|w| (w.data, w.bits))
}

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
    assert_eq!(sent(&mut p), Some((0xA5F0, 16)));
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
    assert_eq!(sent(&mut p), Some((1, 16)));
    b.advance(&mut p, 160);
    assert_eq!(
        (b.rd16(&mut p, SPCR2) & u32::from(RDY | FULL), p.next_due()),
        (u32::from(RDY), Time::NEVER)
    );
}

/// The last word sent stays in the register until the next is written, over the transmitter's reset too.
#[test]
fn a_master_still_holds_the_word_it_sent_last() {
    let mut b = Bench::new("omap1");
    let mut p = port(&mut b);
    assert_eq!(p.last_word(), None);
    b.wr16(&mut p, DXR1, 0xA5F0);
    assert_eq!(p.last_word(), None, "it waits for the transmitter");
    b.wr16(&mut p, SPCR2, u32::from(GRST | RST));
    assert_eq!((sent(&mut p), p.last_word()), (Some((0xA5F0, 16)), Some((0xA5F0, 16))));
    b.wr16(&mut p, DXR1, 0x0001);
    assert_eq!(p.last_word(), None, "the next waits behind it");
    b.advance(&mut p, 80);
    assert_eq!((sent(&mut p), p.last_word()), (Some((1, 16)), Some((1, 16))));
    b.advance(&mut p, 160);
    b.wr16(&mut p, SPCR2, 0);
    assert_eq!(p.last_word(), Some((1, 16)));
}

#[test]
fn a_long_word_takes_both_halves() {
    let mut b = Bench::new("omap1");
    let mut p = port(&mut b);
    b.wr16(&mut p, XCR1, 4 << 5);
    b.wr16(&mut p, SPCR2, u32::from(GRST | RST));
    b.wr16(&mut p, DXR2, 0xFF12);
    b.wr16(&mut p, DXR1, 0x3456);
    assert_eq!(sent(&mut p), Some((0x12_3456, 24)));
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
    assert_eq!(sent(&mut p), Some((7, 16)), "it waited for the clock");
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

/// A frame of the far side's in ticks, its bit clock 1.
const FRAME: u64 = 250;

/// A port whose far side is the master, as the 9500's audio codec is: a frame out is a word of 32 bits, one in is two
/// phases of a word of 16.
fn follower(b: &mut Bench) -> Mcbsp {
    let mut p = Mcbsp::new(McbspNets {
        tx_dma: Some(NetId(TX)),
        rx_dma: Some(NetId(RX)),
        ..McbspNets::default()
    });
    for (r, v) in [
        (PCR, 3),
        (RCR1, 0x0040),
        (RCR2, PHASE | 0x0041),
        (XCR1, 0x00A0),
        (XCR2, 0x0041),
    ] {
        b.wr16(&mut p, r, u32::from(v));
    }
    p
}

/// The far side's clocks.
fn far() -> Far {
    let frame = ClockDomain::new(FRAME, 1);
    Far {
        bit: ClockDomain::new(1, 1),
        tx: frame,
        rx: frame,
    }
}

fn long(b: &mut Bench, p: &mut Mcbsp, v: u32) {
    b.wr16(p, DXR2, v >> 16);
    b.wr16(p, DXR1, v & 0xFFFF);
}

#[test]
fn a_word_starts_at_the_far_sides_frame_and_frees_the_register() {
    let mut b = Bench::new("omap1");
    let mut p = follower(&mut b);
    b.t = 10;
    b.wr16(&mut p, SPCR2, u32::from(RST));
    assert_eq!(b.fab.raises(TX), 1, "the first event comes with the enable");
    long(&mut b, &mut p, 0x1111_2222);
    assert_eq!((b.fab.raises(TX), p.next_due()), (1, Time::NEVER), "no clock yet");
    p.set_far(far(), Time(b.t), &mut b.cx.fx);
    b.drain();
    assert_eq!(b.fab.raises(TX), 2, "in the shift register");
    long(&mut b, &mut p, 0x3333_4444);
    assert_eq!((p.take_out(), p.next_due()), (None, Time(FRAME)));
    let mut twin = follower(&mut b);
    twin.far = far();
    round_trip("mcbsp", &mut p, &mut twin);
    b.advance(&mut p, FRAME);
    assert_eq!(p.take_out(), Some(word(0x1111_2222, 32, FRAME)));
    assert_eq!((b.fab.raises(TX), p.next_due()), (3, Time(2 * FRAME)));
    b.advance(&mut p, 2 * FRAME);
    assert_eq!(p.take_out(), Some(word(0x3333_4444, 32, 2 * FRAME)));
    assert_eq!(p.next_due(), Time::NEVER, "nothing to send: the line repeats");
    // a word between two frames waits for the next
    b.t = 3 * FRAME + 7;
    long(&mut b, &mut p, 5);
    assert_eq!(p.next_due(), Time(4 * FRAME));
    b.wr16(&mut p, SPCR2, 0);
    assert_eq!(p.next_due(), Time::NEVER, "in reset");
}

/// What [`Mcbsp::steady`] says of the words to come, in one word a frame and in two: none starts sooner, and no two
/// closer to each other.
#[test]
fn the_words_to_come_are_known_while_none_is_missing() {
    for (lengths, words) in [(0x00A0, 1), (0x0140, 2)] {
        let mut b = Bench::new("omap1");
        let mut p = follower(&mut b);
        p.set_far(far(), Time(b.t), &mut b.cx.fx);
        b.t = 10;
        b.wr16(&mut p, XCR1, lengths);
        b.wr16(&mut p, SPCR2, u32::from(RST));
        assert_eq!(p.steady(1), None, "nothing to send");
        long(&mut b, &mut p, 0);
        assert_eq!(p.steady(1), None, "a pause follows");
        long(&mut b, &mut p, 1);
        let known: Vec<_> = (1..=6).map(|n| p.steady(n).expect("no pause")).collect();
        let mut starts = Vec::new();
        for n in 2..8 {
            let due = p.next_due().0;
            b.advance(&mut p, due);
            starts.push(p.take_out().expect("a word").at);
            long(&mut b, &mut p, n);
        }
        for (n, (k, at)) in known.iter().zip(&starts).enumerate() {
            assert!(
                k.by <= *at && at.0 < k.by.0 + FRAME,
                "word {n}: {k:?}, it started at {at:?}"
            );
        }
        let apart = starts.windows(2).map(|w| w[1].0 - w[0].0).min();
        assert!(apart.is_some_and(|t| known[0].apart <= t), "{words} a frame: {apart:?}");
    }
}

/// Whether the words to come interrupt the processors is said with them.
#[test]
fn a_port_says_whether_its_words_interrupt() {
    let mut b = Bench::new("omap1");
    let mut p = follower(&mut b);
    p.nets.tx_irq = Some(NetId(FIRST));
    p.set_far(far(), Time(b.t), &mut b.cx.fx);
    for (mode, told) in [(0, true), (3 << 4, false)] {
        b.wr16(&mut p, SPCR2, u32::from(RST | mode));
        long(&mut b, &mut p, 0);
        long(&mut b, &mut p, 0);
        assert_eq!(p.steady(1).map(|s| s.told), Some(told));
    }
}

#[test]
fn a_word_put_in_before_the_enable_asks_once_for_the_next() {
    // a DMA with a request kept from before the port's reset fills the register first
    let mut b = Bench::new("omap1");
    let mut p = follower(&mut b);
    p.set_far(far(), Time(b.t), &mut b.cx.fx);
    b.t = 10;
    long(&mut b, &mut p, 0x1111_2222);
    assert_eq!((b.fab.raises(TX), p.next_due()), (0, Time::NEVER), "in reset");
    b.wr16(&mut p, SPCR2, u32::from(RST));
    assert_eq!(
        (b.fab.raises(TX), p.next_due()),
        (1, Time(FRAME)),
        "one event for one free register"
    );
    long(&mut b, &mut p, 0x3333_4444);
    b.advance(&mut p, 2 * FRAME);
    assert_eq!(p.take_out(), Some(word(0x1111_2222, 32, FRAME)));
    assert_eq!(p.take_out(), Some(word(0x3333_4444, 32, 2 * FRAME)));
    assert_eq!(b.fab.raises(TX), 2);
}

#[test]
fn a_frames_further_words_follow_by_their_lengths() {
    let mut b = Bench::new("omap1");
    let mut p = follower(&mut b);
    // two words of 16 bits
    b.wr16(&mut p, XCR1, 1 << 8 | 0x40);
    p.set_far(far(), Time(0), &mut b.cx.fx);
    b.wr16(&mut p, SPCR2, u32::from(RST));
    b.wr16(&mut p, DXR1, 1);
    b.wr16(&mut p, DXR1, 2);
    b.advance(&mut p, FRAME);
    assert_eq!(p.take_out(), Some(word(1, 16, FRAME)));
    b.wr16(&mut p, DXR1, 3);
    assert_eq!(p.next_due(), Time(FRAME + 17), "after the delay and the first word");
    b.advance(&mut p, FRAME + 17);
    let second = Word {
        first: false,
        ..word(2, 16, FRAME + 17)
    };
    assert_eq!(p.take_out(), Some(second));
    assert_eq!(p.next_due(), Time(2 * FRAME));
    b.advance(&mut p, 2 * FRAME);
    assert_eq!(p.take_out(), Some(word(3, 16, 2 * FRAME)));
    // the second word comes too late: it is the next frame's first
    b.t = 2 * FRAME + 100;
    b.wr16(&mut p, DXR1, 4);
    b.advance(&mut p, 3 * FRAME);
    assert_eq!(p.take_out(), Some(word(4, 16, 3 * FRAME)));
}

#[test]
fn a_receiver_cuts_the_line_into_the_frames_words() {
    let mut b = Bench::new("omap1");
    let mut p = follower(&mut b);
    p.set_far(far(), Time(0), &mut b.cx.fx);
    assert_eq!(p.next_due(), Time::NEVER);
    b.wr16(&mut p, SPCR1, u32::from(RST));
    for n in 1..=2 {
        let t = n * FRAME;
        b.advance(&mut p, t);
        assert!(p.take_frame() && !p.take_frame());
        p.line(0x1234_5678_0000_0000);
        for (at, want) in [(17, 0x1234), (33, 0x5678)] {
            assert_eq!(p.next_due(), Time(t + at));
            b.advance(&mut p, t + at);
            assert_eq!(b.rd16(&mut p, DRR1), want);
        }
    }
    assert_eq!((b.fab.raises(RX), p.n_rx), (4, 4));
    // nobody reads: the second word is lost and the receiver waits
    b.advance(&mut p, 3 * FRAME + 33);
    assert_ne!(b.rd16(&mut p, SPCR1) & u32::from(FULL), 0);
    assert_eq!(p.next_due(), Time::NEVER);
    b.rd16(&mut p, DRR1);
    assert_eq!(p.next_due(), Time(4 * FRAME), "it starts again with a frame");
    p.set_far(Far::default(), Time(b.t), &mut b.cx.fx);
    assert_eq!(p.next_due(), Time::NEVER);
}

#[test]
fn the_generators_clock_leaves_the_chip_where_the_port_drives_it() {
    let mut b = Bench::new("omap1");
    let mut p = port(&mut b);
    assert_eq!(p.drives(), None, "the generator in reset");
    b.wr16(&mut p, SPCR2, u32::from(GRST));
    assert_eq!(p.drives(), ClockDomain::new(5, 1));
    b.wr16(&mut p, PCR, 0);
    assert_eq!(p.drives(), None);
}
