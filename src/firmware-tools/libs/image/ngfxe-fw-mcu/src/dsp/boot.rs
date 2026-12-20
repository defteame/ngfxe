// SPDX-License-Identifier: MPL-2.0

//! The reset handler, walked: its copy, zero-fill and paint tables, the C runtime's initialisation records, the vector
//! pointers and `main`, found by executing the handler's own code in a small interpreter (no fixed address and no byte
//! pattern).
//!
//! What the handler does (04.08, 06.34 and the RM-37 builds alike) \[C\]: it runs in place from flash; loads the page
//! pointers and the stacks; polls MMR `0x37`; runs two table-driven fill loops (`RPT CSR; MOV #K, *ARn+` over `[start,
//! end]` pairs read with `MOV dbl(*ARn(#K16)), ACx` from two tables each: zeros, then the stack paint); calls a routine
//! that walks the C runtime's initialisation records (a word count, a 24-bit address and a space byte, then the data,
//! copied to data or to I/O space); runs the copy loop (`(src, dst, len)` records of three 32-bit words, each handed to
//! a routine that copies `len / 2` words with `RPT CSR; MOV *ARx+, *ARy+` and pads an odd length's last byte with
//! `0x20`); writes `IVPD`, `IVPH` and clears `IER0`/`IER1`; calls an initialisation routine and `main`; and ends in `B
//! $`.
//!
//! The interpreter executes only the forms it models (register loads and moves, the page pointers, the AR-indexed and
//! absolute memory operands, `AND`/`OR`/`ADD`/`SUB`/`NOT` and the shifts on non-negative values, `RPT`, `BCC` on
//! decidable conditions, `CALL`/`RET`, `PSH`/`POP`, the `mmap`/`port` qualifiers) and refuses anything else with the
//! instruction's address. Values are known or unknown: flash words are known (the data view), RAM and unmodelled
//! registers unknown. A call the walker cannot follow (a target in RAM, an unmodelled instruction inside it) is opaque:
//! its effects are discarded, every register becomes unknown, and the walk continues after it. A backward branch on an
//! unknown condition is taken to fall through (the handler's MMR `0x37` polls end) and recorded as an assumption \[S\];
//! a forward one is refused. Status modes (SXMD, M40, C54CM, ARMS, CPL) are not modelled: a value whose sign would make
//! them matter is unknown (a negative word or long word loaded into an accumulator) or refused (a shift of a negative
//! accumulator), never guessed.
//!
//! Page model: an AR-indirect data address is `page:ARn`, the page being `MDP05` for AR0–AR5 and `MDP67` for AR6–AR7,
//! the pre-revision-2 model (\[R: TI US 6,363,470\]); the handler's table reads land on its tables with it \[C\].

use alloc::vec::Vec;

use ngfxe_isa_c55x::decode::{Insn, Unknown, decode};
use ngfxe_isa_c55x::field::sext;
use ngfxe_isa_c55x::operand::{MemMode, Modifier, ar_modifier, dual_modifier, mem_mode};
use ngfxe_isa_c55x::table::Qual;

use super::walk::{AC_MASK, Reg, Regs, V, reg, shift};
use super::{Flash, late};

/// One copied section: program byte addresses and a byte count, as the copy table holds them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Section {
    /// The first source byte (a flash program address).
    pub src: u32,
    /// The first destination byte (a run-time program address).
    pub dst: u32,
    /// The bytes.
    pub len: u32,
    /// Whether the copy routine wrote an odd section's last word whole (an odd `len`: the last byte and a pad).
    pub padded: bool,
    /// The pad byte that follows an odd section's last byte in its last word (the word's low byte), when the walk
    /// knew the value it stored (`0x20` on the builds measured).
    pub pad: Option<u8>,
}

/// An inclusive range of data words.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Range {
    /// The first word.
    pub start: u32,
    /// The last word.
    pub end: u32,
}

impl Range {
    /// The words it covers.
    #[must_use]
    pub const fn words(&self) -> u32 {
        self.end.wrapping_sub(self.start).wrapping_add(1)
    }
}

/// One fill loop: its two tables and the ranges it filled with one value.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Fill {
    /// The data word addresses of its start table and its end table.
    pub tables: (u32, u32),
    /// The value it wrote (0 for the zero-fill; the stack paint otherwise).
    pub value: u16,
    /// The ranges, in table order.
    pub ranges: Vec<Range>,
}

/// One record of the C runtime's initialisation table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CinitRecord {
    /// The first source word: the initial values, in the flash data view.
    pub src: u32,
    /// The first destination word.
    pub dst: u32,
    /// The words.
    pub words: u32,
    /// Whether the destination is in I/O space.
    pub io: bool,
}

/// The initialisation records, with where their table starts.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Cinit {
    /// The data word address of the first record.
    pub table: u32,
    /// The records, in order.
    pub records: Vec<CinitRecord>,
}

/// Something the walker took as given.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Assumption {
    /// A backward conditional branch at this address whose condition it could not know was taken to fall through (a
    /// poll that ends) \[S\].
    PollEnds(u32),
    /// The call at this address was not followed (its target is not code in flash, or it uses a form the walker does
    /// not model): its effects are unknown.
    OpaqueCall(u32),
}

