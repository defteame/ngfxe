// SPDX-License-Identifier: MPL-2.0

//! The multichannel serial interfaces: frames as the master and as the slave, and how software serves them.

use ngfxe_device_bench::{Bench, round_trip};
use ngfxe_emu_core::{ClockDomain, NetId, Time, Timed};
use ngfxe_ip_omap::omap1::mcsi::{
    CHANNELS, CLOCK, CONTROL, ENABLE, INTERRUPTS, MAIN, MASTER, MULTI, Mcsi, McsiNets, OVER, RX, RX_DMA, STATUS,
    SW_RESET, TX, TX_DMA, USED, status,
};

const TX_IRQ: u16 = 1;
const RX_IRQ: u16 = 2;
const ERROR_IRQ: u16 = 3;
const MPU_IRQ: u16 = 4;
const TX_ASKS: u16 = 5;
const RX_ASKS: u16 = 6;
/// Ticks of the 12 MHz clock.
const TICKS: u64 = 10;
/// `INTERRUPTS_REG`: the receiver's, the transmitter's and the frame error's interrupt let through.
const ON: [u32; 3] = [1 << 8, 1 << 9, 1 << 10];

fn port() -> Mcsi {
    let mut m = Mcsi::new(McsiNets {
        dsp: [TX_IRQ, RX_IRQ, ERROR_IRQ].map(|n| Some(NetId(n))),
        mpu: Some(NetId(MPU_IRQ)),
        tx_dma: Some(NetId(TX_ASKS)),
        rx_dma: Some(NetId(RX_ASKS)),
    });
    m.set_clock(ClockDomain::new(TICKS, 1), Time(0));
    m
}

/// Sets registers of `m` in turn.
fn set(b: &mut Bench, m: &mut Mcsi, regs: &[(u32, u32)]) {
    for &(off, v) in regs {
        b.wr16(m, off, v);
    }
}

/// One channel's word of a frame.
fn one(word: u16) -> [u16; CHANNELS] {
    let mut words = [0; CHANNELS];
    words[0] = word;
    words
}

/// The 9500's port for a Bluetooth chip, as its DSP sets it: 16 bits at 240 kHz with 14 clocks to spare, 8,000 frames a
/// second.
#[test]
fn a_master_makes_eight_thousand_frames_a_second() {
    let mut b = Bench::new("omap1");
    let mut m = port();
    set(
        &mut b,
        &mut m,
        &[
            (CONTROL, 0),
            (MAIN, 0x004F),
            (INTERRUPTS, 0x0200 | ON[0]),
            (OVER, 0x000E),
            (CLOCK, 0x0032),
            (STATUS, 0x0015),
            (TX, 0x1234),
        ],
    );
    assert_eq!((m.next_due(), m.drives()), (Time::NEVER, None));
    b.t = 77;
    set(&mut b, &mut m, &[(CONTROL, ENABLE.into())]);
    assert_eq!(m.drives(), ClockDomain::new(50 * TICKS, 1));
    let (bit, frame) = (50 * TICKS, 1_500 * TICKS);
    for n in 0..3u16 {
        let sync = 77 + u64::from(n) * frame;
        b.advance(&mut m, sync);
        let f = m.take_frame().unwrap();
        assert_eq!((f.at, f.words[0]), (Time(sync), 0x1234 + n));
        assert_eq!(m.take_frame(), None);
        m.hear(one(0x4000 + n));
        assert_eq!(m.next_due(), Time(sync + 2 * bit), "a clock after the word's start");
        b.advance(&mut m, sync + 2 * bit);
        assert!(b.fab.is_pending(TX_IRQ) && b.fab.is_pending(MPU_IRQ));
        set(
            &mut b,
            &mut m,
            &[(TX, 0x1235 + u32::from(n)), (STATUS, status::TX_READY.into())],
        );
        assert!(!b.fab.is_pending(TX_IRQ) && !b.fab.is_pending(MPU_IRQ));
        b.advance(&mut m, sync + 18 * bit);
        assert!(b.fab.is_pending(RX_IRQ));
        assert_eq!(b.rd16(&mut m, RX), 0x4000 + u32::from(n));
        assert_eq!(b.rd16(&mut m, STATUS), u32::from(status::RX_READY));
        set(&mut b, &mut m, &[(STATUS, status::RX_READY.into())]);
        assert!(!b.fab.is_pending(RX_IRQ));
        assert_eq!(m.next_due(), Time(sync + frame));
    }
    let mut twin = port();
    round_trip("mcsi", &mut m, &mut twin);
    set(&mut b, &mut m, &[(CONTROL, 0)]);
    assert_eq!((m.next_due(), m.n_frames), (Time::NEVER, 3));
}

