// SPDX-License-Identifier: MPL-2.0

//! The controller as the 7610's driver runs it: the start, a SETUP packet, packets both ways, a stall, sleep and waking.

use ngfxe_part_usb::isp1182::{ENDPOINTS, Isp1182, SLEEP_US, VBUS_US, command, interrupt, mode, status};
use ngfxe_usb::bus::{Device, Given, Handshake, PACKET_MAX, TO_HOST};

const HZ: u64 = 104_000_000;

/// A command with data bytes to the chip.
fn write(c: &mut Isp1182, cmd: u8, data: &[u8], now: u64) {
    c.write(true, cmd, now);
    for &b in data {
        c.write(false, b, now);
    }
}

/// A command with data bytes from it, the low one first.
fn read(c: &mut Isp1182, cmd: u8, n: usize) -> u32 {
    c.write(true, cmd, 0);
    (0..n).fold(0, |v, i| v | u32::from(c.read(false)) << (8 * i))
}

/// The driver's own way to a packet: its length, its bytes, the acknowledgement of a SETUP, the buffer's clearing.
fn fetch(c: &mut Isp1182, i: u8, setup: bool) -> Vec<u8> {
    c.write(true, command::READ_BUFFER | i, 0);
    let n = u16::from_le_bytes([c.read(false), c.read(false)]);
    let b = (0..n).map(|_| c.read(false)).collect();
    if setup {
        c.write(true, command::ACKNOWLEDGE_SETUP, 0);
    }
    c.write(true, command::CLEAR | i, 0);
    b
}

/// The same for one to send.
fn send(c: &mut Isp1182, i: u8, b: &[u8]) {
    c.write(true, command::WRITE_BUFFER | i, 0);
    for x in (b.len() as u16).to_le_bytes() {
        c.write(false, x, 0);
    }
    for &x in b {
        c.write(false, x, 0);
    }
    c.write(true, command::VALIDATE | i, 0);
}

/// The chip with a cable, started as the driver starts it, with bulk endpoints 1 to the host (one buffer) and 2 from it
/// (two), and the bus reset.
fn started() -> Isp1182 {
    let mut c = Isp1182::new(HZ);
    c.set_cable(true, 0);
    c.advance(c.due());
    c.set_reset_n(false);
    c.set_reset_n(true);
    write(&mut c, command::WRITE_ENABLE, &0x307u32.to_le_bytes(), 0);
    write(&mut c, command::WRITE_MODE, &[mode::INTENA | mode::SOFTCT], 0);
    assert!(c.connected());
    c.reset();
    assert!(!c.int_n());
    assert_eq!(read(&mut c, command::INTERRUPT, 4), interrupt::RESET);
    assert!(c.int_n(), "the read took it");
    configure(&mut c);
    c
}

/// The endpoints as the driver writes them after a reset: all sixteen in order.
fn configure(c: &mut Isp1182) {
    for i in 0..ENDPOINTS as u8 {
        let v = match i {
            0 => 0x83,
            1 => 0xC3,
            2 => 0xC3,
            3 => 0xA3,
            _ => 0,
        };
        write(c, command::WRITE_CONFIG | i, &[v], 0);
    }
    write(c, command::WRITE_ENABLE, &0xF07u32.to_le_bytes(), 0);
}

#[test]
fn without_a_cable_nothing_answers() {
    let mut c = Isp1182::new(HZ);
    write(&mut c, command::WRITE_MODE, &[mode::SOFTCT], 0);
    assert_eq!(read(&mut c, command::READ_MODE, 1), 0);
    assert!(!c.connected() && c.vbus_n() && c.int_n());
    assert_eq!(c.due(), u64::MAX);
}

#[test]
fn the_cable_shows_after_its_time_and_goes_at_once() {
    let mut c = Isp1182::new(HZ);
    c.set_cable(true, 1000);
    let due = 1000 + VBUS_US * HZ / 1_000_000;
    assert_eq!(c.due(), due);
    c.advance(due - 1);
    assert!(c.vbus_n());
    c.advance(due);
    assert!(!c.vbus_n());
    write(&mut c, command::WRITE_MODE, &[mode::SOFTCT], due);
    assert!(c.connected());
    c.set_cable(false, due + 5);
    assert!(c.vbus_n() && !c.connected());
    c.set_cable(true, due + 9);
    assert_eq!(
        read(&mut c, command::READ_MODE, 1),
        0,
        "its registers went with the supply"
    );
}

