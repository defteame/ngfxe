// SPDX-License-Identifier: MPL-2.0

//! The unknown-access policy: an unknown opcode stops with its head byte and address; an MMR the page model does not
//! declare stops; a data or program access nothing decodes stops, or raises BERR behind the knob; a row no unit
//! implements and a Lead3 delta under revision 2 stop; a stop latches until its report is taken; ports log and latch,
//! never stop.

mod support;

use ngfxe_cpu_c55x::unit::Table;
use ngfxe_cpu_c55x::{BareBus, BusFault, Config, Core, Ea, Exec, Lead3, Mode, Step, Stop, Unmapped};
use ngfxe_emu_core::AddrSpace;
use ngfxe_isa_c55x::decode::{Form, Unknown, decode};
use ngfxe_isa_c55x::encode::encode;
use ngfxe_isa_c55x::table::{Qual, ROWS, Role};
use support::{Asm, CODE, PORT16, core_with, run};

const MOV_SMEM_DST: &str = "1010DDDD MMMMMMMM";
const MOV_SRC_SMEM: &str = "1100SSSS MMMMMMMM"; // not-a-model-name: an opcode bit pattern

fn stop_of(c: &mut Lead3<BareBus>, bus: &mut BareBus) -> ngfxe_cpu_c55x::StopReport {
    loop {
        match c.step(bus) {
            Step::Ran => {}
            Step::Stopped => return c.stopped().copied().unwrap(),
            Step::Idle => panic!("idle"),
        }
    }
}

#[test]
fn an_unknown_opcode_stops_with_its_head_and_address() {
    for head in [0x8A_u8, 0xFF, 0x0A, 0xB9] {
        let mut a = Asm::default();
        a.ins("0010000E", &[], None, &[]); // NOP
        a.bytes.extend_from_slice(&[head, 0, 0, 0]);
        let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
        let r = stop_of(&mut c, &mut bus);
        assert_eq!((r.pc, r.stop), (CODE + 1, Stop::Unknown(Unknown::Head(head))));
        assert_eq!(r.instret, 1);
        assert!(r.to_string().contains(&format!("head {head:02X}h")), "{r}");
        assert_eq!(c.regs().pc, CODE + 1, "the core stays at the instruction");
    }
    // a stray qualifier, and a listed Lead3 form (an extended-register row: a stop in the Lead3's reading, `L3-XAR`)
    let (mut c, mut bus) = core_with(Config::lead3(), &[0x98, 0x20]);
    assert_eq!(
        stop_of(&mut c, &mut bus).stop,
        Stop::Unknown(Unknown::StrayQualifier(0x98))
    );
    let (mut c, mut bus) = core_with(Config::lead3(), &[0x90, 0x48]);
    assert!(matches!(
        stop_of(&mut c, &mut bus).stop,
        Stop::Unknown(Unknown::Listed(0x90, _))
    ));
}

#[test]
fn a_fetch_from_the_mmr_block_s_program_addresses_stops() {
    // SPRU371F §3.1: program addresses 000000h-0000BFh correspond to the MMRs, and code there is advised against: a
    // branch to 0080h stops at the fetch; 00C0h runs
    for (target, stops) in [(0x0080u32, true), (0x00C0, false)] {
        let mut a = Asm::default();
        a.ins("01101010 PPPPPPPP PPPPPPPP PPPPPPPP", &[(b'P', target)], None, &[]);
        let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
        bus.load(target, &[0x20; 4]);
        run(&mut c, &mut bus, 1);
        let s = c.step(&mut bus);
        assert_eq!(s == Step::Stopped, stops, "{target:#x}");
        if stops {
            assert!(matches!(c.stopped().unwrap().stop, Stop::Invalid(_)));
        }
    }
}

