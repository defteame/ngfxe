// SPDX-License-Identifier: MPL-2.0

//! **The ARM-shaped toy guest** (the engine's proof): a second implementor of the guest ABI, small and wholly unlike
//! the C55x where an ARM guest breaks a translator built for a DSP — so the engine cannot pass it while it assumes the
//! C55x. No ARM decoder: eight 32-bit registers, a pc, fixed 32-bit instructions, and:
//!
//! - **byte-addressed little-endian memory through a soft TLB** ([`Mem::Tlb`], read inline by every executor): 64 KiB
//!   of physical memory in 4 KiB pages, 256 KiB of virtual space mapped by a page table the interpreter walks, a
//!   direct-mapped TLB of 16 entries in the register file ([`Regs::tlb`]) that the interpreter refills on a miss — 8-,
//!   16- and 32-bit accesses, and **a byte order per access** (`LDRBE`/`STRBE` big-endian);
//! - **a load that faults with precise state**: an access the TLB does not map for it — no entry, a page not mapped, a
//!   write to a read-only page, a misaligned access — leaves the block at its miss's exit (`Acc::miss`) with the state
//!   as the instruction found it, and the interpreter takes the data abort (`FAR`, `FSR`, `LR`, the vector) or refills;
//! - **blocks keyed by physical address that survive a TLB flush**: the run loop's table keys a block by where its code
//!   lies ([`crate::run::Identity`]); `TLBFLUSH` and `MAP` move every link's generation, not the blocks, which are
//!   found again by their physical address;
//! - **invalidation by another bus master's write**: a DMA write into a page of code ([`Machine::dma`]) drops that
//!   page's blocks, and so does the core's own write there (a page marked executable: its TLB write tag none, every
//!   write the slow path's);
//! - **an interrupt checked at block ends**: an IRQ line raised between runs is taken where no block begins
//!   ([`crate::run::Core::identity`]), at the boundary the interpreter takes it;
//! - **every executor**: the safe one (this crate's tests), the desktop's (`ngfxe-xlat-native`'s tests) and the
//!   browser's (`ngfxe-xlat-web`'s `toy` leg in Node), **and the maker's wire**: a block made from its copies as bytes
//!   ([`Toy`]'s [`Wire`]).
//!
//! [`check`] runs the scenario ([`scenario`]) under the toy's run loop ([`crate::run`]) over an executor and under the
//! interpreter alone, and compares the two machines whole; [`check_random`] does the same with a program, interrupts and
//! rewritten code made from a number.

use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;
use core::mem::offset_of;

use ngfxe_digest::fnv::{FNV1A64_OFFSET, fnv1a64_u32_le};

use ngfxe_xlat::build::{Builder, ExitKind, ExitSite};
use ngfxe_xlat::exec::{Ctx, Executor, Made};
use ngfxe_xlat::field::{Field, FieldInfo, W};
use ngfxe_xlat::frame::{CYCLES, Frame, Head, INSTR, NCTR, STEPS};
use ngfxe_xlat::guest::{Block, Guest, Table, Tag};
use ngfxe_xlat::ir::{Acc, Bin, Func, Inst, Order, Val};
use ngfxe_xlat::mem::{Mem, TlbEntry};
use ngfxe_xlat::wire::{BAD, Got, In, Make, Out, Reasons, Wire, check_header, get_code, header, put_code};

use crate::run::{Core, Identity, RunStats, Runner};

/// A page's size, as a power of two (4 KiB).
pub const PAGE: u8 = 12;
/// The physical memory's bytes (16 pages).
pub const PHYS: usize = 0x1_0000;
/// The soft TLB's entries.
pub const TLB: usize = 16;
/// The virtual pages the page table maps (256 KiB).
pub const VPAGES: usize = 64;
/// The most instructions a block holds.
pub const MAX_BLOCK: usize = 16;
/// The scenario's loop's head ([`scenario`]).
pub const LOOP: u32 = 0x70;

/// A page table entry's flags: mapped.
pub const PTE_V: u32 = 1;
/// … writable.
pub const PTE_W: u32 = 2;
/// … executable: code may lie there, every write the slow path's (the page's blocks dropped).
pub const PTE_X: u32 = 4;

/// The data abort's vector.
pub const VEC_DABT: u32 = 0x10;
/// The prefetch abort's.
pub const VEC_PABT: u32 = 0x0C;
/// The interrupt's.
pub const VEC_IRQ: u32 = 0x18;

/// **The toy's register file** (its context: the fields' home, the soft TLB inside it).
#[derive(Clone, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct Regs {
    /// r0–r7.
    pub r: [u32; 8],
    /// The pc.
    pub pc: u32,
    /// The link register an exception writes (the instruction faulted, or the one interrupted).
    pub lr: u32,
    /// The fault's address.
    pub far: u32,
    /// The fault's status: 1 not mapped, 2 not writable, 3 misaligned, 4 a fetch's.
    pub fsr: u32,
    /// Interrupts taken.
    pub irq_on: bool,
    /// **The soft TLB** ([`Mem::Tlb`]): entry `(va >> 12) & 15` of each virtual page met.
    pub tlb: [TlbEntry; TLB],
}

impl Regs {
    /// Everything zero, the TLB empty.
    #[must_use]
    pub fn new() -> Regs {
        Regs {
            r: [0; 8],
            pc: 0,
            lr: 0,
            far: 0,
            fsr: 0,
            irq_on: false,
            tlb: [TlbEntry::EMPTY; TLB],
        }
    }
}

impl Default for Regs {
    fn default() -> Regs {
        Regs::new()
    }
}

/// r0–r7's fields.
pub const R: [Field; 8] = [
    Field::new(0),
    Field::new(1),
    Field::new(2),
    Field::new(3),
    Field::new(4),
    Field::new(5),
    Field::new(6),
    Field::new(7),
];
/// The pc's.
pub const PC: Field = Field::new(8);
/// The frame's budget (fields 9–12, the link register, the fault address and status and the interrupt enable, are
/// [`FIELDS`]' alone: no block names them).
pub const BUDGET: Field = Field::new(13);
/// Counter: the data accesses' reads (the toy's first of the guest's own three; the third it leaves at 0).
pub const READS: usize = 3;
/// Counter: their writes.
pub const WRITES: usize = 4;

/// The frame's counters.
pub const COUNTERS: [Field; NCTR] = [
    Field::new(14),
    Field::new(15),
    Field::new(16),
    Field::new(17),
    Field::new(18),
    Field::new(19),
];

