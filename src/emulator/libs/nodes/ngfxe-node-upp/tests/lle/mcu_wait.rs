// SPDX-License-Identifier: MPL-2.0

//! The MCU's waiting loops (the node's `mcu_wait` module) and its quiet reads of the CTSI and the busy die.

use ngfxe_node_upp::McuWaitStats;
use ngfxe_node_upp::inspect::Insides as _;

use super::*;

/// The MCU's waiting and counting loops in PDRAM pass (the MCU virtual) while the die is out of its array, since they
/// read nothing the die answers and only the MCU's command moves the die. With agent 1 spinning or at its `IDLE`, every
/// section matches the general steps'.
#[test]
fn the_mcu_s_waiting_loops_pass_while_the_die_is_out_of_its_array() {
    const K: u64 = 20_000;
    let bf = facts(BOARD);
    let mut spin = vec![0x6A, 0xFF, 0xFF, 0x04];
    ins(&mut spin, "0100101E 0LLLLLLL", &[(b'L', 0x80 - 2)], None);
    // a wait on a zero word of PDRAM; a countdown from 2^20 (`subs`/`bhs`), then `b .`
    let base = |n: &UppNode| n.fab().pdram_base() + 0x1000;
    let waiting: fn(u32) -> Vec<u8> =
        |b| words(&[0xE59F_2008, 0xE592_1000, 0xE351_0000, 0x0AFF_FFFC, b + 0x20, 0, 0, 0, 0]);
    let counting: fn(u32) -> Vec<u8> = |_| words(&[0xE3A0_0601, 0xE250_0001, 0x2AFF_FFFD, 0xEAFF_FFFE]);
    for (what, prog) in [("a wait", waiting), ("a countdown", counting)] {
        for dsp in [Some(&spin[..]), None] {
            let make = || {
                let mut n = running_mcu(&bf, dsp);
                let b = base(&n);
                lay(&mut n, b, &prog(b));
                reset_cpu(&mut n, b);
                die_out_of_array(&mut n);
                n
            };
            let (mut a, mut b) = (make(), make());
            let batched = interleaved_steps(&mut a, K);
            gated_steps(&mut b, K);
            let at = if dsp.is_some() {
                "the DSP spinning"
            } else {
                "the DSP at its IDLE"
            };
            assert_eq!(a.clock(), b.clock(), "{what}, {at}");
            assert!(batched > K / 2, "{what}, {at}: {batched} of {K} steps batched");
            assert!(a.fab().nor_busy(), "the die still answers its identifier");
            assert!(
                sections_of(&mut a) == sections_of(&mut b),
                "{what}, {at}: every section the general steps'"
            );
            let w = a.mcu_wait_stats();
            assert!(
                w.entered > 0 && w.steps > K / 2,
                "{what}, {at}: the MCU virtual while the die is out ({w:?})"
            );
        }
    }
}

/// The MCU's reads of the CTSI's `IIDR3` and `CTSIMCUIMCR3`, polled as the 3220's flash driver does in its erase wait,
/// take no device phase, and every section matches the node with the quiet ports off (the die in its array and out of
/// it).
#[test]
fn the_mcu_s_reads_of_the_ctsi_s_pending_words_are_quiet() {
    const K: u64 = 6_000;
    let bf = facts(BOARD);
    let mut spin = vec![0x6A, 0xFF, 0xFF, 0x04];
    ins(&mut spin, "0100101E 0LLLLLLL", &[(b'L', 0x80 - 2)], None);
    // `ldr r0, =CTSI + 0x100; loop: ldrh r1, [r0]; ldrh r2, [r0, #-0xEE]; b loop`: IIDR3, then IMCR3 (CTSI + 0x12)
    let poll = words(&[0xE59F_0008, 0xE1D0_10B0, 0xE150_2EBE, 0xEAFF_FFFC, CTSI + 0x100]);
    for busy in [false, true] {
        let make = |quiet: bool| {
            let mut n = running_mcu(&bf, Some(&spin));
            let b = n.fab().pdram_base() + 0x1000;
            lay(&mut n, b, &poll);
            reset_cpu(&mut n, b);
            if busy {
                die_out_of_array(&mut n);
            }
            n.set_quiet_ports(quiet);
            n
        };
        let (mut a, mut b) = (make(true), make(false));
        let (pa, pb) = (a.fab().device_phases(), b.fab().device_phases());
        let batched = interleaved_steps(&mut a, K);
        interleaved_steps(&mut b, K);
        assert_eq!(a.clock(), b.clock());
        assert!(batched > K / 2, "{batched} of {K} steps batched");
        let (da, db) = (a.fab().device_phases() - pa, b.fab().device_phases() - pb);
        assert!(
            a.mcu_quiet_reads() > K / 4,
            "the reads found quiet: {}",
            a.mcu_quiet_reads()
        );
        assert!(
            da * 4 < db,
            "the device phases the reads asked for gone: {da} against {db}"
        );
        assert!(
            sections_of(&mut a) == sections_of(&mut b),
            "every section the touched reads' (the die busy: {busy})"
        );
    }
}

