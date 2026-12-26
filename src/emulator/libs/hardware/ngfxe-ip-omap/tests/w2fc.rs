// SPDX-License-Identifier: MPL-2.0

//! W2FC's device tests: the 6230's driver's accesses (05.50) on one side, a host's transactions on the other.

use ngfxe_device_bench::{Bench, round_trip};
use ngfxe_ip_omap::w2fc::{
    CTRL, DATA, DEVSTAT, DMA_IRQ_EN, DMAN_STAT, EP_NUM, EP_TX, EP0, EPN_STAT, IRQ_EN, IRQ_SRC, REGS, RXDMA_CFG, RXDMA0,
    RXFSTAT, STAT_FLG, SYSCON1, SYSCON2, TXDMA_CFG, TXDMA0, W2fc, interrupt, order, select, state, status,
};
use ngfxe_usb::bus::{Device, Given, Handshake, PACKET_MAX, TO_HOST};

/// `IRQ_EN` as the driver leaves it: every interrupt but the DMA's.
const ENABLED: u32 = 0xB9;
/// The address the host gives.
const ADDRESS: u8 = 5;
/// The packet of the bulk endpoints, and `EPn`'s bits of that size.
const PACKET: usize = 64;
const VALID_64: u32 = 0xB000;

/// A phone's controller with its software.
struct Phone {
    b: Bench,
    usb: W2fc,
}

impl Phone {
    /// The cable is in and the driver has connected: the control endpoint and endpoints 1 to 3 each way.
    fn connected() -> Phone {
        let mut p = Phone {
            b: Bench::new("w2fc"),
            usb: W2fc::new(),
        };
        p.wr(IRQ_EN, 8);
        p.usb.set_attached(true);
        assert_eq!(p.changed(), u32::from(state::ATTACHED));
        p.wr(EP0, 0x3001);
        for n in 1..4 {
            p.wr(EP0 + 4 * n, VALID_64 | (9 * n));
            p.wr(EP_TX + 4 * n, VALID_64 | (9 * n + 32));
        }
        p.wr(SYSCON1, 0x100);
        assert!(!p.usb.connected());
        p.wr(SYSCON1, 0x101);
        assert!(p.usb.connected());
        p
    }

    /// The same, reset by the host, addressed and configured.
    fn configured() -> Phone {
        let mut p = Phone::connected();
        p.reset();
        assert_eq!(p.usb.setup(0, &[0, 5, ADDRESS, 0, 0, 0, 0, 0]), Handshake::Ack);
        assert_eq!(p.give(0, 0), Ok((vec![], true)));
        p.changed();
        assert_eq!(p.usb.setup(ADDRESS, &[0, 9, 1, 0, 0, 0, 0, 0]), Handshake::Ack);
        p.wr(SYSCON2, 8);
        assert_eq!(p.setup(), [0, 9, 1, 0, 0, 0, 0, 0]);
        p.changed();
        p.send(0, &[]);
        assert_eq!(p.give(ADDRESS, 0), Ok((vec![], true)));
        assert_eq!(p.rd(IRQ_SRC), u32::from(interrupt::EP0_TX));
        p.wr(IRQ_SRC, 1);
        assert!(!p.usb.irq());
        p
    }

    fn rd(&mut self, off: u32) -> u32 {
        self.b.rd16(&mut self.usb, off)
    }

    fn wr(&mut self, off: u32, v: u32) {
        self.b.wr16(&mut self.usb, off, v);
    }

    /// The interrupt of a changed state as the driver handles it; what it read.
    fn changed(&mut self) -> u32 {
        assert!(self.usb.irq());
        assert_ne!(self.rd(IRQ_SRC) & u32::from(interrupt::STATE), 0);
        let v = self.rd(DEVSTAT);
        self.wr(IRQ_SRC, u32::from(interrupt::STATE));
        self.wr(IRQ_EN, ENABLED);
        v
    }

    /// The host's reset, and what the driver sees of it.
    fn reset(&mut self) {
        self.usb.reset();
        assert_eq!(self.changed(), 0x23);
        self.usb.reset_over();
        assert_eq!(self.changed(), 0x03);
        assert!(!self.usb.irq());
    }

