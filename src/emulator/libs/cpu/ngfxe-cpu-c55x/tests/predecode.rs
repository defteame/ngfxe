// SPDX-License-Identifier: MPL-2.0

//! Pre-decode: decoded bundles are cached by program address and never used stale. The core's own data write into
//! cached code drops it (data word `W` is program bytes `2W`, `2W + 1`); another master's write arrives through
//! `Processor::invalidate_code`; a write into the bytes already fetched trips.

mod support;

use ngfxe_cpu_c55x::{Config, Step, Trip};
use ngfxe_emu_core::{AddrRange, Processor};
use support::{Asm, CODE, core_with, run};

const NOP: &str = "0010000E";
const MOV_K4: &str = "0011110E kkkkDDDD";
const B_L7: &str = "0100101E 0LLLLLLL";
const BSET_ST3: &str = "0100011E kkkk0111";

/// `loop: MOV #1, AR1; B loop` at [`CODE`].
fn looping() -> Asm {
    let mut a = Asm::default();
    a.ins(MOV_K4, &[(b'k', 1), (b'D', 9)], None, &[]);
    a.ins(B_L7, &[(b'L', 0x7C)], None, &[]); // -4: back to the MOV
    a
}

#[test]
fn a_bundle_decodes_once() {
    let (mut c, mut bus) = core_with(Config::lead3(), &looping().bytes);
    run(&mut c, &mut bus, 200);
    assert_eq!(c.decodes(), 2, "two bundles, each decoded once");
    assert_eq!(c.regs().pc, CODE);
}

#[test]
fn the_cores_own_write_into_cached_code_drops_it() {
    // the loop, then MOV K16, *abs16(#k16) writing the loop's first word: MOV #1, AR1 becomes MOV #2, AR1
    let mut a = looping();
    let mut new = Asm::default();
    new.ins(MOV_K4, &[(b'k', 2), (b'D', 9)], None, &[]);
    let word = u16::from_be_bytes([new.bytes[0], new.bytes[1]]);
    let writer = a.here(CODE);
    a.ins(
        "11111011 MMMMMMMM KKKKKKKK KKKKKKKK",
        &[(b'M', 0x11), (b'K', u32::from(word))],
        Some(CODE >> 1),
        &[],
    );
    a.ins(B_L7, &[(b'L', 0x80 - 12)], None, &[]); // back to CODE: -(4 + 6 + 2)
    let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
    run(&mut c, &mut bus, 10);
    assert_eq!(c.regs().ar[1], 1);
    c.force_pc(writer);
    run(&mut c, &mut bus, 3); // the write, the branch back, the rewritten MOV
    assert_eq!(c.regs().ar[1], 2, "the rewritten instruction ran, not the cached one");
    // the loop's head lies behind the writer, outside its fetched window: no trip
    assert_eq!(
        c.tripwires().count(Trip::FetchedWindowWrite),
        0,
        "the loop's head is behind the writer"
    );
}

#[test]
fn the_debuggers_write_into_cached_code_drops_it() {
    // Lead3::poke writes a data word as the core would and drops the bundles over its two program bytes
    let (mut c, mut bus) = core_with(Config::lead3(), &looping().bytes);
    run(&mut c, &mut bus, 4);
    assert_eq!(c.regs().ar[1], 1);
    let mut new = Asm::default();
    new.ins(MOV_K4, &[(b'k', 3), (b'D', 9)], None, &[]);
    let word = u16::from_be_bytes([new.bytes[0], new.bytes[1]]);
    c.poke(&mut bus, CODE >> 1, word).unwrap();
    run(&mut c, &mut bus, 2);
    assert_eq!(c.regs().ar[1], 3, "the poked instruction ran, not the cached one");
}

#[test]
fn another_masters_write_needs_invalidate_code() {
    let (mut c, mut bus) = core_with(Config::lead3(), &looping().bytes);
    run(&mut c, &mut bus, 4);
    let mut new = Asm::default();
    new.ins(MOV_K4, &[(b'k', 3), (b'D', 9)], None, &[]);
    bus.load(CODE, &new.bytes); // the harness writes behind the core's back
    run(&mut c, &mut bus, 2);
    assert_eq!(c.regs().ar[1], 1, "stale: nobody told the core");
    c.invalidate_code(AddrRange::at(u64::from(CODE), 2));
    run(&mut c, &mut bus, 2);
    assert_eq!(c.regs().ar[1], 3, "invalidated: the new instruction ran");
    // a range elsewhere drops nothing
    let before = c.decodes();
    c.invalidate_code(AddrRange::at(0x10_0000, 0x100));
    run(&mut c, &mut bus, 4);
    assert_eq!(c.decodes(), before);
}