/// A loop of the MCU's as its system makes one around each short step: the interrupt lock taken (`CTSIMCUIMMR` <- 0x10)
/// and read back over `CTSIARR`, a byte of trace, the timer read, the depth read, and the lock left; with `close`, the
/// trace's message closed too.
fn locked_and_traced(close: bool) -> Vec<u8> {
    let trace = ngfxe_node_upp::devs::OSMO_TRACE_WINDOW.0;
    // strb r8, [r9], or nop
    let closing = if close { 0xE5C9_8000 } else { 0xE1A0_0000 };
    words(&[
        0xE59F_003C, // ldr r0, =trace + 0x10000
        0xE59F_403C, // ldr r4, =CTSI
        0xE59F_503C, // ldr r5, =CTSI + 0x100
        0xE59F_903C, // ldr r9, =trace + 0xFD0000
        0xE3A0_6010, // mov r6, #0x10
        0xE3A0_7008, // mov r7, #8
        0xE3A0_8001, // mov r8, #1
        0xE1C4_62B4, // loop: strh r6, [r4, #0x24]
        0xE1D4_10B0, // ldrh r1, [r4]
        0xE5C0_1000, // strb r1, [r0]
        0xE1D5_21B6, // ldrh r2, [r5, #0x16]
        0xE1D5_21B2, // ldrh r2, [r5, #0x12]
        0xE1D5_21B4, // ldrh r2, [r5, #0x14]
        0xE1D4_32B6, // ldrh r3, [r4, #0x26]
        closing,
        0xE1C4_72B4, // strh r7, [r4, #0x24]
        0xEAFF_FFF5, // b loop
        trace + 0x1_0000,
        CTSI,
        CTSI + 0x100,
        trace + 0xFD_0000,
    ])
}

/// The MCU's interrupt lock, its trace and its timer's counts take no device phase, and every section matches the node
/// with them touched. Where an interrupt waits unmasked, taking and leaving the lock moves the MCU's line, so those
/// writes touch their steps as ever.
#[test]
fn the_mcu_s_interrupt_lock_and_its_trace_are_quiet() {
    const K: u64 = 6_000;
    let bf = facts(BOARD);
    let mut spin = vec![0x6A, 0xFF, 0xFF, 0x04];
    ins(&mut spin, "0100101E 0LLLLLLL", &[(b'L', 0x80 - 2)], None);
    let mut writes = Vec::new();
    for waiting in [false, true] {
        let make = |quiet: bool| {
            let mut n = running_mcu(&bf, Some(&spin));
            let b = n.fab().pdram_base() + 0x1000;
            lay(&mut n, b, &locked_and_traced(false));
            reset_cpu(&mut n, b);
            if waiting {
                // the software interrupts, always pending, unmasked: CTSIMCUIMCR3 <- 0xFFFF
                n.fab_mut().write(By::Cpu(MCU_PC), 2, CTSI + 0x12, 0xFFFF);
                let t = now(&n);
                n.device_phase(t);
                assert!(n.fab().devs().ctsi().irq_active(), "an interrupt waits");
            }
            n.set_mcu_quiet(quiet);
            n
        };
        let (mut a, mut b) = (make(true), make(false));
        let (pa, pb) = (a.fab().device_phases(), b.fab().device_phases());
        let batched = interleaved_steps(&mut a, K);
        interleaved_steps(&mut b, K);
        assert_eq!(a.clock(), b.clock());
        assert!(batched > K / 2, "{batched} of {K} steps batched");
        let (da, db) = (a.fab().device_phases() - pa, b.fab().device_phases() - pb);
        assert_eq!(b.mcu_quiet_writes(), 0, "the switch off");
        assert!(
            a.mcu_quiet_reads() > K / 4,
            "the reads found quiet: {}",
            a.mcu_quiet_reads()
        );
        if waiting {
            assert!(da * 10 < db * 6, "the lock's writes left: {da} against {db}");
        } else {
            assert!(da * 4 < db, "the device phases gone: {da} against {db}");
        }
        writes.push(a.mcu_quiet_writes());
        assert!(
            sections_of(&mut a) == sections_of(&mut b),
            "every section the touched accesses' (an interrupt waiting: {waiting})"
        );
    }
    assert!(
        writes[1] > 0 && writes[1] * 2 < writes[0],
        "the trace's writes alone where the lock moves the line: {writes:?}"
    );
}

/// The message a write of the MCU's closes is printed at the same step, quiet accesses or not.
#[test]
fn a_message_closed_is_printed_at_its_step() {
    const K: u64 = 3_000;
    let bf = facts(BOARD);
    let mut spin = vec![0x6A, 0xFF, 0xFF, 0x04];
    ins(&mut spin, "0100101E 0LLLLLLL", &[(b'L', 0x80 - 2)], None);
    let [a, b] = [true, false].map(|quiet| {
        let mut n = running_mcu(&bf, Some(&spin));
        let b = n.fab().pdram_base() + 0x1000;
        lay(&mut n, b, &locked_and_traced(true));
        reset_cpu(&mut n, b);
        n.set_mcu_quiet(quiet);
        let (_, lines) = interleaved_lines(&mut n, K);
        (lines, sections_of(&mut n))
    });
    assert!(a.0.len() > 100, "messages printed: {}", a.0.len());
    assert!(a == b, "the same lines at the same steps, and every section");
}