/// **The toy's field table**.
pub const FIELDS: [FieldInfo; 20] = [
    FieldInfo::reg("r0", offset_of!(Regs, r), W::B32),
    FieldInfo::reg("r1", offset_of!(Regs, r) + 4, W::B32),
    FieldInfo::reg("r2", offset_of!(Regs, r) + 8, W::B32),
    FieldInfo::reg("r3", offset_of!(Regs, r) + 12, W::B32),
    FieldInfo::reg("r4", offset_of!(Regs, r) + 16, W::B32),
    FieldInfo::reg("r5", offset_of!(Regs, r) + 20, W::B32),
    FieldInfo::reg("r6", offset_of!(Regs, r) + 24, W::B32),
    FieldInfo::reg("r7", offset_of!(Regs, r) + 28, W::B32),
    FieldInfo::reg("pc", offset_of!(Regs, pc), W::B32),
    FieldInfo::reg("lr", offset_of!(Regs, lr), W::B32),
    FieldInfo::reg("far", offset_of!(Regs, far), W::B32),
    FieldInfo::reg("fsr", offset_of!(Regs, fsr), W::B32),
    FieldInfo::reg("irq on", offset_of!(Regs, irq_on), W::B1),
    FieldInfo::slot("frame budget", offset_of!(Head, budget)),
    FieldInfo::slot("frame steps", Head::counter_offset(STEPS)),
    FieldInfo::slot("frame instr", Head::counter_offset(INSTR)),
    FieldInfo::slot("frame cycles", Head::counter_offset(CYCLES)),
    FieldInfo::slot("frame reads", Head::counter_offset(READS)),
    FieldInfo::slot("frame writes", Head::counter_offset(WRITES)),
    FieldInfo::slot("frame hits", Head::counter_offset(NCTR - 1)),
];

/// **The toy guest**.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Toy;

impl Guest for Toy {
    const TAG: Tag = Tag { id: 0x7E, name: "toy" };

    type Regs = Regs;
    type Part = ();
    type Ports<'a> = ();
    type Block = ToyBlock;
    type Copied = Copied;

    const FIELDS: &'static [FieldInfo] = &FIELDS;
    const PC: Field = PC;
    const BUDGET: Field = BUDGET;
    const COUNTERS: [Field; NCTR] = COUNTERS;
    const AGES: &'static [Field] = &[];
    const MEM: Mem = Mem::Tlb {
        offset: offset_of!(Regs, tlb) as u32,
        bits: 4,
        page: PAGE,
        bytes: PHYS,
    };
    const ATTR: Table = Table::NONE;
    const MIRROR: Table = Table::NONE;

    fn get(r: &Regs, fr: &Frame<()>, f: Field) -> i64 {
        let h = &fr.head;
        match f.index() {
            i @ 0..=7 => i64::from(r.r[i]),
            8 => i64::from(r.pc),
            9 => i64::from(r.lr),
            10 => i64::from(r.far),
            11 => i64::from(r.fsr),
            12 => i64::from(r.irq_on),
            i @ 13..=19 => h.slot(i - 13) as i64,
            _ => 0,
        }
    }

    fn set(r: &mut Regs, fr: &mut Frame<()>, f: Field, v: i64) {
        let h = &mut fr.head;
        match f.index() {
            i @ 0..=7 => r.r[i] = v as u32,
            8 => r.pc = v as u32,
            9 => r.lr = v as u32,
            10 => r.far = v as u32,
            11 => r.fsr = v as u32,
            12 => r.irq_on = v != 0,
            i @ 13..=19 => *h.slot_mut(i - 13) = v as u64,
            _ => {}
        }
    }

    fn tlb(r: &Regs) -> &[TlbEntry] {
        &r.tlb
    }
}

// ---- the instructions --------------------------------------------------------------------------------------------

/// The instructions' operation codes (bits 31–24; `rd` bits 22–20, `rn` 18–16, `rm` 14–12, an immediate bits 15–0).
pub mod op {
    /// `MOVI rd, imm16`.
    pub const MOVI: u32 = 0x01;
    /// `ADD rd, rn, rm`.
    pub const ADD: u32 = 0x02;
    /// `SUB rd, rn, rm`.
    pub const SUB: u32 = 0x03;
    /// `ADDI rd, rn, simm16`.
    pub const ADDI: u32 = 0x04;
    /// `LDR rd, [rn, simm16]`: 32 bits, little-endian.
    pub const LDR: u32 = 0x05;
    /// `STR rd, [rn, simm16]`.
    pub const STR: u32 = 0x06;
    /// `LDRB`: 8 bits.
    pub const LDRB: u32 = 0x07;
    /// `STRB`.
    pub const STRB: u32 = 0x08;
    /// `LDRH`: 16 bits, little-endian.
    pub const LDRH: u32 = 0x09;
    /// `STRH`.
    pub const STRH: u32 = 0x0A;
    /// `LDRBE`: 32 bits, big-endian (a byte order per access).
    pub const LDRBE: u32 = 0x0B;
    /// `STRBE`.
    pub const STRBE: u32 = 0x0C;
    /// `B simm16`: to `pc + 4 + 4·simm16`.
    pub const B: u32 = 0x10;
    /// `BNE rn, simm16`: there when `rn` is not 0.
    pub const BNE: u32 = 0x11;
    /// `TLBFLUSH`: the soft TLB emptied.
    pub const TLBFLUSH: u32 = 0x20;
    /// `MAP rn, rm`: page table entry `rn & 63` set to `rm`, the TLB emptied.
    pub const MAP: u32 = 0x21;
    /// `EI`: interrupts taken.
    pub const EI: u32 = 0x22;
    /// `RFI`: back to `lr`, interrupts taken.
    pub const RFI: u32 = 0x23;
    /// `HALT` (and any undefined code).
    pub const HALT: u32 = 0x3F;
}

/// An instruction: `op`, `rd`, `rn`, `rm`, the 16-bit immediate.
#[must_use]
pub const fn ins(op: u32, rd: u32, rn: u32, rm: u32, imm: i32) -> u32 {
    op << 24 | (rd & 7) << 20 | (rn & 7) << 16 | (rm & 7) << 12 | (imm as u32 & 0xFFFF)
}

/// An instruction's parts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Dec {
    op: u32,
    rd: usize,
    rn: usize,
    rm: usize,
    imm: u32,
    simm: i32,
}

const fn dec(w: u32) -> Dec {
    Dec {
        op: w >> 24,
        rd: ((w >> 20) & 7) as usize,
        rn: ((w >> 16) & 7) as usize,
        rm: ((w >> 12) & 7) as usize,
        imm: w & 0xFFFF,
        simm: (w & 0xFFFF) as u16 as i16 as i32,
    }
}

/// A memory instruction's access: its width, its byte order, whether it writes.
const fn access_of(op: u32) -> Option<(W, Order, bool)> {
    Some(match op {
        op::LDR => (W::B32, Order::Le, false),
        op::STR => (W::B32, Order::Le, true),
        op::LDRB => (W::B8, Order::Le, false),
        op::STRB => (W::B8, Order::Le, true),
        op::LDRH => (W::B16, Order::Le, false),
        op::STRH => (W::B16, Order::Le, true),
        op::LDRBE => (W::B32, Order::Be, false),
        op::STRBE => (W::B32, Order::Be, true),
        _ => return None,
    })
}

