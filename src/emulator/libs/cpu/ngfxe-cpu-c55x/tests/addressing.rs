// SPDX-License-Identifier: MPL-2.0

//! The address engine: every addressing mode in both page models, derived by hand from SPRU371F chapter 6, SPRU374G
//! chapter 3 and Table 6-2 (not from the manuals' worked examples, which `tests/examples.rs` runs). The mode matrices
//! check ARMS × CPL × circular × the modifiers × the page models against the manual's rules, written apart from the
//! engine.

mod support;

use ngfxe_cpu_c55x::status::Mode;
use ngfxe_cpu_c55x::unit::ea::{circ_step, rev_add, rev_sub};
use ngfxe_cpu_c55x::{BusFault, Config, PageModel, Stop, Trip};
use ngfxe_emu_core::AddrSpace;
use ngfxe_isa_c55x::table::Qual;
use support::Asm;
use support::a_unit::{
    self, ABS16, ABS23, CDP, MOV_DBL_X_Y, MOV_SRC_SMEM, MOV_X_Y, ar, core, core_c54cm, dma, forget, read_long,
    read_word, set, step, stop, xy,
};

/// The two page models, each with the page the tests' AR3 (MDP05 or AR3H), AR6 (MDP67 or AR6H) and CDP (MDP or CDPH)
/// address in.
const MODELS: [(Config, u32, u32, u32); 2] = [(Config::lead3(), 0x05, 0x16, 0x10), (Config::rev2(), 0x13, 0x17, 0x01)];

/// Loads both models' page registers: each model addresses [`MODELS`]'s pages, the other's registers elsewhere.
fn pages(c: &mut a_unit::Core) {
    let r = c.regs_mut();
    r.mdp05 = 0x05;
    r.mdp67 = 0x16;
    r.dph = 0x10;
    r.arh = [0x13, 0x13, 0x13, 0x13, 0x13, 0x13, 0x17, 0x17];
    r.cdph = 0x01;
}

#[test]
fn every_single_operand_modifier_in_dsp_mode() {
    // AR3 = 100h, T0 = 10h, T1 = 20h, K16 = -16 (SPRU371F Table 6-4; the codes, SPRU374G Table 6-2):
    // (code, as a word (offset, AR3 after), as a long word (offset, AR3 after))
    type Case = (u32, (u16, u16), (u16, u16));
    let cases: [Case; 15] = [
        (0b0000, (0x100, 0x100), (0x100, 0x100)), // *AR3
        (0b0001, (0x100, 0x101), (0x100, 0x102)), // *AR3+
        (0b0010, (0x100, 0x0FF), (0x100, 0x0FE)), // *AR3-
        (0b0011, (0x100, 0x110), (0x100, 0x110)), // *(AR3 + T0)
        (0b0100, (0x100, 0x0F0), (0x100, 0x0F0)), // *(AR3 - T0)
        (0b0101, (0x110, 0x100), (0x110, 0x100)), // *AR3(T0)
        (0b0110, (0x0F0, 0x100), (0x0F0, 0x100)), // *AR3(#-16)
        (0b0111, (0x0F0, 0x0F0), (0x0F0, 0x0F0)), // *+AR3(#-16)
        (0b1001, (0x100, 0x120), (0x100, 0x120)), // *(AR3 + T1)
        (0b1010, (0x100, 0x0E0), (0x100, 0x0E0)), // *(AR3 - T1)
        (0b1011, (0x120, 0x100), (0x120, 0x100)), // *AR3(T1)
        (0b1100, (0x101, 0x101), (0x102, 0x102)), // *+AR3
        (0b1101, (0x0FF, 0x0FF), (0x0FE, 0x0FE)), // *-AR3
        // *(AR3 + T0B): bit 4 into 100h, no carry to propagate: 110h
        (0b1110, (0x100, 0x110), (0x100, 0x110)),
        // *(AR3 - T0B): bit 4 taken from 100h borrows down through bits 3-0 and out: 11Fh
        (0b1111, (0x100, 0x11F), (0x100, 0x11F)),
    ];
    for (cfg, page, _, _) in MODELS {
        for (code, word, long) in cases {
            let ext = matches!(code, 0b0110 | 0b0111).then_some(0xFFF0);
            for (a, want, is_long) in [
                (read_word(ar(3, code), ext, &[]), word, false),
                (read_long(ar(3, code), ext, &[]), long, true),
            ] {
                let (mut c, mut bus) = core(cfg, &a);
                pages(&mut c);
                let r = c.regs_mut();
                (r.ar[3], r.t[0], r.t[1], r.ar[0]) = (0x100, 0x10, 0x20, 0x30);
                step(&mut c, &mut bus);
                let at = page << 16 | u32::from(want.0);
                let reads = if is_long { vec![at, at ^ 1] } else { vec![at] };
                assert_eq!(bus.reads, reads, "{:?} code {code:04b} long {is_long}", cfg.page);
                assert_eq!(c.regs().ar[3], want.1, "{:?} code {code:04b} long {is_long}", cfg.page);
            }
        }
    }
}

#[test]
fn control_mode_makes_the_t1_increment_and_bit_reverse_codes_short_offsets() {
    // ARMS = 1 (SPRU371F Table 6-5, SPRU374G Table 6-2): PPP1 xxx1 is *ARn(short(#k3)), k3 = 1..7, not modified;
    // the other codes are as in DSP mode
    for (cfg, page, _, _) in MODELS {
        for code in 0b1001..=0b1111u32 {
            let (mut c, mut bus) = core(cfg, &read_word(ar(3, code), None, &[]));
            pages(&mut c);
            set(&mut c, Mode::Arms, true);
            c.regs_mut().ar[3] = 0x0100;
            step(&mut c, &mut bus);
            assert_eq!(bus.reads, [page << 16 | (0x100 + code - 8)], "code {code:04b}");
            assert_eq!(c.regs().ar[3], 0x0100, "code {code:04b}");
        }
        // *AR3+ and *(AR3 + T0) are unchanged by ARMS
        for (code, after) in [(0b0001u32, 0x101u16), (0b0011, 0x110)] {
            let (mut c, mut bus) = core(cfg, &read_word(ar(3, code), None, &[]));
            pages(&mut c);
            set(&mut c, Mode::Arms, true);
            (c.regs_mut().ar[3], c.regs_mut().t[0]) = (0x0100, 0x10);
            step(&mut c, &mut bus);
            assert_eq!((bus.reads[0], c.regs().ar[3]), (page << 16 | 0x100, after));
        }
    }
}

#[test]
fn c54cm_puts_ar0_in_t0_s_place() {
    // C54CM = 1: *(ARn ± AR0), *ARn(AR0), *(ARn ± AR0B) (SPRU371F Table 6-4); AR0 = 30h (bits 4-5), T0 = 10h ignored
    for (code, off, after) in [
        (0b0011u32, 0x100u16, 0x130u16),
        (0b0100, 0x100, 0x0D0),
        (0b0101, 0x130, 0x100),
        (0b1110, 0x100, 0x130), // bits 4-5 into 100h: no carry
    ] {
        let (mut c, mut bus) = core_c54cm(Config::lead3(), true, &read_word(ar(3, code), None, &[]));
        pages(&mut c);
        let r = c.regs_mut();
        (r.ar[3], r.t[0], r.ar[0]) = (0x100, 0x10, 0x30);
        step(&mut c, &mut bus);
        assert_eq!(
            (bus.reads[0], c.regs().ar[3]),
            (0x05_0000 | u32::from(off), after),
            "{code:04b}"
        );
    }
}

#[test]
fn a_pointer_wraps_at_64k_and_never_carries_into_its_page() {
    // SPRU374G §3.4.2: additions and subtractions modulo 64K; the page stays. Under the Lead3 the first 96 words of
    // every page are the MMRs (`crate::mmr`): *AR3- from 0 and *AR3(#2) from FFFFh read MMRs 00h and 01h, not the bus
    for (cfg, page, _, _) in MODELS {
        for (code, ext, ar3, off, after) in [
            (0b0001u32, None, 0xFFFFu16, 0xFFFFu16, 0x0000u16), // *AR3+
            (0b0010, None, 0x0000, 0x0000, 0xFFFF),             // *AR3-
            (0b0110, Some(2), 0xFFFF, 0x0001, 0xFFFF),          // *AR3(#2)
            (0b1101, None, 0x0000, 0xFFFF, 0xFFFF),             // *-AR3
        ] {
            let (mut c, mut bus) = core(cfg, &read_word(ar(3, code), ext, &[]));
            pages(&mut c);
            c.regs_mut().ar[3] = ar3;
            step(&mut c, &mut bus);
            let mmr = cfg.page == PageModel::Lead3Mdp && off < 0x60;
            let want = if mmr { vec![] } else { vec![page << 16 | u32::from(off)] };
            assert_eq!(
                (bus.reads.clone(), c.regs().ar[3]),
                (want, after),
                "{:?} {code:04b}",
                cfg.page
            );
        }
    }
}

/// Runs `MOV Smem, T3` with operand `m` over and over from `ar2`, AR2 circular in BK03's buffer at BSA23 = 2000h;
/// the addresses read and AR2 after each.
fn circle(m: u32, ext: Option<u32>, bk: u16, ar2: u16, n: usize, setup: impl Fn(&mut a_unit::Core)) -> Vec<(u32, u16)> {
    circle_in(Config::lead3(), m, ext, bk, ar2, n, setup)
}

/// [`circle`] under `cfg`.
fn circle_in(
    cfg: Config,
    m: u32,
    ext: Option<u32>,
    bk: u16,
    ar2: u16,
    n: usize,
    setup: impl Fn(&mut a_unit::Core),
) -> Vec<(u32, u16)> {
    let a = read_word(m, ext, &[]);
    let (mut c, mut bus) = core(cfg, &a);
    pages(&mut c);
    set(&mut c, Mode::Ar2lc, true);
    let r = c.regs_mut();
    (r.bk[0], r.bsa[1], r.ar[2]) = (bk, 0x2000, ar2);
    setup(&mut c);
    let mut out = Vec::new();
    for _ in 0..n {
        c.force_pc(support::CODE);
        forget(&mut bus);
        step(&mut c, &mut bus);
        out.push((bus.reads[0] & 0xFFFF, c.regs().ar[2]));
    }
    out
}