/// The MCU's reads of the busy die's status, polled as the 3220's flash driver does, take no device phase (the toggle
/// bits still flip, each read still counted), and every section matches the node with the quiet ports off.
#[test]
fn the_mcu_s_reads_of_the_busy_die_are_quiet() {
    const K: u64 = 6_000;
    let bf = facts(BOARD);
    let mut spin = vec![0x6A, 0xFF, 0xFF, 0x04];
    ins(&mut spin, "0100101E 0LLLLLLL", &[(b'L', 0x80 - 2)], None);
    // the die's own timing, not the instant die: its erase lasts
    let timed = UppOptions {
        nor_instant: false,
        ..lle_options()
    };
    let make = |quiet: bool| {
        let mut n = running_mcu_with(&bf, Some(&spin), &timed);
        let status = die_erasing(&mut n);
        // `ldr r0, =status; loop: ldrh r1, [r0]; b loop`
        let b = n.fab().pdram_base() + 0x1000;
        lay(&mut n, b, &words(&[0xE59F_0004, 0xE1D0_10B0, 0xEAFF_FFFD, status]));
        reset_cpu(&mut n, b);
        n.set_quiet_ports(quiet);
        n
    };
    let (mut a, mut b) = (make(true), make(false));
    let (pa, pb) = (a.fab().device_phases(), b.fab().device_phases());
    let (ra, quiet0) = (a.fab().devs().nor().n_read, a.mcu_quiet_reads());
    let batched = interleaved_steps(&mut a, K);
    interleaved_steps(&mut b, K);
    assert_eq!(a.clock(), b.clock());
    assert!(batched > K / 2, "{batched} of {K} steps batched");
    assert!(a.fab().nor_busy(), "the die still erases");
    let reads = a.fab().devs().nor().n_read - ra;
    assert!(reads > K / 4, "the die answered the reads: {reads}");
    let quiet = a.mcu_quiet_reads() - quiet0;
    assert!(
        quiet * 10 >= reads * 9,
        "the reads of the die found quiet: {quiet} of {reads}"
    );
    let (da, db) = (a.fab().device_phases() - pa, b.fab().device_phases() - pb);
    assert!(
        da * 4 < db,
        "the device phases the reads asked for gone: {da} against {db}"
    );
    assert!(
        sections_of(&mut a) == sections_of(&mut b),
        "every section the touched reads'"
    );
}

/// `k` steps of `n` as [`interleaved_steps`] takes them, every line the node printed kept with its step (Debug).
fn interleaved_lines(n: &mut UppNode, k: u64) -> (u64, Vec<String>) {
    let to = n.clock().steps + k;
    let (mut batched, mut lines) = (0, Vec::new());
    while n.clock().steps < to {
        let p = n.run_plain(AgentId(0), to, &[]);
        assert!(!p.tail && p.halt.is_none(), "{p:?}");
        batched += p.steps;
        if p.steps == 0 {
            gated_steps(n, 1);
        }
        let mut l = Vec::new();
        n.take_diags(&mut l);
        lines.extend(l.iter().map(|e| format!("{e:?}")));
    }
    (batched, lines)
}

/// The 3220 flash driver's poll of the busy die (the CTSI's `IIDR3` against `CTSIMCUIMCR3`, then the die's status,
/// until the erase ends) is passed whole: a waiting loop of quiet device reads, two passes an iteration on a toggling
/// die. The MCU is virtual over most of the erase, and every section and printed line (`POLL` included) matches the
/// waiting loop off. Fails if no loop that reads a device is recorded.
#[test]
fn the_mcu_s_poll_of_the_busy_die_passes_whole() {
    const K: u64 = 120_000;
    let bf = facts(BOARD);
    let mut spin = vec![0x6A, 0xFF, 0xFF, 0x04];
    ins(&mut spin, "0100101E 0LLLLLLL", &[(b'L', 0x80 - 2)], None);
    let timed = UppOptions {
        nor_instant: false,
        ..lle_options()
    };
    for dsp in [Some(&spin[..]), None] {
        let make = |wait: bool| {
            let mut n = running_mcu_with(&bf, dsp, &timed);
            let status = die_erasing(&mut n);
            // the erase's end inside the run
            let now = n.fab().ctx().now;
            n.fab_mut().devs_mut().nor_mut().nor.busy_until = now + 90_000;
            // ldr r0, =CTSI + 0x100; ldr r3, =status
            // loop: ldrh r1, [r0]; ldrh r2, [r0, #-0xEE]; tst r1, r2; bne out
            //       ldrh r2, [r3]; tst r2, #0x80; beq loop
            // out:  b .
            let b = n.fab().pdram_base() + 0x1000;
            let prog = words(&[
                0xE59F_0020,
                0xE59F_3020,
                0xE1D0_10B0,
                0xE150_2EBE,
                0xE111_0002,
                0x1A00_0002,
                0xE1D3_20B0,
                0xE312_0080,
                0x0AFF_FFF8,
                0xEAFF_FFFE,
                CTSI + 0x100,
                status,
            ]);
            lay(&mut n, b, &prog);
            reset_cpu(&mut n, b);
            n.set_mcu_wait(wait);
            n
        };
        let at = if dsp.is_some() {
            "the DSP spinning"
        } else {
            "the DSP at its IDLE"
        };
        let (mut a, mut b) = (make(true), make(false));
        let (batched, la) = interleaved_lines(&mut a, K);
        let (_, lb) = interleaved_lines(&mut b, K);
        assert_eq!(a.clock(), b.clock(), "{at}");
        assert!(batched > K / 2, "{at}: {batched} of {K} steps batched");
        assert!(!a.fab().nor_busy(), "{at}: the erase ended inside the run");
        assert!(
            la.iter().any(|l| l.contains("POLL pc=")),
            "{at}: the poll detector's lines among them"
        );
        assert_eq!(la, lb, "{at}: the same lines at the same steps");
        assert!(
            sections_of(&mut a) == sections_of(&mut b),
            "{at}: every section the interpreted poll's"
        );
        let w = a.mcu_wait_stats();
        assert!(
            w.entered > 0 && w.steps > K / 2,
            "{at}: the MCU virtual over the poll ({w:?})"
        );
        // agent 1 beside the virtual MCU runs ahead while the die erases, up to its edge (without run-ahead, one run a
        // step while the die is out of its array)
        if dsp.is_some() {
            assert!(
                w.joint * 8 < w.steps,
                "{at}: agent 1 ran ahead beside the virtual MCU: {} run(s) over {} step(s)",
                w.joint,
                w.steps
            );
        }
    }
}