/// What the reset handler does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Boot {
    /// Its entry (vector 0's target).
    pub handler: u32,
    /// The data word address of the copy table's first record.
    pub copy_table: u32,
    /// The sections it copies, in table order.
    pub sections: Vec<Section>,
    /// The rows its copy loop took past the list's end where the list lacks its zero (the later form, 05.60 to 08.11
    /// \[C:fw\]): the next table's first row, read as a block from internal RAM and copied all the same (8.11's: 16 K
    /// words from data word `0x40` to `0x1000`, over both stacks). What they leave is no table's; empty elsewhere.
    pub overrun: Vec<Section>,
    /// The program address of the list of sections the handler's DSP unpacks itself, by a call the walk does not
    /// follow with the list's address in AC0 (the 1600's 07.02 \[C\]; `late::own_sections`).
    pub own_list: Option<u32>,
    /// Those sections, at their DSP addresses (empty without such a list).
    pub unpacked: Vec<late::Unpacked>,
    /// The fill loops, in the order they ran.
    pub fills: Vec<Fill>,
    /// The C runtime's initialisation records, if it walked any.
    pub cinit: Option<Cinit>,
    /// What it wrote to `IVPD` (MMR `0x49`).
    pub ivpd: Option<u16>,
    /// What it wrote to `IVPH` (MMR `0x4A`).
    pub ivph: Option<u16>,
    /// Whether it cleared `IER0` and `IER1`.
    pub ier_cleared: bool,
    /// The calls it made and did not follow, in order: their targets.
    pub calls: Vec<u32>,
    /// `main`: the last call before the terminal loop \[D: a C runtime's boot calls `main` last\].
    pub main: Option<u32>,
    /// The call before `main`, if any.
    pub init: Option<u32>,
    /// The address of the branch to itself it ends in.
    pub terminal: u32,
    /// What it took as given.
    pub assumptions: Vec<Assumption>,
    /// The I/O writes it made (port, value if known), in order.
    pub port_writes: Vec<(u16, Option<u16>)>,
    /// Instructions executed (a repeated one counts each time).
    pub steps: u32,
}

impl Boot {
    /// The bytes the sections copy.
    #[must_use]
    pub fn copied_bytes(&self) -> u64 {
        self.sections.iter().map(|s| u64::from(s.len)).sum()
    }

    /// Whether a section goes to the top bank ([`TOP_BANK`]): the program needs that bank visible whole there.
    #[must_use]
    pub fn copies_to_top_bank(&self) -> bool {
        self.sections.iter().any(in_top_bank)
    }
}

/// The top bank, `[start, end)` in program bytes: the last 8 KiB of the DSP's program space, where the reset vector's
/// page lies. The MCU copies the vector table into this small RAM bank, which the megacell shows whole at the top of
/// its space \[D: strong for the UPP8M v3.5 die\], so a copy-table record may put a section there though it lies past
/// the flash window's start. The later DSP generation's programs copy their fifth section there, where the verified
/// builds' programs copy theirs to the small bank at `0x046000` \[C:run\]; a bank is 8 KiB \[D\].
pub const TOP_BANK: (u32, u32) = (0x00FF_E000, 0x0100_0000);

/// Why the handler could not be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum BootError {
    /// The handler runs outside the flash window.
    #[error("the handler runs at {0:#08X}, outside the flash executed in place")]
    NotInFlash(u32),
    /// An instruction that does not decode.
    #[error("an undecoded instruction at {at:#08X} (head {head:#04X})")]
    Undecoded {
        /// Its address.
        at: u32,
        /// Its first byte.
        head: u8,
    },
    /// An instruction the walker does not model.
    #[error("an instruction the walker does not model at {0:#08X}")]
    Unmodelled(u32),
    /// A value it needed and does not know.
    #[error("a value the walker does not know at {0:#08X}")]
    Unknown(u32),
    /// A value whose sign would make an unmodelled status mode matter.
    #[error("a value whose sign depends on a status mode at {0:#08X}")]
    ModeDependent(u32),
    /// A forward branch on a condition it cannot decide.
    #[error("a forward branch on an undecidable condition at {0:#08X}")]
    Undecidable(u32),
    /// The step budget ran out.
    #[error("the handler did not end within {0} steps")]
    Budget(u32),
    /// A return with nothing to return to.
    #[error("the handler returned at {0:#08X}")]
    Returned(u32),
    /// It copied nothing through a copy table.
    #[error("the handler walks no copy table")]
    NoCopyTable,
    /// A copy-table record that cannot be right.
    #[error("copy-table record {index}: {why}")]
    Record {
        /// Its index in the table.
        index: usize,
        /// What is wrong with it.
        why: &'static str,
    },
    /// A fill whose table entries do not account for it.
    #[error("the fill at {0:#08X} does not match its table entries")]
    FillShape(u32),
}

/// The walker's limits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Instructions in all (a repeated instruction counts each time).
    pub steps: u32,
    /// Instructions one followed call may take before it is made opaque.
    pub callee_steps: u32,
    /// Calls deep.
    pub depth: usize,
}

impl Limits {
    /// Room for the fills and copies of the largest DSP image (≈ 0.4 M steps on RH-20) several times over.
    pub const DEFAULT: Limits = Limits {
        steps: 8_000_000,
        callee_steps: 2_000_000,
        depth: 4,
    };
}

/// The registers the walk tracks, and the values `PSH` pushed.
#[derive(Clone, Debug, Default)]
struct Cpu {
    regs: Regs,
    stack: Vec<V>,
}

impl Cpu {
    /// Forgets everything a callee could have changed.
    fn forget(&mut self) {
        let stack = core::mem::take(&mut self.stack);
        *self = Cpu::default();
        self.stack = stack;
    }
}

#[derive(Clone, Copy, Debug)]
enum Ev {
    Read {
        pc: u32,
        addr: u32,
        dbl: bool,
        value: u32,
    },
    Fill {
        pc: u32,
        dst: u32,
        words: u32,
        value: u16,
    },
    Copy {
        pc: u32,
        src: u32,
        dst: u32,
        words: u32,
        io: bool,
    },
    Store {
        dst: u32,
    },
    Mmr {
        mmr: u8,
        value: V,
    },
    Port {
        port: u16,
        value: V,
    },
    Opaque {
        at: u32,
        target: u32,
        /// AC0 at the call: an argument, a list's address where the call unpacks one.
        ac0: V,
    },
    Poll {
        at: u32,
    },
}

/// Where a memory operand points.
#[derive(Clone, Copy)]
enum Loc {
    Data(u32),
    Io(u16),
    Mmr(u8),
}

enum Flow {
    Next,
    Goto(u32),
    Call(u32),
    Return,
    Repeat(u32),
    Halt,
}

struct Frame {
    ret: u32,
    at: u32,
    target: u32,
    cpu: Cpu,
    events: usize,
    steps: u32,
}

struct Walker<'a> {
    flash: &'a Flash<'a>,
    cpu: Cpu,
    events: Vec<Ev>,
    steps: u32,
    limits: Limits,
}

type R<T> = Result<T, BootError>;