#[test]
fn a_circular_buffer_of_odd_size_wraps_at_both_edges() {
    // BK03 = 5 (SPRU371F §6.11.2): the index 0..4 at BSA23 + AR2; *AR2+ from 3 and *AR2- from 1
    assert_eq!(
        circle(ar(2, 0b0001), None, 5, 3, 6, |_| {}),
        [
            (0x2003, 4),
            (0x2004, 0),
            (0x2000, 1),
            (0x2001, 2),
            (0x2002, 3),
            (0x2003, 4)
        ]
    );
    assert_eq!(
        circle(ar(2, 0b0010), None, 5, 1, 4, |_| {}),
        [(0x2001, 0), (0x2000, 4), (0x2004, 3), (0x2003, 2)]
    );
    // the pre-modifiers move before the access: *+AR2 from 4 reads index 0, *-AR2 from 0 reads index 4
    assert_eq!(circle(ar(2, 0b1100), None, 5, 4, 1, |_| {}), [(0x2000, 0)]);
    assert_eq!(circle(ar(2, 0b1101), None, 5, 0, 1, |_| {}), [(0x2004, 4)]);
}

#[test]
fn the_index_is_the_low_bits_and_the_high_bits_stay() {
    // BK03 = 5: N = 3 (2^3 > 5), so AR2 = 1234h holds index 4 under high bits 1230h; the address is BSA23 + AR2
    // (SPRU371F §6.11.2: "the 4 LSBs of the pointer are forced to 0s" for N = 4)
    assert_eq!(circle(ar(2, 0b0001), None, 5, 0x1234, 1, |_| {}), [(0x3234, 0x1230)]);
    assert_eq!(circle(ar(2, 0b0010), None, 5, 0x1230, 1, |_| {}), [(0x3230, 0x1234)]);
}

#[test]
fn circular_long_words_step_by_two() {
    // BK03 = 6: 4 + 2 = 6 wraps to 0; BK03 = 5: 4 + 2 = 6 wraps to 1
    let long = |bk: u16, from: u16| {
        let (mut c, mut bus) = core(Config::lead3(), &read_long(ar(2, 0b0001), None, &[]));
        pages(&mut c);
        set(&mut c, Mode::Ar2lc, true);
        let r = c.regs_mut();
        (r.bk[0], r.bsa[1], r.ar[2]) = (bk, 0x2000, from);
        step(&mut c, &mut bus);
        (bus.reads.clone(), c.regs().ar[2])
    };
    assert_eq!(long(6, 4), (vec![0x05_2004, 0x05_2005], 0));
    assert_eq!(long(6, 0), (vec![0x05_2000, 0x05_2001], 2));
    assert_eq!(long(5, 4), (vec![0x05_2004, 0x05_2005], 1));
}

#[test]
fn circular_offsets_move_the_address_inside_the_buffer_not_the_pointer() {
    // "both pointer modification and address generation are ... circular" (SPRU371F §6.4.1.4): BK03 = 5
    // *AR2(T0), T0 = 3, from 4: index 7 - 5 = 2, AR2 stays
    assert_eq!(
        circle(ar(2, 0b0101), None, 5, 4, 1, |c| c.regs_mut().t[0] = 3),
        [(0x2002, 4)]
    );
    // *AR2(#-2) from 1: -1 + 5 = 4
    assert_eq!(circle(ar(2, 0b0110), Some(0xFFFE), 5, 1, 1, |_| {}), [(0x2004, 1)]);
    // *+AR2(#3) from 4: 2, and AR2 = 2
    assert_eq!(circle(ar(2, 0b0111), Some(3), 5, 4, 1, |_| {}), [(0x2002, 2)]);
    // *(AR2 + T1), T1 = -1, from 0: the address index 0, then -1 + 5 = 4
    assert_eq!(
        circle(ar(2, 0b1001), None, 5, 0, 1, |c| c.regs_mut().t[1] = 0xFFFF),
        [(0x2000, 4)]
    );
    // *(AR2 - T0), T0 = 3, from 1: -2 + 5 = 3
    assert_eq!(
        circle(ar(2, 0b0100), None, 5, 1, 1, |c| c.regs_mut().t[0] = 3),
        [(0x2001, 3)]
    );
    // *AR2(short(#3)) in control mode, from 3: 6 - 5 = 1
    assert_eq!(
        circle(ar(2, 0b1011), None, 5, 3, 1, |c| set(c, Mode::Arms, true)),
        [(0x2001, 3)]
    );
}

#[test]
fn the_buffer_sizes_at_their_edges() {
    // BK = 8: N = 4 (2^4 > 8), 7 + 1 wraps to 0; BK = 16: N = 5, 15 + 1 wraps; BK = 1: the index stays 0
    assert_eq!(circle(ar(2, 0b0001), None, 8, 7, 1, |_| {}), [(0x2007, 0)]);
    assert_eq!(circle(ar(2, 0b0001), None, 16, 15, 1, |_| {}), [(0x200F, 0)]);
    assert_eq!(circle(ar(2, 0b0001), None, 1, 0, 2, |_| {}), [(0x2000, 0), (0x2000, 0)]);
    // BK = FFFFh: N = 16, FFFEh + 1 wraps to 0 (BSA23 = 0 keeps the address inside the page)
    assert_eq!(
        circle(ar(2, 0b0001), None, 0xFFFF, 0xFFFE, 1, |c| c.regs_mut().bsa[1] = 0),
        [(0xFFFE, 0)]
    );
    // BSA23 + AR2 reaching FFFFh exactly is inside the rule ("must not increment the address beyond FFFFh", SPRU371F
    // §6.11.2): the word at FFFFh
    assert_eq!(
        circle(ar(2, 0b0000), None, 8, 7, 1, |c| c.regs_mut().bsa[1] = 0xFFF8),
        [(0xFFFF, 7)]
    );
    // breaking a rule SPRU371F §6.11.2 states, and leaves undefined when broken, stops the core: a move with BK = 0, a
    // step larger than BK (the Lead3's bound, L3-CIRC-STEP; revision 2's: next test), BSAxx plus the pointer past FFFFh
    for (bk, ar2, t0, bsa, mode) in [
        (0u16, 7u16, 0u16, 0x2000u16, ar(2, 0b0001)),
        (5, 1, 6, 0x2000, ar(2, 0b0011)),
        (5, 6, 7, 0x2000, ar(2, 0b0011)),
        (8, 7, 0, 0xFFFC, ar(2, 0b0000)),
    ] {
        let (mut c, mut bus) = core(Config::lead3(), &read_word(mode, None, &[]));
        pages(&mut c);
        set(&mut c, Mode::Ar2lc, true);
        let r = c.regs_mut();
        (r.bk[0], r.bsa[1], r.ar[2], r.t[0]) = (bk, bsa, ar2, t0);
        assert!(
            matches!(stop(&mut c, &mut bus), Stop::Invalid(w) if w.contains("§6.11.2")),
            "BK {bk}, AR2 {ar2}, T0 {t0}, BSA23 {bsa:04X}"
        );
    }
    // the pure function, both directions, over every index of an odd buffer
    for i in 0..7u16 {
        assert_eq!(circ_step(i, 1, 7), (i + 1) % 7);
        assert_eq!(circ_step(i, -1, 7), (i + 6) % 7);
        assert_eq!(circ_step(0x0A00 | i, 3, 7), 0x0A00 | ((i + 3) % 7));
    }
}

