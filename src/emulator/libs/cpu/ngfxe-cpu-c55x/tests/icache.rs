// SPDX-License-Identifier: MPL-2.0

//! The Lead3's instruction cache, for time only (`ngfxe_cpu_c55x::icache`). With CAEN set, a bundle from memory the
//! bus calls cacheable costs its lines' misses (a fill of the block, the half or the line the burst configuration
//! says, at the bus's fill cost, and one cycle more) and nothing on a hit. With CAEN clear, or on memory the bus does
//! not call cacheable, every fetch waits as the waits' model has it. CAFRZ serves misses without keeping them. CACLR
//! (the firmware's `BSET` in `init`) empties the cache and completes at once; the clear's duration is not modelled.
//! The manuals' machine has no cache. Registers, flow and values are those of the core without the cache: only the
//! cycles move.

mod support;

use ngfxe_cpu_c55x::icache::MISS_RETURN_CYCLES;
use ngfxe_cpu_c55x::{BareBus, BusFault, C55xBus, Config, Lead3, Mode, Step};
use ngfxe_emu_core::Origin;
use support::{Asm, CODE, PORT16, core_with};

const NOP: &str = "0010000E";
const BSET_ST3: &str = "0100011E kkkk0111";
const MOV_K8_SMEM: &str = "11100110 MMMMMMMM KKKKKKKK";
const RPTBLOCAL: &str = "0100101E 1lllllll";
const MOV_BRC0: &str = "0001011E kkkkkkkk kkkk1001";

/// The cacheable memory: `core_with`'s second RAM, from program byte `0x800000`.
const SLOW: u32 = 0x80_0000;
/// Master ticks an uncached 16-bit fetch there waits: two cycles at the default rate (18 ticks a cycle).
const PER_HALF: u64 = 36;
/// A fill's first 16-bit word, and each further one (a burst): a block of eight words is 36 + 7 × 18 = 162 ticks, 9
/// cycles.
const FIRST: u64 = 36;
const NEXT: u64 = 18;

/// A bus whose memory from [`SLOW`] up is cacheable, fetched uncached at [`PER_HALF`] a 16-bit word and filled at
/// [`FIRST`] + [`NEXT`] a further word; its burst configuration the last word written to port `0x0801` (the firmware's
/// port), the fills recorded.
struct Cached {
    inner: BareBus,
    burst: u16,
    fills: Vec<(u32, u32)>,
}

impl C55xBus for Cached {
    fn fetch(&mut self, addr: u32, buf: &mut [u8]) -> usize {
        self.inner.fetch(addr, buf)
    }
    fn read(&mut self, word: u32, at: Origin) -> Result<u16, BusFault> {
        self.inner.read(word, at)
    }
    fn write(&mut self, word: u32, value: u16, at: Origin) -> Result<(), BusFault> {
        self.inner.write(word, value, at)
    }
    fn io_read(&mut self, port: u16, at: Origin) -> Result<u16, BusFault> {
        self.inner.io_read(port, at)
    }
    fn io_write(&mut self, port: u16, value: u16, at: Origin) -> Result<(), BusFault> {
        if port == 0x0801 {
            self.burst = value;
        }
        self.inner.io_write(port, value, at)
    }
    fn fetch_wait(&mut self, addr: u32, len: u32) -> u64 {
        if addr >= SLOW {
            PER_HALF * u64::from(len.div_ceil(2))
        } else {
            0
        }
    }
    fn cacheable(&mut self, addr: u32) -> bool {
        addr >= SLOW
    }
    fn cache_burst(&mut self) -> u8 {
        (self.burst & 3) as u8
    }
    fn fill_wait(&mut self, addr: u32, bytes: u32) -> u64 {
        self.fills.push((addr, bytes));
        FIRST + NEXT * (u64::from(bytes / 2) - 1)
    }
}

impl ngfxe_emu_core::StepCrossing for Cached {}

/// `code` at `at` with the firmware's burst configuration `burst`, on a core of `cfg`: the cached bus and the plain
/// one.
fn cores(cfg: Config, code: &[u8], at: u32, burst: u16) -> ((Lead3<Cached>, Cached), (Lead3<BareBus>, BareBus)) {
    let (_, mut bare) = core_with(cfg, &[]);
    bare.load(at, code);
    let cached = Cached {
        inner: bare.clone(),
        burst,
        fills: Vec::new(),
    };
    let mut a: Lead3<Cached> = Lead3::new(cfg);
    a.force_pc(at);
    let mut b: Lead3<BareBus> = Lead3::new(cfg);
    b.force_pc(at);
    ((a, cached), (b, bare))
}

fn steps<B: C55xBus>(c: &mut Lead3<B>, bus: &mut B, n: usize) {
    for i in 0..n {
        assert_eq!(c.step(bus), Step::Ran, "bundle {i}: {:?}", c.stopped());
    }
}

