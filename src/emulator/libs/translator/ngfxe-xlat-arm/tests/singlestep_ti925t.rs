// SPDX-License-Identifier: MPL-2.0

//! **The TI925T's front end against its interpreter** (`ngfxe-cpu-arm`'s architecture core, `Arm<Ti925tLe, _>`): the
//! same state, the same little-endian memory, the translated instructions on the engine's safe executor and as many
//! steps of the interpreter. Compared: the registers, the CPSR whole, the next pc and state, every byte of the pages
//! reached, the steps, their eighths of a cycle and the memory's fold of them, the data reads and writes; the banked
//! registers and the SPSRs the interpreter must have left alone.
//!
//! - [`singlestep_through_the_ti925t_front_end`]: each vector of SingleStepTests/ARM7TDMI as a one-instruction block.
//!   The vectors give the states and the instructions; the results are the interpreter's, not the dataset's, so no
//!   vector is left out but those whose N and Z are both set (a dispatcher refuses that state). Which forms translate
//!   is written down twice: here from the encodings ([`arm_kept`], [`thumb_kept`]) and in the front end; a form
//!   translated that the interpreter keeps fails, and so does one left that should translate. A run that leaves at the
//!   instruction's side exit must have the state as it found it and a reason the interpreter's accesses show: a
//!   misaligned one, a block transfer across a page.
//! - [`random_code_through_the_ti925t_front_end`]: runs of random ARM and Thumb code in whole blocks, which the vectors
//!   do not reach: every option, short budgets, stops, other blocks' entries, entries at resume points, the journal
//!   read back. It needs no dataset.
//!
//! **The native leg**: every [`NATIVE_EVERY`]-th block also runs on the desktop executor (`ngfxe-xlat-native`) from the
//! same state and must leave exactly what the safe one left.
//!
//! `NGFXE_SINGLESTEP_MAX` caps the vectors per file (default 2,000; `0` all 2.25 M); `NGFXE_TEST_SEED` seeds the random
//! code. The dataset is never copied into git (`NGFXE_SINGLESTEP`, else `ngfxe-singlestep` beside the repository):
//! absent, a loud skip (a failure under `NGFXE_REQUIRE_CORPUS`).

use std::collections::BTreeMap;
use std::fmt::Write as _;

use ngfxe_cpu_arm::arch::{ArchRegs, Census};
use ngfxe_cpu_arm::{Ack, Arm, ArmBus, Data, FetchRegion, StepResult, Ti925tLe, WaitStates, select_bank};
use ngfxe_emu_core::Origin;
use ngfxe_testkit::Rng;
use ngfxe_testkit::singlestep::{FILES, Test, V_CPSR, V_R_FIQ, bank_index, cap, dataset, file, spsr_index};
use ngfxe_testkit::trial::say;
use ngfxe_xlat::build::ExitKind;
use ngfxe_xlat::exec::{Ctx, Executor, Safe};
use ngfxe_xlat::frame::{CYCLES, Frame, NCTR, STEPS};
use ngfxe_xlat::mem::TlbEntry;
use ngfxe_xlat_arm::front::{Block, FrontOptions, ResumeSite, Src, Window};
use ngfxe_xlat_arm::ti925t::front::make_with;
use ngfxe_xlat_arm::ti925t::guest::{
    ARENA, FOLDS, JCAP, JENTRY, JHOP, JPAGES, JVA, PAGE, READS, Regs, TLB_BITS, Ti925t, WRITES,
};
use ngfxe_xlat_native::{Native, NativeOptions};

/// One block in this many also runs on the desktop executor.
const NATIVE_EVERY: u64 = 4;

/// N and Z, the four flags, and T, in the CPSR.
const NZ: u32 = 0xC000_0000;
const NZCV: u32 = 0xF000_0000;
const T: u32 = 0x20;

/// A page's bytes.
const PAGE_BYTES: u32 = 1 << PAGE;

// ---------------------------------------------------------------------------------------------------------------
// the memory: pages, 0 where nothing was laid

#[derive(Clone, Default)]
struct Memory(BTreeMap<u32, Box<[u8]>>);

impl Memory {
    /// The `n` bytes at `a` (aligned to them), little-endian.
    fn get(&self, a: u32, n: u32) -> u32 {
        let at = (a & (PAGE_BYTES - 1)) as usize;
        match self.0.get(&(a & !(PAGE_BYTES - 1))) {
            Some(p) => (0..n as usize).fold(0, |v, k| v | u32::from(p[at + k]) << (8 * k)),
            None => 0,
        }
    }

    /// Writes the `n` bytes of `v` at `a` (aligned to them), little-endian.
    fn put(&mut self, a: u32, n: u32, v: u32) {
        let at = (a & (PAGE_BYTES - 1)) as usize;
        let page = self
            .0
            .entry(a & !(PAGE_BYTES - 1))
            .or_insert_with(|| vec![0u8; PAGE_BYTES as usize].into());
        page[at..at + n as usize].copy_from_slice(&v.to_le_bytes()[..n as usize]);
    }
}

// ---------------------------------------------------------------------------------------------------------------
// the interpreter's side: a bus over the memory, its data accesses noted

/// A data access as the interpreter made it: its address, not aligned, and its bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Touch {
    at: u32,
    bytes: u32,
    write: bool,
}

#[derive(Default)]
struct Bus {
    mem: Memory,
    log: Vec<Touch>,
    /// The memory's fold, eighths an instruction: the window's `ws[0]`.
    fold: u8,
}

impl ArmBus for Bus {
    fn fetch_region(&mut self, _pa: u32) -> Option<FetchRegion> {
        Some(FetchRegion {
            base: 0,
            mask: u32::MAX,
            id: 0,
            waits: WaitStates {
                seq16: self.fold,
                ..WaitStates::ZERO
            },
        })
    }