#[test]
fn a_circular_pointers_index_is_held_to_no_range() {
    /// The mode, BK03, AR2 and T0; then each step's word and AR2 after it.
    type Case = (u32, u16, u16, u16, &'static [(u32, u16)]);
    // the delta register's L3-CIRC-INDEX and R2-CIRC-INDEX: AR2 = 29h at BSA23 = 2000h is index 41 of a buffer of
    // BK03 = 32 words, or of one of no words, or index 9 of one of 8
    let t0 = |v: u16| move |c: &mut a_unit::Core| c.regs_mut().t[0] = v;
    for cfg in [Config::lead3(), Config::rev2()] {
        let page = cfg.page;
        for bk in [32, 8, 0] {
            assert_eq!(
                circle_in(cfg, ar(2, 0b0000), None, bk, 0x29, 2, |_| {}),
                [(0x2029, 0x29); 2],
                "{page:?}: *AR2 reads BSA23 + AR2 and leaves AR2, BK03 = {bk}"
            );
        }
        // moved: one sum, one comparison, one correction (US 6,363,470's Table 2)
        let cases: [Case; 8] = [
            // up from 41: 42 - 32 = 10, then inside
            (0b0001, 32, 0x29, 0, &[(0x2029, 10), (0x200A, 11)]),
            // down from 41: 40 is not below 0, so nothing is corrected; from 1, as ever, 1 - 3 + 32
            (0b0010, 32, 0x29, 0, &[(0x2029, 40)]),
            (0b0100, 32, 1, 3, &[(0x2001, 30)]),
            // a step of 0 makes the comparison all the same: 41 - 32
            (0b0011, 32, 0x29, 0, &[(0x2029, 9)]),
            // before the access, and an offset, which leaves AR2
            (0b1100, 32, 0x29, 0, &[(0x200A, 10)]),
            (0b0101, 32, 0x29, 3, &[(0x200C, 0x29)]),
            // the last index of N bits and the longest step: BK03 = 33, 63 + 32 - 33 = 62, the high bits kept
            (0b0011, 33, 0x123F, 32, &[(0x323F, 0x123E)]),
            // the buffer's size itself, a step down: inside again
            (0b0100, 0x400, 0x400, 0x40, &[(0x2400, 0x3C0), (0x23C0, 0x380)]),
        ];
        for (mode, bk, ar2, t, want) in cases {
            let got = circle_in(cfg, ar(2, mode), None, bk, ar2, want.len(), t0(t));
            assert_eq!(got, want, "{page:?}: mode {mode:04b}, BK03 {bk}, AR2 {ar2:04X}, T0 {t}");
        }
    }
    // the whole buffer (L3-CIRC-STEP, R2-CIRC-STEP), up and down: back where it began
    for cfg in [Config::lead3(), Config::rev2()] {
        for mode in [0b0011, 0b0100] {
            assert_eq!(
                circle_in(cfg, ar(2, mode), None, 41, 7, 1, t0(41)),
                [(0x2007, 7)],
                "{:?}: mode {mode:04b}",
                cfg.page
            );
        }
    }
}

#[test]
fn a_step_longer_than_the_ring_is_corrected_once_on_revision_2() {
    // the delta register's R2-CIRC-STEP, BK03 = 400h, the index 11 bits: *(AR2 - T0) and *(AR2 + T0), and *AR2(T0),
    // which leaves AR2
    let t0 = |v: u16| move |c: &mut a_unit::Core| c.regs_mut().t[0] = v;
    for (mode, ar2, t, word, after) in [
        // 402h down is two words back, 402h up two words on; 3FFh + 402h - 400h lies past the ring's end
        (0b0100, 0x460u16, 0x402u16, 0x2460u32, 0x05Eu16),
        (0b0100, 0x060, 0x402, 0x2060, 0x05E),
        (0b0011, 0x060, 0x402, 0x2060, 0x062),
        (0b0011, 0x3FF, 0x402, 0x23FF, 0x401),
        (0b0101, 0x060, 0x402, 0x2062, 0x060),
        (0b0101, 0x060, 0xFBFE, 0x205E, 0x060),
        // up to the last index of 11 bits
        (0b0011, 0x3FF, 0x800, 0x23FF, 0x7FF),
    ] {
        assert_eq!(
            circle_in(Config::rev2(), ar(2, mode), None, 0x400, ar2, 1, t0(t)),
            [(word, after)],
            "mode {mode:04b}, AR2 {ar2:04X}, T0 {t:04X}"
        );
    }
    // an index the one correction leaves below 0 or past its 11 bits: no source, so the core stops
    for (mode, ar2, t) in [
        (0b0100, 0x001u16, 0x402u16),
        (0b0011, 0x3FF, 0x801),
        (0b0011, 0x7FF, 0x401),
        (0b0101, 0x001, 0xFBFE),
    ] {
        let (mut c, mut bus) = core(Config::rev2(), &read_word(ar(2, mode), None, &[]));
        pages(&mut c);
        set(&mut c, Mode::Ar2lc, true);
        let r = c.regs_mut();
        (r.bk[0], r.bsa[1], r.ar[2], r.t[0]) = (0x400, 0x2000, ar2, t);
        assert!(
            matches!(stop(&mut c, &mut bus), Stop::Invalid(w) if w.contains("§6.11.2")),
            "mode {mode:04b}, AR2 {ar2:04X}, T0 {t:04X}"
        );
    }
}

#[test]
fn a_circular_pointer_of_no_words_moves_linearly_on_revision_2() {
    // the delta register's R2-CIRC-ZERO, from a speech encoder's search: MOV.CR *(AR3 + T0) << #16, AC1 with BK03 = 0 and
    // T0 = 5 walks every fifth word; BSA23 is added, and neither the index nor the step has a bound
    let walk = |mode: u32, bsa: u16, ar2: u16, t0: u16, by_mode: bool| {
        let q = if by_mode { vec![] } else { vec![Qual::Cr] };
        let mut a = read_word(ar(2, mode), None, &q);
        let again = a.bytes.clone();
        a.bytes.extend(again);
        let (mut c, mut bus) = core(Config::rev2(), &a);
        pages(&mut c);
        set(&mut c, Mode::Ar2lc, by_mode);
        let r = c.regs_mut();
        (r.bk[0], r.bsa[1], r.ar[2], r.t[0]) = (0, bsa, ar2, t0);
        step(&mut c, &mut bus);
        step(&mut c, &mut bus);
        let page = u32::from(c.regs().arh[2]) << 16;
        (bus.reads.iter().map(|a| a - page).collect::<Vec<_>>(), c.regs().ar[2])
    };
    for by_mode in [false, true] {
        // *(AR2 + T0), T0 = 5 and -4; *AR2+ and *AR2-; *AR2(T0), which leaves AR2
        assert_eq!(walk(0b0011, 0, 0x0127, 5, by_mode), (vec![0x0127, 0x012C], 0x0131));
        assert_eq!(walk(0b0011, 0, 0x0127, 0xFFFC, by_mode), (vec![0x0127, 0x0123], 0x011F));
        assert_eq!(walk(0b0001, 0x2000, 0x01FF, 0, by_mode), (vec![0x21FF, 0x2200], 0x0201));
        assert_eq!(walk(0b0010, 0x2000, 0x0200, 0, by_mode), (vec![0x2200, 0x21FF], 0x01FE));
        assert_eq!(walk(0b0101, 0x2000, 0x0127, 5, by_mode), (vec![0x212C; 2], 0x0127));
    }
}

#[test]
fn a_speech_filter_reads_its_state_out_of_ac3_through_a_circular_pointer() {
    // L3-CIRC-INDEX's evidence, the lattice filter of a voice recorder's coder: MACR.CR *AR7, *CDP+, AC1 :: MACR *AR0+,
    // *CDP+, AC3 with AR7 = 29h, MDP67 = 0 and BSA67 = 0, BK47 another routine's 32. Word 29h of page 0 is AC3H, read
    // before the second member writes AC3; the other two pointers wrap in their own buffers of 8
    let mut a = Asm::default();
    a.ins(
        "10000011 mmmmmmnn nnnn00cc uwddbbgr",
        &[
            (b'm', xy(7, 0)),
            (b'n', xy(0, 1)),
            (b'c', 1),
            (b'd', 1),
            (b'b', 3),
            (b'r', 1),
        ],
        None,
        &[Qual::Cr],
    );
    let (mut c, mut bus) = core(Config::lead3(), &a);
    pages(&mut c);
    set(&mut c, Mode::Frct, false);
    let r = c.regs_mut();
    r.mdp67 = 0;
    (r.bk, r.bsa) = ([8, 32, 8], [0x0300, 0, 0, 0, 0x0500]);
    (r.ar[7], r.ar[0], r.cdp) = (0x29, 7, 7);
    (r.ac[1], r.ac[3]) = (0, 0x4000_1234);
    bus.inner.put_words(0x05_0307, &[0x2000]);
    bus.inner.put_words(0x10_0507, &[0x4000]);
    step(&mut c, &mut bus);
    let r = c.regs();
    assert_eq!(r.ac[1], 0x1000_0000, "AC3H (4000h) times the coefficient, rounded");
    assert_eq!(
        r.ac[3], 0x4800_0000,
        "AC3 (40001234h) plus the word times the coefficient, rounded"
    );
    assert_eq!((r.ar[7], r.ar[0], r.cdp), (0x29, 0, 0));
}

#[test]
fn the_qualifiers_override_st2() {
    // .CR: circular though AR2LC is clear; .LR: linear though it is set (SPRU374G pp. 5-149, 5-161)
    // AR2 = 104h: index 4 of BK03 = 5 (its bits above the buffer's kept), linear above the MMR block
    for (lc, q, off, after) in [
        (false, Qual::Cr, 0x2104u32, 0x0100u16),
        (true, Qual::Lr, 0x0104, 0x0105),
    ] {
        let (mut c, mut bus) = core(Config::lead3(), &read_word(ar(2, 0b0001), None, &[q]));
        pages(&mut c);
        set(&mut c, Mode::Ar2lc, lc);
        let r = c.regs_mut();
        (r.bk[0], r.bsa[1], r.ar[2]) = (5, 0x2000, 0x0104);
        step(&mut c, &mut bus);
        assert_eq!((bus.reads[0], c.regs().ar[2]), (0x05_0000 | off, after), "{q:?}");
    }
    // both on one instruction
    let (mut c, mut bus) = core(Config::lead3(), &read_word(ar(2, 0b0001), None, &[Qual::Cr, Qual::Lr]));
    assert!(matches!(stop(&mut c, &mut bus), Stop::Invalid(_)));
}

#[test]
fn each_pointer_has_its_buffer_registers() {
    // SPRU371F Table 6-26: AR0/1 BSA01, AR2/3 BSA23, AR4/5 BSA45, AR6/7 BSA67 (BK03 for AR0-3, BK47 for AR4-7),
    // CDP BSAC with BKC; each pointer at its buffer's last index wraps to 0 on *p+
    let bsa = [0x1000u16, 0x2000, 0x3000, 0x4000, 0x5000];
    let (bk03, bk47, bkc) = (3u16, 5u16, 7u16);
    for n in 0..8u32 {
        let (mut c, mut bus) = core(Config::lead3(), &read_word(ar(n, 0b0001), None, &[]));
        set(&mut c, Mode::arlc(n as u8), true);
        let size = if n < 4 { bk03 } else { bk47 };
        let r = c.regs_mut();
        (r.bk, r.bsa) = ([bk03, bk47, bkc], bsa);
        (r.mdp05, r.mdp67) = (0x05, 0x16);
        r.ar[n as usize] = size - 1;
        step(&mut c, &mut bus);
        let page = if n <= 5 { 0x05 } else { 0x16 };
        let want = page << 16 | u32::from(bsa[(n / 2) as usize] + size - 1);
        assert_eq!((bus.reads[0], c.regs().ar[n as usize]), (want, 0), "AR{n}");
    }
    // CDP: BSAC, BKC, CDPLC; its page MDP
    let (mut c, mut bus) = core(Config::lead3(), &read_word(CDP[1], None, &[]));
    set(&mut c, Mode::Cdplc, true);
    let r = c.regs_mut();
    (r.bk, r.bsa, r.dph, r.cdp) = ([bk03, bk47, bkc], bsa, 0x10, bkc - 1);
    step(&mut c, &mut bus);
    assert_eq!((bus.reads[0], c.regs().cdp), (0x10_5006, 0));
    // C54CM = 1: BK03 serves AR4-7 too (SPRU371F §6.11.3): AR6 at index 2 of BK03's 3 wraps to 0
    let (mut c, mut bus) = core_c54cm(Config::lead3(), true, &read_word(ar(6, 0b0001), None, &[]));
    set(&mut c, Mode::Ar6lc, true);
    let r = c.regs_mut();
    (r.bk, r.bsa, r.mdp67, r.ar[6]) = ([bk03, bk47, bkc], bsa, 0x16, 2);
    step(&mut c, &mut bus);
    assert_eq!((bus.reads[0], c.regs().ar[6]), (0x16_4002, 0));
}

/// Bits `0..n` of `i` reversed: the FFT's bit-reversed order, computed apart from the engine.
fn bitrev(i: u32, n: u32) -> u32 {
    (0..n).fold(0, |acc, b| acc | ((i >> b) & 1) << (n - 1 - b))
}

/// Runs `MOV *(AR1 ± T0B), T3` `count` times from AR1 = `base` with T0 = `t0`: the offsets read, from `base`. A
/// `base` above the sequence's bits keeps the reads out of the MMR block, which under the Lead3 is in every page.
fn reversed(code: u32, t0: u16, count: usize, cfg: Config, base: u16) -> Vec<u32> {
    let (mut c, mut bus) = core(cfg, &read_word(ar(1, code), None, &[]));
    pages(&mut c);
    (c.regs_mut().ar[1], c.regs_mut().t[0]) = (base, t0);
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        c.force_pc(support::CODE);
        forget(&mut bus);
        step(&mut c, &mut bus);
        out.push((bus.reads[0] & 0xFFFF) - u32::from(base));
    }
    out
}

