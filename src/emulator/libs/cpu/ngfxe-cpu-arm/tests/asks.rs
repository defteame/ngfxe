// SPDX-License-Identifier: MPL-2.0

//! What a translated run asks of the TI925T's memory model ([`Arm::waits_in_run`]), and the translation a data access
//! keeps for the next one (`PageMmu`), while everything they stand on changes: random asks, a line's and a page's ends
//! among them, over random translation tables, with table entries, domains, the control register, the process id, the
//! table base, the privilege, the TLB and the caches changing between two of them.
//!
//! Two cores go side by side. The second keeps no translation from one access to the next
//! ([`PageMmu::keep_none`](ngfxe_cpu_arm::PageMmu::keep_none)), and is asked for one word at a time.

use ngfxe_cpu_arm::arch::SECTION;
use ngfxe_cpu_arm::mmu::{Access, Fault};
use ngfxe_cpu_arm::{Ack, Arm, ArmBus, Caches, Cost, CpReg, Data, FetchRegion, Mmu, Outside, Ti925tPagesLe, Use, mode};
use ngfxe_emu_core::{Origin, StepCrossing};
use ngfxe_emu_state::{load, save};

/// How many runs, each of its own tables and changes.
const SEEDS: u64 = 40;
/// The tables' memory; everything above it refuses.
const RAM: u32 = 0x2_0000;
/// Two first-level tables, four coarse tables and two fine ones.
const FIRST: [u32; 2] = [0x4000, 0x8000];
const COARSE: u32 = 0xC000;
const FINE: u32 = 0x1_0000;

/// The tables, and a memory whose open row is its state.
#[derive(Clone, PartialEq, Eq, Debug)]
struct Tables {
    ram: Vec<u32>,
    row: u32,
    reads: u64,
}

impl StepCrossing for Tables {}

impl ArmBus for Tables {
    fn outside(&mut self, pa: u32, access: Outside) -> Cost {
        let opens = if core::mem::replace(&mut self.row, pa >> 11) == pa >> 11 {
            0
        } else {
            61
        };
        let takes = match access {
            Outside::Line => 220,
            Outside::Read => 124,
            Outside::Write => 74,
            Outside::Table => 148,
        };
        Cost { opens, takes }
    }
    fn read32(&mut self, pa: u32, _: &Origin) -> Data {
        self.reads += 1;
        match self.ram.get(pa as usize / 4) {
            Some(v) => Data::ok(*v),
            None => Data::aborted(0),
        }
    }
    fn fetch_region(&mut self, _: u32) -> Option<FetchRegion> {
        None
    }
    fn fetch32(&mut self, _: u32, _: u32) -> [u8; 4] {
        [0; 4]
    }
    fn fetch16(&mut self, _: u32, _: u32) -> [u8; 2] {
        [0; 2]
    }
    fn read16(&mut self, _: u32, _: &Origin) -> Data {
        Data::aborted(0)
    }
    fn read8(&mut self, _: u32, _: &Origin) -> Data {
        Data::aborted(0)
    }
    fn write32(&mut self, _: u32, _: u32, _: &Origin) -> Ack {
        Ack::ABORT
    }
    fn write16(&mut self, _: u32, _: u16, _: &Origin) -> Ack {
        Ack::ABORT
    }
    fn write8(&mut self, _: u32, _: u8, _: &Origin) -> Ack {
        Ack::ABORT
    }
}

type Core = Arm<Ti925tPagesLe, Tables>;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 16
    }
    fn below(&mut self, n: u32) -> u32 {
        (self.next() % u64::from(n)) as u32
    }
    fn one_in(&mut self, n: u32) -> bool {
        self.below(n) == 0
    }
    fn pick<T: Copy, const N: usize>(&mut self, of: [T; N]) -> T {
        of[self.below(N as u32) as usize]
    }
}

/// A megabyte that has entries: four from 0, and the same ones under the process id 1.
fn megabyte(r: &mut Rng) -> u32 {
    r.below(4) + r.pick([0, 0, 32])
}

/// A first-level entry: a section, a table, seldom a fault or a table that is not there.
fn first(r: &mut Rng) -> u32 {
    let domain = r.below(4) << 5;
    match r.below(12) {
        0 => 0,
        1 => (RAM + 0x400) | domain | 0b01,
        2..=5 => r.below(8) << 20 | r.below(4) << 10 | domain | r.below(4) << 2 | 0b10,
        6..=9 => (COARSE + 0x400 * r.below(4)) | domain | 0b01,
        _ => (FINE + 0x1000 * r.below(2)) | domain | 0b11,
    }
}

/// A second-level entry: a large, a small or a tiny page, its quarters' access bits mostly alike.
fn second(r: &mut Rng) -> u32 {
    let one = r.below(4) * 0x55;
    let bits = if r.one_in(3) { r.below(256) } else { one } << 4 | r.below(4) << 2;
    let pa = r.below(64) << 14 | r.below(16) << 10;
    match r.below(10) {
        0 => 0,
        1..=3 => (pa & !0xFFFF) | bits | 0b01,
        4..=8 => (pa & !0xFFF) | bits | 0b10,
        _ => pa | (bits & 0x3F) | 0b11,
    }
}

