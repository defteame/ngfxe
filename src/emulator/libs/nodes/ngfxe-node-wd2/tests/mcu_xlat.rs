// SPDX-License-Identifier: MPL-2.0

//! The MCU's translator (`ngfxe_node_wd2`'s switch `mcu-xlat`) against the machine's own steps, on programs made here
//! ([`support::mcu`]): what may change under a block or stop it (the flash written, an interrupt, a fault, a page mapped
//! elsewhere, a domain closed, another process, a breakpoint, a state loaded), and every section's bytes the same at
//! each of several points.

mod support;

use support::asm::Asm;
use support::mcu::*;
use support::two;

use ngfxe_emu_core::build::{Accel, Spawner};
use ngfxe_emu_core::{AgentId, Node, PhoneIo, RunExit, StepNode, Time};
use ngfxe_ip_wd2::sysctl;
use ngfxe_ip_wd2::sysicv::{IRQ_BASE, reg};
use ngfxe_ip_wd2::systimer::{self, COUNT, MODE, PERIOD, RELOAD, STRIDE};
use ngfxe_node_wd2::mcu_xlat_setup::{McuXlatMode, McuXlatSetup};
use ngfxe_node_wd2::{TIME_BASE, Wd2Node};

const POINTS: [u64; 5] = [901, 2_003, 5_009, 9_973, 20_011];

const MOV_PC_LR: u32 = 0xE1A0_F00E;
/// c8: the TLB emptied; the entry of the address in r4 dropped.
const EMPTY: u32 = 0xEE08_0F17;
const DROP_R4: u32 = 0xEE08_4F36;
/// c3 and c13 from r0.
const DOMAINS: u32 = 0xEE03_0F10;
const PROCESS: u32 = 0xEE0D_0F10;

/// `turns` calls of the code at r5, its count in r3.
fn calls(m: &mut Asm, turns: u32, name: &'static str) {
    m.op(0xE3A0_3000 | turns) // MOV r3, #turns
        .label(name)
        .op(0xE1A0_E00F) // MOV lr, pc
        .op(0xE1A0_F005) // MOV pc, r5
        .op(0xE253_3001) // SUBS r3, r3, #1
        .b(0x1A, name);
}

/// `turns` times 1 added to the word at r4 and to r8 what it was, the count in r3.
fn counts(m: &mut Asm, turns: u32, name: &'static str) {
    m.op(0xE3A0_3000 | turns)
        .label(name)
        .op(0xE594_6000) // LDR r6, [r4]
        .op(0xE088_8006) // ADD r8, r8, r6
        .op(0xE286_6001) // ADD r6, r6, #1
        .op(0xE584_6000) // STR r6, [r4]
        .op(0xE253_3001)
        .b(0x1A, name);
}

/// The number before `what` in the translator's report.
#[track_caller]
fn said_count(said: &str, what: &str) -> u64 {
    let at = said.find(what).unwrap_or_else(|| panic!("no {what} in {said}"));
    said[..at].rsplit(' ').next().and_then(|v| v.parse().ok()).unwrap()
}

/// What of a die a program writes again and again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Written {
    /// An instruction's constant.
    Code,
    /// A literal beside an instruction.
    Literal,
    /// A word only read.
    Data,
}

/// The flash written under the blocks that hold it: r7 loses a bit each turn and is what the die's word adds to r8.
/// While the die programs, the code there goes on being called where `busy`, and the die is asked until it answers.
fn writes(die: u32, what: Written, busy: bool) -> Program {
    let at = die + 0x1000;
    // beside a word only read, in another die: no block lies in the one written
    let code = if what == Written::Data { DIE1 } else { at };
    let mut m = head(CLIENTS);
    m.lit(5, code)
        .lit(4, if what == Written::Code { at } else { at + 0x40 }) // the word written
        .lit(10, die + 0xAAA)
        .lit(11, die + 0x554)
        .op(0xE3A0_70FF) // MOV r7, #0xFF
        .label("turn");
    calls(&mut m, 40, "round");
    m.op(0xE582_8008) // STR r8, [r2, #8]
        .op(0xE1A0_70A7) // MOV r7, r7, LSR #1
        .op(if what == Written::Code { 0xE387_6C80 } else { 0xE1A0_6007 }); // ORR r6, r7, #0x8000; MOV r6, r7
    for (v, reg) in [(0xAA, 10u32), (0x55, 11), (0xA0, 10)] {
        m.op(0xE3A0_0000 | v).op(0xE1C0_00B0 | reg << 16); // MOV r0, #v; STRH r0, [reg]
    }
    m.op(0xE1C4_60B0).label("wait"); // STRH r6, [r4]
    if busy {
        m.op(0xE1A0_E00F).op(0xE1A0_F005);
    }
    m.op(0xE1D4_00B0) // LDRH r0, [r4]
        .op(0xE289_9001) // ADD r9, r9, #1
        .op(0xE150_0006) // CMP r0, r6
        .b(0x1A, "wait")
        .op(0xE582_900C) // STR r9, [r2, #12]
        .b(0xEA, "turn");
    let mut p = Program::new(m.done());
    p.nor = match what {
        Written::Code => vec![(at, 0xE288_80FF), (at + 4, MOV_PC_LR)], // ADD r8, r8, #0xFF
        // LDR r1, [pc, #0x38], or LDR r1, [r4]; ADD r8, r8, r1
        _ => {
            let read = if what == Written::Literal {
                0xE59F_1038
            } else {
                0xE594_1000
            };
            vec![
                (code, read),
                (code + 4, 0xE088_8001),
                (code + 8, MOV_PC_LR),
                (at + 0x40, 0xFF),
            ]
        }
    };
    p
}

/// The flash written where a block has its code, a literal or a word it reads: the next call has what was written, and
/// while the die programs a read has its status. In the third of three dies, and in the fourth of four.
#[test]
fn a_block_holds_what_the_flash_does() {
    for what in [Written::Code, Written::Literal, Written::Data] {
        for busy in [false, true] {
            for p in [writes(DIE2, what, busy), writes(DIE3, what, busy).four_dies()] {
                let n = same_translated(&p, &POINTS, 1_000);
                // eight writes, each some hundred steps
                assert!(word(&n, COUNTS + 12) > 100, "{what:?}");
            }
        }
    }
}

/// The flash as the apps keep it: read where it lies, nothing copied, the same bytes a reader gets piece by piece, and
/// what the program wrote among them.
#[test]
fn the_flash_is_read_where_it_lies() {
    const PIECE: usize = 0x1_0000;
    let flash = writes(DIE2, Written::Data, false);
    let (first, mut n) = (fast(&flash, ON), fast(&flash, ON));
    run(&mut n, POINTS[POINTS.len() - 1]);
    let (was, m) = (first.medium(0).unwrap(), n.medium(0).unwrap());
    let all = m.as_slice().expect("the banks lie end to end");
    assert_eq!(all.len() as u64, m.len());
    let mut piece = vec![0; PIECE];
    for (k, held) in all.chunks(PIECE).enumerate() {
        let read = &mut piece[..held.len()];
        m.read_at((k * PIECE) as u64, read).unwrap();
        assert!(read == held, "piece {k}");
    }
    assert!(was.as_slice() != Some(all), "the program wrote to it");
}

/// A die that starts to program takes its own pages out of the blocks' table and leaves the others: entries fall, and
/// the table is never emptied.
#[test]
fn a_die_that_programs_loses_its_own_pages_alone() {
    let four = writes(DIE3, Written::Data, false).four_dies();
    for p in [writes(DIE2, Written::Data, false), four] {
        let mut n = fast(&p, ON);
        run(&mut n, POINTS[POINTS.len() - 1]);
        let said = n.mcu_xlat_report().unwrap();
        assert!(
            said_count(&said, " entries of a flash chip dropped alone") > 0,
            "{said}"
        );
        assert_eq!(said_count(&said, " emptied"), 0, "{said}");
    }
}

/// Three turns: a word of `die` is programmed and left alone until its time is over, a block reads a page of the die no
/// one has asked for, which ends the operation, and code met too seldom to be a block programs a word there at once;
/// the block reads that page again. What it read lies in a row from [`COUNTS`] + 0x40.
fn programs_again_at_once(die: u32) -> Program {
    let mut m = head(CLIENTS);
    m.lit(5, DIE1)
        .lit(6, COUNTS)
        .lit(9, COUNTS + 0x40)
        .lit(10, die + 0xAAA)
        .lit(11, die + 0x554)
        .lit(12, die)
        .op(0xE3A0_1000) // MOV r1, #0
        .op(0xE10F_0000) // MRS r0, CPSR
        .op(0xE16F_F000); // MSR SPSR_cxsf, r0
    calls(&mut m, 40, "warm");
    m.op(0xE3A0_7003).label("turn"); // MOV r7, #3
    let program = |m: &mut Asm| {
        for (v, reg) in [(0xAA, 10u32), (0x55, 11), (0xA0, 10)] {
            m.op(0xE3A0_0000 | v).op(0xE1C0_00B0 | reg << 16); // MOV r0, #v; STRH r0, [reg]
        }
        m.op(0xE28C_4A01).op(0xE1C4_10B0); // ADD r4, r12, #0x1000; STRH r1, [r4]
    };
    let rest = |m: &mut Asm, name: &'static str| {
        m.op(0xE3A0_3B02) // MOV r3, #0x800
            .label(name)
            .op(0xE253_3001) // SUBS r3, r3, #1
            .b(0x1A, name);
    };
    let read = |m: &mut Asm| {
        m.op(0xE1A0_E00F).op(0xE1A0_F005); // MOV lr, pc; MOV pc, r5
    };
    program(&mut m);
    rest(&mut m, "first");
    m.op(0xE28C_C601).op(0xE1A0_600C); // ADD r12, r12, #0x100000; MOV r6, r12
    read(&mut m);
    program(&mut m);
    read(&mut m);
    m.op(0xE0C9_00B4); // STRH r0, [r9], #4
    rest(&mut m, "second");
    m.op(0xE257_7001) // SUBS r7, r7, #1
        .b(0x1A, "turn")
        .label("end")
        .b(0xEA, "end");
    let mut p = Program::new(m.done());
    // LDRH r0, [r6]; MOVS pc, lr: the interpreter's, so no run begins between the read and the code after it
    p.nor = vec![(DIE1, 0xE1D6_00B0), (DIE1 + 4, 0xE1B0_F00E)];
    p
}

