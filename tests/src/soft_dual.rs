// SPDX-License-Identifier: MPL-2.0

//! The soft-dual packets' deciding calls: three DSP routines called from `main`'s first idle on synthesised inputs,
//! each outcome computed in Rust without reading a firmware constant.
//!
//! The routines (v2's discard path, the weighted-distance search, the decimating FIR) decide the packets by their
//! dataflow on the six builds (the delta register's `L3-SD-MEM`, `L3-SD-MAR`, `L3-SD-LAYOUT`).

use std::collections::VecDeque;

use ngfxe_c55x_kit::dct4::call::{self, Ended, map_trampoline};
use ngfxe_cpu_c55x::trace::{TraceBus, Tracer};
use ngfxe_cpu_c55x::{BareBus, BusFault, C55xBus, Config, LEAD3_SECTION, Lead3, Regs, Step};
use ngfxe_emu_core::Origin;

/// A seeded generator of values in `[-limit, limit)`.
pub struct Gen(pub u32);

impl Gen {
    /// The next value.
    pub fn next(&mut self, limit: i32) -> i16 {
        self.0 = self.0.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        let v = ((self.0 >> 8) & 0xFFFF) as i32;
        (v % (2 * limit) - limit) as i16
    }
}

/// The read port of the MFI's receive FIFO (`MfiRx`).
pub const MFIRXSR: u16 = 0x848A;

/// The bare bus with the MFI's receive FIFO answering `MFIRXSR` from a queue \[S: the harness's stand-in\].
#[derive(Clone)]
pub struct FifoBus {
    /// The bus under it.
    pub inner: BareBus,
    /// The words queued.
    pub fifo: VecDeque<u16>,
    /// Reads of the port.
    pub taken: usize,
    /// Reads of the port past the queue.
    pub empty: usize,
}

impl C55xBus for FifoBus {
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
        if port == MFIRXSR {
            self.taken += 1;
            return Ok(self.fifo.pop_front().unwrap_or_else(|| {
                self.empty += 1;
                0
            }));
        }
        self.inner.io_read(port, at)
    }
    fn io_write(&mut self, port: u16, value: u16, at: Origin) -> Result<(), BusFault> {
        self.inner.io_write(port, value, at)
    }
}

impl ngfxe_emu_core::StepCrossing for FifoBus {}

/// The entry of v2's discard path on `build` (`Kernels::discard` in `crate::builds::upp`).
#[must_use]
pub fn discard_of(build: &str) -> u32 {
    crate::builds::upp::facts(build)
        .kernels
        .expect("a kernel build (lead3::kernel_builds)")
        .discard
}

/// The entry of the weighted-distance search on `build` (`Kernels::distance`).
#[must_use]
pub fn distance_of(build: &str) -> u32 {
    crate::builds::upp::facts(build)
        .kernels
        .expect("a kernel build (lead3::kernel_builds)")
        .distance
}

/// The entry of the decimating FIR on `build`, and the data word its output shift comes from (`T0 = word + 11`;
/// `Kernels::decimating_fir`).
#[must_use]
pub fn fir_of(build: &str) -> (u32, u32) {
    crate::builds::upp::facts(build)
        .kernels
        .expect("a kernel build (lead3::kernel_builds)")
        .decimating_fir
}

/// The discard call's queue: 40 words on `MFIRXSR`, 32 of which the path must read.
#[must_use]
pub fn discard_words() -> Vec<u16> {
    let mut g = Gen(0xD1_12D5);
    (0..40).map(|_| g.next(0x4000) as u16).collect()
}

/// ST2_55's circular-addressing bits, AR0LC-AR7LC and CDPLC (SPRU371F section 2.10.3) \[C\]: the calls start with every
/// pointer linear, the other bits as the idle left them (bits 14-13 read 1: the reference's reserved bits).
const LINEAR: u16 = 0x01FF;

/// The discard call's context: every pointer linear, the page registers 0; AR2 the discard count left (not 0: the path
/// returns).
pub fn discard_context(r: &mut Regs) {
    r.st[2] &= !LINEAR;
    (r.dph, r.mdp05, r.mdp67, r.dp) = (0, 0, 0, 0);
    r.ar[2] = 1;
}

/// The buffers the search uses: internal RAM above the API RAM, which the boot neither fills nor copies.
const X: u32 = 0x6800;
const Y: u32 = 0x6802;
const W: u32 = 0x6804;
const V: u32 = 0x6806;
const BOOK: u32 = 0x6900;

/// The codebook's entries.
pub const ENTRIES: usize = 16;

/// The search's first draw's seed (the next ones follow).
pub const SEARCH_SEED: u32 = 0xD112_0000;

