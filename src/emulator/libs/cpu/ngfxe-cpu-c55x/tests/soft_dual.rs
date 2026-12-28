// SPDX-License-Identifier: MPL-2.0

//! The soft-dual packets (the delta register's `L3-SD-FAMILY`, `L3-SD-MEM`, `L3-SD-MAR`, `L3-SD-XMEM-MMR`,
//! `L3-SD-YMEM-MMR`, `L3-SD-UNDECIDED`): two
//! instructions in one encoding, run as a parallel pair by the pipeline's phases. Both address stages work on the
//! registers before the packet, both execute stages on what the address stage leaves, with one write a phase. Cases are
//! hand-derived from SPRU374G §2.2/§2.4 and SPRU371F's phases; `ngfxe_isa_c55x::soft_dual`'s encoder builds them.

mod support;

use ngfxe_cpu_c55x::{BusError, Config, Lead3, Mode, Step, Stop, Trip};
use ngfxe_isa_c55x::decode::Unknown;
use ngfxe_isa_c55x::encode::{Encoded, encode_bits};
use ngfxe_isa_c55x::soft_dual::{encode_mar, encode_memory};
use support::Asm;
use support::a_unit::{self, MOV_SMEM_DST, MOV_SRC_SMEM, core, set, step, stop};
use support::p_unit;

/// `SUB Smem, src, dst`.
const SUB_SMEM: &str = "11010111 MMMMMMMM DDDDSSSS";
/// `MPYM[R][U] [T3 =]Smem, Tx, ACy`.
const MPYM_T: &str = "11010011 MMMMMMMM Urddu1tt";
/// `MOV[40] dbl(Lmem), ACx`.
const MOV_DBL_AC: &str = "11101101 MMMMMMMM xxdd100g";
/// `AND #k16, Smem`, which reads and writes its operand.
const AND_K16_SMEM: &str = "11110100 MMMMMMMM kkkkkkkk kkkkkkkk";
/// `AMAR Smem`.
const AMAR: &str = "10110100 MMMMMMMM";
/// `AMAR Smem, XAdst`.
const AMAR_XA: &str = "11101100 MMMMMMMM YYYY1110"; // not-a-model-name: an opcode bit pattern
/// `MOV dbl(Lmem), XAdst`.
const MOV_DBL_XA: &str = "11101101 MMMMMMMM YYYY1111"; // not-a-model-name: an opcode bit pattern
/// `MOV CDP, Smem`.
const MOV_CDP_SMEM: &str = "11100101 MMMMMMMM 000110xx";
/// `MACM[R] [T3 =]Smem, Cmem, ACx`.
const MACM_CMEM: &str = "11010001 MMMMMMMM Urdd00cc";
/// `AADD k8, TAx`, `AMOV TAx, TAy`, `ASUB k8, TAx`.
const AADD_K8: &str = "0001010E PPPPPPPP DDDD0100";
const AMOV_TA: &str = "0001010E SSSSxxxx DDDD0001";

const fn arc(n: u32) -> u32 {
    8 + n
}
const fn tc(n: u32) -> u32 {
    4 + n
}
/// A dual operand `XXX MMM`.
const fn xy(n: u8, mmm: u8) -> u8 {
    n << 3 | mmm
}

fn enc(bits: &str, fields: &[(u8, u32)]) -> Encoded {
    encode_bits(bits, fields, false, None, &[]).unwrap_or_else(|e| panic!("{bits}: {e:?}"))
}

fn program(p: &Encoded) -> Asm {
    let mut a = Asm::default();
    a.bytes.extend_from_slice(p.bytes());
    a.bytes.extend_from_slice(&[0x20, 0x20]);
    a
}

#[test]
fn the_discard_path_s_stores_into_two_circular_buffers() {
    // MOV T0, *AR0+ || MOV T1, *AR3+ (v2's discard path, A 04.08 0x01CD8F): BK03 = 8, AR0 and AR3 circular from BSA01
    // and BSA23, both at their buffers' ends: two stores, both pointers wrap
    let p = encode_memory(
        &enc(MOV_SRC_SMEM, &[(b'S', tc(0))]),
        &enc(MOV_SRC_SMEM, &[(b'S', tc(1))]),
        xy(0, 1),
        xy(3, 1),
    )
    .unwrap();
    assert_eq!(p.bytes().len(), 4);
    let (mut c, mut bus) = core(Config::lead3(), &program(&p));
    set(&mut c, Mode::Ar0lc, true);
    set(&mut c, Mode::Ar3lc, true);
    let r = c.regs_mut();
    r.mdp05 = 0x05;
    r.bk[0] = 8;
    r.bsa[0] = 0x0A7C; // BSA01
    r.bsa[1] = 0x0A84; // BSA23
    (r.ar[0], r.ar[3]) = (7, 7);
    (r.t[0], r.t[1]) = (0x1111, 0x2222);
    step(&mut c, &mut bus);
    assert_eq!(bus.writes, [(0x05_0A83, 0x1111), (0x05_0A8B, 0x2222)]);
    assert_eq!(
        (c.regs().ar[0], c.regs().ar[3]),
        (0, 0),
        "both wrap to their buffers' starts"
    );
    assert_eq!(c.regs().pc, 0x1004);
    assert_eq!(c.instret(), 2, "two instructions retired");
}

#[test]
fn both_operands_are_formed_before_the_packet_and_the_first_reads_the_second_s_update() {
    // MOV AR3, *AR2+ || MOV *AR3+, T0: the Ymem is formed from AR3 before the packet; the first's execute phase reads
    // AR3 after the address phase, with the second's post-increment (SPRU371F Figure 1-7: "ARx ... read and updated in
    // the AD phase"; "MOV ARx, ACx": X phase)
    let p = encode_memory(
        &enc(MOV_SRC_SMEM, &[(b'S', arc(3))]),
        &enc(MOV_SMEM_DST, &[(b'D', tc(0))]),
        xy(2, 1),
        xy(3, 1),
    )
    .unwrap();
    let (mut c, mut bus) = core(Config::lead3(), &program(&p));
    let r = c.regs_mut();
    r.mdp05 = 0x05;
    (r.ar[2], r.ar[3]) = (0x0100, 0x0200);
    bus.inner.put_words(0x05_0200, &[0xBEEF]);
    step(&mut c, &mut bus);
    assert_eq!(bus.writes, [(0x05_0100, 0x0201)], "AR3 as the address phase leaves it");
    assert_eq!(bus.reads, [0x05_0200], "the Ymem from AR3 before the packet");
    assert_eq!(
        (c.regs().ar[2], c.regs().ar[3], c.regs().t[0]),
        (0x0101, 0x0201, 0xBEEF)
    );
}

