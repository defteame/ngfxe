// SPDX-License-Identifier: MPL-2.0

//! TIKU's MCU from reset to its MMU on, on the architecture core alone: 05.50's MCU image decrypted from its package
//! (`NGFXE_FIRMWARES`) and laid at 0 on a test bus with the part's memories (NOR, SDRAM at `0x0A000000`, the on-chip
//! memory windows at `0x0C000000`, RAM at `0x0C100000`); every other address is a register that logs its accesses and
//! reads zero. The core starts at the entry (`0x200`) in Supervisor mode, interrupts masked, the MMU off.
//!
//! - The early initialisation writes its registers in the image's order ([`EARLY`]).
//! - The MMU: the table at the SDRAM's base (97 sections in ten ranges, each megabyte onto itself), every domain a
//!   client, then MMU, alignment, caches, write buffer and ROM protection on; no abort through the reset-cause reads.
//! - With `NGFXE_ARM_REF` naming an isolated Python with Unicorn 2, the reference TI925T (`ngfxe_tests::tiku`) runs in
//!   step, each register read answered the same, the registers and every write compared after each; without it that
//!   leg is skipped.
//!
//! The run ends before the firmware, finding no reset cause a test bus can give, asserts (`tiku_boot` runs on the
//! node). No firmware byte is kept.

use ngfxe_cpu_arm::{Ack, Arm, ArmBus, Data, FetchRegion, StepResult, Ti925tLe, WaitStates};
use ngfxe_emu_core::Origin;
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_testkit::{Corpus, Root};
use ngfxe_tests::fail;
use ngfxe_tests::tiku::{
    CPSR_AT_ENTRY, EARLY, ENTRY, IRAM, MEMORIES, NOR, REGISTERS, Reference, SDRAM, V05_50, WINDOWS, ZIP, decrypted,
};
use serde_json::json;

/// The instructions run: through CTSI's reset-cause reads, before the assertion that follows them on a test bus.
const STEPS: u64 = 3_600;
/// The instruction after which the MMU is on.
const MMU_ON_AT: u64 = 3_383;
/// CTSI's sleep-state word: read in the early initialisation and, after the MMU, four times for the reset cause.
const CTSI_SLEEP: u32 = 0x0C34_8002;

/// The register accesses from the end of [`EARLY`] to the MMU on (the pad table, STI, CTSI's sleep-state word, the
/// interrupt controllers' cascade).
const TO_MMU: usize = 35;

/// One access a step made, in the test bus's log.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
struct Access {
    step: u64,
    write: bool,
    size: u8,
    addr: u32,
    value: u32,
}

/// The test bus: the part's memories, and registers that log their accesses and read zero.
struct TikuBus {
    mem: [Vec<u8>; 4],
    /// Every register access.
    log: Vec<Access>,
    /// The step's register reads, for the reference to answer the same.
    step_reads: Vec<(u32, u8, u32)>,
    /// The step's writes, memory and registers alike.
    step_writes: Vec<(u32, u8, u32)>,
    /// Translation-table reads (the walks).
    walks: u32,
    nor_writes: u32,
    step: u64,
}

impl TikuBus {
    fn new(image: &[u8], base: u32) -> Self {
        let mut nor = vec![0xFF; NOR.1 as usize];
        let at = base as usize;
        let n = image.len().min(nor.len().saturating_sub(at));
        nor[at..at + n].copy_from_slice(&image[..n]);
        Self {
            mem: [
                nor,
                vec![0; SDRAM.1 as usize],
                vec![0; WINDOWS.1 as usize],
                vec![0; IRAM.1 as usize],
            ],
            log: Vec::new(),
            step_reads: Vec::new(),
            step_writes: Vec::new(),
            walks: 0,
            nor_writes: 0,
            step: 0,
        }
    }

    /// The memory `pa` falls in: its index and offset.
    fn find(pa: u32) -> Option<(usize, usize)> {
        MEMORIES
            .iter()
            .position(|(b, s)| pa.wrapping_sub(*b) < *s)
            .map(|i| (i, (pa - MEMORIES[i].0) as usize))
    }

