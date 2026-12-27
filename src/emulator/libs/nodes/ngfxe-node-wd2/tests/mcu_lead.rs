// SPDX-License-Identifier: MPL-2.0

//! The MCU ahead of the DSP and the devices (`ngfxe_node_wd2`'s `lead`) against the machine's own steps, on programs made
//! here ([`support::two`]): each of what the MCU would have seen of a step before it ends the lead or sets the MCU back,
//! and every section's bytes are the same at each of several points.

mod support;

use support::asm::Asm;
use support::mcu::{self, CLIENTS, COUNTS, DIE2, Program, SPARE};
use support::two::{self, *};

use ngfxe_card::{Image, SECTOR, SECTORS_32_MB};
use ngfxe_emu_core::PhoneIo;
use ngfxe_emu_instruments::polldet::{DEFAULT_K, SLOTS};
use ngfxe_ip_upp::coder;
use ngfxe_ip_wd2::sysicv::{IRQ_BASE, reg};
use ngfxe_ip_wd2::systimer::{self, COUNT, MODE, PERIOD, RELOAD, STATE, STRIDE};
use ngfxe_ip_wd2::{mmc, sdma, sysctl};
use ngfxe_node_wd2::dsp_views::{SDRAM_WINDOW, SDRAM_WINDOW_AT};
use ngfxe_node_wd2::levers::{self, DSP_BATCH, MCU_LEAD, MCU_LEAD_BACK, MCU_LEAD_BLOCKS, MCU_STRETCH, QUIET_PORTS};
use ngfxe_node_wd2::map::{MMC_BASE, SDMA_BASE};
use ngfxe_node_wd2::{LeadStats, Wd2Node, rom, wiring};

const POINTS: [u64; 4] = [2_001, 33_331, 80_003, 200_009];

/// A halfword of the SDRAM the MCU writes and the DSP reads, as the DSP's word and the MCU's address; another the DSP
/// writes and the MCU reads, in another page.
const TO_DSP: (u32, u32) = sdram(0x1010);
const TO_MCU: (u32, u32) = sdram(0x3010);

const fn sdram(at: u32) -> (u32, u32) {
    ((SDRAM_WINDOW + at) / 2, 0x0A00_0000 + SDRAM_WINDOW_AT + at)
}

/// The node of `make` step by step, against the MCU in leads, set back in every one, that with the node's other switches,
/// and that with one quiet port alone, the same at each of `points`; the first two's counts and the second node. Then with
/// the DSP's code in blocks, the MCU set back in every lead and not.
fn same(make: &dyn Fn() -> Wd2Node, points: &[u64]) -> ([LeadStats; 2], Wd2Node) {
    let all = [MCU_LEAD_BACK, MCU_LEAD, MCU_STRETCH, DSP_BATCH, QUIET_PORTS];
    // a row's name leaves the switch of all of them out
    let one = [MCU_LEAD_BACK, MCU_LEAD, "quiet-ports.rx-fifo"];
    let [a, b, c, d] = two::same(make, [&[MCU_LEAD], &all[..2], &all, &one], points);
    let [s @ .., x, y] = [a.lead_stats(), b.lead_stats(), c.lead_stats(), d.lead_stats()];
    assert!(
        s[0].leads > 100 && [s[1], x, y].iter().all(|s| s.back[6] > 100),
        "{s:?} {x:?} {y:?}"
    );
    let blocks = [MCU_LEAD_BACK, MCU_LEAD, DSP_BATCH, QUIET_PORTS, BLOCKS];
    for n in two::same(&|| stacked(make(), CODE), [&blocks[1..], &blocks], points) {
        // most instructions of a DSP that waits for its frames are `NOP`s the core passes as time
        let (instrs, all, made) = ran(&n);
        assert!(
            made > 1 && instrs > all / 200,
            "{instrs} of {all} instructions in {made} blocks: {:?}\n{}",
            n.lead_stats(),
            n.dsp_xlat_report().unwrap()
        );
    }
    (s, b)
}

/// The MCU at the memory it shares with the DSP, its ports' and the interrupts' blocks beside: every access finds what
/// the steps before it leave there.
#[test]
fn an_access_of_the_shared_memory_waits_for_the_steps_before_it() {
    let p = dsp();
    for turns in [3, 41, 170] {
        let ([on, _], n) = same(&|| build(&mcu(turns), &p), &POINTS);
        assert!(on.accesses > 100 && on.steps > 20_000, "{turns}: {on:?}");
        assert!(own(&n, 0x3000) > 50 && own(&n, 0x3008) != 0, "{turns}");
    }
}

/// The MCU's rounds of a count, then a word of the SDRAM the DSP writes and one for it, neither by an access of the full
/// path; and what `last` adds at each turn's end.
fn at_the_sdram(last: impl FnOnce(&mut Asm)) -> Vec<u32> {
    let mut m = Asm::default();
    release(&mut m);
    m.lit(2, 0x0A00_1000)
        .lit(4, TO_DSP.1)
        .lit(11, TO_MCU.1)
        .label("turn")
        .op(0xE3A0_3000 | 23) // MOV r3, #23
        .label("round")
        .op(0xE592_6000) // LDR r6, [r2]
        .op(0xE286_6001) // ADD r6, r6, #1
        .op(0xE582_6000) // STR r6, [r2]
        .op(0xE253_3001) // SUBS r3, r3, #1
        .b(0x1A, "round")
        .op(0xE1DB_A0B0) // LDRH r10, [r11]
        .op(0xE088_800A) // ADD r8, r8, r10
        .op(0xE582_8008) // STR r8, [r2, #8]
        .op(0xE285_5001) // ADD r5, r5, #1
        .op(0xE1C4_50B0); // STRH r5, [r4]
    last(&mut m);
    m.b(0xEA, "turn");
    m.done()
}

/// The DSP's work with a read of the MCU's word in the SDRAM, a write of its own there, a port's access in the bundle
/// before the read, each where asked.
fn uses_the_sdram(reads: bool, writes: bool, port: bool) -> Vec<u8> {
    let mut p = Vec::new();
    work(&mut p, 11);
    add_one(&mut p, 0x3000);
    if port {
        port16(&mut p, CTSI_DSPIMCR5, 1);
    }
    if reads {
        copy(&mut p, TO_DSP.0, 0x3008);
    }
    work(&mut p, 17);
    if writes {
        add_one(&mut p, TO_MCU.0);
    }
    add_one(&mut p, 0x3001);
    p.extend_from_slice(&far(CODE));
    p
}

