// SPDX-License-Identifier: MPL-2.0

//! A TIKU DSP's loaders, walked: from the reset target, the boot block and everything it copies and calls are executed
//! in a small interpreter over the DSP's memory as the MCU leaves it (the window, the vector page, the boot block and
//! the descriptor), and every block copy is recorded. What it copies out of the window is the program's [`Load`]s. No
//! fixed address and no byte pattern: the walk reads what the code does.
//!
//! What the loaders do \[C:fw: the 6230's 03.14, 04.44 and 05.50\]: the A-DSP's boot block tests its RAM with three
//! patterns, copies a second stage into RAM, writes the C runtime's initialisation records (a word count, a 24-bit
//! address and a space byte, then the data, to data or to I/O space), and calls the second stage, which copies the
//! sections of its section table (each `RPT CSR; MOV *AR6+, *AR1+`) and checks each against the table's XOR-16 before
//! it calls the program. The C-DSP's boot block copies its descriptor, branches on the start's mode, writes its
//! initialisation records, copies six ranges out of the window (a routine given the source's first and last address,
//! the destination and the unit, adding the program's page to the source) and calls the code it copied, which copies
//! two or three more by the mode. Neither unpacks anything: every load is a word-for-word copy.
//!
//! The interpreter executes only the forms it models (loads, stores and moves of registers and memory with the
//! AR-indirect, absolute and `mmap`/`port` operands, the dual-operand move, the logic and the shifts,
//! `CMP`/`BTST`/`BAND`, `RPT`, `RPTB` with nested blocks counted by `BRC0` and `BRC1`, `XCCPART`, `BCC` on any
//! condition it can decide, `CALL`/`RET` with an accumulator's target and the return address on the data stack,
//! `PSH`/`POP`, `AADD` on `SP`) and treats status-bit writes and `IDLE` as nothing. Values are known or unknown: the
//! window and what was copied or stored with a known value are known; I/O reads and anything else are unknown. RAM is
//! word-addressed, program byte `p` being data word `p / 2` (one memory).
//!
//! Unknowns: a forward branch (or a conditional call, return or `XCCPART`) whose condition the walk cannot decide forks
//! the walk. Both outcomes are followed, up to [`Limits::paths`] paths, and a load is reported with the number of paths
//! that make it. A backward branch whose condition it cannot decide is taken to fall through (a poll that ends \[S\]),
//! and the descriptor's mode words are left unknown so that every mode's loads are seen. A call into code the
//! interpreter cannot follow (an unmodelled form, a value it needs and lacks, too many steps; the program itself, when
//! the loaders call it) is opaque: the walk forgets the registers and returns to the caller, and the loads made before
//! it stay. At the top level the same ends the path. `B $` ends a path ([`End::Halt`]).
//!
//! Page model: an AR-indirect data address is `page:ARn`, the page being `MDP05` for AR0–AR5 and `MDP67` for AR6–AR7,
//! as `dsp::boot` reads the UPP's handler (the pre-revision-2 model, \[R: TI US 6,363,470\]); the loaders' table reads
//! land on their tables with it \[C:fw\].

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use ngfxe_isa_c55x::decode::{Insn, decode};
use ngfxe_isa_c55x::field::sext;
use ngfxe_isa_c55x::operand::{MemMode, Modifier, ar_modifier, dual_modifier, mem_mode};
use ngfxe_isa_c55x::table::{Flow as RowFlow, Qual};

use super::{BOOT_BYTES, DESCRIPTOR_WORDS, Handover, VECTOR_BYTES, VECTOR_PAGE, WINDOW_BYTES, WINDOW_DATA, Window};
use crate::dsp::walk::{AC_MASK, Reg, Regs, V, reg, shift, signed};

/// What the walk may spend.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Instructions a path may take (a repeated instruction counts each time).
    pub steps: u64,
    /// Instructions one followed call may take before it is made opaque.
    pub callee_steps: u64,
    /// Calls deep.
    pub depth: usize,
    /// Paths in all.
    pub paths: usize,
}

impl Limits {
    /// Room for the A-DSP's RAM test (≈ 1.5 M steps on 05.50, at the boot block's top level) and for the largest copy
    /// (≈ 32 K words) in one call many times over; the program a loader calls last is made opaque after
    /// [`Limits::callee_steps`] of its own.
    pub const DEFAULT: Limits = Limits {
        steps: 16_000_000,
        callee_steps: 250_000,
        depth: 8,
        paths: 32,
    };
}

/// One load: words copied out of the window into the DSP's memory by one copy instruction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Load {
    /// The copy instruction's program address.
    pub site: u32,
    /// The first source word: a window data word address.
    pub src: u32,
    /// The first destination word: a data word address (I/O when `io`).
    pub dst: u32,
    /// The words.
    pub words: u32,
    /// Whether the destination is in I/O space.
    pub io: bool,
    /// The paths that make it.
    pub paths: u16,
}

impl Load {
    /// The flash address of its first source byte.
    #[must_use]
    pub const fn flash(&self) -> Option<u32> {
        if self.src < WINDOW_DATA {
            return None;
        }
        Some(Window::flash_of_word(self.src))
    }

    /// Its bytes.
    #[must_use]
    pub const fn bytes(&self) -> u32 {
        self.words.saturating_mul(2)
    }

    /// The program byte address of its destination (for a data-space destination).
    #[must_use]
    pub const fn dst_program(&self) -> u32 {
        self.dst.wrapping_mul(2)
    }
}

/// How a path ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum End {
    /// At a `B $`.
    Halt(u32),
    /// A return with nothing to return to.
    Return(u32),
    /// The step limit, at this address.
    Limit(u32),
    /// A form the interpreter does not model, at the top level.
    Unmodelled(u32),
    /// A value the instruction needs and the walk lacks, at the top level.
    Unknown(u32),
    /// Code it cannot fetch (unknown or no memory), at this address.
    NoCode(u32),
}

/// Something the walk took as given.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Assumption {
    /// A backward conditional branch whose condition it could not decide was taken to fall through \[S\].
    PollEnds(u32),
    /// The call at this address was made opaque: its target, and why.
    Opaque {
        /// The call's address.
        site: u32,
        /// Its target.
        target: u32,
        /// Why it was not followed to its return.
        why: End,
    },
    /// The path limit was reached at this undecided branch: only its first outcome was followed.
    PathLimit(u32),
}

/// What the walk of one DSP's loaders found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Walk {
    /// The paths followed.
    pub paths: u16,
    /// The loads out of the window, each once, in the order the walk first made them (a later load over the same
    /// destination wins); each with the number of paths that make it.
    pub loads: Vec<Load>,
    /// How each path ended.
    pub ends: Vec<End>,
    /// What it took as given, each once.
    pub assumptions: Vec<Assumption>,
    /// Instructions executed on all paths.
    pub steps: u64,
    /// The targets of every call the walk made (followed or opaque), each once, ascending: where the program's code
    /// starts, for a descent.
    pub calls: Vec<u32>,
    /// The last value any path wrote to `IVPD` (MMR `0x49`) and to `IVPH` (`0x4A`): the vectors' pages.
    pub ivp: (Option<u16>, Option<u16>),
}