    fn read(&mut self, pa: u32, size: u8) -> u32 {
        let a = pa & !(u32::from(size) - 1);
        match Self::find(a) {
            Some((i, off)) => (0..usize::from(size)).fold(0, |v, k| v | (u32::from(self.mem[i][off + k]) << (8 * k))),
            None => {
                self.log.push(Access {
                    step: self.step,
                    write: false,
                    size,
                    addr: pa,
                    value: 0,
                });
                self.step_reads.push((pa, size, 0));
                0
            }
        }
    }

    fn write(&mut self, pa: u32, size: u8, value: u32) {
        let a = pa & !(u32::from(size) - 1);
        self.step_writes.push((pa, size, value));
        match Self::find(a) {
            Some((0, _)) => self.nor_writes += 1,
            Some((i, off)) => {
                for k in 0..usize::from(size) {
                    self.mem[i][off + k] = (value >> (8 * k)) as u8;
                }
            }
            None => self.log.push(Access {
                step: self.step,
                write: true,
                size,
                addr: pa,
                value,
            }),
        }
    }

    /// The halfword at `pa` (the MMU maps every megabyte onto itself: an instruction's address is its own), unlogged.
    fn half(&self, pa: u32) -> u32 {
        Self::find(pa).map_or(0, |(i, off)| {
            u32::from(u16::from_le_bytes([self.mem[i][off], self.mem[i][off + 1]]))
        })
    }

    fn word(&self, pa: u32) -> u32 {
        let (i, off) = Self::find(pa).unwrap();
        u32::from_le_bytes([
            self.mem[i][off],
            self.mem[i][off + 1],
            self.mem[i][off + 2],
            self.mem[i][off + 3],
        ])
    }
}

impl ArmBus for TikuBus {
    fn fetch_region(&mut self, pa: u32) -> Option<FetchRegion> {
        let (i, _) = Self::find(pa)?;
        let (base, size) = MEMORIES[i];
        Some(FetchRegion {
            base,
            mask: size - 1,
            id: i as u32,
            waits: WaitStates::ZERO,
        })
    }
    fn fetch32(&mut self, id: u32, off: u32) -> [u8; 4] {
        let m = &self.mem[id as usize];
        let a = off as usize;
        [m[a], m[a + 1], m[a + 2], m[a + 3]]
    }
    fn fetch16(&mut self, id: u32, off: u32) -> [u8; 2] {
        let m = &self.mem[id as usize];
        let a = off as usize;
        [m[a], m[a + 1]]
    }
    fn table_read(&mut self, pa: u32) -> Data {
        self.walks += 1;
        Data::ok(self.read(pa, 4))
    }
    fn read32(&mut self, pa: u32, _ctx: &Origin) -> Data {
        Data::ok(self.read(pa, 4))
    }
    fn read16(&mut self, pa: u32, _ctx: &Origin) -> Data {
        Data::ok(self.read(pa, 2))
    }
    fn read8(&mut self, pa: u32, _ctx: &Origin) -> Data {
        Data::ok(self.read(pa, 1))
    }
    fn write32(&mut self, pa: u32, value: u32, _ctx: &Origin) -> Ack {
        self.write(pa, 4, value);
        Ack::OK
    }
    fn write16(&mut self, pa: u32, value: u16, _ctx: &Origin) -> Ack {
        self.write(pa, 2, u32::from(value));
        Ack::OK
    }
    fn write8(&mut self, pa: u32, value: u8, _ctx: &Origin) -> Ack {
        self.write(pa, 1, u32::from(value));
        Ack::OK
    }
}

impl ngfxe_emu_core::StepCrossing for TikuBus {}

/// The reference set up as the test bus: the memories (the NOR's bytes), the register spaces, the core's registers.
fn reference_up(r: &mut Reference, bus: &TikuBus, cpu: &Arm<Ti925tLe, TikuBus>) -> Result<(), Failed> {
    for (i, (base, size)) in MEMORIES.iter().enumerate() {
        r.ask(&json!({"op": "map", "base": base, "size": size}))?;
        if i == 0 {
            for (k, chunk) in bus.mem[0].chunks(1 << 20).enumerate() {
                r.ask(&json!({"op": "write", "addr": base + (k as u32) * (1 << 20), "hex": ngfxe_digest::Hex(chunk).to_string()}))?;
            }
        }
    }
    for (base, size) in REGISTERS {
        r.ask(&json!({"op": "mmio", "base": base, "size": size}))?;
    }
    r.ask(&json!({"op": "regs", "r": cpu.regs().r.to_vec(), "cpsr": cpu.cpsr()}))?;
    Ok(())
}