    /// A SETUP packet as the driver takes it.
    fn setup(&mut self) -> [u8; 8] {
        assert!(self.usb.irq());
        assert_ne!(self.rd(IRQ_SRC) & u32::from(interrupt::SETUP), 0);
        self.wr(EP_NUM, u32::from(select::SETUP));
        assert_eq!(self.rd(IRQ_SRC) & u32::from(interrupt::SETUP), 0);
        let packet = core::array::from_fn(|_| self.b.rd(&mut self.usb, DATA, 1) as u8);
        self.wr(EP_NUM, 0);
        packet
    }

    /// A packet for the host: halfwords and a last byte, then the FIFO is the bus's.
    fn send(&mut self, n: u32, bytes: &[u8]) {
        self.wr(EP_NUM, n | 0x30);
        for c in bytes.chunks(2) {
            match *c {
                [a, b] => self.wr(DATA, u32::from(u16::from_le_bytes([a, b]))),
                _ => self.b.wr(&mut self.usb, DATA, 1, u32::from(c[0])),
            }
        }
        self.wr(EP_NUM, n | 0x10);
        self.wr(CTRL, u32::from(order::ENABLE));
    }

    /// The software waits for a packet.
    fn listen(&mut self, n: u32) {
        self.wr(EP_NUM, n);
        self.wr(CTRL, u32::from(order::ENABLE));
    }

    /// A packet of the host's, read the same way.
    fn receive(&mut self, n: u32) -> Vec<u8> {
        self.wr(EP_NUM, n | 0x20);
        let len = self.rd(RXFSTAT) as usize;
        let mut v = Vec::new();
        while v.len() + 1 < len {
            v.extend((self.rd(DATA) as u16).to_le_bytes());
        }
        if v.len() < len {
            v.push(self.b.rd(&mut self.usb, DATA, 1) as u8);
        }
        assert_ne!(self.rd(STAT_FLG) & u32::from(status::EMPTY), 0);
        self.wr(EP_NUM, n);
        v
    }

    /// An IN transaction: the packet and its toggle.
    fn give(&mut self, address: u8, n: u8) -> Result<(Vec<u8>, bool), Given> {
        let mut out = [0; PACKET_MAX];
        match self.usb.give(address, n, &mut out) {
            Given::Packet { len, data1 } => Ok((out[..len].to_vec(), data1)),
            other => Err(other),
        }
    }
}

/// The driver reads every register it names, and no row is without a reader or a name.
#[test]
fn every_register_of_the_drivers_is_there() {
    let rows = [
        EP_NUM, DATA, CTRL, STAT_FLG, RXFSTAT, SYSCON1, SYSCON2, DEVSTAT, IRQ_EN, IRQ_SRC,
    ];
    for off in rows {
        assert!(matches!(REGS.slots[off as usize / 2], ngfxe_emu_bus::Slot::Reg(_)));
    }
}

/// Without a cable or a pull-up nobody sees the device; the software hears of both ends of a reset, and of a change
/// that came while it had another to handle, after that one.
#[test]
fn the_state_shows_one_change_after_another() {
    let mut p = Phone::connected();
    p.usb.set_line(false);
    assert!(!p.usb.connected());
    p.usb.set_line(true);
    p.reset();
    p.usb.suspend(true);
    p.usb.suspend(false);
    p.usb.suspend(true);
    // the second and third came while the first waited
    assert_eq!(p.changed(), 0x13);
    assert!(!p.usb.irq());
    p.usb.suspend(false);
    p.usb.reset();
    assert_eq!(p.changed(), 0x03);
    assert_eq!(p.changed(), 0x23);
    p.usb.reset_over();
    p.usb.set_attached(false);
    assert!(!p.usb.connected());
    assert_eq!(p.changed(), 0x03);
    assert_eq!(p.changed(), 0);
}