#[test]
fn a_qualifier_on_an_instruction_without_its_operand_stops() {
    // SPRU374G pp. 5-149, 5-237, 5-363: .CR, mmap and port qualify memory operands: B #8100h.CR stops, as do mmap and
    // port on a register move; MOV *AR2, T0 .CR runs
    for (bits, fields, q, stops) in [
        (
            "01101010 PPPPPPPP PPPPPPPP PPPPPPPP",
            vec![(b'P', 0x8100u32)],
            Qual::Cr,
            true,
        ),
        ("0010001E SSSSDDDD", vec![(b'S', 4), (b'D', 5)], Qual::Mmap, true),
        ("0010001E SSSSDDDD", vec![(b'S', 4), (b'D', 5)], Qual::PortRead, true),
        (
            "1010DDDD MMMMMMMM",
            vec![(b'D', 4), (b'M', 2 << 5 | 1)],
            Qual::Cr,
            false,
        ),
    ] {
        let mut a = Asm::default();
        a.ins(bits, &fields, None, &[q]);
        let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
        // a valid circular buffer for .CR: 16 words at BSA23 = 0400h, AR2 inside it
        let r = c.regs_mut();
        (r.ar[2], r.bk[0], r.bsa[1]) = (0x0004, 16, 0x0400);
        let s = c.step(&mut bus);
        assert_eq!(s == Step::Stopped, stops, "{bits} {q:?}");
        if stops {
            assert!(matches!(c.stopped().unwrap().stop, Stop::Invalid(_)), "{bits}");
        }
    }
}

#[test]
fn a_pair_longer_than_six_bytes_stops() {
    // SPRU374G §2.2: "Total size of both instructions may not exceed 6 bytes": MOV #k16, CDP (4 bytes) with MOV #k12,
    // BRC0 (3) stops, with ADD #1, AC0 (2) runs
    for (bits, fields, stops) in [
        ("0001011E kkkkkkkk kkkk1001", vec![(b'k', 5u32)], true),
        ("0100000E kkkkDDDD", vec![(b'k', 1), (b'D', 0)], false),
    ] {
        let mut a = Asm::default();
        a.ins("01111000 kkkkkkkk kkkkkkkk xxx0010x", &[(b'k', 0x0400)], None, &[]);
        a.par(bits, &fields);
        let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
        let s = c.step(&mut bus);
        assert_eq!(s == Step::Stopped, stops, "{bits}");
        if stops {
            assert!(matches!(c.stopped().unwrap().stop, Stop::Pair(_)));
        }
    }
}

#[test]
fn a_stop_latches_until_its_report_is_taken() {
    let (mut c, mut bus) = core_with(Config::lead3(), &[0x8A]);
    assert_eq!(c.step(&mut bus), Step::Stopped);
    assert_eq!(c.step(&mut bus), Step::Stopped, "latched");
    assert!(c.take_stop().is_some());
    assert!(c.take_stop().is_none());
    assert_eq!(c.step(&mut bus), Step::Stopped, "the same bytes stop again");
    assert_eq!(c.instret(), 0);
}

#[test]
fn an_unknown_mmr_stops_and_a_declared_one_does_not() {
    // the reads of the reserved 05h, 1Fh and 50h-5Fh load 0 and their writes stop, revision 2's 2Ch and 2Dh too
    // (R2-MMR-RSVD), and the Lead3's 4Eh and 4Fh (no SPH, no CDPH) (L3-MMR-05, L3-MMR-1F, L3-MMR-RSVD and L3-MMR-5C)
    for (cfg, addr, read_stops, write_stops) in [
        (Config::lead3(), 0x05, false, true),
        (Config::rev2(), 0x05, false, true),
        (Config::lead3(), 0x1F, false, true),
        (Config::rev2(), 0x1F, false, true),
        (Config::lead3(), 0x50, false, true),
        (Config::lead3(), 0x5C, false, true),
        (Config::lead3(), 0x5F, false, true),
        (Config::lead3(), 0x4E, false, true),
        (Config::lead3(), 0x4F, false, true),
        (Config::rev2(), 0x50, false, true),
        (Config::rev2(), 0x4E, false, false),
        (Config::lead3(), 0x37, false, false),
        (Config::rev2(), 0x5C, false, true),
        (Config::rev2(), 0x5F, false, true),
        (Config::rev2(), 0x2C, false, true),
        (Config::rev2(), 0x2D, false, true),
        (Config::rev2(), 0x37, false, false),
        (Config::rev2(), 0x1E, false, false),
    ] {
        for write in [false, true] {
            let stops = if write { write_stops } else { read_stops };
            let mut a = Asm::default();
            if write {
                a.ins(MOV_SRC_SMEM, &[(b'S', 9), (b'M', addr << 1)], None, &[Qual::Mmap]);
            } else {
                a.ins(MOV_SMEM_DST, &[(b'D', 9), (b'M', addr << 1)], None, &[Qual::Mmap]);
            }
            let (mut c, mut bus) = core_with(cfg, &a.bytes);
            c.regs_mut().ar[1] = 0xBEEF;
            let s = c.step(&mut bus);
            if stops {
                assert_eq!(s, Step::Stopped, "{:?} {addr:02X}h", cfg.page);
                let r = c.take_stop().unwrap();
                assert_eq!(
                    r.stop,
                    Stop::UnknownMmr {
                        addr: addr as u8,
                        write
                    }
                );
                assert_eq!(r.pc, CODE);
            } else {
                assert_eq!(s, Step::Ran, "{:?} {addr:02X}h: {:?}", cfg.page, c.stopped());
                if !write && write_stops {
                    assert_eq!(c.regs().ar[1], 0, "{:?}: the reserved {addr:02X}h reads 0", cfg.page);
                }
            }
        }
    }
}

