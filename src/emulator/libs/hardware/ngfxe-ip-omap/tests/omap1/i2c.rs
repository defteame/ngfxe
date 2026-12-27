// SPDX-License-Identifier: MPL-2.0

//! The I2C controller, against a device of registers at address `0x2D`.

use ngfxe_device_bench::{Bench, round_trip};
use ngfxe_emu_core::{ClockDomain, NetId, Time, Timed};
use ngfxe_ip_omap::omap1::i2c::{
    BUF, CNT, CON, DATA, I2c, I2cNets, IE, IV, Op, PSC, REV, SA, SCLH, SCLL, STAT, XDMA_EN, con, flag, status,
};

const IRQ: u16 = 1;
const TX_DMA: u16 = 2;
/// The device's address.
const ADDRESS: u8 = 0x2D;
/// Ticks an SCL period: (24 + 6 + 24 + 6) x (1 + 1).
const SCL: u64 = 120;

fn controller(b: &mut Bench) -> I2c {
    let mut i = I2c::new(I2cNets {
        irq: Some(NetId(IRQ)),
        tx_dma: Some(NetId(TX_DMA)),
        rx_dma: None,
    });
    i.clock = ClockDomain::new(1, 1);
    b.wr16(&mut i, PSC, 1);
    b.wr16(&mut i, SCLL, 24);
    b.wr16(&mut i, SCLH, 24);
    b.wr16(&mut i, SA, u32::from(ADDRESS));
    b.wr16(&mut i, CON, u32::from(con::EN));
    b.wr16(&mut i, IE, 0x1F);
    i
}

/// The device: what it was told, and the bytes it gives.
#[derive(Default)]
struct Chip {
    ops: Vec<Op>,
    gives: Vec<u8>,
}

impl Chip {
    /// The controller's operations answered, as a node does after each access and advance.
    fn serve(&mut self, i: &mut I2c) {
        while let Some(op) = i.take_op() {
            self.ops.push(op);
            match op {
                Op::Start { address, .. } => i.answer(address == ADDRESS, 0xFF),
                Op::Write(_) => i.answer(true, 0xFF),
                Op::Read { .. } => i.answer(true, self.gives.remove(0)),
                Op::Stop => {}
            }
        }
    }

    /// The controller brought to its next event.
    fn step(&mut self, b: &mut Bench, i: &mut I2c) {
        let due = i.next_due();
        assert_ne!(due, Time::NEVER);
        b.advance(i, due.0);
        self.serve(i);
    }
}

fn go(b: &mut Bench, i: &mut I2c, chip: &mut Chip, bits: u16) {
    b.wr16(i, CON, u32::from(con::EN | con::MST | con::STT | bits));
    chip.serve(i);
}

#[test]
fn three_bytes_go_out_between_a_start_and_a_stop() {
    let mut b = Bench::new("omap1");
    let mut i = controller(&mut b);
    let mut chip = Chip::default();
    assert_eq!(b.rd16(&mut i, REV), 0x11);
    b.wr16(&mut i, CNT, 3);
    go(&mut b, &mut i, &mut chip, con::TRX | con::STP);
    assert_ne!(b.rd16(&mut i, STAT) & u32::from(status::BB | flag::XRDY), 0);
    assert!(b.fab.is_pending(IRQ));
    assert_eq!(b.rd16(&mut i, IV), 5, "XRDY's code");
    assert!(!b.fab.is_pending(IRQ), "read, it asks no more");
    assert_ne!(b.rd16(&mut i, STAT) & u32::from(flag::XRDY), 0, "there is room still");
    b.wr16(&mut i, DATA, 0x2211);
    assert!(b.fab.is_pending(IRQ), "it asks for the third byte's word");
    assert_eq!(b.rd16(&mut i, IV), 5);
    b.wr16(&mut i, DATA, 0x0033);
    assert_eq!(b.rd16(&mut i, STAT) & u32::from(flag::XRDY), 0, "nothing more to send");
    assert!(!b.fab.is_pending(IRQ));
    assert_eq!(i.next_due(), Time(10 * SCL), "the start and the address");
    while i.next_due() != Time::NEVER {
        chip.step(&mut b, &mut i);
    }
    assert_eq!(b.t, (10 + 3 * 9) * SCL);
    assert_eq!(
        chip.ops,
        [
            Op::Start {
                address: ADDRESS,
                read: false
            },
            Op::Write(0x11),
            Op::Write(0x22),
            Op::Write(0x33),
            Op::Stop
        ]
    );
    assert_eq!(b.rd16(&mut i, IV), 3, "ARDY's code");
    assert_eq!((b.rd16(&mut i, IV), b.rd16(&mut i, STAT)), (0, 0));
    assert_eq!(b.rd16(&mut i, CON) & u32::from(con::MST | con::STP | con::STT), 0);
}