// ---- the machine: the interpreter, the page table, the bus ----------------------------------------------------------

/// **The toy machine**: the core's registers, its physical memory, the page table, the interrupt line, the counts —
/// the interpreter its reference ([`Machine::step`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Machine {
    /// The registers (the soft TLB among them).
    pub regs: Regs,
    /// The physical memory.
    pub mem: Vec<u8>,
    /// The page table: an entry a virtual page (`pfn << 12 | PTE_*`).
    pub pt: [u32; VPAGES],
    /// The interrupt line.
    pub irq: bool,
    /// Halted.
    pub halted: bool,
    /// The steps, instructions, cycles, reads and writes run (the counters a run's frame makes).
    pub counts: [u64; NCTR],
    /// The physical pages whose code changed since the run loop last asked (a write to an executable page, a DMA).
    pub code_changed: Vec<u32>,
    /// The translation changed since the run loop last asked (`TLBFLUSH`, `MAP`).
    pub translation_changed: bool,
    /// The I/O space a block reaches: none (the toy's devices are its memory).
    pub ports: (),
}

/// An access's fault: its status ([`Regs::fsr`]).
type Fault = u32;

impl Machine {
    /// A machine with `program` at physical 0 (mapped at virtual 0, executable), everything else zero.
    #[must_use]
    pub fn new(program: &[u32]) -> Machine {
        let mut m = Machine {
            regs: Regs::new(),
            mem: alloc::vec![0; PHYS],
            pt: [0; VPAGES],
            irq: false,
            halted: false,
            counts: [0; NCTR],
            code_changed: Vec::new(),
            translation_changed: false,
            ports: (),
        };
        for (i, w) in program.iter().enumerate() {
            m.mem[4 * i..4 * i + 4].copy_from_slice(&w.to_le_bytes());
        }
        m.pt[0] = PTE_V | PTE_X;
        m
    }

    /// The physical address of virtual `va` for a fetch, if its page is mapped.
    #[must_use]
    pub fn fetch_at(&self, va: u32) -> Option<u32> {
        let pte = *self.pt.get((va >> PAGE) as usize)?;
        (pte & PTE_V != 0 && va & 3 == 0).then_some((pte >> PAGE & 0xF) << PAGE | (va & 0xFFF))
    }

    /// The word at physical `pa`.
    fn word(&self, pa: u32) -> u32 {
        let a = pa as usize & (PHYS - 1) & !3;
        u32::from_le_bytes([self.mem[a], self.mem[a + 1], self.mem[a + 2], self.mem[a + 3]])
    }

    /// **A data access's translation** (the slow path the translated code's miss leaves to): the TLB first, as the
    /// executors' code checks it; else the page walk, the entry refilled (an executable page's write tag none) — or the
    /// fault.
    fn translate(&mut self, va: u32, width: u32, write: bool) -> Result<u32, Fault> {
        let (i, key) = Toy::MEM.tlb_key(i64::from(va), width);
        let e = self.regs.tlb[i];
        if (if write { e.write } else { e.read }) == key {
            return Ok(Toy::MEM.offset(i64::from(va), e.addend, width) as u32);
        }
        if va & (width - 1) != 0 {
            return Err(3);
        }
        let pte = self.pt.get((va >> PAGE) as usize).copied().unwrap_or(0);
        if pte & PTE_V == 0 {
            return Err(1);
        }
        if write && pte & PTE_W == 0 {
            return Err(2);
        }
        let (vbase, pbase) = (u64::from(va & !0xFFF), u64::from((pte >> PAGE & 0xF) << PAGE));
        self.regs.tlb[i] = TlbEntry {
            read: vbase,
            write: if pte & PTE_W != 0 && pte & PTE_X == 0 {
                vbase
            } else {
                TlbEntry::NONE
            },
            addend: pbase.wrapping_sub(vbase),
        };
        if write && pte & PTE_X != 0 {
            self.code_changed.push((pbase >> PAGE) as u32);
        }
        Ok(Toy::MEM.offset(i64::from(va), pbase.wrapping_sub(vbase), width) as u32)
    }

    /// The exception at `vector`: `lr` the instruction's pc, interrupts off.
    fn except(&mut self, vector: u32, far: Option<(u32, u32)>) {
        if let Some((far, fsr)) = far {
            self.regs.far = far;
            self.regs.fsr = fsr;
        }
        self.regs.lr = self.regs.pc;
        self.regs.pc = vector;
        self.regs.irq_on = false;
    }

    /// **One step of the interpreter**: an interrupt taken, a fetch's fault, or one instruction.
    pub fn step(&mut self) {
        if self.halted {
            return;
        }
        self.counts[STEPS] += 1;
        if self.irq && self.regs.irq_on {
            self.irq = false;
            self.except(VEC_IRQ, None);
            return;
        }
        let pc = self.regs.pc;
        let Some(pa) = self.fetch_at(pc) else {
            self.except(VEC_PABT, Some((pc, 4)));
            return;
        };
        let d = dec(self.word(pa));
        let next = pc.wrapping_add(4);
        let r = self.regs.r;
        match d.op {
            op::MOVI => self.regs.r[d.rd] = d.imm,
            op::ADD => self.regs.r[d.rd] = r[d.rn].wrapping_add(r[d.rm]),
            op::SUB => self.regs.r[d.rd] = r[d.rn].wrapping_sub(r[d.rm]),
            op::ADDI => self.regs.r[d.rd] = r[d.rn].wrapping_add(d.simm as u32),
            o if access_of(o).is_some() => {
                let Some((w, order, write)) = access_of(o) else { return };
                let va = r[d.rn].wrapping_add(d.simm as u32);
                let acc = Acc::new(w, order, 0);
                match self.translate(va, w.bytes(), write) {
                    Ok(pa) => {
                        if write {
                            ngfxe_xlat::mem::store(&mut self.mem, pa as usize, acc, i64::from(self.regs.r[d.rd]));
                            self.counts[WRITES] += 1;
                        } else {
                            self.regs.r[d.rd] = ngfxe_xlat::mem::load(&self.mem, pa as usize, acc) as u32;
                            self.counts[READS] += 1;
                        }
                        self.counts[CYCLES] += 1;
                    }
                    Err(fsr) => {
                        self.except(VEC_DABT, Some((va, fsr)));
                        return;
                    }
                }
            }
            op::B => {
                self.regs.pc = next.wrapping_add((d.simm << 2) as u32);
                self.retire();
                return;
            }
            op::BNE => {
                self.regs.pc = if r[d.rn] != 0 {
                    next.wrapping_add((d.simm << 2) as u32)
                } else {
                    next
                };
                self.retire();
                return;
            }
            op::TLBFLUSH => {
                self.regs.tlb = [TlbEntry::EMPTY; TLB];
                self.translation_changed = true;
            }
            op::MAP => {
                let v = (r[d.rn] & (VPAGES as u32 - 1)) as usize;
                self.pt[v] = r[d.rm];
                self.regs.tlb = [TlbEntry::EMPTY; TLB];
                self.translation_changed = true;
            }
            op::EI => self.regs.irq_on = true,
            op::RFI => {
                self.regs.pc = self.regs.lr;
                self.regs.irq_on = true;
                self.retire();
                return;
            }
            _ => {
                self.halted = true;
                return;
            }
        }
        self.regs.pc = next;
        self.retire();
    }