/// A die that ends an operation as it is read, and is busy again before another block runs, answers the next read with its
/// status: the page has no entry in the blocks' table. In the third of three dies, and in the fourth of four.
#[test]
fn a_die_busy_again_at_once_is_asked() {
    for p in [programs_again_at_once(DIE2), programs_again_at_once(DIE3).four_dies()] {
        let n = same_translated(&p, &POINTS, 1_000);
        // the die's status, not the word programmed nor an erased one
        for k in 0..3 {
            let read = word(&n, COUNTS + 0x40 + 4 * k) as u16;
            assert!(read != 0 && read != 0xFFFF, "turn {k}: {read:#06x}");
        }
    }
}

/// A loop that reads a device's register eight times a turn, with what it reads in r7 and the reads in r8; its place.
fn asks() -> (Program, u32) {
    let mut m = head(CLIENTS);
    m.lit(11, IRQ_BASE).label("turn");
    for _ in 0..8 {
        m.op(0xE59B_6000 | reg::SOURCE) // LDR r6, [r11, #SOURCE]
            .op(0xE087_7006) // ADD r7, r7, r6
            .op(0xE288_8001); // ADD r8, r8, #1
    }
    m.op(0xE582_8008).b(0xEA, "turn");
    let at = m.addr("turn");
    (Program::new(m.done()), at)
}

/// A read of a device's register leaves the blocks for its one instruction, and the run after it takes the last checks'
/// word: with a breakpoint set elsewhere too, as a machine that watches its firmware has them.
#[test]
fn a_device_s_read_goes_on_with_the_last_checks_word() {
    let (p, _) = asks();
    let _ = same_translated(&p, &POINTS, 1_000);
    for elsewhere in [false, true] {
        let mut n = fast(&p, ON);
        assert!(!elsewhere || n.break_at(COUNTS));
        run(&mut n, POINTS[POINTS.len() - 1]);
        let said = n.mcu_xlat_report().unwrap();
        let again = said_count(&said, " run(s) on the last checks' word");
        let runs = said_count(said.split("privileged").nth(1).unwrap(), " run(s) over");
        assert!(
            again > 1_000 && again * 4 > runs * 3,
            "{elsewhere}: {again} of {runs}\n{said}"
        );
    }
}

/// How the MCU meets Timer1's interrupt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Meets {
    /// Where it falls.
    Taken,
    /// Masked but for one instruction a round.
    Between,
    /// Masked, the controller's source read until it is there.
    Polled,
    /// Masked, the core's clock stopped until it is there, then let in, as the cellular software sleeps.
    Asleep,
}

/// Counts, with Timer1's zeros every `period` of its counts.
fn at_the_timer(period: u32, how: Meets) -> Program {
    let mut m = head(CLIENTS);
    m.lit(11, IRQ_BASE).lit(12, systimer::BASE).lit(4, COUNTS + 0x100);
    m.op(0xE3A0_9000); // MOV r9, #0
    m.lit(1, period)
        .op(0xE58C_1000 | (STRIDE + PERIOD))
        .op(0xE58C_1000 | (STRIDE + COUNT))
        .op(0xE3A0_1000 | RELOAD)
        .op(0xE58C_1000 | (STRIDE + MODE))
        .op(0xE3A0_1002) // Timer1's source, bit 1
        .op(0xE58B_1000 | reg::ENABLE)
        .lit(10, sysctl::BASE)
        .lit(5, sysctl::CCR_MCU_STOP);
    if how == Meets::Taken {
        m.op(0xE321_F013); // MSR CPSR_c, #0x13
    }
    m.label("turn");
    counts(&mut m, 37, "round");
    match how {
        Meets::Taken => {}
        Meets::Between => {
            m.op(0xE321_F013).op(0xE321_F093); // MSR CPSR_c, #0x93
        }
        Meets::Asleep => {
            m.op(0xE58A_5018) // STR r5, [r10, #CCR.CLEAR]
                .op(0xE289_9000) // ADD r9, r9, #0
                .op(0xE321_F013)
                .op(0xE321_F093);
        }
        Meets::Polled => {
            m.label("poll")
                .op(0xE59B_6000 | reg::SOURCE) // LDR r6, [r11, #SOURCE]
                .op(0xE356_0000) // CMP r6, #0
                .b(0x0A, "poll")
                .op(0xE58C_9000 | (STRIDE + systimer::STATE))
                .op(0xE287_7001) // ADD r7, r7, #1
                .op(0xE582_7020); // STR r7, [r2, #0x20]
        }
    }
    m.b(0xEA, "turn");
    Program::new(m.done())
}

/// An interrupt comes at the instruction the steps have it at: where it falls, where the core lets it in, where a loop
/// reads that it stands, and where the core sleeps until it does.
#[test]
fn an_interrupt_finds_the_instruction_the_steps_have_it_at() {
    for how in [Meets::Taken, Meets::Between, Meets::Polled, Meets::Asleep] {
        for period in [1_607, 5_009] {
            let n = same_translated(
                &at_the_timer(period, how),
                &POINTS,
                // the polls are repeated by the wait's rule, the sleep runs nothing
                match how {
                    Meets::Taken | Meets::Between => 10_000,
                    Meets::Polled | Meets::Asleep => 1_000,
                },
            );
            let zeros = n.fab().d.timers.t[1].zeros;
            let met = word(&n, COUNTS + 0x20);
            assert!(
                met >= 2 && u64::from(met) + 2 >= zeros,
                "{how:?} {period}: {met} of {zeros}"
            );
            // asleep, one round of the count for each
            let rounds = word(&n, COUNTS + 0x100) / 37;
            assert!(how != Meets::Asleep || rounds <= met + 1, "{rounds} for {met}");
        }
    }
}

/// A loop over five pages, each with other rights, the last not there: it faults at the instructions the steps have it
/// fault at, in either mode.
#[test]
fn a_fault_comes_at_its_instruction() {
    // for all; for none to write; for the privileged; for User to read; none
    let pages = [
        page(SPARE, ALL),
        page(SPARE, READ_ONLY),
        page(SPARE + 0x1000, PRIVILEGED),
        page(SPARE + 0x1000, USER_READS),
        0,
    ];
    for (mode, faults) in [(0x13, 8 + 16), (0x10, 8 + 16 + 8 + 16)] {
        let va = 0x2000_0000;
        let mut m = head(CLIENTS);
        m.op(0xE321_F000 | mode) // MSR CPSR_c, #mode
            .label("turn")
            .lit(4, va)
            .op(0xE3A0_3028) // MOV r3, #40: eight in each page
            .label("round")
            .op(0xE584_3000) // STR r3, [r4]
            .op(0xE594_0004) // LDR r0, [r4, #4]
            .op(0xE088_8000) // ADD r8, r8, r0
            .op(0xE284_4C02) // ADD r4, r4, #0x200
            .op(0xE253_3001)
            .b(0x1A, "round")
            .op(0xE582_8008)
            .op(0xE287_7001) // ADD r7, r7, #1
            .op(0xE582_7020)
            .b(0xEA, "turn");
        let mut p = Program::new(m.done());
        p.pages(va, 1, &pages);
        let n = same_translated(&p, &POINTS, 10_000);
        let (turns, met) = (word(&n, COUNTS + 0x20), word(&n, ABORTS + 0x20));
        assert!(turns > 50 && met.abs_diff(turns * faults) <= faults, "{met} in {turns}");
    }
}

/// How a program tells the core that a table's word changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Told {
    Emptied,
    Dropped,
    /// Not at all: the core goes on with what it holds.
    Never,
}

/// A page of data mapped now here, now there: a loop counts where the core's TLB has the page.
#[test]
fn a_page_of_data_mapped_elsewhere_is_found_there() {
    for told in [Told::Emptied, Told::Dropped, Told::Never] {
        let va = 0x2010_0000;
        let mut m = head(CLIENTS);
        let entries = [page(SPARE, ALL), page(SPARE + 0x3000, ALL)];
        let mut p = Program::new(Vec::new());
        let table = p.pages(va, 1, &entries[..1]);
        m.lit(4, va)
            .lit(9, table)
            .lit(10, entries[0])
            .lit(11, entries[0] ^ entries[1])
            .label("turn");
        counts(&mut m, 30, "round");
        m.op(0xE02A_A00B) // EOR r10, r10, r11
            .op(0xE589_A000); // STR r10, [r9]
        match told {
            Told::Emptied => m.op(EMPTY),
            Told::Dropped => m.op(DROP_R4),
            Told::Never => &mut m,
        };
        m.b(0xEA, "turn");
        p.code = m.done();
        let n = same_translated(&p, &POINTS, 10_000);
        let (a, b) = (word(&n, SPARE), word(&n, SPARE + 0x3000));
        assert!(a > 100 && (b > 100) == (told != Told::Never), "{told:?}: {a} {b}");
    }
}

/// User's page of data mapped elsewhere by a system call, which then runs blocks of its own: what the checks before
/// those found is no word for User's.
#[test]
fn a_page_of_user_s_moved_by_a_system_call_is_found_there() {
    let va = 0x2010_0000;
    let entries = [page(SPARE, ALL), page(SPARE + 0x3000, ALL)];
    let mut p = Program::new(Vec::new());
    let table = p.pages(va, 1, &entries[..1]);
    let mut m = head(CLIENTS);
    m.lit(4, va)
        .lit(9, table)
        .lit(10, entries[0])
        .lit(11, entries[0] ^ entries[1])
        .op(0xE321_F010) // MSR CPSR_c, #0x10
        .label("turn");
    counts(&mut m, 30, "round");
    m.op(0xEF00_0000) // SWI
        .b(0xEA, "turn")
        .label("call")
        .op(0xE02A_A00B) // EOR r10, r10, r11
        .op(0xE589_A000) // STR r10, [r9]
        .op(EMPTY)
        .op(0xE3A0_0028) // MOV r0, #40
        .label("more")
        .op(0xE250_0001) // SUBS r0, r0, #1
        .b(0x1A, "more")
        .op(0xE1B0_F00E); // MOVS pc, lr
    let call = m.addr("call");
    p.code = m.done();
    // the vector of the calls
    p.code[2] = 0xEA00_0000 | (call - 0x10) >> 2;
    let n = same_translated(&p, &POINTS, 10_000);
    let (a, b) = (word(&n, SPARE), word(&n, SPARE + 0x3000));
    assert!(a > 100 && b > 100, "{a} {b}");
}

