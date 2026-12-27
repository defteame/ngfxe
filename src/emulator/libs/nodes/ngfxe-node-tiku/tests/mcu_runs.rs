// SPDX-License-Identifier: MPL-2.0

//! The MCU's fast runs against the step-by-step machine, on programs made here: the stretch (the MCU's instructions of
//! many steps in one run of the core) and the translator, whose blocks run in it. Each program runs on a machine that
//! takes one run of the core a step and on the fast ones, and every section's bytes are the same at each of several
//! points. The translator's lockstep runs each program too. Each program first selects the PLL as the MCU's clock, as
//! the firmware does ([`PLL`]); the switch itself is [`the_mcu_starts_on_its_reset_clock_and_switches_at_brain_s_bit`]'s.

mod support;

use support::asm::Asm;

use ngfxe_desc::ResolvedNode;
use ngfxe_emu_core::build::{Accel, LaidMedia, LaidMedium, NodeBuildOptions};
use ngfxe_emu_core::surface::PhoneIo;
use ngfxe_emu_core::{AgentId, Node, StepNode, Time};
use ngfxe_emu_instruments::probe::{ProbeConfig, Probes};
use ngfxe_emu_state::{Visitor, save};
use ngfxe_node_tiku::levers::{MCU_STRETCH, MCU_WAIT, MCU_XLAT};
use ngfxe_node_tiku::mcu_wait::McuWaitStats;
use ngfxe_node_tiku::mcu_xlat::{McuXlatMode, McuXlatSetup};
use ngfxe_node_tiku::watch::{Access, WatchMode};
use ngfxe_node_tiku::{ENTRY, NODE, NOR_SLOT, TIME_BASE, TikuBuilder, TikuNode, TikuOptions, board_facts};
use ngfxe_products_tiku::products::rh12::RH12_0660;

const TPS: u64 = TIME_BASE.master_hz() / TIME_BASE.step_hz();
/// Timer0: its mode at 4, its count at 0x10 (`ngfxe_ip_wd2::timer`).
const TIMER0: u32 = 0x0C3C_0000;
/// The memory interface (`ngfxe_ip_tiku::tc`).
const TC: u32 = 0x0800_0000;
/// BRAIN's `SCR.SET`: bit 0 selects the PLL as the MCU's clock.
const SCR_SET: u32 = 0x0C3A_0004;

/// What every program here runs first: `SCR.SET` ← 1, the PLL selected (r11 and r12 left as it leaves them).
const PLL: [u32; 5] = [
    0xE59F_C008, // LDR r12, [pc, #8]: SCR.SET
    0xE3A0_B001, // MOV r11, #1
    0xE58C_B000, // STR r11, [r12]
    0xEA00_0000, // B over the literal
    SCR_SET,
];

/// A die with `code` at the entry, after [`PLL`].
fn build(code: &[u32]) -> TikuNode {
    build_with(code, &[])
}

/// A die with `code` at the entry, after [`PLL`], and each `(address, word)` of `extra` (a vector's branch) in it.
fn build_with(code: &[u32], extra: &[(u32, u32)]) -> TikuNode {
    let mut all = PLL.to_vec();
    all.extend_from_slice(code);
    build_raw_with(&all, extra)
}

/// A die with `code` at the entry, the MCU on its reset clock until the code selects the PLL.
fn build_raw(code: &[u32]) -> TikuNode {
    build_raw_with(code, &[])
}

/// A die with `code` at the entry and each `(address, word)` of `extra` in it or, past its end, in the SDRAM, the MCU on
/// its reset clock until the code selects the PLL.
fn build_raw_with(code: &[u32], extra: &[(u32, u32)]) -> TikuNode {
    let r = ResolvedNode::of(&RH12_0660, NODE).unwrap();
    let mut die = vec![0xFF; board_facts(&r).unwrap().nor_bytes];
    for (k, w) in code.iter().enumerate() {
        die[ENTRY as usize + 4 * k..][..4].copy_from_slice(&w.to_le_bytes());
    }
    let (in_die, in_sdram): (Vec<_>, Vec<_>) = extra.iter().partition(|(at, _)| (*at as usize) < die.len());
    for (at, w) in in_die {
        die[at as usize..][..4].copy_from_slice(&w.to_le_bytes());
    }
    let mut media = LaidMedia::default();
    media.media.push(LaidMedium {
        slot: NOR_SLOT,
        bytes: die.into_boxed_slice(),
    });
    let mut n = TikuBuilder::build(
        &r,
        &NodeBuildOptions::default(),
        &TikuOptions::default(),
        support::Quiet::off(),
        media,
        &Accel::default(),
    )
    .unwrap();
    let f = n.fab_mut();
    // an erase within the points a program is compared at
    f.d.nor.nor.cfg.t_erase = 40_000;
    for (at, w) in in_sdram {
        let r = f.view.region(f.view.region_at(at).unwrap()).unwrap();
        let b = r.backing.unwrap();
        let k = (b.offset + at - r.base) as usize;
        f.stores.bytes_mut(b.store)[k..][..4].copy_from_slice(&w.to_le_bytes());
    }
    n
}

/// The SDRAM's address on the board.
fn sdram() -> u32 {
    let n = build(&[]);
    let f = n.fab();
    f.view
        .regions()
        .iter()
        .find(|r| r.backing.is_some_and(|b| b.store == f.ids.sdram))
        .unwrap()
        .base
}

/// Runs to step `until` as the machine does: the node's plain batch, else the general step, its printed lines taken after
/// each: those lines.
fn run(n: &mut TikuNode, until: u64) -> Vec<ngfxe_emu_core::DiagEvent> {
    let mut lines = Vec::new();
    while n.clock().steps < until {
        let p = n.run_plain(AgentId(0), until, &[]);
        assert!(p.halt.is_none(), "no DSP runs here");
        if p.steps == 0 {
            let b = Time(n.clock().now.0 + TPS);
            let _ = n.run_agent(AgentId(0), b);
            n.device_phase(b);
        }
        assert_eq!(n.take_stop(), None);
        n.take_diags(&mut lines);
    }
    assert_eq!(n.clock().steps, until);
    assert_eq!(n.clock().now.0, until * TPS);
    lines
}

/// One section of the node.
struct Section<'a>(&'a mut TikuNode, usize);

impl ngfxe_emu_state::Visit for Section<'_> {
    fn visit(&mut self, v: &mut dyn Visitor) {
        self.0.visit_section(self.1, v);
    }
}

/// Every section's bytes, by name.
fn state(n: &mut TikuNode) -> Vec<(String, Vec<u8>)> {
    let names: Vec<String> = n.sections().iter().map(|d| format!("{:?}", d.name)).collect();
    names
        .into_iter()
        .enumerate()
        .map(|(i, name)| {
            let bytes = save("test", &mut Section(n, i)).unwrap();
            (name, bytes)
        })
        .collect()
}

/// The points a program is compared at. Odd ones, so a run ends in the middle of things.
const POINTS: [u64; 5] = [1_003, 9_999, 30_011, 60_001, 120_007];

/// Blocks made on the machine's thread at the second meeting.
const SOON: McuXlatSetup = McuXlatSetup {
    hot: 2,
    here: true,
    stands: 0,
    follow: 2,
    resumes: true,
    decline: 0,
    makings: 0,
};