impl Walk {
    /// The bytes its loads copy out of the window (each distinct load once).
    #[must_use]
    pub fn loaded_bytes(&self) -> u64 {
        self.loads.iter().map(|l| u64::from(l.bytes())).sum()
    }
}

/// Why the walk could not start.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum WalkError {
    /// The vector record or the boot block is not in the window.
    #[error("the hand-over's pieces lie outside the window")]
    Window,
}

/// A 40-bit value sign-extended from bit `bits - 1`.
fn sx(v: u64, bits: u32) -> u64 {
    let s = 64u32.saturating_sub(bits);
    (((v << s) as i64) >> s) as u64 & AC_MASK
}

/// The registers the walk tracks: the ones both walkers do, the block-repeat counters and the stack pointer.
#[derive(Clone, Debug, Default)]
struct Cpu {
    regs: Regs,
    brc: [V; 2],
    sp: V,
    /// The halves (low, high) written through `mmap` into an accumulator whose value is unknown: when both are known
    /// the accumulator is, its guard bits taken as zero \[S\].
    halves: [(Option<u16>, Option<u16>); 4],
}

impl Cpu {
    /// Forgets what a callee could have changed: every register but the stack pointer.
    fn forget(&mut self) {
        let sp = self.sp;
        *self = Cpu::default();
        self.sp = sp;
    }

    fn get(&self, r: Reg) -> V {
        self.regs.get(r)
    }

    /// Writes a register: an accumulator's write drops the halves kept for it.
    fn set(&mut self, r: Reg, v: V) {
        self.regs.set(r, v);
        if let Reg::Ac(n) = r
            && let Some(h) = self.halves.get_mut(n)
        {
            *h = (None, None);
        }
    }

    /// An MMR's value: the stack pointer and the block-repeat counters, or a register both walkers track.
    fn mmr_read(&self, a: u8) -> V {
        match a {
            0x18 => self.sp,
            0x1A => self.brc.first().copied().flatten(),
            0x39 => self.brc.get(1).copied().flatten(),
            _ => self.regs.mmr_read(a),
        }
    }
}

/// The DSP's memory below the window: words stored one by one, and runs copied out of the window (a later write
/// wins: a copy drops the single words under it).
#[derive(Clone, Debug, Default)]
struct Ram {
    words: BTreeMap<u32, Option<u16>>,
    runs: Vec<(u32, u32, u32)>,
    stack: BTreeMap<u16, V>,
}

impl Ram {
    /// A word stored one by one (`None` when unknown or never stored).
    fn read(&self, w: u32) -> Option<u16> {
        self.words.get(&w).copied().flatten()
    }

    /// The window word a RAM word was copied from, when the latest write to it was a run out of the window.
    fn origin(&self, w: u32) -> Option<u32> {
        if self.words.contains_key(&w) {
            return None;
        }
        self.runs
            .iter()
            .rev()
            .find(|(d, n, _)| w >= *d && w.wrapping_sub(*d) < *n)
            .map(|(d, _, s)| s.wrapping_add(w.wrapping_sub(*d)))
    }

    fn write(&mut self, w: u32, v: Option<u16>) {
        self.words.insert(w, v);
    }

    /// Words `[dst, dst + n)` now hold the window's words from `src`.
    fn map(&mut self, dst: u32, n: u32, src: u32) {
        let end = dst.saturating_add(n);
        let keys: Vec<u32> = self.words.range(dst..end).map(|(k, _)| *k).collect();
        for k in keys {
            self.words.remove(&k);
        }
        // extend the last run when this continues it
        if let Some((d, m, s)) = self.runs.last_mut()
            && d.wrapping_add(*m) == dst
            && s.wrapping_add(*m) == src
        {
            *m = m.wrapping_add(n);
            return;
        }
        self.runs.push((dst, n, src));
    }
}

/// One copy a path made: a run of words moved by one instruction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Copy {
    site: u32,
    src: u32,
    dst: u32,
    words: u32,
    io: bool,
}

/// An active block repeat: the block's first instruction, its last instruction's address, the passes left.
#[derive(Clone, Copy, Debug)]
struct Block {
    start: u32,
    last: u32,
    left: u64,
    level: usize,
}

/// A call being followed: where it returns, where it was made, its target, the steps at its start.
#[derive(Clone, Copy, Debug)]
struct Frame {
    ret: u32,
    site: u32,
    target: u32,
    steps: u64,
    /// The stack pointer before the call pushed its return.
    sp: V,
    /// The blocks active at the call.
    blocks: usize,
}

/// One path's state.
#[derive(Clone, Debug)]
struct State {
    cpu: Cpu,
    ram: Ram,
    pc: u32,
    frames: Vec<Frame>,
    blocks: Vec<Block>,
    steps: u64,
    copies: Vec<Copy>,
    /// What this path wrote to `IVPD` and `IVPH`.
    ivp: (Option<u16>, Option<u16>),
}

/// Where a memory operand points.
#[derive(Clone, Copy, Debug)]
enum Loc {
    Data(u32),
    Io,
    Mmr(u8),
}

/// What an instruction does to the flow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Next {
    Seq,
    Goto(u32),
    Call(u32),
    Ret,
    Halt,
    /// The next instruction runs this many times.
    Repeat(u64),
    /// The next instruction is skipped (`XCCPART` false).
    Skip,
}

/// Why one instruction could not be executed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stop {
    Unmodelled,
    Unknown,
}

type R<T> = Result<T, Stop>;

/// The walker over one DSP's memory.
struct Walker<'a> {
    window: &'a Window,
    limits: Limits,
    assumptions: Vec<Assumption>,
    /// Forked paths that ended at once (a fork into `B $`, a return with nothing to return to).
    finished: Vec<(State, End)>,
    /// Every call's target.
    calls: Vec<u32>,
}

/// The longest instruction with its qualifiers, read for one decode.
const FETCH: u32 = 12;