/// A megabyte of pages made a section with nothing told to the core: a read of a page it holds none of walks the tables,
/// and the section it finds stands for the pages held before too.
#[test]
fn a_page_s_entry_gives_way_to_a_section_s() {
    // its place in the blocks' table is not the one of the page of the tables, whose entry would push it out
    let va = 0x2030_0000;
    let other = SPARE + 0x10_0000;
    let mut p = Program::new(Vec::new());
    let table = p.pages(va, 1, &[page(SPARE, ALL), page(SPARE + 0x1000, ALL)]);
    let mut m = head(CLIENTS);
    m.lit(4, va)
        .lit(9, first(va))
        .lit(10, table | 1 << 5 | 1)
        .lit(11, other | ALL << 10 | 1 << 5 | 2)
        .label("turn");
    counts(&mut m, 30, "pages");
    m.op(0xE589_B000) // STR r11, [r9]
        .op(0xE284_0A01) // ADD r0, r4, #0x1000
        .op(0xE590_1000); // LDR r1, [r0]
    counts(&mut m, 30, "section");
    m.op(0xE589_A000) // STR r10, [r9]
        .op(EMPTY)
        .b(0xEA, "turn");
    p.code = m.done();
    let n = same_translated(&p, &POINTS, 10_000);
    let (a, b) = (word(&n, SPARE), word(&n, other));
    assert!(a > 100 && b > 100, "{a} {b}");
}

/// A page of code mapped now here, now there, the core told after some more calls: r8 counts the calls of the one, r7
/// those of the other, 250 a turn each.
fn moves(told: Told) -> Program {
    let va = 0x2020_0000;
    let entries = [page(DIE1 + 0x1000, ALL), page(DIE1 + 0x2000, ALL)];
    let mut p = Program::new(Vec::new());
    let table = p.pages(va, 1, &entries[..1]);
    let mut m = head(CLIENTS);
    m.lit(4, va)
        .lit(5, va)
        .lit(9, table)
        .lit(10, entries[0])
        .lit(11, entries[0] ^ entries[1])
        .label("turn");
    calls(&mut m, 200, "round");
    m.op(0xE02A_A00B).op(0xE589_A000);
    calls(&mut m, 50, "old");
    m.op(if told == Told::Dropped { DROP_R4 } else { EMPTY });
    m.op(0xE582_8008).op(0xE582_7020).b(0xEA, "turn");
    p.code = m.done();
    // ADD r8, r8, #1; ADD r7, r7, #1
    p.nor = vec![
        (DIE1 + 0x1000, 0xE288_8001),
        (DIE1 + 0x1004, MOV_PC_LR),
        (DIE1 + 0x2000, 0xE287_7001),
        (DIE1 + 0x2004, MOV_PC_LR),
    ];
    p
}

/// The calls before the TLB is emptied run the old page, those after it the new.
#[test]
fn a_page_of_code_mapped_elsewhere_is_run_there() {
    for told in [Told::Emptied, Told::Dropped] {
        let n = same_translated(&moves(told), &POINTS, 10_000);
        let (a, b) = (word(&n, COUNTS + 8), word(&n, COUNTS + 0x20));
        assert!(
            a > 2_000 && b > 2_000 && a % 250 == 0 && b % 250 == 0,
            "{told:?}: {a} {b}"
        );
    }
}

/// A page of code whose entry is written while the core holds none for it, blocks run just before and just after: the next
/// call runs the new page, though nothing is told to the core.
#[test]
fn a_page_of_code_the_core_holds_no_entry_of_is_run_as_the_tables_have_it() {
    let va = 0x2020_0000;
    let entries = [page(DIE1 + 0x1000, ALL), page(DIE1 + 0x2000, ALL)];
    let mut p = Program::new(Vec::new());
    let table = p.pages(va, 1, &entries[..1]);
    let mut m = head(CLIENTS);
    m.lit(5, va)
        .lit(9, table)
        .lit(10, entries[0])
        .lit(11, entries[0] ^ entries[1])
        .label("turn");
    let waits = |m: &mut Asm, name: &'static str| {
        m.op(0xE3A0_0014) // MOV r0, #20
            .label(name)
            .op(0xE250_0001) // SUBS r0, r0, #1
            .b(0x1A, name);
    };
    calls(&mut m, 200, "round");
    m.op(EMPTY);
    waits(&mut m, "before");
    m.op(0xE02A_A00B) // EOR r10, r10, r11
        .op(0xE589_A000); // STR r10, [r9]
    waits(&mut m, "after");
    m.op(0xE582_8008).op(0xE582_7020).b(0xEA, "turn");
    p.code = m.done();
    // ADD r8, r8, #1; ADD r7, r7, #1
    p.nor = vec![
        (DIE1 + 0x1000, 0xE288_8001),
        (DIE1 + 0x1004, MOV_PC_LR),
        (DIE1 + 0x2000, 0xE287_7001),
        (DIE1 + 0x2004, MOV_PC_LR),
    ];
    let n = same_translated(&p, &POINTS, 10_000);
    let (a, b) = (word(&n, COUNTS + 8), word(&n, COUNTS + 0x20));
    assert!(a > 2_000 && b > 2_000 && a % 200 == 0 && b % 200 == 0, "{a} {b}");
}

/// Its blocks go with it, and the blocks of the code that calls it stay.
#[test]
fn a_page_of_code_that_goes_takes_its_own_blocks_alone() {
    let mut n = fast(&moves(Told::Emptied), ON);
    run(&mut n, POINTS[POINTS.len() - 1]);
    let turns = u64::from(word(&n, COUNTS + 8) + word(&n, COUNTS + 0x20)) / 250;
    let said = n.mcu_xlat_report().unwrap();
    let mine = said.split("privileged").nth(1).unwrap();
    let dropped = said_count(mine, " dropped,");
    assert!(
        turns > 8 && (turns / 2..=2 * turns).contains(&dropped),
        "{turns} turns\n{said}"
    );
}

/// A page of code whose entry the DSP writes at each frame of the codec interface, idle between them: it copies there
/// what the MCU last said, one of two pages in turn. The MCU waits for it, empties the TLB, and its next call runs the
/// page the entry names. It calls none while it waits: what the core's TLB holds of a page whose entry changed is no
/// state of the machine's.
#[test]
fn a_page_of_code_the_dsp_maps_elsewhere_is_run_there() {
    // what the MCU says: no word of the DSP's registers, the first ones of each of its pages
    let (va, said) = (0x2020_0000, SPARE + 0x200);
    let entries = [page(DIE1 + 0x1000, ALL), page(DIE1 + 0x2000, ALL)];
    let mut p = Program::new(Vec::new());
    let table = p.pages(va, 1, &entries[..1]);
    let mut m = head(CLIENTS);
    two::release(&mut m);
    m.lit(4, table)
        .lit(5, va)
        .lit(9, said)
        .lit(10, entries[0])
        .lit(11, entries[0] ^ entries[1])
        .label("turn");
    calls(&mut m, 200, "round");
    calls(&mut m, 200, "again");
    m.op(0xE02A_A00B) // EOR r10, r10, r11
        .op(0xE1C9_A0B0) // STRH r10, [r9]
        .label("wait")
        .op(0xE594_6000) // LDR r6, [r4]
        .op(0xE156_000A) // CMP r6, r10
        .b(0x1A, "wait")
        .op(EMPTY)
        .op(0xE582_8008)
        .op(0xE582_7020)
        .b(0xEA, "turn");
    p.code = m.done();
    // ADD r8, r8, #1; ADD r7, r7, #1
    p.nor = vec![
        (DIE1 + 0x1000, 0xE288_8001),
        (DIE1 + 0x1004, MOV_PC_LR),
        (DIE1 + 0x2000, 0xE287_7001),
        (DIE1 + 0x2004, MOV_PC_LR),
    ];
    p.sdram.push((said, entries[0]));
    p.dsp = two::at_the_codec_with(DSP_CODE, 40, &|a| {
        two::copy(a, two::dsp_word(said), two::dsp_word(table));
    });
    let points = [1, 7, 40].map(|n| n * two::FRAME_STEPS + 1_007);
    let [n] = two::same(&|| two::powered(p.build()), [ON], &points);
    let (frames, ran) = (two::own(&n, two::FRAMES), n.mcu_xlat_ran().unwrap());
    assert!(frames > 35 && ran > 50_000, "{ran} in blocks in {frames} frames");
    let (a, b) = (word(&n, COUNTS + 8), word(&n, COUNTS + 0x20));
    assert!(a > 5_000 && b > 5_000 && a % 400 == 0 && b % 400 == 0, "{a} {b}");
}

/// The code of the programs that lie in the RAM, called there: `turns` times 1 added to r7 or r8, which `add` says.
const fn adds(add: u32, turns: u32) -> [u32; 5] {
    [
        0xE3A0_1000 | turns, // MOV r1, #turns
        add,
        0xE251_1001, // SUBS r1, r1, #1
        0x1AFF_FFFC, // BNE to the ADD
        MOV_PC_LR,
    ]
}
const TO_R8: u32 = 0xE288_8001;
const TO_R7: u32 = 0xE287_7001;

/// Words from `at` on.
fn words(at: u32, code: &[u32]) -> impl Iterator<Item = (u32, u32)> {
    code.iter().enumerate().map(move |(k, &w)| (at + 4 * k as u32, w))
}

/// A program in the RAM, in a page with access bits `ap` in `domain`, called again and again in `mode`; with it a page
/// of the RAM alike in domain 4, which is closed and which nobody calls.
fn in_the_ram(mode: u32, ap: u32, domain: u32) -> Program {
    called_at(SPARE, mode, ap, domain)
}

/// The address the program of [`in_the_ram`] is called at.
const PROGRAM: u32 = 0x2050_0000;