#[test]
fn a_cache_clear_shows_another_masters_code_where_no_cache_is_modelled() {
    // the loop, then BSET CACLR and a branch back; the harness rewrites the loop's first instruction in between
    let mut a = looping();
    let clear = a.here(CODE);
    a.ins(BSET_ST3, &[(b'k', 13)], None, &[]);
    a.ins(B_L7, &[(b'L', 0x80 - 8)], None, &[]); // back to CODE: -(4 + 2 + 2)
    let mut new = Asm::default();
    new.ins(MOV_K4, &[(b'k', 3), (b'D', 9)], None, &[]);
    for (cfg, seen) in [(Config::rev2(), 3), (Config::lead3(), 1)] {
        let (mut c, mut bus) = core_with(cfg, &a.bytes);
        run(&mut c, &mut bus, 4);
        bus.load(CODE, &new.bytes);
        run(&mut c, &mut bus, 2);
        assert_eq!(c.regs().ar[1], 1, "the decoded instruction, until the clear");
        c.force_pc(clear);
        run(&mut c, &mut bus, 3); // the clear, the branch back, the loop's first instruction
        assert_eq!(c.regs().ar[1], seen, "{cfg:?}");
        assert_eq!(c.regs().pc, CODE + 2);
    }
}

#[test]
fn without_the_cache_every_step_decodes_and_nothing_else_changes() {
    // the self-modifying loop above runs the same with the cache and without it (the speed baseline's switch)
    let mut a = looping();
    let mut new = Asm::default();
    new.ins(MOV_K4, &[(b'k', 2), (b'D', 9)], None, &[]);
    let word = u16::from_be_bytes([new.bytes[0], new.bytes[1]]);
    let writer = a.here(CODE);
    a.ins(
        "11111011 MMMMMMMM KKKKKKKK KKKKKKKK",
        &[(b'M', 0x11), (b'K', u32::from(word))],
        Some(CODE >> 1),
        &[],
    );
    a.ins(B_L7, &[(b'L', 0x80 - 12)], None, &[]);
    let (mut on, mut bus_on) = core_with(Config::lead3(), &a.bytes);
    let (mut off, mut bus_off) = core_with(Config::lead3(), &a.bytes);
    off.set_predecode(false);
    assert!(on.predecode() && !off.predecode());
    for (c, bus) in [(&mut on, &mut bus_on), (&mut off, &mut bus_off)] {
        run(c, bus, 10);
        c.force_pc(writer);
    }
    for _ in 0..40 {
        run(&mut on, &mut bus_on, 1);
        run(&mut off, &mut bus_off, 1);
        assert_eq!(on.regs(), off.regs());
        assert_eq!(on.instret(), off.instret());
        assert_eq!(on.tripwires(), off.tripwires());
    }
    assert_eq!(on.regs().ar[1], 2, "the rewritten instruction ran");
    assert_eq!(bus_on.word(CODE >> 1), bus_off.word(CODE >> 1));
    assert!(on.decodes() > 0);
    assert_eq!(off.decodes(), 0, "no bundle came from the cache");
}

#[test]
fn a_write_into_the_fetched_window_trips() {
    // MOV K16, *abs16(#k16) writing the NOP right after it
    let mut a = Asm::default();
    let at = a.here(CODE) + 6;
    a.ins(
        "11111011 MMMMMMMM KKKKKKKK KKKKKKKK",
        &[(b'M', 0x11), (b'K', 0x2020)],
        Some(at >> 1),
        &[],
    );
    a.ins(NOP, &[], None, &[]);
    a.ins(NOP, &[], None, &[]);
    let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
    run(&mut c, &mut bus, 3);
    assert_eq!(c.tripwires().count(Trip::FetchedWindowWrite), 1);
    assert_eq!(c.tripwires().first_pc[Trip::FetchedWindowWrite as usize], CODE);
}

