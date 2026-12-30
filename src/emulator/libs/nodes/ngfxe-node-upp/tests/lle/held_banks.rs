// SPDX-License-Identifier: MPL-2.0

//! The banks the MCU holds, reached as its own memory (the fabric's `held` module): bank 7 kept from the DSP, as the
//! 1600's firmware keeps it for its heap.

use ngfxe_node_upp::inspect::Insides as _;

use super::*;

/// `DSP_DMIfCtrlR2`'s bank bits with bank 7 the MCU's and the others the DSP's.
pub(super) const KEEPS_7: u32 = 0x017C;
/// ... and with every bank the DSP's.
pub(super) const ALL_DSP: u32 = 0x01FC;

/// Bank 7: its first MCU byte, its first DSP program byte and its size.
pub(super) fn bank7(bf: &BoardFacts) -> (u32, u32, u32) {
    let b = bf.dsp.as_ref().unwrap().banks.iter().find(|b| b.number == 7).unwrap();
    (b.mcu, b.dsp, b.bytes)
}

/// Gives the banks as `r2` says.
pub(super) fn owners(n: &mut UppNode, r2: u32) {
    n.fab_mut().write(By::Runner(0), 2, DSPMIF + 4, r2);
}

/// A node whose MCU keeps its data at `at`: a loop that reads and writes it in words, halfwords, bytes and a block of
/// four words, different at each pass. `code` as for [`running_mcu`].
fn heap_loop(bf: &BoardFacts, code: Option<&[u8]>, at: u32, held: bool) -> UppNode {
    let mut n = running_mcu(bf, code);
    owners(&mut n, KEEPS_7);
    let base = n.fab().pdram_base() + 0x1000;
    lay(
        &mut n,
        base,
        &words(&[
            0xE59F_2020, // ldr   r2, =at
            0xE592_1000, // loop: ldr r1, [r2]
            0xE281_1001, // add   r1, r1, #1
            0xE582_1000, // str   r1, [r2]
            0xE1D2_30B2, // ldrh  r3, [r2, #2]
            0xE1C2_30B8, // strh  r3, [r2, #8]
            0xE5D2_3003, // ldrb  r3, [r2, #3]
            0xE5C2_300D, // strb  r3, [r2, #13]
            0xE892_00F0, // ldmia r2, {r4-r7}
            0xEAFF_FFF6, // b     loop
            at,
        ]),
    );
    reset_cpu(&mut n, base);
    n.set_held_banks(held);
    n
}

/// The poll detector's sites in bank 7.
fn polled(n: &UppNode, (at, _, bytes): (u32, u32, u32)) -> usize {
    let sites = n.fab().observer().poll.sites();
    sites.iter().filter(|s| s.addr.wrapping_sub(at) < bytes).count()
}

/// The MCU's loads and stores in a bank it holds are plain ones: no poll of a register and no device phase, with the
/// DSP running or at its `IDLE`, and every section the same as with each access through the banks' window.
#[test]
fn a_bank_the_mcu_holds_is_its_own_memory() {
    const K: u64 = 9_000;
    let bf = facts(BOARD);
    let mut spin = vec![0x6A, 0xFF, 0xFF, 0x04];
    ins(&mut spin, "0100101E 0LLLLLLL", &[(b'L', 0x80 - 2)], None);
    let b7 = bank7(&bf);
    for dsp in [Some(&spin[..]), None] {
        let make = |held| heap_loop(&bf, dsp, b7.0 + 0x4100, held);
        let (mut a, mut b) = (make(true), make(false));
        let (pa, pb) = (a.fab().device_phases(), b.fab().device_phases());
        let batched = interleaved_steps(&mut a, K);
        interleaved_steps(&mut b, K);
        assert!(batched > K / 2, "{batched} of {K} steps batched");
        assert_eq!((polled(&a, b7), polled(&b, b7)), (0, 0), "its memory is no register");
        let (da, db) = (a.fab().device_phases() - pa, b.fab().device_phases() - pb);
        assert!(
            da * 4 < db,
            "the device phases its accesses asked for gone: {da} against {db}"
        );
        assert_eq!(a.clock(), b.clock());
        assert!(
            sections_of(&mut a) == sections_of(&mut b),
            "every section the window's (the DSP {})",
            if dsp.is_some() { "spinning" } else { "at its IDLE" }
        );
    }
}

