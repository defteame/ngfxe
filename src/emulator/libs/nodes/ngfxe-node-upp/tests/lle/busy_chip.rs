// SPDX-License-Identifier: MPL-2.0

//! The MCU's lead beside the busy NOR die (the node's `mcu_lead` module): a flash driver in miniature, beside a DSP that
//! keeps to itself or stops the lead with its port writes.

use ngfxe_node_upp::inspect::Insides as _;

use super::held_banks::{ALL_DSP, KEEPS_7, lead_as_step_by_step, mov_then_nops, over_and_over};
use super::*;

/// `DSP_DMIfCtrlR2` as the DSP's port.
const R2_PORT: u32 = 0x5802;

/// The options of a node whose die takes its own time.
fn timed() -> UppOptions {
    UppOptions {
        nor_instant: false,
        ..lle_options()
    }
}

/// A node whose MCU programs one word of the die after another from PDRAM: the four command cycles, then the status
/// read twice a round until DQ6 stands still. It folds the round's first word into a register, in an order that counts,
/// and stores it, so a read lost, made twice or answered with the other toggle shows. `code` as for [`running_mcu`].
fn writer(bf: &BoardFacts, code: &[u8], lead: bool) -> UppNode {
    let mut n = running_mcu_with(bf, Some(code), &timed());
    let nor = n.fab().devs().nor();
    assert_eq!(nor.nor.cfg.cmdset, Cmdset::Amd, "the board's die");
    let (window, half) = (nor.cfg.base, nor.nor.cfg.geom.total_bytes / 2);
    let base = n.fab().pdram_base() + 0x1000;
    lay(
        &mut n,
        base,
        &words(&[
            0xE59F_204C, // ldr   r2, =the first unlock address
            0xE59F_304C, // ldr   r3, =the second
            0xE59F_404C, // ldr   r4, =the word
            0xE59F_504C, // ldr   r5, =own
            0xE3A0_60AA, // mov   r6, #0xAA
            0xE3A0_7055, // mov   r7, #0x55
            0xE3A0_80A0, // mov   r8, #0xA0
            0xE3A0_9012, // mov   r9, #0x12
            0xE1C2_60B0, // next: strh r6, [r2]
            0xE1C3_70B0, // strh  r7, [r3]
            0xE1C2_80B0, // strh  r8, [r2]
            0xE1C4_90B0, // strh  r9, [r4]
            0xE1D4_10B0, // poll: ldrh r1, [r4]
            0xE081_03E0, // add   r0, r1, r0, ror #7
            0xE585_0000, // str   r0, [r5]
            0xE1D4_A0B0, // ldrh  r10, [r4]
            0xE021_100A, // eor   r1, r1, r10
            0xE311_0040, // tst   r1, #0x40
            0x1AFF_FFF8, // bne   poll
            0xE284_4002, // add   r4, r4, #2
            0xEAFF_FFF2, // b     next
            window + (AMD_UNLOCK_ADDR1 << 1),
            window + (AMD_UNLOCK_ADDR2 << 1),
            window + half,
            base + 0x800,
        ]),
    );
    reset_cpu(&mut n, base);
    n.set_mcu_lead(lead);
    n
}

/// The words programmed since the node was built.
fn programmed(n: &UppNode) -> u64 {
    n.fab().devs().nor().nor.n_program
}

/// Beside a DSP that keeps to itself, the lead holds most of the die's work: the MCU's status reads are kept in it, up
/// to the die's next edge. Every section and line is the steps' one by one. Fails where a lead waits for the die to
/// answer its array.
#[test]
fn the_mcu_leads_beside_the_busy_die() {
    const K: u64 = 1_501;
    let bf = facts(BOARD);
    let code = over_and_over(&[0x20; 40]);
    let (mut a, mut b) = (writer(&bf, &code, true), writer(&bf, &code, false));
    let w = lead_as_step_by_step(&mut a, &mut b, K);
    let words = programmed(&a);
    assert!(words > 100, "{words} words programmed");
    // 91,124 of the 96,064 steps, and 26,295 reads
    assert!(
        w.busy_steps > 64 * K / 2 && w.chip_reads > 10 * words,
        "{words} words, the die's work in the leads: {w:?}"
    );
    // with the switch off, none of it
    let mut c = writer(&bf, &code, true);
    c.set_mcu_lead_busy_chip(false);
    interleaved_steps(&mut c, 64 * K);
    let w = c.mcu_lead_stats();
    assert_eq!((w.busy, w.busy_steps, w.chip_reads), (0, 0, 0));
    assert_eq!(a.clock(), c.clock());
    assert!(
        sections_of(&mut a) == sections_of(&mut c),
        "every section without the leads beside the die"
    );
}