/// Changes one entry of the tables, a large page's sixteen as one mostly.
fn entry(r: &mut Rng, ram: &mut [u32]) {
    if r.one_in(3) {
        ram[((r.pick(FIRST) >> 2) + megabyte(r)) as usize] = first(r);
        return;
    }
    let e = second(r);
    let (table, most) = if r.one_in(3) {
        (FINE + 0x1000 * r.below(2), 1024)
    } else {
        (COARSE + 0x400 * r.below(4), 256)
    };
    let near = if r.one_in(2) { 32 } else { most };
    let i = r.below(near);
    let n = if e & 3 == 1 && !r.one_in(8) { most / 16 } else { 1 };
    for k in 0..n {
        ram[((table >> 2) + (i & !(n - 1)) + k) as usize] = e;
    }
}

/// An address: few pages, mostly near an end of a line, of a KiB or of a page.
fn address(r: &mut Rng, last: u32) -> u32 {
    if r.one_in(2) {
        // the same KiB as the last one's
        return (last & !0x3FF) | (r.below(256) * 4);
    }
    let page = r.pick([0, 1, 2, 15, 16, 255]) << 12 | r.below(4) << 10;
    let off = r.pick([0, 4, 12, 0x3F0, 0x3F4, 0x3F8, 0x3FC]);
    let mb = if r.one_in(8) { megabyte(r) } else { r.below(4) };
    mb << 20 | page | off
}

/// Asks `cpu` one word at a time, with nothing kept.
fn asked_plainly(cpu: &mut Core, bus: &mut Tables, what: Use, va: u32, words: u32, now: u64) -> u32 {
    let mut wait = 0;
    for k in 0..words {
        cpu.mmu_mut().keep_none();
        wait += cpu.waits_in_run(bus, what, va.wrapping_add(4 * k), 1, now + u64::from(wait));
    }
    wait
}

/// The two cores with their memories.
struct Pair {
    cpus: [Box<Core>; 2],
    buses: [Tables; 2],
}

impl Pair {
    fn new(r: &mut Rng) -> Pair {
        let mut bus = Tables {
            ram: vec![0; RAM as usize / 4],
            row: u32::MAX,
            reads: 0,
        };
        for table in FIRST {
            for mb in (0..4).chain(32..36) {
                bus.ram[((table >> 2) + mb) as usize] = first(r);
            }
        }
        for w in &mut bus.ram[COARSE as usize / 4..] {
            *w = second(r);
        }
        let mut pair = Pair {
            cpus: [(); 2].map(|()| Box::default()),
            buses: [bus.clone(), bus],
        };
        pair.each(|cpu, _| {
            cpu.set_cpsr(mode::SYSTEM);
            cpu.mmu_mut().set_ttb(FIRST[0]);
            cpu.mmu_mut().set_dacr(0b01_11_01_01);
        });
        pair.control(0x100D);
        pair
    }

    fn each(&mut self, mut f: impl FnMut(&mut Core, &mut Tables)) {
        for (cpu, bus) in self.cpus.iter_mut().zip(&mut self.buses) {
            f(cpu, bus);
        }
    }

    /// Writes c1, to the MMU and to the caches.
    fn control(&mut self, v: u32) {
        self.each(|cpu, bus| {
            cpu.mmu_mut().set_control(v);
            cpu.order_in_run(bus, CpReg::p15(0, 1, 0, 0), v, 0);
        });
    }

    /// Something an ask stands on changes.
    fn change(&mut self, r: &mut Rng) {
        let tlb = |crm, opc2| CpReg::p15(0, 8, crm, opc2);
        match r.below(16) {
            0..=4 => {
                // a table's entry, with its invalidation or without
                let mut ram = self.buses[0].ram.clone();
                (0..=r.below(3)).for_each(|_| entry(r, &mut ram));
                self.each(|_, bus| bus.ram.clone_from(&ram));
                if r.one_in(2) {
                    let va = address(r, 0);
                    self.each(|cpu, bus| {
                        cpu.mmu_mut().invalidate(va);
                        cpu.order_in_run(bus, tlb(6, 1), va, 0);
                    });
                }
            }
            5 | 6 => {
                let d = r.next() as u32 & 0xFF | if r.one_in(2) { 0x55 } else { 0 };
                self.each(|cpu, _| cpu.mmu_mut().set_dacr(d));
            }
            7 => {
                // M, A, C, W, S, R and I, mostly on where the caches need them
                let off = 1 << r.pick([0, 1, 1, 2, 3, 8, 9, 12]);
                self.control(0x100D ^ off);
            }
            8 => self.control(0x100D),
            9 => {
                let pid = r.below(2) << 25;
                self.each(|cpu, _| cpu.mmu_mut().set_fcse(pid));
            }
            10 => {
                let at = r.pick(FIRST);
                self.each(|cpu, _| cpu.mmu_mut().set_ttb(at));
            }
            11 => self.each(|cpu, bus| {
                cpu.mmu_mut().flush();
                cpu.order_in_run(bus, tlb(7, 0), 0, 0);
            }),
            12 | 13 => {
                let m = r.pick([mode::USER, mode::USER, mode::SYSTEM, mode::SUPERVISOR]);
                self.each(|cpu, _| cpu.set_cpsr(m));
            }
            14 => {
                let (crm, opc2) = r.pick([(7, 0), (5, 1), (6, 0), (6, 1), (10, 0), (10, 1), (10, 4), (14, 1)]);
                let va = address(r, 0);
                self.each(|cpu, bus| {
                    cpu.order_in_run(bus, CpReg::p15(0, 7, crm, opc2), va, 0);
                });
            }
            _ => self.each(|cpu, _| {
                // the TLB is not saved: a loaded core walks again
                let state = save(SECTION.name, cpu).expect("a core saves");
                *cpu = Core::default();
                load(SECTION.name, cpu, &state).expect("and loads");
            }),
        }
    }
}

