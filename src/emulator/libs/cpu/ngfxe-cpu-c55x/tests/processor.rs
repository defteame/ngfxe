// SPDX-License-Identifier: MPL-2.0

//! The machine-facing surface (`ngfxe-emu-core`'s `Processor` and `RunOn`): runs to a time limit (every instruction
//! that starts before it, `ngfxe-emu-core`'s rule C1), the clock and the cost model, gates and stops as `RunExit`s,
//! breakpoints and registers through the `DebugPort`, the reset kinds, interrupt inputs latched into IFR, and the
//! semantics table's registration.

mod support;

use ngfxe_cpu_c55x::cost::{COST_ROWS, CostModel};
use ngfxe_cpu_c55x::unit::{Table, UNITS};
use ngfxe_cpu_c55x::{BareBus, Config, Lead3, NMI_LINE, int_line};
use ngfxe_emu_core::{DebugPort, Processor, ResetKind, RunExit, RunOn, Time};
use ngfxe_isa_c55x::encode::row_of;
use ngfxe_isa_c55x::table::{ROWS, Role};
use support::{Asm, CODE, core_with};

const NOP: &str = "0010000E";

fn nops(n: usize) -> Vec<u8> {
    let mut a = Asm::default();
    for _ in 0..n {
        a.ins(NOP, &[], None, &[]);
    }
    a.bytes
}

#[test]
fn a_run_ends_at_the_first_boundary_at_or_after_its_limit() {
    let (mut c, mut bus) = core_with(Config::lead3(), &nops(100));
    assert_eq!(c.clock().num, 18, "130 MHz at 2.34 GHz");
    assert_eq!(c.run(&mut bus, Time(18 * 10)), RunExit::Limit);
    assert_eq!((c.instret(), c.local()), (10, Time(180)));
    // a limit inside an instruction: the instruction that starts before it runs (C1)
    assert_eq!(c.run(&mut bus, Time(181)), RunExit::Limit);
    assert_eq!((c.instret(), c.local()), (11, Time(198)));
    // a rational rate carries its remainder: 117 MHz is 20 ticks; 7/3 ticks a cycle is exact over 3 cycles
    c.set_rate(7, 3);
    let t0 = c.local().0;
    assert_eq!(c.run(&mut bus, Time(t0 + 7)), RunExit::Limit);
    assert_eq!((c.instret(), c.local()), (14, Time(t0 + 7)));
    assert_eq!(c.cycles(), 14);
}

#[test]
fn the_local_time_is_the_nodes_to_set() {
    // Lead3::set_local: the node's time at attach or after a gate
    let (mut c, mut bus) = core_with(Config::lead3(), &nops(10));
    c.set_local(Time(1_000));
    assert_eq!(c.local(), Time(1_000));
    assert_eq!(c.run(&mut bus, Time(1_000 + 18 * 3)), RunExit::Limit);
    assert_eq!((c.instret(), c.local()), (3, Time(1_000 + 18 * 3)));
}

#[test]
fn a_reset_through_a_vector_nothing_maps_stops() {
    // the hardware reset's vector at IVPD = FFFFh, program byte FFFF00h: no store there, a stop with its address
    // (the unknown-access policy: a short vector fetch does not go on with zeros)
    let mut bus = BareBus::new();
    bus.map_ram("ram", 0, 0x2_0000);
    let mut c: Lead3<BareBus> = Lead3::new(Config::lead3());
    assert_eq!(c.run(&mut bus, Time::NEVER), RunExit::Stop);
    let rep = c.take_stop().unwrap();
    assert_eq!(rep.pc, 0xFF_FF00);
    assert!(
        matches!(
            rep.stop,
            ngfxe_cpu_c55x::Stop::Unmapped {
                space: ngfxe_emu_core::AddrSpace::Program,
                addr: 0xFF_FF00,
                ..
            }
        ),
        "{rep}"
    );
}

#[test]
fn stops_and_breakpoints_end_a_run() {
    let mut code = nops(4);
    code.push(0x8A);
    let (mut c, mut bus) = core_with(Config::lead3(), &code);
    assert_eq!(c.run(&mut bus, Time::NEVER), RunExit::Stop);
    assert_eq!(c.instret(), 4);
    assert_eq!(c.run(&mut bus, Time::NEVER), RunExit::Stop, "latched");
    // breakpoints: stop before the instruction, run it on the next call
    let (mut c, mut bus) = core_with(Config::lead3(), &nops(10));
    assert!(c.add_breakpoint(u64::from(CODE + 3), false));
    assert_eq!(
        c.run(&mut bus, Time::NEVER),
        RunExit::Breakpoint {
            pc: u64::from(CODE + 3)
        }
    );
    assert_eq!(c.instret(), 3);
    assert_eq!(c.run(&mut bus, Time(18 * 5)), RunExit::Limit);
    assert_eq!(c.instret(), 5);
    assert!(c.remove_breakpoint(u64::from(CODE + 3), false));
    assert!(!c.remove_breakpoint(u64::from(CODE + 3), false));
    for i in 0..8 {
        assert!(c.add_breakpoint(0x100 + i, true));
    }
    assert!(!c.add_breakpoint(0x200, false), "eight at most");
}

