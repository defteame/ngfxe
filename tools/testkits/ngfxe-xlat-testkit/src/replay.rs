// SPDX-License-Identifier: MPL-2.0

//! **The replay**: a recording of the DSP running in the machine rebuilt as a **world the core runs in over memory** —
//! the DSP's memory as the recording first saw each word and program byte, the writes other masters made to it (each
//! placed before the step whose access first sees it), the port reads in order, the interrupt inputs per step, the
//! machine's rewrites of program memory — and the driver that runs it by the interpreter alone, or by the translator
//! with the interpreter between blocks, with the interpreter **in lockstep** beside it: a shadow core interpreting
//! every step, the whole register file, the instructions retired, the cycles, the local time and the memory words
//! either wrote compared after every block (or every chain of linked blocks).
//!
//! Each step carries its **horizon**: the next step at which the world changes behind the core (a write by another
//! master, a change of the inputs, a rewrite of program memory). A block may run until it — run-ahead's budget, in the
//! replay.
//!
//! **A world is firmware-derived (private)**: its memory is the DSP's code and data. It is read at run time from
//! outside the tree (the firmware tier's data root), never kept in git. Its bytes: [`World::to_bytes`] (`XLW1`).
//!
//! **The measurements' loop** needs no recording: [`loop_world`], a loop of NOPs over a bus of the internal RAM alone
//! ([`RamBus`]), the registers as [`start_regs`] sets them (a block entry's cost, in the lab and in the browser).

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_cpu_c55x::{Boundary, BusFault, C55xBus, Config, LEAD3_SECTION, Lead3, Step};
use ngfxe_emu_core::{IrqInputs, Origin, Processor};

use ngfxe_digest::fnv::fnv1a64_of;
use ngfxe_xlat::exec::Executor;
use ngfxe_xlat::field::Field;
use ngfxe_xlat::util::FxMap;
use ngfxe_xlat::wire::{In, Out, unzigzag, zigzag};
use ngfxe_xlat_c55x::C55x;
use ngfxe_xlat_c55x::dispatch::{DispatchOptions, Dispatcher, Ram};
use ngfxe_xlat_c55x::field::{C55xFields, COUNT, get};
use ngfxe_xlat_c55x::frame::{Frame, RAM_BYTES};

/// The program space: 16 MiB (24-bit addresses); data word `w` is bytes `2w`, `2w + 1`, most significant first.
pub const MEM_BYTES: usize = 1 << 24;

/// One recorded step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Step1 {
    /// The bundle the step ran, if it ran one.
    pub bundle: Option<u32>,
    /// It entered a vector at its boundary.
    pub entry: bool,
}

/// A write another master (or a device) made to the DSP's memory: before step `step`, data word `word` reads `value`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event {
    /// The step before which it lands.
    pub step: u32,
    /// The data word.
    pub word: u32,
    /// Its value.
    pub value: u16,
}

/// A recording rebuilt as a world.
#[derive(Clone, Debug, Default)]
pub struct World {
    /// Where it comes from (a label; no path).
    pub label: String,
    /// The steps.
    pub steps: Vec<Step1>,
    /// The memory at the start, as ranges of known bytes `(start, bytes)` (the rest reads 0).
    pub mem0: Vec<(u32, Vec<u8>)>,
    /// The other masters' writes, by step.
    pub events: Vec<Event>,
    /// The port reads in order.
    pub io: Vec<u16>,
    /// The interrupt inputs' changes: from step `.0` on, `.1`.
    pub lines: Vec<(u32, u64)>,
    /// The machine's rewrites of program memory `[lo, hi)` (an overlay's load, the same bytes or not) before step `.0`.
    pub rewrites: Vec<(u32, u32, u32)>,
    /// Each step's machine step (empty when the recording has none).
    pub mstep: Vec<u64>,
    /// The core's `lead3` section at the start (firmware-derived state: private like the rest).
    pub lead3: Vec<u8>,
}

/// A world's bytes are not one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadWorld(pub &'static str);

/// A world's bytes' first four.
const MAGIC: &[u8; 4] = b"XLW1";

/// A world's bytes cut short, or a number or a length in them that is not one.
const MALFORMED: BadWorld = BadWorld("cut short or malformed");