/// The address and the device's status are the core's; the software sees a changed state and no request.
#[test]
fn the_core_answers_what_is_its_own() {
    let mut p = Phone::connected();
    // not before a reset
    assert_eq!(p.usb.setup(0, &[0, 5, ADDRESS, 0, 0, 0, 0, 0]), Handshake::Silent);
    p.reset();
    assert_eq!(p.usb.setup(0, &[0, 5, ADDRESS, 0, 0, 0, 0, 0]), Handshake::Ack);
    assert_eq!(p.rd(IRQ_SRC), 0);
    assert!(p.usb.ready(0, TO_HOST));
    assert_eq!(p.give(0, 0), Ok((vec![], true)));
    assert_eq!(p.changed(), 0x07);
    // the old address is nobody's
    assert_eq!(p.usb.setup(0, &[0x80, 0, 0, 0, 0, 0, 2, 0]), Handshake::Silent);
    p.wr(SYSCON1, 0x105);
    assert_eq!(p.usb.setup(ADDRESS, &[0, 3, 1, 0, 0, 0, 0, 0]), Handshake::Ack);
    assert_eq!(p.give(ADDRESS, 0), Ok((vec![], true)));
    assert_eq!(p.changed(), 0x47);
    assert_eq!(p.usb.setup(ADDRESS, &[0x80, 0, 0, 0, 0, 0, 2, 0]), Handshake::Ack);
    assert_eq!(p.give(ADDRESS, 0), Ok((vec![3, 0], true)));
    assert_eq!(p.usb.take(ADDRESS, 0, true, &[]), Handshake::Ack);
    // an endpoint's, which an unconfigured device refuses, and a request that is none
    for packet in [[0x82, 0, 0, 0, 0x81, 0, 2, 0], [0x80, 2, 0, 0, 0, 0, 2, 0]] {
        assert_eq!(p.usb.setup(ADDRESS, &packet), Handshake::Ack);
        assert_eq!(p.give(ADDRESS, 0), Err(Given::Stall));
    }
    assert_eq!(p.rd(IRQ_SRC), 0);
    assert!(!p.usb.irq());
}

/// A configured device has its endpoints, says which is halted and takes no other address.
#[test]
fn a_configured_device_keeps_its_address() {
    let mut p = Phone::configured();
    p.wr(EP_NUM, 0x12);
    p.wr(CTRL, u32::from(order::HALT));
    for (endpoint, halted) in [(0x81, 0), (0x82, 1), (0x02, 0)] {
        assert_eq!(
            p.usb.setup(ADDRESS, &[0x82, 0, 0, 0, endpoint, 0, 2, 0]),
            Handshake::Ack
        );
        assert_eq!(p.give(ADDRESS, 0), Ok((vec![halted, 0], true)));
        assert_eq!(p.usb.take(ADDRESS, 0, true, &[]), Handshake::Ack);
    }
    assert_eq!(p.usb.setup(ADDRESS, &[0, 5, 9, 0, 0, 0, 0, 0]), Handshake::Ack);
    assert_eq!(p.give(ADDRESS, 0), Err(Given::Stall));
    assert_eq!(p.rd(IRQ_SRC), 0);
    // one that isn't configured has none but the control one
    p.wr(SYSCON2, 4);
    p.changed();
    assert_eq!(p.usb.take(ADDRESS, 1, false, &[1]), Handshake::Silent);
}

/// A descriptor in packets of the control endpoint's size, as the driver sends it, and its status.
#[test]
fn a_control_read_goes_in_packets() {
    let mut p = Phone::connected();
    p.reset();
    let request = [0x80, 6, 0, 2, 0, 0, 0x50, 0];
    assert_eq!(p.usb.setup(0, &request), Handshake::Ack);
    assert!(!p.usb.ready(0, TO_HOST));
    assert_eq!(p.give(0, 0), Err(Given::Nak));
    assert_eq!(p.setup(), request);
    let whole: Vec<u8> = (0..0x50).collect();
    let mut came = Vec::new();
    for (i, part) in whole.chunks(PACKET).enumerate() {
        p.listen(0);
        p.send(0, part);
        assert!(p.usb.ready(0, TO_HOST));
        let (bytes, data1) = p.give(0, 0).unwrap();
        assert_eq!(data1, i == 0);
        came.extend(bytes);
        assert!(p.usb.irq());
        assert_eq!(p.rd(IRQ_SRC), u32::from(interrupt::EP0_TX));
        p.wr(IRQ_SRC, 1);
    }
    assert_eq!(came, whole);
    assert_eq!(p.usb.take(0, 0, true, &[]), Handshake::Ack);
    assert_eq!(p.rd(IRQ_SRC), u32::from(interrupt::EP0_RX));
    p.wr(IRQ_SRC, 2);
    p.wr(EP_NUM, 0x20);
    assert_eq!(p.rd(RXFSTAT), 0);
    assert_eq!(p.rd(STAT_FLG), u32::from(status::ACK | status::EMPTY));
    p.wr(EP_NUM, 0);
    p.wr(EP_NUM, 0x20);
    assert_eq!(p.rd(STAT_FLG), u32::from(status::EMPTY));
}