#[test]
fn a_multiply_may_move_a_pointer_past_a_reserved_register() {
    // R2-MMR-RSVD's evidence, an OMAP phone's rate converter: MPYM *AR0, *(CDP + T0), AC0 with AR0 = 5, a count in its
    // table, moves CDP by T0; the next instruction clears AC0
    let code = [0xD1, 0x01, 0x03, 0x20];
    let (mut c, mut bus) = core_with(Config::rev2(), &code);
    // as the phone's program runs: out of a reset the step would be AR0's
    assert!(c.set_mode(Mode::C54cm, false));
    let r = c.regs_mut();
    (r.ar[0], r.arh[0], r.cdp, r.t[0]) = (5, 0, 0x0400, 12);
    assert_eq!(c.step(&mut bus), Step::Ran, "{:?}", c.stopped());
    assert_eq!((c.regs().cdp, c.regs().ar[0]), (0x040C, 5));
}

#[test]
fn a_read_of_a_register_as_ymem_is_a_bus_error_the_program_goes_on_from() {
    // R2-YMEM-MMR's evidence, an OMAP phone's video filter: AMAR *AR1 :: MPY *AR0+, uns(*CDP), AC0 with AR0 = 0, a
    // list's end; data word 0 is IER0, which the C bus does not reach
    let code = [0x82, 0x20, 0x1C, 0x40, 0x20];
    let ready = |cfg| {
        let (mut c, mut bus) = core_with(cfg, &code);
        bus.load(0x0400 << 1, &[0x40, 0x00]);
        let r = c.regs_mut();
        (r.ier[0], r.ar[0], r.arh[0], r.cdp, r.ac[0]) = (0x0120, 0, 0, 0x0400, 0x1234_5678);
        (c, bus)
    };
    let (mut c, mut bus) = ready(Config::rev2());
    assert_eq!(c.step(&mut bus), Step::Ran, "{:?}", c.stopped());
    let r = c.regs();
    assert_eq!((r.ac[0], r.ar[0], r.ifr[1]), (0, 1, 0x0100), "the word read is 0");
    assert!(c.mode(Mode::Cberr));
    // the Lead3's core stops there: no program of its own shows more
    let (mut c, mut bus) = ready(Config::lead3());
    assert!(matches!(
        stop_of(&mut c, &mut bus).stop,
        Stop::Unmapped {
            addr: 0,
            write: false,
            fault: BusFault::Refused,
            ..
        }
    ));
}