    /// An instruction retired: its instruction and its cycle counted.
    fn retire(&mut self) {
        self.counts[INSTR] += 1;
        self.counts[CYCLES] += 1;
    }

    /// **Another bus master's write**: `bytes` at physical `pa` (a DMA engine's), the pages it touches marked changed.
    pub fn dma(&mut self, pa: u32, bytes: &[u8]) {
        for (k, b) in bytes.iter().enumerate() {
            let a = (pa as usize + k) & (PHYS - 1);
            self.mem[a] = *b;
            let page = (a >> PAGE) as u32;
            if !self.code_changed.contains(&page) {
                self.code_changed.push(page);
            }
        }
    }
}

// ---- the front end --------------------------------------------------------------------------------------------------

/// **A block as the toy's front end makes it**: its code, its exits, where it begins (its pc, its physical address),
/// its instructions, the steps it needs, the hash of its words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToyBlock {
    /// Its code.
    pub func: Func,
    /// Its exit sites.
    pub exits: Vec<ExitSite>,
    /// The pc it begins at.
    pub pc: u32,
    /// The physical address it begins at.
    pub at: u32,
    /// Its instructions.
    pub len: u32,
}

impl Block for ToyBlock {
    fn func(&self) -> &Func {
        &self.func
    }

    fn func_mut(&mut self) -> &mut Func {
        &mut self.func
    }

    fn exits(&self) -> &[ExitSite] {
        &self.exits
    }

    /// Its instructions: a toy block has no loop, each instruction a step.
    fn need(&self) -> u64 {
        u64::from(self.len)
    }
}

/// **A making's copies** (the wire's, [`Guest::Copied`]): where the block begins and the words from there to its page's
/// end (at most [`MAX_BLOCK`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Copied {
    /// The pc.
    pub pc: u32,
    /// Its physical address.
    pub at: u32,
    /// The words.
    pub words: Vec<u32>,
}

/// The builder of a toy block.
type B = Builder<Toy, 20>;

/// **The toy's front end**: the block the words `c` make — each instruction's semantics as the interpreter's, a memory
/// access's miss its side exit (made before the instruction writes anything: precise), a branch's ends known (the
/// chain points), an instruction the interpreter alone runs (`TLBFLUSH`, `MAP`, `EI`, `RFI`, `HALT`) ending the block
/// before it.
///
/// # Errors
/// Where no instruction of it translates.
pub fn make(c: &Copied) -> Result<ToyBlock, &'static str> {
    let mut b = B::new(&[]);
    let mut pc = c.pc;
    let mut len = 0u32;
    let mut ended = false;
    for &w in c.words.iter().take(MAX_BLOCK) {
        let d = dec(w);
        let next = pc.wrapping_add(4);
        let reg = |b: &mut B, i: usize| b.ld(R[i]);
        let set = |b: &mut B, i: usize, v: Val| {
            let v = b.and(v, Val::C(0xFFFF_FFFF));
            b.st(R[i], v);
        };
        match d.op {
            op::MOVI => set(&mut b, d.rd, Val::C(i64::from(d.imm))),
            op::ADD | op::SUB => {
                let (x, y) = (reg(&mut b, d.rn), reg(&mut b, d.rm));
                let v = b.bin(if d.op == op::ADD { Bin::Add } else { Bin::Sub }, x, y);
                set(&mut b, d.rd, v);
            }
            op::ADDI => {
                let x = reg(&mut b, d.rn);
                let v = b.add(x, Val::C(i64::from(d.simm)));
                set(&mut b, d.rd, v);
            }
            o if access_of(o).is_some() => {
                let Some((width, order, write)) = access_of(o) else {
                    break;
                };
                let base = reg(&mut b, d.rn);
                let va = b.add(base, Val::C(i64::from(d.simm)));
                let va = b.and(va, Val::C(0xFFFF_FFFF));
                // the miss's exit: the state as the instruction finds it (nothing written yet)
                let miss = b.side_site(pc);
                let acc = Acc::new(width, order, miss);
                if write {
                    let v = reg(&mut b, d.rd);
                    b.write(va, v, acc);
                    b.count(WRITES, 1);
                } else {
                    let v = b.read(va, acc);
                    set(&mut b, d.rd, v);
                    b.count(READS, 1);
                }
                b.count(CYCLES, 1);
            }
            op::B => {
                count(&mut b);
                b.exit_with(
                    ExitKind::End,
                    Val::C(i64::from(next.wrapping_add((d.simm << 2) as u32))),
                    |_| {},
                );
                len += 1;
                ended = true;
                break;
            }
            op::BNE => {
                count(&mut b);
                let x = reg(&mut b, d.rn);
                let taken = b.ne(x, Val::C(0));
                let to = next.wrapping_add((d.simm << 2) as u32);
                b.if_(
                    taken,
                    |b| {
                        b.exit_with(ExitKind::End, Val::C(i64::from(to)), |_| {});
                    },
                    |b| {
                        b.exit_with(ExitKind::End, Val::C(i64::from(next)), |_| {});
                    },
                );
                len += 1;
                ended = true;
                break;
            }
            // the interpreter's: the block ends before it
            _ => break,
        }
        count(&mut b);
        len += 1;
        pc = next;
    }
    if len == 0 {
        return Err("no instruction translates here");
    }
    if !ended {
        b.exit_with(ExitKind::End, Val::C(i64::from(pc)), |_| {});
    }
    let fin = b.finish(&[]);
    let mut func = fin.func;
    // the chain points: the ends whose pc is known
    func.chains = fin
        .exits
        .iter()
        .enumerate()
        .filter(|(_, e)| e.kind == ExitKind::End && e.pc.is_some())
        .filter_map(|(i, _)| u16::try_from(i).ok())
        .collect();
    Ok(ToyBlock {
        func,
        exits: fin.exits,
        pc: c.pc,
        at: c.at,
        len,
    })
}

/// An instruction's step, instruction and cycle (straight-line).
fn count(b: &mut B) {
    b.count(STEPS, 1);
    b.count(INSTR, 1);
    b.count(CYCLES, 1);
}