/// The two at the SDRAM, which the MCU reaches with no access of the full path: a word the MCU wrote waits for the MCU
/// before the DSP reads it, and so does every write of the DSP's. A port's access in the bundle before is made once.
#[test]
fn the_dsp_s_accesses_of_the_sdram_wait_for_the_mcu() {
    let code = at_the_sdram(|_| {});
    for (reads, writes, port) in [
        (true, false, false),
        (true, false, true),
        (false, true, false),
        (true, true, true),
    ] {
        let p = uses_the_sdram(reads, writes, port);
        let ([on, _], n) = same(&|| build(&code, &p), &POINTS);
        let [.., read, write, _] = on.back;
        assert!((read > 100) == reads && (write > 100) == writes, "{on:?}");
        assert!(own(&n, 0x3000) > 50 && (own(&n, 0x3008) != 0) == reads);
    }
}

/// An instruction's two accesses of the full path: two registers of Timer0's read, two words of the shared memory written.
fn two_reads(m: &mut Asm) {
    m.lit(12, systimer::BASE).op(0xE89C_0440); // LDMIA r12, {r6, r10}
}
fn two_writes(m: &mut Asm) {
    m.lit(9, SHARED_MCU + 0x10).op(0xE889_0440); // STMIA r9, {r6, r10}
}

/// One instruction with two accesses of the full path at a lead's end, where the first finds that the DSP read or wrote
/// the SDRAM in the lead: the second leaves the step the MCU is set back to.
#[test]
fn a_second_access_leaves_the_set_back_before_the_dsp_s() {
    for code in [at_the_sdram(two_reads), at_the_sdram(two_writes)] {
        for (reads, writes) in [(true, false), (false, true)] {
            let p = uses_the_sdram(reads, writes, false);
            let ([on, _], n) = same(&|| build(&code, &p), &POINTS);
            let [.., read, write, _] = on.back;
            assert!((read > 20) == reads && (write > 20) == writes, "{on:?}");
            assert!(on.accesses > 100 && own(&n, 0x3000) > 50, "{on:?}");
        }
    }
}

/// The DSP's own DMA at the SDRAM beside the MCU: a block it reads there waits for what the MCU wrote, and one it writes
/// there comes in its step.
#[test]
fn a_transfer_of_the_dsp_s_own_meets_the_sdram_in_its_step() {
    let mut m = Asm::default();
    release(&mut m);
    m.lit(2, 0x0A00_1000)
        .lit(4, TO_DSP.1)
        .lit(11, TO_MCU.1)
        .label("turn")
        .op(0xE1DB_A0B0) // LDRH r10, [r11]
        .op(0xE088_800A) // ADD r8, r8, r10
        .op(0xE582_8008) // STR r8, [r2, #8]
        .op(0xE285_5001) // ADD r5, r5, #1
        .op(0xE1C4_50B0) // STRH r5, [r4]
        .b(0xEA, "turn");
    let code = m.done();
    for (reads, writes) in [(true, false), (false, true), (true, true)] {
        let mut p = Vec::new();
        if reads {
            transfer(&mut p, 0, 40, 0x1000, TO_DSP.0, 0x0201);
        }
        if writes {
            transfer(&mut p, 1, 52, 0x1000, TO_MCU.0, 0x0241);
            add_one(&mut p, 0x9000);
        }
        work(&mut p, 60);
        add_one(&mut p, 0x3000);
        p.extend_from_slice(&far(CODE));
        let ([on, _], n) = same(&|| build(&code, &p), &POINTS);
        assert!(on.back[3] > 100, "a device's block: {on:?}");
        let dma = &n.fab().d.lle.as_deref().unwrap().dma;
        assert!(dma.n_done > 100 && dma.n_refused == 0, "{dma:?}");
        assert!(own(&n, 0x9000) != 0, "the words at the DSP");
        assert_eq!(n.fab().word(0x0A00_1008).unwrap() != 0, writes, "the words at the MCU");
    }
}

/// A device's interrupt while the MCU is ahead: it finds the MCU at the instruction the steps have it at, taken, polled or
/// waited for.
#[test]
fn an_interrupt_finds_the_mcu_where_the_steps_have_it() {
    let p = dsp();
    for how in [Meets::Taken, Meets::Polled, Meets::Waited] {
        for (period, turns) in [(4_001, 30), (1_607, 5)] {
            let ([on, _], n) = same(&|| build(&at_the_timer(period, turns, how), &p), &POINTS);
            // a core that waits leads nothing: its interrupt finds it by turns
            assert!(on.back[0] > 20 || how == Meets::Waited, "{how:?} {period}: {on:?}");
            let zeros = n.fab().d.timers.t[1].zeros;
            let met = n.fab().word(0x0A00_1020).unwrap();
            assert!(
                u64::from(met) + 2 >= zeros && met > 20,
                "{how:?} {period}: {met} of {zeros}"
            );
        }
    }
}

/// ... or that an interrupt came up in it: the interrupt is taken in its step ([`two_reads`]).
#[test]
fn a_second_access_leaves_the_set_back_at_the_interrupt() {
    let p = dsp();
    for (period, turns) in [(4_001, 30), (1_607, 60)] {
        for how in [Meets::Taken, Meets::Polled] {
            for code in [
                at_the_timer_and(period, turns, how, two_reads),
                at_the_timer_and(period, turns, how, |m| {
                    m.lit(4, SHARED_MCU + 0x10).op(0xE884_0440); // STMIA r4, {r6, r10}
                }),
            ] {
                let ([on, _], n) = same(&|| build(&code, &p), &POINTS);
                assert!(on.back[0] > 5 && on.accesses > 100, "{how:?} {period}: {on:?}");
                assert!(n.fab().word(0x0A00_1020).unwrap() > 20, "{how:?} {period}");
            }
        }
    }
}

