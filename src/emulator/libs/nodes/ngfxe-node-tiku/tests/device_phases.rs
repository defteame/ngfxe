// SPDX-License-Identifier: MPL-2.0

//! The device phases' speed rules on a program made here: the MCU's quiet device accesses (`ngfxe_node_tiku::mcu_quiet`)
//! and the blocks' kept dues (`ngfxe_node_tiku::dues`). A loop reads the IRQ and FIQ controllers, takes the IRQ
//! controller one deeper and back, writes and reads TC, writes a trace message, reads the CTSI's MCU timer and the serial
//! bus's status, gives the NOR die commands that leave it in read array, reads a running timer (no quiet access), and now
//! and then closes the trace message and starts a transfer on the serial bus. Every section's bytes are the same at each
//! of several points with each rule on and off, and with each row of the first off in turn; with the first on, each row's
//! accesses touched nothing, and the steps they were in took no device phase of their own; the kept dues are the ones
//! worked out at every phase.

mod support;

use support::asm::Asm;

use ngfxe_desc::ResolvedNode;
use ngfxe_emu_core::build::{Accel, LaidMedia, LaidMedium, NodeBuildOptions};
use ngfxe_emu_core::surface::PhoneIo;
use ngfxe_emu_core::{AgentId, Node, StepNode, Time};
use ngfxe_emu_state::{Visitor, save};
use ngfxe_ip_upp::uif::cbus;
use ngfxe_node_tiku::levers::{KEPT_DUES, KEPT_DUES_CHECK, MCU_QUIET, MCU_XLAT};
use ngfxe_node_tiku::mcu_xlat::{McuXlatMode, McuXlatSetup};
use ngfxe_node_tiku::{ENTRY, NODE, NOR_SLOT, TIME_BASE, TikuBuilder, TikuNode, TikuOptions, board_facts};
use ngfxe_part_mem::nor::Cmdset;
use ngfxe_products_tiku::products::rh12::RH12_0660;

const TPS: u64 = TIME_BASE.master_hz() / TIME_BASE.step_hz();
/// BRAIN's `SCR.SET`: bit 0 selects the PLL as the MCU's clock.
const SCR_SET: u32 = 0x0C3A_0004;
/// The IRQ controller (`ngfxe_ip_wd2::icv`): bank 0's `MASK` at 4, `ATTN` at 0x10.
const ICV: u32 = 0x0C3A_1000;
/// The FIQ controller.
const FICV: u32 = 0x0C3A_2000;
/// TC (`ngfxe_ip_tiku::tc`): `LCD_ctrl` at 0x40, a store.
const TC: u32 = 0x0800_0000;
/// The trace window's port 1, and `OSMOCMD`'s port (0xFD), 0x400 bytes apart (`ngfxe_node_tiku::map::TRACE_BASE`).
const TRACE_PORT_1: u32 = 0x0C40_0400;
const TRACE_CMD: u32 = 0x0C40_0000 + 0xFD * 0x400;
/// The CTSI's rows from 0x100 on (`ngfxe_ip_upp::ctsi`): the MCU timer's `MTPCR` at 0x112, `MTCR` at 0x116.
const CTSI_100: u32 = 0x0C34_8100;
/// The UIF's `CBAR` (`ngfxe_ip_upp::uif::cbus`), and a word there that starts a read of the power chip's register 0.
const CBAR: u32 = 0x0C34_8400 + cbus::CBAR;
const CBUS_READ: u32 = (cbus::AR_START_READ | 1 << cbus::AR_DEV_SHIFT) as u32;
/// Timer0: its mode at 4, its count at 0x10 (`ngfxe_ip_wd2::timer`).
const TIMER0: u32 = 0x0C3C_0000;

const B: u32 = 0xEA;
const BNE: u32 = 0x1A;

/// The points the machines are compared at. Odd ones, so a run ends in the middle of things.
const POINTS: [u64; 4] = [1_003, 9_999, 40_011, 90_001];