/// A waiting loop whose pass crosses from ARM into Thumb, ended by batches at each step of its pass: set in the Thumb
/// part, the MCU refills its pipeline as the Thumb state fetches, and every section matches the waiting loop off. Fails
/// without the fetch mask's bit 1 set in the Thumb state: the third `nop` runs twice and the `bx` not at all.
#[test]
fn a_waiting_loop_across_both_execution_states_is_set_as_its_state_fetches() {
    let bf = facts(BOARD);
    let make = |wait: bool| {
        let mut n = running_mcu(&bf, None);
        let b = n.fab().pdram_base() + 0x1000;
        // ldr r1, =A; ldr r2, =T|1; A: nop; bx r2; T: nop; nop; nop; bx r1; (pad); A; T|1
        let prog = words(&[
            0xE59F_1018,
            0xE59F_2018,
            0xE1A0_0000,
            0xE12F_FF12,
            0x46C0_46C0,
            0x46C0_4708,
            0,
            0,
            b + 8,
            b + 17,
        ]);
        lay(&mut n, b, &prog);
        reset_cpu(&mut n, b);
        n.set_mcu_wait(wait);
        n
    };
    let (mut a, mut b) = (make(true), make(false));
    // batches of 1,000 to 1,011 steps: the virtual MCU set at every step of its six-step pass
    for k in 1_000..1_012 {
        interleaved_steps(&mut a, k);
        interleaved_steps(&mut b, k);
        assert_eq!(a.clock(), b.clock());
        assert!(
            sections_of(&mut a) == sections_of(&mut b),
            "after a batch of {k}: every section the interpreted loop's"
        );
    }
    // the MCU virtual in each batch: entered, or parked at a batch's end and resumed at the next one's start
    let w = a.mcu_wait_stats();
    assert!(
        w.entered + w.resumed > 6 && w.steps > 6_000,
        "the MCU virtual in the loop ({w:?})"
    );
}

/// [`long_loop`]: its data's offset from its base, and how many words of it a pass reads, every second one.
const LONG_DATA: u32 = 0x800;
const LONG_READS: u32 = 59;
/// The steps of its pass, and the instructions between its call's target and its return.
const LONG_STEPS: u64 = 186;
const LONG_BODY: u32 = 177;

/// A waiting loop with a long way round, laid at the MCU address `b`: a two-instruction loop calls straight code that
/// reads 59 words, runs an inner loop of three rounds, then `mid`, and returns. A pass is 186 steps over 243 words
/// (184 of code, 59 of data) in 60 stretches of memory. Its head is `b + 8`. `r0` holds the data's address, `r4` that
/// of a register of the DSP's interface, which is no quiet port.
fn long_loop(b: u32, mid: [u32; 4]) -> Vec<u8> {
    const NOP: u32 = 0xE1A0_0000;
    // ldr r0, =data; ldr r4, =DSPMIF + 4; head: bl sub; b head; (pad)
    let mut p = vec![0xE59F_02E0, 0xE59F_42E0, 0xEB00_0002, 0xEAFF_FFFD, 0, 0];
    // sub: ldr r1, [r0, #8 * k] for each word
    p.extend((0..LONG_READS).map(|k| 0xE590_1000 | (8 * k)));
    // mov r6, #3; in: nop; subs r6, r6, #1; bne in
    p.extend([0xE3A0_6003, NOP, 0xE256_6001, 0x1AFF_FFFC]);
    p.extend(mid);
    p.resize(6 + LONG_BODY as usize, NOP);
    // bx lr; (pad); the literals
    p.extend([0xE12F_FF1E, 0, 0, b + LONG_DATA, DSPMIF + 4]);
    words(&p)
}

/// A node whose MCU stands at the start of [`long_loop`], its data zero, and the loop's base.
fn long_loop_mcu(bf: &BoardFacts, dsp: Option<&[u8]>, mid: [u32; 4], wait: bool) -> (UppNode, u32) {
    let mut n = running_mcu(bf, dsp);
    let b = n.fab().pdram_base() + 0x1000;
    lay(&mut n, b, &long_loop(b, mid));
    lay(&mut n, b + LONG_DATA, &vec![0; 8 * LONG_READS as usize]);
    reset_cpu(&mut n, b);
    n.set_mcu_wait(wait);
    (n, b)
}