/// An MCU that reads a controller's source, always empty, at `places` places in turn, `turns` rounds of a count and a look
/// at the DSP's count after each read; the poll detector's limit is `k` reads, its lines off (a line would end the stretch
/// by itself). The second node of [`same`].
fn reads_an_empty_source(places: usize, k: u32, turns: u32) -> Wd2Node {
    let mut m = Asm::default();
    release(&mut m);
    m.lit(2, 0x0A00_1000)
        .lit(9, SHARED_MCU)
        .lit(11, IRQ_BASE)
        .b(0xEA, "turn")
        .label("look")
        .op(0xE3A0_3000 | turns) // MOV r3, #turns
        .label("round")
        .op(0xE592_6000) // LDR r6, [r2]
        .op(0xE286_6001) // ADD r6, r6, #1
        .op(0xE582_6000) // STR r6, [r2]
        .op(0xE253_3001) // SUBS r3, r3, #1
        .b(0x1A, "round")
        .op(0xE1D9_A0B0) // LDRH r10, [r9]
        .op(0xE028_8AEA) // EOR r8, r8, r10, ROR #21
        .op(0xE088_800A) // ADD r8, r8, r10
        .op(0xE582_8008) // STR r8, [r2, #8]
        .op(0xE12F_FF1E) // BX lr
        .label("turn");
    for _ in 0..places {
        m.op(0xE59B_6000 | reg::SOURCE) // LDR r6, [r11, #SOURCE]
            .op(0xE087_7006) // ADD r7, r7, r6
            .b(0xEB, "look");
    }
    m.op(0xE582_7020) // STR r7, [r2, #0x20]
        .b(0xEA, "turn");
    let (code, p) = (m.done(), dsp());
    let make = || {
        let mut n = build(&code, &p);
        let detector = &mut n.fab_mut().obs.poll;
        (detector.k, detector.quiet) = (k, true);
        n
    };
    let ([on, _], n) = same(&make, &POINTS);
    assert!(on.accesses > 200 && on.back[0] + on.back[1] == 0, "{on:?}");
    assert_eq!(n.fab().word(0x0A00_1020), Some(0), "every read was empty");
    n
}

/// An empty source ends the lead as any other access does where the poll detector has to push a place out of its table for
/// it: the MCU's next look at the DSP's count finds it where the steps have it.
#[test]
fn an_empty_source_that_pushes_a_place_out_ends_the_lead() {
    for turns in [7, 40] {
        let n = reads_an_empty_source(SLOTS + 6, DEFAULT_K, turns);
        assert!(n.fab().obs.poll.n_evicted > 200, "{turns}");
    }
}

/// ... and where the read is the one that takes its place to the detector's limit, once at each place.
#[test]
fn an_empty_source_at_the_detector_s_limit_ends_the_lead() {
    let n = reads_an_empty_source(48, 5, 40);
    assert!(n.fab().obs.poll.n_d1 >= 48, "{}", n.fab().obs.poll.n_d1);
}

/// A source the MCU reads until it is there while another of the controller's holds the line: the line does not move with
/// the one it waits for.
#[test]
fn a_source_polled_beside_one_that_holds_the_line_is_met_in_its_step() {
    let p = dsp();
    for (period, turns) in [(4_001, 30), (1_607, 5)] {
        let make = || {
            let mut n = build(&at_the_timer(period, turns, Meets::Polled), &p);
            let icv = &mut n.fab_mut().d.icv;
            icv.raise(2, 27).unwrap();
            icv.enable[2] = 1 << 27;
            n
        };
        let ([on, _], n) = same(&make, &POINTS);
        assert!(on.back[0] < 5 && on.back[1] > 20, "{period}: {on:?}");
        assert!(
            n.fab().d.icv.line() && n.fab().word(0x0A00_1020).unwrap() > 20,
            "{period}"
        );
    }
}

/// The DSP's mail while the MCU is ahead: its interrupt finds the MCU at the instruction the steps have it at, taken,
/// polled or waited for, and a look at the ring's head finds what the steps before it posted. The DSP works `n` rounds
/// between two posts, the MCU `turns` between two looks.
fn the_mail_finds_the_mcu(n: u32, turns: u32) {
    for how in [Some(Meets::Taken), Some(Meets::Polled), Some(Meets::Waited), None] {
        let ([on, _], n) = same(&|| build(&at_the_mail(turns, how), &posts(n)), &POINTS);
        assert!(on.back[0] > 10 || how != Some(Meets::Taken), "{how:?} {turns}: {on:?}");
        assert!(on.accesses > 10 || how.is_some(), "{turns}: {on:?}");
        let posted = n.fab().d.lle.as_deref().unwrap().irq.n_d2m;
        let met = n.fab().word(0x0A00_1020).unwrap();
        assert!(met > 20 && posted > 20, "{how:?} {turns}: {met} of {posted}");
    }
}

/// The mail beside an MCU that looks often ([`the_mail_finds_the_mcu`]).
#[test]
fn the_dsp_s_mail_finds_the_mcu_where_the_steps_have_it() {
    the_mail_finds_the_mcu(30, 12);
}

/// The mail beside an MCU that looks seldom, posted more often ([`the_mail_finds_the_mcu`]).
#[test]
fn the_dsp_s_frequent_mail_finds_the_mcu_where_the_steps_have_it() {
    the_mail_finds_the_mcu(7, 60);
}

/// Beside a DSP that idles no lead starts, and the timer's interrupt finds the MCU as the steps do.
#[test]
fn beside_an_idle_dsp_no_lead_starts() {
    let p = idles();
    for how in [Meets::Never, Meets::Taken, Meets::Polled, Meets::Waited] {
        for (period, turns) in [(401, 30), (4_001, 5)] {
            let make = || build(&at_the_timer(period, turns, how), &p);
            let [a, b] = two::same(&make, [&[MCU_LEAD], &[MCU_LEAD_BACK, MCU_LEAD]], &POINTS);
            for n in [&a, &b] {
                let s = n.lead_stats();
                assert!(
                    s.leads > 0 && s.steps < 2_000,
                    "until the DSP idles: {how:?} {period}: {s:?}"
                );
                assert!(n.fab().d.timers.t[1].zeros > 20, "{how:?} {period}");
            }
        }
    }
}

/// A bundle that reads a port, then writes one, and one that writes the DSP's own word, then one the MCU can read: where
/// the DSP stops between the two, the first access is not made again.
#[test]
fn a_bundle_stopped_after_an_access_makes_it_once() {
    let mut p = Vec::new();
    put(&mut p, 0x12, 0x3010); // AR2
    put(&mut p, 0x13, 0x6700); // AR3
    let top = CODE + p.len() as u32;
    for _ in 0..12 {
        ins(
            &mut p,
            "11110111 MMMMMMMM KKKKKKKK KKKKKKKK",
            &[(b'M', PORT16), (b'K', 1)],
            Some(CTSI_DSPIMCR5),
        );
        add_one(&mut p, 0x3000);
        ins(&mut p, "1010DDDD MMMMMMMM", &[(b'M', ABS23)], Some(0x3000)); // MOV *(#0x3000), AC0
        let to = [
            (b'm', ngfxe_isa_c55x::operand::dual_indirect(2, 0)),
            (b'n', ngfxe_isa_c55x::operand::dual_indirect(3, 0)),
        ];
        ins(&mut p, "10000000 mmmmmmnn nnnn10ss", &to, None); // MOV AC0, *AR2, *AR3
    }
    p.extend_from_slice(&far(top));
    let ([_, back], n) = same(&|| build(&mcu(41), &p), &POINTS);
    assert!(back.replayed > 100, "{back:?}");
    assert!(own(&n, 0x3010) > 100);
}