/// One access checked with everything it leaves: its answer, the page's bits, and what an abort of it records.
fn answers(cpu: &mut Core, bus: &mut Tables, va: u32, acc: Access) -> (Result<u32, Fault>, [bool; 2], u32, u32) {
    let m = cpu.mmu_mut();
    let r = m.data(bus, va, acc);
    let bits = m.page_bits();
    if r.is_ok() {
        m.record(
            Fault {
                status: Fault::EXTERNAL_SECTION,
                domain: 0,
            },
            va,
        );
    }
    (r, [bits.cacheable, bits.bufferable], m.fsr(), m.far())
}

fn go(seed: u64, rounds: u32) -> [u32; 4] {
    let r = &mut Rng(seed);
    let mut p = Pair::new(r);
    // the same words ready, kept up to date by what changed
    let mut ready = vec![u32::MAX; p.cpus[0].caches().ready_words().len()];
    let (mut last, mut now) = ([0; 2], 0);
    let mut met = [0; 4];
    for k in 0..rounds {
        if r.one_in(6) {
            p.change(r);
        }
        let write = r.one_in(2);
        let va = address(r, last[usize::from(write)]);
        met[0] += u32::from(va >> 10 == last[usize::from(write)] >> 10);
        last[usize::from(write)] = va;
        let what = format!("seed {seed:#x} round {k}: {va:#x}, a write {write}");
        let [a, b] = &mut p.cpus;
        let [ba, bb] = &mut p.buses;
        if r.one_in(4) {
            let size = r.pick([1, 2, 4]);
            let va = va + r.below(4);
            let privileged = r.one_in(2);
            let acc = Access {
                write,
                privileged,
                size,
            };
            b.mmu_mut().keep_none();
            let (x, y) = (answers(a, ba, va, acc), answers(b, bb, va, acc));
            assert_eq!(x, y, "{what} of {size} bytes, privileged {privileged}");
            b.mmu_mut().keep_none();
            let (from, to) = (
                a.mmu_mut().fetch(ba, va, privileged),
                b.mmu_mut().fetch(bb, va, privileged),
            );
            assert_eq!(from, to, "{what}: fetched from, privileged {privileged}");
            met[1] += u32::from(x.0.is_ok());
            met[2] += u32::from(x.0.is_err());
            continue;
        }
        let kind = if r.one_in(8) {
            Use::Fetch
        } else if write {
            Use::Store
        } else {
            Use::Load
        };
        let (va, words) = match kind {
            Use::Fetch => (va, 1),
            _ if r.one_in(2) => (va + r.below(4), 1),
            _ => (va, 1 + r.below(16)),
        };
        let wait = a.waits_in_run(ba, kind, va, words, now);
        assert_eq!(
            wait,
            asked_plainly(b, bb, kind, va, words, now),
            "{what}, {words} words"
        );
        a.ready_changes(&mut |at, word| ready[at] = word);
        assert_eq!(ready, a.caches().ready_words(), "{what}: the words told");
        assert!(
            a.memory() == b.memory() && ba == bb,
            "{what}, {words} words: what the memory holds"
        );
        assert_eq!(a.caches().ready_words(), b.caches().ready_words(), "{what}");
        assert_eq!(a.mmu().counts(), b.mmu().counts(), "{what}: the walks");
        met[3] += u32::from(wait != 0);
        now += u64::from(wait) + u64::from(r.below(400));
    }
    let [a, b] = &mut p.cpus;
    assert_eq!(
        save(SECTION.name, &mut **a).expect("saved"),
        save(SECTION.name, &mut **b).expect("saved")
    );
    met
}

#[test]
fn asks_answer_as_if_nothing_were_kept() {
    let mut met = [0; 4];
    for seed in 1..=SEEDS {
        for (m, n) in met.iter_mut().zip(go(0x7710_A5C5 ^ seed << 32, 4_000)) {
            *m += n;
        }
    }
    // asks in the last KiB, accesses checked, those refused, asks that waited
    assert!(met.iter().all(|n| *n > 5_000), "{met:?}");
}
