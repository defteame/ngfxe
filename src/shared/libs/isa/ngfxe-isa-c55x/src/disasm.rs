// SPDX-License-Identifier: MPL-2.0

//! The disassembler, in TI's mnemonic syntax (SPRU374G): `MOV #2D00h, SP`, `BCC 01D44Ah, AC0 == #0`,
//! `MOV AR0, mmap(@IVPD)`, `MOV.CR *AR3+, AC0`, `ADD *AR2+, AC1 || MOV #5, AR1` (the pair printed by the caller).
//!
//! Templates: a row's syntax is literal text, `{f}` for field `f` printed as its kind says
//! ([`crate::field::Kind`]), `{f:imm}` to print an address field as a constant, `{k:neg}` for `MOV -k4, dst`, and
//! `[f:text]` for text printed only when the one-bit field `f` is 1 (`MPY[r:R]` prints `MPYR` with rounding). The
//! optional operands of the manual's syntax (`[ACx,]`, `[src,]`, `[, ACy]`) are always printed; the label of
//! `XCC [label, ]cond` never is (it is the assembler's).
//!
//! Numbers are TI hex (`2D00h`, `0FFFFh`; digits below ten plain); program addresses six digits
//! (`082FE86h`); a relative label is printed as the address it names, counted from the end of the instruction.
//!
//! Qualifiers print where the manual writes them: `mmap` wraps the direct operand (`mmap(@IVPD)`, with the MMR's
//! name when SPRU371F gives one), `port()` wraps the memory operand it qualifies (`port(*AR3)`), `.LR`/`.CR` suffix
//! the mnemonic (`MOV.CR`). An unknown prints `.byte 8Ah` and why.
//!
//! Comments: a status bit the Lead3 firmware names by its use follows its `BSET`/`BCLR` as a comment
//! (`BSET #0Ah, ST1_55 ; INTM`, the delta register's per-bit table); the instruction's own text stays TI's.

use core::fmt;

use crate::decode::{Form, Insn, Unknown};
use crate::field::{self, Kind};
use crate::operand::{self, CMEM, Hex, Modes, PAddr, REGS, RELOPS, SHex, SWAPS, XREGS};
use crate::table::Qual;
use core::fmt::Write as _;

/// An instruction at an address, to print.
#[derive(Clone, Copy, Debug)]
pub struct Disasm<'a> {
    insn: &'a Insn,
    addr: u32,
    modes: Modes,
    /// A soft-dual member's dual operand, printed for its memory operand ([`crate::soft_dual::Member::dual`]).
    dual: Option<u8>,
}

impl<'a> Disasm<'a> {
    /// `insn` at program byte address `addr`, spelled for `modes`.
    #[must_use]
    pub const fn new(insn: &'a Insn, addr: u32, modes: Modes) -> Disasm<'a> {
        Disasm {
            insn,
            addr,
            modes,
            dual: None,
        }
    }
}

/// Writes `s` with `.LR`/`.CR` inserted after the first word (the mnemonic).
struct Suffixed<'s> {
    text: &'s str,
    suffix: &'static str,
}

impl fmt::Display for Suffixed<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.text.find(' ') {
            Some(i) if !self.suffix.is_empty() => {
                let (a, b) = self.text.split_at(i);
                write!(f, "{a}{}{b}", self.suffix)
            }
            _ => write!(f, "{}{}", self.text, self.suffix),
        }
    }
}

/// A small fixed buffer the template renders into (no allocation: the crate is `no_std` without `alloc`).
struct Buf {
    b: [u8; 160],
    n: usize,
}

impl fmt::Write for Buf {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let bytes = s.as_bytes();
        let end = self.n + bytes.len();
        if end > self.b.len() {
            return Err(fmt::Error);
        }
        self.b[self.n..end].copy_from_slice(bytes);
        self.n = end;
        Ok(())
    }
}

impl Buf {
    fn as_str(&self) -> &str {
        core::str::from_utf8(&self.b[..self.n]).unwrap_or("?")
    }
}