#[test]
fn registers_read_back_low_byte_first() {
    let mut c = started();
    write(&mut c, command::WRITE_HARDWARE, &[0x34, 0x12], 0);
    assert_eq!(read(&mut c, command::READ_HARDWARE, 2), 0x1234);
    assert_eq!(read(&mut c, command::READ_ENABLE, 4), 0xF07);
    write(&mut c, command::WRITE_SCRATCH, &[0xCD, 0xAB], 0);
    assert_eq!(read(&mut c, command::READ_SCRATCH, 2), 0xABCD);
    assert_eq!(read(&mut c, command::READ_CONFIG | 3, 1), 0xA3);
    c.set_reset_n(false);
    assert!(!c.connected(), "held in reset");
    c.set_reset_n(true);
    assert_eq!(read(&mut c, command::READ_HARDWARE, 2), 0x2344);
}

#[test]
fn a_setup_packet_is_read_acknowledged_and_answered() {
    let mut c = started();
    let ask = [0x80, 6, 0, 1, 0, 0, 18, 0];
    assert_eq!(c.setup(5, &ask), Handshake::Silent, "another device's address");
    assert_eq!(c.setup(0, &ask), Handshake::Ack);
    assert!(!c.int_n());
    assert_eq!(read(&mut c, command::INTERRUPT, 4), interrupt::ENDPOINT);
    assert!(!c.int_n(), "an endpoint's stays until its status is read");
    let s = read(&mut c, command::STATUS, 1) as u8;
    assert_eq!(
        s & (status::SETUP | status::FULL | status::OVERWRITTEN),
        status::SETUP | status::FULL
    );
    assert!(c.int_n());
    // before the acknowledgement the control buffers stay as they are
    c.write(true, command::CLEAR, 0);
    c.write(true, command::VALIDATE | 1, 0);
    assert!(!c.ready(0, TO_HOST));
    assert_eq!(fetch(&mut c, 0, true), ask);
    assert_eq!(read(&mut c, command::STATUS_IMAGE, 1) as u8 & status::FULL, 0);
    let mut out = [0; PACKET_MAX];
    assert_eq!(c.give(0, 0, &mut out), Given::Nak);
    send(&mut c, 1, &[18, 1, 2]);
    assert!(c.ready(0, TO_HOST));
    assert_eq!(c.give(0, 0, &mut out), Given::Packet { len: 3, data1: true });
    assert_eq!(out[..3], [18, 1, 2]);
    assert_eq!(read(&mut c, command::INTERRUPT, 4), interrupt::ENDPOINT << 1);
    assert_eq!(c.take(0, 0, true, &[]), Handshake::Ack, "the status");
}

/// The driver writes the address, then sends the empty packet that ends the request: until the host has that, the old
/// address counts.
#[test]
fn an_address_counts_from_the_end_of_its_request() {
    let mut c = started();
    assert_eq!(c.setup(0, &[0, 5, 9, 0, 0, 0, 0, 0]), Handshake::Ack);
    fetch(&mut c, 0, true);
    write(&mut c, command::WRITE_ADDRESS, &[0x80 | 9], 0);
    send(&mut c, 1, &[]);
    let mut out = [0; PACKET_MAX];
    assert_eq!(c.give(9, 0, &mut out), Given::Silent);
    assert_eq!(c.give(0, 0, &mut out), Given::Packet { len: 0, data1: true });
    assert_eq!(c.setup(0, &[0; 8]), Handshake::Silent);
    assert_eq!(c.setup(9, &[0; 8]), Handshake::Ack);
    c.reset();
    assert_eq!(c.setup(0, &[0; 8]), Handshake::Ack);
}