#[test]
fn the_pair_reads_before_it_writes_in_the_execute_phase() {
    // SUB *AR4+, AC3, T0 || MPYM *AR2+, T0, AC0 (the weighted-distance loop, A 04.08 0x82586A): the MPYM multiplies T0
    // as the packet found it, while the SUB writes T0 anew
    let p = encode_memory(
        &enc(SUB_SMEM, &[(b'D', tc(0)), (b'S', 3)]),
        &enc(MPYM_T, &[(b'd', 0), (b't', 0)]),
        xy(4, 1),
        xy(2, 1),
    )
    .unwrap();
    assert_eq!(p.bytes().len(), 6);
    let (mut c, mut bus) = core(Config::lead3(), &program(&p));
    set(&mut c, Mode::Sxmd, true);
    let r = c.regs_mut();
    r.mdp05 = 0x05;
    (r.ar[4], r.ar[2]) = (0x0100, 0x0200);
    r.ac[3] = 50;
    r.t[0] = 7;
    bus.inner.put_words(0x05_0100, &[20]);
    bus.inner.put_words(0x05_0200, &[3]);
    step(&mut c, &mut bus);
    assert_eq!(c.regs().t[0], 30, "T0 = AC3 - *AR4");
    assert_eq!(c.regs().ac[0], 21, "AC0 = *AR2 x T0 as the packet found it");
    assert_eq!((c.regs().ar[4], c.regs().ar[2]), (0x0101, 0x0201));
}

#[test]
fn one_pointer_modified_alike_moves_once_and_otherwise_stops() {
    // MOV *AR5+, AC0 || MOV *AR5+, AC1 (B 03.10 0x826442's shape): both members read the one word, AR5 + 1 once
    // (L3-DUAL-ONE-MOD across a soft-dual's operands)
    let two = |xm: u8, ym: u8| {
        encode_memory(
            &enc(MOV_SMEM_DST, &[(b'D', 0)]),
            &enc(MOV_SMEM_DST, &[(b'D', 1)]),
            xy(5, xm),
            xy(5, ym),
        )
        .unwrap()
    };
    let (mut c, mut bus) = core(Config::lead3(), &program(&two(1, 1)));
    c.regs_mut().mdp05 = 0x05;
    c.regs_mut().ar[5] = 0x0100;
    bus.inner.put_words(0x05_0100, &[0x0123]);
    step(&mut c, &mut bus);
    assert_eq!(bus.reads, [0x05_0100, 0x05_0100]);
    assert_eq!(
        (c.regs().ac[0], c.regs().ac[1], c.regs().ar[5]),
        (0x0123, 0x0123, 0x0101)
    );
    // *AR5 and *AR5+: one modification, made
    let (mut c, mut bus) = core(Config::lead3(), &program(&two(0, 1)));
    c.regs_mut().mdp05 = 0x05;
    c.regs_mut().ar[5] = 0x0100;
    step(&mut c, &mut bus);
    assert_eq!(c.regs().ar[5], 0x0101);
    // *AR5+ and *AR5-: two values for one register in one phase, a stop (SPRU374G section 2.2)
    let (mut c, mut bus) = core(Config::lead3(), &program(&two(1, 2)));
    c.regs_mut().ar[5] = 0x0100;
    assert!(matches!(stop(&mut c, &mut bus), Stop::Invalid(_)));
}

#[test]
fn the_first_s_execute_phase_write_outlasts_the_second_s_pointer_update() {
    // SUB *AR1-, T1, AR1 || MOV *AR1-, T0: both operands step AR1 alike (one address-phase write, L3-DUAL-ONE-MOD),
    // then the SUB writes it in the execute phase
    let p = encode_memory(
        &enc(SUB_SMEM, &[(b'D', arc(1)), (b'S', tc(1))]),
        &enc(MOV_SMEM_DST, &[(b'D', tc(0))]),
        xy(1, 2),
        xy(1, 2),
    )
    .unwrap();
    let (mut c, mut bus) = core(Config::lead3(), &program(&p));
    let r = c.regs_mut();
    r.mdp05 = 0x05;
    r.ar[1] = 0x0100;
    r.t[1] = 0x0050;
    bus.inner.put_words(0x05_0100, &[0x0010]);
    step(&mut c, &mut bus);
    assert_eq!((c.regs().ar[1], c.regs().t[0]), (0x0040, 0x0010));
    // SUB *AR2+, T1, AR1 || MOV *AR1+, T0: AR1, stepped by the second and written by the first, ends with the execute
    // phase's value
    let p = encode_memory(
        &enc(SUB_SMEM, &[(b'D', arc(1)), (b'S', tc(1))]),
        &enc(MOV_SMEM_DST, &[(b'D', tc(0))]),
        xy(2, 1),
        xy(1, 1),
    )
    .unwrap();
    let (mut c, mut bus) = core(Config::lead3(), &program(&p));
    let r = c.regs_mut();
    r.mdp05 = 0x05;
    (r.ar[1], r.ar[2]) = (0x0100, 0x0200);
    r.t[1] = 0x0050;
    bus.inner.put_words(0x05_0100, &[0x0011]);
    bus.inner.put_words(0x05_0200, &[0x0010]);
    step(&mut c, &mut bus);
    assert_eq!(
        (c.regs().ar[1], c.regs().ar[2], c.regs().t[0]),
        (0x0040, 0x0201, 0x0011)
    );
}

#[test]
fn the_first_s_execute_phase_reads_a_coefficient_second_s_cdp_update() {
    // MOV CDP, *AR0+ || MACM *(AR2 + T1), *CDP+, AC0: the second's Cmem steps CDP in the address phase, and the first
    // stores CDP as the address phase leaves it
    let p = encode_memory(
        &enc(MOV_CDP_SMEM, &[]),
        &enc(MACM_CMEM, &[(b'U', 0), (b'r', 0), (b'd', 0), (b'c', 0b01)]),
        xy(0, 1),
        xy(2, 0b100),
    )
    .unwrap();
    let (mut c, mut bus) = core(Config::lead3(), &program(&p));
    let r = c.regs_mut();
    r.mdp05 = 0x05;
    (r.ar[0], r.ar[2], r.t[1], r.cdp) = (0x0100, 0x0200, 0x0002, 0x0300);
    bus.inner.put_words(0x05_0200, &[3]);
    bus.inner.put_words(0x0300, &[5]);
    step(&mut c, &mut bus);
    assert_eq!(bus.writes, [(0x05_0100, 0x0301)], "CDP as the address phase leaves it");
    assert_eq!(
        (c.regs().cdp, c.regs().ar[0], c.regs().ar[2], c.regs().ac[0]),
        (0x0301, 0x0101, 0x0202, 15)
    );
}