impl fmt::Display for Disasm<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let k = match self.insn.form {
            Form::Unknown(u) => {
                let why = match u {
                    Unknown::Head(_) => "unassigned head",
                    Unknown::Code(_) => "unassigned code",
                    Unknown::StrayQualifier(_) => "stray qualifier",
                    Unknown::Truncated(_) => "truncated",
                    Unknown::Listed(_, row) => {
                        let id = match crate::table::ROWS.get(row as usize).map(|r| r.cite) {
                            Some(crate::table::Cite::Delta(d)) => d,
                            _ => "?",
                        };
                        return write!(
                            f,
                            ".byte {} ; listed delta {id}: its Lead3 decode is unknown",
                            Hex(u32::from(u.head()))
                        );
                    }
                };
                return write!(f, ".byte {} ; {why}", Hex(u32::from(u.head())));
            }
            Form::Known(k) => k,
        };
        let Some(row) = self.insn.row() else {
            return f.write_str(".byte ?");
        };
        // a soft-dual packet: its two instructions as a parallel pair, each memory operand the dual one it carries
        if row.role == crate::table::Role::SoftDual {
            let Some(p) = self.insn.soft_dual() else {
                return f.write_str(".byte ?");
            };
            let (first, second) = (p.first, p.second);
            let a = Disasm {
                insn: &first.insn,
                addr: self.addr,
                modes: self.modes,
                dual: first.dual,
            };
            let b = Disasm {
                insn: &second.insn,
                addr: self.addr,
                modes: self.modes,
                dual: second.dual,
            };
            return write!(f, "{a} || {b}");
        }
        let mut buf = Buf { b: [0; 160], n: 0 };
        render(&mut buf, self, row.syntax).map_err(|_| fmt::Error)?;
        let suffix = if k.quals.has(Qual::Cr) {
            ".CR"
        } else if k.quals.has(Qual::Lr) {
            ".LR"
        } else {
            ""
        };
        write!(
            f,
            "{}",
            Suffixed {
                text: buf.as_str(),
                suffix
            }
        )?;
        // the hardware extensions' qualifier, with the code it makes of the instruction's bits
        if k.quals.has(Qual::Copr) {
            match crate::copr::qualified_code(self.insn) {
                Some(code) => write!(f, " || copr(#{})", Hex(u32::from(code)))?,
                None => f.write_str(" || copr()")?,
            }
        }
        match status_name(self.insn, row.syntax) {
            Some(name) => write!(f, " ; {name}"),
            None => Ok(()),
        }
    }
}

/// The Lead3 name of the status bit a `BSET`/`BCLR k4, STx_55` names, from the delta register's per-bit table
/// (`ngfxe_c55x_deltas::STATUS_BITS`, where the Lead3's status layout lives).
fn status_name(insn: &Insn, syntax: &str) -> Option<&'static str> {
    let reg = syntax
        .strip_prefix("BSET {k}, ST")
        .or_else(|| syntax.strip_prefix("BCLR {k}, ST"))?
        .strip_suffix("_55")?;
    let mmr = *crate::mmr::ST_MMRS.get(usize::from(reg.parse::<u8>().ok()?))?;
    let (bit, _) = insn.field(b'k')?;
    let b = ngfxe_c55x_deltas::status_bit(mmr, u8::try_from(bit).ok()?)?;
    (!b.lead3.is_empty()).then_some(b.lead3)
}

/// Renders template `t` for `d` into `out`.
fn render(out: &mut dyn fmt::Write, d: &Disasm<'_>, t: &str) -> fmt::Result {
    let b = t.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'{' => {
                let end = t[i..].find('}').map_or(b.len(), |e| i + e);
                let spec = &t[i + 1..end];
                let (letter, how) = match spec.split_once(':') {
                    Some((l, h)) => (l.as_bytes().first().copied().unwrap_or(0), h),
                    None => (spec.as_bytes().first().copied().unwrap_or(0), ""),
                };
                operand(out, d, letter, how)?;
                i = end + 1;
            }
            b'[' => {
                let end = t[i..].find(']').map_or(b.len(), |e| i + e);
                let spec = &t[i + 1..end];
                if let Some((l, text)) = spec.split_once(':') {
                    let letter = l.as_bytes().first().copied().unwrap_or(0);
                    if d.insn.field(letter).is_some_and(|(v, _)| v != 0) {
                        out.write_str(text)?;
                    }
                } else {
                    out.write_str(&t[i..=end.min(b.len() - 1)])?;
                }
                i = end + 1;
            }
            _ => {
                let next = t[i..].find(['{', '[']).map_or(b.len(), |e| i + e);
                out.write_str(&t[i..next])?;
                i = next;
            }
        }
    }
    Ok(())
}