/// A bundle that adds to the DSP's own word, then pushes onto a stack in the API RAM: where the DSP stops at the push,
/// the word is as it was, and is added to once.
#[test]
fn a_bundle_stopped_after_a_write_makes_it_once() {
    let mut p = Vec::new();
    put(&mut p, 0x12, 0x3010); // AR2
    let top = CODE + p.len() as u32;
    for _ in 0..12 {
        put(&mut p, 0x18, 0x6780); // SP
        work(&mut p, 2);
        add_and_push(&mut p);
        add_one(&mut p, 0x3000);
    }
    p.extend_from_slice(&far(top));
    let (_, n) = same(&|| build(&mcu(41), &p), &POINTS);
    let (beside, own_turns) = (own(&n, 0x3010), own(&n, 0x3000));
    assert!(own_turns > 100 && beside - own_turns <= 1, "{beside} in {own_turns}");
}

/// The MCU's calls into the on-chip ROM, counted once each however often its instructions run again.
#[test]
fn a_call_of_the_rom_is_counted_once() {
    let mut m = Asm::default();
    release(&mut m);
    m.lit(2, 0x0A00_1000)
        .lit(4, rom::span().unwrap().base + u32::from(rom::STATUS.off) + 1)
        .lit(11, SHARED_MCU)
        .label("turn")
        .op(0xE3A0_3000 | 23) // MOV r3, #23
        .label("round")
        .op(0xE592_6000) // LDR r6, [r2]
        .op(0xE286_6001) // ADD r6, r6, #1
        .op(0xE582_6000) // STR r6, [r2]
        .op(0xE253_3001) // SUBS r3, r3, #1
        .b(0x1A, "round")
        .op(0xE1A0_E00F) // MOV lr, pc
        .op(0xE12F_FF14) // BX r4
        .op(0xE088_8000) // ADD r8, r8, r0
        .op(0xE285_5001) // ADD r5, r5, #1
        .op(0xE582_5008) // STR r5, [r2, #8]
        .op(0xE1DB_A0B0) // LDRH r10, [r11]
        .b(0xEA, "turn");
    let code = m.done();
    let p = dsp();
    let (_, n) = same(&|| build(&code, &p), &POINTS);
    let turns = u64::from(n.fab().word(0x0A00_1008).unwrap());
    let k = rom::ENTRIES.iter().position(|e| *e == rom::STATUS).unwrap();
    let calls = n.fab().rom_calls[k];
    assert!(turns > 100 && calls - turns <= 1, "{calls} in {turns} turns");
}

/// A report of the DSP's, here of a write to a register that only reads: the machine has it after the step it comes in.
#[test]
fn a_report_of_the_dsp_s_comes_after_its_step() {
    let mut p = Vec::new();
    work(&mut p, 90);
    port16(&mut p, 0x8180 + coder::BEPR / 2, 1);
    add_one(&mut p, 0x3000);
    p.extend_from_slice(&far(CODE));
    let make = || build(&mcu(170), &p);
    let want = reports(&mut make(), 200_009);
    assert!(want.len() > 20, "{}", want.len());
    for more in [None, Some(MCU_LEAD_BACK)] {
        let mut n = make();
        for name in levers::ALL
            .into_iter()
            .filter(|&n| n != levers::DSP_XLAT)
            .chain([MCU_LEAD])
            .chain(more)
        {
            assert!(n.set_speed(name, true), "{name}");
        }
        assert_eq!(reports(&mut n, 200_009), want, "{more:?}");
        let s = n.lead_stats();
        assert!(s.steps > 20_000 && s.back[2] > 10, "{s:?}");
    }
}

/// A breakpoint before the MCU's store of a word the DSP reads, met every turn: the MCU stops there in the same steps with
/// the same registers, set back or not, and the DSP, which hands the word back to the MCU's sum, finds it as in the steps
/// though the lead begins at the store.
#[test]
fn a_breakpoint_in_a_lead_stops_the_mcu_as_in_the_steps() {
    let mut m = Asm::default();
    release(&mut m);
    m.lit(2, 0x0A00_1000)
        .lit(4, TO_DSP.1)
        .lit(11, TO_MCU.1)
        .label("turn")
        .op(0xE3A0_3000 | 23) // MOV r3, #23
        .label("round")
        .op(0xE592_6000) // LDR r6, [r2]
        .op(0xE286_6001) // ADD r6, r6, #1
        .op(0xE582_6000) // STR r6, [r2]
        .op(0xE253_3001) // SUBS r3, r3, #1
        .b(0x1A, "round")
        .op(0xE1DB_A0B0) // LDRH r10, [r11]
        .op(0xE088_800A) // ADD r8, r8, r10
        .op(0xE582_8008) // STR r8, [r2, #8]
        .op(0xE285_5001) // ADD r5, r5, #1
        .label("here")
        .op(0xE1C4_50B0) // STRH r5, [r4]
        .b(0xEA, "turn");
    let at = m.addr("here");
    let code = m.done();
    let mut p = Vec::new();
    work(&mut p, 11);
    copy(&mut p, TO_DSP.0, TO_MCU.0);
    add_one(&mut p, 0x3000);
    work(&mut p, 7);
    p.extend_from_slice(&far(CODE));
    let make = || {
        let mut n = build(&code, &p);
        assert!(n.break_at(at));
        n
    };
    let ([on, back], n) = same(&make, &POINTS);
    assert!(on.back[4] > 100 && back.back[6] > 100, "{on:?} {back:?}");
    assert!(n.fab().word(0x0A00_1008).unwrap() > 100_000);
    let want = breakpoints(&mut make(), 80_003, at);
    assert!(want.len() > 1_000, "{}", want.len());
    for more in [None, Some(MCU_LEAD_BACK)] {
        let mut n = make();
        for name in levers::ALL
            .into_iter()
            .filter(|&n| n != levers::DSP_XLAT)
            .chain([MCU_LEAD])
            .chain(more)
        {
            assert!(n.set_speed(name, true), "{name}");
        }
        assert!(breakpoints(&mut n, 80_003, at) == want, "{more:?}");
    }
}