/// `code` on the step-by-step machine and on the fast ones, the same at every point; the counts of register `reg`'s
/// values met there, so a test can ask that its program did something.
fn same(code: &[u32], reg: usize) -> Vec<u32> {
    let mut slow = build(code);
    assert!(slow.set_speed(MCU_XLAT, false) && slow.set_speed(MCU_STRETCH, false));
    let mut want = Vec::new();
    let mut seen = Vec::new();
    for &p in &POINTS {
        run(&mut slow, p);
        seen.push(slow.core().gpr(reg));
        want.push(state(&mut slow));
    }
    let check = |what: &str, n: &mut TikuNode| {
        for (&p, want) in POINTS.iter().zip(&want) {
            run(n, p);
            for (w, g) in want.iter().zip(state(n)) {
                assert!(*w == g, "{what}: section {} differs at step {p}", w.0);
            }
        }
    };
    let mut long = build(code);
    assert!(long.set_speed(MCU_XLAT, false));
    check("the stretch", &mut long);
    for resumes in [false, true] {
        let mut on = build(code);
        let setup = McuXlatSetup { resumes, ..SOON };
        on.set_mcu_xlat_with(McuXlatMode::On, setup).unwrap();
        check("the translator", &mut on);
        let report = on.mcu_xlat_report().unwrap();
        assert!(!report.contains(" 0 run(s) over"), "no block ran: {report}");
        let mut lock = build(code);
        lock.set_mcu_xlat_with(McuXlatMode::Check, setup).unwrap();
        check("the lockstep", &mut lock);
        let (checked, differ) = lock.mcu_xlat_checks().unwrap();
        assert!(
            checked > 100 && differ == 0,
            "{checked} run(s) checked: {}",
            lock.mcu_xlat_report().unwrap()
        );
    }
    seen
}

const B: u32 = 0xEA;
const BNE: u32 = 0x1A;
const BL: u32 = 0xEB;

/// Arithmetic, memory of every width, the stack and calls, with a running timer read now and then: the count read
/// depends on the step and tick the node's clock shows at that instruction, in the middle of a stretch.
#[test]
fn a_device_read_in_a_stretch_is_at_its_instruction_s_step() {
    let mut a = Asm::default();
    a.lit(0, sdram() + 0x1_0000)
        .lit(13, sdram() + 0x2_0000)
        .lit(1, TIMER0)
        .lit(3, 0x00FF_FFFF)
        .op(0xE581_3010) // STR r3, [r1, #0x10]: the count
        .op(0xE3A0_3001) // MOV r3, #1
        .op(0xE581_3004) // STR r3, [r1, #4]: it runs
        .op(0xE3A0_4000) // MOV r4, #0
        .op(0xE3A0_5000) // MOV r5, #0
        .label("loop")
        .op(0xE084_4185) // ADD r4, r4, r5, LSL #3
        .op(0xE024_63E5) // EOR r6, r4, r5, ROR #7
        .op(0xE205_70FC) // AND r7, r5, #0xFC
        .op(0xE780_6007) // STR r6, [r0, r7]
        .op(0xE190_80B7) // LDRH r8, [r0, r7]
        .op(0xE094_4008) // ADDS r4, r4, r8
        .op(0xE7D0_8007) // LDRB r8, [r0, r7]
        .op(0xE0A4_4008) // ADC r4, r4, r8
        .b(BL, "call")
        .op(0xE285_5001) // ADD r5, r5, #1
        .op(0xE315_003F) // TST r5, #0x3F
        .b(BNE, "loop")
        .op(0xE591_9010) // LDR r9, [r1, #0x10]: the timer's count
        .op(0xE084_4009) // ADD r4, r4, r9
        .op(0xE580_4400) // STR r4, [r0, #0x400]
        .b(B, "loop")
        .label("call")
        .op(0xE92D_40F0) // STMDB sp!, {r4-r7, lr}
        .op(0xE024_4000) // EOR r4, r4, r0
        .op(0xE58D_4000) // STR r4, [sp]: the r4 the return loads
        .op(0xE8BD_80F0); // LDMIA sp!, {r4-r7, pc}
    let seen = same(&a.done(), 4);
    assert!(seen.windows(2).all(|w| w[0] != w[1]), "the sum moves: {seen:x?}");
}

/// The cost classes in one loop, against the step-by-step machine and the lockstep: multiplies whose operands grow
/// (their early termination), a long multiply that accumulates, conditional loads and stores, a load used by the next
/// instruction, a load multiple whose last register is, and a Thumb routine with a byte load used two instructions on,
/// a halfword load used next, a multiply and a return by `BX`.
#[test]
fn every_cost_class_is_the_interpreter_s() {
    let mut a = Asm::default();
    a.lit(0, sdram() + 0x1_0000)
        .lit(12, 0) // the Thumb routine's address, filled below
        .lit(13, sdram() + 0x2_0000)
        .op(0xE3A0_4003) // MOV r4, #3
        .op(0xE3A0_5000) // MOV r5, #0
        .label("loop")
        .op(0xE285_5001) // ADD r5, r5, #1
        .op(0xE006_0495) // MUL r6, r5, r4
        .op(0xE084_4286) // ADD r4, r4, r6, LSL #5
        .op(0xE0A8_7594) // UMLAL r7, r8, r4, r5
        .op(0xE315_0001) // TST r5, #1
        .op(0x1590_9008) // LDRNE r9, [r0, #8]
        .op(0x1289_9003) // ADDNE r9, r9, #3: uses it
        .op(0x0580_5008) // STREQ r5, [r0, #8]
        .op(0xE890_000E) // LDMIA r0, {r1-r3}
        .op(0xE083_1001) // ADD r1, r3, r1: the last register
        .op(0xE880_000E) // STMIA r0, {r1-r3}
        .op(0xE1A0_E00F) // MOV lr, pc
        .op(0xE12F_FF1C) // BX r12: the Thumb routine
        .op(0xE205_70FF) // AND r7, r5, #0xFF
        .op(0xE780_9007) // STR r9, [r0, r7]
        .b(B, "loop");
    // the Thumb routine, two halfwords a word
    let thumb: [u16; 12] = [
        0xB410, // PUSH {r4}
        0x7844, // LDRB r4, [r0, #1]
        0x2201, // MOVS r2, #1
        0x2C00, // CMP r4, #0: the byte, two on
        0xD000, // BEQ over the multiply
        0x4354, // MULS r4, r2
        0x8843, // LDRH r3, [r0, #2]
        0x3301, // ADDS r3, #1: the halfword, next
        0x8043, // STRH r3, [r0, #2]
        0xBC10, // POP {r4}
        0x4770, // BX lr
        0x46C0, // MOV r8, r8 (filler)
    ];
    a.label("thumb");
    for pair in thumb.chunks(2) {
        a.op(u32::from(pair[0]) | u32::from(pair[1]) << 16);
    }
    let mut code = a.done();
    // the literal of r12 is the second of three: the routine's address, Thumb (the program lies after [`PLL`])
    let routine = a.addr("thumb") + 4 * PLL.len() as u32;
    let pool = code.len() - 3;
    code[pool + 1] = routine | 1;
    let seen = same(&code, 5);
    assert!(seen.windows(2).all(|w| w[0] < w[1]), "the loop went round: {seen:?}");
}