/// The same with the program's page at `at`, in the RAM or in a die.
fn called_at(at: u32, mode: u32, ap: u32, domain: u32) -> Program {
    let va = PROGRAM;
    let mut m = head(CLIENTS & !(3 << 8));
    m.op(0xE321_F000 | mode).lit(5, va).label("turn");
    calls(&mut m, 40, "round");
    m.op(0xE582_8008).b(0xEA, "turn");
    let mut p = Program::new(m.done());
    p.pages(va, domain, &[page(at, ap)]);
    p.pages(va + 0x10_0000, 4, &[page(SPARE + 0x1000, USER_READS)]);
    let code = adds(TO_R8, 40);
    let code = words(at, &code);
    if at == SPARE {
        p.sdram.extend(code);
    } else {
        p.nor.extend(code);
    }
    p
}

/// A program User may not write runs in blocks, in either mode; one it may write is the interpreter's, and so is one in
/// a domain in which the dies have no page.
#[test]
fn a_program_in_the_ram_runs_in_blocks() {
    for mode in [0x10, 0x13] {
        let n = same_translated(&in_the_ram(mode, USER_READS, 0), &POINTS, 15_000);
        assert!(word(&n, COUNTS + 8) > 4_000);
        for (ap, domain) in [(ALL, 0), (USER_READS, 5)] {
            let mut n = fast(&in_the_ram(mode, ap, domain), ON);
            run(&mut n, POINTS[POINTS.len() - 1]);
            let ran = n.mcu_xlat_ran().unwrap();
            assert!((100..3_000).contains(&ran), "{mode:#x} {ap} {domain}: {ran}");
        }
    }
}

/// A program in the RAM written by way of the RAM's own address by stores in blocks, first where it has no block yet:
/// the next call runs what is there.
#[test]
fn a_program_in_the_ram_is_run_as_it_stands() {
    // an instruction's constant; the literal another loads
    for (code, at) in [
        ([0xE288_8001, MOV_PC_LR, 0, 0], SPARE),
        ([0xE59F_1004, 0xE088_8001, MOV_PC_LR, 1], SPARE + 12),
    ] {
        let va = 0x2050_0000;
        let mut m = head(CLIENTS);
        m.lit(5, va)
            .lit(4, at)
            .lit(9, SPARE + 0x800)
            .lit(10, code[(at - SPARE) as usize / 4])
            .op(0xE3A0_3040) // MOV r3, #64
            .label("before")
            .op(0xE589_3000) // STR r3, [r9]
            .op(0xE253_3001)
            .b(0x1A, "before")
            .label("turn");
        calls(&mut m, 40, "round");
        m.op(0xE582_8008)
            .op(0xE22A_A006) // EOR r10, r10, #6
            .op(0xE584_A000) // STR r10, [r4]
            .op(0xE589_8000) // STR r8, [r9]
            .op(0xE287_7001)
            .op(0xE582_7020)
            .b(0xEA, "turn");
        let mut p = Program::new(m.done());
        p.pages(va, 0, &[page(SPARE, USER_READS)]);
        p.sdram.extend(words(SPARE, &code));
        let n = same_translated(&p, &POINTS, 5_000);
        // 1 and 7 a call, turn about
        let (sum, turns) = (word(&n, COUNTS + 8), word(&n, COUNTS + 0x20));
        assert!(turns > 40 && sum.abs_diff(160 * turns) <= 280, "{sum} in {turns}");
    }
}

/// A program in the RAM that User writes by way of the RAM's own address and a system call runs, its page mapped by the
/// eleventh of the calls: User's blocks, which wrote there before it held code and go on at once after the call, are seen
/// to write there.
#[test]
fn a_program_the_tables_gain_is_seen_to_be_written_from_the_other_side() {
    let va = 0x2050_0000;
    let mut p = Program::new(Vec::new());
    let table = p.pages(va, 0, &[0]);
    let mut m = head(CLIENTS);
    m.lit(4, SPARE)
        .lit(5, va)
        .lit(6, TO_R8)
        .lit(9, table)
        .lit(10, page(SPARE, USER_READS))
        .op(0xE3A0_B00A) // MOV r11, #10
        .op(0xE321_F010) // MSR CPSR_c, #0x10
        .label("turn")
        .op(0xE226_6006) // EOR r6, r6, #6
        .op(0xE3A0_3014) // MOV r3, #20
        .label("write")
        .op(0xE584_6000) // STR r6, [r4]
        .op(0xE253_3001) // SUBS r3, r3, #1
        .b(0x1A, "write")
        .op(0xEF00_0000) // SWI
        .op(0xE582_8008) // STR r8, [r2, #8]
        .op(0xE287_7001) // ADD r7, r7, #1
        .op(0xE582_7020) // STR r7, [r2, #0x20]
        .b(0xEA, "turn")
        .label("call")
        .op(0xE1A0_C00E) // MOV r12, lr
        .op(0xE25B_B001) // SUBS r11, r11, #1
        .b(0x5A, "back") // BPL
        .op(0xE589_A000); // STR r10, [r9]
    calls(&mut m, 40, "round");
    m.label("back").op(0xE1B0_F00C); // MOVS pc, r12
    let call = m.addr("call");
    p.code = m.done();
    // the vector of the calls
    p.code[2] = 0xEA00_0000 | (call - 0x10) >> 2;
    p.sdram.extend(words(SPARE, &[TO_R8, MOV_PC_LR]));
    let n = same_translated(&p, &POINTS, 5_000);
    // 7 and 1 a call, turn about
    let (sum, turns) = (word(&n, COUNTS + 8), word(&n, COUNTS + 0x20));
    assert!(
        turns > 40 && sum.abs_diff(160 * (turns - 10)) <= 280,
        "{sum} in {turns}"
    );
}

/// A literal of a program in the RAM that the DSP writes at each frame of the codec interface, idle between them: the
/// MCU's blocks run beside the idle DSP, and the next call has what was written.
#[test]
fn a_program_in_the_ram_that_the_dsp_writes_is_run_as_it_stands() {
    // no page that begins with words of the DSP's registers
    let (va, pa) = (0x2050_0000, SPARE + 0x1000);
    let mut m = head(CLIENTS);
    two::release(&mut m);
    m.lit(2, COUNTS).lit(5, va).label("turn");
    calls(&mut m, 40, "round");
    m.op(0xE582_8008).b(0xEA, "turn");
    let mut p = Program::new(m.done());
    p.pages(va, 0, &[page(pa, USER_READS)]);
    // LDR r1, [pc, #4]; ADD r8, r8, r1
    p.sdram.extend(words(pa, &[0xE59F_1004, 0xE088_8001, MOV_PC_LR, 0]));
    let literal = pa + 12;
    p.dsp = two::at_the_codec_with(DSP_CODE, 40, &|a| two::add_one(a, two::dsp_word(literal)));
    let points = [1, 7, 30].map(|n| n * two::FRAME_STEPS + 1_007);
    let [n] = two::same(&|| two::powered(p.build()), [ON], &points);
    let (frames, ran) = (two::own(&n, two::FRAMES), n.mcu_xlat_ran().unwrap());
    assert!(frames > 25 && ran > 50_000, "{ran} in blocks in {frames} frames");
    assert_eq!(word(&n, literal), u32::from(frames));
    assert!(word(&n, COUNTS + 8) > 10_000);
}

/// How one program of the RAM follows another at an address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Next {
    /// Copied to where the last one lay, its page mapped anew.
    Same,
    /// Copied elsewhere.
    Elsewhere,
    /// As `Same`, the page never unmapped but open to User's writes meanwhile.
    Opened,
}

/// Two programs load turn about: copied from a die, mapped, called and unmapped again. Each is found when it is first
/// called, with nothing told, runs in blocks, and leaves none behind.
#[test]
fn programs_come_and_go_at_one_address() {
    for next in [Next::Same, Next::Elsewhere, Next::Opened] {
        let va = 0x2050_0000;
        let mut p = Program::new(Vec::new());
        let table = p.pages(va, 0, &[0]);
        let mut m = head(CLIENTS);
        m.lit(5, va)
            .lit(9, table)
            .lit(10, DIE1 + 0x1000) // the program, the other one 0x1000 on
            .lit(4, SPARE) // its page
            .label("turn")
            .op(0xE1A0_000A) // MOV r0, r10
            .op(0xE1A0_1004) // MOV r1, r4
            .op(0xE3A0_3005) // MOV r3, #5
            .label("copy")
            .op(0xE490_6004) // LDR r6, [r0], #4
            .op(0xE481_6004) // STR r6, [r1], #4
            .op(0xE253_3001)
            .b(0x1A, "copy")
            .lit(0, page(0, USER_READS))
            .op(0xE180_0004) // ORR r0, r0, r4
            .op(0xE589_0000); // STR r0, [r9]
        if next == Next::Opened {
            m.op(EMPTY);
        }
        calls(&mut m, 120, "round");
        m.op(0xE582_8008).op(0xE582_7020);
        if next == Next::Opened {
            m.lit(0, page(0, ALL)).op(0xE180_0004);
        } else {
            m.op(0xE3A0_0000);
        }
        m.op(0xE589_0000).op(EMPTY);
        m.op(0xE22A_AA03); // EOR r10, r10, #0x3000
        if next == Next::Elsewhere {
            m.op(0xE224_4A01); // EOR r4, r4, #0x1000
        }
        m.b(0xEA, "turn");
        p.code = m.done();
        p.nor.extend(words(DIE1 + 0x1000, &adds(TO_R8, 6)));
        p.nor.extend(words(DIE1 + 0x2000, &adds(TO_R7, 6)));
        let n = same_translated(&p, &POINTS, 40_000);
        let (a, b) = (word(&n, COUNTS + 8), word(&n, COUNTS + 0x20));
        assert!(
            a > 2_000 && b > 2_000 && a % 720 == 0 && b % 720 == 0,
            "{next:?}: {a} {b}"
        );
        let mut n = fast(&p, ON);
        run(&mut n, POINTS[POINTS.len() - 1]);
        let said = n.mcu_xlat_report().unwrap();
        let turns = u64::from(a + b) / 720;
        let looks = said_count(&said, " look(s),");
        assert!(looks <= 2 * turns + 4, "{looks} looks in {turns} turns\n{said}");
    }
}