/// The MCU's writes in a page its translated code hangs on, here beside the words of the table that maps it: they change
/// nothing there, so they end no lead.
#[test]
fn a_write_beside_a_table_of_the_code_s_ends_no_lead() {
    const AT: u32 = DIE2 + 0x1000;
    let mut p = Program::new(Vec::new());
    let table = p.pages(DIE2, 0, &[0, mcu::page(AT, mcu::ALL)]);
    let mut m = mcu::head(CLIENTS);
    let calls = |m: &mut Asm, name: &'static str| {
        m.op(0xE3A0_3000 | 200) // MOV r3, #200
            .label(name)
            .op(0xE1A0_E00F) // MOV lr, pc
            .op(0xE1A0_F005) // MOV pc, r5
            .op(0xE594_6000) // LDR r6, [r4]
            .op(0xE286_6001) // ADD r6, r6, #1
            .op(0xE584_6000) // STR r6, [r4]
            .op(0xE253_3001) // SUBS r3, r3, #1
            .b(0x1A, name);
    };
    m.lit(5, AT).lit(4, table + 0x800).lit(11, SHARED_MCU);
    calls(&mut m, "alone"); // the blocks are made beside a DSP that is held
    release(&mut m);
    m.label("turn");
    calls(&mut m, "beside");
    m.op(0xE1DB_A0B0).b(0xEA, "turn"); // LDRH r10, [r11]
    p.code = m.done();
    p.nor = vec![(AT, 0xE288_8001), (AT + 4, 0xE1A0_F00E)]; // ADD r8, r8, #1; MOV pc, lr
    p.dsp = dsp();
    let set = ["mcu-xlat.here", "mcu-xlat.hot-4", levers::MCU_XLAT, MCU_LEAD];
    let [n] = two::same(&|| p.build(), [&set], &POINTS);
    let (s, ran) = (n.lead_stats(), n.mcu_xlat_ran().unwrap());
    assert!(ran > 100 && s.leads > 100 && s.steps > 20_000, "{ran} {s:?}");
    assert_eq!(s.back[2], 0, "{s:?}");
    assert!(mcu::word(&n, table + 0x800) > 1_000);
}

/// The controller's source read at one place, now empty and now with Timer1's request: learnt beside a DSP that is held, it
/// is read inside the MCU's blocks there, and in a lead, which notes each read for itself, by the interpreter.
#[test]
fn a_source_read_in_a_lead_is_the_interpreter_s() {
    let mut m = mcu::head(CLIENTS);
    m.lit(11, IRQ_BASE).lit(12, systimer::BASE).lit(4, 0x0A00_1100);
    let reads = |m: &mut Asm, name: &'static str| {
        m.op(0xE3A0_3000 | 200) // MOV r3, #200
            .label(name)
            .op(0xE1A0_E00F) // MOV lr, pc
            .op(0xE1A0_F005) // MOV pc, r5
            .op(0xE253_3001) // SUBS r3, r3, #1
            .b(0x1A, name);
    };
    m.lit(5, mcu::DIE1 + 0x1000);
    reads(&mut m, "alone");
    release(&mut m);
    m.op(0xE3A0_9000) // MOV r9, #0
        .lit(1, 2_003)
        .op(0xE58C_1000 | (STRIDE + PERIOD))
        .op(0xE58C_1000 | (STRIDE + COUNT))
        .op(0xE3A0_1000 | RELOAD)
        .op(0xE58C_1000 | (STRIDE + MODE))
        .op(0xE3A0_1002) // Timer1's source, bit 1
        .op(0xE58B_1000 | reg::ENABLE)
        .label("turn");
    reads(&mut m, "beside");
    m.op(0xE58C_9000 | (STRIDE + STATE)) // STR r9, [r12, #STATE1]
        .op(0xE582_7020) // STR r7, [r2, #0x20]
        .b(0xEA, "turn");
    let mut p = Program::new(m.done());
    let load = [
        0xE59B_6000 | reg::SOURCE, // LDR r6, [r11, #SOURCE]
        0xE087_7006,               // ADD r7, r7, r6
        0xE594_6000,               // LDR r6, [r4]
        0xE286_6001,               // ADD r6, r6, #1
        0xE584_6000,               // STR r6, [r4]
        0xE1A0_F00E,               // MOV pc, lr
    ];
    p.nor = (0..)
        .step_by(4)
        .zip(load)
        .map(|(k, w)| (mcu::DIE1 + 0x1000 + k, w))
        .collect();
    p.dsp = dsp();
    let set = [
        MCU_LEAD_BACK,
        "mcu-xlat.here",
        "mcu-xlat.hot-4",
        levers::MCU_XLAT,
        MCU_LEAD,
        MCU_LEAD_BLOCKS,
    ];
    for n in two::same(&|| p.build(), [&set[1..], &set], &POINTS) {
        let (s, said) = (n.lead_stats(), n.mcu_xlat_report().unwrap());
        let [learnt, answered] =
            [" place(s) found to read an empty source", " of their "].map(|what| mcu::said_count(&said, what));
        let reads = u64::from(mcu::word(&n, 0x0A00_1100));
        assert!(s.leads > 100, "{s:?}");
        assert!(
            learnt == 1 && answered > 50 && reads > answered + 100,
            "{reads} {s:?}\n{said}"
        );
        assert!(mcu::word(&n, 0x0A00_1020) > 100, "requests met");
    }
}