#[test]
fn a_long_member_steps_its_pointer_by_two() {
    // MOV dbl(*AR1+), AC0 || MOV AC1, *AR2+: a long-word first (its pointer + 2), a word second
    let p = encode_memory(
        &enc(MOV_DBL_AC, &[(b'd', 0)]),
        &enc(MOV_SRC_SMEM, &[(b'S', 1)]),
        xy(1, 1),
        xy(2, 1),
    )
    .unwrap();
    let (mut c, mut bus) = core(Config::lead3(), &program(&p));
    let r = c.regs_mut();
    r.mdp05 = 0x05;
    (r.ar[1], r.ar[2]) = (0x0100, 0x0200);
    r.ac[1] = 0x5555;
    bus.inner.put_words(0x05_0100, &[0x0012, 0x3456]);
    step(&mut c, &mut bus);
    assert_eq!(c.regs().ac[0], 0x0012_3456);
    assert_eq!(bus.writes, [(0x05_0200, 0x5555)]);
    assert_eq!((c.regs().ar[1], c.regs().ar[2]), (0x0102, 0x0201));
}

#[test]
fn a_mar_second_runs_in_the_address_phase() {
    // MOV AC1, *AR6(T0) || AADD #1, T1 (A 04.08 0x826430): the first keeps its whole operand byte (*AR6(T0), with T0
    // as the packet found it), the AADD runs in the address phase
    let first = encode_bits(
        MOV_SRC_SMEM,
        &[(b'S', 1), (b'M', a_unit::ar(6, 0b0101))],
        false,
        None,
        &[],
    )
    .unwrap();
    let p = encode_mar(&first, &enc(AADD_K8, &[(b'P', 1), (b'D', tc(1))])).unwrap();
    assert_eq!(p.bytes().len(), 5);
    let (mut c, mut bus) = core(Config::lead3(), &program(&p));
    let r = c.regs_mut();
    r.mdp67 = 0x05;
    r.ar[6] = 0x0100;
    (r.t[0], r.t[1]) = (3, 9);
    r.ac[1] = 0x7777;
    step(&mut c, &mut bus);
    assert_eq!(bus.writes, [(0x05_0103, 0x7777)]);
    assert_eq!((c.regs().t[1], c.regs().ar[6]), (10, 0x0100));
    // MOV T1, *AR2 || AADD #1, T1: the first's execute phase reads what the address-phase MAR wrote
    let first = enc(MOV_SRC_SMEM, &[(b'S', tc(1)), (b'M', a_unit::ar(2, 0))]);
    let p = encode_mar(&first, &enc(AADD_K8, &[(b'P', 1), (b'D', tc(1))])).unwrap();
    let (mut c, mut bus) = core(Config::lead3(), &program(&p));
    c.regs_mut().mdp05 = 0x05;
    c.regs_mut().ar[2] = 0x0100;
    c.regs_mut().t[1] = 9;
    step(&mut c, &mut bus);
    assert_eq!(bus.writes, [(0x05_0100, 10)]);
    // MOV *AR1+, T0 || AMOV AR4, AR3 (A 04.08 0x8234E6): the first's operand byte whole, *AR1+
    let first = enc(MOV_SMEM_DST, &[(b'D', tc(0)), (b'M', a_unit::ar(1, 0b0001))]);
    let p = encode_mar(&first, &enc(AMOV_TA, &[(b'S', arc(4)), (b'D', arc(3))])).unwrap();
    let (mut c, mut bus) = core(Config::lead3(), &program(&p));
    let r = c.regs_mut();
    r.mdp05 = 0x05;
    (r.ar[1], r.ar[4]) = (0x0100, 0x4444);
    bus.inner.put_words(0x05_0100, &[0x0042]);
    step(&mut c, &mut bus);
    assert_eq!(
        (c.regs().t[0], c.regs().ar[1], c.regs().ar[3]),
        (0x0042, 0x0101, 0x4444)
    );
    // a MAR and the first's pointer modification writing one register: two writes in the address phase, a stop
    let first = enc(MOV_SMEM_DST, &[(b'D', tc(0)), (b'M', a_unit::ar(2, 0b0001))]);
    let p = encode_mar(&first, &enc(AADD_K8, &[(b'P', 1), (b'D', arc(2))])).unwrap();
    let (mut c, mut bus) = core(Config::lead3(), &program(&p));
    c.regs_mut().ar[2] = 0x0100;
    assert!(matches!(stop(&mut c, &mut bus), Stop::Invalid(_)));
}

#[test]
fn an_address_phase_first_and_a_memory_second() {
    // AMAR *AR3+ || MOV *AR3, T0: both formed from AR3 before the packet (the Ymem unmodified), AR3 + 1
    let p = encode_memory(
        &enc(AMAR, &[]),
        &enc(MOV_SMEM_DST, &[(b'D', tc(0))]),
        xy(3, 1),
        xy(3, 0),
    )
    .unwrap();
    let (mut c, mut bus) = core(Config::lead3(), &program(&p));
    c.regs_mut().mdp05 = 0x05;
    c.regs_mut().ar[3] = 0x0100;
    bus.inner.put_words(0x05_0100, &[0x0777]);
    step(&mut c, &mut bus);
    assert_eq!((c.regs().t[0], c.regs().ar[3]), (0x0777, 0x0101));
    // MOV *(AR3 + T1), T0 || AMAR *(AR3 + T1): the address-phase second runs first, and both operands leave AR3 at one
    // value, one write (L3-DUAL-ONE-MOD)
    let p = encode_memory(
        &enc(MOV_SMEM_DST, &[(b'D', tc(0))]),
        &enc(AMAR, &[]),
        xy(3, 0b100),
        xy(3, 0b100),
    )
    .unwrap();
    let (mut c, mut bus) = core(Config::lead3(), &program(&p));
    let r = c.regs_mut();
    r.mdp05 = 0x05;
    (r.ar[3], r.t[1]) = (0x0100, 0x0010);
    bus.inner.put_words(0x05_0100, &[0x0777]);
    step(&mut c, &mut bus);
    assert_eq!((c.regs().t[0], c.regs().ar[3]), (0x0777, 0x0110));
}