#[test]
fn bit_reversed_sequences_of_every_size() {
    // *(AR1 + T0B) with T0 = N/2 visits 0..N-1 in bit-reversed order and returns to 0 (SPRU371F §6.5.3.9: the carry
    // propagated from the MSB down), for N = 2 .. 1024, in both page models
    for (cfg, page, _, _) in MODELS {
        for n in 1..=10u32 {
            let size = 1u32 << n;
            let got = reversed(0b1110, (size / 2) as u16, size as usize + 1, cfg, 0x1000);
            let mut want: Vec<u32> = (0..size).map(|i| bitrev(i, n)).collect();
            want.push(0);
            assert_eq!(got, want, "{:?} N = {size}", cfg.page);
            let _ = page;
        }
    }
    // the widest: N = 2^15 and 2^16 (T0 = 4000h, 8000h), the sequence's start and its return to 0. From 0, so in
    // revision 2's page model, whose MMRs are page 0's alone (the pointer's page here is 13h)
    assert_eq!(
        reversed(0b1110, 0x4000, 8, Config::rev2(), 0),
        [0, 0x4000, 0x2000, 0x6000, 0x1000, 0x5000, 0x3000, 0x7000]
    );
    assert_eq!(
        reversed(0b1110, 0x8000, 4, Config::rev2(), 0),
        [0, 0x8000, 0x4000, 0xC000]
    );
    assert_eq!(rev_add(0x7FFF, 0x4000), 0, "the last of 2^15 returns to 0");
    assert_eq!(rev_add(0xFFFF, 0x8000), 0, "the last of 2^16 returns to 0");
}

#[test]
fn bit_reversed_subtraction_walks_the_order_backwards() {
    // *(AR1 - T0B): the reverse borrow; from 0 the addresses are the bit-reversed order of 0, N-1, N-2, ...
    for n in 1..=8u32 {
        let size = 1u32 << n;
        let got = reversed(0b1111, (size / 2) as u16, size as usize, Config::lead3(), 0x1000);
        let want: Vec<u32> = (0..size).map(|k| bitrev((size - k) % size, n)).collect();
        assert_eq!(got, want, "N = {size}");
    }
    assert_eq!(rev_sub(0, 4), 7);
    assert_eq!(rev_sub(7, 4), 3);
}

#[test]
fn a_bit_reversed_pointer_configured_circular_takes_its_buffer_start_and_moves() {
    // SPRU371F §6.5.3.9 note: BSAxx is added to ARn (by ARnLC or .CR), which moves with reverse carry all the same and
    // is held to no buffer (L3-REV-CIRC, R2-REV-CIRC: the next two tests). AR1 = 5, T0 = 4, a buffer at 100h: 5 + 4
    // with reverse carry is 3, 5 - 4 is 1, whether the buffer has 8 words, fewer than the index or none
    for (cfg, page) in [(Config::rev2(), 0x13u32), (Config::lead3(), 0x05)] {
        for (lc, q) in [(true, vec![]), (false, vec![Qual::Cr])] {
            for (code, moved) in [(0b1110, rev_add(0x0005, 4)), (0b1111, rev_sub(0x0005, 4))] {
                for bk in [8, 3, 0] {
                    let (mut c, mut bus) = core(cfg, &read_word(ar(1, code), None, &q));
                    pages(&mut c);
                    set(&mut c, Mode::Ar1lc, lc);
                    let r = c.regs_mut();
                    (r.bsa[0], r.bk[0], r.ar[1], r.t[0]) = (0x0100, bk, 0x0005, 4);
                    step(&mut c, &mut bus);
                    assert_eq!(
                        (bus.reads[0], c.regs().ar[1]),
                        (page << 16 | 0x0105, moved),
                        "{:?} {q:?} code {code:04b} BK {bk}",
                        cfg.page
                    );
                }
            }
        }
    }
    assert_eq!((rev_add(0x0005, 4), rev_sub(0x0005, 4)), (0x0003, 0x0001));
}

#[test]
fn the_firmwares_bit_reversed_copy_into_a_circular_buffer() {
    // L3-REV-CIRC's evidence, the FFT's loop (A 04.08 0x82729B): AR2 = 0 circular at BSA23 = 2B1Ah, T0 = N,
    // MOV AC0, dbl(*(AR2 + T0B)) N times. The long words land in bit-reversed order and no buffer holds the index (the
    // replay's calls: N = 64, BK03 = 128; the boot's: N = 128 with BK03 = 24, the index running to 254). The last
    // move's reverse carry runs out through bit 0 (AR2 = 1 after it). Revision 2 does the same (R2-REV-CIRC)
    for (n, bits, bk) in [(64u16, 6u32, 128u16), (128, 7, 24)] {
        for cfg in [Config::rev2(), Config::lead3()] {
            let (mut c, mut bus) = core(cfg, &read_long(ar(2, 0b1110), None, &[]));
            pages(&mut c);
            set(&mut c, Mode::Ar2lc, true);
            let r = c.regs_mut();
            (r.bsa[1], r.bk[0], r.ar[2]) = (0x2B1A, bk, 0);
            let mut offsets = Vec::new();
            for _ in 0..n {
                // (the long read loads pair(T0): T0 back to N before each, as the loop's store leaves it)
                c.regs_mut().t[0] = n;
                c.force_pc(support::CODE);
                forget(&mut bus);
                step(&mut c, &mut bus);
                offsets.push((bus.reads[0] & 0xFFFF) - 0x2B1A);
            }
            let want: Vec<u32> = (0..u32::from(n)).map(|i| 2 * bitrev(i, bits)).collect();
            assert_eq!(offsets, want, "{:?} N = {n}", cfg.page);
            assert_eq!(c.regs().ar[2], 1, "{:?} N = {n}", cfg.page);
        }
    }
}

#[test]
fn the_cdp_modes_in_both_page_models() {
    // CDP = 200h, K16 = 10h (SPRU371F Table 6-9): (mode, word (offset, CDP after), long (offset, CDP after));
    // the page: MDP on the Lead3 [R: US 6,363,470 Table 1], CDPH in revision 2
    let cases = [
        (0usize, (0x200u16, 0x200u16), (0x200u16, 0x200u16)),
        (1, (0x200, 0x201), (0x200, 0x202)),
        (2, (0x200, 0x1FF), (0x200, 0x1FE)),
        (3, (0x210, 0x200), (0x210, 0x200)),
        (4, (0x210, 0x210), (0x210, 0x210)),
    ];
    for (cfg, _, _, page) in MODELS {
        for (mode, word, long) in cases {
            let ext = (mode >= 3).then_some(0x10);
            for (a, want, is_long) in [
                (read_word(CDP[mode], ext, &[]), word, false),
                (read_long(CDP[mode], ext, &[]), long, true),
            ] {
                let (mut c, mut bus) = core(cfg, &a);
                pages(&mut c);
                c.regs_mut().cdp = 0x200;
                step(&mut c, &mut bus);
                let at = page << 16 | u32::from(want.0);
                assert_eq!(bus.reads[0], at, "{:?} mode {mode} long {is_long}", cfg.page);
                assert_eq!(c.regs().cdp, want.1, "{:?} mode {mode} long {is_long}", cfg.page);
            }
        }
    }
}

#[test]
fn the_direct_and_absolute_modes() {
    for (cfg, _, _, _) in MODELS {
        // @70h with DP = FFF0h: DPH:(DP + 70h) wraps inside the page to 0060h (SPRU371F §6.3.1), past the MMR block
        let (mut c, mut bus) = core(cfg, &read_word(dma(0x70), None, &[]));
        (c.regs_mut().dph, c.regs_mut().dp) = (0x05, 0xFFF0);
        step(&mut c, &mut bus);
        assert_eq!(bus.reads, [0x05_0060], "{:?}", cfg.page);
        // CPL = 1: *SP(61h) with SP = FFFFh: SPH:0060h
        let (mut c, mut bus) = core(cfg, &read_word(dma(0x61), None, &[]));
        set(&mut c, Mode::Cpl, true);
        (c.regs_mut().sph, c.regs_mut().sp) = (0x13, 0xFFFF);
        step(&mut c, &mut bus);
        assert_eq!(bus.reads, [0x13_0060], "{:?}", cfg.page);
        // @20h with DP = FFF0h lands on word 0010h of page 5: memory under revision 2, MMR 10h (AR0) under the Lead3,
        // whose MMRs are in every main data page (US 6,658,578 §1.5.12 [R])
        let (mut c, mut bus) = core(cfg, &read_word(dma(0x20), None, &[]));
        (c.regs_mut().dph, c.regs_mut().dp, c.regs_mut().ar[0]) = (0x05, 0xFFF0, 0x4321);
        step(&mut c, &mut bus);
        let (want, t3) = match cfg.page {
            PageModel::Rev2 => (vec![0x05_0010], c.regs().t[3]),
            PageModel::Lead3Mdp => (vec![], 0x4321),
        };
        assert_eq!((bus.reads.clone(), c.regs().t[3]), (want, t3), "{:?}", cfg.page);
        // *(#7FFFFFh): the last word of page 7Fh
        let (mut c, mut bus) = core(cfg, &read_word(ABS23, Some(0x7F_FFFF), &[]));
        step(&mut c, &mut bus);
        assert_eq!(bus.reads, [0x7F_FFFF], "{:?}", cfg.page);
        // *abs16(#12h) with DPH = 0: MMR 12h, AR2, served by the core (no bus access)
        let (mut c, mut bus) = core(cfg, &read_word(ABS16, Some(0x12), &[]));
        (c.regs_mut().dph, c.regs_mut().ar[2]) = (0, 0x4321);
        step(&mut c, &mut bus);
        assert_eq!((bus.reads.len(), c.regs().t[3]), (0, 0x4321), "{:?}", cfg.page);
    }
}

