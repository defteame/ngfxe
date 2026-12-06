// SPDX-License-Identifier: MPL-2.0

//! **The engine's safe executor over the toy guest's register file and memory**: the IR's structured control, a soft
//! TLB's miss and an access's byte order run as the IR means them.

use ngfxe_xlat::exec::{Ctx, Executor, Safe};
use ngfxe_xlat::field::W;
use ngfxe_xlat::frame::Frame;
use ngfxe_xlat::ir::{Acc, Bin, Func, Inst, Order, Val};
use ngfxe_xlat::mem::TlbEntry;
use ngfxe_xlat_testkit::toy::{PHYS, R, Regs, Toy};

/// A 32-bit little-endian access that leaves at exit site 7 when the TLB misses.
const LE32: Acc = Acc::new(W::B32, Order::Le, 7);

/// The toy's registers with virtual page 0 mapped for reads and writes onto physical page 0.
fn mapped() -> Regs {
    let mut r = Regs::new();
    r.tlb[0] = TlbEntry {
        read: 0,
        write: 0,
        addend: 0,
    };
    r
}

fn run(f: &Func, regs: &mut Regs, mem: &mut [u8]) -> u16 {
    let mut ex = Safe::new();
    let code = Executor::<Toy>::compile(&mut ex, f);
    let mut frame = Frame::new();
    let mut ports = ();
    let mut log = Vec::new();
    ex.run(
        &code,
        &mut Ctx::<Toy> {
            regs,
            mem,
            frame: &mut frame,
            ports: &mut ports,
            writes: Some(&mut log),
            lookup: None,
        },
    )
}

/// A loop counting a register down, a conditional exit inside it, the memory read and written through the soft
/// TLB, the epilogue's write-back: the structured control as the IR means it.
#[test]
fn loops_ifs_exits_and_the_epilogue() {
    // v0 = r0; loop { if v0 == 0 { exit 3 }; mem[0x100] += 1; v0 -= 1 }; epilogue: r0 = v0
    let f = Func {
        nvars: 4,
        prologue: vec![Inst::Load(0, R[0])],
        body: vec![Inst::Loop(vec![
            Inst::Bin(1, Bin::Eq, Val::V(0), Val::C(0)),
            Inst::If(Val::V(1), vec![Inst::Exit(3)], vec![]),
            Inst::Read(2, Val::C(0x100), LE32),
            Inst::Bin(2, Bin::Add, Val::V(2), Val::C(1)),
            Inst::Write(Val::C(0x100), Val::V(2), LE32),
            Inst::Bin(0, Bin::Sub, Val::V(0), Val::C(1)),
        ])],
        epilogue: vec![Inst::Store(R[0], Val::V(0))],
        ..Func::default()
    };
    let mut r = mapped();
    r.r[0] = 5;
    let mut mem = vec![0u8; PHYS];
    assert_eq!(run(&f, &mut r, &mut mem), 3);
    assert_eq!(r.r[0], 0);
    assert_eq!(u32::from_le_bytes([mem[0x100], mem[0x101], mem[0x102], mem[0x103]]), 5);
}

/// An access the TLB does not map leaves at its miss's exit before it writes anything; an access's byte order is
/// its own.
#[test]
fn a_miss_leaves_at_its_exit_and_the_byte_order_is_the_access() {
    let f = Func {
        nvars: 2,
        body: vec![
            Inst::Write(Val::C(0x10), Val::C(0x1122_3344), Acc::new(W::B32, Order::Be, 7)),
            Inst::Read(0, Val::C(0x10), Acc::new(W::B16, Order::Le, 7)),
            Inst::Store(R[1], Val::V(0)),
            // page 1: not mapped
            Inst::Read(1, Val::C(0x1010), LE32),
            Inst::Store(R[2], Val::C(9)),
            Inst::Exit(1),
        ],
        ..Func::default()
    };
    let mut r = mapped();
    let mut mem = vec![0u8; PHYS];
    assert_eq!(run(&f, &mut r, &mut mem), 7);
    assert_eq!(mem[0x10..0x14], [0x11, 0x22, 0x33, 0x44]);
    assert_eq!(r.r[1], 0x2211);
    assert_eq!(r.r[2], 0);
    // mapped, it runs to its end
    r.tlb[1] = TlbEntry {
        read: 0x1000,
        write: TlbEntry::NONE,
        addend: 0,
    };
    assert_eq!(run(&f, &mut r, &mut mem), 1);
    assert_eq!(r.r[2], 9);
}

/// `Break` and `Continue` by depth out of nested loops.
#[test]
fn break_and_continue_by_depth() {
    // v0 counts outer iterations; the inner loop breaks out of both at the third
    let f = Func {
        nvars: 3,
        prologue: vec![Inst::Set(0, Val::C(0))],
        body: vec![
            Inst::Loop(vec![
                Inst::Bin(0, Bin::Add, Val::V(0), Val::C(1)),
                Inst::Loop(vec![
                    Inst::Bin(1, Bin::LtU, Val::V(0), Val::C(3)),
                    Inst::If(Val::V(1), vec![Inst::Continue(1)], vec![Inst::Break(1)]),
                ]),
            ]),
            Inst::Exit(1),
        ],
        epilogue: vec![Inst::Store(R[3], Val::V(0))],
        ..Func::default()
    };
    let mut r = Regs::new();
    let mut mem = vec![0u8; PHYS];
    assert_eq!(run(&f, &mut r, &mut mem), 1);
    assert_eq!(r.r[3], 3);
}