/// The bank given to the DSP is a window again, each access counted as made in a bank the DSP holds, and the MCU's own
/// memory once it has it back; every section the same as through the window throughout, translated or not.
#[test]
fn a_bank_that_changes_hands_is_a_window_while_the_dsp_holds_it() {
    const K: u64 = 6_000;
    let bf = facts(BOARD);
    let b7 = bank7(&bf);
    let make = |held| heap_loop(&bf, None, b7.0 + 0x4100, held);
    let (mut a, mut b) = (make(true), make(false));
    translate(&mut a);
    let foreign = |n: &UppNode| n.fab().devs().banks().unwrap().foreign[7];
    for r2 in [KEEPS_7, ALL_DSP, KEEPS_7, ALL_DSP] {
        let before = foreign(&a);
        for n in [&mut a, &mut b] {
            owners(n, r2);
            interleaved_steps(n, K);
        }
        let seen = foreign(&a);
        assert_eq!(seen, foreign(&b));
        assert_eq!(
            seen.mcu_reads > before.mcu_reads && seen.mcu_writes > before.mcu_writes,
            r2 == ALL_DSP,
            "R2 {r2:#06x}: {seen:?} after {before:?}"
        );
        assert_eq!(a.clock(), b.clock());
        assert!(
            sections_of(&mut a) == sections_of(&mut b),
            "R2 {r2:#06x}: every section the window's"
        );
    }
}

/// A DSP that runs `body` over and over from the boot window: the reset vector to its byte 4, the instructions, the
/// branch back to the first.
pub(super) fn over_and_over(body: &[u8]) -> Vec<u8> {
    let mut c = vec![0x6A, 0xFF, 0xFF, 0x04];
    c.extend_from_slice(body);
    let back = body.len() as u32 + 2;
    assert!(back <= 64, "a short branch reaches its start");
    ins(&mut c, "0100101E 0LLLLLLL", &[(b'L', 0x80 - back)], None);
    c
}

/// Appends `MOV #v, *(#word)` (`at` [`ABS23`]) or `MOV #v, port(#word)` ([`PORT16`]), then `nops` times `NOP`.
pub(super) fn mov_then_nops(body: &mut Vec<u8>, at: u32, word: u32, v: u32, nops: usize) {
    ins(body, MOV_K16_SMEM, &[(b'M', at), (b'K', v)], Some(word));
    body.resize(body.len() + nops, 0x20);
}

/// A node whose MCU holds bank 7 and reads its word at `at` every fourth step, folding each value it finds into a word
/// of its own RAM in an order that counts, beside a DSP that runs `code`; with the MCU's lead on or off, and without
/// the waiting loop's skip.
fn reader(bf: &BoardFacts, code: &[u8], at: u32, lead: bool) -> UppNode {
    let mut n = running_mcu(bf, Some(code));
    owners(&mut n, KEEPS_7);
    let base = n.fab().pdram_base() + 0x1000;
    lay(
        &mut n,
        base,
        &words(&[
            0xE59F_2010, // ldr   r2, =at
            0xE59F_3010, // ldr   r3, =own
            0xE592_1000, // loop: ldr r1, [r2]
            0xE081_03E0, // add   r0, r1, r0, ror #7
            0xE583_0000, // str   r0, [r3]
            0xEAFF_FFFB, // b     loop
            at,
            base + 0x800,
        ]),
    );
    reset_cpu(&mut n, base);
    n.set_mcu_wait(false);
    n.set_mcu_lead(lead);
    n
}