/// A die with the PLL selected, then `code` at the entry.
fn build(code: &[u32]) -> TikuNode {
    let mut all = vec![
        0xE59F_C008, // LDR r12, [pc, #8]: SCR.SET
        0xE3A0_B001, // MOV r11, #1
        0xE58C_B000, // STR r11, [r12]
        0xEA00_0000, // B over the literal
        SCR_SET,
    ];
    all.extend_from_slice(code);
    let r = ResolvedNode::of(&RH12_0660, NODE).unwrap();
    let mut die = vec![0xFF; board_facts(&r).unwrap().nor_bytes];
    for (k, w) in all.iter().enumerate() {
        die[ENTRY as usize + 4 * k..][..4].copy_from_slice(&w.to_le_bytes());
    }
    let mut media = LaidMedia::default();
    media.media.push(LaidMedium {
        slot: NOR_SLOT,
        bytes: die.into_boxed_slice(),
    });
    TikuBuilder::build(
        &r,
        &NodeBuildOptions::default(),
        &TikuOptions::default(),
        support::Quiet::off(),
        media,
        &Accel::default(),
    )
    .unwrap()
}

/// The NOR die's window on the board, and its command set.
fn nor() -> (u32, Cmdset) {
    let n = build(&[]);
    let f = n.fab();
    let base = f
        .view
        .regions()
        .iter()
        .find(|r| r.backing.is_some_and(|b| b.store == f.ids.nor))
        .unwrap()
        .base;
    (base, f.d.nor.nor.cfg.cmdset)
}

/// The loop: the controllers read, the IRQ controller one deeper and back, TC written and read, a trace byte, the CTSI's
/// MCU timer and the serial bus's status read, the NOR's commands that leave it in read array, the timer read, the trace
/// message closed and a transfer started every 64th round, and a delay.
fn program() -> Vec<u32> {
    let (base, set) = nor();
    let mut a = Asm::default();
    a.lit(4, ICV)
        .lit(5, TC)
        .lit(6, TRACE_PORT_1)
        .lit(7, base)
        .lit(8, TIMER0)
        .lit(9, base + 0x0AAA)
        .lit(10, base + 0x0554)
        .lit(13, TRACE_CMD)
        .lit(11, CTSI_100)
        .lit(12, CBAR)
        .lit(14, CBUS_READ)
        .lit(3, 0x00FF_FFFF)
        .op(0xE588_3010) // STR r3, [r8, #0x10]: the timer's count
        .op(0xE3A0_3001) // MOV r3, #1
        .op(0xE588_3004) // STR r3, [r8, #4]: it runs
        .op(0xE3A0_100F) // MOV r1, #15
        .op(0xE14C_10B2) // STRH r1, [r12, #-2]: CBDLR, transfers of 16 bits
        .op(0xE3A0_2000) // MOV r2, #0
        .label("loop")
        .op(0xE594_1010) // LDR r1, [r4, #0x10]: ATTN
        .op(0xE594_1004) // LDR r1, [r4, #4]: MASK
        .op(0xE584_1020) // STR r1, [r4, #0x20]: FORBID, one deeper
        .op(0xE584_1024) // STR r1, [r4, #0x24]: PERMIT, back
        .lit(3, FICV)
        .op(0xE593_1010) // LDR r1, [r3, #0x10]: the FIQ controller's ATTN
        .op(0xE585_2040) // STR r2, [r5, #0x40]: LCD_ctrl
        .op(0xE595_3040) // LDR r3, [r5, #0x40]
        .op(0xE5C6_2000) // STRB r2, [r6]: a trace byte
        .op(0xE1DB_11B2) // LDRH r1, [r11, #0x12]: the CTSI's MTPCR
        .op(0xE1DB_11B6) // LDRH r1, [r11, #0x16]: its MTCR
        .op(0xE1DC_10B0) // LDRH r1, [r12]: the serial bus's status
        .op(0xE3A0_10FF) // MOV r1, #0xFF
        .op(0xE1C7_10B0); // STRH r1, [r7]: read array (a reset on an AMD die)
    if set == Cmdset::Amd {
        a.op(0xE3A0_10AA) // MOV r1, #0xAA
            .op(0xE1C9_10B0) // STRH r1, [r9]: the first unlock cycle
            .op(0xE3A0_1055) // MOV r1, #0x55
            .op(0xE1CA_10B0) // STRH r1, [r10]: the second
            .op(0xE3A0_10F0) // MOV r1, #0xF0
            .op(0xE1C7_10B0); // STRH r1, [r7]: the reset
    }
    a.op(0xE598_3010) // LDR r3, [r8, #0x10]: the timer's count, no quiet access
        .op(0xE282_2001) // ADD r2, r2, #1
        .op(0xE312_003F) // TST r2, #0x3F
        .op(0x03A0_1001) // MOVEQ r1, #1
        .op(0x05CD_1000) // STRBEQ r1, [r13]: the message on port 1 closed
        .op(0x01CC_E0B0) // STRHEQ r14, [r12]: a transfer
        .op(0xE3A0_0028) // MOV r0, #40
        .label("delay")
        .op(0xE250_0001) // SUBS r0, r0, #1
        .b(BNE, "delay")
        .b(B, "loop");
    a.done()
}