/// A request with data for the phone: its status waits for the data, and data past its length is refused.
#[test]
fn a_control_write_has_its_length() {
    let mut p = Phone::configured();
    let line = [0x00, 0xC2, 0x01, 0, 0, 0, 8];
    let request = [0x21, 0x20, 0, 0, 1, 0, 7, 0];
    assert_eq!(p.usb.setup(ADDRESS, &request), Handshake::Ack);
    assert_eq!(p.setup(), request);
    assert_eq!(p.usb.take(ADDRESS, 0, true, &line), Handshake::Nak);
    p.listen(0);
    p.send(0, &[]);
    assert!(!p.usb.ready(ADDRESS, TO_HOST));
    assert_eq!(p.usb.take(ADDRESS, 0, true, &line), Handshake::Ack);
    p.wr(IRQ_SRC, 2);
    assert_eq!(p.receive(0), line);
    assert_eq!(p.give(ADDRESS, 0), Ok((vec![], true)));
    p.wr(IRQ_SRC, 1);
    assert_eq!(p.usb.setup(ADDRESS, &request), Handshake::Ack);
    p.setup();
    p.listen(0);
    assert_eq!(p.usb.take(ADDRESS, 0, true, &[0; 8]), Handshake::Stall);
}

/// The driver refuses a request: until the next one, which is taken.
#[test]
fn a_refusal_lasts_until_the_next_request() {
    let mut p = Phone::configured();
    let request = [0x80, 6, 0, 3, 0, 0, 2, 0];
    assert_eq!(p.usb.setup(ADDRESS, &request), Handshake::Ack);
    p.setup();
    p.wr(SYSCON2, 0x20);
    assert_eq!(p.give(ADDRESS, 0), Err(Given::Stall));
    p.wr(IRQ_SRC, 1);
    p.wr(EP_NUM, 0x30);
    assert_eq!(p.rd(STAT_FLG) & u32::from(status::STALL), u32::from(status::STALL));
    p.wr(EP_NUM, 0);
    assert_eq!(p.usb.setup(ADDRESS, &request), Handshake::Ack);
    p.setup();
    p.send(0, &[2, 3]);
    assert_eq!(p.give(ADDRESS, 0), Ok((vec![2, 3], true)));
}

/// Bulk packets both ways through the FIFOs, by interrupt, with their toggles; one that comes again is dropped.
#[test]
fn packets_come_and_go_by_interrupt() {
    let mut p = Phone::configured();
    assert_eq!(p.usb.take(ADDRESS, 3, false, &[1, 2, 3]), Handshake::Nak);
    p.listen(3);
    p.listen(2);
    assert_eq!(p.usb.take(ADDRESS, 3, false, &[1, 2, 3]), Handshake::Ack);
    assert_eq!(p.usb.take(ADDRESS, 2, false, &[9; PACKET]), Handshake::Ack);
    // one after the other, though both are there
    for (n, bytes) in [(3, vec![1, 2, 3]), (2, vec![9; PACKET])] {
        assert!(p.usb.irq());
        assert_eq!(p.rd(EPN_STAT), n << 8);
        p.wr(IRQ_SRC, u32::from(interrupt::EPN_RX));
        assert_eq!(p.receive(n), bytes);
    }
    assert!(!p.usb.irq());
    assert_eq!(p.rd(EPN_STAT), 0);
    p.listen(3);
    assert_eq!(p.usb.take(ADDRESS, 3, false, &[1, 2, 3]), Handshake::Ack);
    assert!(!p.usb.irq());
    assert_eq!(p.usb.take(ADDRESS, 3, true, &[0; PACKET + 1]), Handshake::Silent);
    assert_eq!(p.usb.take(ADDRESS, 3, true, &[4]), Handshake::Ack);
    p.wr(IRQ_SRC, u32::from(interrupt::EPN_RX));
    assert_eq!(p.receive(3), [4]);
    for data1 in [false, true] {
        assert_eq!(p.give(ADDRESS, 1), Err(Given::Nak));
        p.send(1, &[7, 8, 9]);
        assert_eq!(p.give(ADDRESS, 1), Ok((vec![7, 8, 9], data1)));
        assert_eq!(p.rd(EPN_STAT), 1);
        p.wr(IRQ_SRC, u32::from(interrupt::EPN_TX));
    }
    // halted, then reset by the software: DATA0 again
    p.wr(EP_NUM, 0x11);
    p.wr(CTRL, u32::from(order::HALT));
    assert_eq!(p.give(ADDRESS, 1), Err(Given::Stall));
    p.wr(IRQ_SRC, u32::from(interrupt::EPN_TX));
    p.wr(CTRL, u32::from(order::RESET));
    p.send(1, &[1]);
    assert_eq!(p.give(ADDRESS, 1), Ok((vec![1], false)));
}

