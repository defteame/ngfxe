// SPDX-License-Identifier: MPL-2.0

//! The FBUS codec against expected bytes: vectors read in Gammu's and gnokii's sources \[R\] and Embedtronics'
//! published ACK \[W\], the dialects, fragmentation, the hardened decoder and the ACK policy.

use ngfxe_phonet::fbus::{self, Dialect, FbusEvent, FbusRx, FbusTx};

/// The bytes `got` are `want`, length first.
fn check_bytes(what: &str, got: &[u8], want: &[u8]) {
    assert_eq!(got.len(), want.len(), "{what}: length");
    assert_eq!(got, want, "{what}");
}

/// Geometry: a pad byte iff the counted length is odd, and the pad is not counted.
#[test]
fn test_frame_geometry() {
    assert_eq!(fbus::frame_bytes(2), 10); // an ACK: 6+2+0+2
    assert_eq!(fbus::frame_bytes(3), 12); // 6+3+1+2
    assert_eq!(fbus::frame_bytes(7), 16); // 6+7+1+2
    assert_eq!(fbus::frame_bytes(122), 130); // full 120 payload
    assert_eq!(
        fbus::frame_bytes(7),
        6 + 7 + 1 + 2,
        "the pad is NOT counted in FrameLength"
    );
}

/// The checksums: ChkSum1 = XOR of even indices, ChkSum2 = XOR of odd.
#[test]
fn test_checksum() {
    let f = [0x1Eu8, 0x0C, 0x00, 0x7F, 0x00, 0x02, 0xD1, 0x00];
    assert_eq!(fbus::checksum(&f), (0xCF, 0x71));
}

/// Vector A, read in Gammu's source \[R\]: `gammu --identify` step 1, DCT3DCT4_GetModel.
#[test]
fn test_vector_gammu_getmodel() {
    let want = [
        0x1Eu8, 0x00, 0x0C, 0xD1, 0x00, 0x07, 0x00, 0x01, 0x00, 0x03, 0x00, 0x01, 0x40, 0x00, 0x52, 0xD5,
    ];
    let body = [0x00u8, 0x01, 0x00, 0x03, 0x00];
    let mut out = [0u8; 64];
    let mut tx = FbusTx::new(fbus::FRAME_ID, fbus::DEV_PHONE, fbus::DEV_PC, Dialect::Gammu);
    let (n, frames) = tx.encode_message(&mut out, 0xD1, &body);
    check_bytes("VECTOR A: Gammu getmodel request", &out[..n as usize], &want);
    assert_eq!(frames, 1);
    assert_eq!(n, 16);
    assert_eq!(tx.seq, 1, "one frame consumed exactly one sequence number");
}

/// Vector B, read in gnokii's source \[R\]: the same message on the first frame after connecting, 0x20 set.
#[test]
fn test_vector_gnokii_init_bit() {
    let want = [
        0x1Eu8, 0x00, 0x0C, 0xD1, 0x00, 0x07, 0x00, 0x01, 0x00, 0x03, 0x00, 0x01, 0x60, 0x00, 0x72, 0xD5,
    ];
    let body = [0x00u8, 0x01, 0x00, 0x03, 0x00];
    let mut out = [0u8; 64];
    let mut tx = FbusTx::new(fbus::FRAME_ID, fbus::DEV_PHONE, fbus::DEV_PC, Dialect::Gnokii);
    let (n, _) = tx.encode_message(&mut out, 0xD1, &body);
    check_bytes("VECTOR B: gnokii first frame carries 0x20", &out[..n as usize], &want);
    // One-shot: the second message is byte-identical to Gammu's second.
    assert!(!tx.init_pending);
    let (n, _) = tx.encode_message(&mut out, 0xD1, &body);
    assert_eq!(n, 16);
    assert_eq!(out[12], 0x41); // 0x40 | seq 1, no 0x20
}