/// Runs to step `until` as the machine does: the node's plain batch, else the general step.
fn run(n: &mut TikuNode, until: u64, lines: &mut Vec<ngfxe_emu_core::DiagEvent>) {
    while n.clock().steps < until {
        let p = n.run_plain(AgentId(0), until, &[]);
        assert!(p.halt.is_none(), "no DSP runs here");
        if p.steps == 0 {
            let b = Time(n.clock().now.0 + TPS);
            let _ = n.run_agent(AgentId(0), b);
            n.device_phase(b);
        }
        assert_eq!(n.take_stop(), None);
        n.take_diags(lines);
    }
    assert_eq!(n.clock().steps, until);
}

/// One section of the node.
struct Section<'a>(&'a mut TikuNode, usize);

impl ngfxe_emu_state::Visit for Section<'_> {
    fn visit(&mut self, v: &mut dyn Visitor) {
        self.0.visit_section(self.1, v);
    }
}

/// A machine's sections, each its name and bytes.
type Sections = Vec<(String, Vec<u8>)>;

/// Every section's bytes, by name.
fn state(n: &mut TikuNode) -> Sections {
    let names: Vec<String> = n.sections().iter().map(|d| format!("{:?}", d.name)).collect();
    names
        .into_iter()
        .enumerate()
        .map(|(i, name)| (name, save("test", &mut Section(n, i)).unwrap()))
        .collect()
}

/// The program with the switch `off` off: each point's sections and the lines printed.
fn reference(code: &[u32], off: &str) -> (Vec<Sections>, Vec<ngfxe_emu_core::DiagEvent>) {
    let mut off = build_off(code, &[off]);
    let mut want = Vec::new();
    let mut lines = Vec::new();
    for &p in &POINTS {
        run(&mut off, p, &mut lines);
        want.push(state(&mut off));
    }
    (want, lines)
}

/// The die of `code` with switches `off` off.
fn build_off(code: &[u32], off: &[&str]) -> TikuNode {
    let mut n = build(code);
    for name in off {
        assert!(n.set_speed(name, false), "{name}");
    }
    n
}

/// `n` run through the points, the same as `want` at each and printing `said`.
fn check(what: &str, n: &mut TikuNode, want: &[Sections], said: &[ngfxe_emu_core::DiagEvent]) {
    let mut lines = Vec::new();
    for (&p, w) in POINTS.iter().zip(want) {
        run(n, p, &mut lines);
        for (w, g) in w.iter().zip(state(n)) {
            assert!(*w == g, "{what}: section {} differs at step {p}", w.0);
        }
    }
    assert_eq!(lines, said, "{what}: the lines");
}