#[test]
fn an_access_nothing_decodes_stops_or_raises_berr_behind_the_knob() {
    // MOV *abs16(#1234h), AR1 with DPH = 70h: word 701234h, which the RAM harness does not map
    let mut a = Asm::default();
    a.ins(MOV_SMEM_DST, &[(b'D', 9), (b'M', 0x11)], Some(0x1234), &[]);
    let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
    c.regs_mut().dph = 0x70;
    let r = stop_of(&mut c, &mut bus);
    assert_eq!(
        r.stop,
        Stop::Unmapped {
            space: AddrSpace::Data,
            addr: 0x70_1234,
            write: false,
            fault: BusFault::Unmapped
        }
    );
    // BERR: the read completes as 0, IFR1's BERRINTF (bit 8) is set, the run goes on
    let (mut c, mut bus) = core_with(
        Config {
            unmapped: Unmapped::Berr,
            ..Config::lead3()
        },
        &a.bytes,
    );
    c.regs_mut().dph = 0x70;
    c.regs_mut().ar[1] = 0xFFFF;
    run(&mut c, &mut bus, 1);
    assert_eq!((c.regs().ar[1], c.regs().ifr[1] & 0x100), (0, 0x100));
    // a write to ROM is refused: MOV AR1, *abs16(#100h) into the flash-like ROM at page 40h (past the MMR block,
    // which under the Lead3 is in every page)
    let mut a = Asm::default();
    a.ins(MOV_SRC_SMEM, &[(b'S', 9), (b'M', 0x11)], Some(0x100), &[]);
    let mut bus = BareBus::new();
    bus.map_ram("ram", 0, 0x2_0000);
    bus.map_rom("rom", 0x80_0000, vec![0; 0x400]);
    bus.load(CODE, &a.bytes);
    let mut c: Lead3<BareBus> = Lead3::new(Config::lead3());
    c.force_pc(CODE);
    c.regs_mut().dph = 0x40;
    let r = stop_of(&mut c, &mut bus);
    assert!(
        matches!(
            r.stop,
            Stop::Unmapped {
                write: true,
                fault: BusFault::Refused,
                ..
            }
        ),
        "{r}"
    );
    // a fetch nothing decodes
    let (mut c, mut bus) = core_with(Config::lead3(), &[]);
    c.force_pc(0x30_0000);
    assert!(matches!(
        stop_of(&mut c, &mut bus).stop,
        Stop::Unmapped {
            space: AddrSpace::Program,
            ..
        }
    ));
}

#[test]
fn a_refused_access_follows_the_same_policy() {
    // Exec::refuse: an access its operand cannot make (a byte of an MMR, SPRU371F §6.7): a stop naming the address,
    // or BERR behind the knob
    for (ea, space, addr) in [
        (Ea::Mmr(0x12), AddrSpace::Data, 0x12),
        (Ea::Data(0x40_1234), AddrSpace::Data, 0x40_1234),
        (Ea::Io(0x5803), AddrSpace::Io, 0x5803),
    ] {
        let mut core = Core::new(Config::lead3());
        let mut bus = BareBus::new();
        let mut x = Exec::new(&mut core, &mut bus, CODE, CODE);
        assert_eq!(
            x.refuse(ea, true),
            Err(Stop::Unmapped {
                space,
                addr,
                write: true,
                fault: BusFault::Refused
            })
        );
        let mut core = Core::new(Config {
            unmapped: Unmapped::Berr,
            ..Config::lead3()
        });
        let mut x = Exec::new(&mut core, &mut bus, CODE, CODE);
        assert_eq!(x.refuse(ea, false), Ok(()));
        assert_eq!(core.regs.ifr[1] & 0x100, 0x100, "BERRINTF");
    }
}

#[test]
fn a_stack_access_into_the_mmr_block_is_refused() {
    // SPRU371F Table 6-20: a stack access (call, return, intr, trap, push, pop) cannot reach an MMR: a bus error. With
    // SP = 1 in page 0 a push's top is IFR0 (0x0000 after the decrement: IER0), a pop's the word at 0x0001
    for (sp, push) in [(0x0001u16, true), (0x0001, false), (0x0061, true)] {
        let mut core = Core::new(Config::lead3());
        core.regs.sp = sp;
        let mut bus = BareBus::new();
        bus.map_ram("page 0", 0, 0x2_0000);
        let mut x = Exec::new(&mut core, &mut bus, CODE, CODE);
        let r = if push { x.push(0x1234) } else { x.pop().map(|_| ()) };
        match sp {
            0x0061 => assert_eq!(r, Ok(()), "a top past the MMRs is memory"),
            _ => assert!(
                matches!(
                    r,
                    Err(Stop::Unmapped {
                        fault: BusFault::Refused,
                        ..
                    })
                ),
                "SP {sp:04X} push {push}: {r:?}"
            ),
        }
    }
}