impl Walker<'_> {
    fn get(&self, r: Reg) -> V {
        self.cpu.regs.get(r)
    }

    fn set(&mut self, r: Reg, v: V) {
        self.cpu.regs.set(r, v);
    }

    fn mmr_write(&mut self, a: u8, v: V) {
        match a {
            0x10..=0x17 => self.set(Reg::Ar(usize::from(a & 7)), v),
            0x20..=0x23 => self.set(Reg::T(usize::from(a & 3)), v),
            0x2B => self.cpu.regs.dph = v.map(|x| x & 0x7F),
            0x2C => self.cpu.regs.mdp05 = v.map(|x| x & 0x7F),
            0x2D => self.cpu.regs.mdp67 = v.map(|x| x & 0x7F),
            0x3B => self.cpu.regs.csr = v.map(|x| x & 0xFFFF),
            _ => {}
        }
        self.events.push(Ev::Mmr { mmr: a, value: v });
    }

    /// Where the single memory operand of `insn` points, applying its AR modification (`dbl` steps by two).
    fn locate(&mut self, insn: &Insn, pc: u32, dbl: bool) -> R<Loc> {
        let a = insn.mem_byte().ok_or(BootError::Unmodelled(pc))?;
        let k = insn.known().ok_or(BootError::Unmodelled(pc))?;
        let port = k.quals.has(Qual::PortRead) || k.quals.has(Qual::PortWrite);
        let step: u64 = if dbl { 2 } else { 1 };
        let page_of = |w: &Self, n: usize| w.cpu.regs.page(n).ok_or(BootError::Unknown(pc));
        let data = |page: u64, off: u64| (((page & 0x7F) << 16) | (off & 0xFFFF)) as u32;
        let (addr_of, n, post): (u64, usize, Option<u64>) = match mem_mode(a) {
            MemMode::Direct(d) => {
                return if k.quals.has(Qual::Mmap) {
                    Ok(Loc::Mmr(d))
                } else {
                    Err(BootError::Unmodelled(pc))
                };
            }
            MemMode::Abs16 => {
                let dph = self.cpu.regs.dph.ok_or(BootError::Unknown(pc))?;
                return Ok(Loc::Data(data(dph, u64::from(k.ext))));
            }
            MemMode::Abs23 => return Ok(Loc::Data(k.ext & 0x7F_FFFF)),
            MemMode::Port16 => return Ok(Loc::Io(k.ext as u16)),
            MemMode::Cdp(_) => return Err(BootError::Unmodelled(pc)),
            MemMode::Ar { n, code } => {
                let n = usize::from(n);
                let ar = self.get(Reg::Ar(n)).ok_or(BootError::Unknown(pc))?;
                // ARMS read as 0, its reset value: the DSP-mode forms [S]
                match ar_modifier(code, false, k.ext as u16) {
                    Some(Modifier::None) => (ar, n, None),
                    Some(Modifier::PostInc) => (ar, n, Some(ar.wrapping_add(step))),
                    Some(Modifier::PostDec) => (ar, n, Some(ar.wrapping_sub(step))),
                    Some(Modifier::Index(kk)) => (ar.wrapping_add(kk as i16 as i64 as u64), n, None),
                    Some(Modifier::PreAdd(kk)) => {
                        let v = ar.wrapping_add(kk as i16 as i64 as u64);
                        (v, n, Some(v))
                    }
                    _ => return Err(BootError::Unmodelled(pc)),
                }
            }
        };
        if let Some(p) = post {
            self.set(Reg::Ar(n), Some(p));
        }
        if port {
            return Ok(Loc::Io(addr_of as u16));
        }
        let page = page_of(self, n)?;
        Ok(Loc::Data(data(page, addr_of)))
    }

    /// Where a dual operand (`XXX MMM`) points, applying its modification.
    fn locate_dual(&mut self, v: u32, pc: u32) -> R<u32> {
        let n = ((v >> 3) & 7) as usize;
        let ar = self.get(Reg::Ar(n)).ok_or(BootError::Unknown(pc))?;
        let page = self.cpu.regs.page(n).ok_or(BootError::Unknown(pc))?;
        match dual_modifier(v) {
            Modifier::None => {}
            Modifier::PostInc => self.set(Reg::Ar(n), Some(ar.wrapping_add(1))),
            Modifier::PostDec => self.set(Reg::Ar(n), Some(ar.wrapping_sub(1))),
            _ => return Err(BootError::Unmodelled(pc)),
        }
        Ok((((page & 0x7F) << 16) | (ar & 0xFFFF)) as u32)
    }

    fn read_word(&mut self, loc: Loc, pc: u32) -> V {
        match loc {
            Loc::Mmr(a) => self.cpu.regs.mmr_read(a),
            Loc::Data(w) => {
                let v = self.flash.word(w).map(u64::from);
                if let Some(x) = v {
                    self.events.push(Ev::Read {
                        pc,
                        addr: w,
                        dbl: false,
                        value: x as u32,
                    });
                }
                v
            }
            Loc::Io(_) => None,
        }
    }

    fn write_word(&mut self, loc: Loc, v: V, pc: u32) {
        match loc {
            Loc::Mmr(a) => self.mmr_write(a, v),
            Loc::Io(p) => self.events.push(Ev::Port { port: p, value: v }),
            Loc::Data(w) => {
                // coalesce a run of equal stores from one instruction into one fill
                if let (
                    Some(x),
                    Some(Ev::Fill {
                        pc: p,
                        dst,
                        words,
                        value,
                    }),
                ) = (v, self.events.last_mut())
                    && *p == pc
                    && u64::from(*value) == x & 0xFFFF
                    && dst.wrapping_add(*words) == w
                {
                    *words = words.wrapping_add(1);
                    return;
                }
                match v {
                    Some(x) => self.events.push(Ev::Fill {
                        pc,
                        dst: w,
                        words: 1,
                        value: x as u16,
                    }),
                    None => self.events.push(Ev::Store { dst: w }),
                }
            }
        }
    }

    fn move_word(&mut self, src: u32, dst: u32, io: bool, pc: u32) {
        if let Some(Ev::Copy {
            pc: p,
            src: s,
            dst: d,
            words,
            io: i,
        }) = self.events.last_mut()
            && *p == pc
            && *i == io
            && s.wrapping_add(*words) == src
            && d.wrapping_add(*words) == dst
        {
            *words = words.wrapping_add(1);
            return;
        }
        self.events.push(Ev::Copy {
            pc,
            src,
            dst,
            words: 1,
            io,
        });
    }

    /// A non-negative accumulator value, refusing a negative one (whose meaning SXMD/M40 would decide).
    fn nonneg(&self, v: u64, pc: u32) -> R<u64> {
        if (v & AC_MASK) >> 39 == 1 {
            Err(BootError::ModeDependent(pc))
        } else {
            Ok(v & AC_MASK)
        }
    }

    fn field(insn: &Insn, l: u8, pc: u32) -> R<u32> {
        insn.field(l).map(|f| f.0).ok_or(BootError::Unmodelled(pc))
    }

    /// Executes one instruction: its flow; the forms it models are split by kind to keep each frame small.
    fn exec(&mut self, insn: &Insn, pc: u32, base: u32) -> R<Flow> {
        let row = insn.row().ok_or(BootError::Unmodelled(pc))?;
        let f = |l| Self::field(insn, l, pc);
        let target = || insn.label(base).ok_or(BootError::Unmodelled(pc));
        match row.syntax {
            "RPT CSR" => {
                let n = self.cpu.regs.csr.ok_or(BootError::Unknown(pc))?;
                return Ok(Flow::Repeat(((n & 0xFFFF) as u32).wrapping_add(1)));
            }
            "RPT {k}" => return Ok(Flow::Repeat(f(b'k')?.saturating_add(1))),
            "B {L}" | "B {P}" => {
                let t = target()?;
                return Ok(if t == pc { Flow::Halt } else { Flow::Goto(t) });
            }
            "BCC {L}, {C}" | "BCC {l}, {C}" | "BCC {P}, {C}" => {
                let t = target()?;
                return match self.cpu.regs.cond(f(b'C')?) {
                    Some(true) => Ok(Flow::Goto(t)),
                    Some(false) => Ok(Flow::Next),
                    None if t <= pc => {
                        self.events.push(Ev::Poll { at: pc });
                        Ok(Flow::Next)
                    }
                    None => Err(BootError::Undecidable(pc)),
                };
            }
            "CALL {L}" | "CALL {P}" => return Ok(Flow::Call(target()?)),
            "RET" => return Ok(Flow::Return),
            x => {
                if !self.exec_regs(insn, pc, x)? && !self.exec_mem(insn, pc, x)? {
                    return Err(BootError::Unmodelled(pc));
                }
            }
        }
        Ok(Flow::Next)
    }

    /// The register forms: `true` when `syntax` is one.
    fn exec_regs(&mut self, insn: &Insn, pc: u32, syntax: &str) -> R<bool> {
        let f = |l| Self::field(insn, l, pc);
        let s = |this: &Self| f(b'S').map(|v| this.get(reg(v)));
        match syntax {
            "NOP" | "NOP_16" | "AADD {K}, SP" => {}
            x if x.starts_with("BSET {k}, ST") || x.starts_with("BCLR {k}, ST") => {}
            "MOV {k}, DPH" => self.cpu.regs.dph = Some(u64::from(f(b'k')?)),
            "MOV {k}, MDP05" => self.cpu.regs.mdp05 = Some(u64::from(f(b'k')?)),
            "MOV {k}, MDP67" => self.cpu.regs.mdp67 = Some(u64::from(f(b'k')?)),
            "MOV {k}, SP" | "MOV {k}, SSP" | "MOV {k}, PDP" => {}
            "MOV {k}, CSR" => self.cpu.regs.csr = Some(u64::from(f(b'k')?)),
            "MOV {k}, {D}" => self.set(reg(f(b'D')?), Some(u64::from(f(b'k')?))),
            "MOV {k:neg}, {D}" => self.set(reg(f(b'D')?), Some(0u64.wrapping_sub(u64::from(f(b'k')?)))),
            "MOV {K}, {D}" => {
                let k = sext(f(b'K')?, 16);
                self.set(reg(f(b'D')?), Some(i64::from(k) as u64));
            }
            "MOV {K} << #16, {d}" => {
                let k = sext(f(b'K')?, 16);
                self.set(Reg::Ac(f(b'd')? as usize), Some((i64::from(k) << 16) as u64));
            }
            "MOV {S}, {D}" | "AMOV {S}, {D}" => {
                let v = s(self)?;
                self.set(reg(f(b'D')?), v);
            }
            "AMOV {P:imm}, {D}" => self.set(reg(f(b'D')?), Some(u64::from(f(b'P')?))),
            "MOV {S}, CSR" => self.cpu.regs.csr = s(self)?.map(|v| v & 0xFFFF),
            "ADD {k}, {D}" | "SUB {k}, {D}" => {
                let d = reg(f(b'D')?);
                let k = u64::from(f(b'k')?);
                let v = self.get(d).map(|x| {
                    if syntax.starts_with("ADD") {
                        x.wrapping_add(k)
                    } else {
                        x.wrapping_sub(k)
                    }
                });
                self.set(d, v);
            }
            "AADD {S}, {D}" | "ASUB {S}, {D}" | "ADD {S}, {D}" | "SUB {S}, {D}" | "AND {S}, {D}" | "OR {S}, {D}"
            | "XOR {S}, {D}" => {
                let src = s(self)?;
                let d = reg(f(b'D')?);
                let dv = self.get(d);
                let v = match (src, dv) {
                    (Some(a), Some(b)) => Some(match syntax.split(' ').next().unwrap_or("") {
                        "AADD" | "ADD" => b.wrapping_add(a),
                        "ASUB" | "SUB" => b.wrapping_sub(a),
                        "AND" => b & a,
                        "OR" => b | a,
                        _ => b ^ a,
                    }),
                    _ => None,
                };
                self.set(d, v);
            }
            "AND {k}, {S}, {D}" | "OR {k}, {S}, {D}" | "XOR {k}, {S}, {D}" | "ADD {K}, {S}, {D}"
            | "SUB {K}, {S}, {D}" => {
                let src = s(self)?;
                let k = if syntax.contains("{K}") {
                    i64::from(sext(f(b'K')?, 16)) as u64
                } else {
                    u64::from(f(b'k')?)
                };
                let v = src.map(|a| match syntax.split(' ').next().unwrap_or("") {
                    "AND" => a & k,
                    "OR" => a | k,
                    "XOR" => a ^ k,
                    "ADD" => a.wrapping_add(k),
                    _ => a.wrapping_sub(k),
                });
                self.set(reg(f(b'D')?), v);
            }
            "NOT {S}, {D}" => {
                let v = s(self)?.map(|a| !a);
                self.set(reg(f(b'D')?), v);
            }
            "SFTL {s}, {h}, {d}" | "SFTS {s}, {h}, {d}" => {
                let sh = sext(f(b'h')?, 6);
                let v = match self.get(Reg::Ac(f(b's')? as usize)) {
                    Some(x) => Some(shift(self.nonneg(x, pc)?, sh, 40, false)),
                    None => None,
                };
                self.set(Reg::Ac(f(b'd')? as usize), v);
            }
            "OR {s} << {h}, {d}" => {
                let sh = sext(f(b'h')?, 6);
                let a = self.get(Reg::Ac(f(b's')? as usize));
                let d = Reg::Ac(f(b'd')? as usize);
                let v = match (a, self.get(d)) {
                    (Some(x), Some(y)) => Some(y | shift(self.nonneg(x, pc)?, sh, 40, false)),
                    _ => None,
                };
                self.set(d, v);
            }
            "SFTS {D}, #-1" | "SFTL {D}, #-1" | "SFTS {D}, #1" | "SFTL {D}, #1" => {
                let d = reg(f(b'D')?);
                let v = match self.get(d) {
                    Some(x) => {
                        let x = match d {
                            Reg::Ac(_) => self.nonneg(x, pc)?,
                            _ if syntax.starts_with("SFTS") && x & 0x8000 != 0 => {
                                return Err(BootError::ModeDependent(pc));
                            }
                            _ => x,
                        };
                        Some(if syntax.ends_with("#-1") { x >> 1 } else { x << 1 })
                    }
                    None => None,
                };
                self.set(d, v);
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// The memory and stack forms: `true` when `syntax` is one.
    fn exec_mem(&mut self, insn: &Insn, pc: u32, syntax: &str) -> R<bool> {
        let f = |l| Self::field(insn, l, pc);
        let s = |this: &Self| f(b'S').map(|v| this.get(reg(v)));
        match syntax {
            "MOV[g:40] dbl({M}), {d}" => {
                let loc = self.locate(insn, pc, true)?;
                let v = match loc {
                    Loc::Data(w) => match (self.flash.word(w), self.flash.word(w.wrapping_add(1))) {
                        (Some(hi), Some(lo)) => {
                            let v = u32::from(hi) << 16 | u32::from(lo);
                            self.events.push(Ev::Read {
                                pc,
                                addr: w,
                                dbl: true,
                                value: v,
                            });
                            // a negative long word's guard bits are SXMD's: unknown (an error only if used)
                            (v >> 31 == 0).then_some(u64::from(v))
                        }
                        _ => None,
                    },
                    _ => return Err(BootError::Unmodelled(pc)),
                };
                self.set(Reg::Ac(f(b'd')? as usize), v);
            }
            "MOV {M}, {D}" => {
                let loc = self.locate(insn, pc, false)?;
                let v = self.read_word(loc, pc);
                let d = reg(f(b'D')?);
                // a negative word loaded into an accumulator is sign-extended by SXMD: unknown
                let v = if matches!(d, Reg::Ac(_)) {
                    v.filter(|x| x & 0x8000 == 0)
                } else {
                    v
                };
                self.set(d, v);
            }
            "MOV [u:uns(]{M}[u:)], {d}" | "MOV [u:uns(]{M}[u:)] << {h}, {d}" => {
                let loc = self.locate(insn, pc, false)?;
                let v = self.read_word(loc, pc);
                let v = if f(b'u')? == 0 {
                    v.filter(|x| x & 0x8000 == 0)
                } else {
                    v
                };
                let sh = if syntax.contains("{h}") { sext(f(b'h')?, 6) } else { 0 };
                self.set(Reg::Ac(f(b'd')? as usize), v.map(|x| shift(x, sh, 40, false)));
            }
            "MOV {M}, DPH" | "MOV {M}, MDP05" | "MOV {M}, MDP67" => {
                let loc = self.locate(insn, pc, false)?;
                let v = self.read_word(loc, pc).map(|x| x & 0x7F);
                match syntax {
                    "MOV {M}, DPH" => self.cpu.regs.dph = v,
                    "MOV {M}, MDP05" => self.cpu.regs.mdp05 = v,
                    _ => self.cpu.regs.mdp67 = v,
                }
            }
            "MOV {S}, {M}" => {
                let v = s(self)?;
                let loc = self.locate(insn, pc, false)?;
                self.write_word(loc, v.map(|x| x & 0xFFFF), pc);
            }
            "MOV {K}, {M}" => {
                let k = f(b'K')?;
                let loc = self.locate(insn, pc, false)?;
                self.write_word(loc, Some(u64::from(k & 0xFFFF)), pc);
            }
            "MOV {m}, {n}" => {
                let k = insn.known().ok_or(BootError::Unmodelled(pc))?;
                if k.quals.has(Qual::PortRead) || k.quals.has(Qual::Mmap) {
                    return Err(BootError::Unmodelled(pc));
                }
                let src = self.locate_dual(f(b'm')?, pc)?;
                let dst = self.locate_dual(f(b'n')?, pc)?;
                self.move_word(src, dst, k.quals.has(Qual::PortWrite), pc);
            }
            "BTST {k}, {M}, TC1" | "BTST {k}, {M}, TC2" => {
                let bit = f(b'k')?;
                let loc = self.locate(insn, pc, false)?;
                let v = self.read_word(loc, pc);
                let i = usize::from(syntax.ends_with("TC2"));
                if let Some(t) = self.cpu.regs.tc.get_mut(i) {
                    *t = v.map(|x| (x >> (bit & 15)) & 1 == 1);
                }
            }
            "BTST {M}, {S}, {q}" => {
                let a = insn.mem_byte().ok_or(BootError::Unmodelled(pc))?;
                let MemMode::Direct(bit) = mem_mode(a) else {
                    return Err(BootError::Unmodelled(pc));
                };
                let v = s(self)?;
                let i = f(b'q')? as usize;
                if let Some(t) = self.cpu.regs.tc.get_mut(i) {
                    *t = v.map(|x| (x >> (bit & 63)) & 1 == 1);
                }
            }
            "PSH {S}" => {
                let v = s(self)?;
                self.cpu.stack.push(v);
            }
            "POP {D}" => {
                let v = self.cpu.stack.pop().flatten();
                self.set(reg(f(b'D')?), v);
            }
            "PSH {S}, {D}" => {
                let a = s(self)?;
                let b = self.get(reg(f(b'D')?));
                self.cpu.stack.push(a);
                self.cpu.stack.push(b);
            }
            "POP {S}, {D}" => {
                let b = self.cpu.stack.pop().flatten();
                let a = self.cpu.stack.pop().flatten();
                self.set(reg(f(b'D')?), b);
                self.set(reg(f(b'S')?), a);
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// Walks from `entry` to the branch to itself; the events and the terminal address.
    fn walk(&mut self, entry: u32) -> R<u32> {
        let mut pc = entry;
        let mut frames: Vec<Frame> = Vec::new();
        loop {
            // a followed call that runs too long is opaque too (main never returns)
            let r = match frames.last() {
                Some(fr) if self.steps.wrapping_sub(fr.steps) > self.limits.callee_steps => {
                    Err(BootError::Budget(self.limits.callee_steps))
                }
                _ => self.step(pc, &mut frames),
            };
            match r {
                Ok(Some(next)) => pc = next,
                Ok(None) => return Ok(pc),
                Err(e) => {
                    // an error inside a followed call makes that call opaque; at the top it is the handler's
                    let Some(fr) = frames.pop() else {
                        return Err(e);
                    };
                    if self.steps > self.limits.steps {
                        return Err(e);
                    }
                    let ac0 = fr.cpu.regs.get(Reg::Ac(0));
                    self.cpu = fr.cpu;
                    self.cpu.forget();
                    self.events.truncate(fr.events);
                    self.events.push(Ev::Opaque {
                        at: fr.at,
                        target: fr.target,
                        ac0,
                    });
                    pc = fr.ret;
                }
            }
        }
    }

    /// One instruction (or a parallel pair, or a repeat) at `pc`: the next address, or `None` at the terminal loop.
    ///
    /// Pairs: an instruction whose parallel-enable bit is set runs in parallel with the one before it, and a relative
    /// label counts from the end of the pair \[D: on 04.08's reached code, 1,171 of 1,175 such instructions meet
    /// SPRU374G §2.2's pair rules read so (the other 4 have no reached predecessor) and 165 break them read the other
    /// way; a `CALL` opening a pair lands on a function's prologue counted from the pair's end and on the `RET` before
    /// it counted from its own\]. Both halves read their operands before either writes (SPRU371F §1.7).
    fn step(&mut self, pc: u32, frames: &mut Vec<Frame>) -> R<Option<u32>> {
        self.tick()?;
        let insn = self.fetch(pc)?;
        let mut end = pc.wrapping_add(u32::from(insn.len));
        let second = self
            .code(end)
            .map(decode)
            .filter(|i| i.parallel() && i.known().is_some());
        let flow = match second {
            None => self.exec(&insn, pc, end)?,
            Some(b) => {
                let at_b = end;
                end = end.wrapping_add(u32::from(b.len));
                let pre = self.cpu.clone();
                let fa = self.exec(&insn, pc, end)?;
                let after_a = core::mem::replace(&mut self.cpu, pre.clone());
                let fb = self.exec(&b, at_b, end)?;
                self.cpu = merge(&pre, after_a, &self.cpu).ok_or(BootError::Unmodelled(at_b))?;
                match (fa, fb) {
                    (f, Flow::Next) | (Flow::Next, f) => f,
                    _ => return Err(BootError::Unmodelled(at_b)),
                }
            }
        };
        Ok(match flow {
            Flow::Next => Some(end),
            Flow::Goto(t) => Some(t),
            Flow::Halt => None,
            Flow::Repeat(n) => {
                let body = self.fetch(end)?;
                let after = end.wrapping_add(u32::from(body.len));
                for _ in 0..n {
                    self.tick()?;
                    if !matches!(self.exec(&body, end, after)?, Flow::Next) {
                        return Err(BootError::Unmodelled(end));
                    }
                }
                Some(after)
            }
            Flow::Call(t) => {
                let followable = frames.len() < self.limits.depth && self.code(t).is_some();
                if followable {
                    frames.push(Frame {
                        ret: end,
                        at: pc,
                        target: t,
                        cpu: self.cpu.clone(),
                        events: self.events.len(),
                        steps: self.steps,
                    });
                    Some(t)
                } else {
                    let ac0 = self.get(Reg::Ac(0));
                    self.cpu.forget();
                    self.events.push(Ev::Opaque { at: pc, target: t, ac0 });
                    Some(end)
                }
            }
            Flow::Return => match frames.pop() {
                Some(fr) => Some(fr.ret),
                None => return Err(BootError::Returned(pc)),
            },
        })
    }

    /// The code at program byte `pc` as the DSP runs it: the flash's (in place, or the block the MCU copied), else, where
    /// the place follows them, a section the handler copied from the flash window before.
    fn code(&self, pc: u32) -> Option<&[u8]> {
        if let Some(c) = self.flash.code_xip(pc) {
            return Some(c);
        }
        if !self.flash.place().follow_copies {
            return None;
        }
        self.events.iter().rev().find_map(|e| match *e {
            Ev::Copy {
                src,
                dst,
                words,
                io: false,
                ..
            } => {
                let word = (pc >> 1).checked_sub(dst).filter(|&w| w < words)?;
                let off = (word << 1) | (pc & 1);
                let left = (words << 1).checked_sub(off)?;
                let from = self.flash.place().flash_of_word(src)?;
                self.flash
                    .at_flash(from.wrapping_add(off))
                    .map(|b| b.get(..left as usize).unwrap_or(b))
            }
            _ => None,
        })
    }

    fn tick(&mut self) -> R<()> {
        self.steps = self.steps.saturating_add(1);
        if self.steps > self.limits.steps {
            Err(BootError::Budget(self.limits.steps))
        } else {
            Ok(())
        }
    }

    fn fetch(&self, pc: u32) -> R<Insn> {
        let code = self.code(pc).ok_or(BootError::NotInFlash(pc))?;
        let insn = decode(code);
        match insn.form {
            ngfxe_isa_c55x::Form::Known(_) => Ok(insn),
            ngfxe_isa_c55x::Form::Unknown(u) => Err(BootError::Undecoded {
                at: pc,
                head: match u {
                    Unknown::Head(h)
                    | Unknown::Code(h)
                    | Unknown::StrayQualifier(h)
                    | Unknown::Truncated(h)
                    | Unknown::Listed(h, _) => h,
                },
            }),
        }
    }
}

/// The state after a parallel pair: each half's writes over the state both read (`pre`); `None` when both halves
/// wrote one register differently, or both moved the stack.
fn merge(pre: &Cpu, a: Cpu, b: &Cpu) -> Option<Cpu> {
    fn pick<T: PartialEq + Copy>(p: T, a: T, b: T) -> Option<T> {
        match (a != p, b != p) {
            (true, true) if a != b => None,
            (_, true) => Some(b),
            _ => Some(a),
        }
    }
    if a.stack != pre.stack && b.stack != pre.stack {
        return None;
    }
    let mut out = a;
    for i in 0..8 {
        let v = pick(*pre.regs.ar.get(i)?, *out.regs.ar.get(i)?, *b.regs.ar.get(i)?)?;
        *out.regs.ar.get_mut(i)? = v;
    }
    for i in 0..4 {
        let v = pick(*pre.regs.t.get(i)?, *out.regs.t.get(i)?, *b.regs.t.get(i)?)?;
        *out.regs.t.get_mut(i)? = v;
        let v = pick(*pre.regs.ac.get(i)?, *out.regs.ac.get(i)?, *b.regs.ac.get(i)?)?;
        *out.regs.ac.get_mut(i)? = v;
    }
    for i in 0..2 {
        let v = pick(*pre.regs.tc.get(i)?, *out.regs.tc.get(i)?, *b.regs.tc.get(i)?)?;
        *out.regs.tc.get_mut(i)? = v;
    }
    out.regs.csr = pick(pre.regs.csr, out.regs.csr, b.regs.csr)?;
    out.regs.dph = pick(pre.regs.dph, out.regs.dph, b.regs.dph)?;
    out.regs.mdp05 = pick(pre.regs.mdp05, out.regs.mdp05, b.regs.mdp05)?;
    out.regs.mdp67 = pick(pre.regs.mdp67, out.regs.mdp67, b.regs.mdp67)?;
    if b.stack != pre.stack {
        out.stack.clone_from(&b.stack);
    }
    Some(out)
}

/// Walks the reset handler at program address `handler` and reads its tables.
///
/// # Errors
/// [`BootError`]: the walk stopped, or what it did does not make a copy table and fills that account for themselves.
pub fn read(flash: &Flash<'_>, handler: u32, limits: &Limits) -> Result<Boot, BootError> {
    if flash.code_xip(handler).is_none() {
        return Err(BootError::NotInFlash(handler));
    }
    let mut w = Walker {
        flash,
        cpu: Cpu::default(),
        events: Vec::new(),
        steps: 0,
        limits: *limits,
    };
    let terminal = w.walk(handler)?;
    assemble(flash, handler, terminal, w.steps, &w.events)
}

/// The tables from the walk's events: each fill and copy run takes the table reads of its loop iteration (the last two
/// 32-bit reads before a fill, the last three before a copy-table copy, the last three word reads before an
/// initialisation record's copy).
fn assemble(flash: &Flash<'_>, handler: u32, terminal: u32, steps: u32, events: &[Ev]) -> Result<Boot, BootError> {
    let mut reads: Vec<(u32, u32, bool, u32)> = Vec::new(); // pc, addr, dbl, value
    let mut fills: Vec<(u32, u32, u16, Fill)> = Vec::new(); // (start pc, end pc, value) → fill
    let mut sections: Vec<Section> = Vec::new();
    let mut copy_table: Option<u32> = None;
    let mut copy_pc: Option<u32> = None;
    // the last record's source word's table address, for a record another routine copies (a walk that follows copies)
    let mut last_record: Option<u32> = None;
    let follows = flash.place().follow_copies;
    let mut cinit: Option<Cinit> = None;
    let mut boot_calls: Vec<u32> = Vec::new();
    let mut own_list: Option<u32> = None;
    let mut unpacked: Vec<late::Unpacked> = Vec::new();
    let mut assumptions: Vec<Assumption> = Vec::new();
    let mut port_writes: Vec<(u16, Option<u16>)> = Vec::new();
    let (mut ivpd, mut ivph, mut ier0, mut ier1) = (None, None, false, false);
    let mut i = 0usize;
    while let Some(ev) = events.get(i) {
        i = i.wrapping_add(1);
        match *ev {
            Ev::Read { pc, addr, dbl, value } => reads.push((pc, addr, dbl, value)),
            Ev::Fill { pc, dst, words, value } => {
                // the copy routine's pad of an odd section's last word
                if let Some(s) = sections.last_mut()
                    && words == 1
                    && sections_pad_at(s) == Some(dst)
                {
                    s.padded = true;
                    s.pad = Some((value & 0xFF) as u8);
                    continue;
                }
                let dbls: Vec<_> = reads.iter().rev().filter(|r| r.2).take(2).copied().collect();
                let (Some(end), Some(start)) = (dbls.first(), dbls.get(1)) else {
                    // a single store, not a table-driven fill (the odd-byte pad is a Store when its value is unknown)
                    continue;
                };
                if start.3 != dst || end.3 != dst.wrapping_add(words).wrapping_sub(1) {
                    return Err(BootError::FillShape(pc));
                }
                let key = (start.0, end.0, value);
                match fills.iter_mut().find(|f| (f.0, f.1, f.2) == key) {
                    Some(f) => f.3.ranges.push(Range {
                        start: start.3,
                        end: end.3,
                    }),
                    None => fills.push((
                        key.0,
                        key.1,
                        key.2,
                        Fill {
                            tables: (start.1, end.1),
                            value,
                            ranges: alloc::vec![Range {
                                start: start.3,
                                end: end.3,
                            }],
                        },
                    )),
                }
                reads.clear();
            }
            Ev::Copy {
                pc,
                src,
                dst,
                words,
                io,
            } => {
                let last3: Vec<_> = reads.iter().rev().take(3).copied().collect();
                let all_dbl = last3.len() == 3 && last3.iter().all(|r| r.2);
                // a record the table's loop hands to a routine of its own in a section it copied first: its three reads
                // the table's next record's (a walk that follows copies; on WD2 the third record's copy runs in the
                // internal RAM the second record filled)
                let next_record = follows
                    && last3
                        .get(2)
                        .zip(last_record)
                        .is_some_and(|(r, at)| r.1 == at.wrapping_add(6));
                if all_dbl && (copy_pc.is_none_or(|p| p == pc) || next_record) {
                    // (len, dst, src) in reverse order of reading
                    let (Some(len), Some(d), Some(s)) = (last3.first(), last3.get(1), last3.get(2)) else {
                        return Err(BootError::NoCopyTable);
                    };
                    copy_pc.get_or_insert(pc);
                    copy_table.get_or_insert(s.1);
                    last_record = Some(s.1);
                    let index = sections.len();
                    let rec = Section {
                        src: s.3,
                        dst: d.3,
                        len: len.3,
                        padded: false,
                        pad: None,
                    };
                    if io || src != rec.src >> 1 || dst != rec.dst >> 1 || words != rec.len >> 1 {
                        return Err(BootError::Record {
                            index,
                            why: "the copy does not match the record",
                        });
                    }
                    sections.push(rec);
                } else {
                    // an initialisation record: the table starts at the first of the first record's three word reads
                    let words_read: Vec<_> = reads.iter().filter(|r| !r.2).collect();
                    let first = words_read
                        .len()
                        .checked_sub(3)
                        .and_then(|k| words_read.get(k))
                        .map_or(0, |r| r.1);
                    let c = cinit.get_or_insert_with(|| Cinit {
                        table: first,
                        records: Vec::new(),
                    });
                    c.records.push(CinitRecord { src, dst, words, io });
                }
                reads.clear();
            }
            Ev::Store { dst } => {
                if let Some(s) = sections.last_mut()
                    && sections_pad_at(s) == Some(dst)
                {
                    s.padded = true;
                }
            }
            Ev::Mmr { mmr, value } => match mmr {
                0x49 => ivpd = value.map(|v| v as u16),
                0x4A => ivph = value.map(|v| v as u16),
                0x00 => ier0 = value == Some(0),
                0x45 => ier1 = value == Some(0),
                _ => {}
            },
            Ev::Port { port, value } => port_writes.push((port, value.map(|v| v as u16))),
            Ev::Opaque { at, target, ac0 } => {
                boot_calls.push(target);
                assumptions.push(Assumption::OpaqueCall(at));
                // a call not followed whose AC0 holds a list the DSP unpacks itself (07.02's unpacker)
                if own_list.is_none()
                    && let Some(list) = ac0.map(|v| (v & 0x00FF_FFFF) as u32)
                    && let Some(s) = flash.code_xip(list).and_then(late::own_sections)
                {
                    own_list = Some(list);
                    unpacked = s;
                }
            }
            Ev::Poll { at } => assumptions.push(Assumption::PollEnds(at)),
        }
    }
    let copy_table = copy_table.ok_or(BootError::NoCopyTable)?;
    // the later form's copy list lacks its zero (05.60 to 08.11), so the handler's loop takes the next table's first row
    // as a block from internal RAM and copies it all the same [C:fw]: the list ends at the first source outside the
    // region, and the rows from there are its overrun
    let mut overrun = Vec::new();
    if flash.region().late_list.is_some() {
        let (lo, hi) = flash.region().program();
        if let Some(k) = sections
            .iter()
            .position(|s| s.src < lo || s.src.checked_add(s.len).is_none_or(|e| e > hi))
        {
            overrun = sections.split_off(k);
        }
    }
    check_sections(flash, &sections)?;
    let main = boot_calls.last().copied();
    let init = boot_calls.len().checked_sub(2).and_then(|k| boot_calls.get(k)).copied();
    Ok(Boot {
        handler,
        copy_table,
        sections,
        overrun,
        own_list,
        unpacked,
        fills: fills.into_iter().map(|f| f.3).collect(),
        cinit,
        ivpd,
        ivph,
        ier_cleared: ier0 && ier1,
        calls: boot_calls,
        main,
        init,
        terminal,
        assumptions,
        port_writes,
        steps,
    })
}

/// Whether section `s` lies whole in the top bank ([`TOP_BANK`]).
fn in_top_bank(s: &Section) -> bool {
    s.dst >= TOP_BANK.0 && s.dst.checked_add(s.len).is_some_and(|end| end <= TOP_BANK.1)
}

/// The data word an odd section's pad goes to: the word after its `len / 2` whole words.
fn sections_pad_at(s: &Section) -> Option<u32> {
    (s.len & 1 == 1).then(|| (s.dst >> 1).wrapping_add(s.len >> 1))
}

/// Refuses records that cannot be right: an empty one, a source outside the flash executed in place, a destination
/// inside the flash window but for the top bank ([`TOP_BANK`]), an odd address, or two destinations that overlap.
fn check_sections(flash: &Flash<'_>, sections: &[Section]) -> Result<(), BootError> {
    let (lo, hi) = flash.program();
    for (index, s) in sections.iter().enumerate() {
        let bad = |why| Err(BootError::Record { index, why });
        if s.len == 0 {
            return bad("an empty section");
        }
        if s.src & 1 == 1 || s.dst & 1 == 1 {
            return bad("an odd byte address");
        }
        let src_end = s.src.checked_add(s.len);
        if s.src < lo || src_end.is_none_or(|e| e > hi) {
            return bad("the source lies outside the DSP region");
        }
        if s.dst >= flash.place().program && !in_top_bank(s) {
            return bad("the destination lies in the flash window");
        }
        let end = s.dst.saturating_add(s.len);
        for (j, o) in sections.iter().enumerate() {
            if j != index && s.dst < o.dst.saturating_add(o.len) && o.dst < end {
                return bad("two destinations overlap");
            }
        }
    }
    Ok(())
}