/// `n` one-byte NOPs (sixteen fill one 16-byte block).
fn nops(n: usize) -> Vec<u8> {
    let mut a = Asm::default();
    for _ in 0..n {
        a.ins(NOP, &[], None, &[]);
    }
    a.bytes
}

#[test]
fn caen_clear_every_fetch_waits_as_before() {
    let ((mut c, mut cb), (mut p, mut pb)) = cores(Config::lead3(), &nops(16), SLOW, 3);
    assert_eq!(c.icache_on(), (false, false), "CAEN resets to 0");
    for _ in 0..2 {
        c.force_pc(SLOW);
        p.force_pc(SLOW);
        steps(&mut c, &mut cb, 16);
        steps(&mut p, &mut pb, 16);
    }
    // each NOP a 16-bit word's fetch, 2 cycles, each pass
    assert_eq!(c.cycles() - p.cycles(), 2 * 16 * 2);
    assert!(cb.fills.is_empty());
    assert_eq!(c.icache().hits + c.icache().misses, 0);
}

#[test]
fn enabled_a_block_fill_serves_the_block_and_the_second_pass_hits() {
    let ((mut c, mut cb), (mut p, mut pb)) = cores(Config::lead3(), &nops(16), SLOW, 3);
    // CAEN set on both: the plain bus caches nothing, the registers stay comparable
    assert!(c.set_mode(Mode::Caen, true) && p.set_mode(Mode::Caen, true));
    assert_eq!(c.icache_on(), (true, false));
    steps(&mut c, &mut cb, 16);
    steps(&mut p, &mut pb, 16);
    // the first NOP misses and fills the block, the other fifteen hit
    let fill = (FIRST + 7 * NEXT).div_ceil(18) + MISS_RETURN_CYCLES;
    assert_eq!(c.cycles() - p.cycles(), fill);
    assert_eq!(cb.fills, [(SLOW, 16)]);
    assert_eq!((c.icache().misses, c.icache().hits, c.icache().filled), (1, 15, 4));
    // the second pass: all hits, the plain core's cycles
    let before = (c.cycles(), p.cycles());
    c.force_pc(SLOW);
    p.force_pc(SLOW);
    steps(&mut c, &mut cb, 16);
    steps(&mut p, &mut pb, 16);
    assert_eq!(c.cycles() - before.0, p.cycles() - before.1);
    assert_eq!(c.regs(), p.regs(), "only the cycles move");
}

#[test]
fn the_burst_configuration_sets_the_fill() {
    // a line at a time (the reset value): each 4-byte line of NOPs a miss
    let ((mut c, mut cb), (mut p, mut pb)) = cores(Config::lead3(), &nops(16), SLOW, 0);
    assert!(c.set_mode(Mode::Caen, true));
    steps(&mut c, &mut cb, 16);
    steps(&mut p, &mut pb, 16);
    let line = (FIRST + NEXT).div_ceil(18) + MISS_RETURN_CYCLES;
    assert_eq!(c.cycles() - p.cycles(), 4 * line);
    assert_eq!(cb.fills, [(SLOW, 4), (SLOW + 4, 4), (SLOW + 8, 4), (SLOW + 12, 4)]);
    // a half block
    let ((mut c, mut cb), _) = cores(Config::lead3(), &nops(16), SLOW, 2);
    assert!(c.set_mode(Mode::Caen, true));
    steps(&mut c, &mut cb, 16);
    assert_eq!(cb.fills, [(SLOW, 8), (SLOW + 8, 8)]);
}

#[test]
fn the_firmware_s_sequence_enables_configures_and_clears() {
    // init's sequence (A 04.08 0x01E943-0x01E94D): BSET CAEN; 3 to port 0801h; BSET CACLR -- here with the port's
    // absolute form, at CODE (not cacheable), after a pass over the slow block that left four lines valid
    let mut a = Asm::default();
    a.ins(BSET_ST3, &[(b'k', 14)], None, &[]);
    a.ins(MOV_K8_SMEM, &[(b'M', PORT16), (b'K', 3)], Some(0x0801), &[]);
    a.ins(BSET_ST3, &[(b'k', 13)], None, &[]);
    let (_, mut bare) = core_with(Config::lead3(), &a.bytes);
    bare.load(SLOW, &nops(16));
    let mut bus = Cached {
        inner: bare,
        burst: 0,
        fills: Vec::new(),
    };
    let mut c: Lead3<Cached> = Lead3::new(Config::lead3());
    c.force_pc(CODE);
    steps(&mut c, &mut bus, 2);
    assert_eq!(c.icache_on(), (true, false), "CAEN set");
    assert_eq!(bus.burst, 3, "the burst configuration written: a whole block");
    let at = c.regs().pc;
    c.force_pc(SLOW);
    steps(&mut c, &mut bus, 16);
    assert_eq!(c.icache().valid_lines(), 4);
    assert_eq!(bus.fills, [(SLOW, 16)]);
    c.force_pc(at);
    steps(&mut c, &mut bus, 1);
    assert_eq!(c.icache().valid_lines(), 0, "CACLR empties the cache");
    assert_eq!(c.regs().st[3] & (1 << 13), 0, "and completes at once");
    assert_eq!(c.icache_on(), (true, false));
}