/// The hash of a block's words (its content key).
fn hash(words: &[u32]) -> u64 {
    words.iter().fold(FNV1A64_OFFSET, |h, &w| fnv1a64_u32_le(h, w))
}

/// **The toy's maker** (the engine's [`Make`]): a block from its copies, as the run loop's own making.
#[derive(Clone, Copy, Debug, Default)]
pub struct Maker;

impl Make<Toy> for Maker {
    fn make(&mut self, c: &Copied) -> Made<ToyBlock> {
        match make(c) {
            Ok(b) => Made::Block(Box::new(b), hash(&c.words)),
            Err(why) => Made::Failed(why),
        }
    }
}

// ---- the wire ------------------------------------------------------------------------------------------------------

impl Wire for Toy {
    fn put_copied(c: &Copied, out: &mut Vec<u8>) {
        let o = &mut Out(out);
        header::<Toy>(o);
        o.u32(c.pc);
        o.u32(c.at);
        o.list(&c.words, |o, w| o.u32(*w));
    }

    fn get_copied(bytes: &[u8]) -> Got<(Copied, &[u8])> {
        let i = &mut In(bytes);
        check_header::<Toy>(i)?;
        let (pc, at) = (i.u32()?, i.u32()?);
        let n = i.count()?;
        if n > MAX_BLOCK {
            return Err(BAD);
        }
        let mut words = Vec::with_capacity(n);
        for _ in 0..n {
            words.push(i.u32()?);
        }
        Ok((Copied { pc, at, words }, i.0))
    }

    fn put_block(o: &mut Out<'_>, b: &ToyBlock) {
        put_code(o, &b.func, &b.exits);
        o.u32(b.pc);
        o.u32(b.at);
        o.u32(b.len);
    }

    fn get_block(i: &mut In<'_>, _reasons: &mut Reasons) -> Got<ToyBlock> {
        let (func, exits) = get_code(i, FIELDS.len())?;
        Ok(ToyBlock {
            func,
            exits,
            pc: i.u32()?,
            at: i.u32()?,
            len: i.u32()?,
        })
    }

    fn same_block(a: &ToyBlock, b: &ToyBlock) -> bool {
        a.func == b.func
            && ngfxe_xlat::wire::same_exits(&a.exits, &b.exits)
            && (a.pc, a.at, a.len) == (b.pc, b.at, b.len)
    }
}

// ---- the run loop's core --------------------------------------------------------------------------------------------

impl Machine {
    /// The copies a block at `id` is made from: the words from its physical address to its page's end, at most
    /// [`MAX_BLOCK`].
    #[must_use]
    pub fn copies(&self, id: Identity) -> Copied {
        let room = ((0x1000 - (id.at & 0xFFF)) / 4) as usize;
        let words = (0..room.min(MAX_BLOCK))
            .map(|k| self.word(id.at + 4 * k as u32))
            .collect();
        Copied {
            pc: id.pc,
            at: id.at,
            words,
        }
    }
}

impl Core<Toy> for Machine {
    fn identity(&mut self) -> Option<Identity> {
        if self.halted || (self.irq && self.regs.irq_on) {
            return None;
        }
        let pc = self.regs.pc;
        Some(Identity {
            at: self.fetch_at(pc)?,
            pc,
        })
    }

    fn at_of(&mut self, pc: u32) -> Option<u32> {
        self.fetch_at(pc)
    }

    fn make(&mut self, id: Identity) -> Result<(ToyBlock, (u32, u32)), &'static str> {
        let b = make(&self.copies(id))?;
        let span = (b.at, b.at + 4 * b.len);
        Ok((b, span))
    }

    fn step(&mut self) {
        Machine::step(self);
    }

    fn changed(&mut self, out: &mut Vec<(u32, u32)>) -> bool {
        for p in self.code_changed.drain(..) {
            out.push((p << PAGE, (p + 1) << PAGE));
        }
        core::mem::take(&mut self.translation_changed)
    }

    fn parts(&mut self) -> (&mut Regs, &mut [u8], &mut ()) {
        (&mut self.regs, &mut self.mem, &mut self.ports)
    }

    fn ran(&mut self, counters: &[u64; NCTR]) {
        for (c, n) in self.counts.iter_mut().zip(counters) {
            *c += n;
        }
    }
}

// ---- the scenario ---------------------------------------------------------------------------------------------------

/// **What happens to the machine at a step** ([`scenario`]): the interrupt line raised, a DMA write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The interrupt line raised.
    Irq,
    /// Another master writes `bytes` at physical `pa`.
    Dma(u32, Vec<u8>),
}