/// A waiting loop with a long way round (the 1100's while it rings: 150 to 230 steps, through calls, over some 200
/// words of code and 40 of data) is passed over whole, also when it changes a word and puts it back. One that counts
/// in memory, or that reads a device, is never confirmed. Every section matches the waiting loop off, with agent 1
/// spinning or at its `IDLE`.
#[test]
fn a_waiting_loop_with_a_long_way_round_passes_and_one_with_an_effect_does_not() {
    const K: u64 = 60_000;
    const NOP: u32 = 0xE1A0_0000;
    // mov r3, #0
    const CLEAR: u32 = 0xE3A0_3000;
    type Holds = fn(&McuWaitStats) -> bool;
    let passes: Holds = |w| w.entered > 0 && w.steps > K / 2;
    let cases: [(&str, [u32; 4], Holds); 4] = [
        ("a loop that only reads", [NOP; 4], passes),
        // str r0, [r0]; mov r3, #0; str r3, [r0]
        ("a word put back", [0xE580_0000, CLEAR, 0xE580_3000, NOP], passes),
        // ldr r3, [r0]; add r3, r3, #1; str r3, [r0]; mov r3, #0
        (
            "a count in memory",
            [0xE590_3000, 0xE283_3001, 0xE580_3000, CLEAR],
            |w| w.compared > 0 && w.confirmed == 0 && w.steps == 0,
        ),
        // ldrh r3, [r4]; mov r3, #0
        ("a device read", [0xE1D4_30B0, CLEAR, NOP, NOP], |w| {
            w.fouled > 0 && w.confirmed == 0 && w.steps == 0
        }),
    ];
    let bf = facts(BOARD);
    let mut spin = vec![0x6A, 0xFF, 0xFF, 0x04];
    ins(&mut spin, "0100101E 0LLLLLLL", &[(b'L', 0x80 - 2)], None);
    for (what, mid, holds) in cases {
        for dsp in [Some(&spin[..]), None] {
            let at = if dsp.is_some() {
                "the DSP spinning"
            } else {
                "the DSP at its IDLE"
            };
            let (mut a, base) = long_loop_mcu(&bf, dsp, mid, true);
            let (mut b, _) = long_loop_mcu(&bf, dsp, mid, false);
            for n in [&mut a, &mut b] {
                gated_steps(n, 2);
                assert_eq!(n.cpu().exec_pc(), base + 8, "{what}, {at}: at its head");
                gated_steps(n, LONG_STEPS);
                assert_eq!(n.cpu().exec_pc(), base + 8, "{what}, {at}: there again a pass on");
            }
            let (_, la) = interleaved_lines(&mut a, K);
            let (_, lb) = interleaved_lines(&mut b, K);
            assert_eq!(a.clock(), b.clock(), "{what}, {at}");
            assert_eq!(la, lb, "{what}, {at}: the same lines at the same steps");
            assert!(
                sections_of(&mut a) == sections_of(&mut b),
                "{what}, {at}: every section the interpreted loop's"
            );
            let w = a.mcu_wait_stats();
            assert!(holds(&w), "{what}, {at}: {w:?}");
        }
    }
}

/// A recording goes on past 128 steps only where the loop has shown that it may wait. One whose core comes back to the
/// head in the same state gets the long look and is passed over; one that counts in a register comes back in another
/// state each time and never gets it. Where a long loop was confirmed, the next look is long at once: the loop that
/// changes a word is recorded again in each batch, and hardly a step more is run for it.
#[test]
fn a_long_look_is_for_a_loop_that_comes_back_in_the_same_state() {
    const K: u64 = 15 * 4096;
    const NOP: u32 = 0xE1A0_0000;
    let bf = facts(BOARD);
    let run = |mid: [u32; 4]| {
        let (mut n, _) = long_loop_mcu(&bf, None, mid, true);
        cut_steps(&mut n, K, 4096, |_, _| {});
        n.mcu_wait_stats()
    };
    let w = run([NOP; 4]);
    assert!(w.long > 0 && w.steps > K * 9 / 10, "a wait: {w:?}");
    // add r5, r5, #1
    let w = run([0xE285_5001, NOP, NOP, NOP]);
    assert!(
        w.recorded > 4 && w.long == 0 && w.steps == 0,
        "a count in a register: {w:?}"
    );
    // str r0, [r0]; mov r3, #0; str r3, [r0]
    let w = run([0xE580_0000, 0xE3A0_3000, 0xE580_3000, NOP]);
    assert!(
        w.long >= 14 && w.steps > K * 8 / 10,
        "a word put back, recorded in each batch: {w:?}"
    );
}

/// The memory a long waiting loop depends on is watched to its last word: one it reads, runs or only fetches, changed
/// between two batches, drops the parked record, and every section matches the waiting loop off. Fails if a stretch is
/// left out.
#[test]
fn a_long_waiting_loop_ends_at_a_change_anywhere_in_its_memory() {
    const K: u64 = 20_000;
    let bf = facts(BOARD);
    let sub = |k: u32| 24 + 4 * k;
    let changes = [
        ("the first word it reads", LONG_DATA, 7),
        ("one amid them", LONG_DATA + 8 * (LONG_READS / 2), 7),
        ("the last", LONG_DATA + 8 * (LONG_READS - 1), 7),
        // add r5, r5, #1
        ("an instruction amid its code", sub(100), 0xE285_5001),
        ("the one before its return", sub(LONG_BODY - 1), 0xE285_5001),
        ("a word past its return, only fetched", sub(LONG_BODY + 2), 7),
    ];
    for (what, off, v) in changes {
        let (mut a, base) = long_loop_mcu(&bf, None, [0xE1A0_0000; 4], true);
        let (mut b, _) = long_loop_mcu(&bf, None, [0xE1A0_0000; 4], false);
        interleaved_steps(&mut a, K);
        interleaved_steps(&mut b, K);
        let w0 = a.mcu_wait_stats();
        assert_eq!(
            w0.parked,
            w0.resumed + w0.dropped + 1,
            "{what}: a record parked at the change ({w0:?})"
        );
        for n in [&mut a, &mut b] {
            n.fab_mut().write(By::Runner(0), 4, base + off, v);
            interleaved_steps(n, 1);
        }
        let w = a.mcu_wait_stats();
        assert_eq!(w.dropped, w0.dropped + 1, "{what}: the record dropped ({w:?})");
        interleaved_steps(&mut a, K);
        interleaved_steps(&mut b, K);
        assert_eq!(a.clock(), b.clock(), "{what}");
        assert!(
            sections_of(&mut a) == sections_of(&mut b),
            "{what}: every section the interpreted loop's"
        );
    }
}