/// Vector C, read on the public web \[W: Embedtronics' tutorial "Nokia F-Bus Protocol made simple", its worked example
/// from a Nokia 3310's capture, read 2026-08\]: the phone's ACK of a `0xD1` frame of sequence 0, built directly and as
/// the decoder's answer to vector A.
#[test]
fn test_vector_ack_published() {
    let want = [0x1Eu8, 0x0C, 0x00, 0x7F, 0x00, 0x02, 0xD1, 0x00, 0xCF, 0x71];
    let req = [
        0x1Eu8, 0x00, 0x0C, 0xD1, 0x00, 0x07, 0x00, 0x01, 0x00, 0x03, 0x00, 0x01, 0x40, 0x00, 0x52, 0xD5,
    ];
    let mut out = [0u8; 32];
    // (a) built directly
    let n = fbus::encode_ack(&mut out, fbus::FRAME_ID, fbus::DEV_PC, fbus::DEV_PHONE, 0xD1, 0x00);
    check_bytes("VECTOR C: published ACK, built directly", &out[..n as usize], &want);
    // (b) as the answer to VECTOR A, through the decoder
    let mut rx = FbusRx::new(fbus::FRAME_ID, fbus::DEV_PHONE, 256);
    assert_eq!(rx.bytes(&req), (req.len() as u32, FbusEvent::Message));
    assert_eq!(rx.ty, 0xD1);
    assert_eq!(rx.seq_rx, 0x40);
    assert_eq!(rx.msg_len, 5);
    // The counted block is payload + trailer; the payload is what came out.
    assert_eq!(rx.block().len(), 7);
    assert_eq!(rx.block()[0], 0x00);
    assert_eq!(rx.block()[1], 0x01);
    assert_eq!(rx.block()[5], fbus::LAST_FRAME);
    let n = rx.encode_ack_for(&mut out);
    check_bytes(
        "VECTOR C: published ACK, as the reply to VECTOR A",
        &out[..n as usize],
        &want,
    );
    // Addressed back to whoever sent.
    assert_eq!(out[1], fbus::DEV_PC);
    assert_eq!(out[2], fbus::DEV_PHONE);
}

/// With the one-shot init bit spent, the two encoders agree byte for byte at every length that crosses a fragment
/// boundary.
#[test]
fn test_dialects_agree_except_twice() {
    let lens = [1usize, 2, 5, 119, 120, 121, 240, 241, 360];
    let mut body = [0u8; 512];
    for (i, b) in body.iter_mut().enumerate() {
        *b = (i as u32 * 7 + 3) as u8;
    }
    for &len in &lens {
        let (mut a, mut b) = ([0u8; 1024], [0u8; 1024]);
        let mut ta = FbusTx::new(fbus::FRAME_ID, fbus::DEV_PHONE, fbus::DEV_PC, Dialect::Gammu);
        let mut tb = FbusTx::new(fbus::FRAME_ID, fbus::DEV_PHONE, fbus::DEV_PC, Dialect::Gnokii);
        tb.init_pending = false; // spend gnokii's one-shot
        let (na, fa) = ta.encode_message(&mut a, 0x1B, &body[..len]);
        let (nb, fb) = tb.encode_message(&mut b, 0x1B, &body[..len]);
        assert_eq!((na, fa), (nb, fb));
        assert_eq!(a[..na as usize], b[..nb as usize], "Gammu and gnokii frame identically");
    }
}

/// A zero-length message: Gammu sends no frame, gnokii one empty frame.
#[test]
fn test_zero_length_divergence() {
    let mut out = [0u8; 64];
    let mut tx = FbusTx::new(fbus::FRAME_ID, fbus::DEV_PHONE, fbus::DEV_PC, Dialect::Gammu);
    assert_eq!(tx.frame_count(0), 0);
    assert_eq!(tx.encode_message(&mut out, 0x1B, &[]), (0, 0));
    assert_eq!(tx.seq, 0, "Gammu burns no sequence number on an empty message");

    let mut tx = FbusTx::new(fbus::FRAME_ID, fbus::DEV_PHONE, fbus::DEV_PC, Dialect::Gnokii);
    tx.init_pending = false;
    assert_eq!(tx.frame_count(0), 1);
    let (n, frames) = tx.encode_message(&mut out, 0x1B, &[]);
    assert_eq!(n, 10); // 6 + 2 + 0 pad + 2
    assert_eq!(frames, 1);
    assert_eq!(out[5], 0x02); // FrameLength = trailer only
    assert_eq!(out[6], 0x01); // FramesToGo
    assert_eq!(out[7], 0x40); // SeqNo
}

