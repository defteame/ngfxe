// SPDX-License-Identifier: MPL-2.0

//! UART3's infrared.

use ngfxe_device_bench::{Bench, round_trip};
use ngfxe_digest::crc::crc16_x25;
use ngfxe_emu_core::{ClockDomain, LinkItem, NetId, Time, Timed};
use ngfxe_ip_omap::omap1::uart::sir::{
    ACREG, BLR, EBLR, MDR2, MODE, RESUME, SCT, SFLSR, SFREGH, SFREGL, control, event, fault, line,
};
use ngfxe_ip_omap::omap1::uart::{
    DIV_EN, FIFO, FIFO_EN, IER, IIR, LCR, LSR, MDR1, OSC_12M_SEL, RHR, RX_FIFO_CLEAR, Uart, UartNets,
};

const IRQ: u16 = 1;
/// A character at divisor 1 and a clock a tick: ten bits of 16.
const CHAR: u64 = 160;
const BOF: u8 = 0xC0;
const EOF: u8 = 0xC1;
const ESCAPE: u8 = 0x7D;

/// UART3 in the mode, `mdr1` beside it, frames opened by one BOF, received ones up to 256 bytes with their checksum.
fn lit(b: &mut Bench, mdr1: u8) -> Uart {
    let nets = UartNets {
        irq: Some(NetId(IRQ)),
        ..UartNets::default()
    };
    let mut u = Uart::new(nets).with_infrared();
    u.set_clock(ClockDomain::new(1, 1), Time(b.t), &mut b.cx.fx);
    b.wr(&mut u, LCR, 1, u32::from(DIV_EN));
    b.wr(&mut u, RHR, 1, 1);
    b.wr(&mut u, IER, 1, 0);
    b.wr(&mut u, LCR, 1, 3);
    b.wr(&mut u, IIR, 1, u32::from(FIFO_EN));
    b.wr(&mut u, BLR, 1, 0);
    b.wr(&mut u, EBLR, 1, 1);
    b.wr(&mut u, SFREGL, 1, 1);
    b.wr(&mut u, SFREGH, 1, 1);
    b.wr(&mut u, MDR1, 1, u32::from(mdr1 | MODE));
    assert!(u.runs() && u.in_sir());
    u
}

/// The character that starts.
fn out_of(u: &mut Uart) -> Option<u8> {
    let LinkItem::Char { data, ticks, .. } = u.take_out()? else {
        panic!("the light carries characters");
    };
    assert_eq!(u64::from(ticks), CHAR);
    Some(data as u8)
}

/// What the light carries until the transmitter rests.
fn sent(b: &mut Bench, u: &mut Uart) -> Vec<u8> {
    let mut out = Vec::new();
    while let Some(c) = out_of(u) {
        out.push(c);
        b.t += CHAR;
        let t = b.t;
        b.advance(u, t);
    }
    out
}

/// `data` between the marks, its checksum `off` by so much.
fn frame(data: &[u8], off: u16) -> Vec<u8> {
    let sum = crc16_x25(data) ^ off;
    let mut out = vec![BOF];
    for &b in data.iter().chain(&sum.to_le_bytes()) {
        if matches!(b, BOF | EOF | ESCAPE) {
            out.extend([ESCAPE, b ^ 0x20]);
        } else {
            out.push(b);
        }
    }
    out.push(EOF);
    out
}

fn hear(b: &mut Bench, u: &mut Uart, light: &[u8]) {
    for &c in light {
        b.t += CHAR;
        u.receive(u16::from(c), 0, Time(b.t), &mut b.cx.fx);
        b.drain();
    }
}

/// The next status: its frame's length and its faults, taken off.
fn status(b: &mut Bench, u: &mut Uart) -> (u32, u8) {
    let n = b.rd(u, SFREGH, 1) << 8 | b.rd(u, SFREGL, 1);
    (n, b.rd(u, SFLSR, 1) as u8)
}