#[test]
fn ports_log_and_latch() {
    // MOV AR1, port(#1234h); MOV port(#1234h), AR2; MOV port(#4321h), AR3
    let mut a = Asm::default();
    a.ins(MOV_SRC_SMEM, &[(b'S', 9), (b'M', PORT16)], Some(0x1234), &[]);
    a.ins(MOV_SMEM_DST, &[(b'D', 10), (b'M', PORT16)], Some(0x1234), &[]);
    a.ins(MOV_SMEM_DST, &[(b'D', 11), (b'M', PORT16)], Some(0x4321), &[]);
    let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
    c.regs_mut().ar[1] = 0xCAFE;
    c.regs_mut().ar[3] = 0xFFFF;
    run(&mut c, &mut bus, 3);
    assert_eq!((c.regs().ar[2], c.regs().ar[3]), (0xCAFE, 0));
    let p = bus.ports()[&0x1234];
    assert_eq!(
        (p.value, p.reads, p.writes, p.first_pc, p.first_write),
        (0xCAFE, 1, 1, CODE, true)
    );
    assert_eq!(bus.io_log().len(), 3);
}

/// An instruction row no unit implements whose encoding with every field 0 decodes back to it, with those bytes. The
/// row is looked up, never named, so the test holds whichever rows the units implement. The hardware extensions' two
/// rows are no unit's: they run as `copr()` operations (`ngfxe_cpu_c55x::copr`).
fn an_unimplemented_row() -> Option<(u16, Vec<u8>)> {
    let t: Table<BareBus> = Table::new();
    (0..ROWS.len()).find_map(|i| {
        let copr = [ngfxe_isa_c55x::copr::STORE, ngfxe_isa_c55x::copr::K6].contains(&(i as u16));
        if ROWS[i].role != Role::Insn || t.get(i as u16).is_some() || copr {
            return None;
        }
        let e = encode(i, &[], false, None, &[]).ok()?;
        match decode(e.bytes()).form {
            Form::Known(k) if usize::from(k.row) == i => Some((i as u16, e.bytes().to_vec())),
            _ => None,
        }
    })
}