/// 0x40 is set on the first frame of every message, single-frame included.
#[test]
fn test_first_frame_flag_on_every_message() {
    let mut out = [0u8; 64];
    let mut tx = FbusTx::new(fbus::FRAME_ID, fbus::DEV_PHONE, fbus::DEV_PC, Dialect::Gammu);
    assert_eq!(tx.encode_message(&mut out, 0x1B, &[1, 2, 3, 4]).0, 14);
    assert_eq!(out[5], 6); // FrameLength
    assert_eq!(out[10], fbus::LAST_FRAME); // FramesToGo
    assert!(
        out[11] & fbus::SEQ_FIRST_FRAME != 0,
        "0x40 is set on a SINGLE-frame message too"
    );
}

/// Fragmentation: vector D, read in Gammu's `fbus2.c:90-118` \[R\], the boundary arithmetic, and all or nothing.
#[test]
fn test_fragmentation() {
    let want_f1 = [0x1Eu8, 0x0C, 0x00, 0x23, 0x00, 0x03, 0x78, 0x01, 0x01, 0x00, 0x67, 0x2D];
    let mut out = [0u8; 512];
    let mut body = [0u8; 121];
    for (i, b) in body.iter_mut().enumerate() {
        *b = i as u8;
    }
    let mut tx = FbusTx::new(fbus::FRAME_ID, fbus::DEV_PC, fbus::DEV_PHONE, Dialect::Gammu);
    let (n, frames) = tx.encode_message(&mut out, 0x23, &body);
    assert_eq!(frames, 2);
    assert_eq!(n, 130 + 12);
    // frame 0: full payload, no pad (counted length 122 is even)
    assert_eq!(out[4], 0x00);
    assert_eq!(out[5], 122);
    assert_eq!(out[6 + 120], 2); // FramesToGo counts DOWN
    assert_eq!(out[6 + 121], 0x40); // first frame
    assert_eq!(fbus::frame_bytes(122), 130);
    check_bytes(
        "VECTOR D: the last frame of a 121-byte message",
        &out[130..142],
        &want_f1,
    );
    assert_eq!(tx.seq, 2, "two frames burned two sequence numbers");
    // Boundary arithmetic, from fbus2.c:90 alone.
    assert_eq!(tx.frame_count(1), 1);
    assert_eq!(tx.frame_count(119), 1);
    assert_eq!(tx.frame_count(120), 1);
    assert_eq!(tx.frame_count(121), 2);
    assert_eq!(tx.frame_count(240), 2);
    assert_eq!(tx.frame_count(241), 3);
    // ALL OR NOTHING: a buffer too small writes nothing, burns no sequence number and no one-shot flag.
    let mut tiny = [0u8; 64];
    let mut t2 = FbusTx::new(fbus::FRAME_ID, fbus::DEV_PC, fbus::DEV_PHONE, Dialect::Gnokii);
    assert_eq!(t2.encode_message(&mut tiny, 0x23, &body), (0, 0));
    assert_eq!(t2.seq, 0);
    assert!(t2.init_pending, "gnokii's one-shot 0x20 survives a refusal");
}

/// The counter is three bits: nine single-frame messages show 0x40..0x47, then 0x40 again.
#[test]
fn test_sequence_counter_wraps_at_eight() {
    let mut out = [0u8; 64];
    let mut tx = FbusTx::new(fbus::FRAME_ID, fbus::DEV_PC, fbus::DEV_PHONE, Dialect::Gammu);
    for i in 0..9u8 {
        assert_eq!(tx.encode_message(&mut out, 0x1B, &[0xAA]).0, 12);
        assert_eq!(out[8], 0x40 | (i & 0x07));
    }
}