#[test]
fn mmap_and_its_limits() {
    // mmap(@12h): AR2 whatever DP, DPH and CPL (SPRU374G p. 5-237)
    let (mut c, mut bus) = core(Config::lead3(), &read_word(dma(0x12), None, &[Qual::Mmap]));
    set(&mut c, Mode::Cpl, true);
    let r = c.regs_mut();
    (r.dph, r.dp, r.sp, r.ar[2]) = (0x05, 0x1000, 0x2000, 0x7777);
    step(&mut c, &mut bus);
    assert_eq!((bus.reads.len(), c.regs().t[3]), (0, 0x7777));
    // past the MMRs (60h-7Fh) it does not reach; with port() it is refused; on an indirect operand too
    for (m, q) in [
        (dma(0x60), vec![Qual::Mmap]),
        (dma(0x7F), vec![Qual::Mmap]),
        (dma(0x12), vec![Qual::Mmap, Qual::PortRead]),
        (ar(1, 0), vec![Qual::Mmap]),
        (ABS16, vec![Qual::Mmap]),
    ] {
        let ext = (m == ABS16).then_some(0x12);
        let (mut c, mut bus) = core(Config::lead3(), &read_word(m, ext, &q));
        assert!(matches!(stop(&mut c, &mut bus), Stop::Invalid(_)), "{m:02X} {q:?}");
    }
}

#[test]
fn the_io_space_through_each_operand() {
    let io = |m: u32, ext: Option<u32>, setup: &dyn Fn(&mut a_unit::Core)| {
        let (mut c, mut bus) = core(Config::lead3(), &read_word(m, ext, &[Qual::PortRead]));
        pages(&mut c);
        setup(&mut c);
        step(&mut c, &mut bus);
        let ports: Vec<u16> = bus.inner.io_log().iter().map(|a| a.port).collect();
        (ports, bus.reads.len(), c.regs().ar[1], c.regs().cdp)
    };
    // PDP direct: PDP:Poffset (SPRU371F §6.3.4): 0Ah:05h = 0505h
    assert_eq!(io(dma(5), None, &|c| c.regs_mut().pdp = 0x0A).0, [0x0505]);
    // *AR1+ holds the I/O address and moves (§6.4.1.3); the page registers play no part
    assert_eq!(
        io(ar(1, 0b0001), None, &|c| c.regs_mut().ar[1] = 0x5803),
        (vec![0x5803], 0, 0x5804, 0)
    );
    // control mode's short offset reaches I/O space
    assert_eq!(
        io(ar(1, 0b1011), None, &|c| {
            set(c, Mode::Arms, true);
            c.regs_mut().ar[1] = 0x8020;
        })
        .0,
        [0x8023]
    );
    // *CDP- (port() Example 1's form)
    assert_eq!(
        io(CDP[2], None, &|c| c.regs_mut().cdp = 0x0100),
        (vec![0x0100], 0, 0, 0x00FF)
    );
    // the K16 operands cannot reach I/O space (Table 6-24): BERRINT, a stop under `Unmapped::Stop`
    for (m, ext) in [(ar(1, 0b0110), 5), (ar(1, 0b0111), 5), (CDP[3], 5), (CDP[4], 5)] {
        let (mut c, mut bus) = core(Config::lead3(), &read_word(m, Some(ext), &[Qual::PortRead]));
        c.regs_mut().ar[1] = 0x0100;
        c.regs_mut().cdp = 0x0100;
        assert_eq!(
            stop(&mut c, &mut bus),
            Stop::Unmapped {
                space: AddrSpace::Io,
                addr: 0x0105,
                write: false,
                fault: BusFault::Refused
            },
            "{m:02X}"
        );
    }
}

/// Runs `MOV Xmem, Ymem` (or `dbl`): the addresses read and written, and the core.
fn dual_move(
    long: bool,
    fx: u32,
    fy: u32,
    q: &[Qual],
    setup: impl Fn(&mut a_unit::Core),
) -> (Vec<u32>, Vec<u32>, a_unit::Core) {
    let mut a = Asm::default();
    let bits = if long { MOV_DBL_X_Y } else { MOV_X_Y };
    a.ins(bits, &[(b'm', fx), (b'n', fy)], None, q);
    let (mut c, mut bus) = core(Config::lead3(), &a);
    pages(&mut c);
    setup(&mut c);
    step(&mut c, &mut bus);
    let writes = bus.writes.iter().map(|w| w.0).collect();
    (bus.reads.clone(), writes, c)
}

#[test]
fn the_dual_modifiers() {
    // Xmem through AR2 (MDP05, page 5), Ymem *AR6 (MDP67, page 16h): AR2 = 100h, T0 = 10h, T1 = 20h
    // (MMM, X's offset, AR2 after) (SPRU374G Table 6-2's MMM codes, SPRU371F Table 6-7)
    for (mmm, off, after) in [
        (0u32, 0x100u32, 0x100u16),
        (1, 0x100, 0x101),
        (2, 0x100, 0x0FF),
        (3, 0x100, 0x110),
        (4, 0x100, 0x120),
        (5, 0x100, 0x0F0),
        (6, 0x100, 0x0E0),
        (7, 0x110, 0x100),
    ] {
        let (reads, writes, c) = dual_move(false, xy(2, mmm), xy(6, 0), &[], |c| {
            let r = c.regs_mut();
            (r.ar[2], r.ar[6], r.t[0], r.t[1]) = (0x100, 0x300, 0x10, 0x20);
        });
        assert_eq!(
            (reads, writes),
            (vec![0x05_0000 | off], vec![0x16_0300]),
            "MMM {mmm:03b}"
        );
        assert_eq!(c.regs().ar[2], after, "MMM {mmm:03b}");
        // the same modifier on Ymem
        let (_, writes, c) = dual_move(false, xy(6, 0), xy(2, mmm), &[], |c| {
            let r = c.regs_mut();
            (r.ar[2], r.ar[6], r.t[0], r.t[1]) = (0x100, 0x300, 0x10, 0x20);
        });
        assert_eq!(
            (writes, c.regs().ar[2]),
            (vec![0x05_0000 | off], after),
            "Y MMM {mmm:03b}"
        );
    }
    // long words step by 2 (and the pair's second word is the LSB complement)
    let (reads, writes, c) = dual_move(true, xy(2, 1), xy(3, 2), &[], |c| {
        (c.regs_mut().ar[2], c.regs_mut().ar[3]) = (0x100, 0x201);
    });
    assert_eq!(reads, [0x05_0100, 0x05_0101]);
    assert_eq!(writes, [0x05_0201, 0x05_0200]);
    assert_eq!((c.regs().ar[2], c.regs().ar[3]), (0x102, 0x1FF));
    // ARMS does not change the dual modes (SPRU371F §6.4.2): MMM 100 is *(AR2 + T1) in control mode too
    let (_, _, c) = dual_move(false, xy(2, 4), xy(6, 0), &[], |c| {
        set(c, Mode::Arms, true);
        (c.regs_mut().ar[2], c.regs_mut().t[1]) = (0x100, 0x20);
    });
    assert_eq!(c.regs().ar[2], 0x120);
}

#[test]
fn dual_operands_see_the_registers_before_the_instruction() {
    // one pointer for both operands, one not modifying it (SPRU374G §3.4.2): both addresses from AR2's old value
    let (reads, writes, c) = dual_move(false, xy(2, 1), xy(2, 0), &[], |c| c.regs_mut().ar[2] = 0x100);
    assert_eq!(
        (reads, writes, c.regs().ar[2]),
        (vec![0x05_0100], vec![0x05_0100], 0x101)
    );
    let (reads, writes, c) = dual_move(false, xy(2, 7), xy(2, 2), &[], |c| {
        (c.regs_mut().ar[2], c.regs_mut().t[0]) = (0x100, 0x10);
    });
    assert_eq!(
        (reads, writes, c.regs().ar[2]),
        (vec![0x05_0110], vec![0x05_0100], 0x0FF)
    );
    // two modifications of one pointer: the assembler rejects it; the core stops
    let mut a = Asm::default();
    a.ins(MOV_X_Y, &[(b'm', xy(2, 1)), (b'n', xy(2, 2))], None, &[]);
    let (mut c, mut bus) = core(Config::lead3(), &a);
    assert!(matches!(stop(&mut c, &mut bus), Stop::Invalid(_)));
}

#[test]
fn dual_operands_circular_and_qualified() {
    // AR2LC: Xmem *AR2+ wraps in BK03 = 3 at BSA23; .CR makes Ymem's AR6 circular too (BK47 = 4, BSA67)
    // (AR6 = 103h: linear above the MMR block; circular, index 3 of BK47 = 4)
    let (reads, writes, c) = dual_move(false, xy(2, 1), xy(6, 1), &[], |c| {
        set(c, Mode::Ar2lc, true);
        let r = c.regs_mut();
        (r.bk[0], r.bk[1], r.bsa[1], r.bsa[3], r.ar[2], r.ar[6]) = (3, 4, 0x2000, 0x4000, 2, 0x0103);
    });
    assert_eq!((reads, writes), (vec![0x05_2002], vec![0x16_0103]));
    assert_eq!((c.regs().ar[2], c.regs().ar[6]), (0, 0x0104));
    let (reads, writes, c) = dual_move(false, xy(2, 1), xy(6, 1), &[Qual::Cr], |c| {
        let r = c.regs_mut();
        (r.bk[0], r.bk[1], r.bsa[1], r.bsa[3], r.ar[2], r.ar[6]) = (3, 4, 0x2000, 0x4000, 2, 0x0103);
    });
    assert_eq!((reads, writes), (vec![0x05_2002], vec![0x16_4103]));
    assert_eq!((c.regs().ar[2], c.regs().ar[6]), (0, 0x0100));
    // port() read moves Xmem to I/O space, port() write Ymem (SPRU374G p. 5-363)
    for (q, reads_io, writes_io) in [(Qual::PortRead, true, false), (Qual::PortWrite, false, true)] {
        let mut a = Asm::default();
        a.ins(MOV_X_Y, &[(b'm', xy(2, 0)), (b'n', xy(3, 0))], None, &[q]);
        let (mut c, mut bus) = core(Config::lead3(), &a);
        pages(&mut c);
        (c.regs_mut().ar[2], c.regs_mut().ar[3]) = (0x1111, 0x2222);
        step(&mut c, &mut bus);
        let log: Vec<(u16, bool)> = bus.inner.io_log().iter().map(|a| (a.port, a.write)).collect();
        let mut want = Vec::new();
        if reads_io {
            want.push((0x1111, false));
        }
        if writes_io {
            want.push((0x2222, true));
        }
        assert_eq!(log, want, "{q:?}");
        assert_eq!(
            bus.reads.len() + bus.writes.len(),
            1,
            "{q:?}: the other operand in data space"
        );
    }
}