/// The busy die's poll of `the_mcu_s_poll_of_the_busy_die_passes_whole`, the erase ending 90,000 steps on, with agent
/// 1 at its `IDLE` or spinning (`spin`): the node and the program's base.
fn polling_mcu(bf: &BoardFacts, spin: Option<&[u8]>, timed: &UppOptions) -> (UppNode, u32) {
    let mut n = running_mcu_with(bf, spin, timed);
    let status = die_erasing(&mut n);
    let now = n.fab().ctx().now;
    n.fab_mut().devs_mut().nor_mut().nor.busy_until = now + 90_000;
    let b = n.fab().pdram_base() + 0x1000;
    let prog = words(&[
        0xE59F_0020,
        0xE59F_3020,
        0xE1D0_10B0,
        0xE150_2EBE,
        0xE111_0002,
        0x1A00_0002,
        0xE1D3_20B0,
        0xE312_0080,
        0x0AFF_FFF8,
        0xEAFF_FFFE,
        CTSI + 0x100,
        status,
    ]);
    lay(&mut n, b, &prog);
    reset_cpu(&mut n, b);
    (n, b)
}

/// `k` steps of `n` with a general step every `cut` steps between batches (as the machine's network pump cuts them,
/// every 4,096 steps), `between` run at each cut; every line kept with its step.
fn cut_steps(n: &mut UppNode, k: u64, cut: u64, mut between: impl FnMut(&mut UppNode, u64)) -> Vec<String> {
    let to = n.clock().steps + k;
    let mut lines = Vec::new();
    let mut i = 0;
    while n.clock().steps < to {
        let edge = ((n.clock().steps / cut) + 1) * cut;
        while n.clock().steps < edge.min(to) {
            let p = n.run_plain(AgentId(0), edge.min(to), &[]);
            assert!(!p.tail && p.halt.is_none(), "{p:?}");
            if p.steps == 0 {
                gated_steps(n, 1);
            }
            let mut l = Vec::new();
            n.take_diags(&mut l);
            lines.extend(l.iter().map(|e| format!("{e:?}")));
        }
        if n.clock().steps < to {
            gated_steps(n, 1);
            between(n, i);
            i += 1;
        }
    }
    lines
}

/// A confirmed loop parks across the machine's general steps (one every 4,096): each batch's end parks it with the MCU
/// set and the next batch's start resumes it without recording it again, every section and line matching the waiting
/// loop off. A write to the loop's code between batches drops the parked record. Fails without the resume's check of
/// its world.
#[test]
fn the_mcu_s_parked_loop_goes_virtual_again_across_the_machine_s_steps() {
    const K: u64 = 80_000;
    let bf = facts(BOARD);
    let mut spin = vec![0x6A, 0xFF, 0xFF, 0x04];
    ins(&mut spin, "0100101E 0LLLLLLL", &[(b'L', 0x80 - 2)], None);
    let timed = UppOptions {
        nor_instant: false,
        ..lle_options()
    };
    for dsp in [Some(&spin[..]), None] {
        let at = if dsp.is_some() {
            "the DSP spinning"
        } else {
            "the DSP at its IDLE"
        };
        // the loop unbroken: parked and resumed at every cut
        let make = |wait: bool| {
            let (mut n, b) = polling_mcu(&bf, dsp, &timed);
            n.set_mcu_wait(wait);
            (n, b)
        };
        let ((mut a, _), (mut b, _)) = (make(true), make(false));
        let la = cut_steps(&mut a, K, 4096, |_, _| {});
        let lb = cut_steps(&mut b, K, 4096, |_, _| {});
        assert_eq!(a.clock(), b.clock(), "{at}");
        assert_eq!(la, lb, "{at}: the same lines at the same steps");
        assert!(
            sections_of(&mut a) == sections_of(&mut b),
            "{at}: every section the interpreted poll's"
        );
        let w = a.mcu_wait_stats();
        assert!(
            w.resumed > 8 && w.resumed * 2 > w.parked,
            "{at}: the parked loop virtual again at the batches' starts ({w:?})"
        );
        // its code written between two batches: the loop's `beq` to its head a `b` to its exit
        let rewrite = |n: &mut UppNode, base: u32, i: u64| {
            if i == 6 {
                n.fab_mut().write(By::Runner(0), 4, base + 32, 0xEAFF_FFFF);
            }
        };
        let ((mut a, ba), (mut b, bb)) = (make(true), make(false));
        let la = cut_steps(&mut a, K, 4096, |n, i| rewrite(n, ba, i));
        let lb = cut_steps(&mut b, K, 4096, |n, i| rewrite(n, bb, i));
        assert_eq!(a.clock(), b.clock(), "{at}");
        assert_eq!(la, lb, "{at}, the code rewritten: the same lines at the same steps");
        assert!(
            sections_of(&mut a) == sections_of(&mut b),
            "{at}, the code rewritten: every section the interpreted poll's"
        );
        let w = a.mcu_wait_stats();
        assert!(w.dropped > 0, "{at}: the parked record dropped at the rewrite ({w:?})");
        assert_eq!(
            a.cpu().exec_pc(),
            ba + 36,
            "{at}: the MCU at the loop's exit, the new code's"
        );
    }
}