#[test]
fn the_first_members_word_read_reaches_an_mmr() {
    // MOV *AR0, AC0 || MOV AR4, *AR2 with AR0 at AC2L's offset (the A-DSP's video player reads AC2L so, its dither's
    // state, at 0x8410A6): both readings of the buses give the Xmem read the D bus, which reaches the MMRs
    // (L3-SD-XMEM-MMR); under the Lead3 the MMRs are every main data page's first 96 words
    let p = encode_memory(
        &enc(MOV_SMEM_DST, &[(b'D', 0)]),
        &enc(MOV_SRC_SMEM, &[(b'S', arc(4))]),
        xy(0, 0),
        xy(2, 0),
    )
    .unwrap();
    let (mut c, mut bus) = core(Config::lead3(), &program(&p));
    let r = c.regs_mut();
    r.mdp05 = 0x05;
    (r.ar[0], r.ar[2], r.ar[4]) = (0x0024, 0x0100, 0x0ABC);
    r.ac[2] = 0x00_1234_0567;
    step(&mut c, &mut bus);
    assert_eq!(c.regs().ac[0], 0x0567, "AC2L, through its MMR");
    assert_eq!(bus.writes, [(0x05_0100, 0x0ABC)]);
    assert!(bus.reads.is_empty(), "no memory read: the word is the register's");
    assert_eq!((c.regs().ifr[1], bus.inner.bus_errors.len()), (0, 0), "no bus error");
}

#[test]
fn an_mmr_through_the_other_operands_stops() {
    // the buses the evidence leaves open stop (L3-SD-UNDECIDED (8)): the Ymem written at an MMR's offset (after a read
    // of it too), the Xmem written there (the E bus by US 6,658,578, the F bus, which reaches none, by revision 2's
    // dual writes), and a long word through either (a long read takes both read buses)
    let packets = [
        // MOV *AR2, AC0 || AND #1, *AR3, the Ymem at an MMR
        (MOV_SMEM_DST, (b'D', 0), AND_K16_SMEM, (b'k', 1), (0x0100, 0x0012)),
        // MOV AC1, *AR2 || MOV dbl(*AR3), AC0, the Ymem at an MMR
        (MOV_SRC_SMEM, (b'S', 1), MOV_DBL_AC, (b'd', 0), (0x0100, 0x0024)),
        // MOV AC0, *AR2 || MOV AC1, *AR3, the Ymem at an MMR
        (MOV_SRC_SMEM, (b'S', 0), MOV_SRC_SMEM, (b'S', 1), (0x0100, 0x0012)),
        // the same, the Xmem at an MMR
        (MOV_SRC_SMEM, (b'S', 0), MOV_SRC_SMEM, (b'S', 1), (0x0012, 0x0100)),
        // MOV dbl(*AR2), AC0 || MOV AC1, *AR3, the Xmem at an MMR
        (MOV_DBL_AC, (b'd', 0), MOV_SRC_SMEM, (b'S', 1), (0x0024, 0x0100)),
    ];
    for (i, (a, fa, b, fb, (a2, a3))) in packets.into_iter().enumerate() {
        let p = encode_memory(&enc(a, &[fa]), &enc(b, &[fb]), xy(2, 0), xy(3, 0)).unwrap();
        let (mut c, mut bus) = core(Config::lead3(), &program(&p));
        c.regs_mut().mdp05 = 0x05;
        (c.regs_mut().ar[2], c.regs_mut().ar[3]) = (a2, a3);
        assert!(
            matches!(stop(&mut c, &mut bus), Stop::Invalid(w) if w.contains("L3-SD-UNDECIDED")),
            "packet {i}"
        );
        assert!(bus.writes.is_empty(), "packet {i}: nothing written");
    }
}

/// `MOV *AR2, AC0 || MOV *AR3, AC1`, four bytes, then `NOP`s.
fn two_loads() -> Asm {
    let p = encode_memory(
        &enc(MOV_SMEM_DST, &[(b'D', 0)]),
        &enc(MOV_SMEM_DST, &[(b'D', 1)]),
        xy(2, 0),
        xy(3, 0),
    )
    .unwrap();
    assert_eq!(p.bytes().len(), 4);
    let mut a = program(&p);
    a.bytes.extend_from_slice(&[0x20; 8]);
    a
}

/// What [`two_loads`]' core tells its bus of its first packet with AR3 at MMR `mmr`.
const fn told(mmr: u8) -> BusError {
    BusError {
        pc: support::CODE,
        mmr,
        instret: 0,
    }
}

/// IFR1's bus-error flag, vector 24's (SPRU371F Figure 2-13).
const BERRINTF: u16 = 1 << 8;

#[test]
fn the_second_members_word_read_of_an_mmr_is_a_bus_error_the_packet_goes_on_from() {
    // the Ymem is read on the C bus, which reaches no MMR (US 6,658,578 Table 47, SPRU371F Table 6-20): BERRINTF set,
    // the packet whole, the word 0, which no document assures (L3-SD-YMEM-MMR)
    for page in [0x00u8, 0x05, 0x16] {
        for mmr in [0x03u8, 0x12, 0x24, 0x5F] {
            let (mut c, mut bus) = core(Config::lead3(), &two_loads());
            let r = c.regs_mut();
            r.mdp05 = page;
            (r.ar[2], r.ar[3]) = (0x0100, u16::from(mmr));
            (r.ac[1], r.ac[2]) = (0x00_7654_3210, 0x00_1234_0567);
            r.ifr = [0x0040, 0x0005];
            bus.inner.put_words(u32::from(page) << 16 | 0x0100, &[0x0777]);
            let before = (*c.regs(), *c.tripwires());
            step(&mut c, &mut bus);
            let mut want = before.0;
            want.ifr[1] |= BERRINTF;
            (want.ac[0], want.ac[1]) = (0x0777, 0);
            want.pc = support::CODE + 4;
            assert_eq!(*c.regs(), want, "page {page:02X}h, MMR {mmr:02X}h");
            assert_eq!(*c.tripwires(), before.1);
            assert_eq!(c.instret(), 2);
            assert_eq!(bus.reads, [u32::from(page) << 16 | 0x0100], "the Xmem's word alone");
            assert!(bus.writes.is_empty());
            assert_eq!(bus.inner.bus_errors, [told(mmr)]);
        }
    }
    let said = told(3).to_string();
    assert!(
        said.contains("001000h") && said.contains("MMR 03h") && said.contains("L3-SD-YMEM-MMR"),
        "{said}"
    );
    // the control: the Ymem at the first word past the MMRs is memory's
    let (mut c, mut bus) = core(Config::lead3(), &two_loads());
    let r = c.regs_mut();
    r.mdp05 = 0x05;
    (r.ar[2], r.ar[3]) = (0x0100, 0x0060);
    bus.inner.put_words(0x05_0060, &[0x0999]);
    step(&mut c, &mut bus);
    assert_eq!((c.regs().ac[1], c.regs().ifr[1]), (0x0999, 0));
    assert_eq!(bus.inner.bus_errors, []);
}