#[test]
fn a_port_qualifier_goes_with_its_direction() {
    // SPRU374G p. 5-363: 99h qualifies an operand "used in a read operation", 9Ah one "used in a write operation"; a
    // load under 9Ah and a store under 99h stop, a read-modify-write (the firmware's OR #k16 of I/O ports, 9Ah) reads
    // and writes I/O space
    for (bits, fields, q) in [
        ("1010DDDD MMMMMMMM", vec![(b'D', 6), (b'M', ar(3, 0))], Qual::PortWrite),
        ("1100SSSS MMMMMMMM", vec![(b'S', 6), (b'M', ar(3, 0))], Qual::PortRead),
    ] {
        let mut a = Asm::default();
        a.ins(bits, &fields, None, &[q]);
        let (mut c, mut bus) = core(Config::lead3(), &a);
        c.regs_mut().ar[3] = 0x0040;
        assert!(matches!(stop(&mut c, &mut bus), Stop::Invalid(_)), "{bits} {q:?}");
    }
    for q in [Qual::PortWrite, Qual::PortRead] {
        let mut a = Asm::default();
        a.ins(
            "11110101 MMMMMMMM kkkkkkkk kkkkkkkk",
            &[(b'M', ar(3, 0)), (b'k', 0xF000)],
            None,
            &[q],
        );
        let (mut c, mut bus) = core(Config::lead3(), &a);
        c.regs_mut().ar[3] = 0x0040;
        step(&mut c, &mut bus);
        let log: Vec<(u16, bool)> = bus.inner.io_log().iter().map(|a| (a.port, a.write)).collect();
        assert_eq!(log, vec![(0x0040, false), (0x0040, true)], "{q:?}");
    }
}

#[test]
fn the_coefficient_operand() {
    // MOV Cmem, Smem (SPRU374G p. 5-282): Cmem's mm codes *CDP, *CDP+, *CDP-, *(CDP + T0); CDP = 200h, T0 = 5;
    // the Smem *AR3 in the same instruction; CDP's page MDP (10h) on the Lead3
    for (mm, after) in [(0u32, 0x200u16), (1, 0x201), (2, 0x1FF), (3, 0x205)] {
        let mut a = Asm::default();
        a.ins("11101111 MMMMMMMM xxxx00cc", &[(b'M', ar(3, 0)), (b'c', mm)], None, &[]);
        let (mut c, mut bus) = core(Config::lead3(), &a);
        pages(&mut c);
        let r = c.regs_mut();
        (r.cdp, r.t[0], r.ar[3]) = (0x200, 5, 0x0300);
        step(&mut c, &mut bus);
        assert_eq!(bus.reads, [0x10_0200], "mm {mm}");
        assert_eq!(
            bus.writes.iter().map(|w| w.0).collect::<Vec<_>>(),
            [0x05_0300],
            "mm {mm}"
        );
        assert_eq!(c.regs().cdp, after, "mm {mm}");
    }
    // long: MOV Cmem, dbl(Lmem) steps CDP by 2 on *CDP+, by T0 on *(CDP + T0); AR0 for T0 when C54CM = 1
    for (mm, c54cm, after) in [(1u32, false, 0x202u16), (3, false, 0x205), (3, true, 0x207)] {
        let mut a = Asm::default();
        a.ins("11101111 MMMMMMMM xxxx10cc", &[(b'M', ar(3, 0)), (b'c', mm)], None, &[]);
        let (mut c, mut bus) = core_c54cm(Config::lead3(), c54cm, &a);
        pages(&mut c);
        let r = c.regs_mut();
        (r.cdp, r.t[0], r.ar[0], r.ar[3]) = (0x200, 5, 7, 0x0300);
        step(&mut c, &mut bus);
        assert_eq!(bus.reads, [0x10_0200, 0x10_0201], "mm {mm}");
        assert_eq!(c.regs().cdp, after, "mm {mm} C54CM {c54cm}");
    }
    // CDPLC: the coefficient in BKC's buffer at BSAC
    let mut a = Asm::default();
    a.ins("11101111 MMMMMMMM xxxx00cc", &[(b'M', ar(3, 0)), (b'c', 1)], None, &[]);
    let (mut c, mut bus) = core(Config::lead3(), &a);
    pages(&mut c);
    set(&mut c, Mode::Cdplc, true);
    let r = c.regs_mut();
    (r.cdp, r.bk[2], r.bsa[4]) = (3, 4, 0x0500);
    step(&mut c, &mut bus);
    assert_eq!((bus.reads[0], c.regs().cdp), (0x10_0503, 0));
}

#[test]
fn the_d_unit_s_dual_and_coefficient_operands_come_from_the_engine() {
    // The D unit's Xmem, Ymem and Cmem come from the engine (unit::d::dual), circular ones included, in both page
    // models; the CDP-page tripwire counts each access through CDP on the Lead3 (MDP 10h, MDP05 05h). Buffers: BK03 = 3
    // at BSA23 = 3000h (AR2, AR2LC), BKC = 2 at BSAC = 0500h (CDP, CDPLC). The reads are compared as sets.
    let sorted = |mut v: Vec<u32>| {
        v.sort_unstable();
        v.dedup();
        v
    };
    for (cfg, page, _, cpage) in MODELS {
        let lead3 = cfg.page == PageModel::Lead3Mdp;
        let buffers = |c: &mut a_unit::Core| {
            pages(c);
            set(c, Mode::Ar2lc, true);
            set(c, Mode::Cdplc, true);
            let r = c.regs_mut();
            (r.bk[0], r.bsa[1], r.bk[2], r.bsa[4]) = (3, 0x3000, 2, 0x0500);
        };
        // ADD *AR2+, *AR5-, AC0 (SPRU374G p. 5-31): AR2 at index 2 wraps to 0 and reads BSA23 + 2; AR5 linear
        let mut a = Asm::default();
        a.ins(
            "10000001 mmmmmmnn nnnn00dd",
            &[(b'm', xy(2, 1)), (b'n', xy(5, 2)), (b'd', 0)],
            None,
            &[],
        );
        let (mut c, mut bus) = core(cfg, &a);
        buffers(&mut c);
        (c.regs_mut().ar[2], c.regs_mut().ar[5]) = (2, 0x0400);
        step(&mut c, &mut bus);
        assert_eq!(
            sorted(bus.reads.clone()),
            sorted(vec![page << 16 | 0x3002, page << 16 | 0x0400]),
            "{:?}",
            cfg.page
        );
        assert_eq!((c.regs().ar[2], c.regs().ar[5]), (0, 0x03FF), "{:?}", cfg.page);
        // MPY *AR2, *CDP+, AC0 :: MPY *AR3, *CDP+, AC1 (p. 5-338): CDP at index 1 of 2 reads BSAC + 1 and wraps to 0
        let mut a = Asm::default();
        let f = [(b'm', xy(2, 0)), (b'n', xy(3, 0)), (b'c', 1), (b'd', 0), (b'b', 1)];
        a.ins("10000010 mmmmmmnn nnnn00cc uwddbbgr", &f, None, &[]);
        let (mut c, mut bus) = core(cfg, &a);
        buffers(&mut c);
        set(&mut c, Mode::Ar2lc, false);
        (c.regs_mut().ar[2], c.regs_mut().ar[3], c.regs_mut().cdp) = (0x0200, 0x0300, 1);
        step(&mut c, &mut bus);
        let want = vec![page << 16 | 0x0200, page << 16 | 0x0300, cpage << 16 | 0x0501];
        assert_eq!(sorted(bus.reads.clone()), sorted(want), "{:?}", cfg.page);
        assert_eq!(c.regs().cdp, 0, "{:?}", cfg.page);
        assert_eq!(c.tripwires().count(Trip::CdpPage), u64::from(lead3), "{:?}", cfg.page);
        // MPYM *AR3, *CDP-, AC1 (p. 5-329), the Smem first: CDP at index 0 goes below the buffer to 1, BSAC + 0 read
        let mut a = Asm::default();
        a.ins(
            "11010001 MMMMMMMM Urdd00cc",
            &[(b'M', ar(3, 0)), (b'd', 1), (b'c', 2)],
            None,
            &[],
        );
        let (mut c, mut bus) = core(cfg, &a);
        buffers(&mut c);
        (c.regs_mut().ar[3], c.regs_mut().cdp) = (0x0300, 0);
        step(&mut c, &mut bus);
        let want = vec![page << 16 | 0x0300, cpage << 16 | 0x0500];
        assert_eq!(sorted(bus.reads.clone()), sorted(want), "{:?}", cfg.page);
        assert_eq!(c.regs().cdp, 1, "{:?}", cfg.page);
        assert_eq!(c.tripwires().count(Trip::CdpPage), u64::from(lead3), "{:?}", cfg.page);
    }
}

#[test]
fn register_bits_are_numbered_by_the_operand() {
    // BSET Baddr, AR5 (SPRU371F §6.8): @bitoffset is the bit; *AR2+ holds it and steps by 1; the circular buffer
    // of bits starts at BSA23's bit (§6.11)
    let bset = |m: u32, setup: &dyn Fn(&mut a_unit::Core)| {
        let mut a = Asm::default();
        a.ins("11101100 MMMMMMMM SSSS000x", &[(b'M', m), (b'S', 13)], None, &[]);
        let (mut c, mut bus) = core(Config::lead3(), &a);
        setup(&mut c);
        step(&mut c, &mut bus);
        (c.regs().ar[5], c.regs().ar[2], bus.reads.len())
    };
    assert_eq!(bset(dma(7), &|_| {}), (1 << 7, 0, 0));
    assert_eq!(bset(ar(2, 0b0001), &|c| c.regs_mut().ar[2] = 3), (1 << 3, 4, 0));
    assert_eq!(
        bset(ar(2, 0b0001), &|c| {
            set(c, Mode::Ar2lc, true);
            let r = c.regs_mut();
            (r.bsa[1], r.bk[0], r.ar[2]) = (3, 4, 3);
        }),
        (1 << 6, 0, 0)
    );
    // no absolute operand and no qualifier addresses a register bit (§6.8)
    for (m, ext, q) in [
        (ABS16, Some(3), vec![]),
        (ABS23, Some(3), vec![]),
        (ar(2, 0), None, vec![Qual::PortRead]),
        (dma(3), None, vec![Qual::Mmap]),
    ] {
        let mut a = Asm::default();
        a.ins("11101100 MMMMMMMM SSSS000x", &[(b'M', m), (b'S', 13)], ext, &q);
        let (mut c, mut bus) = core(Config::lead3(), &a);
        assert!(matches!(stop(&mut c, &mut bus), Stop::Invalid(_)), "{m:02X} {q:?}");
    }
}