/// The memory card's blocks, which the copy engine moves into the SDRAM by itself, while the MCU counts its looks at a
/// block's last word: it finds the block after as many as in the steps.
#[test]
fn a_card_s_block_comes_into_the_memory_in_its_step() {
    const BLOCK_AT: u32 = 0x0A00_2000;
    let mut m = Asm::default();
    release(&mut m);
    m.lit(2, 0x0A00_1000)
        .lit(9, 0)
        .lit(12, BLOCK_AT)
        .lit(4, SHARED_MCU)
        .lit(0, sysctl::BASE)
        .lit(1, 0x400) // the port's clock undivided
        .op(0xE580_1014) // STR r1, [r0, #CCR.SET]
        .lit(1, wiring::SDMA_MMC_REQUEST)
        .op(0xE580_1060) // STR r1, [r0, #MCR.OUTPUT]
        .lit(11, SDMA_BASE)
        .lit(10, MMC_BASE);
    for (reg, v) in [
        (sdma::reg::SRCP, MMC_BASE + mmc::DATA + sdma::VIEW_OFFSET),
        (sdma::reg::SRCI, 0),
        (sdma::reg::SRCS, 0x20),
        (sdma::reg::DSTI, 4),
        (sdma::reg::DSTS, 0x20),
        (sdma::reg::COUNT, SECTOR as u32 - 1),
    ] {
        m.lit(1, v).op(0xE58B_1000 | reg); // STR r1, [r11, #reg]
    }
    for (reg, v) in [
        (mmc::DATABLOCKSIZE, SECTOR as u32),
        (mmc::DATATIMEOUT, 0xFFFF),
        (mmc::RESPONSETIMEOUT, 0xFF),
    ] {
        m.lit(1, v).op(0xE58A_1000 | reg); // STR r1, [r10, #reg]
    }
    m.label("turn")
        .op(0xE58C_9000 | (SECTOR as u32 - 4)) // STR r9, [r12, #508]
        .op(0xE58B_C000 | sdma::reg::DSTP) // STR r12, [r11, #DSTP]
        .op(0xE3A0_1000 | sdma::START)
        .op(0xE58B_1000 | sdma::reg::COMMAND)
        .lit(1, 5 * SECTOR as u32)
        .op(0xE58A_1000 | mmc::ARGUMENT)
        .op(0xE3A0_1011) // MOV r1, #17: a block read
        .op(0xE58A_1000 | mmc::COMMAND)
        .op(0xE3A0_1000 | u32::from(mmc::run::kind::READ) << 2 | mmc::CONTROL_START)
        .op(0xE58A_1000 | mmc::CONTROL)
        .label("look")
        .op(0xE287_7001) // ADD r7, r7, #1
        .op(0xE59C_6000 | (SECTOR as u32 - 4)) // LDR r6, [r12, #508]
        .op(0xE356_0000) // CMP r6, #0
        .b(0x0A, "look")
        .op(0xE582_7020) // STR r7, [r2, #0x20]
        .op(0xE285_5001) // ADD r5, r5, #1
        .op(0xE582_5024) // STR r5, [r2, #0x24]
        .label("runs")
        .op(0xE59A_6000 | mmc::STATUS) // LDR r6, [r10, #STATUS]
        .op(0xE316_0000 | mmc::run::STATUS_DATA_RUNS | mmc::run::STATUS_COMMAND_RUNS) // TST r6, #12
        .b(0x1A, "runs")
        // then a while at the shared memory, out of the leads: the DSP's code runs in blocks there
        .op(0xE3A0_3030) // MOV r3, #48
        .label("rest")
        .op(0xE3A0_8028) // MOV r8, #40
        .label("round")
        .op(0xE258_8001) // SUBS r8, r8, #1
        .b(0x1A, "round")
        .op(0xE1D4_60B0) // LDRH r6, [r4]
        .op(0xE253_3001) // SUBS r3, r3, #1
        .b(0x1A, "rest")
        .b(0xEA, "turn");
    let code = m.done();
    let mut image = Image::blank(SECTORS_32_MB).unwrap();
    assert!(image.write(5, &[0xA5; SECTOR]));
    let p = dsp();
    let make = || {
        let mut n = build_with(&code, &p, Some(&image));
        // the card as a driver's start leaves it: powered, addressed, selected
        let card = n.fab_mut().d.slot.card.as_mut().unwrap();
        card.supply(true);
        for (command, argument) in [(0, 0), (1, 0x8001_8000), (2, 0), (3, 1 << 16), (7, 1 << 16)] {
            let _ = card.command(command, argument);
        }
        n
    };
    let ([on, _], n) = same(&make, &POINTS);
    let [looks, blocks] = [0x0A00_1020, 0x0A00_1024].map(|at| n.fab().word(at).unwrap());
    assert!(blocks > 10 && looks > 100 * blocks, "{looks} looks at {blocks} blocks");
    assert!(on.back[3] > 10, "{on:?}");
}

/// The DSP's interrupts, their stacks in its own memory or the API RAM: an entry the DSP stops in is made again whole.
#[test]
fn an_interrupt_s_entry_the_dsp_stops_in_is_made_once() {
    for (sp, ssp) in [(0x1000, 0x1100), (0x6780, 0x1100)] {
        let ([_, back], n) = same(&|| interrupted(sp, ssp), &[2_001, 80_003, 200_009]);
        assert!(back.entries > 5, "{back:?}");
        assert!(own(&n, FRAMES) > 40 && own(&n, 0x3000) > 50);
    }
}

/// The DSP in its `IDLE` between the codec interface's frames, woken by each.
#[test]
fn a_dsp_that_idles_and_wakes_does_so_in_the_steps() {
    let ([on, _], n) = same(&|| codec(400), &[2_001, 40 * FRAME_STEPS + 7, 90 * FRAME_STEPS + 7]);
    assert!(own(&n, FRAMES) > 40, "{on:?}");
}

/// The MCU's code in blocks from its fourth meeting on, each made where it runs, in the leads too.
const IN_BLOCKS: [&str; 5] = ["mcu-xlat.here", "mcu-xlat.hot-4", "mcu-xlat", MCU_LEAD, MCU_LEAD_BLOCKS];

/// The MCU's `code` behind page tables, as its blocks need it, beside the DSP's `program`.
fn paged(code: &dyn Fn(&mut Asm), program: &[u8]) -> Program {
    let mut m = mcu::head(CLIENTS);
    release(&mut m);
    code(&mut m);
    let mut p = Program::new(m.done());
    p.dsp = program.to_vec();
    p
}

/// The program step by step, against the MCU's blocks in its leads: alone, set back in every lead, that with the DSP's
/// code in blocks too, and the blocks' lockstep; the same at each point. The first two's counts and the second node.
fn same_in_blocks(p: &Program) -> ([LeadStats; 2], Wd2Node) {
    let [here, hot, xlat, lead, blocks] = IN_BLOCKS;
    let back = [here, hot, xlat, lead, blocks, MCU_LEAD_BACK];
    let dsp = [here, hot, xlat, lead, blocks, MCU_LEAD_BACK, BLOCKS];
    let check = [here, hot, "mcu-xlat.check", lead, blocks];
    let make = || stacked(p.build(), CODE);
    let [a, b, c, d] = two::same(&make, [&IN_BLOCKS, &back, &dsp, &check], &POINTS);
    let [on, set, both] = [&a, &b, &c].map(Wd2Node::lead_stats);
    for s in [on, set, both] {
        assert!(s.insns > 10_000 && s.noted > 1_000, "{s:?}");
    }
    assert!(set.back[6] > 50 && both.back[6] > 50, "{set:?} {both:?}");
    let (runs, differ) = d.mcu_xlat_checks().unwrap();
    assert!(
        runs > 1_000 && differ == 0,
        "{runs} run(s)\n{}",
        d.mcu_xlat_report().unwrap()
    );
    ([on, set], b)
}