/// The search's answer in Rust: the entry whose weighted squared distance `sum HI(w d)^2` is least, the first of equals
/// (the loop keeps a new minimum only when strictly less) \[S: the roles read from the code\].
#[must_use]
pub fn argmin(x: &[i16; 4], w: &[i16; 4], book: &[[i16; 4]]) -> usize {
    let dist = |c: &[i16; 4]| -> i64 {
        (0..4)
            .map(|i| {
                let d = i32::from(x[i]) - i32::from(c[i]);
                let p = i64::from(w[i]) * i64::from(d as i16);
                let hi = p >> 16;
                hi * hi
            })
            .sum()
    };
    let mut best = 0;
    for (k, c) in book.iter().enumerate() {
        if dist(c) < dist(&book[best]) {
            best = k;
        }
    }
    best
}

/// A seeded draw of the search's inputs put in memory by `put` and in the registers `r`: the argmin it should find.
pub fn search_inputs(put: &mut dyn FnMut(u32, &[u16]), r: &mut Regs, seed: u32) -> usize {
    let mut g = Gen(seed);
    let x: [i16; 4] = std::array::from_fn(|_| g.next(0x800));
    let w: [i16; 4] = std::array::from_fn(|_| 0x4000 + g.next(0x3000).abs());
    let mut book: Vec<[i16; 4]> = (0..ENTRIES).map(|_| std::array::from_fn(|_| g.next(0x800))).collect();
    // one entry near the target, so the least distance stands clear of the rest
    let near = (g.next(1000).unsigned_abs() as usize) % ENTRIES;
    book[near] = std::array::from_fn(|i| x[i] + g.next(40));
    let u = |v: i16| v as u16;
    put(X, &[u(x[0]), u(x[1])]);
    put(Y, &[u(x[2]), u(x[3])]);
    put(W, &[u(w[0]), u(w[1])]);
    put(V, &[u(w[2]), u(w[3])]);
    let flat: Vec<u16> = book.iter().flat_map(|c| c.iter().map(|&v| u(v))).collect();
    put(BOOK, &flat);
    (r.dph, r.mdp05, r.mdp67) = (0, 0, 0);
    r.st[2] &= !LINEAR;
    (r.ar[1], r.ar[5], r.ar[2], r.ar[6], r.ar[4], r.ar[3]) =
        (X as u16, Y as u16, W as u16, V as u16, BOOK as u16, ENTRIES as u16);
    argmin(&x, &w, &book)
}

/// The FIR's taps.
const TAPS: u32 = 0x6A00;
/// The FIR's samples.
const XS: u32 = 0x6A20;
/// The FIR's outputs.
pub const OUT: u32 = 0x6B00;
/// Its passes (two outputs each).
pub const PASSES: usize = 6;

/// The FIR call's inputs put in memory by `put` and in the registers `r` (SP as the idle left it): its outputs in
/// Rust, `y[j] = rnd(HI(sat(sum c_i x[2j + i])))` (FRCT 0 in the C context, the shift 0).
pub fn fir_inputs(put: &mut dyn FnMut(u32, &[u16]), r: &mut Regs, build: &str) -> Vec<u16> {
    let (_, shift_word) = fir_of(build);
    let mut g = Gen(0xF1_D112);
    let taps: Vec<i16> = (0..10).map(|_| g.next(0x2000)).collect();
    let xs: Vec<i16> = (0..4 * PASSES + 12).map(|_| g.next(0x2000)).collect();
    let u = |v: i16| v as u16;
    put(TAPS, &taps.iter().map(|&v| u(v)).collect::<Vec<_>>());
    put(XS, &xs.iter().map(|&v| u(v)).collect::<Vec<_>>());
    put(OUT, &[0xDEAD; 2 * PASSES + 2]);
    // T0 = the word + 11: a shift of 0
    put(shift_word, &[u(-11)]);
    // the passes less one, the caller's first stack word (the routine reads it as @2 after its CALL and AADD #-1, SP)
    put(u32::from(r.sp), &[(PASSES - 1) as u16]);
    (r.dph, r.mdp05, r.mdp67) = (0, 0, 0);
    r.st[2] &= !LINEAR;
    (r.ar[1], r.ar[2], r.ar[3]) = (XS as u16, TAPS as u16, OUT as u16);
    (0..2 * PASSES)
        .map(|j| {
            let s: i64 = (0..10).map(|i| i64::from(taps[i]) * i64::from(xs[2 * j + i])).sum();
            let s = s.clamp(i64::from(i32::MIN), i64::from(i32::MAX));
            (((s + 0x8000) >> 16) as i32 as i16) as u16
        })
        .collect()
}