/// The rule on, interpreted and translated: the machine as with it off, every row's accesses quiet, and fewer device
/// phases on touched steps.
#[test]
fn quiet_accesses_leave_the_machine_as_the_rule_off() {
    let code = program();
    let (want, said) = reference(&code, MCU_QUIET);
    let mut off = build(&code);
    assert!(off.set_speed(MCU_QUIET, false));
    let mut lines = Vec::new();
    run(&mut off, *POINTS.last().unwrap(), &mut lines);
    for translated in [false, true] {
        let mut on = build(&code);
        if translated {
            // blocks made on the machine's thread at the second meeting
            let setup = McuXlatSetup {
                hot: 2,
                here: true,
                stands: 0,
                follow: 2,
                resumes: true,
                decline: 0,
                makings: 0,
            };
            on.set_mcu_xlat_with(McuXlatMode::On, setup).unwrap();
        } else {
            assert!(on.set_speed(MCU_XLAT, false));
        }
        check(
            if translated { "translated" } else { "interpreted" },
            &mut on,
            &want,
            &said,
        );
        if translated {
            let report = on.mcu_xlat_report().unwrap();
            assert!(!report.contains(" 0 run(s) over"), "no block ran: {report}");
        }
        let e = &on.fab().ends;
        assert!(
            e.mcu_quiet.iter().all(|&n| n > 100),
            "every row's accesses quiet: {:?}",
            e.mcu_quiet
        );
        let (was, is) = (off.fab().ends.phases[1], e.phases[1]);
        assert!(
            2 * is < was,
            "{is} phases on a touched step with the rule, {was} without"
        );
    }
    assert_eq!(off.fab().ends.mcu_quiet, [0; 7], "the rule off");
    let bus = &off.fab().d.uif.cbus;
    assert!(bus.n_busy_polls > 10, "the status read busy: {}", bus.n_busy_polls);
}

/// Each row off in turn (`mcu-quiet.ROW`), the others on: the same machine, and that row's accesses touching again.
#[test]
fn each_row_off_in_turn_leaves_the_machine_as_the_rule_off() {
    let code = program();
    let (want, said) = reference(&code, MCU_QUIET);
    for (k, (name, _)) in ngfxe_node_tiku::mcu_quiet::ROWS.iter().enumerate() {
        let mut n = build(&code);
        assert!(n.set_speed(&format!("{MCU_QUIET}.{name}"), false), "{name}");
        check(&format!("{name} off"), &mut n, &want, &said);
        let q = n.fab().ends.mcu_quiet;
        assert!(
            q[k] == 0 && q.iter().enumerate().all(|(j, &c)| j == k || c > 100),
            "{name} off: {q:?}"
        );
    }
    let mut n = build(&code);
    assert!(
        !n.set_speed(&format!("{MCU_QUIET}.no-such-row"), false),
        "a row the rule has not"
    );
}

/// The blocks' kept dues, with the MCU's quiet accesses on and off: the machine as with every due worked out at every
/// phase, and the check finding every kept due the one worked out, while most windows keep some.
#[test]
fn kept_dues_leave_the_machine_as_every_due_worked_out() {
    let code = program();
    for quiet in [true, false] {
        let base: &[&str] = if quiet { &[] } else { &[MCU_QUIET] };
        let mut off = build_off(&code, &[base, &[KEPT_DUES]].concat());
        let (mut want, mut said) = (Vec::new(), Vec::new());
        for &p in &POINTS {
            run(&mut off, p, &mut said);
            want.push(state(&mut off));
        }
        let what = if quiet {
            "kept, quiet accesses"
        } else {
            "kept, every access touching"
        };
        let mut on = build_off(&code, base);
        check(what, &mut on, &want, &said);
        let mut checked = build_off(&code, base);
        assert!(checked.set_speed(KEPT_DUES_CHECK, true));
        check(&format!("{what}, checked"), &mut checked, &want, &said);
        let d = &checked.fab().dues;
        assert_eq!(d.n_wrong, 0, "{what}: {}", d.line());
        let [all, some] = on.fab().dues.n_weighed;
        assert!(some > all, "{what}: {}", on.fab().dues.line());
    }
}
