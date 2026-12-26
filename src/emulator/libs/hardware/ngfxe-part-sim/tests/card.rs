// SPDX-License-Identifier: MPL-2.0

//! The T=0 engine and the built-in GSM 11.11 card, driven the way the RH-20 SIM driver drives them.
//!
//! The SIM UART's tests (the UART with the card, and the SIMIF half of `test_state_roundtrip`) are in
//! `ngfxe-node-upp`'s `tests/sim_uart.rs`.

use ngfxe_device_bench::round_trip_bytes;
use ngfxe_emu_core::ResultCode;
use ngfxe_emu_state::{load, save};
use ngfxe_part_sim::{MiniSim, SimCard, card, minisim};

type Card = SimCard<MiniSim>;

fn card_fresh(pin: Option<&[u8]>) -> Card {
    SimCard::new(MiniSim::new(pin).expect("the card builds"))
}

fn drain(c: &mut Card, out: &mut [u8]) -> usize {
    let mut n = 0;
    while c.out_pending() > 0 && n < out.len() {
        out[n] = c.out_pop();
        n += 1;
    }
    n
}

fn send(c: &mut Card, b: &[u8]) {
    for &x in b {
        c.rx(x);
    }
}

const SEL: [u8; 5] = [0xA0, 0xA4, 0x00, 0x00, 0x02];
const MF: [u8; 2] = [0x3F, 0x00];
const GR: [u8; 5] = [0xA0, 0xC0, 0x00, 0x00, 22];