/// Loader mode: the FrameLength high byte, and a length past the cap refused (which needs LenHi read at all).
#[test]
fn test_loader_mode_length_high_byte() {
    let mut wire = [0u8; 2048];
    let mut body = [0u8; 1024];
    for (i, b) in body.iter_mut().enumerate() {
        *b = (i as u32 * 3 + 1) as u8;
    }
    let mut tx = FbusTx::new(fbus::FRAME_ID, fbus::DEV_PHONE, fbus::DEV_PC, Dialect::Gammu);
    tx.split = fbus::SPLIT_LOADER;
    let (n, _) = tx.encode_message(&mut wire, 0x1B, &body);
    assert_eq!(n, fbus::frame_bytes(1026)); // 6 + 1026 + 0 + 2
    assert_eq!(wire[4], 0x04);
    assert_eq!(wire[5], 0x02);
    let mut rx = FbusRx::new(fbus::FRAME_ID, fbus::DEV_PHONE, 2048);
    assert_eq!(rx.bytes(&wire[..n as usize]), (n, FbusEvent::Message));
    assert_eq!(rx.block().len(), 1026);
    assert_eq!(rx.msg_len, 1024);
    assert_eq!(rx.msg()[1023], body[1023]);
    // 0x40 0x02 = 16386 > MAX_BLOCK.
    wire[4] = 0x40;
    let mut rx = FbusRx::new(fbus::FRAME_ID, fbus::DEV_PHONE, 2048);
    assert_eq!(rx.bytes(&wire[..n as usize]), (6, FbusEvent::ErrLength));
}

/// The decoder: the 250 × 0x55 + 0xC1 preamble discarded, then a three-frame message reassembled.
#[test]
fn test_rx_roundtrip_and_preamble() {
    let mut wire = [0u8; 2048];
    let mut body = [0u8; 300];
    for (i, b) in body.iter_mut().enumerate() {
        *b = (i as u8) ^ 0x5A;
    }
    let mut tx = FbusTx::new(fbus::FRAME_ID, fbus::DEV_PHONE, fbus::DEV_PC, Dialect::Gammu);
    let (n, _) = tx.encode_message(&mut wire, 0x1B, &body);
    assert_eq!(n, 130 + 130 + fbus::frame_bytes(62)); // 120+120+60
    let mut rx = FbusRx::new(fbus::FRAME_ID, fbus::DEV_PHONE, 2048);
    let mut preamble = [fbus::SYNC_BYTE; 251];
    preamble[250] = 0xC1; // the preamble's terminator (N fbus.c:109)
    assert_eq!(rx.bytes(&preamble), (251, FbusEvent::None));
    assert_eq!(rx.n_sync_discarded, 251);
    let mut off = 0usize;
    let mut events = 0;
    let mut ev = FbusEvent::None;
    while off < n as usize {
        let (k, e) = rx.bytes(&wire[off..n as usize]);
        off += k as usize;
        ev = e;
        if e == FbusEvent::None {
            break;
        }
        events += 1;
        if e == FbusEvent::Message {
            break;
        }
        assert_eq!(e, FbusEvent::Fragment);
    }
    assert_eq!(events, 3); // two fragments + the message
    assert_eq!(ev, FbusEvent::Message);
    assert_eq!(off, n as usize);
    assert_eq!(rx.n_frames_ok, 3);
    assert_eq!(rx.n_frames_bad, 0);
    assert_eq!(rx.n_messages, 1);
    assert_eq!(rx.msg_type, 0x1B);
    assert_eq!(rx.msg(), body, "reassembly is byte-transparent");
    assert_eq!(rx.frames_to_go_rx, fbus::LAST_FRAME);
    assert_eq!(rx.src, fbus::DEV_PC);
}

/// Phoenix's SRC 0x10 is accepted, and answered.
#[test]
fn test_rx_accepts_any_source() {
    let mut wire = [0u8; 64];
    let mut tx = FbusTx::new(fbus::FRAME_ID, fbus::DEV_PHONE, fbus::DEV_PC_PHONET, Dialect::Gammu);
    let (n, _) = tx.encode_message(&mut wire, 0x1B, &[0x00, 0x41]);
    let mut rx = FbusRx::new(fbus::FRAME_ID, fbus::DEV_PHONE, 64);
    assert_eq!(rx.bytes(&wire[..n as usize]), (n, FbusEvent::Message));
    assert_eq!(rx.src, fbus::DEV_PC_PHONET);
    let n = rx.encode_ack_for(&mut wire);
    assert_eq!(n, 10);
    assert_eq!(wire[1], fbus::DEV_PC_PHONET);
}