/// Runs a call `call::prepare` made ready, stepping with `step`, to its return at `back`, a stop, an idle or `budget`:
/// the instructions it took.
///
/// # Errors
/// How it ended otherwise.
fn run_to<B: C55xBus>(
    core: &mut Lead3<B>,
    bus: &mut B,
    back: u32,
    budget: u64,
    step: impl FnMut(&mut Lead3<B>, &mut B) -> Step,
) -> Result<u64, String> {
    let i0 = core.instret();
    match call::run_to(core, bus, back, budget, step) {
        Ended::Returned => Ok(core.instret() - i0),
        Ended::Budget => Err(format!("budget at {:06X}", core.regs().pc)),
        Ended::Idle => Err("idle".to_owned()),
        Ended::Stopped(r) => Err(format!("{} at {:06X}", r.stop, r.pc)),
    }
}

/// Calls `entry` through `call`'s trampoline (`map` puts its code in place) and runs it with the core's step to its
/// return: the instructions it took.
///
/// # Errors
/// The budget spent, an idle or a stop.
pub fn run_call<B: C55xBus>(
    core: &mut Lead3<B>,
    bus: &mut B,
    map: impl FnOnce(&mut B, &[u8]),
    entry: u32,
    budget: u64,
) -> Result<u64, String> {
    let back = call::prepare(core, bus, map, entry);
    run_to(core, bus, back, budget, |c, b| c.step(b))
}

/// The idle `snap` as a core on `B`, out of its gate.
fn core_of<B: C55xBus>(snap: &[u8]) -> Lead3<B> {
    let mut core: Lead3<B> = Lead3::new(Config::lead3());
    ngfxe_emu_state::load(LEAD3_SECTION.name, &mut core, snap).expect("the lead3 section loads");
    core.regs_mut().idle = false;
    core
}

/// The three calls traced in LSD1 from the idle `snap` on copies of `bus` (the search on its first draw): each call's
/// name and trace, kept in memory only.
///
/// # Errors
/// A call that does not return.
pub fn traced(build: &str, snap: &[u8], bus: &BareBus) -> Result<Vec<(&'static str, Vec<u8>)>, String> {
    let mut out = Vec::new();
    // v2's discard path
    {
        let mut core: Lead3<TraceBus<FifoBus>> = core_of(snap);
        let mut b = TraceBus::new(FifoBus {
            inner: bus.clone(),
            fifo: discard_words().into_iter().collect(),
            taken: 0,
            empty: 0,
        });
        discard_context(core.regs_mut());
        let map = |b: &mut TraceBus<FifoBus>, code: &[u8]| map_trampoline(&mut b.inner.inner, code);
        let back = call::prepare(&mut core, &mut b, map, discard_of(build));
        let mut t = Tracer::new(&format!("{build} soft-dual discard"), &core);
        run_to(&mut core, &mut b, back, 10_000, |c, b| t.step(c, b)).map_err(|e| format!("{build} discard: {e}"))?;
        out.push(("soft-dual discard", t.finish()));
    }
    // the weighted-distance search, its first draw
    {
        let mut core: Lead3<TraceBus<BareBus>> = core_of(snap);
        let mut b = TraceBus::new(bus.clone());
        let _ = search_inputs(&mut |w, v| b.inner.put_words(w, v), core.regs_mut(), SEARCH_SEED);
        let map = |b: &mut TraceBus<BareBus>, code: &[u8]| map_trampoline(&mut b.inner, code);
        let back = call::prepare(&mut core, &mut b, map, distance_of(build));
        let mut t = Tracer::new(&format!("{build} soft-dual distance"), &core);
        run_to(&mut core, &mut b, back, 200_000, |c, b| t.step(c, b)).map_err(|e| format!("{build} distance: {e}"))?;
        out.push(("soft-dual distance", t.finish()));
    }
    // the decimating FIR
    {
        let mut core: Lead3<TraceBus<BareBus>> = core_of(snap);
        let mut b = TraceBus::new(bus.clone());
        let _ = fir_inputs(&mut |w, v| b.inner.put_words(w, v), core.regs_mut(), build);
        let map = |b: &mut TraceBus<BareBus>, code: &[u8]| map_trampoline(&mut b.inner, code);
        let back = call::prepare(&mut core, &mut b, map, fir_of(build).0);
        let mut t = Tracer::new(&format!("{build} soft-dual fir"), &core);
        run_to(&mut core, &mut b, back, 100_000, |c, b| t.step(c, b)).map_err(|e| format!("{build} fir: {e}"))?;
        out.push(("soft-dual fir", t.finish()));
    }
    Ok(out)
}