#[test]
fn a_long_mmr_access_takes_the_next_address() {
    // MOV dbl(mmap(@AC0L)), pair(AR2) (SPRU371F Table 6-18): AR2 = AC0(15-0) at 08h, AR3 = AC0(31-16) at 09h
    let mut a = Asm::default();
    a.ins(
        "11101101 MMMMMMMM DDDD111x",
        &[(b'M', dma(0x08)), (b'D', 10)],
        None,
        &[Qual::Mmap],
    );
    let (mut c, mut bus) = core(Config::lead3(), &a);
    c.regs_mut().ac[0] = 0x00_1234_5678;
    step(&mut c, &mut bus);
    assert_eq!((c.regs().ar[2], c.regs().ar[3]), (0x5678, 0x1234));
}

#[test]
fn a_pair_s_second_instruction_sees_the_first_s_pointer_update() {
    // MOV *AR2+, T0 || MOV AR2, T1: the first's address phase moves AR2 and the second reads it after, in the execute
    // phase (SPRU371F Figure 1-7, Table 1-4; `tests/pairs.rs` quotes them), so T1 gets the moved pointer (the trace
    // replay's T6).
    let mut a = Asm::default();
    a.ins("1010DDDD MMMMMMMM", &[(b'M', ar(2, 0b0001)), (b'D', 4)], None, &[]);
    a.par("0010001E SSSSDDDD", &[(b'S', 10), (b'D', 5)]);
    let (mut c, mut bus) = core(Config::lead3(), &a);
    pages(&mut c);
    c.regs_mut().ar[2] = 0x0100;
    step(&mut c, &mut bus);
    assert_eq!(bus.reads, [0x05_0100]);
    assert_eq!((c.regs().ar[2], c.regs().t[1]), (0x0101, 0x0101));
    assert_eq!(c.instret(), 2);
}

// ---- the mode matrices
// ----------------------------------------------------------------------------------------------------------

/// A pointer's move as SPRU371F Tables 6-4, 6-5, 6-7, 6-9 and 6-10 describe it, written apart from the engine (T0 is
/// AR0 under C54CM; the caller passes it).
#[derive(Clone, Copy, Debug)]
enum By {
    Size(i32),
    T0(i32),
    T1(i32),
    K,
    Short(i32),
}

/// When the pointer moves: not at all, after the access, before it, only for the address, or with reverse carry.
#[derive(Clone, Copy, Debug)]
enum Tm {
    Keep,
    After(By),
    Before(By),
    At(By),
    Reverse(bool),
}

/// SPRU374G Table 6-2's AR codes (`PPP m mmm 1`), ARMS choosing the short offsets.
fn ar_code(code: u32, arms: bool) -> Tm {
    match (code, arms) {
        (0b0000, _) => Tm::Keep,
        (0b0001, _) => Tm::After(By::Size(1)),
        (0b0010, _) => Tm::After(By::Size(-1)),
        (0b0011, _) => Tm::After(By::T0(1)),
        (0b0100, _) => Tm::After(By::T0(-1)),
        (0b0101, _) => Tm::At(By::T0(1)),
        (0b0110, _) => Tm::At(By::K),
        (0b0111, _) => Tm::Before(By::K),
        (c, true) => Tm::At(By::Short(c as i32 - 8)),
        (0b1001, false) => Tm::After(By::T1(1)),
        (0b1010, false) => Tm::After(By::T1(-1)),
        (0b1011, false) => Tm::At(By::T1(1)),
        (0b1100, false) => Tm::Before(By::Size(1)),
        (0b1101, false) => Tm::Before(By::Size(-1)),
        (c, false) => Tm::Reverse(c == 0b1111),
    }
}

/// Table 6-2's dual-operand `MMM` codes.
fn dual_code(mmm: u32) -> Tm {
    [
        Tm::Keep,
        Tm::After(By::Size(1)),
        Tm::After(By::Size(-1)),
        Tm::After(By::T0(1)),
        Tm::After(By::T1(1)),
        Tm::After(By::T0(-1)),
        Tm::After(By::T1(-1)),
        Tm::At(By::T0(1)),
    ][mmm as usize]
}

/// Table 6-2's CDP modes of a single operand.
fn cdp_mode(i: usize) -> Tm {
    [
        Tm::Keep,
        Tm::After(By::Size(1)),
        Tm::After(By::Size(-1)),
        Tm::At(By::K),
        Tm::Before(By::K),
    ][i]
}

/// The registers [`apply`] reads: the pointer, T0 (or AR0), T1, the K16 constant, the buffer's size and start.
#[derive(Clone, Copy)]
struct Inputs {
    p: u16,
    t0: u16,
    t1: u16,
    k: u16,
    bk: u16,
    bsa: u16,
}

/// What the manual's rules give for one pointer operand: (offset, pointer after); a bit-reversed circular pointer moves
/// (the delta register's `L3-REV-CIRC` and `R2-REV-CIRC`).
fn apply(m: Tm, circ: bool, long: bool, i: Inputs) -> (u16, u16) {
    let Inputs { p, t0, t1, k, bk, bsa } = i;
    let wrap = |from: u16, by: i32| -> u16 {
        if !circ {
            return (i32::from(from) + by).rem_euclid(0x1_0000) as u16;
        }
        // the index is the pointer's bits below the smallest power of two above BK (SPRU371F §6.11.2)
        let mut span = 1i32;
        while span <= i32::from(bk) {
            span *= 2;
        }
        let (base, index) = (i32::from(from) & !(span - 1), i32::from(from) & (span - 1));
        let mut i = index + by;
        if by >= 0 && i >= i32::from(bk) {
            i -= i32::from(bk);
        }
        if by < 0 && i < 0 {
            i += i32::from(bk);
        }
        (base | (i & (span - 1))) as u16
    };
    let s = |w: u16| i32::from(w as i16);
    let amount = |b: By| match b {
        By::Size(sign) => sign * if long { 2 } else { 1 },
        By::T0(sign) => sign * s(t0),
        By::T1(sign) => sign * s(t1),
        By::K => s(k),
        By::Short(n) => n,
    };
    let (index, after) = match m {
        Tm::Keep => (p, p),
        Tm::After(b) => (p, wrap(p, amount(b))),
        Tm::Before(b) => {
            let n = wrap(p, amount(b));
            (n, n)
        }
        Tm::At(b) => (wrap(p, amount(b)), p),
        Tm::Reverse(sub) => {
            // reverse carry: the sum in the mirrored order (SPRU371F §6.5.3.9), a circular pointer's too
            let (rp, rt) = (p.reverse_bits(), t0.reverse_bits());
            let moved = if sub { rp.wrapping_sub(rt) } else { rp.wrapping_add(rt) }.reverse_bits();
            (p, moved)
        }
    };
    let offset = if circ { bsa.wrapping_add(index) } else { index };
    (offset, after)
}

#[test]
fn the_ar_modes_across_arms_cpl_circular_and_both_page_models() {
    // every AR code × ARMS × CPL (which no indirect mode may feel) × {linear, ARnLC, .CR, ARnLC with .LR} × word/long
    // × both page models, AR5 = 106h: at 6 of a BK47 = 11 buffer at BSA45 = 3000h, its linear addresses above the MMR
    // block
    let (p, t0, t1, k, bk, bsa) = (0x0106u16, 3u16, 0xFFFBu16, 0xFFF9u16, 11u16, 0x3000u16);
    let mut cases = 0;
    for (cfg, _, _, _) in MODELS {
        let page = if cfg.page == PageModel::Lead3Mdp { 0x05 } else { 0x13 };
        for code in (0..16u32).filter(|&c| c != 0b1000) {
            for arms in [false, true] {
                for cpl in [false, true] {
                    for (lc, q, circ) in [
                        (false, vec![], false),
                        (true, vec![], true),
                        (false, vec![Qual::Cr], true),
                        (true, vec![Qual::Lr], false),
                    ] {
                        for long in [false, true] {
                            let ext = matches!(code, 0b0110 | 0b0111).then_some(u32::from(k));
                            let a = if long {
                                read_long(ar(5, code), ext, &q)
                            } else {
                                read_word(ar(5, code), ext, &q)
                            };
                            let (mut c, mut bus) = core(cfg, &a);
                            pages(&mut c);
                            set(&mut c, Mode::Arms, arms);
                            set(&mut c, Mode::Cpl, cpl);
                            set(&mut c, Mode::Ar5lc, lc);
                            let r = c.regs_mut();
                            (r.ar[5], r.t[0], r.t[1], r.bk[1], r.bsa[2]) = (p, t0, t1, bk, bsa);
                            step(&mut c, &mut bus);
                            let inputs = Inputs { p, t0, t1, k, bk, bsa };
                            let (off, after) = apply(ar_code(code, arms), circ, long, inputs);
                            let what = format!(
                                "{:?} code {code:04b} ARMS {arms} CPL {cpl} {q:?} LC {lc} long {long}",
                                cfg.page
                            );
                            assert_eq!(bus.reads[0], page << 16 | u32::from(off), "{what}");
                            assert_eq!(c.regs().ar[5], after, "{what}");
                            cases += 1;
                        }
                    }
                }
            }
        }
    }
    assert_eq!(cases, 2 * 15 * 2 * 2 * 4 * 2);
}