/// The receive FIFO's bytes, until `LSR` has none.
fn bytes(b: &mut Bench, u: &mut Uart) -> Vec<u8> {
    let mut out = Vec::new();
    while b.rd(u, LSR, 1) as u8 & line::RX_FIFO_E == 0 {
        out.push(b.rd(u, RHR, 1) as u8);
    }
    out
}

#[test]
fn a_frame_leaves_between_its_marks_once_it_is_asked_for() {
    let mut b = Bench::new("omap1");
    let mut u = lit(&mut b, SCT);
    let data = [0x01, BOF, ESCAPE, 0x41, EOF];
    b.wr(&mut u, IER, 1, u32::from(event::UNDERRUN | event::LAST | event::EOF));
    b.wr(&mut u, EBLR, 1, 3);
    b.wr(&mut u, SFLSR, 1, data.len() as u32);
    for c in data {
        b.wr(&mut u, RHR, 1, u32::from(c));
    }
    assert_eq!(u.take_out(), None, "the bytes alone start nothing");
    b.wr(&mut u, ACREG, 1, u32::from(control::SCTX_EN));
    assert_eq!(b.rd(&mut u, ACREG, 1), 0, "the bit clears itself");
    let mut want = vec![0xFF, 0xFF];
    want.extend(frame(&data, 0));
    assert_eq!(want[3..8], [0x01, ESCAPE, 0xE0, ESCAPE, 0x5D]);
    let half = want.len() / 2;
    let mut out = Vec::new();
    for _ in 0..half {
        out.push(out_of(&mut u).expect("a character"));
        assert!(!b.fab.is_pending(IRQ));
        b.t += CHAR;
        let t = b.t;
        b.advance(&mut u, t);
    }
    // a state taken inside the frame goes on with it
    out.push(out_of(&mut u).expect("a character"));
    let mut twin = lit(&mut b, SCT);
    u.take_frame_moved();
    twin.take_frame_moved();
    round_trip("sir", &mut u.sir, &mut twin.sir);
    round_trip("uart", &mut u, &mut twin);
    b.t += CHAR;
    let t = b.t;
    b.advance(&mut u, t);
    out.extend(sent(&mut b, &mut u));
    assert_eq!(out, want);
    assert_eq!(
        (b.rd(&mut u, IIR, 1), b.fab.is_pending(IRQ)),
        (0, false),
        "it has no end"
    );
    // the other opening: BOFs all through
    b.wr(&mut u, BLR, 1, 0x40);
    b.wr(&mut u, SFLSR, 1, 0);
    b.wr(&mut u, ACREG, 1, u32::from(control::SCTX_EN));
    assert_eq!(sent(&mut b, &mut u), [BOF, BOF, BOF, 0, 0, EOF]);
}

#[test]
fn a_frame_that_runs_out_of_bytes_ends_wrong_and_the_next_waits_for_the_resume() {
    let mut b = Bench::new("omap1");
    let mut u = lit(&mut b, 0);
    b.wr(&mut u, IER, 1, u32::from(event::UNDERRUN));
    b.wr(&mut u, SFLSR, 1, 4);
    for c in [0x10, 0x20] {
        b.wr(&mut u, RHR, 1, c);
    }
    assert_eq!(sent(&mut b, &mut u), frame(&[0x10, 0x20], 0xFFFF));
    for _ in 0..2 {
        assert_eq!(
            b.rd(&mut u, IIR, 1) as u8,
            event::UNDERRUN,
            "its read does not end this one"
        );
    }
    for c in 1..5 {
        b.wr(&mut u, RHR, 1, c);
    }
    assert_eq!(u.take_out(), None);
    assert_eq!(b.rd(&mut u, RESUME, 1), 0);
    assert_eq!(sent(&mut b, &mut u), frame(&[1, 2, 3, 4], 0));
    // with the underrun off the frame waits for its next byte
    b.wr(&mut u, ACREG, 1, u32::from(control::DIS_TX_UNDERRUN));
    b.wr(&mut u, RHR, 1, 1);
    assert_eq!(sent(&mut b, &mut u), [BOF, 1]);
    for c in 2..5 {
        b.wr(&mut u, RHR, 1, c);
    }
    assert_eq!(sent(&mut b, &mut u), frame(&[1, 2, 3, 4], 0)[2..]);
}