/// Runs `a` (the lead on) and `b` (off) side by side, 64 times `k` steps, each line and every section the same after
/// each; returns what `a`'s leads did.
pub(super) fn lead_as_step_by_step(a: &mut UppNode, b: &mut UppNode, k: u64) -> ngfxe_node_upp::McuLeadStats {
    let lines = |n: &mut UppNode| {
        let mut l = Vec::new();
        n.take_diags(&mut l);
        l.iter().map(|e| format!("{e:?}")).collect::<Vec<_>>()
    };
    let run = |n: &mut UppNode| {
        let to = n.clock().steps + k;
        let mut seen = Vec::new();
        while n.clock().steps < to {
            let p = n.run_plain(AgentId(0), to, &[]);
            assert!(!p.tail && p.halt.is_none(), "{p:?}");
            if p.steps == 0 {
                gated_steps(n, 1);
            }
            seen.extend(lines(n));
        }
        seen
    };
    for i in 0..64 {
        let (la, lb) = (run(a), run(b));
        assert_eq!(a.clock(), b.clock(), "part {i}");
        assert_eq!(la, lb, "part {i}: the same lines");
        assert!(
            sections_of(a) == sections_of(b),
            "part {i}: every section the steps' one by one"
        );
    }
    assert_eq!(b.mcu_lead_stats().leads, 0);
    a.mcu_lead_stats()
}

/// The MCU's lead reads a bank the MCU holds as its own memory: beside a DSP that keeps to itself, nearly every step is
/// in a lead, and few leads end at an instruction not kept. Fails where the banks' window ends a lead.
#[test]
fn the_mcu_leads_over_its_reads_of_a_bank_it_holds() {
    const K: u64 = 501;
    let bf = facts(BOARD);
    let at = bank7(&bf).0 + 0x4100;
    let code = over_and_over(&[0x20; 40]);
    let (mut a, mut b) = (reader(&bf, &code, at, true), reader(&bf, &code, at, false));
    let w = lead_as_step_by_step(&mut a, &mut b, K);
    assert!(
        w.steps > 64 * K / 2 && w.impure * 4 < w.leads,
        "the reads kept in the leads: {w:?}"
    );
}

/// The DSP writes a word of the bank the MCU holds while the MCU's lead has already read it at a later step: the lead
/// ends in the write's step, and the MCU reads the word again after it. The MCU folds every value it finds, in order,
/// so one read of the old value after the write, or of the new one before it, shows. Every section and line is the
/// steps' one by one. Fails if a step after the write's is kept.
#[test]
fn a_lead_keeps_no_read_of_a_bank_past_the_dsp_s_write_there() {
    const K: u64 = 501;
    let bf = facts(BOARD);
    let (mcu, dsp, _) = bank7(&bf);
    let (at, word) = (mcu + 0x4100, (dsp + 0x4100) / 2);
    let mut body = Vec::new();
    mov_then_nops(&mut body, ABS23, word, 0x1234, 23);
    mov_then_nops(&mut body, ABS23, word + 1, 0x5678, 7);
    mov_then_nops(&mut body, ABS23, word, 0x9ABC, 11);
    let code = over_and_over(&body);
    let (mut a, mut b) = (reader(&bf, &code, at, true), reader(&bf, &code, at, false));
    let w = lead_as_step_by_step(&mut a, &mut b, K);
    // each four steps of the MCU's hold a read of the word: leads set back over as many had read it past the write
    assert!(
        w.set_back > 200 && w.dropped > 4 * w.set_back,
        "leads set back past reads of the word: {w:?}"
    );
}

/// The DSP takes the bank while the MCU's lead has already read it at a later step, and gives it back: the reads after
/// the take are made again, through the window and counted as of a bank the DSP holds, as step by step.
#[test]
fn a_lead_keeps_no_read_of_a_bank_past_the_dsp_s_taking_it() {
    const K: u64 = 501;
    /// `DSP_DMIfCtrlR2` as the DSP's port.
    const R2_PORT: u32 = 0x5802;
    let bf = facts(BOARD);
    let at = bank7(&bf).0 + 0x4100;
    let mut body = Vec::new();
    mov_then_nops(&mut body, PORT16, R2_PORT, ALL_DSP, 13);
    mov_then_nops(&mut body, PORT16, R2_PORT, KEEPS_7, 29);
    let code = over_and_over(&body);
    let (mut a, mut b) = (reader(&bf, &code, at, true), reader(&bf, &code, at, false));
    let w = lead_as_step_by_step(&mut a, &mut b, K);
    // as at a write: more than a read's round dropped at each
    assert!(
        w.set_back > 100 && w.dropped > 4 * w.set_back,
        "leads set back past reads of the word: {w:?}"
    );
    let foreign = |n: &UppNode| n.fab().devs().banks().unwrap().foreign[7];
    assert!(foreign(&a).mcu_reads > 100, "{:?}", foreign(&a));
    assert_eq!(foreign(&a), foreign(&b), "the reads made while the DSP held the bank");
}