/// A routine in the SDRAM called in a loop, one of its instructions rewritten between the loops, and a data word beside
/// it in the same page written in every one, and by blocks before the routine is first called: each rewrite is the next
/// call's, and the word beside is no code.
#[test]
fn code_rewritten_under_its_blocks_is_the_new_code() {
    let at = sdram() + 0x3_0000;
    let mut a = Asm::default();
    a.lit(10, at)
        .lit(1, 0xE284_4000) // ADD r4, r4, #0
        .lit(2, 0xE12F_FF1E) // BX lr
        .op(0xE58A_1000) // STR r1, [r10]
        .op(0xE58A_2004) // STR r2, [r10, #4]
        .op(0xE3A0_4000) // MOV r4, #0
        .op(0xE3A0_5000) // MOV r5, #0
        .op(0xE3A0_603C) // MOV r6, #60
        .label("data")
        .op(0xE58A_6100) // STR r6, [r10, #0x100]: the page data's alone, before any block has code there
        .op(0xE256_6001) // SUBS r6, r6, #1
        .b(BNE, "data")
        .label("round")
        .op(0xE3A0_6028) // MOV r6, #40
        .label("call")
        .op(0xE1A0_E00F) // MOV lr, pc
        .op(0xE1A0_F00A) // MOV pc, r10
        .op(0xE58A_4100) // STR r4, [r10, #0x100]: data in the code's page
        .op(0xE256_6001) // SUBS r6, r6, #1
        .b(BNE, "call")
        .op(0xE285_5001) // ADD r5, r5, #1
        .op(0xE205_70FF) // AND r7, r5, #0xFF
        .op(0xE181_8007) // ORR r8, r1, r7
        .op(0xE58A_8000) // STR r8, [r10]: the next round adds r7
        .b(B, "round");
    let seen = same(&a.done(), 5);
    assert!(*seen.last().unwrap() > 200, "the rounds went by: {seen:?}");
}

/// The MMU on over a table in the SDRAM, every megabyte at its own address; then one megabyte with a routine in it sent
/// to another's, where the routine differs, and back, again and again. With the entry invalidated each call is the
/// routine the table names; without, the one the TLB holds. A word stored through the moving megabyte goes where its
/// routine's does.
fn remapped(invalidate: bool) -> Vec<u32> {
    let s = sdram();
    let (table, one, two) = (s + 0x4_0000, s + 0x20_0000, s + 0x30_0000);
    let mut a = Asm::default();
    a.lit(0, table)
        .lit(1, 0xC02) // a section, AP 11, domain 0
        .op(0xE3A0_2000) // MOV r2, #0
        .label("fill")
        .op(0xE081_3A02) // ADD r3, r1, r2, LSL #20
        .op(0xE780_3102) // STR r3, [r0, r2, LSL #2]
        .op(0xE282_2001) // ADD r2, r2, #1
        .op(0xE352_0A01) // CMP r2, #0x1000
        .b(BNE, "fill")
        // the two routines, at the same offset of their megabytes
        .lit(10, one + 0x100)
        .lit(11, two + 0x100)
        .lit(3, 0xE284_4001) // ADD r4, r4, #1
        .lit(5, 0xE284_4064) // ADD r4, r4, #100
        .lit(6, 0xE12F_FF1E) // BX lr
        .op(0xE58A_3000)
        .op(0xE58A_6004)
        .op(0xE58B_5000)
        .op(0xE58B_6004)
        .op(0xE3A0_3001) // MOV r3, #1
        .op(0xEE03_3F10) // MCR p15, 0, r3, c3, c0, 0: domain 0 a client
        .op(0xEE02_0F10) // MCR p15, 0, r0, c2, c0, 0: the table
        .op(0xEE08_3F17) // MCR p15, 0, r3, c8, c7, 0: the TLB empty
        .op(0xEE01_3F10) // MCR p15, 0, r3, c1, c0, 0: the MMU on
        .lit(7, table + ((one >> 20) << 2)) // the first megabyte's entry
        .lit(8, one | 0xC02)
        .lit(9, two | 0xC02)
        .op(0xE3A0_4000) // MOV r4, #0
        .label("round")
        .op(0xE3A0_6028) // MOV r6, #40
        .label("call")
        .op(0xE1A0_E00F) // MOV lr, pc
        .op(0xE1A0_F00A) // MOV pc, r10
        .op(0xE58A_4F00) // STR r4, [r10, #0xF00]
        .op(0xE256_6001) // SUBS r6, r6, #1
        .b(BNE, "call")
        .op(0xE587_9000) // STR r9, [r7]: the megabyte elsewhere
        .op(0xE1A0_3008) // MOV r3, r8
        .op(0xE1A0_8009) // MOV r8, r9
        .op(0xE1A0_9003) // MOV r9, r3: and back the next round
        .op(if invalidate { 0xEE08_AF37 } else { 0xE1A0_0000 }) // MCR p15, 0, r10, c8, c7, 1, or nothing
        .b(B, "round");
    same(&a.done(), 4)
}

/// The MCU translator's blocks kept across a load and carried to a node built alike (`PhoneIo::take_xlat_caches`,
/// `PhoneIo::put_xlat_caches`): the node they are carried to makes no block of its own (its hot count is never met), yet
/// runs blocks, each checked by content at its first entry; a load midway (`loaded`: the whole code may have changed)
/// keeps them, checked again. Every section the same as the step-by-step machine's at every point.
#[test]
fn blocks_carried_to_another_node_and_kept_across_a_load_run_the_same() {
    let mut a = Asm::default();
    a.lit(0, sdram() + 0x1_0000)
        .lit(1, TIMER0)
        .lit(3, 0x00FF_FFFF)
        .op(0xE581_3010) // STR r3, [r1, #0x10]: the count
        .op(0xE3A0_3001) // MOV r3, #1
        .op(0xE581_3004) // STR r3, [r1, #4]: it runs
        .op(0xE3A0_4000) // MOV r4, #0
        .op(0xE3A0_5000) // MOV r5, #0
        .label("loop")
        .op(0xE084_4185) // ADD r4, r4, r5, LSL #3
        .op(0xE205_70FC) // AND r7, r5, #0xFC
        .op(0xE780_4007) // STR r4, [r0, r7]
        .op(0xE285_5001) // ADD r5, r5, #1
        .op(0xE315_003F) // TST r5, #0x3F
        .b(BNE, "loop")
        .op(0xE591_9010) // LDR r9, [r1, #0x10]: the timer's count
        .op(0xE084_4009) // ADD r4, r4, r9
        .b(B, "loop");
    let code = a.done();
    let mut slow = build(&code);
    assert!(slow.set_speed(MCU_XLAT, false) && slow.set_speed(MCU_STRETCH, false));
    let mut want = Vec::new();
    for &p in &POINTS {
        run(&mut slow, p);
        want.push(state(&mut slow));
    }
    // the translators of a node that made its blocks at their second meeting, over the whole program
    let mut teach = build(&code);
    teach.set_mcu_xlat_with(McuXlatMode::On, SOON).unwrap();
    run(&mut teach, *POINTS.last().unwrap());
    let made = |r: &str| r.split(" block(s) made").next().map(str::to_owned);
    let taught = made(&teach.mcu_xlat_report().unwrap());
    let caches = PhoneIo::take_xlat_caches(&mut teach).expect("its translators");
    assert!(caches.blocks() > 0, "{caches:?}");
    assert_eq!(teach.mcu_xlat_mode(), McuXlatMode::Off, "given up");
    // carried to a node that makes none of its own
    let mut on = build(&code);
    let never = McuXlatSetup { hot: u32::MAX, ..SOON };
    on.set_mcu_xlat_with(McuXlatMode::On, never).unwrap();
    assert!(PhoneIo::put_xlat_caches(&mut on, caches).is_ok(), "taken");
    for (k, (&p, want)) in POINTS.iter().zip(&want).enumerate() {
        if k == 2 {
            on.loaded();
        }
        run(&mut on, p);
        for (w, g) in want.iter().zip(state(&mut on)) {
            assert!(*w == g, "section {} differs at step {p}", w.0);
        }
    }
    // the counts go with the translators: as many made as the node they came from made, and runs
    let report = on.mcu_xlat_report().unwrap();
    assert!(
        made(&report) == taught && !report.contains(" 0 run(s) over"),
        "the carried blocks ran, none made here: {report}"
    );
    assert!(
        !report.contains(" 0 carried in") && !report.contains(" 0 block(s) checked"),
        "{report}"
    );
    // a node whose MCU translator is off keeps it off
    let mut off = build(&code);
    assert!(off.set_speed(MCU_XLAT, false));
    let back = PhoneIo::take_xlat_caches(&mut on).expect("its translators");
    let _ = PhoneIo::put_xlat_caches(&mut off, back);
    assert_eq!(off.mcu_xlat_mode(), McuXlatMode::Off);
}