    fn fetch32(&mut self, _id: u32, off: u32) -> [u8; 4] {
        self.mem.get(off & !3, 4).to_le_bytes()
    }

    fn fetch16(&mut self, _id: u32, off: u32) -> [u8; 2] {
        (self.mem.get(off & !1, 2) as u16).to_le_bytes()
    }

    fn read_plain(&mut self, pa: u32, size: u8) -> Option<u32> {
        let bytes = u32::from(size);
        self.log.push(Touch {
            at: pa,
            bytes,
            write: false,
        });
        Some(self.mem.get(pa & !(bytes - 1), bytes))
    }

    fn write_plain(&mut self, pa: u32, size: u8, value: u32) -> bool {
        let bytes = u32::from(size);
        self.log.push(Touch {
            at: pa,
            bytes,
            write: true,
        });
        self.mem.put(pa & !(bytes - 1), bytes, value);
        true
    }

    // the plain accesses answer everything

    fn read32(&mut self, _pa: u32, _ctx: &Origin) -> Data {
        unreachable!()
    }

    fn read16(&mut self, _pa: u32, _ctx: &Origin) -> Data {
        unreachable!()
    }

    fn read8(&mut self, _pa: u32, _ctx: &Origin) -> Data {
        unreachable!()
    }

    fn write32(&mut self, _pa: u32, _value: u32, _ctx: &Origin) -> Ack {
        unreachable!()
    }

    fn write16(&mut self, _pa: u32, _value: u16, _ctx: &Origin) -> Ack {
        unreachable!()
    }

    fn write8(&mut self, _pa: u32, _value: u8, _ctx: &Origin) -> Ack {
        unreachable!()
    }
}

impl ngfxe_emu_core::StepCrossing for Bus {}

type Cpu = Arm<Ti925tLe, Bus>;

/// Vector `t`'s state in the interpreter's registers (as `ngfxe-cpu-arm`'s own test lays it), r15 the instruction's
/// address.
fn load_vector(r: &mut ArchRegs, t: &Test) {
    let v = &t.initial;
    let cpsr = v[V_CPSR];
    let bank = select_bank(cpsr & 0x1F);
    *r = ArchRegs {
        cpsr,
        bank_mode: cpsr & 0x1F,
        ..ArchRegs::default()
    };
    r.r[..8].copy_from_slice(&v[..8]);
    for i in 0..5 {
        r.banked[0][2 + i] = v[8 + i];
        r.banked[1][2 + i] = v[V_R_FIQ + i];
        r.r[8 + i] = if bank == 1 { v[V_R_FIQ + i] } else { v[8 + i] };
    }
    for i in 0..6 {
        let at = bank_index(i);
        r.banked[i][0] = v[at];
        r.banked[i][1] = v[at + 1];
        r.banked_spsr[i] = spsr_index(i).map_or(0, |s| v[s]);
    }
    r.r[13] = r.banked[bank][0];
    r.r[14] = r.banked[bank][1];
    r.spsr = r.banked_spsr[bank];
    r.r[15] = t.base;
}

// ---------------------------------------------------------------------------------------------------------------
// the translated side: the code as the front end reads it, the register file and the arena

struct Code<'a> {
    mem: &'a Memory,
    win: Window,
    /// The one instruction translated (a vector's), or every one.
    only: Option<u32>,
    stops: &'a [u32],
    entries: &'a [u32],
}

impl Src for Code<'_> {
    fn code32(&self, pc: u32) -> u32 {
        self.mem.get(pc, 4)
    }

    fn code16(&self, pc: u32) -> u16 {
        self.mem.get(pc, 2) as u16
    }

    fn window(&self, pc: u32) -> Option<Window> {
        self.win.holds(pc, 1).then_some(self.win)
    }

    fn windows(&self) -> Vec<Window> {
        vec![self.win]
    }

    fn ok(&self, pc: u32) -> bool {
        self.only.is_none_or(|a| a == pc)
    }

    fn stop(&self, pc: u32, _thumb: bool) -> bool {
        self.stops.contains(&pc)
    }

    fn entry(&self, pc: u32, _thumb: bool) -> bool {
        self.entries.contains(&pc)
    }

    fn literal(&self, a: u32) -> Option<u32> {
        Some(self.mem.get(a, 4))
    }
}

/// Where the mapped pages lie in the arena: from 1 MiB, a page each.
const SLOTS: usize = 0x10_0000;
/// ... and the journal's.
const JOURNAL: usize = 0x8_0000;

struct Machine {
    arena: Vec<u8>,
    regs: Box<Regs>,
    /// The pages mapped but the journal's, each with its place.
    pages: Vec<(u32, usize)>,
}

impl Machine {
    fn new() -> Machine {
        Machine {
            arena: vec![0u8; ARENA],
            regs: Regs::boxed(),
            pages: Vec::new(),
        }
    }

    fn entry(&mut self, va: u32) -> &mut TlbEntry {
        &mut self.regs.tlb[((va >> PAGE) as usize) & ((1 << TLB_BITS) - 1)]
    }

    fn set(&mut self, va: u32, at: usize, write: bool) {
        let page = u64::from(va & !(PAGE_BYTES - 1));
        *self.entry(va) = TlbEntry {
            read: page,
            write: if write { page } else { TlbEntry::NONE },
            addend: (at as u64).wrapping_sub(page),
        };
    }

