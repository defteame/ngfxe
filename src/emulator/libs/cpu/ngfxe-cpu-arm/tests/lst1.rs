// SPDX-License-Identifier: MPL-2.0

//! The LST1 records (the file, its header and regions are the machine's): per executed instruction an `S` record, then
//! every data access the core tapped, in order; a reset's `Q` state with its `B` block; a data abort's `A` state and
//! `B` after the refused access's record; a prefetch abort's `P` in place of a step. The runner's order (the step's
//! item 14): the `S` record only when no prefetch abort is due.

mod support;

use ngfxe_cpu_arm::mgba::lst1::{self, BANKED_RECORD_LEN, DATA_RECORD_LEN, STATE_RECORD_LEN, STEP_RECORD_LEN};
use ngfxe_cpu_arm::mgba::{Arm7tdmi, TapKind};
use ngfxe_cpu_arm::{Arm7tdmiBe32, StepResult};
use support::FlatBus;

const ENTRY: u32 = 0x1000;

type Cpu = Arm7tdmi<Arm7tdmiBe32, FlatBus>;

fn le32(b: &[u8], at: usize) -> u32 {
    ngfxe_bytes::endian::le_u32(b, at).expect("a word inside the bytes")
}

/// One step as the runner records it; the stream grows by the step's records.
fn traced_step(cpu: &mut Cpu, bus: &mut FlatBus, steps: u64, out: &mut Vec<u8>) -> StepResult {
    if !cpu.pabt_due(steps) {
        out.extend_from_slice(&cpu.lst1_step_record(cpu.lst1_pc_t()));
    }
    let r = cpu.step(bus, steps);
    for (kind, size, addr, value) in bus.taps.drain(..) {
        let k = if kind == 'R' { TapKind::Read } else { TapKind::Write };
        out.extend_from_slice(&lst1::data_record(k, size, addr, value));
    }
    match r {
        StepResult::DataAbort => {
            out.extend_from_slice(&cpu.lst1_state_record(b'A'));
            out.extend_from_slice(&cpu.lst1_banked_record());
        }
        StepResult::PrefetchAbort => out.extend_from_slice(&cpu.lst1_state_record(b'P')),
        StepResult::Ran => {}
    }
    r
}

#[test]
fn record_sizes_and_the_fold() {
    let (mut cpu, mut bus): (Cpu, _) = (Arm7tdmi::new(), FlatBus::new(0x1_0000));
    bus.lay_arm(ENTRY, &[0xE3A0_0A02]);
    cpu.reset(&mut bus, ENTRY);
    for k in 0..15 {
        cpu.set_gpr(k, 0x0101_0101u32.wrapping_mul(k as u32 + 1));
    }
    // the fold, by hand: FNV-1 order over words, r0-r14 then CPSR & 0xF00000FF
    let mut h: u32 = 0x811C_9DC5;
    for k in 0..15 {
        h = h.wrapping_mul(0x0100_0193) ^ cpu.gpr(k);
    }
    h = h.wrapping_mul(0x0100_0193) ^ (cpu.cpsr() & 0xF000_00FF);
    assert_eq!(cpu.lst1_fold(), h);
    let s = cpu.lst1_step_record(ENTRY);
    assert_eq!(
        (s.len(), s[0], le32(&s, 1), le32(&s, 5)),
        (STEP_RECORD_LEN, b'S', ENTRY, h)
    );
    let z = cpu.lst1_state_record(b'Z');
    assert_eq!(z.len(), STATE_RECORD_LEN);
    assert_eq!(le32(&z, 1 + 4 * 15), ENTRY, "the next instruction, ARM");
    assert_eq!(le32(&z, 1 + 4 * 16), cpu.cpsr());
    assert_eq!(le32(&z, 1 + 4 * 18), ENTRY + 4, "the core's raw r15");
    let b = cpu.lst1_banked_record();
    assert_eq!((b.len(), b[0]), (BANKED_RECORD_LEN, b'B'));
    assert_eq!(le32(&b, 1 + 4 * 48), 0x13, "the privilege mode last");
    assert_eq!(
        lst1::data_record(TapKind::Write, 4, 0x2000, 0x2A).len(),
        DATA_RECORD_LEN
    );
}