fn boot(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let (plain, base) = decrypted(fw, &V05_50)?;
    c.ok("the image lies at the flash's base", base == 0)?;
    let mut bus = TikuBus::new(&plain, base);
    drop(plain);
    let mut cpu: Arm<Ti925tLe, TikuBus> = Arm::new();
    cpu.reset(ENTRY);
    c.ok(
        "the core at the entry as the boot stage leaves it",
        cpu.cpsr() == CPSR_AT_ENTRY && cpu.pc() == ENTRY,
    )?;
    let mut reference = Reference::start()?;
    match reference.as_mut() {
        Some(r) => reference_up(r, &bus, &cpu)?,
        None => say("NGFXE_ARM_REF is not set: the lockstep against the reference is SKIPPED"),
    }
    let mut mmu_on = None;
    let mut lockstep = 0u64;
    let mut pairs = 0u64;
    let mut n = 0u64;
    while n < STEPS {
        bus.step_reads.clear();
        bus.step_writes.clear();
        let pc = cpu.pc();
        // the reference runs a Thumb BL's two halves as one instruction (QEMU's Thumb-1 decoder takes the pair whole
        // within a page); the core runs two, as the ARM7 and ARM9 do
        let pair = cpu.is_thumb() && bus.half(pc) & 0xF800 == 0xF000 && bus.half(pc + 2) & 0xF800 == 0xF800;
        for _ in 0..if pair { 2 } else { 1 } {
            n += 1;
            bus.step = n;
            let r = cpu.step(&mut bus);
            if r != StepResult::Ran {
                return Err(fail(format!(
                    "step {n} at {pc:#010x}: {r:?} ({:?})",
                    cpu.counts().last_abort
                )));
            }
            if mmu_on.is_none() && cpu.mmu().enabled() {
                mmu_on = Some(n);
            }
        }
        pairs += u64::from(pair);
        if let Some(rf) = reference.as_mut() {
            let reads: Vec<[u32; 3]> = bus.step_reads.iter().map(|&(a, s, v)| [a, u32::from(s), v]).collect();
            let got = rf.ask(&json!({"op": "step", "reads": reads}))?;
            let regs: Vec<u32> = got["r"]
                .as_array()
                .unwrap()
                .iter()
                .map(|x| x.as_u64().unwrap() as u32)
                .collect();
            let cpsr = got["cpsr"].as_u64().unwrap() as u32;
            if regs != cpu.regs().r || cpsr != cpu.cpsr() {
                return Err(fail(format!(
                    "step {n} at {pc:#010x}: the core's r0-r15 {:08x?} CPSR {:#010x}, the reference's {regs:08x?} CPSR \
                     {cpsr:#010x}",
                    cpu.regs().r,
                    cpu.cpsr()
                )));
            }
            let theirs: Vec<(u32, u8, u32)> = got["writes"]
                .as_array()
                .unwrap()
                .iter()
                .map(|w| {
                    let w = w.as_array().unwrap();
                    (
                        w[0].as_u64().unwrap() as u32,
                        w[1].as_u64().unwrap() as u8,
                        w[2].as_u64().unwrap() as u32,
                    )
                })
                .collect();
            if theirs != bus.step_writes {
                return Err(fail(format!(
                    "step {n} at {pc:#010x}: the core wrote {:x?}, the reference {theirs:x?}",
                    bus.step_writes
                )));
            }
            lockstep += 1;
        }
    }
    if reference.is_some() {
        c.ok(
            &format!(
                "{n} instructions in step with the reference ({lockstep} of its steps, {pairs} of them a BL pair), \
                 the registers and every write after each"
            ),
            lockstep + pairs == n,
        )?;
    }
    let k = cpu.counts();
    c.ok(
        &format!("{n} instructions run: no abort, no undefined instruction, no SWI, no interrupt"),
        k.steps == n && k.pabt + k.dabt + k.undef + k.swi + k.irq + k.fiq == 0,
    )?;
    c.ok("nothing written to the NOR", bus.nor_writes == 0)?;
    // the early initialisation's register accesses in order
    let seq: Vec<(bool, u8, u32)> = bus.log.iter().map(|a| (a.write, a.size, a.addr)).collect();
    c.ok(
        &format!("the early initialisation's {} register accesses in order", EARLY.len()),
        seq.len() >= EARLY.len() && seq[..EARLY.len()] == *EARLY,
    )?;
    // the MMU
    c.ok(
        &format!("the MMU on after instruction {MMU_ON_AT}"),
        mmu_on == Some(MMU_ON_AT),
    )?;
    let before_mmu = bus.log.iter().filter(|a| a.step <= MMU_ON_AT).count();
    c.ok(
        &format!(
            "{} register accesses before the MMU, the early initialisation's and {TO_MMU} more",
            EARLY.len()
        ),
        before_mmu == EARLY.len() + TO_MMU,
    )?;
    let m = cpu.mmu();
    c.ok("the table at the SDRAM's base", m.ttb() == SDRAM.0)?;
    c.ok("every domain a client", m.dacr() == 0x5555_5555)?;
    let c1 = ngfxe_cpu_arm::cp::Ti925tCp15::control(cpu.cp15());
    // M, A, the D-cache, the write buffer, ROM protection, the I-cache (and bits 6:4, which read as one)
    c.ok(
        "the control register: MMU, alignment, caches, write buffer, ROM protection",
        c1 == 0x0000_127F,
    )?;
    // the table: ten ranges of sections, each megabyte onto itself
    let mut ranges: Vec<(u32, u32, u32)> = Vec::new();
    let mut entries = 0;
    for mb in 0..4096u32 {
        let e = bus.word(SDRAM.0 + 4 * mb);
        if e == 0 {
            continue;
        }
        entries += 1;
        c.ok(
            &format!("megabyte {mb:#05x}: a section onto itself, domain 0"),
            e & 3 == 0b10 && e >> 20 == mb && (e >> 5) & 0xF == 0,
        )?;
        let attrs = e & 0xFFF;
        match ranges.last_mut() {
            Some((_, end, a)) if *end == mb && *a == attrs => *end = mb + 1,
            _ => ranges.push((mb, mb + 1, attrs)),
        }
    }
    c.ok(&format!("{entries} sections"), entries == 97)?;
    // (first megabyte, end, AP, C, B): the code cached and read-only (AP 00 under ROM protection), the NOR's tail,
    // the NAND's window, the memory controller and the registers uncached, the SDRAM cached and buffered but its
    // middle 2 MiB, the on-chip RAM cached
    let want: [(u32, u32, u32, u32, u32); 10] = [
        (0x000, 0x00B, 0, 1, 0),
        (0x00B, 0x010, 3, 0, 0),
        (0x020, 0x028, 3, 0, 0),
        (0x080, 0x081, 3, 0, 0),
        (0x0A0, 0x0A4, 3, 1, 1),
        (0x0A4, 0x0A6, 3, 0, 0),
        (0x0A6, 0x0A8, 3, 1, 1),
        (0x0C0, 0x0C1, 3, 0, 0),
        (0x0C1, 0x0C2, 3, 1, 0),
        (0x0C2, 0x100, 3, 0, 0),
    ];
    let got: Vec<(u32, u32, u32, u32, u32)> = ranges
        .iter()
        .map(|&(s, e, a)| (s, e, (a >> 10) & 3, (a >> 3) & 1, (a >> 2) & 1))
        .collect();
    c.ok("the table's ten ranges and their attributes", got == want)?;
    c.ok(&format!("the table walked ({} walks)", bus.walks), bus.walks > 0)?;
    c.ok("no second-level entry met", m.second_level() == 0)?;
    let resets = bus
        .log
        .iter()
        .filter(|a| a.step > MMU_ON_AT && !a.write && a.addr == CTSI_SLEEP)
        .count();
    c.ok("after the MMU, CTSI's reset cause read four times", resets == 4)?;
    say(&format!(
        "05.50 from reset: {n} instructions, the MMU on after {MMU_ON_AT}, {} register accesses, {} table walks; \
         the reference: {}",
        bus.log.len(),
        bus.walks,
        if reference.is_some() {
            format!("{lockstep} steps in step ({pairs} BL pairs)")
        } else {
            "skipped".to_owned()
        }
    ));
    Ok(())
}

fn main() {
    trial::run(vec![trial::root_trial(
        "tiku: the 6230's 05.50 MCU from reset to its MMU on, on the architecture core (the early initialisation, the MMU)",
        Root::Firmwares,
        &[ZIP],
        boot,
    )]);
}