/// The page of a program that went holds data then, and stores there run in blocks as they do anywhere.
#[test]
fn a_program_that_went_leaves_its_page_to_data() {
    let va = 0x2050_0000;
    let mut p = Program::new(Vec::new());
    let table = p.pages(va, 0, &[page(SPARE, USER_READS)]);
    let mut m = head(CLIENTS);
    m.lit(5, va);
    calls(&mut m, 40, "round");
    m.op(0xE3A0_0000)
        .lit(9, table)
        .op(0xE589_0000)
        .op(EMPTY)
        .lit(4, SPARE + 0x100)
        .label("turn");
    counts(&mut m, 40, "count");
    m.op(0xE582_8008).b(0xEA, "turn");
    p.code = m.done();
    p.sdram.extend(words(SPARE, &adds(TO_R8, 6)));
    let n = same_translated(&p, &POINTS, 10_000);
    assert!(word(&n, SPARE + 0x100) > 2_000);
    let mut n = fast(&p, ON);
    run(&mut n, POINTS[POINTS.len() - 1]);
    let said = n.mcu_xlat_report().unwrap();
    let left = said_count(said.split("privileged").nth(1).unwrap(), " side exit(s),");
    assert!(left < 100, "{left} runs left at an access\n{said}");
}

/// When the core is told that a page of a program's own was mapped otherwise.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Turn {
    /// At once.
    Told,
    /// After fifty more calls.
    Late,
    /// The same, with one call alone before the page is mapped otherwise.
    Soon,
    /// At once; the tables lay in a page of code until the program had run a while.
    Paged,
    /// At once; and at each turn ten words are written into the first program's page, beside its code.
    Mail,
}

/// Domain 1's programs run with their domain a manager's.
const OWNER: u32 = CLIENTS | 2 << 2;

/// Two programs take turns at one address, each in a page of the RAM that User may not read by its access bits and that
/// opens by its domain: a system call writes the page's entry, another empties the TLB. r8 counts the calls of the one,
/// r7 those of the other.
fn in_turns(turn: Turn) -> Program {
    let entries = [page(SPARE, PRIVILEGED), page(SPARE + 0x1000, PRIVILEGED)];
    let mut p = Program::new(Vec::new());
    let table = p.pages(PROGRAM, 1, &entries[..1]);
    let mut m = head(OWNER);
    m.lit(5, PROGRAM)
        .lit(9, table)
        .lit(10, entries[0])
        .lit(11, entries[0] ^ entries[1])
        .op(0xE321_F010); // MSR CPSR_c, #0x10
    if turn == Turn::Paged {
        m.lit(4, p.pages(PROGRAM + 0x10_0000, 0, &[page(table & !0xFFF, USER_READS)]));
        calls(&mut m, 200, "first");
        m.op(0xE3A0_0000).op(0xE584_0000).op(0xEF00_0000); // MOV r0, #0; STR r0, [r4]; SWI
    }
    m.label("turn");
    if turn == Turn::Mail {
        m.lit(4, SPARE + 0x800);
        for _ in 0..10 {
            m.op(0xE584_3000); // STR r3, [r4]
        }
    }
    calls(&mut m, if turn == Turn::Soon { 1 } else { 200 }, "round");
    m.op(0xE3A0_0001).op(0xEF00_0000); // MOV r0, #1; SWI
    if matches!(turn, Turn::Late | Turn::Soon) {
        calls(&mut m, 50, "old");
    }
    m.op(0xE3A0_0000).op(0xEF00_0000);
    m.op(0xE582_8008).op(0xE582_7020).b(0xEA, "turn");
    m.label("call")
        .op(0xE350_0000) // CMP r0, #0
        .op(0x102A_A00B) // EORNE r10, r10, r11
        .op(0x1589_A000) // STRNE r10, [r9]
        .op(0x0E08_0F17) // MCREQ p15, 0, r0, c8, c7, 0
        .op(0xE1B0_F00E); // MOVS pc, lr
    let call = m.addr("call");
    p.code = m.done();
    p.code[2] = 0xEA00_0000 | (call - 0x10) >> 2;
    p.sdram.extend(words(SPARE, &adds(TO_R8, 6)));
    p.sdram.extend(words(SPARE + 0x1000, &adds(TO_R7, 6)));
    p
}

/// The part of the report about the program's own side.
fn own_side(n: &Wd2Node) -> String {
    let said = n.mcu_xlat_report().unwrap();
    said.split("mcuxlat   program:").nth(1).unwrap().to_owned()
}

/// A program in pages of its own runs in blocks in User mode, and is the interpreter's with the switch off; with its
/// domain a client's its call faults, and its blocks run on once it is a manager's again.
#[test]
fn a_program_in_pages_of_its_own_runs_in_blocks() {
    let program = |dacr: [u32; 2]| {
        let mut m = head(dacr[0]);
        m.lit(5, PROGRAM)
            .lit(9, dacr[0])
            .lit(10, dacr[0] ^ dacr[1])
            .op(0xE321_F010)
            .label("turn");
        // MOV r3, #40; a fetch's abort goes on after the call
        m.op(0xE3A0_3028)
            .label("round")
            .op(0xE28F_C004) // ADD r12, pc, #4
            .op(0xE1A0_E00F)
            .op(0xE1A0_F005)
            .op(0xE253_3001)
            .b(0x1A, "round")
            .op(0xE582_8008)
            .op(0xEF00_0000) // SWI
            .b(0xEA, "turn");
        m.label("call")
            .op(0xE029_900A) // EOR r9, r9, r10
            .op(0xEE03_9F10); // MCR p15, 0, r9, c3, c0, 0
        for _ in 0..4 {
            m.op(0xE1A0_0000);
        }
        m.op(0xE1B0_F00E); // MOVS pc, lr
        let call = m.addr("call");
        let mut p = Program::new(m.done());
        p.code[2] = 0xEA00_0000 | (call - 0x10) >> 2;
        p.pages(PROGRAM, 1, &[page(SPARE, PRIVILEGED)]);
        p.sdram.extend(words(SPARE, &adds(TO_R8, 40)));
        p
    };
    let open = program([OWNER, OWNER]);
    let n = same_translated(&open, &POINTS, 15_000);
    assert!(word(&n, COUNTS + 8) > 4_000);
    let mut n = fast(&open, &[]);
    assert!(n.set_speed("mcu-xlat.program", false));
    for name in ON {
        assert!(n.set_speed(name, true));
    }
    run(&mut n, POINTS[4]);
    let ran = n.mcu_xlat_ran().unwrap();
    assert!(ran < 3_000, "{ran} with the switch off");
    // closed and open, turn about
    let p = program([OWNER, CLIENTS]);
    let n = same_translated(&p, &POINTS, 5_000);
    assert!(word(&n, ABORTS + 4 + 0x20) > 200, "no call faulted");
    let mut n = fast(&p, ON);
    run(&mut n, POINTS[4]);
    let said = own_side(&n);
    assert_eq!(said_count(&said, " dropped,"), 0, "{said}");
    // closed when it is called first
    let n = same_translated(&program([CLIENTS, OWNER]), &POINTS, 1_000);
    assert!(word(&n, ABORTS + 4 + 0x20) > 200, "no call faulted");
}

/// The first program's blocks stay while the second one runs, which is the interpreter's: nothing is made twice. Its
/// calls before the TLB is emptied run what the TLB holds.
#[test]
fn programs_of_their_own_pages_take_turns_at_one_address() {
    for turn in [Turn::Told, Turn::Late, Turn::Paged, Turn::Mail] {
        let p = in_turns(turn);
        let n = same_translated(&p, &POINTS, 5_000);
        let (a, b) = (word(&n, COUNTS + 8), word(&n, COUNTS + 0x20));
        assert!(a > 1_000 && b > 1_000, "{turn:?}: {a} {b}");
        let mut n = fast(&p, ON);
        run(&mut n, 3 * POINTS[4]);
        let said = own_side(&n);
        assert_eq!(said_count(&said, " dropped,"), 0, "{turn:?}: {said}");
        assert!(said_count(&said, " block(s) made (") < 12, "{turn:?}: {said}");
        assert_eq!(said_count(&said, " program(s) met"), 1, "{turn:?}: {said}");
        assert!(said_count(&said, " turn(s),") > 16, "{turn:?}: {said}");
        assert_eq!(said_count(&said, " page(s) turned to data"), 0, "{turn:?}: {said}");
    }
}

