// SPDX-License-Identifier: MPL-2.0

//! The scripted PC end (`ngfxe_emu_script::fbus::pc`) against the phone end of the same codec.

use ngfxe_emu_script::fbus::pc::{self, ScriptedMsg, ScriptedPc};
use ngfxe_phonet::fbus::{self, Dialect, FbusEvent, FbusRx, FbusTx};

/// What the callback saw.
#[derive(Default)]
struct Seen {
    n: u32,
    ty: u8,
    bcast: bool,
    data: Vec<u8>,
}

impl Seen {
    fn take(&mut self, m: &ScriptedMsg<'_>) {
        self.n += 1;
        self.ty = m.ty;
        self.bcast = m.broadcast;
        self.data = m.data[..m.data.len().min(2048)].to_vec();
    }
}

/// Drains the host's outgoing queue through a phone-side decoder: `(bytes, acks, messages)`.
fn phone_hears(h: &mut ScriptedPc, prx: &mut FbusRx) -> (u32, u32, u32) {
    let (mut total, mut acks, mut msgs) = (0, 0, 0);
    let mut b = [0u8; 64];
    loop {
        let n = h.to_phone(&mut b);
        if n == 0 {
            break;
        }
        total += n;
        for &x in &b[..n as usize] {
            match prx.byte(x) {
                FbusEvent::Ack => acks += 1,
                FbusEvent::Message => msgs += 1,
                _ => {}
            }
        }
    }
    (total, acks, msgs)
}

#[test]
fn the_pc_end_talks_with_the_phone_end() {
    let mut h = ScriptedPc::new(fbus::DEV_PC, Dialect::Gnokii);
    let mut seen = Seen::default();
    let mut prx = FbusRx::new(fbus::FRAME_ID, fbus::DEV_PHONE, 4096);
    let mut wire = vec![0u8; 8192];

    // --- 1. host -> phone: gnokii's IMEI request (nk6510.c NK6510_GetIMEI)
    let imei_req = [0x00u8, 0x01, 0x00, 0x00, 0x41];
    assert!(h.send(0x1B, &imei_req, 4));
    let (total, _, msgs) = phone_hears(&mut h, &mut prx);
    assert!(total > 4);
    assert_eq!(msgs, 1);
    assert_eq!(prx.msg_type, 0x1B);
    assert_eq!(prx.msg_len, 5);
    assert_eq!(prx.msg(), imei_req);
    assert_eq!(prx.n_sync_discarded, 4); // the preamble
    assert_eq!(h.n_msgs_sent, 1);

    // --- 2. phone -> host: a reply is delivered and acknowledged
    let mut ptx = FbusTx::new(fbus::FRAME_ID, fbus::DEV_PC, fbus::DEV_PHONE, Dialect::Gammu);
    let reply = [0x01u8, 0x37, 0x00, 0x01, 0x00, 0x01];
    let (n, _) = ptx.encode_message(&mut wire, 0x1B, &reply);
    assert!(n > 0);
    h.from_phone(&wire[..n as usize], &mut |m| seen.take(m));
    assert_eq!(seen.n, 1);
    assert_eq!(seen.ty, 0x1B);
    assert!(!seen.bcast);
    assert_eq!(seen.data, reply);
    let (_, acks, _) = phone_hears(&mut h, &mut prx);
    assert_eq!(acks, 1);
    assert_eq!(prx.block()[0], 0x1B); // acked type
    // seq 0x40 (counter 0 | first frame), acknowledged by its low nibble (G fbus2.c:221)
    assert_eq!(prx.block()[1], 0x00);

    // --- 3. a 300-byte message: three frames, three ACKs, one callback
    let big: Vec<u8> = (0..300u32).map(|i| i as u8).collect();
    let (n, _) = ptx.encode_message(&mut wire, 0x6D, &big);
    h.from_phone(&wire[..n as usize], &mut |m| seen.take(m));
    assert_eq!(seen.n, 2);
    assert_eq!(seen.data.len(), 300);
    assert_eq!(seen.data, big);
    let (_, acks, _) = phone_hears(&mut h, &mut prx);
    assert_eq!(acks, 3);
    assert_eq!(h.n_acks_sent, 4);

    // --- 4. a broadcast is reported, never acknowledged
    let mut btx = FbusTx::new(fbus::FRAME_ID, pc::BROADCAST, fbus::DEV_PHONE, Dialect::Gnokii);
    let (n, _) = btx.encode_message(&mut wire, 0xD0, &[0x01]);
    h.from_phone(&wire[..n as usize], &mut |m| seen.take(m));
    assert_eq!(seen.n, 3);
    assert!(seen.bcast);
    assert_eq!(seen.ty, 0xD0);
    let mut b = [0u8; 16];
    assert_eq!(h.to_phone(&mut b), 0);
    assert_eq!(h.n_bcast_rx, 1);
    assert_eq!(h.n_rx_errors, 0);
}

/// A send that does not fit is refused whole: nothing queued, the sequence counter untouched.
#[test]
fn a_refused_send_changes_nothing() {
    let mut h = ScriptedPc::new(fbus::DEV_PC, Dialect::Gammu);
    let big = vec![0x33u8; 7000];
    assert!(h.send(0x1B, &big, 0));
    let tx = h.tx;
    let queued = h.queued();
    assert!(!h.send(0x1B, &big, 0), "the queue has no room for a second one");
    assert_eq!((h.tx, h.queued(), h.n_msgs_sent), (tx, queued, 1));
}