/// A frame addressed to the PC, arriving at the phone.
#[test]
fn test_rx_rejects_wrong_destination() {
    let mut wire = [0u8; 64];
    let mut tx = FbusTx::new(fbus::FRAME_ID, fbus::DEV_PC, fbus::DEV_PHONE, Dialect::Gammu);
    let (n, _) = tx.encode_message(&mut wire, 0x1B, &[0, 0]);
    let mut rx = FbusRx::new(fbus::FRAME_ID, fbus::DEV_PHONE, 64);
    assert_eq!(rx.bytes(&wire[..n as usize]), (2, FbusEvent::ErrDest)); // fails on Dest
    assert_eq!(rx.n_messages, 0);
}

/// A single flipped bit is caught by both verifications; an equal-delta double error passes the GPL accumulator and
/// not the strict check; a corrupt frame is ERR_CHECKSUM and the decoder resynchronises.
#[test]
fn test_rx_checksum_rejection() {
    let good = [
        0x1Eu8, 0x00, 0x0C, 0xD1, 0x00, 0x07, 0x00, 0x01, 0x00, 0x03, 0x00, 0x01, 0x40, 0x00, 0x52, 0xD5,
    ];
    assert!(fbus::checksum_ok(&good));
    assert!(fbus::checksum_ok_accum(&good));
    for i in 1..good.len() {
        let mut bad = good;
        bad[i] ^= 0x01;
        assert!(!fbus::checksum_ok(&bad));
        assert!(!fbus::checksum_ok_accum(&bad));
    }
    let mut bad = good;
    bad[good.len() - 2] ^= 0x11;
    bad[good.len() - 1] ^= 0x11;
    assert!(
        fbus::checksum_ok_accum(&bad),
        "Gammu/gnokii ACCEPT an equal-delta double error"
    );
    assert!(!fbus::checksum_ok(&bad), "our strict check REJECTS it");
    let mut bad = good;
    bad[9] ^= 0xFF;
    let mut rx = FbusRx::new(fbus::FRAME_ID, fbus::DEV_PHONE, 64);
    assert_eq!(rx.bytes(&bad), (bad.len() as u32, FbusEvent::ErrChecksum));
    assert_eq!(rx.n_frames_bad, 1);
    assert_eq!(rx.n_messages, 0);
    assert_eq!(rx.bytes(&good), (good.len() as u32, FbusEvent::Message));
}

/// The middle frame of a three-frame message dropped: the whole message goes.
#[test]
fn test_rx_missed_fragment() {
    let mut wire = [0u8; 512];
    let mut body = [0u8; 300];
    for (i, b) in body.iter_mut().enumerate() {
        *b = i as u8;
    }
    let mut tx = FbusTx::new(fbus::FRAME_ID, fbus::DEV_PHONE, fbus::DEV_PC, Dialect::Gammu);
    let (n, _) = tx.encode_message(&mut wire, 0x1B, &body);
    assert_eq!(n, 130 + 130 + 70);
    let mut rx = FbusRx::new(fbus::FRAME_ID, fbus::DEV_PHONE, 512);
    assert_eq!(rx.bytes(&wire[..130]), (130, FbusEvent::Fragment));
    assert_eq!(rx.bytes(&wire[260..330]), (70, FbusEvent::ErrSequence));
    assert_eq!(rx.n_frames_ok, 2, "both frames were well-formed");
    assert_eq!(rx.n_messages, 0);
    assert!(!rx.in_msg);
}