#[test]
fn the_fetched_window_is_the_bundle_and_the_next_64_bytes_exactly() {
    // the six-byte store at CODE fetched bytes [CODE, CODE + 6 + 64): a word just outside does not trip, the last word
    // inside does
    for (byte, trips) in [(CODE - 2, 0u64), (CODE + 6 + 64, 0), (CODE + 6 + 62, 1)] {
        let mut a = Asm::default();
        a.ins(
            "11111011 MMMMMMMM KKKKKKKK KKKKKKKK",
            &[(b'M', 0x11), (b'K', 0x2020)],
            Some(byte >> 1),
            &[],
        );
        a.ins(NOP, &[], None, &[]);
        let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
        run(&mut c, &mut bus, 1);
        assert_eq!(c.tripwires().count(Trip::FetchedWindowWrite), trips, "byte {byte:X}");
    }
}

#[test]
fn the_queue_of_a_running_local_loop_starts_at_its_aligned_first_byte() {
    // the queue starts at the loop's 4-byte-aligned first instruction, CODE + 4: the loop's store into the word before
    // it does not trip, into its first word it does (SPRU374G p. 5-399). The end edge always lies inside the storing
    // bundle's own window, so it has no separate test.
    const RPTBLOCAL: &str = "0100101E 1lllllll";
    for (byte, trips) in [(CODE + 2, 0u64), (CODE + 4, 1)] {
        let mut a = Asm::default();
        a.ins(NOP, &[], None, &[]);
        a.ins(NOP, &[], None, &[]);
        a.ins(RPTBLOCAL, &[(b'l', 2)], None, &[]);
        let first = a.here(CODE);
        assert_eq!(first, CODE + 4);
        a.bytes.extend_from_slice(&[0x5E, 0x80]);
        a.ins(
            "11111011 MMMMMMMM KKKKKKKK KKKKKKKK",
            &[(b'M', 0x11), (b'K', 0x5E80)],
            Some(byte >> 1),
            &[],
        );
        let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
        c.regs_mut().brc[0] = 0;
        // the two NOPs, RPTBLOCAL, NOP_16, and the store
        run(&mut c, &mut bus, 5);
        assert_eq!(c.tripwires().count(Trip::FetchedWindowWrite), trips, "byte {byte:X}");
    }
}

#[test]
fn a_write_into_a_cached_instructions_second_word_drops_it() {
    // loop: MOV #1234h, T0 (the constant in bytes 1-2); a store into its second word (bytes 2-3) makes it 12ABh;
    // B loop. The second pass runs the rewritten instruction.
    const MOV_K16_DST: &str = "01110110 KKKKKKKK KKKKKKKK DDDD10xx";
    let mut new = Asm::default();
    new.ins(MOV_K16_DST, &[(b'K', 0x12AB), (b'D', 4)], None, &[]);
    let word = u16::from_be_bytes([new.bytes[2], new.bytes[3]]);
    let mut a = Asm::default();
    a.ins(MOV_K16_DST, &[(b'K', 0x1234), (b'D', 4)], None, &[]);
    a.ins(
        "11111011 MMMMMMMM KKKKKKKK KKKKKKKK",
        &[(b'M', 0x11), (b'K', u32::from(word))],
        Some((CODE + 2) >> 1),
        &[],
    );
    a.ins(B_L7, &[(b'L', 0x80 - 12)], None, &[]); // back to CODE: -(4 + 6 + 2)
    let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
    run(&mut c, &mut bus, 1);
    assert_eq!(c.regs().t[0], 0x1234);
    run(&mut c, &mut bus, 3); // the write, the branch back, the rewritten MOV
    assert_eq!(
        c.regs().t[0],
        0x12AB,
        "the rewritten instruction ran, not the cached one"
    );
}