/// A program of twelve pages goes and comes, and data are written to some of its places while it is away, where its code
/// lies or beside it: those pages are let go, with eight of them the program, and stores there run in blocks. Written while
/// it is there, beside its code, its pages stay.
#[test]
fn a_program_that_went_leaves_its_pages_to_data() {
    const PAGES: u32 = 12;
    const WRITES: u32 = 250;
    let cases = [
        (0, PAGES, true, false),
        (0x800, PAGES, true, false),
        (0, 3, false, false),
        (0x800, 3, false, false),
        (0x800, PAGES, false, true),
    ];
    for (at, written, all, there) in cases {
        let mut p = Program::new(Vec::new());
        let entries: Vec<u32> = (0..PAGES).map(|k| page(SPARE + (k << 12), PRIVILEGED)).collect();
        let table = p.pages(PROGRAM, 1, &entries);
        let mut m = head(OWNER);
        m.lit(9, table).op(0xE321_F010).label("turn");
        m.lit(5, PROGRAM).op(0xE3A0_A000 | PAGES).label("page"); // MOV r10, #12
        calls(&mut m, 20, "round");
        m.op(0xE285_5A01) // ADD r5, r5, #0x1000
            .op(0xE25A_A001) // SUBS r10, r10, #1
            .b(0x1A, "page");
        if !there {
            m.op(0xEF00_0000);
        }
        m.lit(4, SPARE + at)
            .op(0xE3A0_A000 | written)
            .label("fill")
            .op(0xE3A0_3000 | WRITES)
            .label("word")
            .op(0xE594_6000)
            .op(0xE584_6000) // STR r6, [r4]
            .op(0xE253_3001)
            .b(0x1A, "word")
            .op(0xE284_4A01) // ADD r4, r4, #0x1000
            .op(0xE25A_A001)
            .b(0x1A, "fill");
        if there {
            m.op(0xEF00_0000);
        }
        m.op(0xEF00_0000)
            .op(0xE582_8008)
            .op(0xE287_7001)
            .op(0xE582_7020)
            .b(0xEA, "turn");
        // each entry a fault's and a page's again, turn about
        m.label("call").op(0xE3A0_1000 | PAGES).label("entry");
        m.op(0xE599_0000) // LDR r0, [r9]
            .op(0xE220_0002) // EOR r0, r0, #2
            .op(0xE489_0004) // STR r0, [r9], #4
            .op(0xE251_1001) // SUBS r1, r1, #1
            .b(0x1A, "entry")
            .op(0xE249_9000 | (4 * PAGES)) // SUB r9, r9, #48
            .op(EMPTY)
            .op(0xE1B0_F00E);
        let call = m.addr("call");
        p.code = m.done();
        p.code[2] = 0xEA00_0000 | (call - 0x10) >> 2;
        for k in 0..PAGES {
            p.sdram.extend(words(SPARE + (k << 12), &adds(TO_R8, 6)));
        }
        let points = [9_973, 40_009, 80_021, 120_011];
        let n = same_translated(&p, &points, 50_000);
        let turns = u64::from(word(&n, COUNTS + 0x20));
        assert!(turns > 3, "{turns}");
        let mut n = fast(&p, ON);
        let case = format!("{at:#x} {written} there {there}");
        run(&mut n, points[1]);
        let early = own_side(&n);
        run(&mut n, points[3]);
        let (own, said) = (own_side(&n), n.mcu_xlat_report().unwrap());
        let data = |own: &str| said_count(own, " page(s) turned to data");
        if all {
            assert!(data(&own) >= 8, "{case}: {own}");
            assert!(said_count(&own, " program(s) met") > 1, "{case}: {own}");
        } else if there {
            assert_eq!(data(&own), 0, "{case}: {own}");
            assert_eq!(said_count(&own, " program(s) met"), 1, "{case}: {own}");
            // each store beside its code leaves the block there
            continue;
        } else {
            // each of the three once, and once more after the many calls that take it again
            assert_eq!(data(&early), 3, "{case}: {early}");
            assert!(data(&own) <= 6, "{case}: {own}");
            assert_eq!(said_count(&own, " program(s) met"), 1, "{case}: {own}");
        }
        assert!(
            said_count(&said, " code write(s),") <= 8 * (turns + 1),
            "{case}: {said}"
        );
        let left = said_count(said.split("mcuxlat   User:").nth(1).unwrap(), " side exit(s),");
        let most = if all { 600 * (turns + 1) } else { 600 + 50 * turns };
        assert!(left < most, "{case}: {left} runs left at an access\n{said}");
    }
}

/// A page called first while the core still holds what it was mapped to before is taken for no program's: what runs is what
/// the TLB holds.
#[test]
fn a_page_of_its_own_is_run_as_the_core_holds_it() {
    let n = same_translated(&in_turns(Turn::Soon), &POINTS, 1_000);
    let (a, b) = (word(&n, COUNTS + 8), word(&n, COUNTS + 0x20));
    assert!(a > 1_000 && b > 1_000, "{a} {b}");
}

/// A program whose system call puts the other one in its place goes on in that one's code.
#[test]
fn a_program_that_gives_its_place_away_goes_on_in_the_other() {
    let entries = [page(SPARE, PRIVILEGED), page(SPARE + 0x1000, PRIVILEGED)];
    let mut p = Program::new(Vec::new());
    let table = p.pages(PROGRAM, 1, &entries[..1]);
    let mut m = head(OWNER);
    m.lit(5, PROGRAM)
        .lit(9, table)
        .lit(10, entries[0])
        .lit(11, entries[0] ^ entries[1])
        .op(0xE321_F010)
        .label("turn");
    calls(&mut m, 40, "round");
    m.op(0xE582_8008).op(0xE582_7020).b(0xEA, "turn");
    // EOR r10, r10, r11; STR r10, [r9]; the TLB emptied; MOVS pc, lr
    m.label("call")
        .op(0xE02A_A00B)
        .op(0xE589_A000)
        .op(EMPTY)
        .op(0xE1B0_F00E);
    let call = m.addr("call");
    p.code = m.done();
    p.code[2] = 0xEA00_0000 | (call - 0x10) >> 2;
    for (at, add) in [(SPARE, TO_R8), (SPARE + 0x1000, TO_R7)] {
        p.sdram.extend(words(at, &[add, 0xEF00_0000, add, MOV_PC_LR]));
    }
    let n = same_translated(&p, &POINTS, 1_000);
    let (a, b) = (word(&n, COUNTS + 8), word(&n, COUNTS + 0x20));
    assert!(a > 1_000 && a == b, "one of each a call: {a} {b}");
}

/// Two processes with a program each at one address, in pages that open by their domain.
#[test]
fn a_process_has_a_program_of_its_own() {
    let code = 0x0190_0000;
    let mut p = Program::new(Vec::new());
    p.section(DIE1, 0, 0);
    p.pages(code, 1, &[page(SPARE, PRIVILEGED)]);
    p.pages(DIE1 | code, 1, &[page(SPARE + 0x1000, PRIVILEGED)]);
    let mut m = head(OWNER);
    m.lit(5, code)
        .op(0xE3A0_9000) // MOV r9, #0
        .op(0xE321_F010)
        .label("turn");
    for name in ["first", "second"] {
        calls(&mut m, 40, name);
        m.op(0xEF00_0000);
    }
    m.op(0xE582_8008).op(0xE582_7020).b(0xEA, "turn");
    m.label("call")
        .op(0xE229_9402) // EOR r9, r9, #0x0200_0000
        .op(0xEE0D_9F10); // MCR p15, 0, r9, c13, c0, 0
    for _ in 0..4 {
        m.op(0xE1A0_0000);
    }
    m.op(0xE1B0_F00E);
    let call = m.addr("call");
    p.code = m.done();
    p.code[2] = 0xEA00_0000 | (call - 0x10) >> 2;
    p.sdram.extend(words(SPARE, &adds(TO_R8, 6)));
    p.sdram.extend(words(SPARE + 0x1000, &adds(TO_R7, 6)));
    let n = same_translated(&p, &POINTS, 5_000);
    let (a, b) = (word(&n, COUNTS + 8), word(&n, COUNTS + 0x20));
    assert!(a > 1_000 && a == b, "{a} {b}");
}

/// A state loaded into a node that has blocks of the one program, and such a node's translator given to one that stands in
/// that state: whichever program lies at the address there is the one that runs.
#[test]
fn a_program_of_its_own_pages_is_the_one_of_the_state_loaded() {
    const EACH: u64 = 701;
    let p = in_turns(Turn::Told);
    let mut slow = p.build();
    let mut to = |k: u64| {
        run(&mut slow, k * EACH);
        let both = [COUNTS + 8, COUNTS + 0x20].map(|at| word(&slow, at));
        (state(&mut slow), both)
    };
    let states: Vec<_> = (1..=10).map(&mut to).collect();
    let [a, b] = states[9].1;
    assert!(a > 1_000 && b > 1_000, "{a} {b}");
    let at = |k: u64| {
        let mut n = fast(&p, ON);
        run(&mut n, k * EACH);
        n
    };
    for (k, next) in (1..).zip(&states[1..]) {
        let mut n = at(1);
        restore(&mut n, &states[k as usize - 1].0);
        run(&mut n, (k + 1) * EACH);
        alike(&next.0, &mut n, &format!("state {k} loaded"));
        let (mut n, mut other) = (at(k), at(1));
        assert!(n.put_xlat_caches(other.take_xlat_caches().unwrap()).is_ok());
        run(&mut n, (k + 1) * EACH);
        alike(&next.0, &mut n, &format!("another's translator at state {k}"));
    }
}

/// A program that stays away makes room: the next one's code runs in blocks, and none of the first's is left.
#[test]
fn a_program_that_stays_away_makes_room_for_the_next() {
    let mut p = Program::new(Vec::new());
    let table = p.pages(PROGRAM, 1, &[page(SPARE, PRIVILEGED)]);
    let mut m = head(OWNER);
    m.lit(5, PROGRAM)
        .lit(9, table)
        .lit(10, page(SPARE + 0x1000, PRIVILEGED))
        .op(0xE321_F010);
    calls(&mut m, 200, "first");
    m.op(0xEF00_0000).label("turn");
    calls(&mut m, 200, "next");
    m.op(0xE582_8008).op(0xE582_7020).b(0xEA, "turn");
    // STR r10, [r9]; the TLB emptied; MOVS pc, lr
    m.label("call").op(0xE589_A000).op(EMPTY).op(0xE1B0_F00E);
    let call = m.addr("call");
    p.code = m.done();
    p.code[2] = 0xEA00_0000 | (call - 0x10) >> 2;
    p.sdram.extend(words(SPARE, &adds(TO_R8, 6)));
    p.sdram.extend(words(SPARE + 0x1000, &adds(TO_R7, 6)));
    let away = McuXlatSetup {
        program: 50_000,
        ..here(4)
    };
    let mut slow = p.build();
    let mut n = fast(&p, &[]);
    n.set_mcu_xlat(McuXlatMode::On, away).unwrap();
    for at in [2_003, 20_011, 60_013, 120_011] {
        run(&mut slow, at);
        run(&mut n, at);
        alike(&state(&mut slow), &mut n, &format!("step {at}"));
    }
    let said = own_side(&n);
    assert_eq!(said_count(&said, " program(s) met"), 2, "{said}");
    assert!(said_count(&said, " dropped,") > 0, "{said}");
    assert!(said_count(&said, " instruction(s), ") > 100_000, "{said}");
}

/// A program writes its own code, which its domain lets it: the next call runs what is there.
#[test]
fn a_program_that_writes_its_own_pages_is_run_as_it_stands() {
    let mut m = head(OWNER);
    m.lit(5, PROGRAM).lit(10, TO_R8).op(0xE321_F010).label("turn");
    calls(&mut m, 40, "round");
    m.op(0xE582_8008)
        .op(0xE22A_A006) // EOR r10, r10, #6
        .op(0xE585_A000) // STR r10, [r5]
        .op(0xE287_7001)
        .op(0xE582_7020)
        .b(0xEA, "turn");
    let mut p = Program::new(m.done());
    p.pages(PROGRAM, 1, &[page(SPARE, PRIVILEGED)]);
    p.sdram.extend(words(SPARE, &[TO_R8, MOV_PC_LR]));
    let n = same_translated(&p, &POINTS, 5_000);
    let (sum, turns) = (word(&n, COUNTS + 8), word(&n, COUNTS + 0x20));
    assert!(turns > 40 && sum.abs_diff(160 * turns) <= 280, "{sum} in {turns}");
    let mut n = fast(&p, ON);
    run(&mut n, POINTS[4]);
    let said = own_side(&n);
    assert_eq!(said_count(&said, " page(s) turned to data"), 0, "{said}");
}