#[test]
fn both_operands_at_an_mmr_read_the_register_and_a_bus_error() {
    // the first member's Xmem reaches the register (L3-SD-XMEM-MMR) in the packet whose Ymem's read is the bus error:
    // at two registers, and both at one, as the tone routine's packet has them
    for ymem in [0x0012u16, 0x0024] {
        let (mut c, mut bus) = core(Config::lead3(), &two_loads());
        let r = c.regs_mut();
        r.mdp05 = 0x05;
        (r.ar[2], r.ar[3]) = (0x0024, ymem);
        (r.ac[1], r.ac[2]) = (0x00_7654_3210, 0x00_1234_0567);
        step(&mut c, &mut bus);
        let r = c.regs();
        assert_eq!((r.ac[0], r.ac[1], r.ifr[1]), (0x0567, 0, BERRINTF), "AC2L, and 0");
        assert!(bus.reads.is_empty());
        assert_eq!(bus.inner.bus_errors, [told(ymem as u8)], "one, the Ymem's");
    }
}

#[test]
fn an_address_phase_second_at_an_mmr_is_no_bus_error() {
    // MOV *AR2, AC0 || AMAR *AR3+: the second reads nothing, so nothing reaches the bus; it runs first, and the first
    // member reads its register all the same
    let p = encode_memory(&enc(MOV_SMEM_DST, &[(b'D', 0)]), &enc(AMAR, &[]), xy(2, 0), xy(3, 1)).unwrap();
    let (mut c, mut bus) = core(Config::lead3(), &program(&p));
    let r = c.regs_mut();
    r.mdp05 = 0x05;
    (r.ar[2], r.ar[3]) = (0x0024, 0x0012);
    r.ac[2] = 0x00_1234_0567;
    step(&mut c, &mut bus);
    let r = c.regs();
    assert_eq!((r.ac[0], r.ar[3], r.ifr[1]), (0x0567, 0x0013, 0));
    assert_eq!(bus.inner.bus_errors, []);
}

/// [`two_loads`] with AR3 at MMR 12h on a core whose interrupts can be taken, every handler a `RETI`.
fn bus_error_core() -> (Lead3<ngfxe_cpu_c55x::BareBus>, ngfxe_cpu_c55x::BareBus) {
    let (mut c, mut bus) = support::core_with(Config::lead3(), &two_loads().bytes);
    p_unit::ready(&mut c, &mut bus);
    let r = c.regs_mut();
    r.mdp05 = 0;
    (r.ar[2], r.ar[3]) = (0x0100, 0x0012);
    (c, bus)
}

#[test]
fn an_enabled_bus_error_interrupt_is_taken_after_the_packet() {
    let (mut c, mut bus) = bus_error_core();
    assert_eq!(c.step(&mut bus), Step::Ran);
    assert_eq!(c.last().entry, None);
    assert_eq!((c.regs().pc, c.regs().ifr[1]), (support::CODE + 4, BERRINTF));
    // the next boundary enters vector 24, the flag cleared; its RETI goes back to the instruction after the packet
    assert_eq!(c.step(&mut bus), Step::Ran);
    assert_eq!(c.last().entry, Some((24, support::CODE + 4)));
    assert_eq!(c.last().bundle, Some(p_unit::handler(24)));
    assert_eq!((c.regs().pc, c.regs().ifr[1]), (support::CODE + 4, 0));
    assert_eq!(c.step(&mut bus), Step::Ran);
    assert_eq!((c.last().entry, c.regs().pc), (None, support::CODE + 5));
    assert_eq!(bus.bus_errors, [told(0x12)]);
}

#[test]
fn a_masked_bus_error_leaves_its_flag_and_the_program_goes_on() {
    // by IER1's bit 8, and by INTM
    for by_intm in [false, true] {
        let (mut c, mut bus) = bus_error_core();
        if by_intm {
            p_unit::set(&mut c, Mode::Intm, true);
        } else {
            c.regs_mut().ier[1] &= !BERRINTF;
        }
        for k in 0..4 {
            assert_eq!(c.step(&mut bus), Step::Ran);
            assert_eq!(c.last().entry, None);
            assert_eq!((c.regs().pc, c.regs().ifr[1]), (support::CODE + 4 + k, BERRINTF));
        }
        assert_eq!(bus.bus_errors, [told(0x12)], "one read, told once");
        // the flag waits: let through, the interrupt is taken
        p_unit::set(&mut c, Mode::Intm, false);
        c.regs_mut().ier[1] |= BERRINTF;
        assert_eq!(c.step(&mut bus), Step::Ran);
        assert_eq!(c.last().entry, Some((24, support::CODE + 7)));
        assert_eq!(c.regs().ifr[1], 0);
    }
}