    /// The page holding `va` mapped; `false` where it was, or its entry is another's.
    fn map(&mut self, va: u32, write: bool) -> bool {
        if *self.entry(va) != TlbEntry::EMPTY {
            return false;
        }
        let at = SLOTS + self.pages.len() * PAGE_BYTES as usize;
        self.pages.push((va & !(PAGE_BYTES - 1), at));
        self.set(va, at, write);
        true
    }

    /// The journal's pages mapped.
    fn map_journal(&mut self) {
        for p in 0..JPAGES {
            self.set(JVA + (p << PAGE), JOURNAL + (p << PAGE) as usize, true);
        }
    }

    /// No page mapped.
    fn clear(&mut self) {
        self.pages.clear();
        self.regs.tlb.fill(TlbEntry::EMPTY);
    }

    /// The register file takes the interpreter's state, the mapped pages the memory's bytes, the journal none.
    fn enter(&mut self, from: &ArchRegs, jidx: u32, mem: &Memory) {
        let g = &mut *self.regs;
        g.r = from.r;
        assert!(g.set_flags(from.cpsr), "N and Z both set: no state for a block");
        (g.pc, g.thumb, g.va, g.jidx) = (0xDEAD_BEEF, false, 0, jidx);
        for &(page, at) in &self.pages {
            let to = &mut self.arena[at..at + PAGE_BYTES as usize];
            match mem.0.get(&page) {
                Some(p) => to.copy_from_slice(p),
                None => to.fill(0),
            }
        }
        self.arena[JOURNAL..JOURNAL + (JPAGES * PAGE_BYTES) as usize].fill(0);
    }

    /// The register file but its TLB, the mapped pages and the journal: what a run leaves that two executors must agree
    /// on.
    fn left(&self) -> (Vec<u32>, Vec<u8>) {
        let g = &self.regs;
        let mut r = g.r.to_vec();
        r.extend([
            g.nz,
            u32::from(g.c),
            u32::from(g.v),
            g.pc,
            u32::from(g.thumb),
            g.va,
            g.jidx,
        ]);
        let mut bytes = self.arena[JOURNAL..JOURNAL + (JPAGES * PAGE_BYTES) as usize].to_vec();
        for &(_, at) in &self.pages {
            bytes.extend_from_slice(&self.arena[at..at + PAGE_BYTES as usize]);
        }
        (r, bytes)
    }

    /// The little-endian word at `at` of the arena.
    fn word(&self, at: usize) -> u32 {
        (0..4).fold(0, |v, k| v | u32::from(self.arena[at + k]) << (8 * k))
    }
}

/// `b` run on `e` from its start or a resume point within `budget` eighths of a cycle: the exit site and the counters as
/// a dispatcher hands them back.
fn run_on<E: Executor<Ti925t>>(
    e: &mut E,
    b: &Block,
    x: &mut Machine,
    from: Option<&ResumeSite>,
    budget: u64,
) -> (u16, [u64; NCTR]) {
    let owed = from.map_or([0; NCTR], |r| r.counts);
    let code = e.compile(&b.func);
    let mut frame: Box<Frame<()>> = Frame::new();
    frame.head.start_run(
        budget + owed[CYCLES] as u64,
        u64::MAX,
        from.map_or(0, |r| u64::from(r.entry)),
    );
    let site = e.run(
        &code,
        &mut Ctx {
            regs: &mut x.regs,
            mem: &mut x.arena,
            frame: &mut frame,
            ports: &mut (),
            writes: None,
            lookup: None,
        },
    );
    let ex = &b.exits[usize::from(site)];
    let counts = core::array::from_fn(|i| frame.head.counter(i).wrapping_add((ex.counts[i] - owed[i]) as u64));
    (site, counts)
}

/// The desktop executor, its blocks compiled as they are asked for.
fn native() -> Native<Ti925t> {
    Native::new(NativeOptions {
        chain: false,
        threads: 1,
        ..NativeOptions::default()
    })
    .expect("the desktop executor")
}

/// How the run of `b` that left at `site` with `counts` differs from the interpreter's `steps` steps from `before` to
/// `after` over `bus` (`time`: their eighths of a cycle and the fold of them): empty where in nothing.
fn differences(
    x: &Machine,
    b: &Block,
    (site, counts): (u16, [u64; NCTR]),
    before: &ArchRegs,
    after: &ArchRegs,
    bus: &Bus,
    (steps, time): (u64, Time),
) -> String {
    let mut d = String::new();
    let g = &x.regs;
    let writes = bus.log.iter().filter(|t| t.write).count() as u64;
    let mut want = [0; NCTR];
    want[STEPS] = steps;
    want[CYCLES] = time.units;
    want[FOLDS] = time.fold;
    want[READS] = bus.log.len() as u64 - writes;
    want[WRITES] = writes;
    if counts != want {
        let _ = write!(d, " counts {counts:?}/{want:?}");
    }
    for i in 0..15 {
        if g.r[i] != after.r[i] {
            let _ = write!(d, " r{i} {:#x}/{:#x}", g.r[i], after.r[i]);
        }
    }
    let (pc, thumb) = match b.exits[usize::from(site)].pc {
        Some(pc) => (pc, b.exit_thumb(site)),
        None => (g.pc, g.thumb),
    };
    let cpsr = (before.cpsr & !(NZCV | T)) | g.flags() | if thumb { T } else { 0 };
    if (pc, cpsr) != (after.r[15], after.cpsr) {
        let _ = write!(d, " pc {pc:#x}/{:#x} cpsr {cpsr:#x}/{:#x}", after.r[15], after.cpsr);
    }
    let banks = |r: &ArchRegs| (r.spsr, r.banked, r.banked_spsr, r.bank_mode);
    if banks(before) != banks(after) {
        d.push_str(" the interpreter changed a bank or an SPSR");
    }
    for &(page, at) in &x.pages {
        let same = match bus.mem.0.get(&page) {
            Some(p) => x.arena[at..at + PAGE_BYTES as usize] == **p,
            None => x.arena[at..at + PAGE_BYTES as usize].iter().all(|b| *b == 0),
        };
        for k in (0..if same { 0 } else { PAGE_BYTES }).step_by(4) {
            let (got, want) = (x.word(at + k as usize), bus.mem.get(page + k, 4));
            if got != want {
                let _ = write!(d, " mem[{:#x}] {got:#x}/{want:#x}", page + k);
            }
        }
    }
    for t in bus.log.iter().filter(|t| t.write) {
        if !x.pages.iter().any(|p| p.0 == t.at & !(PAGE_BYTES - 1)) {
            let _ = write!(d, " a write at {:#x}, in a page the run never reached", t.at);
        }
    }
    d
}