#[test]
fn a_bundle_at_the_top_of_program_space_is_dropped_by_a_write_to_any_byte_it_read() {
    // At FFFFF8h: MOV #1, AR1; MOV #2, AR2; B to the main code. The first bundle's decode reads to the space's last
    // byte, where the second instruction's enable bit decides the pairing. The main code sets that bit (MOV #3, AR2)
    // and goes back: the pair runs as one bundle only if the write drops the cached bundle, whose span covers every
    // byte its decode read. No build runs code within a bundle's reach of the space's end.
    const B_P24: &str = "01101010 PPPPPPPP PPPPPPPP PPPPPPPP";
    const TOP: u32 = 0xFF_FFF8;
    // the main code apart from the cache sets of the top's bundles (a collision could drop the bundle anyway)
    const MAIN: u32 = CODE + 0x10;
    let mut new = Asm::default();
    new.par(MOV_K4, &[(b'k', 3), (b'D', 10)]);
    let word = u16::from_be_bytes([new.bytes[0], new.bytes[1]]);
    let mut high = Asm::default();
    high.ins(MOV_K4, &[(b'k', 1), (b'D', 9)], None, &[]);
    high.ins(MOV_K4, &[(b'k', 2), (b'D', 10)], None, &[]);
    // B L16 from the bundle's end, FFFFFFh, to MAIN: the target wraps through the 24-bit space
    high.ins("0000011E LLLLLLLL LLLLLLLL", &[(b'L', MAIN + 1)], None, &[]);
    assert_eq!(high.here(TOP), 0xFF_FFFF);
    let mut main = Asm::default();
    main.ins(
        "11111011 MMMMMMMM KKKKKKKK KKKKKKKK",
        &[(b'M', 0x11), (b'K', u32::from(word))],
        Some(((TOP + 2) >> 1) & 0xFFFF),
        &[],
    );
    main.ins(B_P24, &[(b'P', TOP)], None, &[]);
    let mut bus = ngfxe_cpu_c55x::BareBus::new();
    bus.map_ram("ram", 0, 0x2_0000);
    bus.map_ram("the top", 0xFF_0000, 0x1_0000);
    bus.load(MAIN, &main.bytes);
    bus.load(TOP, &high.bytes);
    let mut c: ngfxe_cpu_c55x::Lead3<ngfxe_cpu_c55x::BareBus> = ngfxe_cpu_c55x::Lead3::new(Config::lead3());
    c.force_pc(TOP);
    c.regs_mut().dph = 0x7F; // *abs16(#k16) reaches data word 7Fxxxxh: program bytes FFxxxxh
    run(&mut c, &mut bus, 3); // the two MOVs apart, the branch
    assert_eq!((c.regs().ar[1], c.regs().ar[2], c.regs().pc), (1, 2, MAIN));
    run(&mut c, &mut bus, 2); // the write, the far branch
    assert_eq!(c.regs().pc, TOP);
    run(&mut c, &mut bus, 1);
    assert_eq!(
        (c.regs().ar[1], c.regs().ar[2], c.regs().pc),
        (1, 3, TOP + 4),
        "the pair ran as one bundle"
    );
    assert_eq!(c.tripwires().count(Trip::PairSecondAlone), 0);
    // the read went on from the space's start (the bus's 24-bit addresses): another master's write there drops the
    // bundle too; a range past the space drops nothing and does not fail
    c.force_pc(TOP);
    let n = c.decodes();
    run(&mut c, &mut bus, 1);
    assert_eq!(c.decodes(), n, "cached");
    c.invalidate(0x100_0000, u32::MAX);
    c.force_pc(TOP);
    run(&mut c, &mut bus, 1);
    assert_eq!(c.decodes(), n, "still cached");
    c.invalidate(0, 1);
    c.force_pc(TOP);
    run(&mut c, &mut bus, 1);
    assert_eq!(c.decodes(), n + 1, "dropped by a write to byte 0");
    // and by a write to the wrapped part's last byte read (the read reaches byte 2 from the space's start)
    c.invalidate(2, 3);
    c.force_pc(TOP);
    run(&mut c, &mut bus, 1);
    assert_eq!(c.decodes(), n + 2, "dropped by a write to byte 2");
}