#[test]
fn a_received_frame_leaves_its_bytes_and_a_status() {
    let mut b = Bench::new("omap1");
    let mut u = lit(&mut b, 0);
    b.wr(&mut u, IER, 1, u32::from(event::LAST | event::OVERRUN));
    let empty = line::THR_EMPTY | line::STS_FIFO_E | line::RX_FIFO_E;
    assert_eq!(b.rd(&mut u, LSR, 1) as u8, empty);
    let data = [0x3F, ESCAPE, BOF, 0x55, EOF];
    hear(&mut b, &mut u, &[0xFF, 0x33]);
    let light = frame(&data, 0);
    hear(&mut b, &mut u, &light[..light.len() - 1]);
    assert_eq!((usize::from(u.rx_n), b.fab.is_pending(IRQ)), (data.len() + 2, false));
    hear(&mut b, &mut u, &[EOF]);
    assert!(b.fab.is_pending(IRQ));
    assert_eq!(b.rd(&mut u, IIR, 1) as u8, event::LAST);
    assert!(!b.fab.is_pending(IRQ));
    assert_eq!(b.rd(&mut u, LSR, 1) as u8, line::THR_EMPTY);
    let mut got = Vec::new();
    for _ in 0..data.len() + 2 {
        assert_eq!(b.rd(&mut u, LSR, 1) as u8 & line::RX_LAST_BYTE, 0);
        got.push(b.rd(&mut u, RHR, 1) as u8);
    }
    let last = line::THR_EMPTY | line::RX_FIFO_E | line::RX_LAST_BYTE;
    assert_eq!(b.rd(&mut u, LSR, 1) as u8, last, "told once");
    assert_eq!(b.rd(&mut u, LSR, 1) as u8, last & !line::RX_LAST_BYTE);
    let mut want = data.to_vec();
    want.extend(crc16_x25(&data).to_le_bytes());
    assert_eq!(got, want);
    assert_eq!(status(&mut b, &mut u), (data.len() as u32 + 2, 0));
    assert_eq!(b.rd(&mut u, LSR, 1) as u8, empty);
    assert_eq!(u.next_due(), Time::NEVER, "the mode has no time-out");
}

#[test]
fn a_frames_faults_stand_in_its_status() {
    let mut b = Bench::new("omap1");
    let mut u = lit(&mut b, 0);
    b.wr(&mut u, IER, 1, u32::from(event::LINE));
    hear(&mut b, &mut u, &frame(&[1, 2, 3], 0));
    assert!(!b.fab.is_pending(IRQ));
    hear(&mut b, &mut u, &frame(&[1, 2, 3], 1));
    hear(&mut b, &mut u, &[BOF, 1, 2, ESCAPE, EOF]);
    // broken off by the next one's beginning
    hear(&mut b, &mut u, &[BOF, 1, 2, 3, 4]);
    hear(&mut b, &mut u, &frame(&[5], 0));
    // up to four bytes with the checksum
    b.wr(&mut u, SFREGL, 1, 4);
    b.wr(&mut u, SFREGH, 1, 0);
    hear(&mut b, &mut u, &frame(&[1, 2], 0));
    hear(&mut b, &mut u, &frame(&[1, 2, 3], 0));
    assert_eq!(b.rd(&mut u, IIR, 1) as u8, event::LINE);
    for (want, bit) in [
        ((5, 0), 0),
        ((5, fault::CRC), line::CRC),
        ((2, fault::ABORT), line::ABORT),
        ((4, fault::ABORT), line::ABORT),
        ((3, 0), 0),
        ((4, 0), 0),
        ((4, fault::LONG), line::LONG),
    ] {
        assert_eq!(b.rd(&mut u, LSR, 1) as u8 & (line::CRC | line::ABORT | line::LONG), bit);
        assert_eq!(status(&mut b, &mut u), want);
    }
    assert!(!b.fab.is_pending(IRQ), "the last status is off");
    assert_eq!(status(&mut b, &mut u), (0, 0));
}