/// A parked loop whose pass changes the execution state: the general step between batches may leave an ARM fetch mask,
/// and resumed in the Thumb part the MCU refills its pipeline as the Thumb state fetches; every section matches the
/// waiting loop off. Fails without the fetch mask's bit 1 set in the Thumb state.
#[test]
fn a_parked_loop_across_both_execution_states_fetches_as_its_state_does() {
    const K: u64 = 60_000;
    let bf = facts(BOARD);
    let make = |wait: bool| {
        let mut n = running_mcu(&bf, None);
        let b = n.fab().pdram_base() + 0x1000;
        // ldr r1, =A; ldr r2, =H|1; bx r2; H: nop; nop; nop; bx r1; A: nop; bx r2; (pad); A; H|1
        let prog = words(&[
            0xE59F_1018,
            0xE59F_2018,
            0xE12F_FF12,
            0x46C0_46C0,
            0x46C0_4708,
            0xE1A0_0000,
            0xE12F_FF12,
            0,
            b + 20,
            b + 13,
        ]);
        lay(&mut n, b, &prog);
        reset_cpu(&mut n, b);
        n.set_mcu_wait(wait);
        n
    };
    let (mut a, mut b) = (make(true), make(false));
    let la = cut_steps(&mut a, K, 4096, |_, _| {});
    let lb = cut_steps(&mut b, K, 4096, |_, _| {});
    assert_eq!(a.clock(), b.clock());
    assert_eq!(la, lb, "the same lines at the same steps");
    assert!(
        sections_of(&mut a) == sections_of(&mut b),
        "every section the interpreted loop's"
    );
    let w = a.mcu_wait_stats();
    assert!(
        w.resumed > 4,
        "the parked loop virtual again at the batches' starts ({w:?})"
    );
}

/// The MCU translator turned on (checking or running) while the busy die's poll is parked: the poll goes virtual again,
/// and after the erase the translator runs the storing loop that follows, its checks pending across batch ends. Every
/// section and line matches the waiting loop and the translator off, and no check differs.
#[cfg(feature = "xlat-native")]
#[test]
fn a_parked_loop_then_the_mcu_translator_holds_the_machine_s_steps() {
    use ngfxe_node_upp::mcu_xlat::{McuXlatMode, McuXlatSetup};
    const K: u64 = 140_000;
    let bf = facts(BOARD);
    let timed = UppOptions {
        nor_instant: false,
        ..lle_options()
    };
    let make = |wait: bool| {
        let mut n = running_mcu_with(&bf, None, &timed);
        let status = die_erasing(&mut n);
        let now = n.fab().ctx().now;
        n.fab_mut().devs_mut().nor_mut().nor.busy_until = now + 90_000;
        let b = n.fab().pdram_base() + 0x1000;
        // the poll (`polling_mcu`'s) exiting by `b 0x34` to a loop storing r4 = 0x400 down to 1 at b + 0x2000 (a
        // separate page), then `b .`
        let prog = words(&[
            0xE59F_0020,
            0xE59F_3020,
            0xE1D0_10B0,
            0xE150_2EBE,
            0xE111_0002,
            0x1A00_0002,
            0xE1D3_20B0,
            0xE312_0080,
            0x0AFF_FFF8,
            0xEA00_0002,
            CTSI + 0x100,
            status,
            b + 0x2000,
            0xE3A0_4B01,
            0xE51F_5010,
            0xE585_4000,
            0xE254_4001,
            0x1AFF_FFFC,
            0xEAFF_FFFE,
        ]);
        lay(&mut n, b, &prog);
        reset_cpu(&mut n, b);
        n.set_mcu_wait(wait);
        // the translator off until the switch (a native build starts with it on), so the reference interprets
        // throughout
        n.set_mcu_xlat(McuXlatMode::Off).unwrap();
        (n, b)
    };
    for mode in [McuXlatMode::Check, McuXlatMode::On] {
        let ((mut a, ba), (mut b, _)) = (make(true), make(false));
        let mut at_switch = None;
        let la = cut_steps(&mut a, K, 4096, |n, i| {
            if i == 4 {
                let w = n.mcu_wait_stats();
                assert_eq!(
                    w.parked,
                    w.resumed + w.dropped + 1,
                    "{mode:?}: a record parked at the switch ({w:?})"
                );
                let setup = McuXlatSetup {
                    hot: 1,
                    here: true,
                    ..McuXlatSetup::default()
                };
                n.set_mcu_xlat_with(mode, setup).unwrap();
                at_switch = Some(w);
            }
        });
        let lb = cut_steps(&mut b, K, 4096, |_, _| {});
        assert_eq!(a.clock(), b.clock(), "{mode:?}");
        assert_eq!(la, lb, "{mode:?}: the same lines at the same steps");
        assert!(
            sections_of(&mut a) == sections_of(&mut b),
            "{mode:?}: every section the interpreted machine's"
        );
        assert_eq!(
            a.cpu().exec_pc(),
            ba + 0x48,
            "{mode:?}: the MCU past the stores, at its `b .`"
        );
        let (w, w0) = (a.mcu_wait_stats(), at_switch.unwrap());
        assert!(
            w.resumed > w0.resumed,
            "{mode:?}: the parked loop virtual again after the switch ({w:?})"
        );
        if mode == McuXlatMode::Check {
            let (runs, differ, _) = a.mcu_xlat_checks().unwrap();
            assert!(
                runs > 0 && differ == 0,
                "{mode:?}: {runs} run(s) checked, {differ} differ"
            );
        }
    }
}