#[test]
fn a_bundle_cut_by_the_end_of_mapped_code_is_dropped_by_a_write_to_its_byte() {
    // the last mapped program byte holds a two-byte instruction's first byte: the bundle stops; rewritten to a NOP
    // (the core told), it runs, since the bundle's span is the byte read
    let (mut c, mut bus) = core_with(Config::lead3(), &[]);
    let last = 0x1_FFFF; // core_with maps RAM to 2_0000h
    let mut two = Asm::default();
    two.ins(MOV_K4, &[(b'k', 3), (b'D', 9)], None, &[]);
    bus.load(last, &two.bytes[..1]);
    c.force_pc(last);
    assert_eq!(c.step(&mut bus), Step::Stopped);
    let first = c.take_stop().unwrap();
    assert_eq!(first.pc, last);
    bus.load(last, &[0x20]); // NOP
    c.invalidate_code(AddrRange::at(u64::from(last), 1));
    assert_eq!(c.step(&mut bus), Step::Ran, "{:?}", c.stopped());
    assert_eq!(c.regs().pc, last + 1);
}

#[test]
fn a_bundle_whose_read_ends_at_the_spaces_end_runs_and_caches() {
    // a NOP at FFFFF6h: its decode reads ten bytes (itself and a longest next instruction), to the space's last byte
    // exactly; nothing wraps, and the bundle runs and is cached
    let mut bus = ngfxe_cpu_c55x::BareBus::new();
    bus.map_ram("ram", 0, 0x2_0000);
    bus.map_ram("the top", 0xFF_0000, 0x1_0000);
    let at = 0xFF_FFF6;
    bus.load(at, &[0x20; 10]); // NOPs to the space's end
    let mut c: ngfxe_cpu_c55x::Lead3<ngfxe_cpu_c55x::BareBus> = ngfxe_cpu_c55x::Lead3::new(Config::lead3());
    c.force_pc(at);
    run(&mut c, &mut bus, 1);
    assert_eq!(c.regs().pc, at + 1);
    c.force_pc(at);
    let n = c.decodes();
    run(&mut c, &mut bus, 1);
    assert_eq!(c.decodes(), n, "cached");
}

#[test]
fn a_write_into_a_running_local_loops_queue_at_level_1_trips() {
    // a level-1 local loop inside an external level 0 (Table 2-11's code 8) occupies 64 bytes from its aligned start:
    // a store into its first word trips, one below it does not (SPRU374G p. 5-399)
    const QA: u32 = 0x3000;
    for (byte, trips) in [(QA - 2, 0u64), (QA, 1), (QA + 0x200, 0)] {
        let mut a = Asm::default();
        a.ins(NOP, &[], None, &[]);
        a.ins(
            "11111011 MMMMMMMM KKKKKKKK KKKKKKKK",
            &[(b'M', 0x11), (b'K', 0x2020)],
            Some(byte >> 1),
            &[],
        );
        let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
        let r = c.regs_mut();
        (r.loop_ctx, r.rsa, r.rea, r.brc) = (8, [CODE, QA + 1], [CODE + 0x100, QA + 0x10], [1, 1]);
        run(&mut c, &mut bus, 2);
        assert_eq!(c.tripwires().count(Trip::FetchedWindowWrite), trips, "byte {byte:X}");
    }
}

#[test]
fn a_local_loops_queue_ends_64_bytes_on_and_is_the_native_modes() {
    // a level-0 local loop occupies 64 bytes from its aligned start: a store 200h past the start does not trip; with
    // C54CM = 1 the loop context has no say (SPRU371F §2.10.2.2), so no queue runs and a store into its first word
    // does not trip either [S]
    const QA: u32 = 0x3000;
    let cfg = Config {
        status: ngfxe_cpu_c55x::StatusLayout::Rev2,
        ..Config::lead3()
    };
    for (byte, c54cm) in [(QA + 0x200, false), (QA, true)] {
        let mut a = Asm::default();
        a.ins(NOP, &[], None, &[]);
        a.ins(
            "11111011 MMMMMMMM KKKKKKKK KKKKKKKK",
            &[(b'M', 0x11), (b'K', 0x2020)],
            Some(byte >> 1),
            &[],
        );
        let (mut c, mut bus) = core_with(cfg, &a.bytes);
        assert!(c.set_mode(ngfxe_cpu_c55x::Mode::C54cm, c54cm), "C54CM placed");
        let r = c.regs_mut();
        (r.loop_ctx, r.rsa[0], r.rea[0], r.brc[0]) = (3, QA, QA + 0x10, 1);
        run(&mut c, &mut bus, 2);
        assert_eq!(
            c.tripwires().count(Trip::FetchedWindowWrite),
            0,
            "byte {byte:X}, C54CM {c54cm}"
        );
    }
}