/// `turns` rounds of a count at r2 with stores of every width beside it, some at r1, the count in r3.
fn rounds(m: &mut Asm, turns: u32) {
    m.op(0xE3A0_3000 | turns) // MOV r3, #turns
        .label("round")
        .op(0xE592_6000) // LDR r6, [r2]
        .op(0xE286_6001) // ADD r6, r6, #1
        .op(0xE582_6000) // STR r6, [r2]
        .op(0xE5C2_6041) // STRB r6, [r2, #0x41]
        .op(0xE1C2_64B6) // STRH r6, [r2, #0x46]
        .op(0xE881_01F8) // STMIA r1, {r3-r8}
        .op(0xE253_3001) // SUBS r3, r3, #1
        .b(0x1A, "round");
}

/// 30 calls of the code at r5, counted in r3.
fn calls(m: &mut Asm, name: &'static str) {
    m.op(0xE3A0_301E) // MOV r3, #30
        .label(name)
        .op(0xE1A0_E00F) // MOV lr, pc
        .op(0xE1A0_F005) // MOV pc, r5
        .op(0xE253_3001) // SUBS r3, r3, #1
        .b(0x1A, name);
}

/// Adds the word after it to r8.
const ADDS_ITS_WORD: [u32; 3] = [
    0xE59F_0004, // LDR r0, [pc, #4]
    0xE088_8000, // ADD r8, r8, r0
    0xE1A0_F00E, // MOV pc, lr
];

/// The MCU's blocks ahead of the DSP at the SDRAM the two share: what a block wrote is put back where the MCU is set
/// back, a word it wrote waits for the MCU before the DSP reads it, and a run whose journal is full goes on.
#[test]
fn a_block_ahead_of_the_dsp_notes_what_it_writes() {
    let code = |turns: u32| {
        move |m: &mut Asm| {
            m.lit(2, COUNTS)
                .lit(4, TO_DSP.1)
                .lit(1, COUNTS + 0x100)
                .lit(11, TO_MCU.1)
                .label("turn");
            rounds(m, turns);
            m.op(0xE1DB_A0B0) // LDRH r10, [r11]
                .op(0xE088_800A) // ADD r8, r8, r10
                .op(0xE582_8008) // STR r8, [r2, #8]
                .op(0xE285_5001) // ADD r5, r5, #1
                .op(0xE1C4_50B0) // STRH r5, [r4]
                .b(0xEA, "turn");
        }
    };
    for (turns, reads, writes) in [(23, true, false), (23, true, true), (255, false, false)] {
        let mut p = Vec::new();
        work(&mut p, 11);
        add_one(&mut p, 0x3000);
        if reads {
            copy(&mut p, TO_DSP.0, 0x3008);
        }
        work(&mut p, 17);
        if writes {
            add_one(&mut p, TO_MCU.0);
        }
        p.extend_from_slice(&far(CODE));
        let ([on, _], n) = same_in_blocks(&paged(&code(turns), &p));
        let [.., read, write, _] = on.back;
        assert!((read > 100) == reads && (write > 100) == writes, "{on:?}");
        assert!(own(&n, 0x3000) > 50 && (own(&n, 0x3008) != 0) == reads);
    }
}

/// A page read after the block's write to another, at that one's place in the blocks' TLB: the write is noted all the
/// same, and put back where the MCU is set back. One at a place of the lockstep's journal is read in the blocks.
#[test]
fn a_page_at_another_s_place_in_the_tlb_hides_no_write() {
    // 1024 pages on; the journal's first page is at 0xFFF0_0000
    for other in [COUNTS + 0x40_0000, 0x0A30_0000] {
        let code = |m: &mut Asm| {
            m.lit(2, COUNTS)
                .lit(4, other)
                .label("turn")
                .op(0xE592_6000) // LDR r6, [r2]
                .op(0xE286_6001) // ADD r6, r6, #1
                .op(0xE582_6000) // STR r6, [r2]
                .op(0xE594_0000) // LDR r0, [r4]
                .b(0xEA, "turn");
        };
        let ([on, _], n) = same_in_blocks(&paged(&code, &dsp()));
        let turns = u64::from(mcu::word(&n, COUNTS));
        assert!(on.noted > turns / 2, "{other:#x}: {turns} turns, {on:?}");
        if other == 0x0A30_0000 {
            assert!(on.insns > 10 * on.blocks, "{on:?}");
        }
    }
}

/// Timer1's interrupt while the MCU is ahead in blocks: it finds the MCU at the instruction the steps have it at.
#[test]
fn an_interrupt_finds_the_mcu_in_blocks_where_the_steps_have_it() {
    for (period, turns) in [(4_001, 30), (1_607, 5)] {
        let code = |m: &mut Asm| {
            m.lit(11, IRQ_BASE)
                .lit(12, systimer::BASE)
                .lit(1, period)
                .op(0xE58C_1000 | (STRIDE + PERIOD))
                .op(0xE58C_1000 | (STRIDE + COUNT))
                .op(0xE3A0_1000 | RELOAD)
                .op(0xE58C_1000 | (STRIDE + MODE))
                .op(0xE3A0_1002) // Timer1's source, bit 1
                .op(0xE58B_1000 | reg::ENABLE)
                .op(0xE3A0_9000) // MOV r9, #0: the acknowledge
                .lit(1, COUNTS + 0x100)
                .op(0xE321_F013) // MSR CPSR_c, #0x13
                .label("turn");
            rounds(m, turns);
            m.b(0xEA, "turn");
        };
        let ([on, _], n) = same_in_blocks(&paged(&code, &dsp()));
        assert!(on.back[0] > 20, "{period}: {on:?}");
        let (zeros, met) = (n.fab().d.timers.t[1].zeros, mcu::word(&n, COUNTS + 0x20));
        assert!(u64::from(met) + 2 >= zeros && met > 20, "{period}: {met} of {zeros}");
    }
}

