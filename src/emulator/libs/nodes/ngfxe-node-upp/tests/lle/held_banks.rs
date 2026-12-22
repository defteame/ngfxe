// SPDX-License-Identifier: MPL-2.0

//! The banks the MCU holds, reached as its own memory (the fabric's `held` module): bank 7 kept from the DSP, as the
//! 1600's firmware keeps it for its heap.

use ngfxe_node_upp::inspect::Insides as _;

use super::*;

/// `DSP_DMIfCtrlR2`'s bank bits with bank 7 the MCU's and the others the DSP's.
const KEEPS_7: u32 = 0x017C;
/// ... and with every bank the DSP's.
const ALL_DSP: u32 = 0x01FC;

/// Bank 7: its first MCU byte, its first DSP program byte and its size.
fn bank7(bf: &BoardFacts) -> (u32, u32, u32) {
    let b = bf.dsp.as_ref().unwrap().banks.iter().find(|b| b.number == 7).unwrap();
    (b.mcu, b.dsp, b.bytes)
}

/// Gives the banks as `r2` says.
fn owners(n: &mut UppNode, r2: u32) {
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