impl World {
    /// The world as bytes (`XLW1`): the label, the `lead3` section, the known memory's ranges, the steps (each a
    /// zigzag delta of the bundle's pc, its flags), the inputs' changes, the port reads, the events, the rewrites, the
    /// machine steps — LEB128 numbers throughout (the engine's wire: [`Out`]).
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(MAGIC);
        let mut o = Out(&mut b);
        o.str(&self.label);
        o.bytes(&self.lead3);
        o.list(&self.mem0, |o, (a, bytes)| {
            o.u32(*a);
            o.bytes(bytes);
        });
        let mut last = 0i64;
        o.list(&self.steps, |o, s| match s.bundle {
            Some(pc) => {
                o.uv(zigzag(i64::from(pc) - last) << 2 | 1 | u64::from(s.entry) << 1);
                last = i64::from(pc);
            }
            None => o.uv(u64::from(s.entry) << 1),
        });
        o.list(&self.lines, |o, &(k, l)| {
            o.u32(k);
            o.u64(l);
        });
        o.list(&self.io, |o, &v| o.u16(v));
        o.list(&self.events, |o, e| {
            o.u32(e.step);
            o.u32(e.word);
            o.u16(e.value);
        });
        o.list(&self.rewrites, |o, &(k, lo, hi)| {
            o.u32(k);
            o.u32(lo);
            o.u32(hi);
        });
        let mut m = 0u64;
        o.list(&self.mstep, |o, &x| {
            o.u64(x.wrapping_sub(m));
            m = x;
        });
        b
    }

    /// [`World::to_bytes`]'s inverse (each number narrowed to its field as it was written, the engine's wire read:
    /// [`In`]).
    ///
    /// # Errors
    /// Bytes that are not a world.
    pub fn from_bytes(bytes: &[u8]) -> Result<World, BadWorld> {
        let bad = |_| MALFORMED;
        let mut i = In(bytes.strip_prefix(MAGIC).ok_or(BadWorld("not XLW1"))?);
        let label = String::from_utf8_lossy(i.bytes().map_err(bad)?).into_owned();
        let lead3 = i.bytes().map_err(bad)?.to_vec();
        let mem0 = i.list(|i| Ok((i.uv()? as u32, i.bytes()?.to_vec()))).map_err(bad)?;
        let n = i.count().map_err(bad)?;
        let mut steps = Vec::with_capacity(n);
        let mut last = 0i64;
        for _ in 0..n {
            let v = i.uv().map_err(bad)?;
            let entry = v & 2 != 0;
            let bundle = if v & 1 != 0 {
                last += unzigzag(v >> 2);
                Some(u32::try_from(last).map_err(|_| BadWorld("a pc out of range"))?)
            } else {
                None
            };
            steps.push(Step1 { bundle, entry });
        }
        let lines = i.list(|i| Ok((i.uv()? as u32, i.uv()?))).map_err(bad)?;
        let io = i.list(|i| Ok(i.uv()? as u16)).map_err(bad)?;
        let events = i
            .list(|i| {
                Ok(Event {
                    step: i.uv()? as u32,
                    word: i.uv()? as u32,
                    value: i.uv()? as u16,
                })
            })
            .map_err(bad)?;
        let rewrites = i
            .list(|i| Ok((i.uv()? as u32, i.uv()? as u32, i.uv()? as u32)))
            .map_err(bad)?;
        let mut m = 0u64;
        let mstep = i
            .list(|i| {
                m = m.wrapping_add(i.uv()?);
                Ok(m)
            })
            .map_err(bad)?;
        Ok(World {
            label,
            steps,
            mem0,
            events,
            io,
            lines,
            rewrites,
            mstep,
            lead3,
        })
    }

    /// The memory at the start, whole.
    #[must_use]
    pub fn memory(&self) -> Vec<u8> {
        let mut m = alloc::vec![0u8; MEM_BYTES];
        for (a, bytes) in &self.mem0 {
            let a = *a as usize;
            if let Some(dst) = m.get_mut(a..a + bytes.len()) {
                dst.copy_from_slice(bytes);
            }
        }
        m
    }

    /// For each step, the first step at or after the next one at which the world changes behind the core (an event,
    /// a change of the inputs, a rewrite of program memory): a block starting at step `k` may run steps `k`, `k + 1`,
    /// … up to (not including) `horizon[k]`.
    #[must_use]
    pub fn horizons(&self) -> Vec<u32> {
        let n = self.steps.len();
        let mut change = alloc::vec![false; n + 1];
        change[n] = true;
        for e in &self.events {
            if let Some(c) = change.get_mut(e.step as usize) {
                *c = true;
            }
        }
        for &(k, _) in &self.lines {
            if let Some(c) = change.get_mut(k as usize) {
                *c = true;
            }
        }
        for &(k, _, _) in &self.rewrites {
            if let Some(c) = change.get_mut(k as usize) {
                *c = true;
            }
        }
        let mut horizon = alloc::vec![n as u32; n];
        let mut next = n as u32;
        for k in (0..n).rev() {
            horizon[k] = next;
            if change[k] {
                next = k as u32;
            }
        }
        horizon
    }

    /// For each step, the first later step in another machine step (blocks cut at the machine's step boundaries);
    /// `None` when the recording has no machine steps.
    #[must_use]
    pub fn step_ends(&self) -> Option<Vec<u32>> {
        let n = self.mstep.len();
        if n == 0 || n != self.steps.len() {
            return None;
        }
        let mut out = alloc::vec![n as u32; n];
        let mut next = n as u32;
        for k in (0..n).rev() {
            out[k] = next;
            if k > 0 && self.mstep[k] != self.mstep[k - 1] {
                next = k as u32;
            }
        }
        Some(out)
    }

    /// The world's first `n` steps (what lands at or after step `n` dropped).
    #[must_use]
    pub fn truncated(mut self, n: usize) -> World {
        if n >= self.steps.len() {
            return self;
        }
        let k = n as u32;
        self.steps.truncate(n);
        self.events.retain(|e| e.step < k);
        self.lines.retain(|l| l.0 < k);
        self.rewrites.retain(|r| r.0 < k);
        self.mstep.truncate(n);
        self
    }
}

#[cfg(feature = "lsd1")]
mod lsd1 {
    //! A world from an LSD1 trace (`docs/formats/lsd1.md`): what `ngfxe-cpu-c55x`'s tracer records.

    use alloc::vec::Vec;

    use ngfxe_cpu_c55x::trace::{Kind, Reader, id};
    use ngfxe_cpu_c55x::vector_address;

    use super::{BadWorld, Event, MEM_BYTES, Step1, World};

    impl World {
        /// Decodes the LSD1 trace `trace` and rebuilds the world, the core's `lead3` section at the trace's start
        /// `lead3` (the tracer's machine saves it beside the trace): the memory as each byte was first seen (a bundle's
        /// window, a vector record, a data read), each later sight of a different value an event before its step.
        /// The world's anomalies — a read that saw another value than the step's own write had left, a fetch window
        /// over a word its own step wrote — are counted; a world fit to replay has none.
        ///
        /// # Errors
        /// A malformed trace.
        pub fn from_lsd1(trace: &[u8], lead3: &[u8]) -> Result<(World, u64), BadWorld> {
            let (h, r) = Reader::open(trace).map_err(|_| BadWorld("not an LSD1 trace"))?;
            let mut regs = h.regs;
            let mut b = Builder::new();
            let mut lines_last = u64::MAX;
            for (k, rec) in r.enumerate() {
                let rec = rec.map_err(|_| BadWorld("a malformed record"))?;
                let k = k as u32;
                let (ivpd, ivph) = (regs[usize::from(id::IVPD)] as u16, regs[usize::from(id::IVPH)] as u16);
                let mut prog: Vec<(u32, u8)> = Vec::new();
                for (vector, record) in [
                    rec.entry.map(|e| (e.vector, e.record)),
                    rec.fetch.map(|f| (f.vector, f.record)),
                ]
                .into_iter()
                .flatten()
                {
                    let at = vector_address(ivpd, ivph, vector);
                    prog.extend(record.iter().enumerate().map(|(i, &x)| (at + i as u32, x)));
                }
                if let Some(bu) = rec.bundle {
                    prog.extend(
                        bu.window
                            .iter()
                            .enumerate()
                            .map(|(i, &x)| ((bu.pc + i as u32) & 0xFF_FFFF, x)),
                    );
                }
                b.program(k, &prog);
                for &(i, v) in &rec.regs {
                    if let Some(slot) = regs.get_mut(usize::from(i)) {
                        *slot = v;
                    }
                }
                b.begin_step();
                for a in &rec.accesses {
                    b.access(
                        k,
                        a.kind == Kind::DataRead,
                        a.kind == Kind::DataWrite,
                        a.kind == Kind::IoRead,
                        a.addr,
                        a.value,
                    );
                }
                if let Some(bu) = rec.bundle {
                    b.window_check(bu.pc);
                }
                let lines = regs[usize::from(id::LINES)];
                if lines != lines_last {
                    b.w.lines.push((k, lines));
                    lines_last = lines;
                }
                b.w.steps.push(Step1 {
                    bundle: rec.bundle.map(|x| x.pc),
                    entry: rec.entry.is_some(),
                });
            }
            let mut w = b.finish();
            w.label = h.label.clone();
            w.lead3 = lead3.to_vec();
            Ok((w, b.anomalies))
        }
    }