/// The 9500's port for its modem: a slave of 16 bits, the receiver by DMA.
#[test]
fn a_slave_takes_the_far_sides_frames_and_asks_the_dma() {
    let mut b = Bench::new("omap1");
    let mut m = port();
    let bit = ClockDomain::new(23, 1).unwrap();
    set(
        &mut b,
        &mut m,
        &[(MAIN, u32::from(RX_DMA) | 0xF), (INTERRUPTS, ON[0]), (TX, 7)],
    );
    assert_eq!(m.come(Time(0), bit, one(1), &mut b.cx.fx), None, "not enabled");
    set(&mut b, &mut m, &[(CONTROL, ENABLE.into())]);
    for n in 1..=2u16 {
        let t = 5_000 * u64::from(n);
        let f = m.come(Time(t), bit, one(100 + n), &mut b.cx.fx).unwrap();
        assert_eq!(f.words[0], 7, "the same word where no new one was written");
        b.advance(&mut m, t + 18 * 23);
        assert_eq!(b.fab.raises(RX_ASKS), n.into());
        assert_eq!(b.rd16(&mut m, RX), u32::from(100 + n));
    }
    let shown = b.rd16(&mut m, STATUS) as u16;
    assert_eq!(shown & status::RX_READY, 0, "no flag beside the DMA's request");
    assert_eq!(shown & status::TX_UNDERFLOW, status::TX_UNDERFLOW);
    assert_eq!(shown & 3, status::FRAME_ERROR | status::LONG, "16 clocks were set");
    assert_eq!(b.fab.raises(RX_IRQ) + b.fab.raises(ERROR_IRQ), 0);
    set(&mut b, &mut m, &[(STATUS, 0x3F)]);
    assert_eq!(b.rd16(&mut m, STATUS), 0);
}

#[test]
fn a_word_not_read_is_an_overflow_and_a_short_frame_an_error() {
    let mut b = Bench::new("omap1");
    let mut m = port();
    let bit = ClockDomain::new(10, 1).unwrap();
    set(
        &mut b,
        &mut m,
        &[
            (MAIN, 7),
            (OVER, 12),
            (INTERRUPTS, ON[0] | ON[2]),
            (CONTROL, ENABLE.into()),
        ],
    );
    let mut frames = [
        (1_000, 0xAB12, 0),
        (1_200, 0xCD34, 0),
        (1_390, 0xEF56, status::FRAME_ERROR),
    ]
    .into_iter();
    let (t, word, _) = frames.next().unwrap();
    m.come(Time(t), bit, one(word), &mut b.cx.fx);
    for (t, word, error) in frames {
        m.come(Time(t), bit, one(word), &mut b.cx.fx);
        assert_eq!(m.value(STATUS) & 3, error, "at {t}");
    }
    b.advance(&mut m, 2_000);
    b.drain();
    assert!(b.fab.is_pending(ERROR_IRQ) && b.fab.is_pending(RX_IRQ));
    assert_eq!(b.rd16(&mut m, RX), 0xEF00, "eight bits, the high ones");
    let all = status::RX_READY | status::RX_OVERFLOW;
    assert_eq!(m.value(STATUS) & all, all);
    set(&mut b, &mut m, &[(STATUS, status::RX_READY.into())]);
    assert_eq!(m.value(STATUS) & all, 0);
    assert!(b.fab.is_pending(MPU_IRQ), "the error's still stands");
    set(&mut b, &mut m, &[(CONTROL, SW_RESET.into())]);
    assert!(!b.fab.is_pending(ERROR_IRQ) && !b.fab.is_pending(MPU_IRQ));
    assert_eq!((m.value(STATUS), m.value(MAIN), m.value(CONTROL)), (0, 7, SW_RESET));
}

/// Sixteen channels: those not used send and take nothing, the DMA is asked at the last one used, an interrupt comes at
/// the channel it names; and nothing of it can be set while the port runs.
#[test]
fn a_frame_of_sixteen_channels() {
    for dma in [false, true] {
        let mut b = Bench::new("omap1");
        let mut m = port();
        let by = if dma { TX_DMA | RX_DMA } else { 0 };
        set(
            &mut b,
            &mut m,
            &[
                (MAIN, u32::from(by | MASTER | MULTI) | 3),
                (INTERRUPTS, ON[0] | ON[1] | 1 << 4 | 2),
                (USED, 0b10_0110),
                (CLOCK, 2),
            ],
        );
        for n in 0..CHANNELS as u32 {
            b.wr16(&mut m, TX + 2 * n, 0x1111 * n + 0xF);
        }
        set(&mut b, &mut m, &[(CONTROL, ENABLE.into()), (USED, 0xFFFF)]);
        assert_eq!(m.value(USED), 0b10_0110, "held while the port runs");
        b.advance(&mut m, 0);
        let mut want = [0; CHANNELS];
        (want[1], want[2], want[5]) = (0x1000, 0x2000, 0x5000);
        assert_eq!(m.take_frame().map(|f| f.words), Some(want), "four bits of each");
        m.hear([0x7FFF; CHANNELS]);
        let bit = 2 * TICKS;
        let (tx, rx) = if dma {
            (5 * 4 + 2, 6 * 4 + 2)
        } else {
            (4 + 2, 3 * 4 + 2)
        };
        assert_eq!(m.next_due(), Time(tx * bit));
        b.advance(&mut m, tx * bit);
        assert_eq!(m.next_due(), Time(rx * bit));
        b.advance(&mut m, rx * bit);
        let asked = [TX_ASKS, RX_ASKS, TX_IRQ, RX_IRQ].map(|n| b.fab.raises(n));
        assert_eq!(asked, if dma { [1, 1, 0, 0] } else { [0, 0, 1, 1] });
        assert_eq!([m.value(RX + 2), m.value(RX + 4), m.value(RX + 6)], [0x7000, 0x7000, 0]);
        assert_eq!(m.value(RX + 2 + 2 * CHANNELS as u32), 0, "no register");
        assert_eq!(m.next_due(), Time(64 * bit));
    }
}