/// **The scenario**: the program, its events by step, the steps run. Physical page 0 holds the code at
/// virtual 0 (executable); page 1 holds data at virtual 0x1000 (read-write), page 2 a read-only page at virtual 0x2000;
/// virtual 0x3000 is not mapped until the abort handler maps it (to physical page 3), and a remap of virtual 0x4000
/// between pages 4 and 5 moves the translation under the blocks.
#[must_use]
pub fn scenario() -> (Vec<u32>, Vec<(u64, Event)>, u64) {
    use op::*;
    let i = ins;
    let mut p = alloc::vec![0u32; 0x40];
    // 0x00: reset -> main
    p[0] = i(B, 0, 0, 0, 0x40 / 4 - 1);
    // 0x0C: prefetch abort: halt
    p[0x0C / 4] = i(HALT, 0, 0, 0, 0);
    // 0x10: data abort: count it in r7, map virtual page 3 to physical page 3 (rw), retry the instruction
    p[0x10 / 4] = i(ADDI, 7, 7, 0, 1);
    p[0x14 / 4] = i(B, 0, 0, 0, (0x30 - 0x18) / 4);
    // 0x18: interrupt: r6 += 1, back
    p[0x18 / 4] = i(ADDI, 6, 6, 0, 1);
    p[0x1C / 4] = i(RFI, 0, 0, 0, 0);
    // 0x30: the abort handler's map: r5 = 3, r4 = 3 << 12 | V | W; MAP; return to the faulting instruction
    p[0x30 / 4] = i(MOVI, 5, 0, 0, 3);
    p[0x34 / 4] = i(MOVI, 4, 0, 0, (3 << 12 | PTE_V | PTE_W) as i32);
    p[0x38 / 4] = i(MAP, 0, 5, 4, 0);
    p[0x3C / 4] = i(RFI, 0, 0, 0, 0);
    // 0x40: main -- the pages mapped by the reset code (MAP), interrupts on
    let mut m = alloc::vec![
        i(MOVI, 5, 0, 0, 1),
        i(MOVI, 4, 0, 0, (1 << 12 | PTE_V | PTE_W) as i32),
        i(MAP, 0, 5, 4, 0),
        i(MOVI, 5, 0, 0, 2),
        i(MOVI, 4, 0, 0, (2 << 12 | PTE_V) as i32),
        i(MAP, 0, 5, 4, 0),
        i(MOVI, 5, 0, 0, 4),
        i(MOVI, 4, 0, 0, (4 << 12 | PTE_V | PTE_W) as i32),
        i(MAP, 0, 5, 4, 0),
        i(EI, 0, 0, 0, 0),
        // the loop: r0 counts down from 400; each round loads, adds, stores (LE, BE, bytes, halves), reads the
        // read-only page
        i(MOVI, 0, 0, 0, 400),
        i(MOVI, 1, 0, 0, 0x1000),
    ];
    let lp = 0x40 + 4 * m.len() as i32;
    debug_assert_eq!(lp as u32, LOOP);
    m.extend([
        i(LDR, 2, 1, 0, 0),
        i(ADD, 2, 2, 0, 0),
        i(ADDI, 2, 2, 0, 3),
        i(STR, 2, 1, 0, 0),
        i(LDRBE, 3, 1, 0, 0),
        i(STRB, 3, 1, 0, 9),
        i(LDRH, 3, 1, 0, 8),
        i(STRBE, 3, 1, 0, 16),
        i(LDR, 3, 1, 0, 0x1000), // the read-only page (virtual 0x2000)
        i(ADDI, 0, 0, 0, -1),
    ]);
    let here = 0x40 + 4 * m.len() as i32;
    m.push(i(BNE, 0, 0, 0, (lp - (here + 4)) / 4));
    // after the loop: a store to a page not mapped, mid-block (a precise data abort: r7 counts it, the handler maps the
    // page and returns to the store, which runs again), then a remap of a data page under the blocks
    m.extend([
        i(MOVI, 1, 0, 0, 0x3000),
        i(MOVI, 2, 0, 0, 0x55),
        i(ADDI, 3, 3, 0, 1),
        i(STR, 2, 1, 0, 4), // virtual 0x3004: not mapped -> data abort, mapped by the handler, retried
        i(LDR, 3, 1, 0, 4),
        i(MOVI, 1, 0, 0, 0x4000),
        i(STR, 3, 1, 0, 0),  // virtual 0x4000 -> physical page 4
        i(MOVI, 5, 0, 0, 4), // remap virtual page 4 to physical page 5 (the translation moves under the blocks)
        i(MOVI, 4, 0, 0, (5 << 12 | PTE_V | PTE_W) as i32),
        i(MAP, 0, 5, 4, 0),
        i(STR, 3, 1, 0, 0), // virtual 0x4000 -> physical page 5 now
        i(LDR, 2, 1, 0, 0),
        // a second round of the loop's body after the flush: the same blocks found again by their physical address
        i(MOVI, 0, 0, 0, 50),
        i(MOVI, 1, 0, 0, 0x1000),
    ]);
    let back = 0x40 + 4 * (m.len() as i32 + 1);
    m.push(i(B, 0, 0, 0, (lp - back) / 4));
    for (k, w) in m.iter().enumerate() {
        let a = 0x40 / 4 + k;
        if a >= p.len() {
            p.resize(a + 1, 0);
        }
        p[a] = *w;
    }
    // the events: interrupts now and then; a DMA write that rewrites the loop's `ADDI r2, r2, 3` into `ADDI r2, r2, 5`
    let addi = (lp as u32 + 8) as usize;
    let new = i(ADDI, 2, 2, 0, 5).to_le_bytes().to_vec();
    let events = alloc::vec![
        (500, Event::Irq),
        (1_700, Event::Irq),
        (2_300, Event::Dma(addi as u32, new)),
        (3_100, Event::Irq),
        (4_000, Event::Irq),
    ];
    (p, events, 6_000)
}

/// Where [`random`] keeps its words for the rewritten places (virtual, in the data page).
const WORDS: i32 = 0x800;
/// Its second page of code (physical and virtual).
const FAR_CODE: u32 = 0x6000;