#[test]
fn the_debug_port_names_reads_and_writes_the_registers() {
    let (mut c, mut bus) = core_with(Config::lead3(), &nops(4));
    let d = c.debug();
    let names: Vec<String> = (0..d.reg_count()).map(|i| d.reg_name(i).to_owned()).collect();
    for n in ["AC0", "AR7", "MDP05", "MDP67", "DPH", "ST1_55", "PC", "RETA"] {
        assert!(names.iter().any(|x| x == n), "{n}");
    }
    let idx = |n: &str| names.iter().position(|x| x == n).unwrap();
    assert!(d.set_reg(idx("AC0"), 0xFF_1234_5678));
    assert!(!d.set_reg(idx("AC0"), 0x0100_0000_0000), "past 40 bits");
    assert!(d.set_reg(idx("MDP67"), 0x40));
    assert!(!d.set_reg(idx("MDP67"), 0x80), "past 7 bits");
    assert!(d.set_reg(idx("ST0_55"), 0x3801), "the DP view: DP(7)");
    assert_eq!(d.reg(idx("AC0")), Some(0xFF_1234_5678));
    assert_eq!(d.reg(idx("DP")), Some(0x80));
    assert!(d.set_reg(idx("PC"), u64::from(CODE + 2)));
    assert_eq!(d.pc(), u64::from(CODE + 2));
    assert_eq!(d.reg(d.reg_count()), None);
    assert_eq!(c.run(&mut bus, Time(18)), RunExit::Limit);
    assert_eq!(c.regs().pc, CODE + 3, "the next run entered at the written pc");
    // memory through the core: an MMR is a register
    assert_eq!(c.peek(&mut bus, 0x2D), Ok(0x40));
    assert_eq!(c.poke(&mut bus, 0x1234, 0xBEEF), Ok(()));
    assert_eq!((bus.word(0x1234), c.peek(&mut bus, 0x1234)), (Some(0xBEEF), Ok(0xBEEF)));
    assert!(c.poke(&mut bus, 0x50, 1).is_err(), "a reserved MMR's write");
    assert_eq!(
        c.peek(&mut bus, 0x05),
        Ok(0),
        "L3-MMR-05: the Lead3's reserved 0x05 reads 0"
    );
    assert_eq!(
        c.peek(&mut bus, 0x1F),
        Ok(0),
        "L3-MMR-1F: the Lead3's reserved 0x1F reads 0"
    );
    assert_eq!(
        c.peek(&mut bus, 0x5C),
        Ok(0),
        "L3-MMR-RSVD: the Lead3's reserved 0x5C reads 0"
    );
}

#[test]
fn resets_by_kind() {
    let mut bus = BareBus::new();
    bus.map_ram("ram", 0, 0x2_0000);
    bus.map_rom(
        "vectors",
        0xFF_FF00,
        vec![0x6A, 0x00, 0x10, 0x00, 0x20, 0x20, 0x20, 0x20],
    );
    bus.map_rom(
        "vectors at 4201h",
        0x42_0100,
        vec![0x0A, 0x00, 0x20, 0x00, 0x20, 0x20, 0x20, 0x20],
    );
    bus.load(CODE, &nops(8));
    bus.load(0x2000, &nops(8));
    let mut c: Lead3<BareBus> = Lead3::new(Config::lead3());
    assert_eq!(c.run(&mut bus, Time(18 * 2)), RunExit::Limit);
    assert_eq!(c.regs().pc, CODE + 2, "the hardware reset's vector: IVPD = FFFFh");
    // a software reset keeps IVPD: vector 0 at 420100h; the status registers back to their reset values
    c.regs_mut().ivpd = 0x4201;
    c.regs_mut().ier = [0xFFFC, 0x7FF];
    c.regs_mut().st[1] = 0;
    c.reset(ResetKind::Software);
    assert_eq!(c.run(&mut bus, Time(18 * 3)), RunExit::Limit);
    let r = c.regs();
    assert_eq!(
        (r.pc, r.stack, r.ivpd, r.ier),
        (0x2001, ngfxe_cpu_c55x::StackMode::DualFast, 0x4201, [0xFFFC, 0x7FF])
    );
    assert!(c.intm());
    // a hardware reset: IVPD back to FFFFh, IER cleared
    c.reset(ResetKind::PowerOn);
    assert_eq!(c.run(&mut bus, Time(18 * 4)), RunExit::Limit);
    assert_eq!((c.regs().pc, c.regs().ivpd, c.regs().ier), (CODE + 1, 0xFFFF, [0, 0]));
    // a block reset is not the core's
    let before = *c.regs();
    c.reset(ResetKind::Block);
    assert_eq!(*c.regs(), before);
}