/// A repeated packet raises the bus error in each iteration, the iteration whose `RPTCC` condition fails included: its
/// accesses are made (p. 5-409), only its registers are left as its address phase leaves them.
#[test]
fn a_repeated_packet_raises_the_bus_error_in_every_iteration() {
    // RPTCC #7, T0 != #0 then MOV *AR5+, T0 || MOV *AR3, T1 over the words 1, 0: two iterations performed, the third
    // fails; and with T0 = 0 from the start, where the failing iteration is the only one
    for (t0, performed) in [(5, 2), (0, 0)] {
        let mut a = Asm::default();
        a.ins("0000000E xCCCCCCC kkkkkkkk", &[(b'C', 0x14), (b'k', 7)], None, &[]); // cond 001 0100: T0 != #0
        let at = a.here(support::CODE);
        let p = encode_memory(
            &enc(MOV_SMEM_DST, &[(b'D', tc(0))]),
            &enc(MOV_SMEM_DST, &[(b'D', tc(1))]),
            xy(5, 1),
            xy(3, 0),
        )
        .unwrap();
        a.bytes.extend_from_slice(p.bytes());
        a.bytes.extend_from_slice(&[0x20, 0x20]);
        let (mut c, mut bus) = core(Config::lead3(), &a);
        let r = c.regs_mut();
        r.mdp05 = 0x05;
        (r.ar[5], r.ar[3]) = (0x0100, 0x0012);
        (r.t[0], r.t[1]) = (t0, 5);
        bus.inner.put_words(0x05_0100, &[1, 0, 9, 9, 9, 9, 9, 9, 9]);
        for _ in 0..=performed + 1 {
            step(&mut c, &mut bus);
        }
        let want: Vec<BusError> = (0..=performed)
            .map(|k| BusError {
                pc: at,
                mmr: 0x12,
                instret: 1 + 2 * k,
            })
            .collect();
        assert_eq!(bus.inner.bus_errors, want);
        let r = c.regs();
        assert_eq!((r.ifr[1], r.pc), (BERRINTF, at + 4));
        assert_eq!(
            r.t[1],
            if performed == 0 { 5 } else { 0 },
            "a failing iteration loads nothing"
        );
    }
}

#[test]
fn one_word_both_members_write_with_one_value_is_written_once() {
    // MOV AC0, *AR1+ || MOV AC0, *AR3- (the downlink speech processing's clearing loop, B 03.10 0x827879, A 04.08
    // 0x827777), with its two pointers met: under the Lead3 the word is written once, both pointers moved (the delta
    // register's L3-PAIR-ONE-WORD [D]); two values written there stop (SPRU374G §2.2, SPRU371F §1.6: undefined)
    let one = encode_memory(
        &enc(MOV_SRC_SMEM, &[(b'S', 0)]),
        &enc(MOV_SRC_SMEM, &[(b'S', 0)]),
        xy(1, 1),
        xy(3, 2),
    )
    .unwrap();
    assert_eq!(one.bytes().len(), 4);
    let (mut c, mut bus) = core(Config::lead3(), &program(&one));
    let r = c.regs_mut();
    r.mdp05 = 0x05;
    (r.ar[1], r.ar[3]) = (0x0140, 0x0140);
    r.ac[0] = 0x00_0000_1234;
    step(&mut c, &mut bus);
    assert_eq!(bus.writes, [(0x05_0140, 0x1234)], "the one word written once");
    assert_eq!((c.regs().ar[1], c.regs().ar[3]), (0x0141, 0x013F));
    assert_eq!(c.instret(), 2, "both members retired");
    // the pointers apart: two words
    let (mut c, mut bus) = core(Config::lead3(), &program(&one));
    let r = c.regs_mut();
    r.mdp05 = 0x05;
    (r.ar[1], r.ar[3]) = (0x013A, 0x0146);
    r.ac[0] = 0;
    step(&mut c, &mut bus);
    assert_eq!(bus.writes, [(0x05_013A, 0), (0x05_0146, 0)]);
    // two values into one word
    let two = encode_memory(
        &enc(MOV_SRC_SMEM, &[(b'S', 0)]),
        &enc(MOV_SRC_SMEM, &[(b'S', 1)]),
        xy(1, 1),
        xy(3, 2),
    )
    .unwrap();
    let (mut c, mut bus) = core(Config::lead3(), &program(&two));
    let r = c.regs_mut();
    r.mdp05 = 0x05;
    (r.ar[1], r.ar[3]) = (0x0140, 0x0140);
    (r.ac[0], r.ac[1]) = (0x1234, 0x5678);
    assert!(matches!(stop(&mut c, &mut bus), Stop::Invalid(w) if w.contains("written twice")));
}

#[test]
fn revision_2_runs_the_packet_too_and_undecided_forms_stop() {
    // MOV T0, *AR0+ || MOV T1, *AR3+ (R2-SOFT-DUAL): revision 2's pointers carry their own upper bits
    let p = encode_memory(
        &enc(MOV_SRC_SMEM, &[(b'S', tc(0))]),
        &enc(MOV_SRC_SMEM, &[(b'S', tc(1))]),
        xy(0, 1),
        xy(3, 1),
    )
    .unwrap();
    let (mut c, mut bus) = core(Config::rev2(), &program(&p));
    let r = c.regs_mut();
    ((r.arh[0], r.ar[0]), (r.arh[3], r.ar[3])) = ((0x05, 0x0100), (0, 0x0200));
    (r.t[0], r.t[1]) = (0x1111, 0x2222);
    step(&mut c, &mut bus);
    assert_eq!(bus.writes, [(0x05_0100, 0x1111), (0x00_0200, 0x2222)]);
    assert_eq!((c.regs().ar[0], c.regs().ar[3]), (0x0101, 0x0201));
    // MOV XAR3, dbl(*AR5) || AADD #2, AR3: the store reads the register after the address phase, so a copy loop's saved
    // pointer has moved on (R2-SOFT-DUAL)
    let mut a = Asm::default();
    a.bytes
        .extend_from_slice(&[0x8E, 0xA1, 0xBB, 0x14, 0xB5, 0x02, 0x20, 0x20]);
    let (mut c, mut bus) = core(Config::rev2(), &a);
    let r = c.regs_mut();
    ((r.arh[3], r.ar[3]), (r.arh[5], r.ar[5])) = ((0x12, 0x3456), (0x05, 0x0100));
    step(&mut c, &mut bus);
    assert_eq!(bus.writes, [(0x05_0100, 0x0012), (0x05_0101, 0x3458)]);
    assert_eq!((c.regs().arh[3], c.regs().ar[3]), (0x12, 0x3458));
    // AMAR *AR2, XAR6 || AMAR *AR7, XAR0 (R2-SOFT-DUAL): both pointers whole, all 23 bits
    let p2 = encode_memory(
        &enc(AMAR_XA, &[(b'Y', arc(6))]),
        &enc(AMAR_XA, &[(b'Y', arc(0))]),
        xy(2, 0),
        xy(7, 0),
    )
    .unwrap();
    let (mut c, mut bus) = core(Config::rev2(), &program(&p2));
    let r = c.regs_mut();
    ((r.arh[2], r.ar[2]), (r.arh[7], r.ar[7])) = ((0x12, 0x3456), (0x05, 0xFFFF));
    step(&mut c, &mut bus);
    let r = c.regs();
    assert_eq!((r.arh[6], r.ar[6]), (0x12, 0x3456));
    assert_eq!((r.arh[0], r.ar[0]), (0x05, 0xFFFF));
    assert_eq!((r.arh[2], r.ar[2]), (0x12, 0x3456));
    assert!(bus.reads.is_empty() && bus.writes.is_empty(), "an address alone");
    // MOV dbl(*AR5), XAR3 || AADD #2, AR5: the load's address from AR5 before the packet
    let load = encode_mar(
        &enc(MOV_DBL_XA, &[(b'M', 0xA1), (b'Y', arc(3))]),
        &enc(AADD_K8, &[(b'P', 2), (b'D', arc(5))]),
    )
    .unwrap();
    let (mut c, mut bus) = core(Config::rev2(), &program(&load));
    let r = c.regs_mut();
    (r.arh[5], r.ar[5]) = (0x05, 0x0100);
    bus.inner.put_words(0x05_0100, &[0x0012, 0x3456]);
    step(&mut c, &mut bus);
    let r = c.regs();
    assert_eq!((r.arh[3], r.ar[3]), (0x12, 0x3456));
    assert_eq!((r.arh[5], r.ar[5]), (0x05, 0x0102));
    // the Lead3 has none of the two
    for p in [&p2, &load] {
        let (mut c, mut bus) = core(Config::lead3(), &program(p));
        assert_eq!(stop(&mut c, &mut bus), Stop::Unknown(Unknown::Head(0x8E)));
    }
    // a second opcode outside the two classes: the head's unknown form (L3-SD-UNDECIDED (1))
    let mut a = program(&p);
    a.bytes[3] = 0x20;
    let (mut c, mut bus) = core(Config::lead3(), &a);
    assert_eq!(stop(&mut c, &mut bus), Stop::Unknown(Unknown::Head(0x8C)));
}