/// **A program from a number**: 32 short routines in two pages of code, each ending in a branch to another one, their
/// arithmetic and accesses drawn from `seed`: data written and read in every width and both byte orders, a read-only
/// page, a page not mapped until its abort's handler maps it and taken away again by a routine, now and then the TLB
/// emptied. Some places in the code are written over while it runs, by routines and by another bus master, with other
/// instructions and with branches elsewhere. Its events come at steps drawn too, 1 to 160 apart: an interrupt, such a
/// write, or nothing but the run cut there.
#[must_use]
pub fn random(seed: u64) -> (Vec<u32>, Vec<(u64, Event)>, u64) {
    use op::*;
    const ROUTINES: usize = 32;
    let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    // xorshift64*, its high half
    let mut below = move |n: u32| {
        state ^= state >> 12;
        state ^= state << 25;
        state ^= state >> 27;
        ((state.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 32) as u32) % n
    };
    let i = ins;
    // the vectors and the abort's handler as the scenario has them
    let (mut p, _, _) = scenario();
    p.truncate(0x40 / 4);
    let map = |page: i32, entry: u32| {
        [
            i(MOVI, 5, 0, 0, page),
            i(MOVI, 4, 0, 0, entry as i32),
            i(MAP, 0, 5, 4, 0),
        ]
    };
    for (page, entry) in [
        (1, 1 << 12 | PTE_V | PTE_W),
        (2, 2 << 12 | PTE_V),
        // the code's pages once more, for its own writes
        (5, PTE_V | PTE_W | PTE_X),
        (7, 6 << 12 | PTE_V | PTE_W | PTE_X),
        (6, 6 << 12 | PTE_V | PTE_X),
    ] {
        p.extend(map(page, entry));
    }
    p.extend([i(MOVI, 0, 0, 0, 7), i(MOVI, 1, 0, 0, 0x1000), i(EI, 0, 0, 0, 0)]);
    // each routine's place, 16 words apart, half of them in the far page
    let first = (p.len() as u32 * 4).next_multiple_of(64);
    let head = |r: usize| {
        if r < ROUTINES / 2 {
            first + 64 * r as u32
        } else {
            FAR_CODE + 64 * (r - ROUTINES / 2) as u32
        }
    };
    let branch = |op: u32, rn: u32, at: u32, to: u32| i(op, 0, rn, 0, (to as i32 - at as i32 - 4) / 4);
    p.push(branch(B, 0, p.len() as u32 * 4, first));
    p.resize((FAR_CODE as usize + 64 * ROUTINES / 2) / 4, 0);
    // the places written over: the first instruction of some routines, each with its words
    let mut places: Vec<(u32, u32, u32)> = Vec::new();
    for k in 0..12u32 {
        let at = head(below(ROUTINES as u32) as usize);
        let word = if below(3) == 0 {
            branch(B, 0, at, head(below(ROUTINES as u32) as usize))
        } else {
            i(ADDI, 3, 2, 0, below(1 << 16) as i32)
        };
        p[(0x1000 + WORDS as usize) / 4 + k as usize] = word;
        places.push((at, k, word));
    }
    for r in 0..ROUTINES {
        let mut w: Vec<u32> = Vec::new();
        match below(16) {
            // the page the handler maps taken away
            0 => w.extend(map(3, 0)),
            // a place in the code written over: through the page's other address
            1 | 2 => {
                let (at, k, _) = places[below(places.len() as u32) as usize];
                let there = if at >= FAR_CODE { at + 0x1000 } else { at + 0x5000 };
                w.extend([
                    i(LDR, 3, 1, 0, WORDS + 4 * k as i32),
                    i(MOVI, 5, 0, 0, there as i32),
                    i(STR, 3, 5, 0, 0),
                ]);
            }
            3 if below(3) == 0 => w.push(i(TLBFLUSH, 0, 0, 0, 0)),
            _ => {}
        }
        for _ in 0..below(8) {
            let (rd, rn, rm) = ([0, 2, 3][below(3) as usize], below(4), [2, 3, 6, 7][below(4) as usize]);
            let at = below(WORDS as u32 / 4) as i32 * 4;
            w.push(match below(16) {
                0 | 1 => i(MOVI, rd, 0, 0, below(1 << 16) as i32),
                2..=4 => i(ADD, rd, rn, rm, 0),
                5 | 6 => i(SUB, rd, rn, rm, 0),
                7 => i(ADDI, rd, rn, 0, below(1 << 16) as i32),
                8 => i([LDR, LDRBE][below(2) as usize], rd, 1, 0, at),
                9 => i(LDRB, rd, 1, 0, at + below(4) as i32),
                10 => i(LDRH, rd, 1, 0, at + 2 * below(2) as i32),
                11 => i([STR, STRBE][below(2) as usize], rd, 1, 0, at),
                12 => i(STRB, rd, 1, 0, at + below(4) as i32),
                13 => i(STRH, rd, 1, 0, at + 2 * below(2) as i32),
                // the read-only page, and the one the handler maps
                14 => i(LDR, rd, 1, 0, 0x1000 + at),
                _ => i([LDR, STR][below(2) as usize], rd, 1, 0, 0x2000 + at),
            });
        }
        let at = head(r) + 4 * w.len() as u32;
        w.push(branch(
            BNE,
            [0, 2, 3, 6][below(4) as usize],
            at,
            head(below(ROUTINES as u32) as usize),
        ));
        w.push(branch(B, 0, at + 4, head(below(ROUTINES as u32) as usize)));
        for (k, x) in w.iter().enumerate() {
            p[head(r) as usize / 4 + k] = *x;
        }
    }
    let total = 3_000;
    let mut events = Vec::new();
    let mut at = 0;
    loop {
        at += 1 + u64::from(below(160));
        if at >= total {
            return (p, events, total);
        }
        events.push((
            at,
            match below(4) {
                0 => {
                    let (pa, _, word) = places[below(places.len() as u32) as usize];
                    Event::Dma(pa, word.to_le_bytes().to_vec())
                }
                1 => Event::Dma(0, Vec::new()),
                _ => Event::Irq,
            },
        ));
    }
}

/// What [`check`] found.
#[derive(Clone, Debug)]
pub struct Checked {
    /// The run loop's counts.
    pub stats: RunStats,
    /// The data aborts the program took (r7), the interrupts (r6).
    pub aborts: u32,
    /// See [`Checked::aborts`].
    pub irqs: u32,
}

/// **The toy's check over executor `exec`**: the scenario under the toy's run loop and under the interpreter alone
/// — the events at their steps in both, the machines compared whole (registers, the soft TLB, memory, page table,
/// counts) at every event and at the end. What it ran, or the first difference.
///
/// # Errors
/// The first difference, or a scenario that did not exercise what it must (a link, a side exit, a fault, an
/// interrupt, a TLB miss refilled, a DMA's invalidation, a flush survived).
pub fn check<E: Executor<Toy>>(exec: E) -> Result<Checked, alloc::string::String> {
    check_back(exec).map(|(c, _)| c)
}

/// Accesses with no miss ([`Acc::miss`] 0), the soft TLB empty: they are the run's memory's own, their addresses wrapped
/// to it and aligned, those a register gives, those a load gives and those the code holds.
fn own_memory<E: Executor<Toy>>(exec: &mut E) -> Result<(), alloc::string::String> {
    use alloc::format;
    const LE32: Acc = Acc::new(W::B32, Order::Le, 0);
    let f = Func {
        nvars: 3,
        prologue: vec![Inst::Load(0, R[0]), Inst::Load(1, R[1])],
        body: vec![
            Inst::Write(Val::V(0), Val::V(1), LE32),
            Inst::Read(2, Val::V(0), Acc::new(W::B16, Order::Le, 0)),
            Inst::Write(Val::V(2), Val::C(0x5566_7788), LE32),
            Inst::Write(Val::C(0xFFFF_0106), Val::C(0x99AA_BBCC), LE32),
            Inst::Exit(1),
        ],
        epilogue: vec![Inst::Store(R[2], Val::V(2))],
        ..Func::default()
    };
    let code = exec.compile(&f);
    // a compile on another thread, or one that waits for more blocks
    if !(0..10_000).any(|_| exec.ready(&code) || (exec.settle(1_000) == 0 && exec.ready(&code))) {
        return Err("the accesses of the run's own memory have no code".into());
    }
    // the address, the offset of its word, the half-word read back there
    for (va, at, half) in [
        (0x10, 0x10, 0x2346),
        (0x4_2012, 0x2010, 0x3001),
        (0xFFFF_FFFE, 0xFFFC, 0x3001),
    ] {
        let mut regs = Regs::new();
        (regs.r[0], regs.r[1]) = (va, 0x3001_2346);
        let mut mem = vec![0u8; PHYS];
        let exit = exec.run(
            &code,
            &mut Ctx {
                regs: &mut regs,
                mem: &mut mem,
                frame: &mut Frame::new(),
                ports: &mut (),
                writes: None,
                lookup: None,
            },
        );
        let mut want = vec![0u8; PHYS];
        for (o, v) in [
            (at, 0x3001_2346u32),
            (half as usize & !3, 0x5566_7788),
            (0x104, 0x99AA_BBCC),
        ] {
            want[o..o + 4].copy_from_slice(&v.to_le_bytes());
        }
        if (exit, regs.r[2]) != (1, half) || mem != want {
            return Err(format!(
                "the run's own memory at {va:#x}: exit {exit}, read {:#x}",
                regs.r[2]
            ));
        }
    }
    Ok(())
}