/// A DMA transfer from the host as the driver sets it up: it ends with a short packet or with its count, and the
/// endpoint waits for the software then.
#[test]
fn dma_from_the_host_ends_with_a_short_packet_or_its_count() {
    let mut p = Phone::configured();
    p.wr(RXDMA_CFG, 0x30);
    p.wr(RXDMA0 + 4, 0x8000 | 2);
    p.wr(DMA_IRQ_EN, 0x10);
    p.listen(3);
    let mut data1 = false;
    let mut packet = |p: &mut Phone, bytes: &[u8]| {
        assert_eq!(p.usb.take(ADDRESS, 3, data1, bytes), Handshake::Ack);
        data1 = !data1;
        // no more before the DMA has read it
        assert_eq!(p.usb.take(ADDRESS, 3, data1, bytes), Handshake::Nak);
        assert_eq!((p.usb.dma_has(0), p.usb.dma_has(1)), (0, bytes.len()));
        let read: Vec<u8> = (0..bytes.len()).map(|_| p.usb.dma_read(1)).collect();
        assert_eq!(read, bytes);
    };
    packet(&mut p, &[1; PACKET]);
    assert!(!p.usb.irq());
    packet(&mut p, &[2; 5]);
    assert!(p.usb.irq());
    assert_eq!(p.rd(IRQ_SRC), u32::from(interrupt::RX_END));
    assert_eq!(p.rd(DMAN_STAT), 0x1300);
    p.wr(IRQ_SRC, u32::from(interrupt::RX_END));
    assert_eq!(p.rd(DMAN_STAT), 0);
    assert!(!p.usb.ready(ADDRESS, 3));
    p.wr(RXDMA0 + 4, 0x8000 | 2);
    p.listen(3);
    for i in 0..3 {
        assert!(p.usb.ready(ADDRESS, 3));
        packet(&mut p, &[i; PACKET]);
    }
    assert_eq!(p.rd(IRQ_SRC), u32::from(interrupt::RX_END | interrupt::RX_COUNT));
    assert_eq!(p.rd(DMAN_STAT), 0x0300);
    p.wr(IRQ_SRC, u32::from(interrupt::RX_END));
    // the count's is not enabled
    assert!(!p.usb.irq());
    p.wr(IRQ_SRC, u32::from(interrupt::RX_COUNT));
    // an empty packet ends one too
    p.wr(RXDMA0 + 4, 0x8000 | 2);
    p.listen(3);
    assert_eq!(p.usb.take(ADDRESS, 3, true, &[]), Handshake::Ack);
    assert_eq!(p.rd(DMAN_STAT), 0x0300);
    // the endpoint without its channel is the software's again
    p.wr(IRQ_SRC, u32::from(interrupt::RX_END));
    p.wr(RXDMA_CFG, 0);
    assert_eq!(p.rd(RXDMA_CFG), 0);
    p.listen(3);
    assert_eq!(p.usb.take(ADDRESS, 3, false, &[1]), Handshake::Ack);
    assert_eq!(p.rd(EPN_STAT), 0x300);
}