#[test]
fn interrupt_inputs_latch_into_ifr_on_their_rising_edges() {
    let (mut c, mut bus) = core_with(Config::lead3(), &nops(10));
    let lines = int_line(5).unwrap().0 | int_line(16).unwrap().0 | int_line(24).unwrap().0 | NMI_LINE.0;
    c.set_irq_inputs(ngfxe_emu_core::IrqInputs(lines));
    assert_eq!(c.run(&mut bus, Time(18)), RunExit::Limit);
    let r = c.regs();
    assert_eq!((r.ifr[0], r.ifr[1], r.nmi_pending), (1 << 5, 1 << 0 | 1 << 8, true));
    // held high, cleared by software (write 1 to clear), not latched again until the next rising edge
    c.regs_mut().ifr = [0, 0];
    assert_eq!(c.run(&mut bus, Time(18 * 3)), RunExit::Limit);
    assert_eq!(c.regs().ifr, [0, 0]);
    c.set_irq_inputs(ngfxe_emu_core::IrqInputs(0));
    assert_eq!(c.run(&mut bus, Time(18 * 4)), RunExit::Limit);
    c.set_irq_inputs(ngfxe_emu_core::IrqInputs(int_line(5).unwrap().0));
    assert_eq!(c.run(&mut bus, Time(18 * 5)), RunExit::Limit);
    assert_eq!(c.regs().ifr[0], 1 << 5);
    assert!(int_line(0).is_none() && int_line(27).is_none());
}

#[test]
fn the_units_register_without_clashes() {
    let t: Table<BareBus> = Table::new();
    assert_eq!(UNITS.len(), 3);
    // the frame's seed: every row the reset handler's first steps need, and their owners
    for (bits, unit) in [
        ("0001011E xxxxxkkk kkkk0001", "A unit"), // MOV k7, MDP05
        ("11011100 MMMMMMMM 1110xx10", "A unit"), // MOV Smem, MDP67 // not-a-model-name: an opcode bit pattern
        ("11101101 MMMMMMMM xxdd100g", "D unit"), // MOV[40] dbl(Lmem), ACx
        ("0100011E kkkk0011", "P unit"),          // BSET k4, ST1_55
        ("0000010E xCCCCCCC LLLLLLLL", "P unit"), // BCC L8
        ("0101111E 10000000", "P unit"),          // NOP_16
    ] {
        let i = row_of(bits).unwrap();
        assert_eq!(t.owner(i as u16), Some(unit), "{bits}");
        assert!(t.get(i as u16).is_some());
    }
    // no qualifier or stop row has semantics
    for (i, r) in ROWS.iter().enumerate() {
        if r.role != Role::Insn {
            assert!(t.get(i as u16).is_none(), "row {i}");
        }
    }
    let n = t.implemented();
    // every instruction row has its semantics: Table 6-1's, the Lead3's delta rows and the tools' form, all but the
    // qualifier and stop rows -- pinned, so a row that loses its handler fails here
    assert_eq!(n, 396, "{n} rows implemented of {}", ROWS.len());
}

#[test]
#[should_panic(expected = "registered already")]
fn a_row_claimed_twice_panics_at_construction() {
    let mut t: Table<BareBus> = Table::new();
    t.on("0010000E", |_, _| Ok(()));
}

#[test]
fn the_cost_model_is_a_table() {
    let m = CostModel::default();
    for r in COST_ROWS {
        assert_eq!(m.of(r.class), u32::from(r.cycles));
        assert!(r.cite.contains("SPRU374G"), "{}", r.cite);
    }
    // a changed model changes the cycles a program takes
    let mut cfg = Config::lead3();
    cfg.cost.cycles[0] = 2;
    let (mut c, mut bus) = core_with(cfg, &nops(10));
    assert_eq!(c.run(&mut bus, Time(18 * 10)), RunExit::Limit);
    assert_eq!((c.instret(), c.cycles()), (5, 10));
}