/// A waiting loop that writes two places with other code between them leaves that code's translated blocks alone: 40
/// times over, the loop waits (it changes a word below the code and one above it and puts both back), then the code
/// between runs, from the blocks made in the first rounds. An instruction of the code rewritten between two rounds
/// drops its block each time, and the new one runs. Every section matches the interpreter's with the waiting loop off.
/// Fails if the loop's writes are told as one range, from the first place to the last.
#[cfg(all(feature = "xlat-native", not(target_arch = "wasm32")))]
#[test]
fn a_waiting_loop_s_writes_leave_the_code_between_them_translated() {
    use ngfxe_emu_core::DebugPort as _;
    use ngfxe_node_upp::mcu_xlat::{McuXlatMode, McuXlatSetup};
    const ROUNDS: u32 = 40;
    // the first instruction of `work`: add r6, r6, r5; add r6, r6, #1
    const WORK: [u32; 2] = [0xE086_6005, 0xE286_6001];
    let bf = facts(BOARD);
    for rewritten in [false, true] {
        let what = if rewritten {
            "the code rewritten"
        } else {
            "the code left alone"
        };
        let make = |fast: bool| {
            let mut n = running_mcu(&bf, None);
            let b = n.fab().pdram_base() + 0x3000;
            let (below, above, flag) = (b - 0x1000, b + 0x2000, b + 0x3000);
            let prog = [
                // ldr r0, =below; ldr r1, =above; ldr r2, =flag
                0xE59F_0040,
                0xE59F_1040,
                0xE59F_2040,
                // wait: str r0, [r0]; str r0, [r1]; mov r3, #0; str r3, [r0]; str r3, [r1]
                0xE580_0000,
                0xE581_0000,
                0xE3A0_3000,
                0xE580_3000,
                0xE581_3000,
                // ldr r4, [r2]; cmp r4, #0; beq wait; str r3, [r2]; mov r5, #64
                0xE592_4000,
                0xE354_0000,
                0x0AFF_FFF7,
                0xE582_3000,
                0xE3A0_5040,
                // work: add r6, r6, r5; mov r6, r6, ror #1; subs r5, r5, #1; bne work; b wait
                WORK[0],
                0xE1A0_60E6,
                0xE255_5001,
                0x1AFF_FFFB,
                0xEAFF_FFF0,
                below,
                above,
                flag,
            ];
            lay(&mut n, b, &words(&prog));
            for at in [below, above, flag] {
                lay(&mut n, at, &[0; 4]);
            }
            reset_cpu(&mut n, b);
            n.set_mcu_wait(fast);
            if fast {
                let setup = McuXlatSetup {
                    hot: 2,
                    here: true,
                    ..McuXlatSetup::default()
                };
                n.set_mcu_xlat_with(McuXlatMode::On, setup).unwrap();
            } else {
                n.set_mcu_xlat(McuXlatMode::Off).unwrap();
            }
            (n, b)
        };
        let dropped = |n: &UppNode| -> u64 {
            let r = n.mcu_xlat_report().unwrap();
            let i = r.find(" dropped (").unwrap();
            r[..i].rsplit(' ').next().unwrap().parse().unwrap()
        };
        let ((mut a, base), (mut b, _)) = (make(true), make(false));
        let mut before = (0, 0, 0);
        for i in 0..ROUNDS {
            for n in [&mut a, &mut b] {
                if rewritten {
                    let v = WORK[(i % 2) as usize];
                    n.fab_mut().write(By::Runner(0), 4, base + 0x34, v);
                }
                n.fab_mut().write(By::Runner(0), 4, base + 0x3000, 1);
                interleaved_steps(n, 1_500);
            }
            if i == 9 {
                let w = a.mcu_wait_stats();
                before = (dropped(&a), w.changed, w.steps);
            }
        }
        assert_eq!(a.clock(), b.clock(), "{what}");
        assert!(
            sections_of(&mut a) == sections_of(&mut b),
            "{what}: every section the interpreter's"
        );
        assert!(a.cpu().reg(6).is_some_and(|r| r != 0), "{what}: the code between ran");
        let (d, w) = (dropped(&a) - before.0, a.mcu_wait_stats());
        assert!(
            w.changed >= before.1 + 30 && w.steps > before.2 + 30 * 500,
            "{what}: the loop passed over in every round ({w:?})"
        );
        if rewritten {
            assert!(d >= 30, "{what}: {d} block(s) dropped in 30 rounds");
        } else {
            assert_eq!(d, 0, "{what}: block(s) dropped: {}", a.mcu_xlat_report().unwrap());
        }
    }
}