/// A block's store to the flash where another block's code lies, the MCU set back before it: the write was not made, and
/// what is put back does not count as one there.
#[test]
fn a_block_s_store_to_the_flash_is_not_put_back() {
    let at = DIE2 + 0x2000;
    let code = |m: &mut Asm| {
        m.lit(2, COUNTS)
            .lit(5, at)
            .lit(1, COUNTS + 0x100)
            .op(0xE3A0_00F0) // MOV r0, #0xF0: the die's reset
            .label("turn");
        rounds(m, 19);
        m.op(0xE1A0_E00F) // MOV lr, pc
            .op(0xE1A0_F005) // MOV pc, r5
            .op(0xE1C5_00B0) // STRH r0, [r5]
            .b(0xEA, "turn");
    };
    let mut p = paged(&code, &dsp());
    // ADD r8, r8, #3; MOV pc, lr
    p.nor = vec![(at, 0xE288_8003), (at + 4, 0xE1A0_F00E)];
    let (_, n) = same_in_blocks(&p);
    let said = n.mcu_xlat_report().unwrap();
    assert!(said.contains("; 0 code write(s)"), "{said}");
}

/// A page of code the MCU maps elsewhere ahead of the DSP and runs there in blocks: set back before that, it runs the old
/// page again, whose entry is as it was.
#[test]
fn a_page_of_blocks_mapped_elsewhere_in_a_lead_is_the_old_one_after_a_set_back() {
    let va = 0x2020_0000;
    let entries = [mcu::page(DIE2 + 0x2000, mcu::ALL), mcu::page(DIE2 + 0x3000, mcu::ALL)];
    let mut p = Program::new(Vec::new());
    let table = p.pages(va, 1, &entries[..1]);
    let moved = |m: &mut Asm, name: &'static str| {
        calls(m, name);
        // the other page's entry written, and the TLB emptied twice: the blocks go on after the second
        m.op(0xE02A_A00B) // EOR r10, r10, r11
            .op(0xE589_A000) // STR r10, [r9]
            .op(0xEE08_0F17)
            .op(0xEE08_0F17);
    };
    let mut m = mcu::head(CLIENTS);
    release(&mut m);
    m.lit(2, COUNTS)
        .lit(5, va)
        .lit(9, table)
        .lit(10, entries[0])
        .lit(11, entries[0] ^ entries[1])
        .lit(1, COUNTS + 0x100)
        .label("turn");
    rounds(&mut m, 60);
    moved(&mut m, "old");
    moved(&mut m, "new");
    m.op(0xE582_8008) // STR r8, [r2, #8]
        .op(0xE582_7020) // STR r7, [r2, #0x20]
        .b(0xEA, "turn");
    p.code = m.done();
    p.dsp = dsp();
    // ADD r8, r8, #1 and ADD r7, r7, #1; MOV pc, lr
    for (at, add) in [(DIE2 + 0x2000, 0xE288_8001), (DIE2 + 0x3000, 0xE287_7001)] {
        p.nor.extend([(at, add), (at + 4, 0xE1A0_F00E)]);
    }
    let (_, n) = same_in_blocks(&p);
    let (old, new) = (mcu::word(&n, COUNTS + 8), mcu::word(&n, COUNTS + 0x20));
    assert!(old > 200 && old == new && old.is_multiple_of(30), "{old} {new}");
}

/// Words from `at` on.
fn words(at: u32, code: &[u32]) -> impl Iterator<Item = (u32, u32)> {
    code.iter().enumerate().map(move |(k, &w)| (at + 4 * k as u32, w))
}

/// Code in the RAM that the MCU writes ahead of the DSP and runs there in blocks: set back before the write, it runs the
/// code that was there.
#[test]
fn code_written_in_a_lead_is_the_old_code_after_a_set_back() {
    // an instruction's constant; the word another loads
    let [load, add, back] = ADDS_ITS_WORD;
    for (code, at) in [
        ([0xE288_8001, back, 0, 0], SPARE), // ADD r8, r8, #1
        ([load, add, back, 1], SPARE + 12),
    ] {
        let va = 0x2050_0000;
        let turn = |m: &mut Asm| {
            m.lit(1, COUNTS + 0x100)
                .lit(2, COUNTS)
                .lit(4, at)
                .lit(5, va)
                .lit(10, code[(at - SPARE) as usize / 4])
                .label("turn");
            for name in ["one", "seven"] {
                calls(m, name);
                m.op(0xE22A_A006) // EOR r10, r10, #6
                    .op(0xE584_A000); // STR r10, [r4]
            }
            m.op(0xE287_7001) // ADD r7, r7, #1
                .op(0xE582_8008) // STR r8, [r2, #8]
                .op(0xE582_7020); // STR r7, [r2, #0x20]
            rounds(m, 40);
            m.b(0xEA, "turn");
        };
        let mut p = paged(&turn, &dsp());
        p.pages(va, 0, &[mcu::page(SPARE, mcu::USER_READS)]);
        p.sdram.extend(words(SPARE, &code));
        let (_, n) = same_in_blocks(&p);
        let (sum, turns) = (mcu::word(&n, COUNTS + 8), mcu::word(&n, COUNTS + 0x20));
        assert!(turns > 40 && sum.abs_diff(240 * turns) <= 240, "{sum} in {turns}");
    }
}

/// Code in the RAM that the DSP writes while the MCU is ahead in its blocks: the MCU runs it as the steps have it.
#[test]
fn code_the_dsp_writes_is_run_as_the_steps_have_it() {
    let (at, va) = (TO_MCU.1 - 12, 0x2050_0000);
    let turn = |m: &mut Asm| {
        m.lit(1, COUNTS + 0x100)
            .lit(2, COUNTS)
            .lit(5, va + at % 0x1000)
            .label("turn");
        calls(m, "round of calls");
        m.op(0xE582_8008); // STR r8, [r2, #8]
        rounds(m, 9);
        m.b(0xEA, "turn");
    };
    let mut program = Vec::new();
    work(&mut program, 90);
    add_one(&mut program, TO_MCU.0);
    add_one(&mut program, 0x3000);
    program.extend_from_slice(&far(CODE));
    let mut p = paged(&turn, &program);
    p.pages(va, 0, &[mcu::page(at & !0xFFF, mcu::USER_READS)]);
    p.sdram.extend(words(at, &ADDS_ITS_WORD));
    let ([on, _], n) = same_in_blocks(&p);
    let [.., write, _] = on.back;
    assert!(write > 50 && own(&n, 0x3000) > 50, "{on:?}");
    assert!(mcu::word(&n, COUNTS + 8) > 1_000);
}