#[test]
fn a_full_fifo_ends_the_frame_and_the_receiver_until_the_resume() {
    let mut b = Bench::new("omap1");
    let mut u = lit(&mut b, 0);
    b.wr(&mut u, IER, 1, u32::from(event::OVERRUN));
    hear(&mut b, &mut u, &frame(&[0x11; FIFO], 0));
    assert_eq!(b.rd(&mut u, IIR, 1) as u8, event::OVERRUN);
    hear(&mut b, &mut u, &frame(&[7], 0));
    assert_eq!(status(&mut b, &mut u), (FIFO as u32, fault::OVERRUN));
    assert_eq!(status(&mut b, &mut u), (0, 0), "the frame behind it is not heard");
    b.wr(&mut u, IIR, 1, u32::from(FIFO_EN | RX_FIFO_CLEAR));
    b.rd(&mut u, RESUME, 1);
    assert!(!b.fab.is_pending(IRQ));
    hear(&mut b, &mut u, &frame(&[7], 0));
    assert_eq!(status(&mut b, &mut u), (3, 0));
    assert_eq!(bytes(&mut b, &mut u)[0], 7);
}

#[test]
fn eight_statuses_wait_and_ask_at_their_level() {
    let mut b = Bench::new("omap1");
    let mut u = lit(&mut b, 0);
    b.wr(&mut u, IER, 1, u32::from(event::STATUS));
    b.wr(&mut u, MDR2, 1, 1 << 1);
    for n in 0..8 {
        assert_eq!(b.fab.is_pending(IRQ), n >= 4, "{n} statuses");
        hear(&mut b, &mut u, &frame(&[n], 0));
    }
    assert_ne!(b.rd(&mut u, LSR, 1) as u8 & line::STS_FIFO_FULL, 0);
    b.wr(&mut u, BLR, 1, 0x80);
    assert_ne!(b.rd(&mut u, LSR, 1) as u8 & line::STS_FIFO_E, 0);
    assert!(!b.fab.is_pending(IRQ));
}

#[test]
fn a_receiver_that_is_off_hears_nothing() {
    let mut b = Bench::new("omap1");
    let mut u = lit(&mut b, 0);
    assert!(!u.sir.lit());
    b.wr(&mut u, ACREG, 1, u32::from(control::SD_MOD | control::DIS_IR_RX));
    assert!(u.sir.lit());
    hear(&mut b, &mut u, &frame(&[1], 0));
    assert_eq!((status(&mut b, &mut u), u.rx_n), ((0, 0), 0));
}

#[test]
fn the_12_mhz_selection_divides_by_six_and_a_half_more() {
    let mut b = Bench::new("omap1");
    let mut u = lit(&mut b, 0);
    b.wr(&mut u, OSC_12M_SEL, 1, 1);
    // 12 MHz over 6.5 and 16: 115,200 bit/s with the divisor 1, 9,600 with 12
    for divisor in [1, 12] {
        b.wr(&mut u, LCR, 1, u32::from(DIV_EN));
        b.wr(&mut u, RHR, 1, divisor);
        b.wr(&mut u, LCR, 1, 3);
        assert_eq!(u.char_ticks(), 10 * 104 * divisor);
    }
}

#[test]
fn the_other_uarts_have_no_such_mode() {
    let mut b = Bench::new("omap1");
    let mut u = Uart::new(UartNets::default());
    u.set_clock(ClockDomain::new(1, 1), Time(b.t), &mut b.cx.fx);
    b.wr(&mut u, MDR1, 1, u32::from(MODE | SCT));
    b.wr(&mut u, EBLR, 1, 11);
    assert_eq!((b.rd(&mut u, EBLR, 1), b.rd(&mut u, MDR1, 1)), (0, u32::from(MODE)));
    assert!(!u.in_sir() && !u.runs());
}