/// The DR4T trace of a run (`--trace`) has every access of the bank, translated or not: the same bytes as with the
/// accesses through the window.
#[test]
fn a_trace_has_the_accesses_of_a_bank_the_mcu_holds() {
    const K: u64 = 3_000;
    let bf = facts(BOARD);
    let at = bank7(&bf).0 + 0x4100;
    let traced = |held| {
        let mut n = heap_loop(&bf, None, at, held);
        translate(&mut n);
        interleaved_steps(&mut n, K);
        n.open_trace(&Header::new(0, 0));
        interleaved_steps(&mut n, K);
        let mut bytes = Vec::new();
        n.drain_trace(|b| bytes.extend_from_slice(b));
        (n.trace_records(), bytes)
    };
    let (a, b) = (traced(true), traced(false));
    assert!(a.0 > K / 2, "{} records of {K} steps", a.0);
    assert_eq!(a.0, b.0);
    assert!(a.1 == b.1, "the window's trace");
}

/// Turns the MCU's translator on, its blocks made at the second meeting on the machine's thread.
#[cfg(all(feature = "xlat-native", not(target_arch = "wasm32")))]
fn translate(n: &mut UppNode) {
    use ngfxe_node_upp::mcu_xlat::{McuXlatMode, McuXlatSetup};
    let setup = McuXlatSetup {
        hot: 2,
        here: true,
        start: 0,
        ..McuXlatSetup::default()
    };
    n.set_mcu_xlat_with(McuXlatMode::On, setup).unwrap();
}

#[cfg(not(all(feature = "xlat-native", not(target_arch = "wasm32"))))]
fn translate(_: &mut UppNode) {}

/// Translated code reaches the bank through the translator's own page table: nearly every step runs in blocks, which
/// no access there leaves. The DSP is owed what a run stored where it can execute.
#[cfg(all(feature = "xlat-native", not(target_arch = "wasm32")))]
#[test]
fn translated_code_stays_in_its_blocks_over_a_bank_the_mcu_holds() {
    const K: u64 = 40_000;
    let bf = facts(BOARD);
    let b7 = bank7(&bf);
    let make = |held| heap_loop(&bf, None, b7.0 + 0x4100, held);
    let (mut a, mut b) = (make(true), make(false));
    for n in [&mut a, &mut b] {
        translate(n);
        interleaved_steps(n, K);
    }
    assert_eq!(a.clock(), b.clock());
    assert!(sections_of(&mut a) == sections_of(&mut b), "every section the window's");
    let r = a.mcu_xlat_report().unwrap();
    let sides = |r: &str| -> u64 {
        let i = r.find(" side exit(s)").unwrap();
        r[..i].rsplit(' ').next().unwrap().parse().unwrap()
    };
    let (sa, sb) = (sides(&r), sides(&b.mcu_xlat_report().unwrap()));
    assert!(
        sa < 20 && sb > K / 100,
        "{sa} side exits against {sb} through the window: {r}"
    );
    // every store of the last run is the DSP's to hear of
    a.dsp_code(|_| {});
    interleaved_steps(&mut a, 500);
    let mut owed = Vec::new();
    a.dsp_code(|r| owed.push((r.start, r.end)));
    let at = u64::from(b7.1) + 0x4100;
    assert!(
        owed.iter().any(|&(s, e)| s <= at && at + 16 <= e),
        "the words stored at {at:#x} owed: {owed:x?}"
    );
}
