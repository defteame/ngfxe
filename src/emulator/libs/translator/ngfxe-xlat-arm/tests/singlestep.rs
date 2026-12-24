// SPDX-License-Identifier: MPL-2.0

//! **The SingleStepTests check: SingleStepTests/ARM7TDMI through the front end**. Each vector's instruction is made a
//! one-instruction block over a BE-32 image of the vector's memory (laid as `ngfxe-cpu-arm`'s own test lays it) and run
//! on the engine's safe executor, against **the interpreter** (`ngfxe-cpu-arm`'s mGBA core, BE-32) stepping the same
//! vector: registers, flags, shifter leftovers, cycles, next pc and state, bytes written, the view's read and write
//! counts, the tripwire's counts. The interpreter reproduces the reference leg's results exactly, its 14 failing files
//! included (`src/emulator/libs/cpu/ngfxe-cpu-arm/tests/singlestep.rs`), so a block equal to it does too.
//!
//! What a block may not take is counted, never compared: a CPSR the dispatcher refuses at entry (bits 27–8 set, N and
//! Z both), an instruction left to the interpreter (by reason), a run that leaves at its first instruction's side exit
//! (a misaligned access, a block transfer across a page), whose state must be the one it found. The pages a vector
//! touches are mapped as the dispatcher fills them, from each miss's address. Every vector runs at no wait states (the
//! reference's) and at a window's (`1 2 3 5`), so every term of the cycles shows. **The native leg**: every
//! [`NATIVE_EVERY`]-th vector's block also runs on the desktop executor (`ngfxe-xlat-native`) from the same state and
//! must leave exactly what the safe one left.
//!
//! `NGFXE_SINGLESTEP_MAX` caps the vectors per file (default 2,000; `0` all 2.25 M). The dataset is never copied into
//! git (`NGFXE_SINGLESTEP`, else `ngfxe-singlestep` beside the repository): absent, a loud skip (a failure under
//! `NGFXE_REQUIRE_CORPUS`).

use std::collections::BTreeMap;
use std::fmt::Write as _;

use ngfxe_cpu_arm::mgba::{Arm7tdmi, MgbaBus};
use ngfxe_cpu_arm::{Ack, Arm7tdmiBe32, ArmBus, Data, FetchRegion, WaitStates, select_bank};
use ngfxe_emu_core::Origin;
use ngfxe_testkit::singlestep::{
    FILES, Test, V_CPSR, V_PIPE, V_R_FIQ, bank_index, cap, dataset, file, image, spsr_index,
};
use ngfxe_testkit::trial::say;
use ngfxe_xlat::build::ExitKind;
use ngfxe_xlat::exec::{Ctx, Executor, Safe};
use ngfxe_xlat::frame::Frame;
use ngfxe_xlat::frame::{CYCLES, NCTR, STEPS};
use ngfxe_xlat::mem::TlbEntry;
use ngfxe_xlat_arm::front::{Src, Window, make};
use ngfxe_xlat_arm::guest::{ARENA, ARM_N, Arm7, PAGE, READS, Regs, THUMB_N, TLB_BITS, WRITES};
use ngfxe_xlat_native::{Native, NativeOptions};

/// One vector in this many also runs on the desktop executor (the native leg).
const NATIVE_EVERY: usize = 4;

/// The wait states each vector runs at: none (the reference's), and a window's (`seq16`, `nonseq16`, `seq32`,
/// `nonseq32`).
const WAITS: [[u8; 4]; 2] = [[0; 4], [1, 2, 3, 5]];

// ---------------------------------------------------------------------------------------------------------------
// the image: the vector's opcode and reads laid big-endian (the kit's `singlestep::image`, as `ngfxe-cpu-arm`'s test
// lays it), read back

fn img(m: &BTreeMap<u32, u8>, a: u32) -> u8 {
    m.get(&a).copied().unwrap_or(0)
}

fn img_be(m: &BTreeMap<u32, u8>, a: u32, n: u32) -> u32 {
    (0..n).fold(0, |v, k| (v << 8) | u32::from(img(m, a.wrapping_add(k))))
}