#[test]
fn a_register_is_read_with_a_start_after_a_start() {
    let mut b = Bench::new("omap1");
    let mut i = controller(&mut b);
    let mut chip = Chip {
        gives: vec![0xA1, 0xA2, 0xA3],
        ..Chip::default()
    };
    b.wr16(&mut i, CNT, 1);
    b.wr16(&mut i, DATA, 0x07);
    go(&mut b, &mut i, &mut chip, con::TRX);
    chip.step(&mut b, &mut i);
    chip.step(&mut b, &mut i);
    assert_eq!(b.rd16(&mut i, IV), 3);
    assert_ne!(b.rd16(&mut i, STAT) & u32::from(status::BB), 0, "the bus is held");
    b.wr16(&mut i, CNT, 3);
    go(&mut b, &mut i, &mut chip, con::STP);
    let mut got = Vec::new();
    while got.len() < 2 {
        chip.step(&mut b, &mut i);
        if b.rd16(&mut i, IV) == 4 {
            got.push(b.rd16(&mut i, DATA));
            assert_eq!(b.rd16(&mut i, STAT) & u32::from(status::SBD) != 0, got.len() == 2);
        }
    }
    assert_eq!(got, [0xA2A1, 0x00A3]);
    assert_eq!(
        chip.ops[2..],
        [
            Op::Start {
                address: ADDRESS,
                read: true
            },
            Op::Read { more: true },
            Op::Read { more: true },
            Op::Read { more: false },
            Op::Stop
        ]
    );
    assert_eq!(b.rd16(&mut i, IV), 3, "done once its last byte is read");
}

#[test]
fn a_received_byte_is_in_the_status_after_its_interrupt_was_read() {
    let mut b = Bench::new("omap1");
    let mut i = controller(&mut b);
    let mut chip = Chip {
        gives: vec![0xE0],
        ..Chip::default()
    };
    // as Symbian's driver: the events it wants, a byte, a stop
    b.wr16(&mut i, IE, u32::from(flag::NACK | flag::RRDY));
    b.wr16(&mut i, CNT, 1);
    go(&mut b, &mut i, &mut chip, con::STP);
    while !b.fab.is_pending(IRQ) {
        chip.step(&mut b, &mut i);
    }
    // its handler reads the status, then the vector; what it put off reads the status again
    assert_eq!(b.rd16(&mut i, IV), 4);
    assert!(!b.fab.is_pending(IRQ));
    assert_eq!(b.rd16(&mut i, STAT), u32::from(flag::RRDY));
    assert_eq!(b.rd16(&mut i, DATA), 0xE0);
    assert_eq!(
        b.rd16(&mut i, STAT),
        u32::from(flag::ARDY | status::SBD),
        "done, with one byte in the last word"
    );
    assert!(!b.fab.is_pending(IRQ), "nobody wanted ARDY's");
    b.wr16(&mut i, IE, u32::from(flag::ARDY));
    assert!(b.fab.is_pending(IRQ), "a flag that stands asks once it is let");
    b.wr16(&mut i, CON, 0);
    assert!(!b.fab.is_pending(IRQ), "the module off is in reset");
    assert_eq!(b.rd16(&mut i, STAT), 0);
}

#[test]
fn an_address_nobody_has_is_refused_and_a_stop_frees_the_bus() {
    let mut b = Bench::new("omap1");
    let mut i = controller(&mut b);
    let mut chip = Chip::default();
    b.wr16(&mut i, SA, 0x11);
    b.wr16(&mut i, CNT, 1);
    b.wr16(&mut i, DATA, 0);
    go(&mut b, &mut i, &mut chip, con::TRX | con::STP);
    chip.step(&mut b, &mut i);
    assert_eq!((b.rd16(&mut i, IV), i.next_due()), (2, Time::NEVER));
    b.wr16(&mut i, CON, u32::from(con::EN | con::MST | con::STP));
    chip.serve(&mut i);
    assert_eq!(chip.ops.last(), Some(&Op::Stop));
    assert_eq!(b.rd16(&mut i, STAT) & u32::from(status::BB), 0);
}

#[test]
fn a_sender_with_nothing_to_send_waits_and_asks_the_dma() {
    let mut b = Bench::new("omap1");
    let mut i = controller(&mut b);
    let mut chip = Chip::default();
    b.wr16(&mut i, BUF, u32::from(XDMA_EN));
    b.wr16(&mut i, CNT, 2);
    go(&mut b, &mut i, &mut chip, con::TRX | con::STP);
    assert_eq!(
        (b.fab.raises(TX_DMA), b.fab.raises(IRQ)),
        (1, 0),
        "a DMA's data flag does not interrupt"
    );
    chip.step(&mut b, &mut i);
    assert_ne!(b.rd16(&mut i, STAT) & u32::from(status::XUDF), 0);
    assert_eq!(i.next_due(), Time::NEVER);
    let mut twin = controller(&mut b);
    round_trip("i2c", &mut i, &mut twin);
    b.wr16(&mut i, DATA, 0x0201);
    chip.serve(&mut i);
    while i.next_due() != Time::NEVER {
        chip.step(&mut b, &mut i);
    }
    assert_eq!(chip.ops[1..], [Op::Write(1), Op::Write(2), Op::Stop]);
}