#[test]
fn frozen_a_miss_is_served_and_not_kept() {
    let ((mut c, mut cb), (mut p, mut pb)) = cores(Config::lead3(), &nops(16), SLOW, 3);
    assert!(c.set_mode(Mode::Caen, true));
    assert!(c.set_mode(Mode::Cafrz, true));
    assert_eq!(c.icache_on(), (true, true));
    for _ in 0..2 {
        c.force_pc(SLOW);
        p.force_pc(SLOW);
        steps(&mut c, &mut cb, 16);
        steps(&mut p, &mut pb, 16);
    }
    // every line a miss, each pass: frozen, nothing kept
    assert_eq!(c.icache().misses, 2 * 4 * 4);
    assert_eq!(c.icache().valid_lines(), 0);
}

#[test]
fn a_local_loop_s_body_is_fetched_through_the_cache_once() {
    // MOV #7, BRC0; RPTBLOCAL over three NOPs; a NOP, at SLOW with the cache on: the body enters the queue once
    // through the cache, and the iterations fetch nothing
    let mut a = Asm::default();
    a.ins(MOV_BRC0, &[(b'k', 7)], None, &[]);
    a.ins(RPTBLOCAL, &[(b'l', 2)], None, &[]);
    for _ in 0..4 {
        a.ins(NOP, &[], None, &[]);
    }
    let ((mut c, mut cb), (mut p, mut pb)) = cores(Config::lead3(), &a.bytes, SLOW, 3);
    assert!(c.set_mode(Mode::Caen, true) && p.set_mode(Mode::Caen, true));
    let n = 2 + 3 * 8;
    steps(&mut c, &mut cb, n);
    steps(&mut p, &mut pb, n);
    assert_eq!(c.regs(), p.regs());
    // the program's 10 bytes lie in one block: one fill, whatever the iterations
    assert_eq!(cb.fills, [(SLOW, 16)]);
    let fill = (FIRST + 7 * NEXT).div_ceil(18) + MISS_RETURN_CYCLES;
    assert_eq!(c.cycles() - p.cycles(), fill);
}

#[test]
fn memory_the_bus_does_not_call_cacheable_and_the_manuals_machine_wait_as_before() {
    // the fast RAM at CODE is not cacheable: no lookup, no fill
    let ((mut c, mut cb), (mut p, mut pb)) = cores(Config::lead3(), &nops(16), CODE, 3);
    assert!(c.set_mode(Mode::Caen, true));
    steps(&mut c, &mut cb, 16);
    steps(&mut p, &mut pb, 16);
    assert_eq!(c.cycles(), p.cycles());
    assert_eq!(c.icache().hits + c.icache().misses, 0);
    // revision 2's machine: CAEN set, and still every fetch at the memory's wait
    let ((mut c, mut cb), (mut p, mut pb)) = cores(Config::rev2(), &nops(16), SLOW, 3);
    assert!(c.set_mode(Mode::Caen, true));
    assert_eq!(c.icache_on(), (false, false));
    steps(&mut c, &mut cb, 16);
    steps(&mut p, &mut pb, 16);
    assert_eq!(c.cycles() - p.cycles(), 16 * 2);
    assert!(cb.fills.is_empty());
}

/// A save (`Lead3::save`) put back (`Lead3::restore`) after a run: the registers, the time, the counts and the cache as
/// they were, the cache marked changed for a mirror; the same run again ends where the first did.
#[test]
fn a_save_puts_the_core_and_its_cache_back() {
    let ((mut c, mut cb), _) = cores(Config::lead3(), &nops(16), SLOW, 3);
    assert!(c.set_mode(Mode::Caen, true));
    let s = c.save();
    let before = (*c.regs(), c.cycles(), c.instret(), c.local(), c.icache().clone());
    steps(&mut c, &mut cb, 16);
    let after = (*c.regs(), c.cycles(), c.instret(), c.local(), c.icache().clone());
    assert_ne!(after, before);
    let changes = c.icache().changes;
    c.restore(&s);
    assert_eq!(
        (*c.regs(), c.cycles(), c.instret(), c.local(), c.icache().clone()),
        before
    );
    assert!(c.icache().changes > changes, "the mirror told");
    steps(&mut c, &mut cb, 16);
    assert_eq!(
        (*c.regs(), c.cycles(), c.instret(), c.local(), c.icache().clone()),
        after
    );
}