/// Writes operand `letter` of `d` as `how` says (empty: as its kind says).
fn operand(out: &mut dyn fmt::Write, d: &Disasm<'_>, letter: u8, how: &str) -> fmt::Result {
    let insn = d.insn;
    let Some((v, w)) = insn.field(letter) else {
        return out.write_str("?");
    };
    let next = d.addr.wrapping_add(u32::from(insn.len));
    let kind = field::kind_of(letter).unwrap_or(Kind::Ignored);
    match (kind, how) {
        (_, "neg") => write!(out, "#-{}", Hex(v)),
        (_, "imm") => write!(out, "#{}", Hex(v)),
        (Kind::Cond, _) => match operand::cond_text(v as u8) {
            Some(c) => write!(out, "{c}"),
            None => write!(out, "cond?{}", Hex(v)),
        },
        (Kind::Relop, _) => out.write_str(RELOPS[(v & 3) as usize]),
        (Kind::Unsigned, _) => write!(out, "#{}", Hex(v)),
        (Kind::Signed, _) => write!(out, "#{}", SHex(field::sext(v, w))),
        (Kind::RelSigned | Kind::RelUnsigned | Kind::AbsProgram, _) => match insn.label(next) {
            Some(a) => write!(out, "{}", PAddr(a)),
            None => write!(out, "{}", PAddr(v)),
        },
        // `AMOV D16, TAx` loads the address itself and reads no memory: the manual writes it as a constant
        // (`AMOV #FFFFh, T1`, SPRU374G p. 5-71), not as a `*(#k)` operand
        (Kind::AbsData, _) => write!(out, "#{}", Hex(v)),
        (Kind::Reg, _) => out.write_str(REGS[(v & 15) as usize]),
        (Kind::XReg, _) => out.write_str(XREGS[(v & 15) as usize]),
        (Kind::Acc, _) => write!(out, "AC{}", v & 3),
        (Kind::Temp, _) => write!(out, "T{}", v & 3),
        (Kind::Mem, _) => match d.dual {
            Some(code) => write!(out, "{}", Dual(u32::from(code), d.modes)),
            None => mem_operand(out, d),
        },
        (Kind::DualMem, _) => {
            let q = insn.quals();
            let port = (letter == b'm' && q.has(Qual::PortRead)) || (letter == b'n' && q.has(Qual::PortWrite));
            let mut buf = Buf { b: [0; 160], n: 0 };
            write!(buf, "{}", Dual(v, d.modes))?;
            if port {
                write!(out, "port({})", buf.as_str())
            } else {
                out.write_str(buf.as_str())
            }
        }
        (Kind::CoefMem, _) => out.write_str(CMEM[(v & 3) as usize][usize::from(d.modes.c54cm)]),
        (Kind::Tc, _) => out.write_str(if v & 1 == 0 { "TC1" } else { "TC2" }),
        (Kind::BitSel, _) => out.write_str(if v & 1 == 0 { "CARRY" } else { "TC2" }),
        (Kind::Trn, _) => out.write_str(if v & 1 == 0 { "TRN0" } else { "TRN1" }),
        (Kind::ShiftW, _) => write!(out, "#{}", SHex(field::sext(v, w))),
        (Kind::ShiftCount, _) => write!(out, "#{}", Hex(v)),
        (Kind::Swap, _) => match SWAPS.iter().find(|(c, _)| u32::from(*c) == v) {
            Some((_, text)) => out.write_str(text),
            None => write!(out, "SWAP ?{}", Hex(v)),
        },
        (Kind::Flag | Kind::Ignored, _) => write!(out, "{}", Hex(v)),
    }
}

struct Dual(u32, Modes);

impl fmt::Display for Dual {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        operand::fmt_dual(f, self.0, self.1)
    }
}

struct Mem {
    a: u8,
    ext: u32,
    modes: Modes,
    mmap: bool,
}

impl fmt::Display for Mem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        operand::fmt_mem(f, self.a, self.ext, self.modes, self.mmap)
    }
}

/// Writes the single memory operand of `d`, wrapped in `port()` when a port qualifier applies.
fn mem_operand(out: &mut dyn fmt::Write, d: &Disasm<'_>) -> fmt::Result {
    let (Some(a), Some(k)) = (d.insn.mem_byte(), d.insn.known()) else {
        return out.write_str("?");
    };
    let m = Mem {
        a,
        ext: k.ext,
        modes: d.modes,
        mmap: k.quals.has(Qual::Mmap),
    };
    if k.quals.has(Qual::PortRead) || k.quals.has(Qual::PortWrite) {
        write!(out, "port({m})")
    } else {
        write!(out, "{m}")
    }
}