#[test]
fn steps_then_their_accesses() {
    let (mut cpu, mut bus): (Cpu, _) = (Arm7tdmi::new(), FlatBus::new(0x1_0000));
    // mov r0,#0x2000 ; mov r1,#0x2A ; str r1,[r0] ; ldr r2,[r0]
    bus.lay_arm(ENTRY, &[0xE3A0_0A02, 0xE3A0_102A, 0xE580_1000, 0xE590_2000]);
    cpu.reset(&mut bus, ENTRY);
    let mut out = vec![];
    for s in 0..4 {
        traced_step(&mut cpu, &mut bus, s, &mut out);
    }
    cpu.reset(&mut bus, ENTRY);
    out.extend_from_slice(&cpu.lst1_state_record(b'Q'));
    out.extend_from_slice(&cpu.lst1_banked_record());

    let want = *b"SSSWSRQ";
    let mut p = 0;
    let mut steps = 0u32;
    for (k, &tag) in want.iter().enumerate() {
        assert_eq!(out[p], tag, "record {k}");
        match tag {
            b'S' => {
                assert_eq!(le32(&out, p + 1), ENTRY + 4 * steps);
                steps += 1;
                p += STEP_RECORD_LEN;
            }
            b'W' | b'R' => {
                assert_eq!((out[p + 1], le32(&out, p + 2), le32(&out, p + 6)), (4, 0x2000, 0x2A));
                p += DATA_RECORD_LEN;
            }
            _ => p += STATE_RECORD_LEN + BANKED_RECORD_LEN,
        }
    }
    assert_eq!(p, out.len());
}

#[test]
fn abort_events() {
    let (mut cpu, mut bus): (Cpu, _) = (Arm7tdmi::new(), FlatBus::new(0x1_0000));
    bus.refuse_undecoded = true;
    bus.source = "test";
    // mov r1,#0x100000 ; ldr r0,[r1] (refused) -- at the data abort vector: mov r0,#0x100000 ; bx r0 (refused)
    bus.lay_arm(ENTRY, &[0xE3A0_1601, 0xE591_0000]);
    bus.lay_arm(0x10, &[0xE3A0_0601, 0xE12F_FF10]);
    cpu.reset(&mut bus, ENTRY);
    let mut out = vec![];
    for s in 0..5 {
        traced_step(&mut cpu, &mut bus, s, &mut out);
    }
    let b = cpu.binding();
    assert_eq!((b.n_dabt, b.n_pabt), (1, 1));

    let want = *b"SSRASSP";
    let mut p = 0;
    for (k, &tag) in want.iter().enumerate() {
        assert_eq!(out[p], tag, "record {k}");
        match tag {
            b'S' => p += STEP_RECORD_LEN,
            b'R' => {
                assert_eq!(le32(&out, p + 2), 0x0010_0000, "the refused read");
                p += DATA_RECORD_LEN;
            }
            b'A' => {
                assert_eq!(le32(&out, p + 1 + 4 * 14), ENTRY + 4 + 8, "LR");
                assert_eq!(le32(&out, p + 1 + 4 * 15), 0x10, "pc");
                assert_eq!(le32(&out, p + 1 + 4 * 16) & 0x3F, 0x17, "Abort, ARM");
                p += STATE_RECORD_LEN;
                assert_eq!(out[p], b'B');
                p += BANKED_RECORD_LEN;
            }
            _ => {
                assert_eq!(le32(&out, p + 1 + 4 * 14), 0x0010_0000 + 4);
                assert_eq!(le32(&out, p + 1 + 4 * 15), 0x0C);
                p += STATE_RECORD_LEN;
            }
        }
    }
    assert_eq!(p, out.len());
}

/// A tag the format lacks is refused where it stands: `X` after the start's `Z` and `B` is an unknown record, not a
/// state event.
#[test]
fn an_x_record_is_an_unknown_tag() {
    let (mut cpu, mut bus): (Cpu, _) = (Arm7tdmi::new(), FlatBus::new(0x1_0000));
    bus.lay_arm(ENTRY, &[0xE3A0_0A02]);
    cpu.reset(&mut bus, ENTRY);
    let mut d = lst1::Lst1Writer::open(&[], &cpu).drain();
    d.extend_from_slice(&cpu.lst1_state_record(b'X'));
    let (_, mut r) = lst1::Lst1Reader::open(&d[..]).expect("the header");
    assert!(matches!(r.next_record(), Ok(Some(lst1::Lst1Record::State(_)))), "Z");
    assert!(matches!(r.next_record(), Ok(Some(lst1::Lst1Record::Banked(_)))), "B");
    let at = (8 + STATE_RECORD_LEN + BANKED_RECORD_LEN) as u64;
    assert_eq!(r.next_record().err(), Some(lst1::Lst1Error::UnknownRecord(b'X', at)));
}

#[test]
fn a_region_longer_than_the_file_is_a_cut() {
    // a header declaring one region of 0xFFFF_FFF0 bytes with its bytes present, and none of them: the reader reports
    // the cut where the bytes should start, having asked for no more than a chunk
    let mut d = b"LST1".to_vec();
    d.extend_from_slice(&1u32.to_le_bytes());
    let mut desc = [0u8; 44];
    desc[4..8].copy_from_slice(&0xFFFF_FFF0u32.to_le_bytes());
    desc[8..12].copy_from_slice(&1u32.to_le_bytes());
    desc[20..24].copy_from_slice(&1u32.to_le_bytes());
    d.extend_from_slice(&desc);
    assert!(matches!(lst1::Lst1Reader::open(&d[..]), Err(lst1::Lst1Error::Cut(52))));
}