#[test]
fn a_megabyte_remapped_under_its_blocks_runs_what_the_table_names() {
    let seen = remapped(true);
    assert!(*seen.last().unwrap() > 100_000, "both routines ran: {seen:?}");
}

/// The MCU runs on its 26 MHz reset clock until a store sets BRAIN's `SCR` bit 0, a cycle a step, and on the PLL's
/// 123.5 MHz from the end of that store, 19 cycles in 4 steps; a store clearing the bit takes it back. Every instruction
/// here is one cycle from the NOR, with the memory's fold.
#[test]
fn the_mcu_starts_on_its_reset_clock_and_switches_at_brain_s_bit() {
    let mut a = Asm::default();
    a.lit(12, SCR_SET)
        .lit(10, SCR_SET + 4) // SCR.CLEAR
        .op(0xE3A0_B001) // MOV r11, #1
        .op(0xE3A0_4000) // MOV r4, #0
        .label("slow")
        .op(0xE284_4001) // ADD r4, r4, #1
        .op(0xE354_0B01) // CMP r4, #1024
        .b(BNE, "slow")
        .op(0xE58C_B000) // STR r11, [r12]: the PLL
        .label("fast")
        .op(0xE284_4001) // ADD r4, r4, #1
        .op(0xE354_0B02) // CMP r4, #2048
        .b(BNE, "fast")
        .op(0xE58A_B000) // STR r11, [r10]: the reset clock again
        .label("end")
        .op(0xE284_4001) // ADD r4, r4, #1
        .b(B, "end");
    let code = a.done();
    // a turn of the loops: an ADD, a CMP and a taken branch, 1 + 1 + 3 cycles, each with the NOR's fold
    let turn = 5 * 8 + 3 * u64::from(ngfxe_node_tiku::MEMORY_FOLD);
    // where each loop ends: 1,024 turns at 8 eighths a step on the reset clock, then 1,024 more at 38 on the PLL's
    let slow_end = 1_024 * turn / 8;
    let fast_end = slow_end + 1_024 * turn / 38;
    // the instructions between two steps: three a turn, a turn's worth either way
    let near = |got: u64, eighths: u64| {
        let want = 3 * eighths / turn;
        got + 3 >= want && got <= want + 3
    };
    for xlat in [false, true] {
        let mut n = build_raw(&code);
        if xlat {
            n.set_mcu_xlat_with(McuXlatMode::On, SOON).unwrap();
        } else {
            assert!(n.set_speed(MCU_XLAT, false));
        }
        let mut count_at = |step: u64| {
            run(&mut n, step);
            (n.core().counts().steps, n.core().clock().ratio())
        };
        // the slow loop, steps 1,000 to 2,000: 8 eighths a step
        let (a, _) = count_at(1_000);
        let (b, clock) = count_at(2_000);
        assert_eq!(clock, (90, 1), "the reset clock: a cycle a step");
        assert!(
            near(b - a, 1_000 * 8),
            "{} instructions in 1,000 steps of the reset clock",
            b - a
        );
        // past the switch, a thousand steps of the fast loop: 38 eighths a step
        let (c, _) = count_at(slow_end + 100);
        let (d, clock) = count_at(slow_end + 1_100);
        assert_eq!(clock, (360, 19), "the PLL's: 19 cycles in 4 steps");
        assert!(
            near(d - c, 1_000 * 38),
            "{} instructions in 1,000 steps of the PLL",
            d - c
        );
        // and back on the reset clock past the second store
        assert_eq!(count_at(fast_end + 100).1, (90, 1));
    }
}

#[test]
fn a_table_rewritten_without_an_invalidation_moves_nothing_the_tlb_holds() {
    let held = remapped(false);
    let moved = remapped(true);
    assert!(
        held.last().unwrap() < moved.last().unwrap(),
        "the first routine alone ran: {held:?}, {moved:?}"
    );
}

/// The fabric's watch: on, the MCU's plain stores and loads are logged with their bytes in memory order, and a device's
/// read fouls it, acting as ever; off, nothing is logged. The waiting loops' rule, which records passes with it, is off.
#[test]
fn the_watch_logs_plain_accesses_and_a_device_s_fouls_it() {
    let at = sdram() + 0x1_0000;
    let mut a = Asm::default();
    a.lit(0, at)
        .lit(1, TIMER0)
        .lit(2, 0x1122_3344)
        .op(0xE580_2000) // STR r2, [r0]
        .op(0xE1D0_30B2) // LDRH r3, [r0, #2]
        .op(0xE591_4004) // LDR r4, [r1, #4]: the timer's mode
        .label("end")
        .b(B, "end");
    let code = a.done();
    let mut n = build(&code);
    assert!(n.set_speed(MCU_WAIT, false));
    n.fab_mut().watch.start(WatchMode::Pass);
    run(&mut n, 40);
    let w = &n.fab().watch;
    let log: Vec<&Access> = w.log.iter().filter(|e| e.pa == at || e.pa == at + 2).collect();
    assert_eq!(
        log.iter().map(|e| (e.write, e.n, e.bytes)).collect::<Vec<_>>(),
        [(true, 4, [0x44, 0x33, 0x22, 0x11]), (false, 2, [0x22, 0x11, 0, 0])]
    );
    assert!(w.foul, "the timer's read fouls the watch");
    assert_eq!(n.core().gpr(3), 0x1122, "the instructions ran as ever");
    let mut off = build(&code);
    assert!(off.set_speed(MCU_WAIT, false));
    run(&mut off, 40);
    assert!(off.fab().watch.log.is_empty() && !off.fab().watch.foul);
}

// --- the waiting loops (`ngfxe_node_tiku::mcu_wait`) ----------------------------------------------------------------