/// The interpreter's time over some steps: their eighths of a cycle, the memory's fold of them.
#[derive(Clone, Copy, Default)]
struct Time {
    units: u64,
    fold: u64,
}

/// The time `cpu` took since its census read `from`.
fn since(cpu: &Cpu, from: Census) -> Time {
    let c = cpu.census();
    Time {
        units: c.units - from.units,
        fold: c.fold - from.fold,
    }
}

// ---------------------------------------------------------------------------------------------------------------
// the forms the interpreter keeps, from the encodings (the ARM Architecture Reference Manual's, ARMv4T)

/// Whether the interpreter keeps the ARM instruction `op` (at a word's address, the registers not known).
fn arm_kept(op: u32) -> bool {
    let bit = |n: u32| (op >> n) & 1 != 0;
    let [rm, rs, rd, rn] = [0, 8, 12, 16].map(|at| (op >> at) & 0xF);
    // bit 20 is a load's L and a data processing's S
    let (p, w, l) = (bit(24), bit(21), bit(20));
    if op >> 28 == 0xF {
        return true;
    }
    match (op >> 25) & 7 {
        // a multiply, a swap or undefined
        0 if (op >> 4) & 0xF == 9 => {
            let (long, accumulate) = (bit(23), bit(21));
            p || (!long && bit(22))
                || [rm, rs, rn].contains(&15)
                || ((long || accumulate) && rd == 15)
                || rn == rm
                || (long && (rd == rm || rd == rn))
        }
        // a halfword or signed transfer (there is no signed store); a halfword off r15 at an odd offset
        0 if bit(7) && bit(4) => {
            (rn == 15 && bit(22) && bit(5) && bit(0))
                || (!l && bit(6))
                || rd == 15
                || (!p && w)
                || (w && rn == 15)
                || (!p && rn == 15)
                || (!bit(22) && rm == 15)
        }
        // data processing; the test operations' rows without S hold BX and what the interpreter keeps
        0 | 1 => {
            let op4 = (op >> 21) & 0xF;
            let by_reg = !bit(25) && bit(4);
            if (8..12).contains(&op4) && !l {
                return op & 0x0FF0_00F0 != 0x0120_0010;
            }
            let moves = op4 == 13 || op4 == 15;
            (l && rd == 15) || (by_reg && (rm == 15 || rs == 15 || rd == 15 || (!moves && rn == 15)))
        }
        // a word or byte transfer; with the register offset's bit 4, undefined; a word off r15 at an offset of no word
        c @ (2 | 3) => {
            (c == 2 && rn == 15 && !bit(22) && op & 3 != 0)
                || (c == 3 && (bit(4) || rm == 15))
                || (!p && w)
                || (bit(22) && rd == 15)
                || ((!p || w) && rn == 15)
        }
        // a block transfer
        4 => bit(22) || rn == 15 || op & 0xFFFF == 0,
        // B, BL
        5 => false,
        // the coprocessors', SWI
        _ => true,
    }
}

/// Whether the interpreter keeps the Thumb instruction `op` at `pc`.
fn thumb_kept(op: u32, pc: u32) -> bool {
    match op >> 8 {
        // ADD, CMP, MOV: no high register; CMP r15
        0x44..=0x46 => op & 0xC0 == 0 || op & 0xFF87 == 0x4587,
        // BLX; BX r15 not at a word's address
        0x47 => op & 0x80 != 0 || (op & 0x78 == 0x78 && pc & 2 != 0),
        // ADD and SUB of SP, PUSH {…, lr}, POP {…, pc}
        0xB0 | 0xB5 | 0xBD => false,
        // PUSH, POP, STMIA, LDMIA
        0xB4 | 0xBC | 0xC0..=0xCF => op & 0xFF == 0,
        // undefined, BKPT, SWI, the BLX suffix
        0xB1..=0xBF | 0xDE | 0xDF | 0xE8..=0xEF => true,
        _ => false,
    }
}

// ---------------------------------------------------------------------------------------------------------------
// the vectors