/// Power-on queues the ATR; SELECT, GET RESPONSE, READ BINARY and READ RECORD answer as the driver expects; a
/// PIN-enabled card says so and refuses a wrong PIN; a PPS is echoed and changes the etu.
#[test]
fn test_card() {
    let mut r = [0u8; 300];
    let mut c = card_fresh(None);
    assert_eq!(c.out_pending(), 0);
    c.power(true);
    let n = drain(&mut c, &mut r);
    assert_eq!(n, 5); // 3B 22 00 14 50
    assert_eq!(r[0], 0x3B); // TS: direct convention
    assert_eq!(r[2], 0x00); // TB1: no Vpp

    // SELECT MF: header, ACK, data, 9F 16
    send(&mut c, &SEL);
    assert_eq!(drain(&mut c, &mut r), 1);
    assert_eq!(r[0], 0xA4); // procedure byte = INS
    send(&mut c, &MF);
    assert_eq!(drain(&mut c, &mut r), 2);
    assert_eq!(r[0], 0x9F);
    assert_eq!(r[1], 22);
    // GET RESPONSE 22: INS + 22 bytes + 90 00; CHV1 disabled (b8 of byte 13)
    send(&mut c, &GR);
    assert_eq!(drain(&mut c, &mut r), 1 + 22 + 2);
    assert_eq!(r[0], 0xC0);
    assert_eq!(r[1 + 13] & 0x80, 0x80);
    assert_eq!(r[23], 0x90);
    assert_eq!(r[24], 0x00);

    // SELECT ICCID, READ BINARY 10
    send(&mut c, &SEL);
    drain(&mut c, &mut r);
    send(&mut c, &[0x2F, 0xE2]);
    assert_eq!(drain(&mut c, &mut r), 2);
    assert_eq!(r[1], 15); // an EF response
    send(&mut c, &[0xA0, 0xB0, 0x00, 0x00, 10]);
    assert_eq!(drain(&mut c, &mut r), 13);
    assert_eq!(r[1], 0x98); // ICCID starts 98 10 ...

    // DF_TELECOM / EF_SMS: GET RESPONSE carries the record length, READ RECORD returns a free record
    send(&mut c, &SEL);
    drain(&mut c, &mut r);
    send(&mut c, &[0x7F, 0x10]);
    drain(&mut c, &mut r);
    send(&mut c, &SEL);
    drain(&mut c, &mut r);
    send(&mut c, &[0x6F, 0x3C]);
    drain(&mut c, &mut r);
    send(&mut c, &[0xA0, 0xC0, 0x00, 0x00, 15]);
    assert_eq!(drain(&mut c, &mut r), 18);
    assert_eq!(r[1 + 14], 176); // record length
    send(&mut c, &[0xA0, 0xB2, 0x01, 0x04, 176]);
    assert_eq!(drain(&mut c, &mut r), 1 + 176 + 2);
    assert_eq!(r[1], 0x00); // status: free
    assert_eq!(r[177], 0x90);

    // EF_SMSP: one 40-byte parameter set naming the service centre (+15550100: length 5, international, BCD)
    send(&mut c, &SEL);
    drain(&mut c, &mut r);
    send(&mut c, &[0x6F, 0x42]);
    drain(&mut c, &mut r);
    send(&mut c, &[0xA0, 0xB2, 0x01, 0x04, 40]);
    assert_eq!(drain(&mut c, &mut r), 1 + 40 + 2);
    assert_eq!(r[1 + 12], 0xE1); // SC, PID, DCS, VP present
    assert!(r[1 + 25] == 0x05 && r[1 + 26] == 0x91 && r[1 + 27] == 0x51 && r[1 + 30] == 0x00);

    // not the GSM class: 6E 00, so the phone sees a plain GSM SIM
    send(&mut c, &[0x00, 0x70, 0x00, 0x00, 0x01]);
    assert_eq!(drain(&mut c, &mut r), 2);
    assert_eq!(r[0], 0x6E);
    assert_eq!(c.engine().n_outq_overflow(), 0);

    // PIN enabled: the DF says so and a wrong PIN is refused
    let mut c = card_fresh(Some(b"1234"));
    c.power(true);
    drain(&mut c, &mut r);
    send(&mut c, &SEL);
    drain(&mut c, &mut r);
    send(&mut c, &MF);
    drain(&mut c, &mut r);
    send(&mut c, &GR);
    drain(&mut c, &mut r);
    assert_eq!(r[1 + 13] & 0x80, 0x00);
    let verify = [0xA0, 0x20, 0x00, 0x01, 0x08];
    let bad = [b'0', b'0', b'0', b'0', 0xFF, 0xFF, 0xFF, 0xFF];
    let good = [b'1', b'2', b'3', b'4', 0xFF, 0xFF, 0xFF, 0xFF];
    send(&mut c, &verify);
    drain(&mut c, &mut r);
    send(&mut c, &bad);
    assert_eq!(drain(&mut c, &mut r), 2);
    assert_eq!(r[0], 0x98);
    send(&mut c, &verify);
    drain(&mut c, &mut r);
    send(&mut c, &good);
    assert_eq!(drain(&mut c, &mut r), 2);
    assert_eq!(r[0], 0x90);

    // PPS right after the ATR: echoed, and the etu follows TA1 (0x94 -> 64)
    let mut c = card_fresh(None);
    c.power(true);
    drain(&mut c, &mut r);
    send(&mut c, &[0xFF, 0x10, 0x94, 0xFF ^ 0x10 ^ 0x94]);
    assert_eq!(drain(&mut c, &mut r), 4);
    assert_eq!(r[2], 0x94);
    assert_eq!(c.engine().etu_clocks(), 64);
}