/// [`check`], and the executor back, for what it counted itself.
///
/// # Errors
/// [`check`]'s.
pub fn check_back<E: Executor<Toy>>(mut exec: E) -> Result<(Checked, E), alloc::string::String> {
    use alloc::format;
    own_memory(&mut exec)?;
    let (c, exec) = alike(exec, &scenario())?;
    let s = c.stats;
    let lacking = [
        (
            s.hops == 0 && exec.caps().chains,
            "no link followed in the blocks' code",
        ),
        (s.sides == 0, "no side exit (a memory access's miss)"),
        (c.aborts == 0, "no data abort taken"),
        (c.irqs == 0, "no interrupt taken"),
        (s.dropped == 0, "no block dropped by a write to its code"),
        (s.generations == 0, "no change of the translation"),
        (s.runs == 0, "no block run"),
    ];
    if let Some((_, why)) = lacking.iter().find(|(l, _)| *l) {
        return Err(format!("the scenario did not exercise it: {why} ({s:?})"));
    }
    Ok((c, exec))
}

/// [`check_back`] with the program and the events made from `seed` ([`random`]).
///
/// # Errors
/// The first difference.
pub fn check_random<E: Executor<Toy>>(exec: E, seed: u64) -> Result<(Checked, E), alloc::string::String> {
    alike(exec, &random(seed))
}

/// The program under the toy's run loop over `exec` and under the interpreter alone, its events at their steps in both:
/// the machines compared whole at every event and at the end.
fn alike<E: Executor<Toy>>(
    exec: E,
    (program, events, total): &(Vec<u32>, Vec<(u64, Event)>, u64),
) -> Result<(Checked, E), alloc::string::String> {
    use alloc::format;
    let mut a = Machine::new(program);
    let mut b = a.clone();
    let mut runner = Runner::<Toy, E>::new(exec);
    let mut at = 0u64;
    for (step, ev) in events.iter().chain(core::iter::once(&(*total, Event::Irq))) {
        let n = step - at;
        let ran = runner.run(&mut a, n);
        if ran != n {
            return Err(format!("the run loop ran {ran} of {n} steps"));
        }
        for _ in 0..n {
            b.step();
        }
        at = *step;
        let mut ac = a.clone();
        ac.code_changed.clear();
        ac.translation_changed = false;
        let mut bc = b.clone();
        bc.code_changed.clear();
        bc.translation_changed = false;
        if ac != bc {
            return Err(format!(
                "at step {at}: translated {:?} pc {:#x} counts {:?}; interpreted {:?} pc {:#x} counts {:?}",
                a.regs.r, a.regs.pc, a.counts, b.regs.r, b.regs.pc, b.counts
            ));
        }
        if step == total {
            break;
        }
        for m in [&mut a, &mut b] {
            match ev {
                Event::Irq => m.irq = true,
                Event::Dma(pa, bytes) => m.dma(*pa, bytes),
            }
        }
    }
    let (stats, aborts, irqs) = (runner.stats, a.regs.r[7], a.regs.r[6]);
    Ok((Checked { stats, aborts, irqs }, runner.exec))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_xlat::exec::Safe;

    /// **The proof's safe leg**: the scenario through the toy's run loop and the safe executor, the machines equal
    /// to the interpreter's at every event; every case of the proof's list met.
    #[test]
    fn the_toy_guest_runs_exactly_on_the_safe_executor() {
        let c = check(Safe::new()).expect("the toy guest exact on the safe executor");
        assert!(c.aborts >= 1 && c.irqs >= 2, "{c:?}");
    }

    /// Programs from a number run exactly, and among them everything they are for happens: links followed, blocks dropped
    /// by a write to their code, interrupts and aborts taken, the interpreter never halted.
    #[test]
    fn random_programs_run_exactly_on_the_safe_executor() {
        let mut all = RunStats::default();
        let (mut aborts, mut irqs) = (0, 0);
        for seed in 0..60 {
            let (c, _) = check_random(Safe::new(), seed).unwrap_or_else(|why| panic!("program {seed}: {why}"));
            all.dropped += c.stats.dropped;
            all.generations += c.stats.generations;
            all.sides += c.stats.sides;
            all.steps += c.stats.steps;
            all.hops += c.stats.hops;
            aborts += c.aborts;
            irqs += c.irqs;
        }
        assert!(
            all.dropped > 1_000 && all.generations > 500 && all.sides > 1_000,
            "{all:?}"
        );
        assert!(all.steps > 90_000, "half of the steps in blocks: {all:?}");
        assert!(aborts > 60 && irqs > 200, "{aborts} aborts, {irqs} interrupts");
    }

    /// The blocks are keyed by physical address: a flush of the TLB leaves them in the table, found again — after a
    /// flush at the loop's head, the loop runs on no block made again (a second flush at the same place makes none).
    #[test]
    fn blocks_survive_a_flush() {
        let (program, _, _) = scenario();
        let mut m = Machine::new(&program);
        let mut r = Runner::<Toy, Safe>::new(Safe::new());
        r.run(&mut m, 1_000);
        let flush_at_head = |m: &mut Machine, r: &mut Runner<Toy, Safe>| {
            while m.regs.pc != LOOP {
                r.run(m, 1);
            }
            m.regs.tlb = [TlbEntry::EMPTY; TLB];
            m.translation_changed = true;
        };
        flush_at_head(&mut m, &mut r);
        r.run(&mut m, 300);
        let (made, generations) = (r.stats.made, r.stats.generations);
        flush_at_head(&mut m, &mut r);
        r.run(&mut m, 300);
        assert!(
            r.stats.generations > generations,
            "the flush moved no link's generation"
        );
        assert_eq!(r.stats.made, made, "the blocks made again after a flush");
    }

    /// A making crosses the wire whole: its copies as bytes, the block back as bytes, the same as the direct making.
    #[test]
    fn a_toy_making_crosses_the_wire() {
        let (program, _, _) = scenario();
        let m = Machine::new(&program);
        let c = m.copies(Identity {
            at: 0x40 + 4 * 12,
            pc: 0x40 + 4 * 12,
        });
        let mut out = Vec::new();
        Toy::put_copied(&c, &mut out);
        let (back, rest) = Toy::get_copied(&out).expect("the copies read back");
        assert_eq!(back, c);
        assert!(rest.is_empty());
        let direct = Maker.make(&c);
        let mut answer = Vec::new();
        ngfxe_xlat::wire::put_made::<Toy>(&Maker.make(&back), &mut answer);
        let (made, _) =
            ngfxe_xlat::wire::get_made::<Toy>(&answer, &mut Reasons::default()).expect("the answer reads back");
        assert!(ngfxe_xlat::wire::same::<Toy>(&made, &direct));
        // another guest's message is refused
        let mut c55x_like = out.clone();
        c55x_like[1] = 1;
        assert!(Toy::get_copied(&c55x_like).is_err());
    }
}