/// The DSP's port writes end the lead in steps before reads of the die it has already made: the toggle bits, the reads'
/// counts and the poll detector are as if they had not been, and the MCU makes them again. Fails if a dropped step's
/// read stays, or one kept is not told of.
#[test]
fn a_lead_set_back_takes_its_reads_of_the_busy_die_back() {
    const K: u64 = 1_501;
    let bf = facts(BOARD);
    let mut body = Vec::new();
    mov_then_nops(&mut body, PORT16, R2_PORT, ALL_DSP, 13);
    mov_then_nops(&mut body, PORT16, R2_PORT, KEEPS_7, 29);
    let code = over_and_over(&body);
    let (mut a, mut b) = (writer(&bf, &code, true), writer(&bf, &code, false));
    let w = lead_as_step_by_step(&mut a, &mut b, K);
    // 2,180 leads beside the die with 26,213 reads in them, 955 of the leads set back, which dropped 47,731 steps: the
    // bounds are about half of the first and the third. With no lead beside the die all four are 0
    assert!(
        w.busy > 1_000 && w.chip_reads > 1_000 && w.set_back > 500 && w.dropped > 4 * w.set_back,
        "leads set back past reads of the die: {w:?}"
    );
    assert_eq!(a.mcu_quiet_reads(), b.mcu_quiet_reads(), "the reads counted once each");
}

/// The poll detector's line of a site belongs to the step of the read that brings it: the lead leaves that read to the
/// step by step run. An erase polled for long, with no waiting loop passed over.
#[test]
fn the_poll_detector_says_its_line_at_the_read_s_own_step() {
    const K: u64 = 1_501;
    let bf = facts(BOARD);
    let code = over_and_over(&[0x20; 40]);
    let make = |lead: bool| {
        let mut n = running_mcu_with(&bf, Some(&code), &timed());
        let status = die_erasing(&mut n);
        // `ldr r0, =status; loop: ldrh r1, [r0]; b loop`
        let base = n.fab().pdram_base() + 0x1000;
        lay(&mut n, base, &words(&[0xE59F_0004, 0xE1D0_10B0, 0xEAFF_FFFD, status]));
        reset_cpu(&mut n, base);
        n.set_mcu_wait(false);
        n.set_mcu_lead(lead);
        n
    };
    let (mut a, mut b) = (make(true), make(false));
    let w = lead_as_step_by_step(&mut a, &mut b, K);
    // 96,051 of the 96,064 steps
    assert!(w.busy_steps > 64 * K / 2, "the poll in the leads: {w:?}");
    let poll = &a.fab().observer().poll;
    assert_eq!(poll.n_d1, 1, "the site said");
}

/// A read of a die that answers its identifier is reported at its own step: no lead starts beside one.
#[test]
fn no_lead_beside_a_die_that_answers_its_identifier() {
    const K: u64 = 501;
    let bf = facts(BOARD);
    let code = over_and_over(&[0x20; 40]);
    let make = |lead: bool| {
        let mut n = running_mcu_with(&bf, Some(&code), &timed());
        die_out_of_array(&mut n);
        // `ldr r0, =the window; loop: ldrh r1, [r0]; b loop`
        let (window, base) = (n.fab().devs().nor().cfg.base, n.fab().pdram_base() + 0x1000);
        lay(&mut n, base, &words(&[0xE59F_0004, 0xE1D0_10B0, 0xEAFF_FFFD, window]));
        reset_cpu(&mut n, base);
        n.set_mcu_lead(lead);
        n
    };
    let (mut a, mut b) = (make(true), make(false));
    let w = lead_as_step_by_step(&mut a, &mut b, K);
    assert_eq!((w.leads, w.chip_reads), (0, 0), "{w:?}");
}

/// An instruction that reads the busy die and then writes to it is refused at the write: the lead ends before it, its
/// read is taken back, and the step that makes the instruction finds the toggle bits as they were.
#[test]
fn a_refused_instruction_s_read_of_the_busy_die_is_taken_back() {
    const K: u64 = 501;
    let bf = facts(BOARD);
    let code = over_and_over(&[0x20; 40]);
    let make = |lead: bool| {
        let mut n = running_mcu_with(&bf, Some(&code), &timed());
        let status = die_erasing(&mut n);
        // `ldr r0, =status; mov r2, #0`; 24 times over `add r3, r3, #1`; `swp r1, r2, [r0]; add r4, r1, r4, ror #7; b` back
        let mut prog = vec![0xE59F_0000 | (4 * 27), 0xE3A0_2000];
        prog.extend([0xE283_3001; 24]);
        prog.extend([
            0xE100_1092,
            0xE081_43E4,
            0xEA00_0000 | (0x00FF_FFFF & -28_i32 as u32),
            status,
        ]);
        let base = n.fab().pdram_base() + 0x1000;
        lay(&mut n, base, &words(&prog));
        reset_cpu(&mut n, base);
        n.set_mcu_lead(lead);
        n
    };
    let (mut a, mut b) = (make(true), make(false));
    let w = lead_as_step_by_step(&mut a, &mut b, K);
    assert!(w.busy > 500 && w.impure > 500, "leads refused beside the die: {w:?}");
    assert_eq!(w.chip_reads, 0, "none of its reads kept: {w:?}");
    assert_eq!(
        a.fab().devs().nor().n_read,
        b.fab().devs().nor().n_read,
        "each made once"
    );
}