/// Two malformed frames both GPL decoders mishandle, and an overflow: refused, never read out of bounds.
#[test]
fn test_rx_hardening() {
    let mut frame = [0u8; 32];
    // (a) FrameLength 0.
    let n = fbus::encode_frame(&mut frame, fbus::FRAME_ID, fbus::DEV_PHONE, fbus::DEV_PC, 0x1B, &[]);
    assert_eq!(n, 8);
    let mut rx = FbusRx::new(fbus::FRAME_ID, fbus::DEV_PHONE, 64);
    assert_eq!(rx.bytes(&frame[..n as usize]), (6, FbusEvent::ErrLength));
    // (b) a first frame claiming FramesToGo 0.
    let n = fbus::encode_frame(
        &mut frame,
        fbus::FRAME_ID,
        fbus::DEV_PHONE,
        fbus::DEV_PC,
        0x1B,
        &[0xAA, 0x00, 0x40],
    );
    let mut rx = FbusRx::new(fbus::FRAME_ID, fbus::DEV_PHONE, 64);
    assert_eq!(rx.bytes(&frame[..n as usize]), (n, FbusEvent::ErrSequence));
    assert!(!rx.in_msg);
    // (c) reassembly larger than the buffer is refused, not written.
    let mut wire = [0u8; 512];
    let mut body = [0u8; 300];
    for (i, b) in body.iter_mut().enumerate() {
        *b = i as u8;
    }
    let mut tx = FbusTx::new(fbus::FRAME_ID, fbus::DEV_PHONE, fbus::DEV_PC, Dialect::Gammu);
    let (n, _) = tx.encode_message(&mut wire, 0x1B, &body);
    let mut rx = FbusRx::new(fbus::FRAME_ID, fbus::DEV_PHONE, 64);
    assert_eq!(rx.bytes(&wire[..n as usize]), (130, FbusEvent::ErrOverflow));
    assert_eq!(rx.n_messages, 0);
}

/// The ACK policy: neither the trace channel nor an ACK is acknowledged; an inbound ACK is decoded, not
/// reassembled; the low-nibble mask.
#[test]
fn test_ack_policy() {
    assert!(fbus::type_needs_ack(0x1B));
    assert!(fbus::type_needs_ack(0xD1));
    assert!(!fbus::type_needs_ack(fbus::TYPE_TRACE));
    assert!(!fbus::type_needs_ack(fbus::TYPE_ACK));

    let ack = [0x1Eu8, 0x00, 0x0C, 0x7F, 0x00, 0x02, 0xD1, 0x05, 0xC3, 0x78];
    let mut out = [0u8; 32];
    assert!(fbus::checksum_ok(&ack));
    let mut rx = FbusRx::new(fbus::FRAME_ID, fbus::DEV_PHONE, 64);
    assert_eq!(rx.bytes(&ack), (ack.len() as u32, FbusEvent::Ack));
    assert_eq!(rx.frames_to_go_rx, 0xD1); // the acked TYPE
    assert_eq!(rx.seq_rx, 0x05); // the acked SEQ
    assert_eq!(rx.n_messages, 0);
    assert_eq!(rx.encode_ack_for(&mut out), 0);

    let mut frame = [0u8; 32];
    let n = fbus::encode_frame(
        &mut frame,
        fbus::FRAME_ID,
        fbus::DEV_PHONE,
        fbus::DEV_PC,
        0x1B,
        &[0x99, 0x01, 0x4B],
    );
    let mut rx = FbusRx::new(fbus::FRAME_ID, fbus::DEV_PHONE, 64);
    assert_eq!(rx.bytes(&frame[..n as usize]), (n, FbusEvent::Message));
    assert_eq!(rx.encode_ack_for(&mut out), 10);
    assert_eq!(out[3], fbus::TYPE_ACK);
    assert_eq!(out[6], 0x1B); // the type acknowledged
    assert_eq!(out[7], 0x0B); // 0x4B & 0x0F
}

/// Two links in one process, driven interleaved: each keeps its own counter.
#[test]
fn test_two_links_are_independent() {
    let (mut out_a, mut out_b) = ([0u8; 64], [0u8; 64]);
    let mut a = FbusTx::new(fbus::FRAME_ID, fbus::DEV_PHONE, fbus::DEV_PC, Dialect::Gammu);
    let mut b = FbusTx::new(fbus::FRAME_ID, fbus::DEV_PHONE, fbus::DEV_PC, Dialect::Gammu);
    for _ in 0..3 {
        let _ = a.encode_message(&mut out_a, 0x1B, &[0x01, 0x02]);
    }
    let _ = b.encode_message(&mut out_b, 0x1B, &[0x01, 0x02]);
    assert_eq!(a.seq, 3);
    assert_eq!(b.seq, 1);
    assert_eq!(out_a[9], 0x40 | 2); // link A is on its third message
    assert_eq!(out_b[9], 0x40); // link B on its first
}

#[test]
fn event_names_are_cs() {
    assert_eq!(FbusEvent::ErrTypeMix.as_str(), "ERR_TYPE_MIX");
    assert_eq!(FbusEvent::None.as_str(), "NONE");
}