#[test]
fn unimplemented_rows_and_deltas_outside_revision_2_stop() {
    // a row no unit implements stops, naming it (when there is one)
    if let Some((row, bytes)) = an_unimplemented_row() {
        let (mut c, mut bus) = core_with(Config::lead3(), &bytes);
        let r = stop_of(&mut c, &mut bus);
        assert_eq!((r.pc, r.stop), (CODE, Stop::Unimplemented(row)), "{r}");
        assert!(r.to_string().contains("not implemented"), "{r}");
    }
    // NOP_16 runs in both, alone and as a pair's second (R2-NOP16)
    for cfg in [Config::lead3(), Config::rev2()] {
        let (mut c, mut bus) = core_with(cfg, &[0x5E, 0x80]);
        run(&mut c, &mut bus, 1);
        assert_eq!(c.regs().pc, CODE + 2);
        let (mut c, mut bus) = core_with(cfg, &[0x20, 0x5F, 0x80]);
        run(&mut c, &mut bus, 1);
        assert_eq!(c.regs().pc, CODE + 3);
    }
    // MOV #40h, MDP05, a Lead3 delta: runs on the Lead3, stops under revision 2 (which has the loads from memory alone:
    // R2-MDP-LOAD)
    let (mut c, mut bus) = core_with(Config::lead3(), &[0x16, 0x04, 0x01]);
    run(&mut c, &mut bus, 1);
    assert_eq!(c.regs().mdp05, 0x40);
    let (mut c, mut bus) = core_with(Config::rev2(), &[0x16, 0x04, 0x01]);
    assert!(matches!(stop_of(&mut c, &mut bus).stop, Stop::NotInModel(_)));
    // with its enable bit after an instruction: a pair on the Lead3. Under revision 2 it is no instruction and has no
    // enable bit: the instruction before runs alone and the delta stops at its own address (SPRU374G §2.2)
    let (mut c, mut bus) = core_with(Config::lead3(), &[0x20, 0x17, 0x04, 0x01]);
    run(&mut c, &mut bus, 1);
    assert_eq!(c.regs().pc, CODE + 4, "a pair on the Lead3");
    let (mut c, mut bus) = core_with(Config::rev2(), &[0x20, 0x17, 0x04, 0x01]);
    run(&mut c, &mut bus, 1);
    let r = stop_of(&mut c, &mut bus);
    assert_eq!((r.pc, matches!(r.stop, Stop::NotInModel(_))), (CODE + 1, true), "{r}");
    // MOV dbl(*AR3), XAR1, an extended-register row: a listed stop on the Lead3; under revision 2 its own row
    // (SPRU374G p. 5-270), which the A unit runs
    let mut a = Asm::default();
    a.ins("11101101 MMMMMMMM YYYY1111", &[(b'M', 0x61), (b'Y', 9)], None, &[]);
    let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
    assert!(matches!(
        stop_of(&mut c, &mut bus).stop,
        Stop::Unknown(Unknown::Listed(..))
    ));
    let (mut c, mut bus) = core_with(Config::rev2(), &a.bytes);
    assert_eq!(c.step(&mut bus), Step::Ran, "{:?}", c.stopped());
}

#[test]
fn the_reset_vector_chooses_the_stack_and_an_illegal_choice_stops() {
    // the Lead3 reads 10 (every build's 0x6A) as its own dual stacks with slow return (L3-STACK; revision 2's 32-bit
    // reading is in tests/p_flow.rs)
    for (first, want) in [
        (0x0A, Some(ngfxe_cpu_c55x::StackMode::DualFast)),
        (0x1A, Some(ngfxe_cpu_c55x::StackMode::DualSlow)),
        (0x6A, Some(ngfxe_cpu_c55x::StackMode::DualSlow)),
        (0x3A, None),
    ] {
        let mut bus = BareBus::new();
        bus.map_ram("ram", 0, 0x2_0000);
        bus.map_rom(
            "vectors",
            0xFF_FF00,
            vec![first, 0x00, 0x10, 0x00, 0x20, 0x20, 0x20, 0x20],
        );
        bus.load(CODE, &[0x20]);
        let mut c: Lead3<BareBus> = Lead3::new(Config::lead3());
        let s = c.step(&mut bus);
        match want {
            Some(m) => {
                assert_eq!(s, Step::Ran);
                assert_eq!((c.regs().stack, c.regs().pc), (m, CODE + 1));
            }
            None => {
                assert_eq!(s, Step::Stopped);
                assert_eq!(
                    c.take_stop().map(|r| (r.pc, r.stop)),
                    Some((0xFF_FF00, Stop::StackConfig))
                );
            }
        }
    }
}

#[test]
fn the_lead3s_mmr_37h_is_an_acknowledgement_a_write_leaves() {
    // L3-MMR-37, L3-CACLR-ACK: bits 0-1 read ST3_55's idle requests, bit 13 its cache clear, the other bits 0; the
    // handlers' restores write the word and nothing changes
    let mut a = Asm::default();
    a.ins(MOV_SRC_SMEM, &[(b'S', 9), (b'M', 0x37 << 1)], None, &[Qual::Mmap]);
    a.ins(MOV_SMEM_DST, &[(b'D', 10), (b'M', 0x37 << 1)], None, &[Qual::Mmap]);
    let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
    c.regs_mut().ar[1] = 0xFFFF;
    c.regs_mut().st[3] |= 0x0003;
    assert_eq!((c.step(&mut bus), c.step(&mut bus)), (Step::Ran, Step::Ran));
    assert_eq!(c.regs().ar[2], 0x0003);
}