/// A card restored between SELECT and GET RESPONSE answers the GET RESPONSE as the original does.
#[test]
fn test_state_roundtrip() {
    let mut r = [0u8; 300];
    let mut r2 = [0u8; 300];
    let mut g = card_fresh(None);
    g.power(true);
    drain(&mut g, &mut r);
    send(&mut g, &SEL);
    drain(&mut g, &mut r);
    send(&mut g, &MF);
    assert_eq!(drain(&mut g, &mut r), 2); // 9F 16
    let mut c2 = card_fresh(None);
    round_trip_bytes("minisim", g.backend_mut(), c2.backend_mut());
    round_trip_bytes("simcard", g.engine_mut(), c2.engine_mut());
    assert_eq!(g, c2, "the twins differ after the restore");
    send(&mut g, &GR);
    send(&mut c2, &GR);
    let n = drain(&mut g, &mut r);
    let n2 = drain(&mut c2, &mut r2);
    assert_eq!(n, 25);
    assert_eq!(n2, n);
    assert_eq!(r[..n], r2[..n]);
    assert_eq!((card::STATE_VERSION, minisim::STATE_VERSION), (1, 1));
}

/// The sections' sizes from their field lists: `sim.card` 1,006 bytes, `sim.minisim` 4,825 (27 files of seven facts).
#[test]
fn the_sections_have_their_layouts() {
    let mut c = card_fresh(None);
    let card = save("sim.card", c.engine_mut()).unwrap();
    assert_eq!(
        card.len(),
        1 + 1 + 5 + 4 + 300 + 4 + 4 + 600 + 4 + 4 + 33 + 4 + 6 + 4 + 1 + 4 + 8 * 3 + 2 + 1
    );
    let ms = save("sim.minisim", c.backend_mut()).unwrap();
    assert_eq!(c.backend().files().len(), 27);
    assert_eq!(ms.len(), 8 + 27 * 7 * 8 + 3200 + 8 + 4 + 4 + 64 + 4 + 4 + 1 + 8 + 8);
    // the selection after the build: the MF, no EF
    assert_eq!(c.backend().selection(), (0, -1));
}

/// A snapshot whose indices lead out of the engine's or the card's arrays is refused, and what was restored before the
/// refusal holds no such index.
#[test]
fn a_section_that_would_index_out_of_bounds_is_refused() {
    let mut c = card_fresh(None);
    let mut bytes = save("sim.card", c.engine_mut()).unwrap();
    // hdr_n sits after powered, state and the 5 header bytes
    bytes[7..11].copy_from_slice(&5u32.to_le_bytes());
    let e = load("sim.card", c.engine_mut(), &bytes).unwrap_err();
    assert_eq!(e.code, ResultCode::ErrFormat);
    assert!(e.why.contains("the header count reads 5"), "{}", e.why);

    let mut ms = save("sim.minisim", c.backend_mut()).unwrap();
    let at = 8 + 27 * 7 * 8 + 3200 + 8; // cur_df
    ms[at..at + 4].copy_from_slice(&27i32.to_le_bytes());
    let e = load("sim.minisim", c.backend_mut(), &ms).unwrap_err();
    assert_eq!(e.code, ResultCode::ErrFormat);
    assert_eq!(c.backend().selection(), (0, -1), "the refused selection was not stored");
}

/// A card whose phone book has another length is another card: its section is refused by that file's size, and the card
/// here is as it was.
#[test]
fn a_section_of_a_shorter_phone_book_is_refused() {
    let mut ten = MiniSim::new(None).unwrap();
    let mut long = MiniSim::made(
        None,
        minisim::Make {
            names: 100,
            codes: false,
        },
    )
    .unwrap();
    let as_built = long.clone();
    let section = save("sim.minisim", &mut ten).unwrap();
    let e = load("sim.minisim", &mut long, &section).unwrap_err();
    assert_eq!(e.code, ResultCode::ErrMismatch);
    let sizes = "a file's size is 280 (0x118) in the snapshot and 2800 (0xAF0) in this machine";
    assert!(e.why.contains(sizes), "{}", e.why);
    assert_eq!(long, as_built);
}