// ---------------------------------------------------------------------------------------------------------------
// the interpreter's side: a bus over the image, its data accesses counted and its writes kept

struct ImageBus {
    mem: BTreeMap<u32, u8>,
    waits: WaitStates,
    reads: u32,
    /// Each write: its aligned address, width and value.
    writes: Vec<(u32, u32, u32)>,
}

impl ArmBus for ImageBus {
    fn fetch_region(&mut self, _pa: u32) -> Option<FetchRegion> {
        Some(FetchRegion {
            base: 0,
            mask: u32::MAX,
            id: 0,
            waits: self.waits,
        })
    }

    fn fetch32(&mut self, _id: u32, off: u32) -> [u8; 4] {
        img_be(&self.mem, off, 4).to_be_bytes()
    }

    fn fetch16(&mut self, _id: u32, off: u32) -> [u8; 2] {
        (img_be(&self.mem, off, 2) as u16).to_be_bytes()
    }

    fn read_plain(&mut self, pa: u32, size: u8) -> Option<u32> {
        let n = u32::from(size);
        self.reads += 1;
        Some(img_be(&self.mem, pa & !(n - 1), n))
    }

    fn write_plain(&mut self, pa: u32, size: u8, value: u32) -> bool {
        let n = u32::from(size);
        let a = pa & !(n - 1);
        let v = if n == 4 { value } else { value & ((1 << (8 * n)) - 1) };
        for k in 0..n {
            self.mem.insert(a.wrapping_add(k), (v >> (8 * (n - 1 - k))) as u8);
        }
        self.writes.push((a, n, v));
        true
    }

    fn read32(&mut self, pa: u32, _ctx: &Origin) -> Data {
        Data::ok(self.read_plain(pa, 4).unwrap_or(0))
    }

    fn read16(&mut self, pa: u32, _ctx: &Origin) -> Data {
        Data::ok(self.read_plain(pa, 2).unwrap_or(0))
    }

    fn read8(&mut self, pa: u32, _ctx: &Origin) -> Data {
        Data::ok(self.read_plain(pa, 1).unwrap_or(0))
    }

    fn write32(&mut self, pa: u32, value: u32, _ctx: &Origin) -> Ack {
        self.write_plain(pa, 4, value);
        Ack::OK
    }

    fn write16(&mut self, pa: u32, value: u16, _ctx: &Origin) -> Ack {
        self.write_plain(pa, 2, u32::from(value));
        Ack::OK
    }

    fn write8(&mut self, pa: u32, value: u8, _ctx: &Origin) -> Ack {
        self.write_plain(pa, 1, u32::from(value));
        Ack::OK
    }
}

impl ngfxe_emu_core::StepCrossing for ImageBus {}

impl MgbaBus for ImageBus {}

/// The interpreter at the vector's start over its image (`ngfxe-cpu-arm`'s test's `load_state` and image refill), no
/// cycles counted yet.
fn interpreter(t: &Test, bus: &mut ImageBus) -> Arm7tdmi<Arm7tdmiBe32, ImageBus> {
    let v = &t.initial;
    let mut cpu: Arm7tdmi<Arm7tdmiBe32, ImageBus> = Arm7tdmi::new();
    let cpsr = v[V_CPSR];
    let bank = select_bank(cpsr & 0x1F);
    let thumb = cpsr & 0x20 != 0;
    let c = cpu.core_mut();
    c.gprs[..8].copy_from_slice(&v[..8]);
    for i in 0..5 {
        c.banked_registers[0][2 + i] = v[8 + i];
        c.banked_registers[1][2 + i] = v[V_R_FIQ + i];
        c.gprs[8 + i] = if bank == 1 { v[V_R_FIQ + i] } else { v[8 + i] };
    }
    for i in 0..6 {
        let idx = bank_index(i);
        c.banked_registers[i][0] = v[idx];
        c.banked_registers[i][1] = v[idx + 1];
        c.banked_spsrs[i] = spsr_index(i).map_or(0, |s| v[s]);
    }
    c.gprs[13] = c.banked_registers[bank][0];
    c.gprs[14] = c.banked_registers[bank][1];
    c.cpsr = cpsr;
    c.spsr = c.banked_spsrs[bank];
    c.privilege_mode = cpsr & 0x1F;
    c.thumb = thumb;
    c.prefetch = [v[V_PIPE], v[V_PIPE + 1]];
    c.halted = 0;
    c.shifter_carry_out = 0;
    c.shifter_operand = 0;
    c.cycles = 0;
    c.next_event = i32::MAX;
    cpu.set_fetch_window(
        Some(FetchRegion {
            base: 0,
            mask: u32::MAX,
            id: 0,
            waits: bus.waits,
        }),
        if thumb { u32::MAX } else { !2 },
    );
    cpu.core_mut().gprs[15] = t.base;
    cpu.refill(bus);
    cpu.core_mut().cycles = 0;
    cpu.core_mut().next_event = i32::MAX;
    cpu
}