const BEQ: u32 = 0x0A;
const BHS: u32 = 0x2A;
/// The IRQ controller (`ngfxe_ip_wd2::icv`): bank 0's `ENABLE` at 8, its `ATTN` at 0x10.
const ICV: u32 = 0x0C3A_1000;
/// Timer4, wired to the IRQ controller's bank 0 bit 7.
const TIMER4: u32 = 0x0C3C_0080;
/// The points a waiting program is compared at: odd, into the loops' passes and their interrupts.
const WAIT_POINTS: [u64; 6] = [2_003, 19_997, 50_021, 99_991, 150_001, 200_003];

/// The IRQ vector's branch to label `irq` of `a`.
fn irq_vector(a: &Asm) -> (u32, u32) {
    // the program lies after [`PLL`]
    let to = a.addr("irq") + 4 * PLL.len() as u32;
    (0x18, 0xEA00_0000 | (to.wrapping_sub(0x18 + 8) >> 2) & 0x00FF_FFFF)
}

/// The start every waiting program shares: the stacks (SVC's, IRQ's), Timer4 counting `period` and its interrupt
/// enabled, the exits' log (`r7`, `r10`), then interrupts on.
fn timed_start(a: &mut Asm, period: u32) {
    let s = sdram();
    a.lit(13, s + 0x8000)
        .op(0xE321_F0D2) // MSR CPSR_c, #0xD2: IRQ mode, masked
        .lit(13, s + 0x9000)
        .op(0xE321_F0D3) // MSR CPSR_c, #0xD3: SVC, masked
        .lit(5, ICV)
        .op(0xE3A0_1080) // MOV r1, #0x80
        .op(0xE585_1008) // STR r1, [r5, #8]: Timer4's interrupt enabled
        .lit(6, TIMER4)
        .lit(1, period)
        .op(0xE586_1010) // STR r1, [r6, #0x10]: its count
        .op(0xE3A0_1001) // MOV r1, #1
        .op(0xE586_1004) // STR r1, [r6, #4]: it runs
        .op(0xE3A0_9000) // MOV r9, #0
        .lit(7, s + 0x2000)
        .op(0xE3A0_A000) // MOV r10, #0
        .op(0xE321_F013); // MSR CPSR_c, #0x13: SVC, interrupts on
}

/// After a spin: Timer4's count when it left, into the log at `r7` (`r10` the entries).
fn log_exit(a: &mut Asm) {
    a.op(0xE596_1010) // LDR r1, [r6, #0x10]: Timer4's count
        .op(0xE28A_A001) // ADD r10, r10, #1
        .op(0xE787_110A); // STR r1, [r7, r10, LSL #2]
}

/// The handler's acknowledge and Timer4's next count; `r0`–`r3` and `lr` saved.
fn irq_in(a: &mut Asm, period: u32) {
    a.label("irq")
        .op(0xE92D_400F) // STMDB sp!, {r0-r3, lr}
        .lit(0, ICV)
        .op(0xE3A0_1080) // MOV r1, #0x80
        .op(0xE580_1010) // STR r1, [r0, #0x10]: acknowledged
        .lit(0, TIMER4)
        .lit(1, period)
        .op(0xE580_1010); // STR r1, [r0, #0x10]: the next
}

/// The handler's return.
fn irq_out(a: &mut Asm) {
    a.op(0xE8BD_400F) // LDMIA sp!, {r0-r3, lr}
        .op(0xE25E_F004); // SUBS pc, lr, #4
}

/// A spin as the 6230's idle task's: a call that pushes a frame and stores a byte, then the veto count read, while it is
/// not 0. A timer's handler takes one veto off at each interrupt; at 0 the program logs the timer's count, counts the
/// end in `r9` and vetoes again.
fn veto_spin() -> (Vec<u32>, Vec<(u32, u32)>) {
    const PERIOD: u32 = 4000;
    let cell = sdram() + 0x100;
    let mut a = Asm::default();
    a.lit(0, cell).op(0xE3A0_1003).op(0xE5C0_1000); // the veto count: 3
    timed_start(&mut a, PERIOD);
    a.label("spin")
        .b(BL, "helper")
        .op(0xE5D0_2000) // LDRB r2, [r0]
        .op(0xE352_0000) // CMP r2, #0
        .b(BNE, "spin");
    log_exit(&mut a);
    a.op(0xE289_9001) // ADD r9, r9, #1
        .op(0xE3A0_2003) // MOV r2, #3
        .op(0xE5C0_2000) // STRB r2, [r0]: vetoed again
        .b(B, "spin")
        .label("helper")
        .op(0xE92D_4010) // STMDB sp!, {r4, lr}
        .op(0xE3A0_4001) // MOV r4, #1
        .op(0xE5C0_4001) // STRB r4, [r0, #1]
        .op(0xE8BD_8010); // LDMIA sp!, {r4, pc}
    irq_in(&mut a, PERIOD);
    a.lit(0, cell)
        .op(0xE5D0_1000) // LDRB r1, [r0]
        .op(0xE251_1001) // SUBS r1, r1, #1
        .op(0x55C0_1000); // STRBPL r1, [r0]: one veto less, while any
    irq_out(&mut a);
    let v = irq_vector(&a);
    (a.done(), vec![v])
}

/// A spin masked at its head that unmasks for two instructions later in its pass, as an idle task that takes its
/// interrupts at one place: an interrupt that comes up while the spin is masked is taken where it unmasks. The timer's
/// handler takes a veto off and logs its own entry.
fn masked_spin() -> (Vec<u32>, Vec<(u32, u32)>) {
    const PERIOD: u32 = 3001;
    let cell = sdram() + 0x100;
    let mut a = Asm::default();
    a.lit(0, cell).op(0xE3A0_1003).op(0xE5C0_1000); // the veto count: 3
    timed_start(&mut a, PERIOD);
    a.op(0xE321_F093) // MSR CPSR_c, #0x93: masked
        .label("spin")
        .op(0xE5D0_2000) // LDRB r2, [r0]
        .op(0xE1A0_3003) // MOV r3, r3
        .op(0xE321_F013) // MSR CPSR_c, #0x13: unmasked; an interrupt up is taken after it
        .op(0xE321_F093) // MSR CPSR_c, #0x93: masked again
        .op(0xE1A0_3003)
        .op(0xE1A0_3003)
        .op(0xE1A0_3003)
        .op(0xE1A0_3003)
        .op(0xE1A0_3003)
        .op(0xE352_0000) // CMP r2, #0
        .b(BNE, "spin");
    log_exit(&mut a);
    a.op(0xE289_9001) // ADD r9, r9, #1
        .op(0xE3A0_2003) // MOV r2, #3
        .op(0xE5C0_2000) // STRB r2, [r0]: vetoed again
        .b(B, "spin");
    irq_in(&mut a, PERIOD);
    a.lit(0, cell)
        .op(0xE5D0_1000) // LDRB r1, [r0]
        .op(0xE251_1001) // SUBS r1, r1, #1
        .op(0x55C0_1000) // STRBPL r1, [r0]: one veto less, while any
        .lit(0, TIMER4)
        .op(0xE590_1010) // LDR r1, [r0, #0x10]: when the handler runs
        .op(0xE28A_A001) // ADD r10, r10, #1
        .op(0xE787_110A); // STR r1, [r7, r10, LSL #2]
    irq_out(&mut a);
    let v = irq_vector(&a);
    (a.done(), vec![v])
}