/// The program's code written by a system call's blocks by way of the RAM's own address, from before its page is taken up:
/// each call runs what is there. With another page of code mapped elsewhere at each turn too, which is long then, so that
/// the tables are looked at again.
#[test]
fn a_program_s_own_page_is_seen_to_be_written_from_the_other_side() {
    for moves in [false, true] {
        let entries = [page(SPARE + 0x1000, USER_READS), page(SPARE + 0x2000, USER_READS)];
        let mut p = Program::new(Vec::new());
        p.pages(PROGRAM, 1, &[page(SPARE, PRIVILEGED)]);
        let other = p.pages(PROGRAM + 0x10_0000, 0, &entries[..1]);
        let mut m = head(OWNER);
        m.lit(4, SPARE)
            .lit(5, PROGRAM)
            .lit(6, TO_R8)
            .lit(9, other)
            .lit(10, entries[0])
            .lit(11, entries[0] ^ entries[1])
            .op(0xE321_F010)
            .label("turn");
        // #1024
        let (each, points) = if moves {
            (0xB01, POINTS.map(|at| 10 * at))
        } else {
            (5, POINTS)
        };
        calls(&mut m, each, "round");
        m.op(0xEF00_0000)
            .op(0xE582_8008)
            .op(0xE287_7001)
            .op(0xE582_7020)
            .b(0xEA, "turn")
            .label("call");
        if moves {
            // EOR r10, r10, r11; STR r10, [r9]
            m.op(0xE02A_A00B).op(0xE589_A000).op(EMPTY);
        }
        m.op(0xE226_6006) // EOR r6, r6, #6
            .op(0xE3A0_3014) // MOV r3, #20
            .label("write")
            .op(0xE584_6000) // STR r6, [r4]
            .op(0xE253_3001)
            .b(0x1A, "write")
            .op(0xE1B0_F00E);
        let call = m.addr("call");
        p.code = m.done();
        p.code[2] = 0xEA00_0000 | (call - 0x10) >> 2;
        p.sdram.extend(words(SPARE, &[TO_R8, MOV_PC_LR]));
        let n = same_translated(&p, &points, 5_000);
        // 1 and 7 a call, turn about
        let (sum, turns) = (word(&n, COUNTS + 8), word(&n, COUNTS + 0x20));
        let calls = if moves { 1024 } else { 5 };
        assert!(
            turns > 20 && sum.abs_diff(4 * calls * turns) <= 7 * calls,
            "{moves}: {sum} in {turns}"
        );
    }
}

/// Domains closed and opened with the TLB as it is: a loop over a closed one's page faults at every access, a call into
/// a closed one's code at its first instruction.
#[test]
fn a_closed_domain_faults() {
    let (data, code) = (0x2030_0000, 0x2040_0000);
    let mut p = Program::new(Vec::new());
    p.pages(data, 2, &[page(SPARE, ALL)]);
    p.pages(code, 3, &[page(DIE1 + 0x1000, ALL)]);
    p.nor = vec![(DIE1 + 0x1000, 0xE287_7001), (DIE1 + 0x1004, MOV_PC_LR)];
    let mut m = head(CLIENTS);
    m.lit(4, data).lit(5, code).label("turn");
    // open, the data's closed, the code's closed
    let turns = [
        (CLIENTS, "open", "there"),
        (CLIENTS & !(3 << 4), "closed", "still"),
        (CLIENTS & !(3 << 6), "again", "gone"),
    ];
    for (dacr, a, b) in turns {
        m.lit(0, dacr).op(DOMAINS);
        for _ in 0..4 {
            m.op(0xE1A0_0000);
        }
        counts(&mut m, 12, a);
        // MOV r3, #12; a fetch's abort goes on after the call
        m.op(0xE3A0_300C)
            .label(b)
            .op(0xE28F_C004) // ADD r12, pc, #4
            .op(0xE1A0_E00F)
            .op(0xE1A0_F005)
            .op(0xE253_3001)
            .b(0x1A, b);
    }
    m.op(0xE582_7020).op(0xE289_9001).op(0xE582_900C).b(0xEA, "turn"); // the turns, r9
    p.code = m.done();
    let n = same_translated(&p, &POINTS, 10_000);
    let at = |a| word(&n, a);
    let turns = at(COUNTS + 12);
    assert!(turns > 20, "{turns}");
    assert_eq!(at(COUNTS + 0x20), 24 * turns, "the calls that got there");
    assert!(at(ABORTS + 0x20).abs_diff(24 * turns) <= 24 && at(ABORTS + 0x24).abs_diff(12 * turns) <= 12);
}

/// Two processes over the same virtual addresses: each has its own data and its own code there.
#[test]
fn a_process_has_its_own_pages() {
    // the second process's low 32 MiB: the first's own code, but for the megabytes that differ
    let (data, code) = (0x0180_0000, 0x0190_0000);
    let mut p = Program::new(Vec::new());
    p.section(DIE1, 0, 0)
        .section(data, SPARE, 0)
        .section(DIE1 | data, SPARE + 0x10_0000, 0);
    p.pages(code, 0, &[page(DIE2 + 0x1000, ALL)]);
    p.pages(DIE1 | code, 0, &[page(DIE2 + 0x2000, ALL)]);
    p.nor = vec![
        (DIE2 + 0x1000, 0xE287_7001),
        (DIE2 + 0x1004, MOV_PC_LR),
        (DIE2 + 0x2000, 0xE289_9001),
        (DIE2 + 0x2004, MOV_PC_LR),
    ];
    let mut m = head(CLIENTS);
    m.lit(4, data).lit(5, code).label("turn");
    for (process, a, b) in [(DIE1, "second", "its"), (0, "first", "own")] {
        m.lit(0, process).op(PROCESS);
        for _ in 0..4 {
            m.op(0xE1A0_0000);
        }
        counts(&mut m, 25, a);
        calls(&mut m, 25, b);
    }
    m.op(0xE582_7020).op(0xE582_900C).b(0xEA, "turn");
    p.code = m.done();
    let n = same_translated(&p, &POINTS, 10_000);
    for at in [COUNTS + 0x20, COUNTS + 12, SPARE, SPARE + 0x10_0000] {
        assert!(word(&n, at) > 200, "{at:#x}: {}", word(&n, at));
    }
}

/// A breakpoint inside a block stops the core before its instruction, each time; one that nobody meets leaves the blocks
/// to run.
#[test]
fn a_breakpoint_in_a_block_stops_there() {
    let mut m = head(CLIENTS);
    m.lit(4, COUNTS + 0x100).label("turn");
    counts(&mut m, 200, "round");
    m.b(0xEA, "turn");
    let at = m.addr("round") + 8;
    stops_at(&Program::new(m.done()), at);
}

/// One set where the runs go on with the last checks' word, at the instruction after a device's read and at the next.
#[test]
fn a_breakpoint_after_a_device_s_read_stops_there() {
    let (p, turn) = asks();
    for at in [turn + 4, turn + 8] {
        stops_at(&p, at);
    }
}

/// The program stops before the instruction at `at` as the steps do, forty times, once a breakpoint is set there.
#[track_caller]
fn stops_at(p: &Program, at: u32) {
    let mut nodes = [p.build(), stretched(p), fast(p, ON), fast(p, CHECK)];
    let mut met = nodes.each_mut().map(|n| {
        // one no instruction meets leaves the blocks to run
        assert!(n.break_at(COUNTS));
        run(n, 3_001);
        assert!(n.break_at(at));
        let ran = n.mcu_xlat_ran();
        let mut met = Vec::new();
        for _ in 0..400 {
            if met.len() == 40 {
                break;
            }
            let p = n.run_plain(AgentId(0), 9_000, &[]);
            let stopped = if p.steps == 0 {
                let b = Time(n.clock().now.0 + TIME_BASE.master_hz() / TIME_BASE.step_hz());
                let exit = n.run_agent(AgentId(0), b);
                n.device_phase(b);
                exit == RunExit::Breakpoint { pc: u64::from(at) }
            } else {
                p.tail
            };
            if stopped {
                assert_eq!(n.core().pc(), at);
                met.push((n.clock().steps, n.core().count(), n.core().regs().r));
            }
        }
        (met, ran)
    });
    let want = core::mem::take(&mut met[0].0);
    assert_eq!(want.len(), 40);
    for (i, (m, ran)) in met.iter().enumerate().skip(1) {
        assert_eq!(ran.map(|n| n > 1_000), (i > 1).then_some(true));
        assert_eq!(*m, want, "run {i}");
    }
}

/// Nothing of the translator is in the state: one saved with it on goes on with it off as the steps do, one saved with
/// it off goes on with it on; and a node whose blocks hold the flash as it was goes on from a state in which it was
/// written since.
#[test]
fn a_state_goes_from_one_to_the_other() {
    let p = writes(DIE2, Written::Code, false);
    let mut slow = p.build();
    run(&mut slow, 1_501);
    let early = state(&mut slow);
    run(&mut slow, 6_007);
    let late = state(&mut slow);
    run(&mut slow, 12_007);
    let end = state(&mut slow);

    for more in [ON, CHECK] {
        let mut on = fast(&p, more);
        run(&mut on, 1_501);
        alike(&early, &mut on, "saved with the translator on");
        let saved = state(&mut on);
        let mut off = p.build();
        restore(&mut off, &saved);
        run(&mut off, 6_007);
        alike(&late, &mut off, "saved on, gone on with off");
        // its blocks are the early flash's
        let ran = on.mcu_xlat_ran().unwrap();
        assert!(ran > 100, "{ran}");
        restore(&mut on, &late);
        run(&mut on, 12_007);
        alike(&end, &mut on, "a later state in a node with blocks");
        let mut fresh = fast(&p, more);
        restore(&mut fresh, &early);
        run(&mut fresh, 12_007);
        alike(&end, &mut fresh, "saved off, gone on with on");
    }
}