impl Walker<'_> {
    fn note(&mut self, a: Assumption) {
        if !self.assumptions.contains(&a) {
            self.assumptions.push(a);
        }
    }

    /// A data word: the window's, or RAM's.
    fn word(&self, st: &State, w: u32) -> Option<u16> {
        if w >= WINDOW_DATA {
            return self.window.word(w);
        }
        match st.ram.origin(w) {
            Some(s) => self.window.word(s),
            None => st.ram.read(w),
        }
    }

    /// The bytes at program byte address `p`, enough for one instruction, or `None` when any is unknown.
    fn fetch(&self, st: &State, p: u32) -> Option<Vec<u8>> {
        let mut out = Vec::new();
        let first = p >> 1;
        let words = FETCH.wrapping_add(2) / 2;
        for k in 0..words {
            match self.word(st, first.wrapping_add(k)) {
                Some(w) => out.extend_from_slice(&w.to_be_bytes()),
                None if k == 0 => return None,
                None => break,
            }
        }
        let skip = (p & 1) as usize;
        out.get(skip..).filter(|b| !b.is_empty()).map(<[u8]>::to_vec)
    }

    /// A register's value as a 16-bit word moved into an accumulator: sign-extended (`SXMD` set).
    fn widen(r: Reg, v: u64) -> u64 {
        match r {
            Reg::Ac(_) => v & AC_MASK,
            _ => sx(v & 0xFFFF, 16),
        }
    }

    fn mmr_write(cpu: &mut Cpu, a: u8, v: V) {
        let v16 = v.map(|x| x & 0xFFFF);
        let mut half = |n: usize, shift: u32, mask: u64| {
            let (Some(x), Some(h)) = (cpu.regs.ac.get_mut(n), cpu.halves.get_mut(n)) else {
                return;
            };
            *x = match (*x, v16) {
                (Some(old), Some(nv)) => Some((old & !(mask << shift) | (nv & mask) << shift) & AC_MASK),
                (None, Some(nv)) if shift < 32 => {
                    // a half into an unknown accumulator: kept until the other half is written
                    if shift == 0 {
                        h.0 = Some(nv as u16);
                    } else {
                        h.1 = Some(nv as u16);
                    }
                    match *h {
                        (Some(lo), Some(hi)) => Some(u64::from(hi) << 16 | u64::from(lo)),
                        _ => None,
                    }
                }
                _ => None,
            };
            if x.is_some() || v16.is_none() {
                *h = (None, None);
            }
        };
        match a {
            0x08 => half(0, 0, 0xFFFF),
            0x09 => half(0, 16, 0xFFFF),
            0x0A => half(0, 32, 0xFF),
            0x0B => half(1, 0, 0xFFFF),
            0x0C => half(1, 16, 0xFFFF),
            0x0D => half(1, 32, 0xFF),
            0x24 => half(2, 0, 0xFFFF),
            0x25 => half(2, 16, 0xFFFF),
            0x26 => half(2, 32, 0xFF),
            0x28 => half(3, 0, 0xFFFF),
            0x29 => half(3, 16, 0xFFFF),
            0x2A => half(3, 32, 0xFF),
            0x0E => cpu.set(Reg::T(3), v16),
            0x10..=0x17 => cpu.set(Reg::Ar(usize::from(a & 7)), v16),
            0x18 => cpu.sp = v16,
            0x1A => {
                if let Some(x) = cpu.brc.get_mut(0) {
                    *x = v16;
                }
            }
            0x20..=0x23 => cpu.set(Reg::T(usize::from(a & 3)), v16),
            0x2B => cpu.regs.dph = v.map(|x| x & 0x7F),
            0x2C => cpu.regs.mdp05 = v.map(|x| x & 0x7F),
            0x2D => cpu.regs.mdp67 = v.map(|x| x & 0x7F),
            0x39 => {
                if let Some(x) = cpu.brc.get_mut(1) {
                    *x = v16;
                }
            }
            0x3B => cpu.regs.csr = v16,
            _ => {}
        }
    }

    /// Where the single memory operand of `insn` points, applying its AR modification (`dbl` steps by two).
    fn locate(st: &mut State, insn: &Insn, dbl: bool) -> R<Loc> {
        let a = insn.mem_byte().ok_or(Stop::Unmodelled)?;
        let k = match insn.form {
            ngfxe_isa_c55x::decode::Form::Known(k) => k,
            ngfxe_isa_c55x::decode::Form::Unknown(_) => return Err(Stop::Unmodelled),
        };
        let port = k.quals.has(Qual::PortRead) || k.quals.has(Qual::PortWrite);
        let step: u64 = if dbl { 2 } else { 1 };
        let data = |page: u64, off: u64| (((page & 0x7F) << 16) | (off & 0xFFFF)) as u32;
        let (at, n, post): (u64, usize, Option<u64>) = match mem_mode(a) {
            MemMode::Direct(d) => {
                return if k.quals.has(Qual::Mmap) {
                    Ok(Loc::Mmr(d))
                } else {
                    Err(Stop::Unmodelled)
                };
            }
            MemMode::Abs16 => {
                let dph = st.cpu.regs.dph.ok_or(Stop::Unknown)?;
                return Ok(if port {
                    Loc::Io
                } else {
                    Loc::Data(data(dph, u64::from(k.ext)))
                });
            }
            MemMode::Abs23 => return Ok(Loc::Data(k.ext & 0x7F_FFFF)),
            MemMode::Port16 => return Ok(Loc::Io),
            MemMode::Cdp(_) => return Err(Stop::Unmodelled),
            MemMode::Ar { n, code } => {
                let n = usize::from(n);
                let ar = st.cpu.regs.ar.get(n).copied().flatten().ok_or(Stop::Unknown)?;
                let t = |i: usize| st.cpu.regs.t.get(i).copied().flatten().ok_or(Stop::Unknown);
                // ARMS read as 0, its reset value: the DSP-mode forms [S]
                match ar_modifier(code, false, k.ext as u16) {
                    Some(Modifier::None) => (ar, n, None),
                    Some(Modifier::PostInc) => (ar, n, Some(ar.wrapping_add(step))),
                    Some(Modifier::PostDec) => (ar, n, Some(ar.wrapping_sub(step))),
                    Some(Modifier::PostAddT0) => (ar, n, Some(ar.wrapping_add(t(0)?))),
                    Some(Modifier::PostSubT0) => (ar, n, Some(ar.wrapping_sub(t(0)?))),
                    Some(Modifier::IndexT0) => (ar.wrapping_add(t(0)?), n, None),
                    Some(Modifier::Index(kk)) => (ar.wrapping_add(kk as i16 as i64 as u64), n, None),
                    Some(Modifier::PreAdd(kk)) => {
                        let v = ar.wrapping_add(kk as i16 as i64 as u64);
                        (v, n, Some(v))
                    }
                    Some(Modifier::PostAddT1) => (ar, n, Some(ar.wrapping_add(t(1)?))),
                    Some(Modifier::PostSubT1) => (ar, n, Some(ar.wrapping_sub(t(1)?))),
                    Some(Modifier::IndexT1) => (ar.wrapping_add(t(1)?), n, None),
                    Some(Modifier::PreInc) => {
                        let v = ar.wrapping_add(step);
                        (v, n, Some(v))
                    }
                    Some(Modifier::PreDec) => {
                        let v = ar.wrapping_sub(step);
                        (v, n, Some(v))
                    }
                    Some(Modifier::PostAddT0B | Modifier::PostSubT0B) | None => return Err(Stop::Unmodelled),
                }
            }
        };
        if let (Some(p), Some(r)) = (post, st.cpu.regs.ar.get_mut(n)) {
            *r = Some(p & 0xFFFF);
        }
        if port {
            return Ok(Loc::Io);
        }
        let page = st.cpu.regs.page(n).ok_or(Stop::Unknown)?;
        Ok(Loc::Data(data(page, at)))
    }

    /// Where a dual operand (`XXX MMM`) points, applying its modification.
    fn locate_dual(st: &mut State, v: u32) -> R<u32> {
        let n = ((v >> 3) & 7) as usize;
        let ar = st.cpu.regs.ar.get(n).copied().flatten().ok_or(Stop::Unknown)?;
        let page = st.cpu.regs.page(n).ok_or(Stop::Unknown)?;
        let t = |i: usize| st.cpu.regs.t.get(i).copied().flatten().ok_or(Stop::Unknown);
        let (at, post) = match dual_modifier(v) {
            Modifier::None => (ar, None),
            Modifier::PostInc => (ar, Some(ar.wrapping_add(1))),
            Modifier::PostDec => (ar, Some(ar.wrapping_sub(1))),
            Modifier::PostAddT0 => (ar, Some(ar.wrapping_add(t(0)?))),
            Modifier::PostAddT1 => (ar, Some(ar.wrapping_add(t(1)?))),
            Modifier::PostSubT0 => (ar, Some(ar.wrapping_sub(t(0)?))),
            Modifier::PostSubT1 => (ar, Some(ar.wrapping_sub(t(1)?))),
            _ => (ar.wrapping_add(t(0)?), None),
        };
        if let (Some(p), Some(r)) = (post, st.cpu.regs.ar.get_mut(n)) {
            *r = Some(p & 0xFFFF);
        }
        Ok((((page & 0x7F) << 16) | (at & 0xFFFF)) as u32)
    }

    fn read(&self, st: &State, loc: Loc) -> V {
        match loc {
            Loc::Mmr(a) => st.cpu.mmr_read(a),
            Loc::Data(w) => self.word(st, w).map(u64::from),
            Loc::Io => None,
        }
    }

    fn write(st: &mut State, loc: Loc, v: V) {
        match loc {
            Loc::Mmr(0x49) => st.ivp.0 = v.map(|x| (x & 0xFFFF) as u16),
            Loc::Mmr(0x4A) => st.ivp.1 = v.map(|x| (x & 0xFFFF) as u16),
            Loc::Mmr(a) => Self::mmr_write(&mut st.cpu, a, v),
            Loc::Data(w) if w < WINDOW_DATA => st.ram.write(w, v.map(|x| (x & 0xFFFF) as u16)),
            // a write to the window or to I/O changes nothing the walk reads
            Loc::Data(_) | Loc::Io => {}
        }
    }

    /// One word moved by a copy instruction at `site`: recorded, and RAM updated.
    fn move_word(&self, st: &mut State, site: u32, src: u32, dst: u32, io: bool) {
        // the source's origin: a window word, directly or through a run copied out of it
        let origin = if src >= WINDOW_DATA {
            Some(src)
        } else {
            st.ram.origin(src)
        };
        if !io && dst < WINDOW_DATA {
            match origin {
                Some(s) => st.ram.map(dst, 1, s),
                None => {
                    let v = self.word(st, src);
                    st.ram.write(dst, v);
                }
            }
        }
        let Some(s) = origin else { return };
        if let Some(c) = st.copies.last_mut()
            && c.site == site
            && c.io == io
            && c.src.wrapping_add(c.words) == s
            && c.dst.wrapping_add(c.words) == dst
        {
            c.words = c.words.wrapping_add(1);
            return;
        }
        st.copies.push(Copy {
            site,
            src: s,
            dst,
            words: 1,
            io,
        });
    }

    /// A relation `a R b` (`RR`: `==`, `<`, `>=`, `!=`), signed unless `unsigned`.
    fn relate(rr: u32, a: i64, b: i64) -> bool {
        match rr & 3 {
            0 => a == b,
            1 => a < b,
            2 => a >= b,
            _ => a != b,
        }
    }

    fn field(insn: &Insn, l: u8) -> R<u32> {
        insn.field(l).map(|f| f.0).ok_or(Stop::Unmodelled)
    }

    fn field_w(insn: &Insn, l: u8) -> R<(u32, u8)> {
        insn.field(l).ok_or(Stop::Unmodelled)
    }

    /// Executes one instruction: its flow, and an undecided alternative to fork on.
    fn exec(&mut self, st: &mut State, insn: &Insn, pc: u32, next: u32) -> R<(Next, Option<Next>)> {
        let row = insn.row().ok_or(Stop::Unmodelled)?;
        let f = |l| Self::field(insn, l);
        let syn = row.syntax;
        // the flow forms first
        match row.flow {
            RowFlow::Jump => {
                let t = insn.label(next).ok_or(Stop::Unmodelled)?;
                return Ok((if t == pc { Next::Halt } else { Next::Goto(t) }, None));
            }
            RowFlow::CondJump => {
                let t = insn.label(next).ok_or(Stop::Unmodelled)?;
                let truth = if syn.starts_with("BCC[u:U] {L}, {S} {R} {K}") {
                    let s = reg(f(b'S')?);
                    let (k, kw) = Self::field_w(insn, b'K')?;
                    let unsigned = f(b'u')? == 1;
                    st.cpu.get(s).map(|v| {
                        let (a, b) = if unsigned {
                            (i64::from(v as u16), i64::from(k & 0xFF))
                        } else {
                            (signed(s, v), i64::from(sext(k, kw)))
                        };
                        Self::relate(f(b'R').unwrap_or(0), a, b)
                    })
                } else {
                    st.cpu.regs.cond(f(b'C')?)
                };
                return Ok(match truth {
                    Some(true) => (Next::Goto(t), None),
                    Some(false) => (Next::Seq, None),
                    None if t <= pc => {
                        self.note(Assumption::PollEnds(pc));
                        (Next::Seq, None)
                    }
                    None => (Next::Seq, Some(Next::Goto(t))),
                });
            }
            RowFlow::Call => {
                let t = insn.label(next).ok_or(Stop::Unmodelled)?;
                return Ok((Next::Call(t), None));
            }
            RowFlow::CondCall => {
                let t = insn.label(next).ok_or(Stop::Unmodelled)?;
                return Ok(match st.cpu.regs.cond(f(b'C')?) {
                    Some(true) => (Next::Call(t), None),
                    Some(false) => (Next::Seq, None),
                    None => (Next::Seq, Some(Next::Call(t))),
                });
            }
            RowFlow::CallInd => {
                let a = st.cpu.get(Reg::Ac((f(b's')? & 3) as usize)).ok_or(Stop::Unknown)?;
                return Ok((Next::Call((a & 0xFF_FFFF) as u32), None));
            }
            RowFlow::Ret => return Ok((Next::Ret, None)),
            RowFlow::CondRet => {
                return Ok(match st.cpu.regs.cond(f(b'C')?) {
                    Some(true) => (Next::Ret, None),
                    Some(false) => (Next::Seq, None),
                    None => (Next::Seq, Some(Next::Ret)),
                });
            }
            RowFlow::CondExec => {
                if !syn.starts_with("XCCPART") || row.second {
                    return Err(Stop::Unmodelled);
                }
                return Ok(match st.cpu.regs.cond(f(b'C')?) {
                    Some(true) => (Next::Seq, None),
                    Some(false) => (Next::Skip, None),
                    None => (Next::Seq, Some(Next::Skip)),
                });
            }
            RowFlow::Idle => return Ok((Next::Seq, None)),
            RowFlow::Reti | RowFlow::JumpInd | RowFlow::Trap | RowFlow::Reset => return Err(Stop::Unmodelled),
            RowFlow::Seq => {}
        }
        // the repeats
        match syn {
            "RPT CSR" => {
                let n = st.cpu.regs.csr.ok_or(Stop::Unknown)?;
                return Ok((Next::Repeat((n & 0xFFFF).wrapping_add(1)), None));
            }
            "RPT {k}" => return Ok((Next::Repeat(u64::from(f(b'k')?).wrapping_add(1)), None)),
            "RPTB {l}" | "RPTBLOCAL {l}" => {
                let last = insn.label(next).ok_or(Stop::Unmodelled)?;
                let level = st.blocks.len().min(1);
                let n = st.cpu.brc.get(level).copied().flatten().ok_or(Stop::Unknown)?;
                st.blocks.push(Block {
                    start: next,
                    last,
                    left: n & 0xFFFF,
                    level,
                });
                return Ok((Next::Seq, None));
            }
            _ => {}
        }
        if self.exec_regs(st, insn, syn)? || self.exec_mem(st, insn, pc, syn)? {
            Ok((Next::Seq, None))
        } else {
            Err(Stop::Unmodelled)
        }
    }

    /// The register forms: `true` when `syntax` is one.
    fn exec_regs(&mut self, st: &mut State, insn: &Insn, syntax: &str) -> R<bool> {
        let f = |l| Self::field(insn, l);
        let cpu = &mut st.cpu;
        match syntax {
            "NOP" | "NOP_16" | "MOV {k}, SSP" => {}
            x if x.starts_with("BSET {k}, ST") || x.starts_with("BCLR {k}, ST") => {}
            "MOV {k}, DPH" => cpu.regs.dph = Some(u64::from(f(b'k')?) & 0x7F),
            "MOV {k}, MDP05" => cpu.regs.mdp05 = Some(u64::from(f(b'k')?) & 0x7F),
            "MOV {k}, MDP67" => cpu.regs.mdp67 = Some(u64::from(f(b'k')?) & 0x7F),
            "MOV {k}, SP" => cpu.sp = Some(u64::from(f(b'k')?) & 0xFFFF),
            "AADD {K}, SP" => {
                let (k, w) = Self::field_w(insn, b'K')?;
                cpu.sp = cpu.sp.map(|s| s.wrapping_add(i64::from(sext(k, w)) as u64) & 0xFFFF);
            }
            "MOV {k}, CSR" => cpu.regs.csr = Some(u64::from(f(b'k')?)),
            "MOV {k}, BRC0" => {
                if let Some(x) = cpu.brc.get_mut(0) {
                    *x = Some(u64::from(f(b'k')?));
                }
            }
            "MOV {S}, CSR" => cpu.regs.csr = cpu.get(reg(f(b'S')?)).map(|v| v & 0xFFFF),
            "MOV {S}, BRC0" | "MOV {S}, BRC1" => {
                let v = cpu.get(reg(f(b'S')?)).map(|v| v & 0xFFFF);
                let i = usize::from(syntax.ends_with('1'));
                if let Some(x) = cpu.brc.get_mut(i) {
                    *x = v;
                }
            }
            "MOV BRC0, {D}" => {
                let v = cpu.brc.first().copied().flatten();
                let d = reg(f(b'D')?);
                cpu.set(d, v.map(|x| Self::widen(Reg::T(0), x)));
            }
            "MOV {k}, {D}" => cpu.set(reg(f(b'D')?), Some(u64::from(f(b'k')?))),
            "MOV {k:neg}, {D}" => {
                let d = reg(f(b'D')?);
                let v = 0u64.wrapping_sub(u64::from(f(b'k')?));
                cpu.set(d, Some(Self::widen(d, v)));
            }
            "MOV {K}, {D}" => {
                let (k, w) = Self::field_w(insn, b'K')?;
                let d = reg(f(b'D')?);
                cpu.set(d, Some(i64::from(sext(k, w)) as u64 & AC_MASK));
            }
            "MOV {K} << #16, {d}" => {
                let (k, w) = Self::field_w(insn, b'K')?;
                let v = (i64::from(sext(k, w)) as u64).wrapping_shl(16) & AC_MASK;
                cpu.set(Reg::Ac((f(b'd')? & 3) as usize), Some(v));
            }
            "MOV {S}, {D}" => {
                let (s, d) = (reg(f(b'S')?), reg(f(b'D')?));
                let v = cpu.get(s).map(|x| match (s, d) {
                    (Reg::Ac(_), Reg::Ac(_)) => x,
                    (Reg::Ac(_), _) => x & 0xFFFF,
                    (_, Reg::Ac(_)) => Self::widen(s, x),
                    _ => x & 0xFFFF,
                });
                cpu.set(d, v);
            }
            "AND {k}, {S}, {D}" | "OR {k}, {S}, {D}" => {
                let k = u64::from(f(b'k')?);
                let (s, d) = (reg(f(b'S')?), reg(f(b'D')?));
                let v = cpu
                    .get(s)
                    .map(|x| if syntax.starts_with("AND") { x & k } else { x | k });
                cpu.set(d, v);
            }
            "ADD {k}, {D}" | "SUB {k}, {D}" => {
                let k = u64::from(f(b'k')?);
                let d = reg(f(b'D')?);
                let v = cpu.get(d).map(|x| {
                    if syntax.starts_with("ADD") {
                        x.wrapping_add(k)
                    } else {
                        x.wrapping_sub(k)
                    }
                });
                cpu.set(d, v);
            }
            "ADD {K}, {S}, {D}" | "SUB {K}, {S}, {D}" => {
                let (k, w) = Self::field_w(insn, b'K')?;
                let k = i64::from(sext(k, w)) as u64;
                let (s, d) = (reg(f(b'S')?), reg(f(b'D')?));
                let v = cpu.get(s).map(|x| {
                    if syntax.starts_with("ADD") {
                        x.wrapping_add(k)
                    } else {
                        x.wrapping_sub(k)
                    }
                });
                cpu.set(d, v);
            }
            "ADD {S}, {D}" | "SUB {S}, {D}" | "XOR {S}, {D}" => {
                let (s, d) = (reg(f(b'S')?), reg(f(b'D')?));
                let v = match (cpu.get(s), cpu.get(d)) {
                    (Some(a), Some(b)) => {
                        let a = if matches!(d, Reg::Ac(_)) { Self::widen(s, a) } else { a };
                        Some(match syntax.split(' ').next().unwrap_or("") {
                            "ADD" => b.wrapping_add(a),
                            "SUB" => b.wrapping_sub(a),
                            _ => b ^ a,
                        })
                    }
                    _ => None,
                };
                cpu.set(d, v);
            }
            "NOT {S}, {D}" | "NEG {S}, {D}" => {
                let (s, d) = (reg(f(b'S')?), reg(f(b'D')?));
                let v = cpu.get(s).map(|x| {
                    let x = if matches!(d, Reg::Ac(_)) { Self::widen(s, x) } else { x };
                    if syntax.starts_with("NOT") {
                        !x
                    } else {
                        0u64.wrapping_sub(x)
                    }
                });
                cpu.set(d, v);
            }
            "SFTL {s}, {t}, {d}" => {
                let n = cpu.regs.t.get((f(b't')? & 3) as usize).copied().flatten();
                let s = cpu.get(Reg::Ac((f(b's')? & 3) as usize));
                let v = match (n, s) {
                    (Some(n), Some(s)) => Some(shift(s, i32::from(n as u16 as i16), 40, false)),
                    _ => None,
                };
                cpu.set(Reg::Ac((f(b'd')? & 3) as usize), v);
            }
            "SFTL {s}, {h}, {d}" | "SFTS {s}, {h}, {d}" => {
                let (h, w) = Self::field_w(insn, b'h')?;
                let s = cpu.get(Reg::Ac((f(b's')? & 3) as usize));
                let arith = syntax.starts_with("SFTS");
                let v = s.map(|x| shift(x, sext(h, w), 40, arith));
                cpu.set(Reg::Ac((f(b'd')? & 3) as usize), v);
            }
            "SFTL {D}, #-1" | "SFTS {D}, #-1" | "SFTL {D}, #1" | "SFTS {D}, #1" => {
                let d = reg(f(b'D')?);
                let bits = if matches!(d, Reg::Ac(_)) { 40 } else { 16 };
                let n = if syntax.ends_with("#-1") { -1 } else { 1 };
                let v = cpu.get(d).map(|x| shift(x, n, bits, syntax.starts_with("SFTS")));
                cpu.set(d, v);
            }
            "OR {s} << {h}, {d}" => {
                let (h, w) = Self::field_w(insn, b'h')?;
                let s = cpu.get(Reg::Ac((f(b's')? & 3) as usize));
                let d = Reg::Ac((f(b'd')? & 3) as usize);
                let v = match (s, cpu.get(d)) {
                    (Some(a), Some(b)) => Some(b | shift(a, sext(h, w), 40, false)),
                    _ => None,
                };
                cpu.set(d, v);
            }
            x if x.starts_with("CMP[u:U] {S} {R} {D}, {q}") => {
                let (s, d) = (reg(f(b'S')?), reg(f(b'D')?));
                let unsigned = f(b'u')? == 1;
                let v = match (cpu.get(s), cpu.get(d)) {
                    (Some(a), Some(b)) => Some(if unsigned {
                        Self::relate(f(b'R')?, (a & 0xFFFF) as i64, (b & 0xFFFF) as i64)
                    } else {
                        Self::relate(f(b'R')?, signed(s, a), signed(d, b))
                    }),
                    _ => None,
                };
                if let Some(t) = cpu.regs.tc.get_mut((f(b'q')? & 1) as usize) {
                    *t = v;
                }
            }
            "PSH {S}" | "PSH {S}, {D}" => {
                let push = |cpu: &mut Cpu, ram: &mut Ram, v: V| -> R<()> {
                    let sp = cpu.sp.ok_or(Stop::Unknown)?.wrapping_sub(1) & 0xFFFF;
                    cpu.sp = Some(sp);
                    ram.stack.insert(sp as u16, v);
                    Ok(())
                };
                if syntax == "PSH {S}, {D}" {
                    let (a, b) = (cpu.get(reg(f(b'S')?)), cpu.get(reg(f(b'D')?)));
                    push(cpu, &mut st.ram, b)?;
                    push(cpu, &mut st.ram, a)?;
                } else {
                    let a = cpu.get(reg(f(b'S')?));
                    push(cpu, &mut st.ram, a)?;
                }
            }
            "POP {D}" | "POP {S}, {D}" => {
                let pop = |cpu: &mut Cpu, ram: &mut Ram| -> R<V> {
                    let sp = cpu.sp.ok_or(Stop::Unknown)?;
                    let v = ram.stack.get(&(sp as u16)).copied().flatten();
                    cpu.sp = Some(sp.wrapping_add(1) & 0xFFFF);
                    Ok(v)
                };
                if syntax == "POP {S}, {D}" {
                    let a = pop(cpu, &mut st.ram)?;
                    let b = pop(cpu, &mut st.ram)?;
                    cpu.set(reg(f(b'S')?), a);
                    cpu.set(reg(f(b'D')?), b);
                } else {
                    let a = pop(cpu, &mut st.ram)?;
                    cpu.set(reg(f(b'D')?), a);
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// The memory forms: `true` when `syntax` is one.
    fn exec_mem(&mut self, st: &mut State, insn: &Insn, pc: u32, syntax: &str) -> R<bool> {
        let f = |l| Self::field(insn, l);
        match syntax {
            "MOV {m}, {n}" => {
                let src = Self::locate_dual(st, f(b'm')?)?;
                let dst = Self::locate_dual(st, f(b'n')?)?;
                let quals = match insn.form {
                    ngfxe_isa_c55x::decode::Form::Known(k) => k.quals,
                    ngfxe_isa_c55x::decode::Form::Unknown(_) => return Err(Stop::Unmodelled),
                };
                if quals.has(Qual::PortRead) {
                    // a read out of I/O: the destination becomes unknown
                    Self::write(st, Loc::Data(dst), None);
                } else {
                    let io = quals.has(Qual::PortWrite);
                    self.move_word(st, pc, src, if io { dst & 0xFFFF } else { dst }, io);
                }
            }
            "MOV {M}, {D}" => {
                let loc = Self::locate(st, insn, false)?;
                let d = reg(f(b'D')?);
                let v = self
                    .read(st, loc)
                    .map(|x| Self::widen(if matches!(d, Reg::Ac(_)) { Reg::T(0) } else { d }, x));
                st.cpu.set(d, v);
            }
            "MOV {S}, {M}" | "MOV MDP05, {M}" => {
                let v = if syntax == "MOV MDP05, {M}" {
                    st.cpu.regs.mdp05
                } else {
                    st.cpu.get(reg(f(b'S')?)).map(|x| x & 0xFFFF)
                };
                let loc = Self::locate(st, insn, false)?;
                Self::write(st, loc, v);
            }
            "MOV {K}, {M}" => {
                let (k, w) = Self::field_w(insn, b'K')?;
                let v = Some(sext(k, w) as u32 as u64 & 0xFFFF);
                let loc = Self::locate(st, insn, false)?;
                Self::write(st, loc, v);
            }
            "MOV {M}, MDP05" | "MOV {M}, MDP67" | "MOV {M}, DPH" => {
                let loc = Self::locate(st, insn, false)?;
                let v = self.read(st, loc).map(|x| x & 0x7F);
                match syntax {
                    "MOV {M}, MDP05" => st.cpu.regs.mdp05 = v,
                    "MOV {M}, MDP67" => st.cpu.regs.mdp67 = v,
                    _ => st.cpu.regs.dph = v,
                }
            }
            "MOV[g:40] dbl({M}), {d}" => {
                let loc = Self::locate(st, insn, true)?;
                let v = match loc {
                    Loc::Data(w) => {
                        let (hi, lo) = (self.word(st, w & !1), self.word(st, w | 1));
                        match (hi, lo) {
                            (Some(h), Some(l)) => {
                                let x = u64::from(h) << 16 | u64::from(l);
                                Some(if f(b'g')? == 1 { x } else { sx(x, 32) })
                            }
                            _ => None,
                        }
                    }
                    _ => return Err(Stop::Unmodelled),
                };
                st.cpu.set(Reg::Ac((f(b'd')? & 3) as usize), v);
            }
            "MOV {s}, dbl({M})" => {
                let a = st.cpu.get(Reg::Ac((f(b's')? & 3) as usize));
                let loc = Self::locate(st, insn, true)?;
                let Loc::Data(w) = loc else {
                    return Err(Stop::Unmodelled);
                };
                Self::write(st, Loc::Data(w & !1), a.map(|x| (x >> 16) & 0xFFFF));
                Self::write(st, Loc::Data(w | 1), a.map(|x| x & 0xFFFF));
            }
            "MOV [u:uns(]{M}[u:)], {d}" | "MOV [u:uns(]{M}[u:)] << {h}, {d}" => {
                let loc = Self::locate(st, insn, false)?;
                let uns = f(b'u')? == 1;
                let sh = if syntax.contains("{h}") {
                    let (h, w) = Self::field_w(insn, b'h')?;
                    sext(h, w)
                } else {
                    0
                };
                let v = self
                    .read(st, loc)
                    .map(|x| shift(if uns { x & 0xFFFF } else { sx(x & 0xFFFF, 16) }, sh, 40, !uns));
                st.cpu.set(Reg::Ac((f(b'd')? & 3) as usize), v);
            }
            "ADD {M}, {S}, {D}" | "XOR {M}, {S}, {D}" => {
                let loc = Self::locate(st, insn, false)?;
                let m = self.read(st, loc);
                let (s, d) = (reg(f(b'S')?), reg(f(b'D')?));
                let v = match (m, st.cpu.get(s)) {
                    (Some(m), Some(x)) => Some(if syntax.starts_with("ADD") {
                        x.wrapping_add(if matches!(d, Reg::Ac(_)) { sx(m, 16) } else { m })
                    } else {
                        x ^ m
                    }),
                    _ => None,
                };
                st.cpu.set(d, v);
            }
            "AND {k}, {M}" | "OR {k}, {M}" => {
                let k = u64::from(f(b'k')?);
                let loc = Self::locate(st, insn, false)?;
                let v = self
                    .read(st, loc)
                    .map(|x| if syntax.starts_with("AND") { x & k } else { x | k });
                Self::write(st, loc, v);
            }
            "BTST {k}, {M}, TC1" | "BTST {k}, {M}, TC2" => {
                let k = f(b'k')?;
                let loc = Self::locate(st, insn, false)?;
                let v = self.read(st, loc).map(|x| (x >> (k & 15)) & 1 == 1);
                if let Some(t) = st.cpu.regs.tc.get_mut(usize::from(syntax.ends_with("TC2"))) {
                    *t = v;
                }
            }
            "BTST {M}, {S}, {q}" => {
                // the bit number is the direct operand's address field (Baddr)
                let MemMode::Direct(bit) = mem_mode(insn.mem_byte().ok_or(Stop::Unmodelled)?) else {
                    return Err(Stop::Unmodelled);
                };
                let s = reg(f(b'S')?);
                let v = st.cpu.get(s).map(|x| (x >> (bit & 63)) & 1 == 1);
                if let Some(t) = st.cpu.regs.tc.get_mut((f(b'q')? & 1) as usize) {
                    *t = v;
                }
            }
            "BAND {M}, {k}, TC1" => {
                let k = u64::from(f(b'k')?);
                let loc = Self::locate(st, insn, false)?;
                let v = self.read(st, loc).map(|x| x & k != 0);
                if let Some(t) = st.cpu.regs.tc.get_mut(0) {
                    *t = v;
                }
            }
            "AMAR {M}" => {
                let _ = Self::locate(st, insn, false)?;
            }
            "PSH {M}" => {
                let loc = Self::locate(st, insn, false)?;
                let v = self.read(st, loc);
                let sp = st.cpu.sp.ok_or(Stop::Unknown)?.wrapping_sub(1) & 0xFFFF;
                st.cpu.sp = Some(sp);
                st.ram.stack.insert(sp as u16, v);
            }
            "POP {M}" => {
                let sp = st.cpu.sp.ok_or(Stop::Unknown)?;
                let v = st.ram.stack.get(&(sp as u16)).copied().flatten();
                st.cpu.sp = Some(sp.wrapping_add(1) & 0xFFFF);
                let loc = Self::locate(st, insn, false)?;
                Self::write(st, loc, v);
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// Runs one path to its end; forks go to `work`.
    fn run(&mut self, mut st: State, work: &mut Vec<State>, paths: &mut usize) -> (State, End) {
        let mut repeat: u64 = 0;
        loop {
            if st.steps >= self.limits.steps {
                return (st.clone(), End::Limit(st.pc));
            }
            let pc = st.pc;
            let Some(bytes) = self.fetch(&st, pc) else {
                if let Some(e) = self.unwind(&mut st, End::NoCode(pc)) {
                    return (st, e);
                }
                continue;
            };
            let insn = decode(&bytes);
            let end = pc.wrapping_add(u32::from(insn.len)) & 0xFF_FFFF;
            // a parallel partner (the next instruction, when its parallel-enable bit is set) executes after this one,
            // in order \[S\] (no pair of the loaders reads what its first half writes); a label counts from the pair's
            // end, as `ngfxe-fw-analyze`'s descent counts it
            let partner = self
                .fetch(&st, end)
                .map(|b| decode(&b))
                .filter(|j| j.parallel() && j.row().is_some());
            let next = partner.map_or(end, |j| end.wrapping_add(u32::from(j.len)) & 0xFF_FFFF);
            let times = repeat.max(1);
            repeat = 0;
            let mut outcome = Ok((Next::Seq, None));
            for _ in 0..times {
                st.steps = st.steps.wrapping_add(1);
                outcome = self.exec(&mut st, &insn, pc, next);
                if outcome.is_err() {
                    break;
                }
                if let Some(j) = &partner {
                    // the pair's flow is whichever half has one (a `RET` paired with a register move); two are refused
                    match (outcome, self.exec(&mut st, j, end, next)) {
                        (Ok((Next::Seq, None)), Ok(second)) => outcome = Ok(second),
                        (Ok(first), Ok((Next::Seq, None))) => outcome = Ok(first),
                        (_, Ok(_)) => outcome = Err(Stop::Unmodelled),
                        (_, Err(e)) => outcome = Err(e),
                    }
                    if outcome.is_err() {
                        break;
                    }
                }
            }
            // a followed call that ran too long is made opaque
            if let Some(fr) = st.frames.last()
                && st.steps.wrapping_sub(fr.steps) > self.limits.callee_steps
            {
                if let Some(e) = self.unwind(&mut st, End::Limit(pc)) {
                    return (st, e);
                }
                continue;
            }
            let (flow, alt) = match outcome {
                Ok(x) => x,
                Err(s) => {
                    let why = match s {
                        Stop::Unmodelled => End::Unmodelled(pc),
                        Stop::Unknown => End::Unknown(pc),
                    };
                    if let Some(e) = self.unwind(&mut st, why) {
                        return (st, e);
                    }
                    continue;
                }
            };
            if let Some(a) = alt {
                if *paths < self.limits.paths {
                    let mut other = st.clone();
                    *paths = paths.saturating_add(1);
                    match self.apply(&mut other, a, pc, next) {
                        None => work.push(other),
                        Some(e) => self.finished.push((other, e)),
                    }
                } else {
                    self.note(Assumption::PathLimit(pc));
                }
            }
            if let Next::Repeat(n) = flow {
                repeat = n;
                st.pc = next;
                continue;
            }
            if let Some(e) = self.apply(&mut st, flow, pc, next) {
                return (st, e);
            }
        }
    }

    /// Applies a flow to a state: `Some` when the path ends.
    fn apply(&mut self, st: &mut State, flow: Next, pc: u32, next: u32) -> Option<End> {
        match flow {
            Next::Seq | Next::Repeat(_) => st.pc = self.after(st, pc, next),
            Next::Skip => {
                // the next instruction is not executed: step over it (and close a block it ends)
                let after = match self.fetch(st, next) {
                    Some(b) => next.wrapping_add(u32::from(decode(&b).len)) & 0xFF_FFFF,
                    None => return Some(End::NoCode(next)),
                };
                st.pc = self.after(st, next, after);
            }
            Next::Goto(t) => st.pc = t,
            Next::Halt => return Some(End::Halt(pc)),
            Next::Call(t) => {
                if !self.calls.contains(&t) {
                    self.calls.push(t);
                }
                if st.frames.len() >= self.limits.depth {
                    self.note(Assumption::Opaque {
                        site: pc,
                        target: t,
                        why: End::Limit(pc),
                    });
                    st.cpu.forget();
                    st.pc = next;
                    return None;
                }
                let before = st.cpu.sp;
                let Some(sp) = before.map(|s| s.wrapping_sub(1) & 0xFFFF) else {
                    return Some(End::Unknown(pc));
                };
                st.cpu.sp = Some(sp);
                st.ram.stack.insert(sp as u16, Some(u64::from(next)));
                st.frames.push(Frame {
                    ret: next,
                    site: pc,
                    target: t,
                    steps: st.steps,
                    sp: before,
                    blocks: st.blocks.len(),
                });
                st.pc = t;
            }
            Next::Ret => {
                let Some(sp) = st.cpu.sp else {
                    return Some(End::Unknown(pc));
                };
                let ret = st.ram.stack.get(&(sp as u16)).copied().flatten();
                st.cpu.sp = Some(sp.wrapping_add(1) & 0xFFFF);
                match (ret, st.frames.pop()) {
                    (Some(r), _) => st.pc = (r & 0xFF_FFFF) as u32,
                    (None, Some(fr)) => st.pc = fr.ret,
                    (None, None) => return Some(End::Return(pc)),
                }
                Self::resume(st);
            }
        }
        None
    }

    /// The address after an instruction at `pc` whose fall-through is `next`: the start of an active block when `pc`
    /// is its last instruction and passes remain.
    fn after(&self, st: &mut State, pc: u32, next: u32) -> u32 {
        while let Some(b) = st.blocks.last_mut() {
            if b.last != pc {
                break;
            }
            if b.left > 0 {
                b.left = b.left.wrapping_sub(1);
                // the block's counter counts down as it repeats
                let (left, level, start) = (b.left, b.level, b.start);
                if let Some(c) = st.cpu.brc.get_mut(level) {
                    *c = Some(left);
                }
                return start;
            }
            st.blocks.pop();
        }
        next
    }

    /// Ends the innermost followed call as opaque (`None`, the walk continuing after it), or the path (`Some`).
    fn unwind(&mut self, st: &mut State, why: End) -> Option<End> {
        let Some(fr) = st.frames.pop() else {
            return Some(why);
        };
        self.note(Assumption::Opaque {
            site: fr.site,
            target: fr.target,
            why,
        });
        // the registers forgotten, the stack as at the call's return (the callee taken to balance it), the blocks
        // opened inside the call dropped
        st.cpu.forget();
        st.cpu.sp = fr.sp;
        st.blocks.truncate(fr.blocks);
        st.pc = fr.ret;
        Self::resume(st);
        None
    }

    /// The caller a callee returned to counts its steps afresh: a call is made opaque for the steps it takes itself
    /// between its callees, not for theirs.
    fn resume(st: &mut State) {
        let now = st.steps;
        if let Some(fr) = st.frames.last_mut() {
            fr.steps = now;
        }
    }
}

/// The descriptor as the walk seeds it: its count and the program's page known, the start's mode words and the rest
/// unknown (so that every mode's loads are seen).
fn seed_descriptor(st: &mut State, at: u32, page: u32) {
    st.ram.write(at, Some(DESCRIPTOR_WORDS as u16));
    st.ram.write(at.wrapping_add(1), Some((page & 0xFFFF) as u16));
    for k in 2..DESCRIPTOR_WORDS {
        st.ram.write(at.wrapping_add(k), None);
    }
}

/// Walks one DSP's loaders from `handover`'s reset target over the memory the MCU leaves: the window, the vector page,
/// the boot block and the descriptor.
///
/// # Errors
/// [`WalkError::Window`] when the hand-over's pieces lie outside the window.
pub fn walk(window: &Window, handover: &Handover, limits: &Limits) -> Result<Walk, WalkError> {
    let in_window = |flash: u32, len: u32| {
        flash >= super::WINDOW_FLASH
            && flash.saturating_add(len) <= super::WINDOW_FLASH.saturating_add(WINDOW_BYTES)
            && window.at_flash(flash).is_some_and(|b| b.len() >= len as usize)
    };
    if !in_window(handover.vector_at, VECTOR_BYTES) || !in_window(handover.boot_at, BOOT_BYTES) {
        return Err(WalkError::Window);
    }
    let mut st = State {
        cpu: Cpu::default(),
        ram: Ram::default(),
        pc: handover.reset,
        frames: Vec::new(),
        blocks: Vec::new(),
        steps: 0,
        copies: Vec::new(),
        ivp: (None, None),
    };
    st.ram.map(
        VECTOR_PAGE >> 1,
        VECTOR_BYTES / 2,
        Window::word_of_flash(handover.vector_at),
    );
    st.ram.map(
        handover.boot_dst >> 1,
        BOOT_BYTES / 2,
        Window::word_of_flash(handover.boot_at),
    );
    seed_descriptor(&mut st, handover.slot.descriptor(), handover.page);
    let mut walker = Walker {
        window,
        limits: *limits,
        assumptions: Vec::new(),
        finished: Vec::new(),
        calls: Vec::new(),
    };
    let mut work = alloc::vec![st];
    let mut paths = 1usize;
    let mut out = Walk::default();
    // each distinct load once, in the order first made, with the paths that make it
    let mut found: Vec<Load> = Vec::new();
    loop {
        let (done, end) = match work.pop() {
            Some(s) => walker.run(s, &mut work, &mut paths),
            None => match walker.finished.pop() {
                Some(x) => x,
                None => break,
            },
        };
        out.ends.push(end);
        out.steps = out.steps.wrapping_add(done.steps);
        if done.ivp.0.is_some() {
            out.ivp.0 = done.ivp.0;
        }
        if done.ivp.1.is_some() {
            out.ivp.1 = done.ivp.1;
        }
        let mut seen: Vec<(u32, u32, u32, u32, bool)> = Vec::new();
        for c in done.copies.iter().filter(|c| c.src >= WINDOW_DATA) {
            let k = (c.site, c.src, c.dst, c.words, c.io);
            if seen.contains(&k) {
                continue;
            }
            seen.push(k);
            match found.iter_mut().find(|l| (l.site, l.src, l.dst, l.words, l.io) == k) {
                Some(l) => l.paths = l.paths.saturating_add(1),
                None => found.push(Load {
                    site: c.site,
                    src: c.src,
                    dst: c.dst,
                    words: c.words,
                    io: c.io,
                    paths: 1,
                }),
            }
        }
    }
    out.paths = u16::try_from(paths).unwrap_or(u16::MAX);
    out.loads = found;
    walker.calls.sort_unstable();
    out.calls = walker.calls;
    out.assumptions = walker.assumptions;
    Ok(out)
}