/// Two spins over one byte, through the MMU: while it reads non-zero, then while it reads zero. The timer's handler
/// sends the byte's megabyte to another, where the byte differs, and back, invalidating the entry each time: the byte
/// read is where the table puts it.
fn remapped_spin() -> (Vec<u32>, Vec<(u32, u32)>) {
    const PERIOD: u32 = 5000;
    let s = sdram();
    let (table, one, two) = (s + 0x4_0000, s + 0x20_0000, s + 0x30_0000);
    let entry = table + ((one >> 20) << 2);
    let mut a = Asm::default();
    a.lit(0, table)
        .lit(1, 0xC02) // a section, AP 11, domain 0
        .op(0xE3A0_2000) // MOV r2, #0
        .label("fill")
        .op(0xE081_3A02) // ADD r3, r1, r2, LSL #20
        .op(0xE780_3102) // STR r3, [r0, r2, LSL #2]
        .op(0xE282_2001) // ADD r2, r2, #1
        .op(0xE352_0A01) // CMP r2, #0x1000
        .b(BNE, "fill")
        .op(0xE3A0_3001) // MOV r3, #1
        .op(0xEE03_3F10) // MCR p15, 0, r3, c3, c0, 0: domain 0 a client
        .op(0xEE02_0F10) // MCR p15, 0, r0, c2, c0, 0: the table
        .op(0xEE08_3F17) // MCR p15, 0, r3, c8, c7, 0: the TLB empty
        .op(0xEE01_3F10) // MCR p15, 0, r3, c1, c0, 0: the MMU on
        .lit(0, two + 0x100)
        .op(0xE3A0_1000) // MOV r1, #0
        .op(0xE5C0_1000) // STRB r1, [r0]: 0 in the second megabyte
        .lit(0, one + 0x100)
        .op(0xE3A0_1001) // MOV r1, #1
        .op(0xE5C0_1000); // STRB r1, [r0]: 1 in the first, the byte the spins read
    timed_start(&mut a, PERIOD);
    a.label("spin")
        .b(BL, "helper")
        .op(0xE5D0_2000) // LDRB r2, [r0]
        .op(0xE352_0000) // CMP r2, #0
        .b(BNE, "spin");
    log_exit(&mut a);
    a.op(0xE289_9001) // ADD r9, r9, #1
        .label("zero")
        .b(BL, "helper")
        .op(0xE5D0_2000) // LDRB r2, [r0]
        .op(0xE352_0000) // CMP r2, #0
        .b(BEQ, "zero");
    log_exit(&mut a);
    a.op(0xE289_9C01) // ADD r9, r9, #0x100
        .b(B, "spin")
        .label("helper")
        .op(0xE92D_4010) // STMDB sp!, {r4, lr}
        .op(0xE3A0_4001) // MOV r4, #1
        .op(0xE5C0_4001) // STRB r4, [r0, #1]
        .op(0xE8BD_8010); // LDMIA sp!, {r4, pc}
    irq_in(&mut a, PERIOD);
    a.lit(0, entry)
        .op(0xE590_1000) // LDR r1, [r0]
        .lit(2, one ^ two)
        .op(0xE021_1002) // EOR r1, r1, r2
        .op(0xE580_1000) // STR r1, [r0]: the other megabyte
        .lit(3, one)
        .op(0xEE08_3F37); // MCR p15, 0, r3, c8, c7, 1: its entry invalidated
    irq_out(&mut a);
    let v = irq_vector(&a);
    (a.done(), vec![v])
}

/// Delays of 0 to 63 turns of the 6230's delay loop (`SUBS r0, r0, #1; BHS`), every eighth 16,384 turns longer, each
/// followed by a read of a running timer, whose count is the step the read falls in: every phase of a loop's end against
/// a step's edge. The counts read are kept in the SDRAM.
fn delays() -> Vec<u32> {
    let s = sdram();
    let mut a = Asm::default();
    a.lit(6, TIMER0)
        .lit(1, 0x00FF_FFFF)
        .op(0xE586_1010) // STR r1, [r6, #0x10]: the count
        .op(0xE3A0_1001) // MOV r1, #1
        .op(0xE586_1004) // STR r1, [r6, #4]: it runs
        .lit(7, s + 0x1000)
        .op(0xE3A0_8000) // MOV r8, #0
        .label("outer")
        .op(0xE288_8001) // ADD r8, r8, #1
        .op(0xE208_003F) // AND r0, r8, #0x3F
        .op(0xE318_0007) // TST r8, #7
        .op(0x0380_0901) // ORREQ r0, r0, #0x4000
        .label("delay")
        .op(0xE250_0001) // SUBS r0, r0, #1
        .b(BHS, "delay")
        .op(0xE596_1010) // LDR r1, [r6, #0x10]: the timer
        .op(0xE208_20FF) // AND r2, r8, #0xFF
        .op(0xE787_1102) // STR r1, [r7, r2, LSL #2]
        .b(B, "outer");
    a.done()
}

/// The NOR die's address on the board.
fn die() -> u32 {
    let n = build(&[]);
    let f = n.fab();
    assert_eq!(f.d.nor.nor.cfg.cmdset, ngfxe_part_mem::nor::Cmdset::Amd);
    let mut regions = f.view.regions().iter();
    let r = regions.find(|r| r.backing.is_some_and(|b| b.store == f.ids.nor));
    r.unwrap().base
}

/// The registers a command to the die at `chip` takes: a sector's start in `r0`, the unlock cycles' places in `r4` and
/// `r11`.
fn commanded(d: &mut Asm, chip: u32) {
    d.lit(0, chip + 0x40_0000).lit(4, chip + 0xAAA).lit(11, chip + 0x554);
}

/// The two unlock cycles.
fn unlock(d: &mut Asm) {
    d.op(0xE3A0_10AA) // MOV r1, #0xAA
        .op(0xE1C4_10B0) // STRH r1, [r4]
        .op(0xE3A0_1055) // MOV r1, #0x55
        .op(0xE1CB_10B0); // STRH r1, [r11]
}

/// What `first` sets up, then a loop that makes the load `load` of `r1` and keeps a bit of it, on and on. Its code is in
/// the SDRAM, the loop's first word a page's last.
fn reads_on(load: u32, first: impl FnOnce(&mut Asm)) -> (Vec<u32>, Vec<(u32, u32)>) {
    let mut d = Asm::default();
    first(&mut d);
    d.label("on")
        .op(load)
        .op(0xE201_1040) // AND r1, r1, #0x40
        .b(B, "on");
    let at = sdram() + 0x1_0400 - (d.addr("on") - ENTRY) - 4;
    let mut a = Asm::default();
    a.op(0xE3A0_2040) // MOV r2, #64: some work first, which the translator takes
        .label("work")
        .op(0xE083_3002) // ADD r3, r3, r2
        .op(0xE252_2001) // SUBS r2, r2, #1
        .b(BNE, "work")
        .lit(15, at)
        .op(0xE1A0_0000); // NOP: a literal stands two words on at least
    let there = d.done().into_iter().enumerate();
    (a.done(), there.map(|(k, w)| (at + 4 * k as u32, w)).collect())
}