    /// The rebuild's state: the memory as known so far.
    pub(crate) struct Builder {
        pub(crate) w: World,
        shadow: Vec<u8>,
        known: Vec<bool>,
        mem0: Vec<u8>,
        written: Vec<u32>,
        pub(crate) anomalies: u64,
    }

    impl Builder {
        pub(crate) fn new() -> Builder {
            Builder {
                w: World::default(),
                shadow: alloc::vec![0; MEM_BYTES],
                known: alloc::vec![false; MEM_BYTES],
                mem0: alloc::vec![0; MEM_BYTES],
                written: Vec::new(),
                anomalies: 0,
            }
        }

        /// Program bytes step `k` saw (before its accesses).
        pub(crate) fn program(&mut self, k: u32, prog: &[(u32, u8)]) {
            for &(a, x) in prog {
                let a = a as usize & (MEM_BYTES - 1);
                if !self.known[a] {
                    self.known[a] = true;
                    self.mem0[a] = x;
                    self.shadow[a] = x;
                } else if self.shadow[a] != x {
                    self.shadow[a] = x;
                    let v = u16::from_be_bytes([self.shadow[a & !1], self.shadow[(a & !1) + 1]]);
                    self.w.events.push(Event {
                        step: k,
                        word: (a / 2) as u32,
                        value: v,
                    });
                }
            }
        }

        pub(crate) fn begin_step(&mut self) {
            self.written.clear();
        }

        /// One access of step `k`.
        pub(crate) fn access(&mut self, k: u32, read: bool, write: bool, io_read: bool, addr: u32, value: u16) {
            if io_read {
                self.w.io.push(value);
                return;
            }
            let b = (addr as usize * 2) & (MEM_BYTES - 1);
            let v = value.to_be_bytes();
            if read {
                for (i, &x) in v.iter().enumerate() {
                    if !self.known[b + i] {
                        self.known[b + i] = true;
                        self.mem0[b + i] = x;
                        self.shadow[b + i] = x;
                    }
                }
                if u16::from_be_bytes([self.shadow[b], self.shadow[b + 1]]) != value {
                    if self.written.contains(&addr) {
                        self.anomalies += 1;
                    }
                    self.shadow[b] = v[0];
                    self.shadow[b + 1] = v[1];
                    self.w.events.push(Event {
                        step: k,
                        word: addr,
                        value,
                    });
                }
            } else if write {
                self.shadow[b] = v[0];
                self.shadow[b + 1] = v[1];
                self.known[b] = true;
                self.known[b + 1] = true;
                self.written.push(addr);
            }
        }

        /// A fetch window over a word its own step wrote is an anomaly.
        pub(crate) fn window_check(&mut self, pc: u32) {
            let (lo, hi) = (pc / 2, (pc + 16) / 2);
            if self.written.iter().any(|&x| x >= lo && x <= hi) {
                self.anomalies += 1;
            }
        }

        /// The world: the known memory as ranges, the events sorted.
        pub(crate) fn finish(&mut self) -> World {
            let mut w = core::mem::take(&mut self.w);
            w.events.sort_by_key(|e| e.step);
            let mut a = 0usize;
            while a < MEM_BYTES {
                if !self.known[a] {
                    a += 1;
                    continue;
                }
                let start = a;
                while a < MEM_BYTES && self.known[a] {
                    a += 1;
                }
                w.mem0.push((start as u32, self.mem0[start..a].to_vec()));
            }
            w
        }
    }
}

/// The world's bus: its memory (program bytes, data word `w` at `2w`), the port reads served in the recorded order,
/// the port writes dropped; no waits, nothing cacheable (the bare replay's time model). With a log, every data word
/// written (the lockstep's comparison).
pub struct WorldBus {
    /// The memory.
    pub mem: Vec<u8>,
    /// The port reads.
    pub io: PortLog,
    /// The data words written since the log was last taken, when logging.
    pub log: Option<Vec<u32>>,
}

impl WorldBus {
    /// The bus at `w`'s start.
    #[must_use]
    pub fn new(w: &World) -> WorldBus {
        WorldBus {
            mem: w.memory(),
            io: PortLog {
                reads: w.io.clone(),
                at: 0,
            },
            log: None,
        }
    }

    /// Data word `w`.
    #[must_use]
    pub fn word(&self, w: u32) -> u16 {
        let b = (w as usize * 2) & (MEM_BYTES - 1);
        u16::from_be_bytes([self.mem[b], self.mem[b + 1]])
    }

    /// Writes data word `w`.
    pub fn set_word(&mut self, w: u32, v: u16) {
        let b = (w as usize * 2) & (MEM_BYTES - 1);
        let [hi, lo] = v.to_be_bytes();
        self.mem[b] = hi;
        self.mem[b + 1] = lo;
    }

    /// A 64-bit FNV-1a of the memory.
    #[must_use]
    pub fn hash(&self) -> u64 {
        fnv1a64_of(&self.mem)
    }
}

impl C55xBus for WorldBus {
    fn fetch(&mut self, addr: u32, buf: &mut [u8]) -> usize {
        let a = addr as usize & (MEM_BYTES - 1);
        let n = buf.len().min(MEM_BYTES - a);
        buf[..n].copy_from_slice(&self.mem[a..a + n]);
        n
    }

    fn read(&mut self, word: u32, _: Origin) -> Result<u16, BusFault> {
        Ok(self.word(word))
    }

    fn write(&mut self, word: u32, value: u16, _: Origin) -> Result<(), BusFault> {
        self.set_word(word, value);
        if let Some(l) = &mut self.log {
            l.push(word);
        }
        Ok(())
    }

    fn io_read(&mut self, _: u16, _: Origin) -> Result<u16, BusFault> {
        Ok(self.io.next())
    }

    fn io_write(&mut self, _: u16, _: u16, _: Origin) -> Result<(), BusFault> {
        Ok(())
    }
}

/// A world's port reads, served in the recorded order; its writes dropped.
pub struct PortLog {
    reads: Vec<u16>,
    /// The next read.
    pub at: usize,
}