/// The rest of the card's commands: STATUS pads to P3, UPDATE BINARY and RECORD land in the pool, READ RECORD walks
/// next/previous, RUN GSM ALGORITHM answers the fixed SRES/Kc through GET RESPONSE, and the acknowledged and refused
/// commands answer.
#[test]
fn every_command_answers_as_recorded() {
    let mut r = [0u8; 300];
    let mut c = card_fresh(None);
    c.power(true);
    drain(&mut c, &mut r);
    let mut cmd = |c: &mut Card, apdu: &[u8]| -> Vec<u8> {
        send(c, apdu);
        let n = drain(c, &mut r);
        r[..n].to_vec()
    };
    // STATUS with P3 = 30: INS, the 22-byte DF response and 8 zeros, 90 00
    let st = cmd(&mut c, &[0xA0, 0xF2, 0x00, 0x00, 30]);
    assert_eq!(st.len(), 1 + 30 + 2);
    assert_eq!(&st[1 + 22..1 + 30], &[0u8; 8]);
    // select the phone book (6F3A) under DF_TELECOM and write record 2, then read it back, then next and previous
    for fid in [[0x7F, 0x10], [0x6F, 0x3A]] {
        cmd(&mut c, &SEL);
        cmd(&mut c, &fid);
    }
    assert_eq!(cmd(&mut c, &[0xA0, 0xDC, 0x02, 0x04, 3]), [0xDC]);
    assert_eq!(cmd(&mut c, &[1, 2, 3]), [0x90, 0x00]);
    let rec = cmd(&mut c, &[0xA0, 0xB2, 0x02, 0x04, 28]);
    assert_eq!(&rec[..5], &[0xB2, 1, 2, 3, 0xFF]);
    assert_eq!(cmd(&mut c, &[0xA0, 0xB2, 0x00, 0x02, 28])[0], 0xB2, "next: record 3");
    assert_eq!(
        &cmd(&mut c, &[0xA0, 0xB2, 0x00, 0x03, 28])[..4],
        &[0xB2, 1, 2, 3],
        "previous: record 2"
    );
    // READ BINARY on a record file, UPDATE BINARY past the end
    assert_eq!(cmd(&mut c, &[0xA0, 0xB0, 0x00, 0x00, 1]), [0x94, 0x08]);
    assert_eq!(cmd(&mut c, &[0xA0, 0xD6, 0x01, 0x18, 8]), [0xD6]);
    assert_eq!(cmd(&mut c, &[9; 8]), [0x94, 0x02]);
    // RUN GSM ALGORITHM: 9F 0C, and GET RESPONSE carries twelve 5A
    assert_eq!(cmd(&mut c, &[0xA0, 0x88, 0x00, 0x00, 16]), [0x88]);
    assert_eq!(cmd(&mut c, &[0x11; 16]), [0x9F, 0x0C]);
    let gr = cmd(&mut c, &[0xA0, 0xC0, 0x00, 0x00, 12]);
    assert_eq!(&gr[1..13], &[0x5A; 12]);
    // GET RESPONSE for more than is pending: 67 0C
    assert_eq!(cmd(&mut c, &[0xA0, 0xC0, 0x00, 0x00, 13]), [0x67, 0x0C]);
    // acknowledged, refused, unknown
    assert_eq!(cmd(&mut c, &[0xA0, 0xFA, 0x00, 0x00, 0x00]), [0x90, 0x00]);
    assert_eq!(cmd(&mut c, &[0xA0, 0x12, 0x00, 0x00, 0x00]), [0x6F, 0x00]);
    assert_eq!(cmd(&mut c, &[0xA0, 0x70, 0x00, 0x00, 0x00]), [0x6D, 0x00]);
    assert_eq!(c.backend().n_unsupported(), 1);
    // a SELECT of nothing: 94 04
    cmd(&mut c, &SEL);
    assert_eq!(cmd(&mut c, &[0x7F, 0x40]), [0x94, 0x04]);
    // a PIN longer than eight digits is refused at the build
    assert_eq!(MiniSim::new(Some(b"123456789")).unwrap_err(), ResultCode::ErrInval);
    assert!(!MiniSim::new(Some(b"")).unwrap().chv1_enabled());
}