#[test]
fn a_repeated_packet_runs_each_iteration_as_a_pair() {
    // RPT #3 then MOV *AR2+, AC0 || MOV AC0, *AR3+: four iterations, each storing what AC0 held before it
    let mut a = Asm::default();
    a.ins("0100110E kkkkkkkk", &[(b'k', 3)], None, &[]);
    let p = encode_memory(
        &enc(MOV_SMEM_DST, &[(b'D', 0)]),
        &enc(MOV_SRC_SMEM, &[(b'S', 0)]),
        xy(2, 1),
        xy(3, 1),
    )
    .unwrap();
    a.bytes.extend_from_slice(p.bytes());
    a.bytes.extend_from_slice(&[0x20, 0x20]);
    let (mut c, mut bus) = core(Config::lead3(), &a);
    let r = c.regs_mut();
    r.mdp05 = 0x05;
    (r.ar[2], r.ar[3]) = (0x0100, 0x0200);
    r.ac[0] = 9;
    bus.inner.put_words(0x05_0100, &[1, 2, 3, 4]);
    for _ in 0..5 {
        step(&mut c, &mut bus);
    }
    assert_eq!(
        bus.writes,
        [(0x05_0200, 9), (0x05_0201, 1), (0x05_0202, 2), (0x05_0203, 3)]
    );
    assert_eq!((c.regs().ar[2], c.regs().ar[3], c.regs().ac[0]), (0x0104, 0x0204, 4));
    assert_eq!(c.instret(), 1 + 4 * 2);
}

/// `RPTCC` over a packet whose condition fails (p. 5-409): the failing iteration and the CSR iterations already in the
/// pipeline behind it run the packet's address phase, both operands formed on the registers before it. An auxiliary
/// register both dual operands modify alike moves once an iteration, as in the iterations performed (`L3-DUAL-ONE-MOD`
/// across the packet's operands, `L3-SD-MEM`).
#[test]
fn a_failing_conditional_repeat_runs_the_packet_s_address_phases_as_pairs() {
    // RPTCC #7, T0 != #0 then MOV *AR5+, T0 || MOV *AR5+, T1 over the words 2, 1, 0, 9...: three iterations performed,
    // the fourth fails; AR5 moves once in each of those and the 4 behind (CSR = min(4, iterations left)); RPTC(7-0) 5
    let mut a = Asm::default();
    a.ins("0000000E xCCCCCCC kkkkkkkk", &[(b'C', 0x14), (b'k', 7)], None, &[]); // cond 001 0100: T0 != #0
    let p = encode_memory(
        &enc(MOV_SMEM_DST, &[(b'D', tc(0))]),
        &enc(MOV_SMEM_DST, &[(b'D', tc(1))]),
        xy(5, 1),
        xy(5, 1),
    )
    .unwrap();
    a.bytes.extend_from_slice(p.bytes());
    a.bytes.extend_from_slice(&[0x20, 0x20]);
    let (mut c, mut bus) = core(Config::lead3(), &a);
    let r = c.regs_mut();
    r.mdp05 = 0x05;
    r.ar[5] = 0x0100;
    (r.t[0], r.t[1]) = (5, 5);
    bus.inner.put_words(0x05_0100, &[2, 1, 0, 9, 9, 9, 9, 9, 9]);
    let ars = c.regs().ar;
    for _ in 0..5 {
        step(&mut c, &mut bus);
    }
    let r = c.regs();
    assert_eq!((r.t[0], r.t[1], r.rptc, r.csr), (0, 0, 0x1405, 4));
    let mut want = ars;
    want[5] = 0x0100 + 3 + 1 + 4;
    assert_eq!(
        r.ar, want,
        "AR5 moved once in each of the 3 iterations, the failing one and the 4 behind it"
    );
}