impl PortLog {
    fn next(&mut self) -> u16 {
        let v = self.reads.get(self.at).copied().unwrap_or(0);
        self.at += 1;
        v
    }
}

/// A world bus's ports for a block: the port reads in their order, the other pages' words.
struct WorldPorts<'a> {
    io: &'a mut PortLog,
    far: &'a [u8],
}

impl ngfxe_xlat_c55x::Ports for WorldPorts<'_> {
    fn read(&mut self, _: u16, _: u32) -> (u16, ngfxe_xlat::exec::Access) {
        (self.io.next(), ngfxe_xlat::exec::Access::Done)
    }
    fn write(&mut self, _: u16, _: u16, _: u32) -> ngfxe_xlat::exec::Access {
        ngfxe_xlat::exec::Access::Done
    }
    fn data_read(&mut self, word: u32, _: u32) -> (u16, ngfxe_xlat::exec::Access) {
        // the far slice starts at word 0x10000
        let b = ((word as usize) * 2).wrapping_sub(RAM_BYTES);
        match self.far.get(b..b + 2) {
            Some(x) => (u16::from_be_bytes([x[0], x[1]]), ngfxe_xlat::exec::Access::Done),
            None => (0, ngfxe_xlat::exec::Access::Refused),
        }
    }
}

impl Ram for WorldBus {
    fn with_parts(&mut self, f: &mut dyn FnMut(&mut [u8], &mut dyn ngfxe_xlat_c55x::Ports)) {
        let (near, far) = self.mem.split_at_mut(RAM_BYTES);
        let mut ports = WorldPorts { io: &mut self.io, far };
        f(near, &mut ports);
    }
}

/// How a replay runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReplayOptions {
    /// Translate (else the interpreter alone).
    pub translate: bool,
    /// The dispatcher's options.
    pub dispatch: DispatchOptions,
    /// A shadow core interprets every step beside, compared after every block (with `dispatch.chain`, every chain).
    pub lockstep: bool,
    /// Blocks cut at the recording's machine steps (the machine runs the DSP within one step at a time) rather than
    /// run to the horizon (run-ahead); for a recording that has machine steps.
    pub cut_steps: bool,
    /// Take a snapshot at the first boundary at or after this step (0: none).
    pub snap_at: u32,
    /// Count the interpreted instructions by reason and rows (diagnostics: slower).
    pub diag: bool,
}

impl Default for ReplayOptions {
    fn default() -> ReplayOptions {
        ReplayOptions {
            translate: true,
            dispatch: DispatchOptions::default(),
            lockstep: false,
            cut_steps: false,
            snap_at: 0,
            diag: false,
        }
    }
}

/// **The coverage every world must reach in the lockstep test** (`ngfxe-tests`' `xlat_lockstep`, and the browser
/// harness's): the share of its instructions run translated or passed as time ([`Report::coverage`]), 98 % of each class's.
pub const COVERAGE_FLOOR: f64 = 0.98;

/// A replay's state between two steps: the step, the core's `lead3` section, the memory, the port reads' cursor.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snap {
    /// The step.
    pub k: usize,
    /// The `lead3` section.
    pub lead3: Vec<u8>,
    /// The memory.
    pub mem: Vec<u8>,
    /// The port reads' cursor.
    pub io_at: usize,
}

