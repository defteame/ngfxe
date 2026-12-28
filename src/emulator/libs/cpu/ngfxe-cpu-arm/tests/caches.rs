// SPDX-License-Identifier: MPL-2.0

//! The TI925T's caches and write buffer in the architecture core's time, held to a retail RA-2's: loops that chase a
//! ring of words, fill and copy, with the memory's costs as that phone's 75 MHz SDRAM gives them to its 150 MHz core.

use ngfxe_cpu_arm::arch::{SECTION, UNITS};
use ngfxe_cpu_arm::{Ack, Arm, ArmBus, Cost, Data, FetchRegion, Outside, Ti925tPagesLe, WaitStates, mode};
use ngfxe_emu_core::{Origin, StepCrossing};
use ngfxe_emu_state::{load, save};

/// 1 MiB of little-endian RAM at 0, behind the caches.
struct Ram {
    ram: Vec<u8>,
}

const RAM: u32 = 0x10_0000;
/// The eighths of a cycle a line's load, a word read, a word written and a translation table's word take outside.
const LINE: u32 = 420;
const READ: u32 = 324;
const WRITE: u32 = 74;
const TABLE: u32 = 448;

impl Ram {
    fn w32(&mut self, a: u32, v: u32) {
        self.ram[a as usize..a as usize + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn arm(&mut self, at: u32, words: &[u32]) {
        for (i, w) in words.iter().enumerate() {
            self.w32(at + 4 * i as u32, *w);
        }
    }
}

impl StepCrossing for Ram {}

impl ArmBus for Ram {
    fn fetch_region(&mut self, pa: u32) -> Option<FetchRegion> {
        (pa < RAM).then_some(FetchRegion {
            base: 0,
            mask: RAM - 1,
            id: 0,
            waits: WaitStates::ZERO,
        })
    }
    fn fetch32(&mut self, _: u32, off: u32) -> [u8; 4] {
        let a = off as usize;
        [self.ram[a], self.ram[a + 1], self.ram[a + 2], self.ram[a + 3]]
    }
    fn fetch16(&mut self, _: u32, off: u32) -> [u8; 2] {
        let a = off as usize;
        [self.ram[a], self.ram[a + 1]]
    }
    fn outside(&mut self, _: u32, access: Outside) -> Cost {
        let takes = match access {
            Outside::Line => LINE,
            Outside::Read => READ,
            Outside::Write => WRITE,
            Outside::Table => TABLE,
        };
        Cost { opens: 0, takes }
    }
    fn read32(&mut self, pa: u32, _: &Origin) -> Data {
        Data::ok(u32::from_le_bytes(self.fetch32(0, pa & !3)))
    }
    fn read16(&mut self, pa: u32, _: &Origin) -> Data {
        Data::ok(u32::from(u16::from_le_bytes(self.fetch16(0, pa & !1))))
    }
    fn read8(&mut self, pa: u32, _: &Origin) -> Data {
        Data::ok(u32::from(self.ram[pa as usize]))
    }
    fn write32(&mut self, pa: u32, v: u32, _: &Origin) -> Ack {
        self.w32(pa & !3, v);
        Ack::OK
    }
    fn write16(&mut self, pa: u32, v: u16, _: &Origin) -> Ack {
        let a = (pa & !1) as usize;
        self.ram[a..a + 2].copy_from_slice(&v.to_le_bytes());
        Ack::OK
    }
    fn write8(&mut self, pa: u32, v: u8, _: &Origin) -> Ack {
        self.ram[pa as usize] = v;
        Ack::OK
    }
}

type Core = Arm<Ti925tPagesLe, Ram>;

const TTB: u32 = 0x4000;
const AT: u32 = 0x1000;
/// The data's virtual megabyte, mapped onto the RAM: cacheable and bufferable.
const COPY_BACK: u32 = 0x10_0000;
/// The same RAM as a bufferable megabyte that is not cacheable.
const BUFFERED: u32 = 0x20_0000;
/// The same as one that is neither.
const PLAIN: u32 = 0x30_0000;

/// A core at [`AT`] with its MMU, its caches and its write buffer on: the RAM at 0 cacheable, and at the three places
/// above.
fn machine() -> (Core, Ram) {
    let mut bus = Ram {
        ram: vec![0; RAM as usize],
    };
    let section = |cb: u32| (3 << 10) | (cb << 2) | 0b10;
    for (mb, cb) in [(0, 0b11), (1, 0b11), (2, 0b01), (3, 0b00)] {
        bus.w32(TTB + 4 * mb, section(cb));
    }
    let mut cpu = Core::new();
    cpu.reset(AT - 4);
    cpu.set_cpsr(mode::SYSTEM);
    cpu.mmu_mut().set_ttb(TTB);
    cpu.mmu_mut().set_dacr(1);
    // MCR p15, 0, r0, c1, c0, 0 with M, C, W and I; a branch to itself, which drops what the pipeline fetched before
    bus.arm(AT - 4, &[0xEE01_0F10, 0xEAFF_FFFE]);
    cpu.set_gpr(0, 1 | 1 << 2 | 1 << 3 | 1 << 12);
    cpu.run_step(&mut bus);
    cpu.run_step(&mut bus);
    assert_eq!(cpu.pc(), AT);
    (cpu, bus)
}

/// Runs a loop `turns` times, r2 its count, from [`AT`] until the instruction after its four: the cycles a turn took.
fn turns(cpu: &mut Core, bus: &mut Ram, turns: u32) -> f64 {
    cpu.set_gpr(2, turns);
    cpu.set_gpr(15, AT);
    let before = cpu.count();
    while cpu.gpr(2) != 0 {
        cpu.run_step(bus);
    }
    // the last branch
    cpu.run_step(bus);
    (cpu.count() - before) as f64 / f64::from(UNITS) / f64::from(turns)
}

/// `LDR r0, [r1, r0, LSL #2]`, `SUBS r2, r2, #1`, `BNE` back.
const CHASE: [u32; 3] = [0xE791_0100, 0xE252_2001, 0x1AFF_FFFC];

/// The cycles a load takes in a ring of `words` words, one in `stride` of them on it, in an order of no pattern.
fn chase(words: u32, stride: u32) -> f64 {
    let (mut cpu, mut bus) = machine();
    bus.arm(AT, &CHASE);
    let base = 0x4_0000;
    let n = words / stride;
    // Sattolo's shuffle: one ring through every place
    let mut ring: Vec<u32> = (0..n).collect();
    let mut seed = 1u32;
    for i in (1..n as usize).rev() {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        ring.swap(i, (seed >> 16) as usize % i);
    }
    for (i, next) in ring.iter().enumerate() {
        bus.w32(base + 4 * stride * i as u32, next * stride);
    }
    cpu.set_gpr(0, 0);
    cpu.set_gpr(1, COPY_BACK + base);
    turns(&mut cpu, &mut bus, 2 * n);
    turns(&mut cpu, &mut bus, (2 * n).max(4096))
}

/// Within `percent` of the phone's.
fn near(ours: f64, phone: f64, percent: f64, what: &str) {
    assert!(
        (ours - phone).abs() <= phone * percent / 100.0,
        "{what}: {ours:.2} cycles, a phone {phone:.2}"
    );
}

/// The phone's cycles a load, from the ticks its nine rings took \[C:hw\]. The rings that fit the data cache, or two
/// lines of one set, hit; the larger ones miss as often as its size, its two ways and its line make them.
#[test]
fn a_ring_takes_a_phone_s_time() {
    for (what, words, stride, phone) in [
        ("4 KiB", 1024, 1, 5.03),
        ("8 KiB", 2048, 1, 5.3),
        ("12 KiB", 3072, 1, 25.7),
        ("16 KiB", 4096, 1, 35.8),
        ("64 KiB", 16_384, 1, 52.5),
        ("16 lines of one set", 16_384, 1024, 57.6),
        ("two lines of one set", 4096, 2048, 5.03),
        ("three lines of one set", 3072, 1024, 57.6),
    ] {
        near(chase(words, stride), phone, 6.0, what);
    }
}

/// The cycles a load takes over 256 KiB of 4 KiB pages more than over the same memory in one section, in batches of
/// `batch` with a word of each of five other pages read between them: a ring of one word a page, or one through every
/// word (`stride` 1).
fn walks(stride: u32, batch: u32) -> f64 {
    const TABLE_AT: u32 = 0x8000;
    const DATA: u32 = 0x4_0000;
    const PAGES: u32 = 0x40_0000;
    const OTHERS_AT: u32 = 0x2000;
    let run = |base: u32| {
        let (mut cpu, mut bus) = machine();
        bus.arm(AT, &CHASE);
        // five times LDR r5, [r3], r4
        bus.arm(OTHERS_AT, &[0xE693_5004; 5]);
        bus.w32(TTB + 4 * (PAGES >> 20), TABLE_AT | 0b01);
        for page in 0..69 {
            bus.w32(TABLE_AT + 4 * page, (DATA + (page << 12)) | 0xFFE);
        }
        let n = 0x1_0000 / stride;
        let mut ring: Vec<u32> = (0..n).collect();
        let mut seed = 0x1357_9BDFu32;
        for i in (1..n as usize).rev() {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            ring.swap(i, seed as usize % i);
        }
        for (i, next) in ring.iter().enumerate() {
            bus.w32(DATA + 4 * stride * i as u32, next * stride);
        }
        cpu.set_gpr(0, 0);
        cpu.set_gpr(1, base);
        cpu.set_gpr(4, 0x1000);
        let mut sum = 0.0;
        for k in 0..80 {
            cpu.set_gpr(3, base + 0x4_0000);
            cpu.set_gpr(15, OTHERS_AT);
            for _ in 0..5 {
                cpu.run_step(&mut bus);
            }
            let one = turns(&mut cpu, &mut bus, batch);
            if k >= 40 {
                sum += one / 40.0;
            }
        }
        sum
    };
    run(PAGES) - run(COPY_BACK + DATA)
}

/// The phone's loads over 64 pages, where its data TLB of 64 entries does not hold them all: 14.0 cycles more a load in a
/// ring of one word a page, 7.0 in one of every word \[C:hw\].
#[test]
fn a_ring_over_more_pages_than_the_tlb_holds_walks_as_a_phone_does() {
    near(walks(1024, 512), 14.0, 5.0, "one word a page");
    near(walks(1, 1024), 7.0, 12.0, "every word");
}

/// Words written one after the other: the buffer takes seventeen at once, then they go at the memory's pace, 65.3 MB/s
/// on the phone, 9.2 cycles a word \[C:hw\].
#[test]
fn a_fill_goes_at_the_memory_s_pace_once_the_buffer_is_full() {
    let (mut cpu, mut bus) = machine();
    // STR r3, [r0], #4; SUBS; BNE
    bus.arm(AT, &[0xE480_3004, 0xE252_2001, 0x1AFF_FFFC]);
    cpu.set_gpr(0, BUFFERED + 0x8_0000);
    turns(&mut cpu, &mut bus, 1);
    let free = turns(&mut cpu, &mut bus, 16);
    assert!(free <= 6.0, "the first ones cost nothing: {free:.2} cycles a word");
    turns(&mut cpu, &mut bus, 100);
    near(turns(&mut cpu, &mut bus, 1000), 9.2, 3.0, "a fill");
    // neither bufferable nor cacheable: each write is waited for, its loop's cycles beside it
    cpu.set_gpr(0, PLAIN + 0x8_0000);
    let waited = turns(&mut cpu, &mut bus, 100);
    assert!(waited > 9.25 + 3.0, "{waited:.2} cycles a word");
}

/// A copy by lines: a line's load and four words' writes, 25.6 MB/s on the phone \[C:hw\].
#[test]
fn a_copy_takes_a_phone_s_time() {
    let (mut cpu, mut bus) = machine();
    // LDMIA r0!, {r4-r7}; STMIA r1!, {r4-r7}; SUBS; BNE
    bus.arm(AT, &[0xE8B0_00F0, 0xE8A1_00F0, 0xE252_2001, 0x1AFF_FFFB]);
    cpu.set_gpr(0, COPY_BACK + 0x4_0000);
    cpu.set_gpr(1, BUFFERED + 0x8_0000);
    turns(&mut cpu, &mut bus, 64);
    near(turns(&mut cpu, &mut bus, 4096), 93.75, 6.0, "a copy");
}

/// Code of more lines than the instruction cache holds waits at every line; a loop in one line does not.
#[test]
fn code_waits_for_its_lines() {
    let (mut cpu, mut bus) = machine();
    let nop = 0xE1A0_0000;
    // 32 KiB of them at 0x4_0000, then a branch back
    let (at, bytes) = (0x4_0000, 0x8000);
    bus.arm(at, &vec![nop; bytes as usize / 4 - 1]);
    let back = (0u32.wrapping_sub(bytes - 4 + 8) >> 2) & 0xFF_FFFF;
    bus.arm(at + bytes - 4, &[0xEA00_0000 | back]);
    cpu.set_gpr(15, at);
    for _ in 0..bytes / 4 {
        cpu.run_step(&mut bus);
    }
    assert_eq!(cpu.pc(), at);
    let before = cpu.count();
    for _ in 0..bytes / 4 {
        cpu.run_step(&mut bus);
    }
    let own = u64::from(UNITS) * u64::from(bytes / 4 + 2);
    assert_eq!(cpu.count() - before, own + u64::from(LINE) * u64::from(bytes / 16));
}

/// A core saved right after its MMU came on, or while the buffer holds writes, and loaded into a new one, goes on in the
/// same time.
#[test]
fn a_saved_core_keeps_its_time() {
    for steps in [0, 1, 3003] {
        let (mut cpu, mut bus) = machine();
        bus.arm(AT, &[0xE8B0_00F0, 0xE8A1_00F0, 0xE252_2001, 0x1AFF_FFFB]);
        cpu.set_gpr(0, COPY_BACK + 0x4_0000);
        cpu.set_gpr(1, COPY_BACK + 0x8_0000);
        cpu.set_gpr(2, 10_000);
        for _ in 0..steps {
            cpu.run_step(&mut bus);
        }
        let state = save(SECTION.name, &mut cpu).unwrap();
        let mut other = Core::new();
        load(SECTION.name, &mut other, &state).unwrap();
        assert_eq!(other.caches(), cpu.caches());
        let mut bus2 = Ram { ram: bus.ram.clone() };
        for _ in 0..5000 {
            cpu.run_step(&mut bus);
            other.run_step(&mut bus2);
        }
        assert_eq!((other.count(), other.regs()), (cpu.count(), cpu.regs()), "{steps}");
        assert_eq!(
            save(SECTION.name, &mut other).unwrap(),
            save(SECTION.name, &mut cpu).unwrap(),
            "{steps}"
        );
    }
}