// ---------------------------------------------------------------------------------------------------------------
// the front end's side: the image as its source, one instruction a block

struct ImageSrc<'a> {
    mem: &'a BTreeMap<u32, u8>,
    base: u32,
    win: Window,
}

impl Src for ImageSrc<'_> {
    fn code32(&self, pc: u32) -> u32 {
        img_be(self.mem, pc, 4)
    }

    fn code16(&self, pc: u32) -> u16 {
        img_be(self.mem, pc, 2) as u16
    }

    fn window(&self, pc: u32) -> Option<Window> {
        self.win.holds(pc, 1).then_some(self.win)
    }

    fn windows(&self) -> Vec<Window> {
        vec![self.win]
    }

    /// The vector's instruction alone: a block of one.
    fn ok(&self, pc: u32) -> bool {
        pc == self.base
    }

    fn literal(&self, a: u32) -> Option<u32> {
        (a & 3 == 0).then(|| img_be(self.mem, a, 4))
    }
}

/// Where a vector's pages lie in the arena: from 1 MiB, a page each.
const SLOTS: usize = 0x10_0000;

/// The run's machine: the arena, the TLB's pages (each virtual page, its slot), the register file.
struct Translated {
    arena: Vec<u8>,
    pages: Vec<(u32, usize)>,
    regs: Box<Regs>,
}

impl Translated {
    fn slot(&self, va: u32) -> Option<usize> {
        let page = va & !((1 << PAGE) - 1);
        self.pages
            .iter()
            .find(|p| p.0 == page)
            .map(|p| p.1 + (va - page) as usize)
    }

    /// The page holding `va` mapped (its bytes the image's), unless its TLB entry is another page's.
    fn map(&mut self, mem: &BTreeMap<u32, u8>, va: u32) -> bool {
        let page = va & !((1 << PAGE) - 1);
        let i = ((page >> PAGE) as usize) & ((1 << TLB_BITS) - 1);
        if self.pages.iter().any(|p| p.0 == page) || self.regs.tlb[i] != TlbEntry::EMPTY {
            return false;
        }
        let at = SLOTS + (self.pages.len() << PAGE);
        self.pages.push((page, at));
        for k in 0..(1u32 << PAGE) {
            self.arena[at + k as usize] = img(mem, page.wrapping_add(k));
        }
        self.regs.tlb[i] = TlbEntry {
            read: u64::from(page),
            write: u64::from(page),
            addend: (at as u64).wrapping_sub(u64::from(page)),
        };
        true
    }

    /// The pages mapped dropped, the TLB empty, the arena's slots zero again.
    fn clear(&mut self) {
        for &(_, at) in &self.pages {
            self.arena[at..at + (1 << PAGE)].fill(0);
        }
        self.pages.clear();
        for e in self.regs.tlb.iter_mut() {
            *e = TlbEntry::EMPTY;
        }
    }