/// What a replay did.
#[derive(Clone, Debug, Default)]
pub struct Report {
    /// Steps replayed, instructions retired.
    pub steps: u64,
    /// Instructions retired.
    pub instructions: u64,
    /// Steps whose bundle was not the recording's.
    pub diverged: u64,
    /// The `lead3` section's hash and the memory's at the end.
    pub lead3: u64,
    /// The memory's hash at the end.
    pub mem: u64,
    /// Instructions run translated.
    pub x_instr: u64,
    /// Instructions passed as time: a repeated NOP's iterations (`ngfxe_cpu_c55x::nopwait`).
    pub passed: u64,
    /// The dispatcher's counts.
    pub dispatch: ngfxe_xlat_c55x::dispatch::Stats,
    /// Lockstep mismatches, and the first few described.
    pub mismatches: u64,
    /// The first mismatches.
    pub first_mismatch: Vec<String>,
    /// The interpreted instructions by reason (`diag`).
    pub interp_by: Vec<(&'static str, u64)>,
    /// The interpreted instructions by reason and the bundle's rows (`diag`).
    pub interp_rows: Vec<((&'static str, String), u64)>,
    /// The interpreted instructions by reason and the bundle's address (`diag`): where to look.
    pub interp_pcs: Vec<((&'static str, u32), u64)>,
    /// The snapshot `snap_at` asked for.
    pub snap: Option<Snap>,
    /// Seconds of the whole replay (by the caller's clock).
    pub seconds: f64,
    /// Blocks in the cache at the end, IR instructions made, compiled operations (a size).
    pub blocks: u64,
}

impl Snap {
    /// **A snapshot held to another taken at the same step** (the interpreter's, in the lockstep test): each
    /// comparison, named, and whether it holds — the step, the `lead3` section and the memory byte for byte, the port
    /// reads' cursor.
    #[must_use]
    pub fn against(&self, other: &Snap) -> [(&'static str, bool); 4] {
        [
            ("the snapshots' step", self.k == other.k),
            ("the lead3 sections byte-identical", self.lead3 == other.lead3),
            ("the memories byte-identical", self.mem == other.mem),
            ("the port reads' cursors", self.io_at == other.io_at),
        ]
    }
}

impl Report {
    /// **A translated run held to the interpreter's** (`interp`, over the same world, in the lockstep test): each
    /// comparison, named, with this run's value and the one it must equal — no lockstep mismatch, no step whose bundle
    /// is not the recording's, the end's `lead3` section and memory and the instructions the interpreter's.
    #[must_use]
    pub fn against(&self, interp: &Report) -> [(&'static str, u64, u64); 5] {
        [
            ("lockstep mismatches", self.mismatches, 0),
            ("steps whose bundle is not the recording's", self.diverged, 0),
            ("the lead3 section at the end", self.lead3, interp.lead3),
            ("the memory at the end", self.mem, interp.mem),
            ("instructions", self.instructions, interp.instructions),
        ]
    }

    /// The share of the instructions the interpreter did not run one by one: run translated, or passed as time (a
    /// repeated NOP's iterations, which the front end leaves to the core).
    #[must_use]
    pub fn coverage(&self) -> f64 {
        if self.instructions == 0 {
            0.0
        } else {
            (self.x_instr + self.passed) as f64 / self.instructions as f64
        }
    }
}

/// The names of the fields two register files differ in, and whether anything else of them does.
#[must_use]
pub fn regs_diff(a: &ngfxe_cpu_c55x::Regs, b: &ngfxe_cpu_c55x::Regs) -> Vec<String> {
    let fa = Frame::<ngfxe_xlat_c55x::frame::Ram64K>::new();
    let mut out = Vec::new();
    for i in 0..COUNT {
        let Some(f) = Field::from_index(i) else { continue };
        if f.in_frame() {
            continue;
        }
        let (x, y) = (get(a, &fa, f), get(b, &fa, f));
        if x != y {
            out.push(format!("{}={x:#x} (else {y:#x})", f.name()));
        }
    }
    if out.is_empty() && a != b {
        out.push(format!("other state: {a:?} / {b:?}"));
    }
    out
}

/// The rows of the bundle at `pc` as text (diagnostics: decoded from the bytes, nothing marked).
fn rows_at(bus: &mut WorldBus, pc: u32) -> String {
    let mut buf = [0u8; ngfxe_cpu_c55x::xlat::FETCH];
    let n = bus.fetch(pc, &mut buf);
    let a = ngfxe_isa_c55x::decode::decode_with(&buf[..n], ngfxe_isa_c55x::Rows::Lead3);
    let name = |i: &ngfxe_isa_c55x::decode::Insn| {
        i.known()
            .and_then(|k| ngfxe_isa_c55x::table::ROWS.get(usize::from(k.row)))
            .map_or("?", |r| r.syntax)
    };
    let mut s = String::from(name(&a));
    let len = usize::from(a.len);
    if len < n {
        let b = ngfxe_isa_c55x::decode::decode_with(&buf[len..n], ngfxe_isa_c55x::Rows::Lead3);
        if b.pairs_with_previous() {
            s.push_str(" || ");
            s.push_str(name(&b));
        }
    }
    s
}

/// A core of `cfg` from the world's `lead3` section.
fn core_of(w: &World, cfg: Config) -> Box<Lead3<WorldBus>> {
    let mut core: Box<Lead3<WorldBus>> = Box::new(Lead3::new(cfg));
    let _ = ngfxe_emu_state::load(LEAD3_SECTION.name, &mut *core, &w.lead3);
    core
}

/// A replay in progress ([`replay`]'s, run in slices): a host that must yield between slices — a browser's page or
/// worker, whose promises (a module compiled elsewhere) resolve only then — runs [`Replay::run`] a slice at a time
/// (each over the world it was made from) and [`Replay::finish`] at the end; the report's time is the slices' own.
pub struct Replay {
    n: usize,
    opts: ReplayOptions,
    core: Box<Lead3<WorldBus>>,
    bus: WorldBus,
    shadow: Option<(Box<Lead3<WorldBus>>, WorldBus)>,
    block_writes: Vec<u32>,
    horizon: Vec<u32>,
    ends: Option<Vec<u32>>,
    start: usize,
    k: usize,
    ev: usize,
    rw: usize,
    li: usize,
    lines_now: u64,
    rep: Report,
    i0: u64,
    interp_by: FxMap<usize, (&'static str, u64)>,
    interp_rows: FxMap<(usize, u32), (&'static str, u64)>,
    done: bool,
}

/// After a block or a step in lockstep: the core and the bus against the shadow's — the registers, the counts, every
/// word either wrote — a difference counted, described and resynchronised from the shadow (the reference).
fn lockstep_check(
    core: &mut Lead3<WorldBus>,
    bus: &mut WorldBus,
    sh: &mut (Box<Lead3<WorldBus>>, WorldBus),
    extra: &mut Vec<u32>,
    rep: &mut Report,
    at: usize,
    what: &dyn Fn() -> String,
) {
    let (c, b) = sh;
    let mut words: Vec<u32> = core::mem::take(extra);
    words.extend(bus.log.as_mut().map(core::mem::take).unwrap_or_default());
    words.extend(b.log.as_mut().map(core::mem::take).unwrap_or_default());
    let mem_bad: Vec<u32> = words.iter().copied().filter(|&x| bus.word(x) != b.word(x)).collect();
    let (ra, rb) = (core.regs(), c.regs());
    let same = ra == rb
        && core.instret() == c.instret()
        && core.cycles() == c.cycles()
        && core.local() == c.local()
        && core.tripwires() == c.tripwires()
        && mem_bad.is_empty();
    if !same {
        rep.mismatches += 1;
        if rep.first_mismatch.len() < 8 {
            rep.first_mismatch.push(format!(
                "at step {at} ({}): registers {:?}; instret {} / {}; cycles {} / {}; memory words {:x?}",
                what(),
                regs_diff(ra, rb),
                core.instret(),
                c.instret(),
                core.cycles(),
                c.cycles(),
                &mem_bad[..mem_bad.len().min(8)]
            ));
        }
        // resynchronise: the shadow is the reference
        if let Ok(s) = ngfxe_emu_state::save(LEAD3_SECTION.name, &mut **c) {
            let _ = ngfxe_emu_state::load(LEAD3_SECTION.name, core, &s);
        }
        for x in mem_bad {
            let v = b.word(x);
            bus.set_word(x, v);
            core.invalidate(x * 2, x * 2 + 2);
        }
    }
}

impl Replay {
    /// A replay of `w` from its start, or from snapshot `from`.
    #[must_use]
    pub fn new(w: &World, from: Option<&Snap>, opts: ReplayOptions) -> Replay {
        let cfg = Config::lead3();
        let mut core = core_of(w, cfg);
        let mut bus = WorldBus::new(w);
        if let Some(s) = from {
            let _ = ngfxe_emu_state::load(LEAD3_SECTION.name, &mut *core, &s.lead3);
            bus.mem.clone_from(&s.mem);
            bus.io.at = s.io_at;
        }
        let shadow = opts.lockstep.then(|| {
            let mut c = core_of(w, cfg);
            let mut b = WorldBus::new(w);
            if let Some(s) = from {
                let _ = ngfxe_emu_state::load(LEAD3_SECTION.name, &mut *c, &s.lead3);
                b.mem.clone_from(&s.mem);
                b.io.at = s.io_at;
            }
            b.log = Some(Vec::new());
            (c, b)
        });
        if opts.lockstep {
            bus.log = Some(Vec::new());
        }
        let start = from.map_or(0, |s| s.k);
        let i0 = core.instret();
        Replay {
            n: w.steps.len(),
            opts,
            core,
            bus,
            shadow,
            block_writes: Vec::new(),
            horizon: w.horizons(),
            ends: if opts.cut_steps { w.step_ends() } else { None },
            start,
            k: start,
            ev: w.events.partition_point(|e| (e.step as usize) < start),
            rw: w.rewrites.partition_point(|r| (r.0 as usize) < start),
            li: w.lines.partition_point(|l| (l.0 as usize) <= start).saturating_sub(1),
            lines_now: u64::MAX,
            rep: Report::default(),
            i0,
            interp_by: FxMap::default(),
            interp_rows: FxMap::default(),
            done: start >= w.steps.len(),
        }
    }

    /// The step it stands at, and the world's steps.
    #[must_use]
    pub fn at(&self) -> (usize, usize) {
        (self.k, self.n)
    }

    /// Whether it has ended (the world's last step, or the core stopped).
    #[must_use]
    pub fn done(&self) -> bool {
        self.done
    }

    /// The warm start where the replay stands: `xl` makes the blocks of `profile` (a cache's
    /// [`ngfxe_xlat_c55x::cache::Cache::profile`]) from the code as it stands, ahead of running; the blocks made.
    pub fn warm<E: Executor<C55x>>(
        &mut self,
        xl: &mut Dispatcher<E>,
        profile: &[ngfxe_xlat_c55x::cache::ProfileEntry],
    ) -> u64 {
        xl.warm(&mut self.core, &mut self.bus, profile)
    }

    /// Runs on for at least `steps` steps (a chain of blocks may pass them) or to the end, by `xl` when translating:
    /// whether it has ended. `w` is the world it was made from. The time spent here is added to the report's.
    pub fn run<E: Executor<C55x>>(
        &mut self,
        w: &World,
        xl: &mut Dispatcher<E>,
        steps: usize,
        now: &dyn Fn() -> f64,
    ) -> bool {
        let t0 = now();
        let n = self.n.min(w.steps.len());
        let until = self.k.saturating_add(steps).min(n);
        let opts = self.opts;
        let core = &mut *self.core;
        let bus = &mut self.bus;
        let rep = &mut self.rep;
        while self.k < until && !self.done {
            let k = self.k;
            if opts.snap_at != 0 && rep.snap.is_none() && k >= opts.snap_at as usize {
                rep.snap = Some(Snap {
                    k,
                    lead3: ngfxe_emu_state::save(LEAD3_SECTION.name, &mut *core).unwrap_or_default(),
                    mem: bus.mem.clone(),
                    io_at: bus.io.at,
                });
            }
            // the world's changes landing before this step
            while self.ev < w.events.len() && w.events[self.ev].step as usize <= k {
                let e = w.events[self.ev];
                self.ev += 1;
                bus.set_word(e.word, e.value);
                core.invalidate(e.word * 2, e.word * 2 + 2);
                if let Some((c, b)) = self.shadow.as_mut() {
                    b.set_word(e.word, e.value);
                    c.invalidate(e.word * 2, e.word * 2 + 2);
                }
            }
            while self.rw < w.rewrites.len() && w.rewrites[self.rw].0 as usize <= k {
                let (_, lo, hi) = w.rewrites[self.rw];
                self.rw += 1;
                core.invalidate(lo, hi);
                if let Some((c, _)) = self.shadow.as_mut() {
                    c.invalidate(lo, hi);
                }
            }
            while self.li + 1 < w.lines.len() && w.lines[self.li + 1].0 as usize <= k {
                self.li += 1;
            }
            let lines = w.lines.get(self.li).filter(|l| l.0 as usize <= k).map_or(0, |l| l.1);
            if lines != self.lines_now {
                self.lines_now = lines;
                core.set_irq_inputs(IrqInputs(lines));
                if let Some((c, _)) = self.shadow.as_mut() {
                    c.set_irq_inputs(IrqInputs(lines));
                }
            }
            // the repeated-NOP wait: as the machine's core passes a repeated NOP's iterations as time, so does the
            // translated replay's -- up to the world's next change (a line, a word, a rewrite), a snapshot's step and
            // the stretch's end; the boundary taken as the step takes it (`Lead3::run_ahead_with`)
            let mut bounded = None;
            if opts.translate
                && let Some(nw) = core.nop_wait()
            {
                let mut next = until;
                if let Some(l) = w.lines.get(self.li + 1) {
                    next = next.min(l.0 as usize);
                }
                if let Some(e) = w.events.get(self.ev) {
                    next = next.min(e.step as usize);
                }
                if let Some(r) = w.rewrites.get(self.rw) {
                    next = next.min(r.0 as usize);
                }
                if opts.snap_at != 0 && rep.snap.is_none() {
                    next = next.min(opts.snap_at as usize);
                }
                let room = next.saturating_sub(k) as u64;
                if room > 1 {
                    let before = (*core.regs(), *core.tripwires());
                    match core.boundary(bus) {
                        Boundary::Open if (*core.regs(), *core.tripwires()) == before => {
                            let m = room.min(u64::from(nw.left));
                            core.nop_apply(nw, m);
                            rep.passed += m;
                            if let Some(sh) = self.shadow.as_mut() {
                                for _ in 0..m {
                                    let _ = sh.0.step(&mut sh.1);
                                }
                                lockstep_check(core, bus, sh, &mut self.block_writes, rep, k, &|| {
                                    format!("after a repeated NOP's {m} iteration(s) passed as time")
                                });
                            }
                            self.k += m as usize;
                            if self.k < n
                                && let Some(want) = w.steps[self.k].bundle
                                && !w.steps[self.k].entry
                                && core.regs().pc != want
                            {
                                rep.diverged += 1;
                            }
                            continue;
                        }
                        b => bounded = Some(b),
                    }
                }
            }
            let mut why = "the interpreter alone";
            if opts.translate && bounded.is_none() {
                let until = match &self.ends {
                    Some(e) => self.horizon[k].min(e[k]),
                    None => self.horizon[k],
                };
                let budget = u64::from(until).saturating_sub(k as u64);
                let writes = opts.lockstep.then_some(&mut self.block_writes);
                let pc0 = core.regs().pc;
                match xl.try_run(core, bus, budget, writes) {
                    Ok(done) => {
                        let done = done as usize;
                        if let Some(sh) = self.shadow.as_mut() {
                            for _ in 0..done {
                                let _ = sh.0.step(&mut sh.1);
                            }
                            let pc = core.regs().pc;
                            let rows: Vec<&str> = xl
                                .cache
                                .variants()
                                .filter(|v| v.pc == pc0)
                                .flat_map(|v| v.rows.iter())
                                .filter_map(|r| ngfxe_isa_c55x::table::ROWS.get(usize::from(*r)).map(|r| r.syntax))
                                .collect();
                            lockstep_check(core, bus, sh, &mut self.block_writes, rep, k, &|| {
                                format!(
                                    "after a block run from {pc0:06X}, pc now {pc:06X}, {done} step(s), rows {rows:?}"
                                )
                            });
                        }
                        self.k += done;
                        // the next recorded bundle must be where the blocks left the pc
                        if self.k < n
                            && let Some(want) = w.steps[self.k].bundle
                            && !w.steps[self.k].entry
                            && core.regs().pc != want
                        {
                            rep.diverged += 1;
                        }
                        continue;
                    }
                    Err(e) => why = e,
                }
            }
            // the interpreter: one step
            let i_before = core.instret();
            let pc_before = core.regs().pc;
            // the step's second half when its boundary was taken above (`Lead3::step`'s)
            let st = match bounded {
                None => core.step(bus),
                Some(Boundary::Stopped) => Step::Stopped,
                Some(Boundary::Idle) => Step::Idle,
                Some(Boundary::Open | Boundary::Taken(_)) => core.bundle(bus),
            };
            if opts.diag {
                let d = core.instret() - i_before;
                self.interp_by.entry(why.as_ptr() as usize).or_insert((why, 0)).1 += d;
                if core.last().bundle.is_some() {
                    self.interp_rows
                        .entry((why.as_ptr() as usize, pc_before))
                        .or_insert((why, 0))
                        .1 += d;
                }
            }
            if let Some(sh) = self.shadow.as_mut() {
                let _ = sh.0.step(&mut sh.1);
                lockstep_check(core, bus, sh, &mut self.block_writes, rep, k, &|| {
                    String::from("after an interpreted step")
                });
            }
            if core.last().bundle != w.steps[k].bundle {
                rep.diverged += 1;
            }
            self.k += 1;
            if st == Step::Stopped {
                self.done = true;
            }
        }
        if self.k >= n {
            self.done = true;
        }
        rep.seconds += now() - t0;
        self.done
    }

    /// The report: the end's hashes, the counts, `xl`'s statistics.
    #[must_use]
    pub fn finish<E: Executor<C55x>>(mut self, xl: &Dispatcher<E>) -> Report {
        let mut rep = core::mem::take(&mut self.rep);
        let core = &mut *self.core;
        rep.steps = (self.k - self.start) as u64;
        rep.instructions = core.instret() - self.i0;
        rep.lead3 = ngfxe_emu_state::hash(LEAD3_SECTION.name, &mut *core).map_or(0, |h| h.0);
        rep.mem = self.bus.hash();
        if let Some((_, b)) = self.shadow.as_ref()
            && b.hash() != rep.mem
        {
            rep.mismatches += 1;
            rep.first_mismatch.push(String::from("the memory at the end"));
        }
        rep.dispatch = xl.stats();
        rep.x_instr = rep.dispatch.instrs;
        rep.blocks = xl.cache.len() as u64;
        if self.opts.diag {
            let mut by: FxMap<&'static str, u64> = FxMap::default();
            for (wy, c) in self.interp_by.into_values() {
                *by.entry(wy).or_insert(0) += c;
            }
            rep.interp_by = by.into_iter().collect();
            rep.interp_by.sort_by_key(|x| core::cmp::Reverse(x.1));
            let mut pcs: Vec<((&'static str, u32), u64)> = self
                .interp_rows
                .iter()
                .map(|(&(_, pc), &(wy, c))| ((wy, pc), c))
                .collect();
            pcs.sort_by_key(|x| core::cmp::Reverse(x.1));
            pcs.truncate(200);
            rep.interp_pcs = pcs;
            let mut rows: FxMap<(&'static str, String), u64> = FxMap::default();
            for ((_, pc), (wy, c)) in self.interp_rows {
                *rows.entry((wy, rows_at(&mut self.bus, pc))).or_insert(0) += c;
            }
            rep.interp_rows = rows.into_iter().collect();
            rep.interp_rows.sort_by_key(|x| core::cmp::Reverse(x.1));
        }
        rep
    }
}

impl ngfxe_emu_core::StepCrossing for WorldBus {}

/// **A bus of the internal RAM alone** (a loop's, [`loop_world`]): the program and the data in the RAM's bytes, no I/O
/// (a port's access faults), nothing counted.
pub struct RamBus {
    /// The RAM (data word `w` at bytes `2w`, `2w + 1`, most significant first; a fetch past it reads 0).
    pub ram: Vec<u8>,
    ports: ngfxe_xlat_c55x::NoPorts,
}

impl RamBus {
    /// The bus over `ram`.
    #[must_use]
    pub const fn new(ram: Vec<u8>) -> RamBus {
        RamBus {
            ram,
            ports: ngfxe_xlat_c55x::NoPorts,
        }
    }
}

impl C55xBus for RamBus {
    fn fetch(&mut self, addr: u32, buf: &mut [u8]) -> usize {
        for (i, b) in buf.iter_mut().enumerate() {
            *b = self.ram.get((addr as usize + i) & 0xFF_FFFF).copied().unwrap_or(0);
        }
        buf.len()
    }

    fn read(&mut self, word: u32, _: Origin) -> Result<u16, BusFault> {
        let a = (word as usize & 0xFFFF) * 2;
        Ok(u16::from_be_bytes([self.ram[a], self.ram[a + 1]]))
    }

    fn write(&mut self, word: u32, value: u16, _: Origin) -> Result<(), BusFault> {
        let a = (word as usize & 0xFFFF) * 2;
        self.ram[a..a + 2].copy_from_slice(&value.to_be_bytes());
        Ok(())
    }

    fn io_read(&mut self, _: u16, _: Origin) -> Result<u16, BusFault> {
        Err(BusFault::Unmapped)
    }

    fn io_write(&mut self, _: u16, _: u16, _: Origin) -> Result<(), BusFault> {
        Err(BusFault::Unmapped)
    }
}

impl ngfxe_emu_core::StepCrossing for RamBus {}

impl Ram for RamBus {
    fn with_parts(&mut self, f: &mut dyn FnMut(&mut [u8], &mut dyn ngfxe_xlat_c55x::Ports)) {
        f(&mut self.ram, &mut self.ports);
    }
}

/// **The registers as a test's program starts** (a loop's, a window's): both stacks set up — SP 3000h, SSP 3800h, the
/// dual slow configuration — and interrupts masked.
pub fn start_regs(r: &mut ngfxe_cpu_c55x::Regs) {
    r.sp_init = true;
    r.ssp_init = true;
    r.sp = 0x3000;
    r.ssp = 0x3800;
    r.stack = ngfxe_cpu_c55x::StackMode::DualSlow;
    ngfxe_cpu_c55x::status::set(ngfxe_cpu_c55x::StatusLayout::Lead3, r, ngfxe_cpu_c55x::Mode::Intm, true);
}

/// **A loop of `bundles` bundles at 8000h** (a block entry's cost, apart from any block's work): `bundles − 1` NOPs
/// (`0010000E`) and a branch back (`B L7`, `0100101E 0LLLLLLL`), in a RAM of its own; the core there, its registers as
/// [`start_regs`] sets them.
#[must_use]
pub fn loop_world(bundles: u32) -> (Box<Lead3<RamBus>>, RamBus) {
    let mut ram = alloc::vec![0u8; RAM_BYTES];
    let at = 0x8000usize;
    let n = (bundles as usize).saturating_sub(1);
    ram[at..at + n].fill(0x20);
    let back = -(n as i32 + 2);
    ram[at + n] = 0x4A;
    ram[at + n + 1] = (back as u8) & 0x7F;
    let mut core: Box<Lead3<RamBus>> = Box::new(Lead3::new(Config::lead3()));
    start_regs(core.regs_mut());
    core.force_pc(0x8000);
    (core, RamBus::new(ram))
}

/// Replays `w` from its start, or from snapshot `from`: the interpreter alone, or the translator over executor `exec`
/// (made fresh unless `xl` is given — a warm cache), in lockstep with a shadow interpreter when asked; `now` the
/// caller's clock in seconds (the library reads none). [`Replay`] in one slice.
pub fn replay<E: Executor<C55x>>(
    w: &World,
    from: Option<&Snap>,
    xl: &mut Dispatcher<E>,
    opts: ReplayOptions,
    now: &dyn Fn() -> f64,
) -> Report {
    let mut r = Replay::new(w, from, opts);
    r.run(w, xl, usize::MAX, now);
    r.finish(xl)
}

/// A translator over `exec` with the dispatcher's options of `opts` (a fresh cache).
#[must_use]
pub fn translator<E: Executor<C55x>>(exec: E, opts: &ReplayOptions) -> Dispatcher<E> {
    Dispatcher::new(exec, opts.dispatch)
}

#[cfg(test)]
mod tests {
    use alloc::string::String;
    use alloc::vec;

    use super::{Event, Report, Snap, Step1, World};

    /// A world with every part: steps with and without a bundle, entries, a pc going back and far on, a machine step
    /// going back (its delta wraps).
    fn sample() -> World {
        World {
            label: String::from("a world"),
            steps: vec![
                Step1 {
                    bundle: Some(0x8000),
                    entry: false,
                },
                Step1 {
                    bundle: None,
                    entry: true,
                },
                Step1 {
                    bundle: Some(0x7FF0),
                    entry: true,
                },
                Step1 {
                    bundle: Some(0xFF_FFFE),
                    entry: false,
                },
            ],
            mem0: vec![(0x10, vec![1, 2, 3]), (0x8000, vec![0x20; 5])],
            events: vec![Event {
                step: 1,
                word: 0x1234,
                value: 0xBEEF,
            }],
            io: vec![0, 0xFFFF, 300],
            lines: vec![(0, 0), (2, u64::MAX)],
            rewrites: vec![(3, 0x8000, 0x8010)],
            mstep: vec![5, 5, 3, 1 << 40],
            lead3: vec![9, 8, 7],
        }
    }

    /// **`XLW1`'s bytes**: a world written as they were recorded, read back whole; a short or foreign one refused.
    #[test]
    fn a_world_reads_and_writes_as_xlw1() {
        let b = sample().to_bytes();
        let ff = [0xFF; 9];
        let want = [
            &b"XLW1"[..],
            &[7],
            b"a world",
            &[3, 9, 8, 7],
            // the memory's ranges: their count, each its start, its length and its bytes
            &[2, 0x10, 3, 1, 2, 3, 0x80, 0x80, 2, 5, 0x20, 0x20, 0x20, 0x20, 0x20],
            // the steps: each a zigzag delta of the pc << 2, 1 for a bundle, 2 for an entry
            &[4, 0x81, 0x80, 0x10, 2, 0x7F, 0xF1, 0x80, 0xF0, 0x3F],
            &[2, 0, 0, 2],
            &ff,
            &[1],
            &[3, 0, 0xFF, 0xFF, 3, 0xAC, 2],
            &[1, 1, 0xB4, 0x24, 0xEF, 0xFD, 2],
            &[1, 3, 0x80, 0x80, 2, 0x90, 0x80, 2],
            // the machine steps: each its delta from the last, wrapping
            &[4, 5, 0, 0xFE],
            &ff[..8],
            &[1, 0xFD, 0xFF, 0xFF, 0xFF, 0xFF, 0x1F],
        ]
        .concat();
        assert_eq!(b, want);
        let back = World::from_bytes(&b).unwrap();
        assert_eq!(back.to_bytes(), b);
        assert_eq!(back.label, "a world");
        assert_eq!(back.steps, sample().steps);
        assert_eq!(back.mstep, sample().mstep);
        assert!(World::from_bytes(&b[..b.len() - 1]).is_err());
        assert!(World::from_bytes(b"XLW2").is_err());
        assert!(World::from_bytes(b"XL").is_err());
    }

    /// The gate's comparisons: a run's against the interpreter's, each named with both values; a snapshot's against
    /// another, each part apart.
    #[test]
    fn the_gate_compares_what_it_names() {
        let interp = Report {
            lead3: 7,
            mem: 8,
            instructions: 9,
            ..Report::default()
        };
        let run = Report {
            mismatches: 1,
            diverged: 2,
            lead3: 7,
            mem: 3,
            instructions: 9,
            ..Report::default()
        };
        assert_eq!(
            run.against(&interp).map(|(_, got, want)| (got, want)),
            [(1, 0), (2, 0), (7, 7), (3, 8), (9, 9)]
        );
        let a = Snap {
            k: 4,
            lead3: vec![1],
            mem: vec![2, 3],
            io_at: 5,
        };
        assert!(a.against(&a.clone()).iter().all(|c| c.1));
        let b = Snap {
            mem: vec![2, 4],
            ..a.clone()
        };
        assert_eq!(a.against(&b).map(|c| c.1), [true, true, false, true]);
    }
}