/// A flash driver that waits for its chip as the 6230's does, its code in the SDRAM: a sector erased, the wait a loop of
/// the chip's status and of the interrupt controller's requests, each of which has it suspend the erase, serve and resume;
/// then eight words programmed, each waited for by its status. The controller's line is held down (`FORBID`), as there.
/// The timer's count is logged at each end, the erases counted in `r9` and the requests served above them.
fn flash_waits() -> (Vec<u32>, Vec<(u32, u32)>) {
    const PERIOD: u32 = 9_001;
    let (chip, at) = (die(), sdram() + 0x1_0000);
    let mut a = Asm::default();
    a.lit(5, ICV).op(0xE585_5020); // STR r5, [r5, #0x20]: FORBID
    timed_start(&mut a, PERIOD);
    a.lit(15, at);
    let mut d = Asm::default();
    commanded(&mut d, chip);
    d.op(0xE3A0_8000) // MOV r8, #0
        .label("turn");
    unlock(&mut d);
    d.op(0xE3A0_1080).op(0xE1C4_10B0); // 0x80 at the first place: an erase
    unlock(&mut d);
    d.op(0xE3A0_1030)
        .op(0xE1C0_10B0) // STRH r1, [r0]: of this sector
        .label("erasing")
        .op(0xE595_1010) // LDR r1, [r5, #0x10]: ATTN
        .op(0xE351_0000) // CMP r1, #0
        .b(BNE, "serve")
        .op(0xE1D0_20B0) // LDRH r2, [r0]: the status
        .op(0xE312_0080) // TST r2, #0x80
        .b(BEQ, "erasing");
    log_exit(&mut d);
    d.op(0xE289_9001) // ADD r9, r9, #1
        .op(0xE3A0_C008) // MOV r12, #8
        .label("word")
        .op(0xE288_8025) // ADD r8, r8, #0x25
        .op(0xE080_308C); // ADD r3, r0, r12, LSL #1
    unlock(&mut d);
    d.op(0xE3A0_10A0)
        .op(0xE1C4_10B0) // 0xA0: a word
        .op(0xE1C3_80B0) // STRH r8, [r3]
        .label("programming")
        .op(0xE1D3_20B0) // LDRH r2, [r3]: the status
        .op(0xE022_1008) // EOR r1, r2, r8
        .op(0xE311_0080) // TST r1, #0x80
        .b(BNE, "programming");
    log_exit(&mut d);
    d.op(0xE25C_C001) // SUBS r12, r12, #1
        .b(BNE, "word")
        .b(B, "turn")
        .label("serve");
    log_exit(&mut d);
    d.op(0xE3A0_1080)
        .op(0xE585_1010) // STR r1, [r5, #0x10]: acknowledged
        .lit(1, PERIOD)
        .op(0xE586_1010) // STR r1, [r6, #0x10]: the next
        .op(0xE3A0_10B0)
        .op(0xE1C0_10B0) // 0xB0: the erase suspended
        .op(0xE1D0_20B0)
        .op(0xE1D0_20B0)
        .op(0xE3A0_1030)
        .op(0xE1C0_10B0) // 0x30: resumed
        .op(0xE289_9C01) // ADD r9, r9, #0x100
        .b(B, "erasing");
    let there = d.done().into_iter().enumerate();
    (a.done(), there.map(|(k, w)| (at + 4 * k as u32, w)).collect())
}

/// Every section's bytes at each point, and what the machine said since the one before.
type States = Vec<Vec<(String, Vec<u8>)>>;

/// What a run of `code` (with `extra` laid) was at each of `points`: every section, and register `reg`. The rule on
/// (`rule`) with `off_rows` of it off, the translator as `xlat` says (`None`: off).
fn waits(
    code: &[u32],
    extra: &[(u32, u32)],
    rule: bool,
    off_rows: &[&str],
    xlat: Option<McuXlatMode>,
    reg: usize,
    points: &[u64],
) -> (States, Vec<u32>, McuWaitStats) {
    let mut n = build_with(code, extra);
    assert!(n.set_speed(MCU_WAIT, rule));
    for r in off_rows {
        assert!(n.set_speed(&format!("{MCU_WAIT}.{r}"), false), "row {r}");
    }
    match xlat {
        Some(m) => n.set_mcu_xlat_with(m, SOON).unwrap(),
        None => assert!(n.set_speed(MCU_XLAT, false)),
    }
    let (mut states, mut seen) = (Vec::new(), Vec::new());
    for &p in points {
        let said = run(&mut n, p);
        let mut at = state(&mut n);
        at.push(("lines".to_owned(), format!("{said:?}").into_bytes()));
        at.push(("poll".to_owned(), format!("{:?}", n.fab().obs.poll).into_bytes()));
        let nor = &n.fab().d.nor;
        let counts = [nor.n_read, nor.n_access_burst_timed, nor.n_array_reads_via_device];
        at.push(("the die's reads".to_owned(), format!("{counts:?}").into_bytes()));
        states.push(at);
        seen.push(n.core().gpr(reg));
    }
    if xlat == Some(McuXlatMode::Check) {
        let (checked, differ) = n.mcu_xlat_checks().unwrap();
        assert!(checked > 0 && differ == 0, "{}", n.mcu_xlat_report().unwrap());
    }
    (states, seen, n.mcu_wait_stats())
}

/// The first point and section where two runs' states differ.
fn first_difference(a: &States, b: &States, points: &[u64]) -> Option<String> {
    for ((x, y), p) in a.iter().zip(b).zip(points) {
        for (sx, sy) in x.iter().zip(y) {
            if sx != sy {
                return Some(format!("section {} at step {p}", sx.0));
            }
        }
    }
    None
}

/// A waiting program with the rule on, interpreted, translated and in the lockstep, against the rule off: every
/// section the same at every point, and the rule at work. Returns the interpreted run's counts and register `reg`.
fn wait_same(code: &[u32], extra: &[(u32, u32)], reg: usize) -> (McuWaitStats, Vec<u32>) {
    let (want, seen, _) = waits(code, extra, false, &[], None, reg, &WAIT_POINTS);
    let mut stats = None;
    for xlat in [None, Some(McuXlatMode::On), Some(McuXlatMode::Check)] {
        let (got, _, w) = waits(code, extra, true, &[], xlat, reg, &WAIT_POINTS);
        if let Some(d) = first_difference(&want, &got, &WAIT_POINTS) {
            panic!("the rule on ({xlat:?}): {d}; {}", w.line());
        }
        stats.get_or_insert(w);
    }
    (stats.unwrap(), seen)
}

/// Whether the rule with row `row` off parts from the rule off somewhere (translator off).
fn differs_without(code: &[u32], extra: &[(u32, u32)], row: &str) -> bool {
    let (want, _, _) = waits(code, extra, false, &[], None, 9, &WAIT_POINTS);
    let (got, _, _) = waits(code, extra, true, &[row], None, 9, &WAIT_POINTS);
    first_difference(&want, &got, &WAIT_POINTS).is_some()
}

