// SPDX-License-Identifier: MPL-2.0

//! Property round trips of the FBUS codec: any message, in either dialect, at any split and after any preamble, framed
//! and fed to the decoder byte by byte, comes out whole and typed. Every frame checks under both verifications, and
//! its ACK names its type and sequence.

use ngfxe_phonet::fbus::{self, Dialect, FbusEvent, FbusRx, FbusTx};
use proptest::prelude::*;

proptest! {
    #[test]
    fn a_message_survives_the_wire(
        msg in proptest::collection::vec(any::<u8>(), 1..1500),
        ty in 1u8..0x7F,
        gnokii in any::<bool>(),
        split in prop_oneof![Just(fbus::SPLIT_NORMAL), 1u16..=fbus::SPLIT_LOADER],
        preamble in 0usize..40,
        seq0 in 0u8..8,
    ) {
        survives(&msg, ty, gnokii, split, preamble, seq0)?;
    }

    #[test]
    fn any_byte_stream_is_safe_for_the_receiver(bytes in proptest::collection::vec(any::<u8>(), 0..4000)) {
        // the hardened receiver never reads out of bounds, whatever arrives
        let mut rx = FbusRx::new(fbus::FRAME_ID, fbus::DEV_PHONE, 300);
        let mut at = 0usize;
        while at < bytes.len() {
            let (k, _) = rx.bytes(&bytes[at..]);
            at += k as usize;
        }
        prop_assert!(rx.msg_len as usize <= rx.msg_buf().len());
    }
}

#[test]
fn the_sequence_wraps_past_a_byte() {
    // 255 frames from sequence 7: the count passes 255 on the way, and the sequence wraps modulo 8
    let msg: Vec<u8> = (0..510u32).map(|i| (i * 37) as u8).collect();
    survives(&msg, 0x7A, false, 2, 8, 7).unwrap();
}

/// One message across the wire and back, checked frame for frame (the property's body).
fn survives(msg: &[u8], ty: u8, gnokii: bool, split: u16, preamble: usize, seq0: u8) -> Result<(), TestCaseError> {
    let dialect = if gnokii { Dialect::Gnokii } else { Dialect::Gammu };
    let mut tx = FbusTx::new(fbus::FRAME_ID, fbus::DEV_PHONE, fbus::DEV_PC, dialect);
    tx.split = split;
    tx.seq = seq0;
    let mut wire = vec![fbus::SYNC_BYTE; preamble];
    let mut out = vec![0u8; 200_000];
    let (n, frames) = tx.encode_message(&mut out, ty, msg);
    let nom = msg.len().div_ceil(usize::from(split));
    if nom > 0xFF {
        prop_assert_eq!((n, frames), (0, 0), "FramesToGo is one byte: refused");
        return Ok(());
    }
    prop_assert_eq!(frames as usize, nom);
    wire.extend_from_slice(&out[..n as usize]);

    let mut rx = FbusRx::new(fbus::FRAME_ID, fbus::DEV_PHONE, 2000);
    let mut events = Vec::new();
    let mut at = 0usize;
    while at < wire.len() {
        let (k, e) = rx.bytes(&wire[at..]);
        at += k as usize;
        if e != FbusEvent::None {
            events.push(e);
            // every frame the encoder made checks both ways, and its ACK names its type and sequence
            let mut ack = [0u8; 16];
            prop_assert_eq!(rx.encode_ack_for(&mut ack), 10);
            prop_assert_eq!(ack[6], ty);
            prop_assert_eq!(ack[7], rx.seq_rx & fbus::SEQ_ACK_MASK);
        }
    }
    prop_assert_eq!(events.len(), nom);
    prop_assert!(events[..nom - 1].iter().all(|&e| e == FbusEvent::Fragment));
    prop_assert_eq!(events[nom - 1], FbusEvent::Message);
    prop_assert_eq!(rx.msg(), msg);
    prop_assert_eq!(rx.msg_type, ty);
    prop_assert_eq!(rx.n_sync_discarded as usize, preamble);
    // nom is at most 255 here, and 256 is a multiple of 8: the byte's wrap keeps the sequence modulo 8
    prop_assert_eq!(tx.seq, seq0.wrapping_add(nom as u8) & 7);

    // each frame, cut out, checks under the strict and the GPL verification
    let mut off = preamble;
    for _ in 0..nom {
        let len = usize::from(wire[off + 4]) << 8 | usize::from(wire[off + 5]);
        let fl = fbus::frame_bytes(len as u16) as usize;
        prop_assert!(fbus::checksum_ok(&wire[off..off + fl]));
        prop_assert!(fbus::checksum_ok_accum(&wire[off..off + fl]));
        off += fl;
    }
    Ok(())
}