    /// The mapped pages' bytes from the image again (a retry's start).
    fn reload(&mut self, mem: &BTreeMap<u32, u8>) {
        for &(page, at) in &self.pages {
            for k in 0..(1u32 << PAGE) {
                self.arena[at + k as usize] = img(mem, page.wrapping_add(k));
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// one vector

/// What a vector came to.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Outcome {
    /// The image cannot hold it (the reason).
    NoImage(&'static str),
    /// A CPSR the dispatcher refuses at entry.
    Refused,
    /// The front end leaves it to the interpreter (the reason).
    Interpreter(&'static str),
    /// The run left at its first instruction's side exit, the state as it found it.
    Missed,
    /// Compared: the same as the interpreter.
    Same,
    /// Compared: different (what).
    Differs(String),
}

/// Runs the block's code on executor `e` from `start`'s state over `x`'s pages (`budget` steps), filling a page at each
/// first-instruction miss where `fill`: the exit site and the counters with the exit's own part.
fn run_on<E: Executor<Arm7>>(
    e: &mut E,
    b: &ngfxe_xlat_arm::front::Block,
    x: &mut Translated,
    mem: &BTreeMap<u32, u8>,
    start: &dyn Fn(&mut Regs),
    fill: bool,
) -> (u16, [u64; NCTR]) {
    let code = e.compile(&b.func);
    loop {
        start(&mut x.regs);
        x.reload(mem);
        let mut frame: Box<Frame<()>> = Frame::new();
        frame.head.budget = 1;
        let mut ports = ();
        let site = e.run(
            &code,
            &mut Ctx {
                regs: &mut x.regs,
                mem: &mut x.arena,
                frame: &mut frame,
                ports: &mut ports,
                writes: None,
                lookup: None,
            },
        );
        let ex = &b.exits[usize::from(site)];
        let counts: [u64; NCTR] = core::array::from_fn(|i| frame.head.counter(i).wrapping_add(ex.counts[i] as u64));
        // a miss at the first instruction: its page filled as the dispatcher fills it, the run again
        if fill && ex.kind == ExitKind::Side && counts[STEPS] == 0 && x.map(mem, x.regs.va) {
            continue;
        }
        return (site, counts);
    }
}

/// The register file but its TLB, and the mapped pages' bytes: what a run leaves that two executors must agree on.
fn left(x: &Translated) -> (Vec<u32>, Vec<u8>) {
    let g = &x.regs;
    let mut r: Vec<u32> = g.r.to_vec();
    r.extend([
        g.nz,
        u32::from(g.c),
        u32::from(g.v),
        g.so,
        g.sco,
        g.pc,
        u32::from(g.thumb),
        g.va,
        g.jidx,
    ]);
    let bytes = x
        .pages
        .iter()
        .flat_map(|&(_, at)| x.arena[at..at + (1 << PAGE)].iter().copied())
        .collect();
    (r, bytes)
}

fn one(t: &Test, ws: [u8; 4], x: &mut Translated, native: Option<&mut Native<Arm7>>) -> Outcome {
    let thumb = t.initial[V_CPSR] & 0x20 != 0;
    let mem = match image(t, thumb) {
        Ok(m) => m,
        Err(why) => return Outcome::NoImage(why),
    };
    let waits = WaitStates {
        seq16: ws[0],
        nonseq16: ws[1],
        seq32: ws[2],
        nonseq32: ws[3],
    };
    let mut bus = ImageBus {
        mem: mem.clone(),
        waits,
        reads: 0,
        writes: Vec::new(),
    };
    let mut cpu = interpreter(t, &mut bus);
    let before = cpu.core().clone();
    let cpsr = before.cpsr;
    // the dispatcher's entry: the CPSR's bits 27-8 clear, N and Z not both
    if cpsr & 0x0FFF_FF00 != 0 || Regs::nz_of(cpsr).is_none() {
        return Outcome::Refused;
    }
    // the interpreter's step, its tripwire's counts first
    let trip0 = (cpu.trip().n_arm, cpu.trip().n_thumb);
    cpu.trip_insn(&mut bus, 0);
    let _ = cpu.step(&mut bus, 0);
    let after = cpu.core().clone();
    let trip = (cpu.trip().n_arm - trip0.0, cpu.trip().n_thumb - trip0.1);
    let hits: u64 = cpu.trip().n.iter().sum();
    // the block
    let win = Window {
        base: 0,
        end: u32::MAX,
        ws,
    };
    let src = ImageSrc {
        mem: &mem,
        base: t.base,
        win,
    };
    let b = match make(&src, t.base, thumb, false) {
        Ok(b) => b,
        Err(why) => return Outcome::Interpreter(why),
    };
    let start = |r: &mut Regs| {
        r.r = before.gprs;
        r.set_flags(cpsr);
        r.so = before.shifter_operand;
        r.sco = before.shifter_carry_out as u32;
        r.pc = 0;
        r.thumb = thumb;
        r.va = 0;
        r.jidx = 0;
    };
    x.clear();
    let (site, counts) = run_on(&mut Safe::new(), &b, x, &mem, &start, true);
    // the native leg: the same block from the same state, over the same pages, leaves the same
    if let Some(n) = native {
        let safe = left(x);
        let (s2, c2) = run_on(n, &b, x, &mem, &start, false);
        if (s2, c2) != (site, counts) || left(x) != safe {
            return Outcome::Differs(format!(
                "{:08X} at {:#x}: the desktop executor leaves another state than the safe one",
                t.opcode, t.base
            ));
        }
    }
    let ex = &b.exits[usize::from(site)];
    let g = &x.regs;
    if ex.kind == ExitKind::Side && counts[STEPS] == 0 {
        // precise: the state as the instruction found it
        let same = g.r == before.gprs
            && g.flags() == cpsr & 0xF000_0000
            && g.so == before.shifter_operand
            && g.sco == before.shifter_carry_out as u32
            && x.pages.iter().all(|&(page, at)| {
                (0..(1u32 << PAGE)).all(|k| x.arena[at + k as usize] == img(&mem, page.wrapping_add(k)))
            });
        return if same {
            Outcome::Missed
        } else {
            Outcome::Differs("a side exit at the first instruction that changed the state".to_owned())
        };
    }
    // compared with the interpreter
    let mut d = String::new();
    if counts[STEPS] != 1 {
        let _ = write!(d, " steps {}", counts[STEPS]);
    }
    for i in 0..15 {
        if g.r[i] != after.gprs[i] {
            let _ = write!(d, " r{i} {:#x}/{:#x}", g.r[i], after.gprs[i]);
        }
    }
    if g.flags() != after.cpsr & 0xF000_0000 {
        let _ = write!(d, " flags {:#x}/{:#x}", g.flags(), after.cpsr & 0xF000_0000);
    }
    let (pc, next_thumb) = match ex.pc {
        Some(pc) => (pc, b.exit_thumb(site)),
        None => (g.pc, g.thumb),
    };
    if (pc, next_thumb) != (cpu.exec_pc(), after.thumb) {
        let _ = write!(d, " pc {pc:#x},{next_thumb}/{:#x},{}", cpu.exec_pc(), after.thumb);
    }
    let low = |c: u32, t: bool| (c & 0x0FFF_FFDF) | if t { 0x20 } else { 0 };
    if low(cpsr, next_thumb) != after.cpsr & 0x0FFF_FFFF {
        let _ = write!(d, " cpsr's low bits {:#x}/{:#x}", low(cpsr, next_thumb), after.cpsr);
    }
    if (g.so, g.sco) != (after.shifter_operand, after.shifter_carry_out as u32) {
        let _ = write!(
            d,
            " shifter {:#x},{:#x}/{:#x},{:#x}",
            g.so, g.sco, after.shifter_operand, after.shifter_carry_out
        );
    }
    let cycles = i64::from(after.cycles) - i64::from(before.cycles);
    if counts[CYCLES] as i64 != cycles {
        let _ = write!(d, " cycles {}/{cycles}", counts[CYCLES]);
    }
    if (counts[READS], counts[WRITES]) != (u64::from(bus.reads), bus.writes.len() as u64) {
        let _ = write!(
            d,
            " reads,writes {},{}/{},{}",
            counts[READS],
            counts[WRITES],
            bus.reads,
            bus.writes.len()
        );
    }
    if (counts[ARM_N], counts[THUMB_N]) != trip || hits != 0 {
        let _ = write!(
            d,
            " tripwire {:?}/{trip:?} ({hits} hit)",
            (counts[ARM_N], counts[THUMB_N])
        );
    }
    for &(a, n, v) in &bus.writes {
        let got = (0..n).try_fold(0u32, |acc, k| {
            x.slot(a.wrapping_add(k)).map(|s| (acc << 8) | u32::from(x.arena[s]))
        });
        if got != Some(v) {
            let _ = write!(d, " mem[{a:#x}/{n}] {got:x?}/{v:#x}");
        }
    }
    if d.is_empty() {
        Outcome::Same
    } else {
        Outcome::Differs(format!(
            "{:08X} at {:#x} ({}){d}",
            t.opcode,
            t.base,
            if thumb { "T" } else { "A" }
        ))
    }
}

// ---------------------------------------------------------------------------------------------------------------
// the check

/// Every vector of each file, at both wait states: no block differs from the interpreter, a side exit leaves the
/// state as it found it, and the translated forms' files are taken.
#[test]
fn singlestep_through_the_front_end() {
    let Some(dir) = dataset("singlestep::singlestep_through_the_front_end") else {
        return;
    };
    let cap = cap();
    let mut x = Translated {
        arena: vec![0u8; ARENA],
        pages: Vec::new(),
        regs: Regs::boxed(),
    };
    let mut table = String::new();
    let _ = writeln!(
        table,
        "{:<30} {:>7} {:>7} {:>7} {:>7} {:>7} {:>7}  left to the interpreter",
        "file", "vectors", "same", "differ", "missed", "refused", "image"
    );
    let mut native: Native<Arm7> = Native::new(NativeOptions {
        chain: false,
        threads: 1,
        ..NativeOptions::default()
    })
    .expect("the desktop executor");
    let mut n_native = 0u64;
    let mut first = Vec::new();
    let (mut all, mut same, mut differ) = (0u64, 0u64, 0u64);
    let mut taken: BTreeMap<&str, u64> = BTreeMap::new();
    for name in FILES {
        let tests = file(&dir, name, cap);
        let mut n: BTreeMap<String, u64> = BTreeMap::new();
        let mut row = [0u64; 6];
        for (i, t) in tests.iter().enumerate() {
            for ws in WAITS {
                row[0] += 1;
                let nat = (i % NATIVE_EVERY == 0).then_some(&mut native);
                n_native += u64::from(nat.is_some());
                match one(t, ws, &mut x, nat) {
                    Outcome::Same => row[1] += 1,
                    Outcome::Differs(why) => {
                        row[2] += 1;
                        if first.len() < 24 {
                            first.push(format!("{name}: {why}"));
                        }
                    }
                    Outcome::Missed => row[3] += 1,
                    Outcome::Refused => row[4] += 1,
                    Outcome::NoImage(_) => row[5] += 1,
                    Outcome::Interpreter(why) => *n.entry(why.to_owned()).or_insert(0) += 1,
                }
            }
        }
        all += row[0];
        same += row[1];
        differ += row[2];
        taken.insert(name, row[1] + row[2]);
        let why: Vec<String> = n.iter().map(|(w, k)| format!("{w} {k}")).collect();
        let _ = writeln!(
            table,
            "{name:<30} {:>7} {:>7} {:>7} {:>7} {:>7} {:>7}  {}",
            row[0],
            row[1],
            row[2],
            row[3],
            row[4],
            row[5],
            why.join("; ")
        );
    }
    say(&table);
    say(&format!(
        "ST: {all} vector runs (2 wait states), {same} the same as the interpreter, {differ} differ; {n_native} run on \
         the desktop executor too"
    ));
    for l in &first {
        say(&format!("  DIFFERS {l}"));
    }
    assert_eq!(differ, 0, "a translated instruction differs from the interpreter");
    // the forms the front end translates are taken in every file of theirs (not all of them left to the interpreter)
    for name in FILES {
        let none = matches!(
            name,
            "arm_cdp"
                | "arm_mcr_mrc"
                | "arm_mrs"
                | "arm_msr_imm"
                | "arm_msr_reg"
                | "arm_stc_ldc"
                | "arm_swi"
                | "arm_swp"
                | "thumb_swi"
                | "thumb_undefined_bcc"
        );
        let k = taken.get(name).copied().unwrap_or(0);
        assert!(none || k > 0, "{name}: no vector compared");
    }
    assert!(same > 0);
}