/// A translator its executor cannot be made for: the node interprets, says why at the MCU's slot, and says it no more
/// once one is set.
#[test]
fn a_refused_translator_is_said_until_one_is_set() {
    use ngfxe_emu_core::inspect::names;
    use ngfxe_emu_core::{Inspect, Inspection};
    let p = writes(DIE2, Written::Code, false);
    let mut n = p.build();
    let said = |n: &Wd2Node| match n.inspect("wd2.mcu", names::XLAT_REFUSED) {
        Some(Inspection::Text(t)) => Some(t),
        _ => None,
    };
    let listed = |n: &Wd2Node| {
        let mut all = Vec::new();
        n.inspectors(&mut all);
        all.iter().any(|i| i.name == names::XLAT_REFUSED)
    };
    assert_eq!((said(&n), listed(&n)), (None, false), "none asked for");
    let none_such = McuXlatSetup {
        opt_level: Some("none such"),
        ..McuXlatSetup::default()
    };
    let why = n.set_mcu_xlat(McuXlatMode::On, none_such).unwrap_err();
    assert_eq!(n.mcu_xlat_mode(), McuXlatMode::Off);
    assert_eq!((said(&n), listed(&n)), (Some(why), true));
    n.set_mcu_xlat(McuXlatMode::On, McuXlatSetup::default()).unwrap();
    assert_eq!((said(&n), listed(&n)), (None, false));
}

/// The program on a node whose translator makes its blocks here after `hot` meetings, warmed from `kept`.
fn warmed(p: &Program, mode: McuXlatMode, hot: u32, kept: Option<&[u8]>) -> Wd2Node {
    let mut n = fast(p, &[]);
    n.set_mcu_xlat(mode, here(hot)).unwrap();
    if let Some(b) = kept {
        assert!(n.warm_xlat(b), "the same firmware's");
    }
    n
}

fn here(hot: u32) -> McuXlatSetup {
    McuXlatSetup {
        hot,
        here: true,
        ..McuXlatSetup::default()
    }
}

/// A routine in the second die, called again and again.
fn calling(code: [u32; 3]) -> Program {
    let mut m = head(CLIENTS);
    m.lit(5, DIE1 + 0x1000).label("turn");
    calls(&mut m, 30, "round");
    m.op(0xE582_8008).b(0xEA, "turn");
    let mut p = Program::new(m.done());
    p.nor = (DIE1 + 0x1000..).step_by(4).zip(code).collect();
    p
}

/// A run's profile given to a second node: the MCU's blocks are made at their first meetings, where without it none
/// would be, and the machine is the same; a translator turned off leaves its list to the next.
#[test]
fn a_kept_list_makes_a_later_node_s_blocks_at_their_first_meeting() {
    const NEVER: u32 = 60_000;
    // a routine called again and again: it and the way back are blocks of their own, met again after any point
    let p = calling([0xE288_8001, 0xE287_7001, MOV_PC_LR]);
    let mut first = warmed(&p, McuXlatMode::On, 1, None);
    run(&mut first, POINTS[4]);
    let kept = first.xlat_profile().unwrap();
    let mut cold = warmed(&p, McuXlatMode::On, NEVER, None);
    let mut warm = warmed(&p, McuXlatMode::On, NEVER, Some(&kept));
    for turn in 1..=2 {
        for n in [&mut cold, &mut warm] {
            run(n, turn * POINTS[4]);
        }
        let ran = warm.mcu_xlat_ran().unwrap();
        assert!(ran > 10_000, "{ran}\n{}", warm.mcu_xlat_report().unwrap());
        assert_eq!(cold.mcu_xlat_ran(), Some(0));
        alike(&state(&mut cold), &mut warm, "warm");
        warm.set_mcu_xlat(McuXlatMode::Off, here(NEVER)).unwrap();
        warm.set_mcu_xlat(McuXlatMode::On, here(NEVER)).unwrap();
    }
}

/// A kept list's block is made ahead of the first meeting: a routine called once after thousands of another's calls has
/// its making handed off before its first, and the machine is the same all along.
#[test]
#[allow(clippy::disallowed_methods)] // a test's own compiler thread: the host's, in a test only
fn a_kept_list_s_blocks_are_made_ahead_by_a_later_node() {
    // more meetings than a count holds
    const NEVER: u32 = 70_000;
    let mut m = head(CLIENTS);
    m.lit(5, DIE1 + 0x1000).lit(9, DIE1 + 0x2000).label("turn");
    m.op(0xE3A0_A0FA).label("many"); // MOV r10, #250
    calls(&mut m, 255, "round");
    m.op(0xE25A_A001).b(0x1A, "many"); // SUBS r10, r10, #1
    m.op(0xE1A0_E00F) // MOV lr, pc
        .op(0xE1A0_F009) // MOV pc, r9
        .op(0xE582_8008)
        .b(0xEA, "turn");
    let mut p = Program::new(m.done());
    p.nor = vec![
        (DIE1 + 0x1000, 0xE288_8001),
        (DIE1 + 0x1004, MOV_PC_LR),
        (DIE1 + 0x2000, 0xE288_8002),
        (DIE1 + 0x2004, MOV_PC_LR),
    ];
    let mut first = warmed(&p, McuXlatMode::On, 1, None);
    run(&mut first, 100 * POINTS[4]);
    let kept = first.xlat_profile().unwrap();
    let mut cold = warmed(&p, McuXlatMode::On, NEVER, None);
    p.accel = Accel::new(Some(Spawner::new(|job| {
        std::thread::spawn(job);
    })));
    let mut warm = fast(&p, &[]);
    let away = McuXlatSetup {
        hot: NEVER,
        ..McuXlatSetup::default()
    };
    warm.set_mcu_xlat(McuXlatMode::On, away).unwrap();
    assert!(warm.warm_xlat(&kept));
    let ahead = |n: &Wd2Node| {
        let said = n.mcu_xlat_report().unwrap();
        said_count(&said[said.find("privileged").unwrap()..], " of them ahead")
    };
    // a turn of the list's comes 256 times a second
    let mut after = 0;
    for turn in 1..=100 {
        for n in [&mut cold, &mut warm] {
            run(n, turn * POINTS[4]);
        }
        alike(&state(&mut cold), &mut warm, &format!("turn {turn}"));
        after += u32::from(ahead(&warm) > 0);
        if after > 20 {
            return;
        }
    }
    panic!(
        "none made ahead:\n{}\n{}",
        first.mcu_xlat_report().unwrap(),
        warm.mcu_xlat_report().unwrap()
    );
}

/// Lists that do not fit, taken for the firmware's own: another program's at the same addresses, and one whose code its
/// run wrote after. Their entries are found unlike the code, every section is the interpreter's at each of several points,
/// and the lockstep finds nothing.
#[test]
fn a_list_of_other_code_changes_nothing() {
    // ADD r8, r8, #1; ADD r7, r7, #1, or SUB r8, r8, #2 and back
    let one = calling([0xE288_8001, 0xE287_7001, MOV_PC_LR]);
    let other = calling([0xE248_8002, MOV_PC_LR, 0xE1A0_0000]);
    let written = writes(DIE2, Written::Code, false);
    for (from, to) in [(&one, &other), (&other, &one), (&written, &written)] {
        let mut first = warmed(from, McuXlatMode::On, 1, None);
        run(&mut first, POINTS[4]);
        let kept = first.xlat_profile().unwrap();
        let mut slow = to.build();
        let mut warm = [McuXlatMode::On, McuXlatMode::Check].map(|m| warmed(to, m, 40, Some(&kept)));
        for at in POINTS {
            run(&mut slow, at);
            let want = state(&mut slow);
            for n in &mut warm {
                run(n, at);
                alike(&want, n, &format!("step {at}"));
            }
        }
        assert_eq!(warm[1].mcu_xlat_checks().unwrap().1, 0);
        let said = warm[0].mcu_xlat_report().unwrap();
        let of = |what: &str| -> u32 {
            let lines = said
                .lines()
                .filter_map(|l| l.split(what).next().filter(|b| b.len() < l.len()));
            lines.filter_map(|b| b.rsplit(' ').next()?.parse::<u32>().ok()).sum()
        };
        assert!(of(" of its entries unlike") > 0 && of(" made by a list") > 0, "{said}");
    }
}

/// The keys of the MCU's lists in a node's profile, both sides'.
fn listed_keys(n: &Wd2Node) -> Vec<u32> {
    let kept = n.xlat_profile().unwrap();
    let at = kept.windows(4).position(|w| w == b"XLM1").unwrap();
    let lists = ngfxe_xlat_arm::dispatch::listed::lists_of::<2>(&kept[at..]);
    lists.iter().flatten().map(|e| e.key & !1).collect()
}

/// A program loaded into the RAM is on no list, since another one can lie there at the next start, and the code in the
/// flash that calls it is; a list that names it nevertheless, as one of the same code in the flash does, is not heeded.
#[test]
fn a_program_in_the_ram_is_kept_on_no_list() {
    let there = |k: &u32| (PROGRAM..PROGRAM + 0x400).contains(k);
    let of = |at: u32, hot: u32, kept: Option<&[u8]>| {
        let mut n = warmed(&called_at(at, 0x10, USER_READS, 0), McuXlatMode::On, hot, kept);
        run(&mut n, POINTS[4]);
        let ran = n.mcu_xlat_ran().unwrap();
        (listed_keys(&n), ran, n)
    };
    let (keys, all, _) = of(SPARE, 1, None);
    assert!(all > 10_000 && !keys.is_empty(), "it runs in blocks: {all}");
    assert!(!keys.iter().any(there), "{keys:x?}");
    let (keys, _, flash) = of(DIE1 + 0x1000, 1, None);
    assert!(keys.iter().any(there), "{keys:x?}");
    let (keys, ran, warm) = of(SPARE, 60_000, Some(&flash.xlat_profile().unwrap()));
    let said = warm.mcu_xlat_report().unwrap();
    assert!((1..all / 2).contains(&ran), "its caller alone: {ran} of {all}\n{said}");
    assert!(!keys.iter().any(there), "{keys:x?}");
}