#[test]
fn the_cdp_modes_across_arms_cpl_circular_and_both_page_models() {
    // every CDP mode × ARMS × CPL × {linear, CDPLC, .CR, CDPLC with .LR} × word/long × both page models: CDP at 9 of a
    // BKC = 11 buffer at BSAC = 5000h, K16 = 5 (9 + 5 wraps to 3); the page MDP (10h) or CDPH (01h)
    let (p, k, bk, bsa) = (0x0109u16, 5u16, 11u16, 0x5000u16);
    let mut cases = 0;
    for (cfg, _, _, page) in MODELS {
        for (mode, &operand) in CDP.iter().enumerate() {
            for (arms, cpl) in [(false, false), (false, true), (true, false), (true, true)] {
                for (lc, q, circ) in [
                    (false, vec![], false),
                    (true, vec![], true),
                    (false, vec![Qual::Cr], true),
                    (true, vec![Qual::Lr], false),
                ] {
                    for long in [false, true] {
                        let ext = (mode >= 3).then_some(u32::from(k));
                        let a = if long {
                            read_long(operand, ext, &q)
                        } else {
                            read_word(operand, ext, &q)
                        };
                        let (mut c, mut bus) = core(cfg, &a);
                        pages(&mut c);
                        set(&mut c, Mode::Arms, arms);
                        set(&mut c, Mode::Cpl, cpl);
                        set(&mut c, Mode::Cdplc, lc);
                        let r = c.regs_mut();
                        (r.cdp, r.bk[2], r.bsa[4]) = (p, bk, bsa);
                        step(&mut c, &mut bus);
                        let inputs = Inputs {
                            p,
                            t0: 0,
                            t1: 0,
                            k,
                            bk,
                            bsa,
                        };
                        let (off, after) = apply(cdp_mode(mode), circ, long, inputs);
                        let what = format!(
                            "{:?} mode {mode} ARMS {arms} CPL {cpl} {q:?} LC {lc} long {long}",
                            cfg.page
                        );
                        assert_eq!(bus.reads[0], page << 16 | u32::from(off), "{what}");
                        assert_eq!(c.regs().cdp, after, "{what}");
                        cases += 1;
                    }
                }
            }
        }
    }
    assert_eq!(cases, 2 * 5 * 4 * 4 * 2);
}

#[test]
fn the_dual_modes_across_c54cm_arms_circular_and_both_page_models() {
    // MOV Xmem, Ymem with every MMM on each side × C54CM (T0 or AR0) × ARMS (no effect on dual operands) × {linear,
    // AR2LC, AR5LC, .CR} × word/long × both page models. Xmem through AR2 at 9 of BK03 = 11 (BSA23 = 3000h), Ymem
    // through AR5 at 5 of BK47 = 7 (BSA45 = 4000h); T0 = 3, AR0 = 2, T1 = -5: wraps on both sides. The pointers'
    // upper bits 100h keep their linear addresses above the MMR block.
    let (x0, y0, t0, ar0, t1) = (0x0109u16, 0x0105u16, 3u16, 2u16, 0xFFFBu16);
    let mut cases = 0;
    for (cfg, page, _, _) in MODELS {
        for mx in 0..8u32 {
            for my in 0..8u32 {
                for c54cm in [false, true] {
                    for arms in [false, true] {
                        for (lc2, lc5, q) in [
                            (false, false, vec![]),
                            (true, false, vec![]),
                            (false, true, vec![]),
                            (false, false, vec![Qual::Cr]),
                        ] {
                            for long in [false, true] {
                                let mut a = Asm::default();
                                let bits = if long { MOV_DBL_X_Y } else { MOV_X_Y };
                                a.ins(bits, &[(b'm', xy(2, mx)), (b'n', xy(5, my))], None, &q);
                                let (mut c, mut bus) = core_c54cm(cfg, c54cm, &a);
                                pages(&mut c);
                                set(&mut c, Mode::Arms, arms);
                                set(&mut c, Mode::Ar2lc, lc2);
                                set(&mut c, Mode::Ar5lc, lc5);
                                let r = c.regs_mut();
                                (r.ar[2], r.ar[5], r.t[0], r.ar[0], r.t[1]) = (x0, y0, t0, ar0, t1);
                                (r.bk[0], r.bk[1], r.bsa[1], r.bsa[2]) = (11, 7, 0x3000, 0x4000);
                                step(&mut c, &mut bus);
                                let t0_or_ar0 = if c54cm { ar0 } else { t0 };
                                let cr = !q.is_empty();
                                let inputs_x = Inputs {
                                    p: x0,
                                    t0: t0_or_ar0,
                                    t1,
                                    k: 0,
                                    bk: 11,
                                    bsa: 0x3000,
                                };
                                // C54CM = 1: BK03 serves AR5 too (SPRU371F §6.11.3)
                                let inputs_y = Inputs {
                                    p: y0,
                                    t0: t0_or_ar0,
                                    t1,
                                    k: 0,
                                    bk: if c54cm { 11 } else { 7 },
                                    bsa: 0x4000,
                                };
                                // (the dual operands have no bit-reversed modes: the model's rows leave them alone)
                                let (ox, ax) = apply(dual_code(mx), lc2 || cr, long, inputs_x);
                                let (oy, ay) = apply(dual_code(my), lc5 || cr, long, inputs_y);
                                let (at_x, at_y) = (page << 16 | u32::from(ox), page << 16 | u32::from(oy));
                                let what = format!(
                                    "{:?} X {mx:03b} Y {my:03b} C54CM {c54cm} ARMS {arms} LC {lc2}/{lc5} {q:?} long {long}",
                                    cfg.page
                                );
                                let (reads, writes) = if long {
                                    (vec![at_x, at_x ^ 1], vec![at_y, at_y ^ 1])
                                } else {
                                    (vec![at_x], vec![at_y])
                                };
                                assert_eq!(bus.reads, reads, "{what}");
                                assert_eq!(bus.writes.iter().map(|w| w.0).collect::<Vec<_>>(), writes, "{what}");
                                assert_eq!((c.regs().ar[2], c.regs().ar[5]), (ax, ay), "{what}");
                                cases += 1;
                            }
                        }
                    }
                }
            }
        }
    }
    assert_eq!(cases, 2 * 8 * 8 * 2 * 2 * 4 * 2);
}

#[test]
fn the_direct_mode_across_cpl_and_the_qualifiers() {
    // @dma: CPL 0 DP-relative, CPL 1 SP-relative; mmap() ignores both; ARMS and the circular bits play no part
    for (cfg, _, _, _) in MODELS {
        for cpl in [false, true] {
            for arms in [false, true] {
                for (q, want) in [
                    (vec![], if cpl { 0x13_2005 } else { 0x05_1005 }),
                    (vec![Qual::Cr], if cpl { 0x13_2005 } else { 0x05_1005 }),
                ] {
                    let (mut c, mut bus) = core(cfg, &read_word(dma(5), None, &q));
                    set(&mut c, Mode::Cpl, cpl);
                    set(&mut c, Mode::Arms, arms);
                    let r = c.regs_mut();
                    (r.dph, r.dp, r.sph, r.sp) = (0x05, 0x1000, 0x13, 0x2000);
                    step(&mut c, &mut bus);
                    assert_eq!(bus.reads, [want], "{:?} CPL {cpl} ARMS {arms} {q:?}", cfg.page);
                }
            }
        }
    }
}

#[test]
fn the_firmware_s_st1_word_turns_on_sp_direct_and_control_mode() {
    // The firmware's ISR entries write ST1 = 0701h through the C54x alias 0x07 before C code (L3-ST1-LAYOUT) [D]: on
    // the Lead3 bits 8 and 9 are CPL and ARMS, so @5 is SP-relative (SPRU371F §6.3) and code 1010 is *AR3(short(#2))
    // (SPRU374G Table 6-2). Revision 2 reads the same word with CPL (bit 14) clear and ARMS (ST2_55 bit 15) untouched:
    // DP-relative, and *(AR3 - T1).
    let mut a = Asm::default();
    a.ins(
        "11111011 MMMMMMMM KKKKKKKK KKKKKKKK", // MOV #0701h, mmap(@07h)
        &[(b'M', dma(0x07)), (b'K', 0x0701)],
        None,
        &[Qual::Mmap],
    );
    a.ins(a_unit::MOV_SMEM_DST, &[(b'M', dma(5)), (b'D', 7)], None, &[]); // MOV @5, T3
    a.ins(a_unit::MOV_SMEM_DST, &[(b'M', ar(3, 0b1010)), (b'D', 6)], None, &[]); // code 1010 into T2
    // (the model, the direct read, the AR3 read, AR3 after)
    for (cfg, direct, indirect, ar3) in [
        (Config::lead3(), 0x13_2005, 0x05_0102, 0x0100),
        (Config::rev2(), 0x05_1005, 0x13_0100, 0x00E0),
    ] {
        let (mut c, mut bus) = core(cfg, &a);
        pages(&mut c);
        set(&mut c, Mode::Cpl, false);
        set(&mut c, Mode::Arms, false);
        let r = c.regs_mut();
        (r.dph, r.dp, r.sph, r.sp) = (0x05, 0x1000, 0x13, 0x2000);
        (r.ar[3], r.t[1]) = (0x0100, 0x20);
        step(&mut c, &mut bus);
        let lead3 = cfg.page == PageModel::Lead3Mdp;
        assert_eq!(
            (c.mode(Mode::Cpl), c.mode(Mode::Arms)),
            (lead3, lead3),
            "{:?}",
            cfg.status
        );
        if lead3 {
            assert_eq!(c.regs().st[1], 0x0701);
        }
        forget(&mut bus);
        step(&mut c, &mut bus);
        step(&mut c, &mut bus);
        assert_eq!(bus.reads, [direct, indirect], "{:?}", cfg.status);
        assert_eq!(c.regs().ar[3], ar3, "{:?}", cfg.status);
    }
}

#[test]
fn a_write_goes_where_a_read_would() {
    // the engine forms one address for either direction: MOV AR1, *(AR3 + T1) writes where MOV *(AR3 + T1), T3 reads
    let mut a = Asm::default();
    a.ins(MOV_SRC_SMEM, &[(b'M', ar(3, 0b1001)), (b'S', 9)], None, &[]);
    let (mut c, mut bus) = core(Config::lead3(), &a);
    pages(&mut c);
    let r = c.regs_mut();
    (r.ar[3], r.t[1], r.ar[1]) = (0x0100, 0x20, 0xCAFE);
    step(&mut c, &mut bus);
    assert_eq!((bus.writes.clone(), c.regs().ar[3]), (vec![(0x05_0100, 0xCAFE)], 0x120));
}