#[test]
fn a_double_buffer_takes_two_packets_in_order() {
    let mut c = started();
    assert_eq!(c.take(0, 2, false, &[1; 64]), Handshake::Ack);
    assert_eq!(c.take(0, 2, true, &[2; 10]), Handshake::Ack);
    assert_eq!(c.take(0, 2, false, &[3]), Handshake::Nak);
    assert_eq!(read(&mut c, command::STATUS | 3, 1) as u8, 3 * status::FULL);
    assert_eq!(fetch(&mut c, 3, false), [1; 64]);
    let s = read(&mut c, command::STATUS | 3, 1) as u8;
    assert_eq!(s, (2 * status::FULL) | status::SECOND);
    assert!(c.ready(0, 2));
    assert_eq!(c.take(0, 2, false, &[3]), Handshake::Ack);
    assert_eq!(fetch(&mut c, 3, false), [2; 10]);
    assert_eq!(fetch(&mut c, 3, false), [3]);
    assert_eq!(c.n_in, 3);
}

#[test]
fn a_packet_sent_again_is_dropped() {
    let mut c = started();
    assert_eq!(c.take(0, 2, false, &[1]), Handshake::Ack);
    assert_eq!(c.take(0, 2, false, &[1]), Handshake::Ack);
    assert_eq!(read(&mut c, command::ERROR | 3, 1) & 0x1E, 0x1E);
    assert_eq!(fetch(&mut c, 3, false), [1]);
    assert_eq!(read(&mut c, command::STATUS_IMAGE | 3, 1) as u8 & (3 * status::FULL), 0);
}

#[test]
fn a_stalled_endpoint_begins_anew() {
    let mut c = started();
    let mut out = [0; PACKET_MAX];
    send(&mut c, 2, &[7; 5]);
    assert_eq!(c.give(0, 1, &mut out), Given::Packet { len: 5, data1: false });
    send(&mut c, 2, &[8; 5]);
    c.write(true, command::STALL | 2, 0);
    assert_eq!(c.give(0, 1, &mut out), Given::Stall);
    // the driver sends it twice
    c.write(true, command::UNSTALL | 2, 0);
    c.write(true, command::UNSTALL | 2, 0);
    assert_eq!(c.give(0, 1, &mut out), Given::Nak);
    send(&mut c, 2, &[9; 5]);
    assert_eq!(c.give(0, 1, &mut out), Given::Packet { len: 5, data1: false });
    // a SETUP packet ends a control endpoint's stall
    c.write(true, command::STALL, 0);
    c.write(true, command::STALL | 1, 0);
    assert_eq!(c.give(0, 0, &mut out), Given::Stall);
    assert_eq!(c.setup(0, &[0; 8]), Handshake::Ack);
    assert_eq!(c.give(0, 0, &mut out), Given::Nak);
}

#[test]
fn it_sleeps_when_told_and_wakes_locked() {
    let mut c = started();
    c.suspend(true);
    assert_eq!(
        read(&mut c, command::INTERRUPT, 4),
        interrupt::SUSPEND | interrupt::IDLE
    );
    let on = mode::INTENA | mode::SOFTCT;
    write(&mut c, command::WRITE_MODE, &[on | mode::GOSUSP], 0);
    write(&mut c, command::WRITE_MODE, &[on], 0);
    assert!(!c.suspended());
    assert_eq!(c.due(), SLEEP_US * HZ / 1_000_000);
    c.advance(c.due());
    assert!(c.suspended());
    c.suspend(false);
    assert!(!c.suspended());
    assert_eq!(read(&mut c, command::INTERRUPT, 4), interrupt::RESUME);
    write(&mut c, command::WRITE_MODE, &[0], 0);
    assert!(c.connected(), "locked");
    write(&mut c, command::UNLOCK, &[0x37, 0xAA], 0);
    write(&mut c, command::WRITE_MODE, &[0], 0);
    assert!(!c.connected());
}

/// The driver writes seventeen configurations; the last falls on the command that reads the first.
#[test]
fn a_seventeenth_configuration_does_nothing() {
    let mut c = started();
    let was = c.clone();
    write(&mut c, command::READ_CONFIG, &[0xFF], 0);
    assert_eq!(read(&mut c, command::READ_CONFIG, 1), 0x83);
    assert!(c.connected() && c.n_unmodelled == was.n_unmodelled);
}