/// Under a false `XCC` (96h, standalone) the packet is not read at all: neither member's address phase runs (SPRU374G
/// pp. 5-507 to 5-513: `XCC` decides from the address phase), so nothing of it is formed or checked, not even the
/// Ymem's circular buffer of no words here, which stops when made (SPRU371F §6.11.2, undefined).
#[test]
fn a_false_xcc_runs_nothing_of_the_packet() {
    let mut a = Asm::default();
    a.ins("10010110 0CCCCCCC", &[(b'C', 0x64)], None, &[]); // XCC TC1
    let p = encode_memory(
        &enc(MOV_SMEM_DST, &[(b'D', 0)]),
        &enc(MOV_SRC_SMEM, &[(b'S', 1)]),
        xy(2, 1),
        xy(3, 1),
    )
    .unwrap();
    a.bytes.extend_from_slice(p.bytes());
    let after = support::CODE + 2 + p.bytes().len() as u32;
    a.bytes.extend_from_slice(&[0x20, 0x20]);
    let (mut c, mut bus) = core(Config::lead3(), &a);
    set(&mut c, Mode::Tc1, false);
    set(&mut c, Mode::Ar3lc, true);
    let r = c.regs_mut();
    r.mdp05 = 0x05;
    (r.ar[2], r.ar[3], r.bk[0]) = (0x0100, 0x0200, 0);
    (r.ac[0], r.ac[1]) = (5, 6);
    step(&mut c, &mut bus);
    step(&mut c, &mut bus);
    assert!(bus.reads.is_empty() && bus.writes.is_empty());
    assert_eq!(
        (c.regs().pc, c.regs().ar[2], c.regs().ar[3], c.regs().ac[0]),
        (after, 0x0100, 0x0200, 5)
    );
    // the control: made, the Ymem's pointer update stops
    set(&mut c, Mode::Tc1, true);
    c.force_pc(support::CODE);
    step(&mut c, &mut bus);
    assert!(matches!(stop(&mut c, &mut bus), Stop::Invalid(w) if w.contains("circular")));
}

/// A register written in both phases (the second's Ymem pointer update, then the first's load) ends with the execute
/// phase's value, and [`Trip::PairSameDestination`] counts it (the frame's rule for every pair), even when the update
/// leaves 0, the frame's value for a member that wrote nothing.
#[test]
fn a_register_written_in_both_phases_keeps_the_execute_phase_s_value_and_trips() {
    // MOV *AR1+, AR3 || MOV *AR3+, T0: AR3 = FFFFh addresses word FFFFh and wraps to 0 in the address phase, then is
    // loaded with the word at AR1 in the execute phase
    let p = encode_memory(
        &enc(MOV_SMEM_DST, &[(b'D', arc(3))]),
        &enc(MOV_SMEM_DST, &[(b'D', tc(0))]),
        xy(1, 1),
        xy(3, 1),
    )
    .unwrap();
    let (mut c, mut bus) = core(Config::lead3(), &program(&p));
    let r = c.regs_mut();
    r.mdp05 = 0x05;
    (r.ar[1], r.ar[3]) = (0x0100, 0xFFFF);
    bus.inner.put_words(0x05_0100, &[0x4444]);
    bus.inner.put_words(0x05_FFFF, &[0x5555]);
    step(&mut c, &mut bus);
    assert_eq!(
        (c.regs().ar[1], c.regs().ar[3], c.regs().t[0]),
        (0x0101, 0x4444, 0x5555)
    );
    assert_eq!(c.tripwires().count(Trip::PairSameDestination), 1);
}

/// A local loop's last packet may end on the instruction buffer queue's 64th byte only as a paralleled instruction
/// (SPRU374G p. 5-399 [C]), and a soft-dual packet is one: two instructions run in parallel that pair with nothing
/// after them (the delta register's `L3-SD-FAMILY` [D]). The N-version reference runs such a loop too.
#[test]
fn a_local_loop_s_last_packet_may_end_on_the_queue_s_64th_byte_as_a_soft_dual_packet() {
    // the loop's first instruction at misalignment 3 (RPTBLOCAL after one NOP at an aligned address) and 61 bytes: 57
    // NOPs, then MOV *AR2+, AC0 || MOV AC1, *AR3+ (4 bytes) ending on the 64th: the loop is set up. The control, the
    // same loop ending in the single 4-byte MOV #1234h, *AR2, stops (Figure 5-4's case b)
    let packet = encode_memory(
        &enc(MOV_SMEM_DST, &[(b'D', 0)]),
        &enc(MOV_SRC_SMEM, &[(b'S', 1)]),
        xy(2, 1),
        xy(3, 1),
    )
    .unwrap();
    let single = enc(
        "11111011 MMMMMMMM KKKKKKKK KKKKKKKK",
        &[(b'M', a_unit::ar(2, 0)), (b'K', 0x1234)],
    );
    for (last, fits) in [(packet.bytes(), true), (single.bytes(), false)] {
        assert_eq!(last.len(), 4);
        let mut a = Asm::default();
        a.ins("0010000E", &[], None, &[]);
        a.ins("0100101E 1lllllll", &[(b'l', 57)], None, &[]);
        for _ in 0..57 {
            a.ins("0010000E", &[], None, &[]);
        }
        a.bytes.extend_from_slice(last);
        a.bytes.extend_from_slice(&[0x20, 0x20]);
        let (mut c, mut bus) = core(Config::lead3(), &a);
        step(&mut c, &mut bus);
        if fits {
            step(&mut c, &mut bus);
            let r = c.regs();
            assert_eq!((r.rsa[0], r.rea[0]), (support::CODE + 3, support::CODE + 3 + 57));
        } else {
            assert!(matches!(stop(&mut c, &mut bus), Stop::Invalid(w) if w.contains("64-byte")));
        }
    }
}

#[test]
fn a_false_xccpart_runs_the_packet_s_address_phase_alone() {
    // XCCPART TC1 (96h, standalone, false) then MOV *AR2+, AC0 || MOV AC1, *AR3+: both pointers move from the
    // registers before the packet, nothing is read into a register or stored
    let mut a = Asm::default();
    a.ins("10010110 1CCCCCCC", &[(b'C', 0x64)], None, &[]); // XCCPART TC1
    let p = encode_memory(
        &enc(MOV_SMEM_DST, &[(b'D', 0)]),
        &enc(MOV_SRC_SMEM, &[(b'S', 1)]),
        xy(2, 1),
        xy(3, 1),
    )
    .unwrap();
    a.bytes.extend_from_slice(p.bytes());
    a.bytes.extend_from_slice(&[0x20, 0x20]);
    let (mut c, mut bus) = core(Config::lead3(), &a);
    set(&mut c, Mode::Tc1, false);
    let r = c.regs_mut();
    r.mdp05 = 0x05;
    (r.ar[2], r.ar[3]) = (0x0100, 0x0200);
    (r.ac[0], r.ac[1]) = (5, 6);
    step(&mut c, &mut bus);
    step(&mut c, &mut bus);
    assert!(bus.writes.is_empty());
    assert_eq!((c.regs().ar[2], c.regs().ar[3], c.regs().ac[0]), (0x0101, 0x0201, 5));
}