/// A DMA transfer to the host: bytes with a short packet at the end, an empty one after full ones, or full ones alone.
#[test]
fn dma_to_the_host_ends_with_its_last_packet() {
    let mut p = Phone::configured();
    p.wr(TXDMA_CFG, 0x2);
    p.wr(DMA_IRQ_EN, 0x4);
    let mut data1 = false;
    for (size, bytes, packets) in [
        (0xC000 | 70, 70, vec![64, 6]),
        (0xC000 | 64, 64, vec![64, 0]),
        (0xC000, 0, vec![0]),
        (0x4000 | 2, 128, vec![64, 64]),
    ] {
        p.wr(TXDMA0, size);
        let mut left = bytes;
        for (i, len) in packets.iter().enumerate() {
            assert!(!p.usb.irq(), "{size:#x} {i}");
            let wants = p.usb.dma_wants(0);
            assert_eq!(wants, left.min(PACKET), "{size:#x} {i}");
            (0..wants).for_each(|k| p.usb.dma_write(0, k as u8));
            left -= wants;
            let (packet, toggle) = p.give(ADDRESS, 2).unwrap();
            assert_eq!((packet.len(), toggle), (*len, data1), "{size:#x} {i}");
            data1 = !data1;
        }
        assert_eq!((p.rd(IRQ_SRC), p.rd(DMAN_STAT)), (u32::from(interrupt::TX_DONE), 2));
        assert!(p.usb.irq());
        p.wr(IRQ_SRC, u32::from(interrupt::TX_DONE));
        assert_eq!(p.give(ADDRESS, 2), Err(Given::Nak));
    }
}

/// A channel keeps its endpoint while its packet is on the way, as the driver waits for; `CLR_EP` lets it go.
#[test]
fn a_channel_lets_its_endpoint_go_when_it_is_idle() {
    let mut p = Phone::configured();
    p.wr(RXDMA_CFG, 0x1);
    p.wr(TXDMA_CFG, 0x2);
    p.wr(TXDMA0, 0xC003);
    (0..3).for_each(|k| p.usb.dma_write(0, k));
    p.listen(1);
    assert_eq!(p.usb.take(ADDRESS, 1, false, &[1, 2]), Handshake::Ack);
    p.wr(RXDMA_CFG, 0);
    p.wr(TXDMA_CFG, 0);
    assert_eq!((p.rd(RXDMA_CFG), p.rd(TXDMA_CFG)), (1, 2));
    p.wr(EP_NUM, 1);
    p.wr(CTRL, u32::from(order::CLEAR));
    assert_eq!(p.rd(RXDMA_CFG), 0);
    assert_eq!(p.give(ADDRESS, 2), Ok((vec![0, 1, 2], false)));
    assert_eq!(p.rd(TXDMA_CFG), 0);
    assert_eq!(p.rd(IRQ_SRC) & u32::from(interrupt::TX_DONE), 0);
}

/// A reset of the bus keeps the configurations and drops the packets; the die's reset drops all but the cable.
#[test]
fn a_reset_of_the_bus_keeps_the_configuration() {
    let mut p = Phone::configured();
    p.listen(3);
    p.send(1, &[1]);
    p.usb.reset();
    p.usb.reset_over();
    assert_eq!(p.changed(), 0x23);
    assert_eq!(p.changed(), 0x03);
    assert_eq!(p.rd(EP0 + 12), VALID_64 | 27);
    assert_eq!(p.rd(SYSCON1), 0x101);
    assert!(p.usb.ready(0, 0x81));
    assert_eq!(p.give(0, 1), Err(Given::Silent));
    p.usb.reset_state();
    assert_eq!(p.rd(SYSCON1), 0);
    assert_eq!(p.rd(EP0 + 12), 0);
    assert_eq!(p.rd(DEVSTAT), 1);
    assert!(!p.usb.connected());
}

/// The state round trip, with a packet each way and a transfer under way.
#[test]
fn the_state_goes_and_comes() {
    let mut p = Phone::configured();
    p.wr(TXDMA_CFG, 0x2);
    p.wr(TXDMA0, 0xC000 | 70);
    (0..10).for_each(|k| p.usb.dma_write(0, k));
    p.listen(3);
    assert_eq!(p.usb.take(ADDRESS, 3, false, &[1, 2, 3]), Handshake::Ack);
    p.usb.setup(ADDRESS, &[0x80, 6, 0, 3, 0, 0, 2, 0]);
    round_trip("w2fc", &mut p.usb, &mut W2fc::new());
}