/// What a vector came to.
enum Outcome {
    /// N and Z both set: a dispatcher runs no block.
    Refused,
    /// The front end leaves it to the interpreter, as it should (why).
    Kept(&'static str),
    /// The run left at the instruction's side exit, the state as it found it, for a reason the interpreter's accesses
    /// show.
    Side,
    /// Compared: the same as the interpreter.
    Same,
    /// Something is wrong.
    Wrong(String),
}

/// The vector's memory: each read's value where the instruction reads it, then the instruction. Where two reads lay one
/// byte differently the last one's stays: the interpreter reads this memory too.
fn lay(t: &Test, thumb: bool) -> Memory {
    let mut m = Memory::default();
    for x in t.txn.iter().filter(|x| x.kind == 1) {
        let n = if x.size == 1 || x.size == 2 { x.size } else { 4 };
        m.put(x.addr & !(n - 1), n, x.data);
    }
    m.put(t.base, if thumb { 2 } else { 4 }, t.opcode);
    m
}

fn vector(t: &Test, x: &mut Machine, cpu: &mut Cpu, native: Option<&mut Native<Ti925t>>) -> Outcome {
    let thumb = t.initial[V_CPSR] & T != 0;
    let wrong = |what: &str| Outcome::Wrong(format!("{:08X} at {:#x}, Thumb {thumb}: {what}", t.opcode, t.base));
    if t.base & if thumb { 1 } else { 3 } != 0 {
        return wrong("not at an instruction's address");
    }
    load_vector(cpu.regs_mut(), t);
    let before = cpu.regs().clone();
    if before.cpsr & NZ == NZ {
        return Outcome::Refused;
    }
    let mem = lay(t, thumb);
    let code = Code {
        mem: &mem,
        win: Window {
            base: 0,
            end: u32::MAX,
            ws: [0; 4],
        },
        only: Some(t.base),
        stops: &[],
        entries: &[],
    };
    let kept = if thumb {
        thumb_kept(t.opcode & 0xFFFF, t.base)
    } else {
        arm_kept(t.opcode)
    };
    let made = make_with(&code, t.base, thumb, &FrontOptions::default());
    // the interpreter's step, for the result or for why there is none to compare
    let mut bus = Bus {
        mem: mem.clone(),
        log: Vec::new(),
        fold: 0,
    };
    cpu.drop_window();
    let census = *cpu.census();
    if cpu.step(&mut bus) != StepResult::Ran {
        return wrong("the interpreter took an abort");
    }
    let took = since(cpu, census);
    let b = match (made, kept) {
        (Ok(b), false) => b,
        (Err(why), true) => return Outcome::Kept(why),
        (Ok(_), true) => return wrong("translated, a form the interpreter keeps"),
        (Err(why), false) => return wrong(&format!("left to the interpreter ({why}), a form that translates")),
    };
    // the pages are mapped as a dispatcher maps them: from each miss's address
    x.clear();
    let ran = loop {
        x.enter(&before, 0, &mem);
        let ran = run_on(&mut Safe::new(), &b, x, None, 1);
        let side = b.exits[usize::from(ran.0)].kind == ExitKind::Side;
        if !(side && x.map(x.regs.va, true)) {
            break ran;
        }
    };
    if let Some(n) = native {
        let safe = x.left();
        x.enter(&before, 0, &mem);
        if run_on(n, &b, x, None, 1) != ran || x.left() != safe {
            return wrong("the desktop executor leaves another state than the safe one");
        }
    }
    if b.exits[usize::from(ran.0)].kind == ExitKind::Side {
        let page = |t: &Touch| t.at & !(PAGE_BYTES - 1);
        let misaligned = bus.log.iter().any(|t| t.at % t.bytes != 0);
        let across = bus.log.iter().any(|t| page(t) != page(&bus.log[0]));
        if !(misaligned || across) {
            return wrong("a side exit for no reason");
        }
        let found = Bus {
            mem,
            log: Vec::new(),
            fold: 0,
        };
        let d = differences(x, &b, ran, &before, &before, &found, (0, Time::default()));
        return if d.is_empty() {
            Outcome::Side
        } else {
            wrong(&format!("a side exit that changed the state:{d}"))
        };
    }
    let d = differences(x, &b, ran, &before, cpu.regs(), &bus, (1, took));
    if d.is_empty() { Outcome::Same } else { wrong(&d) }
}

/// Every vector of each file: none differs from the interpreter, every form that translates does, every side exit has
/// its reason and leaves the state as it found it.
#[test]
fn singlestep_through_the_ti925t_front_end() {
    let Some(dir) = dataset() else { return };
    let cap = cap();
    let mut x = Machine::new();
    let mut cpu: Cpu = Arm::new();
    let mut native = native();
    let mut table = format!(
        "{:<30} {:>8} {:>10} {:>6} {:>9} {:>8}  kept by the interpreter\n",
        "file", "vectors", "translated", "wrong", "side exit", "refused"
    );
    let mut first = Vec::new();
    let mut all = [0u64; 5];
    let mut n_native = 0u64;
    let mut none = Vec::new();
    for name in FILES {
        let mut why: BTreeMap<&str, u64> = BTreeMap::new();
        // the vectors, those the same as the interpreter, the wrong ones, the side exits, the refused
        let mut row = [0u64; 5];
        for (i, t) in file(&dir, name, cap).iter().enumerate() {
            row[0] += 1;
            let n = (i as u64).is_multiple_of(NATIVE_EVERY).then_some(&mut native);
            let on_native = u64::from(n.is_some());
            match vector(t, &mut x, &mut cpu, n) {
                Outcome::Same => {
                    row[1] += 1;
                    n_native += on_native;
                }
                Outcome::Wrong(what) => {
                    row[2] += 1;
                    if first.len() < 24 {
                        first.push(format!("{name}: {what}"));
                    }
                }
                Outcome::Side => {
                    row[3] += 1;
                    n_native += on_native;
                }
                Outcome::Refused => row[4] += 1,
                Outcome::Kept(w) => *why.entry(w).or_insert(0) += 1,
            }
        }
        for (a, r) in all.iter_mut().zip(row) {
            *a += r;
        }
        if row[1] == 0 {
            none.push(name);
        }
        let why: Vec<String> = why.iter().map(|(w, k)| format!("{w} {k}")).collect();
        let _ = writeln!(
            table,
            "{name:<30} {:>8} {:>10} {:>6} {:>9} {:>8}  {}",
            row[0],
            row[1],
            row[2],
            row[3],
            row[4],
            why.join("; ")
        );
    }
    say(&table);
    say(&format!(
        "TI925T: {} vectors: {} translated and the same as the interpreter, {} wrong, {} at their side exit, {} \
         refused, {} kept by the interpreter; {n_native} run on the desktop executor too",
        all[0],
        all[1],
        all[2],
        all[3],
        all[4],
        all[0] - all[1..].iter().sum::<u64>()
    ));
    for l in &first {
        say(&format!("  WRONG {l}"));
    }
    assert_eq!(all[2], 0, "a translated instruction is wrong");
    assert_eq!(
        none,
        [
            "arm_cdp",
            "arm_mcr_mrc",
            "arm_mrs",
            "arm_msr_imm",
            "arm_msr_reg",
            "arm_stc_ldc",
            "arm_swi",
            "arm_swp",
            "thumb_swi",
            "thumb_undefined_bcc",
        ],
        "the files of which no vector is translated"
    );
    assert!(n_native > 0);
}

// ---------------------------------------------------------------------------------------------------------------
// random code

/// The random code's page, the only executable one, and the first of the two data pages the registers point into.
const CODE: u32 = 0x0080_0000;
const DATA: u32 = 0x0A00_0000;

/// A data address with room on both sides, mostly a word's.
fn pointer(g: &mut Rng) -> u32 {
    let a = DATA + g.range(0x40, 2 * u64::from(PAGE_BYTES) - 0x80) as u32;
    if g.chance(90) { a & !3 } else { a }
}

/// A code address, bit 0 at random (where it chooses the state).
fn target(g: &mut Rng) -> u32 {
    CODE + (g.below(u64::from(PAGE_BYTES) - 0x80) as u32 & !3) + g.below(2) as u32
}

/// A register's or a data word's value: a pointer, a target, a small number, an edge, anything.
fn value(g: &mut Rng) -> u32 {
    match g.below(10) {
        0..=4 => pointer(g),
        5 => target(g),
        6 | 7 => g.below(40) as u32,
        8 => [0, 1, 0x7FFF_FFFF, 0x8000_0000, 0xFFFF_FFFF][g.below(5) as usize],
        _ => g.u32(),
    }
}

/// The registers of random code begin as these: r0–r2 and r13 point into the data pages, r3 is a short word offset, the
/// rest are any value.
fn registers(g: &mut Rng) -> [u32; 16] {
    let mut r: [u32; 16] = core::array::from_fn(|_| value(g));
    for i in [0, 1, 2, 13] {
        r[i] = pointer(g);
    }
    r[3] = g.below(16) as u32 * 4;
    r[15] = CODE + (g.below(u64::from(PAGE_BYTES) - 0x200) as u32 & !3);
    r
}

/// A register to write: seldom one that points, more seldom r15.
fn dest(g: &mut Rng) -> u32 {
    match g.below(100) {
        0 => 15,
        1..=6 => g.below(15) as u32,
        _ => g.range(4, 12) as u32,
    }
}

/// A register to read, r15 seldom.
fn source(g: &mut Rng) -> u32 {
    if g.chance(2) { 15 } else { g.below(15) as u32 }
}

/// A register to address by: mostly one that points.
fn base(g: &mut Rng) -> u32 {
    if g.chance(5) {
        source(g)
    } else {
        [0, 1, 2, 13][g.below(4) as usize]
    }
}

/// An ARM instruction: a class by weight, its fields at random, its offsets short; now and then any word.
fn arm_insn(g: &mut Rng) -> u32 {
    let cond = if g.chance(70) { 0xE } else { g.below(15) as u32 };
    let [rm, rs, rn] = [0, 8, 16].map(|at| source(g) << at);
    let (rd, at) = (dest(g) << 12, base(g) << 16);
    let any = g.u32();
    // P, U, W for a single transfer: written back after it by no W, the translated transfers seldom
    let puw = match any & 0x01A0_0000 {
        x if x & 0x0100_0000 == 0 && g.chance(95) => x & 0x0180_0000,
        x => x,
    };
    let body = match g.below(40) {
        // data processing: an immediate, a shifted register, one shifted by a register
        0..=6 => 0x0200_0000 | (any & 0x01F0_0FFF) | rd | rn,
        7..=14 => (any & 0x01F0_0FE0) | rd | rn | rm,
        15..=18 => 0x0000_0010 | (any & 0x01F0_0060) | rd | rn | rm | rs,
        // a multiply, its result's register bits 19:16
        19 | 20 => 0x0000_0090 | (any & 0x00F0_0000) | dest(g) << 16 | rd | rm | rs,
        // a word or byte transfer by an immediate, by a register
        21..=25 => 0x0400_0000 | puw | (any & 0x0050_003C) | rd | at,
        26 | 27 => 0x0600_0003 | puw | (any & 0x0050_00E0) | rd | at,
        // a halfword or signed transfer by an immediate, by a register
        28 | 29 => 0x0040_00B0 | puw | (any & 0x0010_004E) | rd | at,
        30 => 0x0000_00B3 | puw | (any & 0x0010_0040) | rd | at,
        // a block transfer of a few registers, r15 in few
        31..=34 => {
            let pc = if g.chance(10) { 0 } else { 0x8000 };
            0x0800_0000 | (any & 0x01B0_0000) | at | (any & g.u32() & 0xFFFF & !pc)
        }
        // B, BL near
        35 | 36 => 0x0A00_0000 | (any & 0x0100_0000) | ((any & 0x1F).wrapping_sub(4) & 0x00FF_FFFF),
        // BX, a literal, any word
        37 => 0x012F_FF10 | rm,
        38 => 0x051F_0000 | (any & 0x0080_007C) | rd,
        _ => any & 0x0FFF_FFFF,
    };
    cond << 28 | body
}

/// A Thumb instruction: any halfword, but mostly a base that points, a short offset, a result elsewhere, a near target.
fn thumb_insn(g: &mut Rng) -> u16 {
    let op = g.u16();
    if g.chance(5) {
        return op;
    }
    let points = g.below(3) as u16;
    let near = (op & 0x1F).wrapping_sub(6);
    match op >> 12 {
        0 | 1 | 4 if op < 0x4400 => op | 4,
        2 | 3 => op | 0x0400,
        // [rs, rn]
        5 => (op & 0xFE00) | 3 << 6 | points << 3 | (op & 7) | 4,
        // [rs, #imm5]
        6..=8 => (op & 0xFFC0) | points << 3 | (op & 7) | 4,
        9 | 0xA => (op & 0xFC1F) | 0x0400,
        0xC => (op & 0xF8FF) | points << 8,
        // not the undefined rows: PUSH and POP for them
        0xB if ![0, 4, 5, 0xC, 0xD].contains(&((op >> 8) & 0xF)) => (op & 0xF9FF) | 0x0400,
        // B<cond>, not the SWI's row or the undefined one
        0xD => (op & if op & 0x0E00 == 0x0E00 { 0xF700 } else { 0xFF00 }) | (near & 0xFF),
        0xE => 0xE000 | (near & 0x7FF),
        _ => op,
    }
}

/// Runs of random code, block by block: each block made with options at random (the window's fold at random too), run
/// from the interpreter's state within a budget of eighths and held to as many of its steps, each of which started
/// below the budget; an instruction no block takes is the interpreter's.
#[test]
fn random_code_through_the_ti925t_front_end() {
    /// The programs, and the steps each runs at most.
    const PROGRAMS: u64 = 100;
    const STEPS_EACH: u64 = 400;
    let seed = Rng::seed_from_env(0x0925_7E57);
    let g = &mut Rng::seeded(seed);
    let mut x = Machine::new();
    let mut cpu: Cpu = Arm::new();
    let mut native = native();
    let (mut runs, mut translated, mut alone) = (0u64, 0u64, 0u64);
    let (mut resumed, mut journaled, mut on_native) = (0u64, 0u64, 0u64);
    let mut kinds: BTreeMap<String, u64> = BTreeMap::new();
    for program in 0..PROGRAMS {
        let thumb = g.chance(50);
        let mut bus = Bus::default();
        for a in (0..PAGE_BYTES).step_by(4) {
            let op = if !thumb {
                arm_insn(g)
            } else if g.chance(5) {
                // a BL, both halves, near
                0xF800_F000 | (g.below(0x40) as u32) << 16
            } else {
                u32::from(thumb_insn(g)) | u32::from(thumb_insn(g)) << 16
            };
            bus.mem.put(CODE + a, 4, op);
        }
        for a in (0..2 * PAGE_BYTES).step_by(4) {
            bus.mem.put(DATA + a, 4, value(g));
        }
        let mut steps = 0;
        // out of the window: the program begins anew, its registers too, as it does wherever it runs away (to an
        // exception's vector, to another page) and now and then (it may be in a loop)
        cpu.regs_mut().r[15] = 0;
        // the window's wait states, the first its fold, the program's (a block run again from a resume point keeps its
        // own); the interpreter's fetch region has the fold too, its fetch window derived again
        let ws = [g.u8(); 4];
        bus.fold = ws[0];
        cpu.drop_window();
        // the last run's block, for a run from one of its resume points
        let mut last: Option<(Block, FrontOptions)> = None;
        while steps < STEPS_EACH {
            let win = Window {
                base: CODE,
                end: CODE + PAGE_BYTES,
                ws,
            };
            if !win.holds(cpu.pc(), 4) || g.chance(15) {
                *cpu.regs_mut() = ArchRegs {
                    r: registers(g),
                    // System mode, the reserved bits anything: a block keeps them
                    cpsr: (g.u32() & 0xFFFF_FF00) | 0xDF | if thumb { T } else { 0 },
                    bank_mode: 0x1F,
                    ..ArchRegs::default()
                };
                last = None;
            }
            let resume = last.take().and_then(|(b, o)| {
                let k = g.below(b.resumes.len() as u64) as usize;
                let at = *b.resumes.get(k)?;
                g.chance(60).then_some((b, o, Some(at)))
            });
            if let Some((b, _, Some(at))) = &resume {
                // the state as it is, but at the point
                let c = cpu.regs_mut();
                c.r[15] = at.pc;
                c.cpsr = (c.cpsr & !T) | if b.thumb { T } else { 0 };
            }
            let before = cpu.regs().clone();
            let in_thumb = cpu.is_thumb();
            let made = if before.cpsr & NZ == NZ {
                None
            } else if resume.is_some() {
                resume
            } else {
                let o = FrontOptions {
                    journal: g.chance(30),
                    clean: g.chance(70),
                    widths: g.chance(50),
                    follow: g.below(3) as u8,
                    split: g.chance(30),
                    resumes: g.chance(40),
                };
                let mut spots = [0u32; 36];
                for s in &mut spots {
                    *s = CODE + (g.below(u64::from(PAGE_BYTES)) as u32 & !3);
                }
                let code = Code {
                    mem: &bus.mem,
                    win,
                    only: None,
                    stops: &spots[..12],
                    entries: &spots[12..],
                };
                make_with(&code, before.r[15], in_thumb, &o).ok().map(|b| (b, o, None))
            };
            let Some((b, o, from)) = made else {
                cpu.step(&mut bus);
                bus.log.clear();
                steps += 1;
                alone += 1;
                continue;
            };
            let budget = if g.chance(30) { g.range(1, 96) } else { 64 * 12 };
            let jidx = if g.chance(90) { 0 } else { JCAP - g.below(24) as u32 };
            x.clear();
            x.map(DATA, true);
            x.map(DATA + PAGE_BYTES, true);
            x.map(CODE, false);
            x.map_journal();
            x.enter(&before, jidx, &bus.mem);
            let ran = run_on(&mut Safe::new(), &b, &mut x, from.as_ref(), budget);
            let (n, kind) = (ran.1[STEPS], b.exits[usize::from(ran.0)].kind);
            let what = || {
                format!(
                    "seed {seed:#x}, program {program}, the block at {:#x} (Thumb {in_thumb}, {} instructions, {o:?}, \
                     from {from:?}, {n} steps, a budget of {budget} eighths, {kind:?})",
                    b.pc, b.len
                )
            };
            if runs.is_multiple_of(NATIVE_EVERY) {
                let safe = x.left();
                x.enter(&before, jidx, &bus.mem);
                let same = run_on(&mut native, &b, &mut x, from.as_ref(), budget) == ran && x.left() == safe;
                assert!(same, "{}: the desktop executor leaves another state", what());
                on_native += 1;
            }
            // as many steps of the interpreter, its state and its time before each kept; each step started below the
            // budget
            let memory = bus.mem.clone();
            let census = *cpu.census();
            let mut states = vec![(before.clone(), 0)];
            for _ in 0..n {
                let at = since(&cpu, census).units;
                assert!(at < budget, "{}: a step started at {at} eighths", what());
                assert_eq!(cpu.step(&mut bus), StepResult::Ran, "{}", what());
                states.push((cpu.regs().clone(), since(&cpu, census).units));
            }
            let mut d = differences(&x, &b, ran, &before, cpu.regs(), &bus, (n, since(&cpu, census)));
            if o.journal {
                let owed = from.map_or((0, 0), |at| (at.counts[STEPS] as u32, at.counts[CYCLES] as u64));
                d += &journal(&x, &states, &bus, &memory, jidx, owed);
                journaled += 1;
            }
            assert!(d.is_empty(), "{}:{d}", what());
            *kinds.entry(format!("{kind:?}")).or_insert(0) += 1;
            runs += 1;
            translated += n;
            steps += n;
            resumed += u64::from(from.is_some());
            if kind == ExitKind::Side {
                // the instruction it left at is the interpreter's (it may write the code)
                cpu.step(&mut bus);
                steps += 1;
                alone += 1;
            } else if o.resumes {
                last = Some((b, o));
            }
            bus.log.clear();
        }
    }
    say(&format!(
        "TI925T, random code: {runs} runs, {translated} steps, the same as the interpreter ({kinds:?}; {resumed} from \
         a resume point, {journaled} journaled, {on_native} on the desktop executor too); {alone} steps the \
         interpreter's alone"
    ));
    assert!(resumed > 0 && journaled > 0 && on_native > 0);
    assert!(translated > alone, "most steps are translated");
}

/// What is wrong with the journal a run left from index `jidx` on: each hop's record the state at its step and its
/// eighths (`states`, the interpreter's before each step and after the last, with the eighths before it; `owed` the
/// steps and the eighths of the block before a resumed run's first), each store's address and width the interpreter's,
/// and the old values undoing the run's stores to the memory before it.
fn journal(x: &Machine, states: &[(ArchRegs, u64)], bus: &Bus, memory: &Memory, jidx: u32, owed: (u32, u64)) -> String {
    let (owed, owed_units) = owed;
    let mut d = String::new();
    let word = |e: u32, k: u32| x.word(JOURNAL + (e * JENTRY + 4 * k) as usize);
    let mut stores = Vec::new();
    let mut e = jidx;
    while e < x.regs.jidx {
        if word(e, 2) != 0 {
            stores.push([word(e, 0), word(e, 1), word(e, 2)]);
            e += 1;
            continue;
        }
        // a hop's record: its step says which state it is of
        let step = word(e, 1).wrapping_sub(owed);
        let Some((s, units)) = states.get(step as usize) else {
            let _ = write!(d, " a record of step {step}");
            break;
        };
        let mut want = vec![s.r[15] | u32::from(s.cpsr & T != 0), step + owed, 0, 0];
        want.extend(&s.r[..15]);
        want.push(s.cpsr & NZ);
        want.push(((s.cpsr >> 29) & 1) | (((s.cpsr >> 28) & 1) << 1));
        let units = units + owed_units;
        want.extend([units as u32, (units >> 32) as u32, 0]);
        let mut got: Vec<u32> = (0..JHOP * JENTRY / 4).map(|k| word(e, k)).collect();
        // N and Z's result word as the flags it stands for
        got[19] = (got[19] & 0x8000_0000) | (u32::from(got[19] == 0) << 30);
        if got != want {
            let _ = write!(d, " a record {got:x?}/{want:x?}");
        }
        e += JHOP;
    }
    let made: Vec<Touch> = bus.log.iter().copied().filter(|t| t.write).collect();
    let noted: Vec<Touch> = stores
        .iter()
        .map(|&[at, _, bytes]| Touch { at, bytes, write: true })
        .collect();
    if noted != made {
        let _ = write!(d, " stores {noted:x?}/{made:x?}");
        return d;
    }
    let mut undone = bus.mem.clone();
    for [at, old, bytes] in stores.into_iter().rev() {
        undone.put(at, bytes, old);
    }
    if undone.0 != memory.0 {
        d.push_str(" the old values do not undo the stores");
    }
    d
}