/// The idle task's spin, its veto taken off by a timer's interrupts: passed over between them, every section the same,
/// and the loop leaves when the count reaches 0. Without the cells' check it would spin on past the handler's store.
#[test]
fn a_spin_on_a_count_an_interrupt_takes_down_is_passed_over_and_left() {
    let (code, extra) = veto_spin();
    let (w, seen) = wait_same(&code, &extra, 9);
    // of the some 290,000 instructions 200,003 steps hold (a pass of eight takes some 26 cycles' eighths each); a jump
    // goes to the stretch's end, which the quiet window bounds, and with the CTSI ticked at its acting edges alone
    // (`ctsi-edges`) a window holds many edges of its sleep clock, so the instructions go in few long jumps
    assert!(
        w.confirmed > 3 && w.jumps > 30 && w.jumped > 250_000,
        "the rule at work: {}",
        w.line()
    );
    assert!(*seen.last().unwrap() >= 5, "the spin left again and again: {seen:?}");
    assert!(differs_without(&code, &extra, "cells"), "the cells' check is needed");
}

/// A flash driver's waits for its chip are passed over up to the edge at which the operation ends, and to the request that
/// has the erase suspended, every section the same, the poll detector's lines and counts too. Without the look at the
/// chip or at the controller's answers the waits would last on.
#[test]
fn a_busy_chip_s_polls_are_passed_over_to_its_edge() {
    let (code, extra) = flash_waits();
    let (w, seen) = wait_same(&code, &extra, 9);
    let last = *seen.last().unwrap();
    assert!(last & 0xFF >= 3 && last >> 8 >= 10, "erases and requests: {seen:x?}");
    assert!(
        w.confirmed > 20 && w.polled > 20_000 && w.jumped > 60_000,
        "the rule at work: {}",
        w.line()
    );
    assert!(differs_without(&code, &extra, "die"), "the look at the chip is needed");
    assert!(
        differs_without(&code, &extra, "answers"),
        "the look at the controller is needed"
    );
    // cut anywhere the machine is the same, and a loop held stays held over the cuts, which leave the core in any of its
    // two rounds
    let node = |rule: bool| {
        let mut n = build_with(&code, &extra);
        assert!(n.set_speed(MCU_WAIT, rule) && n.set_speed(MCU_XLAT, false));
        n
    };
    let (mut off, mut on, mut cuts) = (node(false), node(true), 0);
    for p in (3_001..60_000).step_by(709) {
        run(&mut off, p);
        run(&mut on, p);
        assert!(state(&mut off) == state(&mut on), "cut at step {p}");
        cuts += 1;
    }
    let w = on.mcu_wait_stats();
    assert!(w.jumps > cuts && w.recorded < cuts / 2, "{cuts} cuts: {}", w.line());
    // a probe that counts the devices' accesses sees each
    let counts = [false, true].map(|rule| {
        let mut n = node(rule);
        let every = ProbeConfig {
            mmio_hist: true,
            ..ProbeConfig::default()
        };
        n.fab_mut().obs.probe = Probes::arm(&every).unwrap();
        run(&mut n, 20_003);
        n.fab().obs.probe.get().unwrap().report(100)
    });
    assert_eq!(counts[0], counts[1]);
    let (_, _, w) = waits(&code, &extra, true, &["polls"], None, 9, &WAIT_POINTS[..2]);
    assert_eq!(w.polled, 0, "{}", w.line());
}

/// A loop that reads the chip on past its operation's end is taken anew there, though it finds at every head what the
/// recorded one found at its own or between its two rounds. One that reads anything the rule doesn't know to stay is
/// left to its reads: the chip's identifier, which reports each, a part of a controller's register, another device's.
#[test]
fn a_loop_that_reads_on_past_the_end_is_taken_anew() {
    const STATUS: u32 = 0xE1D0_10B0; // LDRH r1, [r0]
    let chip = die();
    for before in [0, 1] {
        let (code, extra) = reads_on(STATUS, |d| {
            commanded(d, chip);
            unlock(d);
            d.op(0xE3A0_1080).op(0xE1C4_10B0); // 0x80 at the first place: an erase
            unlock(d);
            d.op(0xE3A0_1030).op(0xE1C0_10B0); // STRH r1, [r0]: of this sector
            for _ in 0..before {
                d.op(STATUS);
            }
        });
        let (w, _) = wait_same(&code, &extra, 9);
        assert!(
            w.polled > 20_000 && w.jumped > 300_000,
            "{before} reads before: {}",
            w.line()
        );
    }
    let identifier = reads_on(STATUS, |d| {
        commanded(d, chip);
        unlock(d);
        d.op(0xE3A0_1090).op(0xE1C4_10B0); // 0x90
    });
    let part = reads_on(0xE5D5_1011, |d| {
        d.lit(5, ICV); // LDRB r1, [r5, #0x11]: ATTN's second byte
    });
    let other = reads_on(0xE595_1010, |d| {
        d.lit(5, TC); // LDR r1, [r5, #0x10]: a word of its flash settings
    });
    for (what, (code, extra)) in [("identifier", identifier), ("part", part), ("other", other)] {
        let (w, _) = wait_same(&code, &extra, 9);
        assert!(w.polled == 0 && w.jumped == 0, "{what}: {}", w.line());
    }
}

/// Spins over a byte the MMU's table moves: each spin reads where the table puts the byte. Without the regime's check a
/// spin would be passed over on the megabyte it was recorded on.
#[test]
fn a_spin_over_memory_the_mmu_moves_reads_where_the_table_puts_it() {
    let (code, extra) = remapped_spin();
    let (w, seen) = wait_same(&code, &extra, 9);
    assert!(
        w.confirmed > 3 && w.jumps > 20 && w.jumped > 250_000,
        "the rule at work: {}",
        w.line()
    );
    assert!(
        seen.last().unwrap() & 0xFF >= 3 && seen.last().unwrap() >> 8 >= 3,
        "both spins left: {seen:x?}"
    );
    assert!(differs_without(&code, &extra, "regime"), "the regime's check is needed");
}

/// Delay loops of every length in closed form: the timer read after each, the step its read falls in, the same with the
/// rule on and off.
#[test]
fn delay_loops_in_closed_form_end_at_their_instruction_s_step() {
    let code = delays();
    let (w, seen) = wait_same(&code, &[], 8);
    // of the some 345,000 instructions 200,003 steps hold (a turn of two takes 44 eighths); a loop a stretch's end cuts
    // is counted again in the next stretch, and those ends are few with the CTSI ticked at its acting edges alone
    assert!(
        w.counted > 50 && w.count_insns > 300_000,
        "the loops counted: {}",
        w.line()
    );
    assert!(
        *seen.last().unwrap() > 64,
        "the delays of every length went by: {seen:?}"
    );
}

/// A spin masked at its head takes its interrupts where it unmasks, every section the same; without the lines' check
/// a pass from a head reached with a line up would be passed over, the interrupt late.
#[test]
fn a_spin_masked_at_its_head_takes_its_interrupt_where_it_unmasks() {
    let (code, extra) = masked_spin();
    let (w, seen) = wait_same(&code, &extra, 9);
    assert!(
        w.confirmed > 3 && w.jumps > 30 && w.jumped > 350_000,
        "the rule at work: {}",
        w.line()
    );
    assert!(*seen.last().unwrap() >= 5, "the spin left again and again: {seen:?}");
    assert!(w.refused > 0, "a head met with a line up: {}", w.line());
    assert!(differs_without(&code, &extra, "lines"), "the lines' check is needed");
}
