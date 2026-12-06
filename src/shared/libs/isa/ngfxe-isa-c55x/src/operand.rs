// SPDX-License-Identifier: MPL-2.0

//! The operand encodings of SPRU374G Table 6-2 (pp. 6-15 to 6-23) as data: registers, conditions, the single, dual
//! and coefficient memory operands and their extensions, the pointer modifications each operand code means
//! ([`Modifier`]: the core's address engine reads them on every indirect operand, so they inline across crates; the
//! translator and the firmware tools' dataflow too), the swap codes \[C\]. The disassembler spells a single operand
//! by its code, not by its modifier: [`Modifier::Index`] is both `*ARn(#K16)` and `*ARn(short(#k))`.

use core::fmt;

/// `FSSS`/`FDDD`: accumulator, temporary or auxiliary register (Table 6-2, p. 6-18).
pub const REGS: [&str; 16] = [
    "AC0", "AC1", "AC2", "AC3", "T0", "T1", "T2", "T3", "AR0", "AR1", "AR2", "AR3", "AR4", "AR5", "AR6", "AR7",
];

/// `XSSS`/`XDDD`: accumulator or extended register (Table 6-2, p. 6-22). Lead3 code reaches none of the `X…` forms
/// (no `XARn` operand on reached paths) \[C\].
pub const XREGS: [&str; 16] = [
    "AC0", "AC1", "AC2", "AC3", "XSP", "XSSP", "XDP", "XCDP", "XAR0", "XAR1", "XAR2", "XAR3", "XAR4", "XAR5", "XAR6",
    "XAR7",
];

/// `cc`: the relational operators (p. 6-16).
pub const RELOPS: [&str; 4] = ["==", "<", ">=", "!="];

/// `mm`: the coefficient operand with C54CM = 0 and C54CM = 1 (p. 6-20).
pub const CMEM: [[&str; 2]; 4] = [
    ["*CDP", "*CDP"],
    ["*CDP+", "*CDP+"],
    ["*CDP-", "*CDP-"],
    ["*(CDP + T0)", "*(CDP + AR0)"],
];

/// The swap codes of `SWAP ( )` (p. 6-19): code, text. Every code not listed is reserved.
pub const SWAPS: &[(u8, &str)] = &[
    (0b00_0000, "SWAP AC0, AC2"),
    (0b00_0001, "SWAP AC1, AC3"),
    (0b00_0100, "SWAP T0, T2"),
    (0b00_0101, "SWAP T1, T3"),
    (0b00_1000, "SWAP AR0, AR2"),
    (0b00_1001, "SWAP AR1, AR3"),
    (0b00_1100, "SWAP AR4, T0"),
    (0b00_1101, "SWAP AR5, T1"),
    (0b00_1110, "SWAP AR6, T2"),
    (0b00_1111, "SWAP AR7, T3"),
    (0b01_0000, "SWAPP AC0, AC2"),
    (0b01_0100, "SWAPP T0, T2"),
    (0b01_1000, "SWAPP AR0, AR2"),
    (0b01_1100, "SWAPP AR4, T0"),
    (0b01_1110, "SWAPP AR6, T2"),
    (0b10_1100, "SWAP4 AR4, T0"),
    (0b11_1000, "SWAP AR0, AR1"),
];

/// The addressing modes that change the operand's spelling: `C54CM` (`T0` reads `AR0`), `ARMS` (the `T1`, `+`, `-`
/// and bit-reverse forms read `*ARn(short(#k))`) and `CPL` (`@dma` is SP-relative). The decoder cannot know them;
/// the disassembler spells operands as the modes given say (default: all 0).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Modes {
    /// `ST1_55.C54CM`.
    pub c54cm: bool,
    /// `ST2_55.ARMS`.
    pub arms: bool,
    /// `ST1_55.CPL`.
    pub cpl: bool,
}

/// The extension bytes a single memory operand `AAAA AAAI` carries after the opcode (Table 6-2 p. 6-15; SPRU374G
/// §3.2.1–§3.2.3): 2 for `*abs16(#k16)`, `port(#k16)`, `*CDP(#K16)`, `*+CDP(#K16)`, `*ARn(#K16)`, `*+ARn(#K16)`; 3 for
/// `*(#k23)`; 0 otherwise.
#[must_use]
pub const fn mem_ext(a: u8) -> u8 {
    if a & 1 == 0 {
        return 0; // @dma
    }
    match a {
        0x11 | 0x51 | 0xD1 | 0xF1 => 2, // *abs16(#k16), port(#k16), *CDP(#K16), *+CDP(#K16)
        0x31 => 3,                      // *(#k23)
        _ => match a & 0x1F {
            0x0D | 0x0F => 2, // PPP0 1101 *ARn(#K16), PPP0 1111 *+ARn(#K16)
            _ => 0,
        },
    }
}

/// What a single memory operand byte addresses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MemMode {
    /// `@dma`: a 7-bit direct offset (DP-relative, or SP-relative with CPL = 1; MMR with `mmap`).
    Direct(u8),
    /// `*abs16(#k16)`: DPH:k16.
    Abs16,
    /// `*(#k23)`: an absolute data word address.
    Abs23,
    /// `port(#k16)`: an absolute I/O address.
    Port16,
    /// `*CDP`, `*CDP+`, `*CDP-`, `*CDP(#K16)`, `*+CDP(#K16)` (index 0..=4).
    Cdp(u8),
    /// AR-indirect: register `n` and the 4-bit modifier code of Table 6-2 (`PPP m mmm1`, `m` the fifth bit).
    Ar {
        /// The auxiliary register.
        n: u8,
        /// Bits 4..1 of the operand byte.
        code: u8,
    },
}

/// Decodes a single memory operand byte.
#[must_use]
pub const fn mem_mode(a: u8) -> MemMode {
    if a & 1 == 0 {
        return MemMode::Direct(a >> 1);
    }
    match a {
        0x11 => MemMode::Abs16,
        0x31 => MemMode::Abs23,
        0x51 => MemMode::Port16,
        0x71 => MemMode::Cdp(0),
        0x91 => MemMode::Cdp(1),
        0xB1 => MemMode::Cdp(2),
        0xD1 => MemMode::Cdp(3),
        0xF1 => MemMode::Cdp(4),
        _ => MemMode::Ar {
            n: a >> 5,
            code: (a >> 1) & 0x0F,
        },
    }
}

/// The single memory operand byte (`PPP m mmm1`) of AR `n` with modifier code `code` (Table 6-2), as a field value
/// for [`crate::encode`]: [`mem_mode`]'s reading inverted for the fixtures that build programs.
#[must_use]
pub const fn ar_indirect(n: u32, code: u32) -> u32 {
    n << 5 | code << 1 | 1
}

/// The single memory operand byte of the direct operand `@dma` (`dma` its 7-bit offset), as a field value for
/// [`crate::encode`].
#[must_use]
pub const fn direct(dma: u32) -> u32 {
    dma << 1
}

/// A dual operand field `XXX MMM` (or `YYY MMM`): AR `n`, modifier `mmm` (Table 6-2), as a field value for
/// [`crate::encode`].
#[must_use]
pub const fn dual_indirect(n: u32, mmm: u32) -> u32 {
    n << 3 | mmm
}

/// A pointer an indirect operand uses and modifies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Ptr {
    /// Auxiliary register `n`, 0–7.
    Ar(u8),
    /// The coefficient data pointer.
    Cdp,
}

/// How an indirect operand forms its offset and moves its pointer (SPRU371F Tables 6-4, 6-5, 6-7, 6-9, 6-10) \[C\].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Modifier {
    /// `*ARn`, `*CDP`: not modified.
    None,
    /// `*ARn+`, `*CDP+`: incremented by the size after the address.
    PostInc,
    /// `*ARn-`, `*CDP-`: decremented by the size after the address.
    PostDec,
    /// `*(ARn + T0)`, `*(CDP + T0)` (AR0 for T0 when C54CM = 1): T0 added after the address.
    PostAddT0,
    /// `*(ARn - T0)`: T0 subtracted after the address.
    PostSubT0,
    /// `*(ARn + T1)`: T1 added after the address.
    PostAddT1,
    /// `*(ARn - T1)`: T1 subtracted after the address.
    PostSubT1,
    /// `*(ARn + T0B)`: T0 added after the address with reverse carry propagation.
    PostAddT0B,
    /// `*(ARn - T0B)`: T0 subtracted after the address with reverse carry propagation.
    PostSubT0B,
    /// `*ARn(T0)`: not modified, T0 the offset.
    IndexT0,
    /// `*ARn(T1)`: not modified, T1 the offset.
    IndexT1,
    /// `*ARn(#K16)`, `*CDP(#K16)`, `*ARn(short(#k3))`: not modified, the constant the offset.
    Index(u16),
    /// `*+ARn`: incremented by the size before the address.
    PreInc,
    /// `*-ARn`: decremented by the size before the address.
    PreDec,
    /// `*+ARn(#K16)`, `*+CDP(#K16)`: the constant added before the address.
    PreAdd(u16),
}

/// The modifier of AR operand code `code` (bits 4–1 of `PPP m mmm1`, Table 6-2) under ARMS, `k16` the operand's
/// extension \[C\]; `None` for code `1000`, which the special group (`PPP1 0001`) takes. ARMS changes the codes
/// `1001`–`1111` only, to `*ARn(short(#1..7))`.
#[must_use]
#[inline]
pub const fn ar_modifier(code: u8, arms: bool, k16: u16) -> Option<Modifier> {
    Some(match code & 15 {
        0b0000 => Modifier::None,
        0b0001 => Modifier::PostInc,
        0b0010 => Modifier::PostDec,
        0b0011 => Modifier::PostAddT0,
        0b0100 => Modifier::PostSubT0,
        0b0101 => Modifier::IndexT0,
        0b0110 => Modifier::Index(k16),
        0b0111 => Modifier::PreAdd(k16),
        c @ 9..=15 if arms => Modifier::Index((c - 8) as u16),
        0b1001 => Modifier::PostAddT1,
        0b1010 => Modifier::PostSubT1,
        0b1011 => Modifier::IndexT1,
        0b1100 => Modifier::PreInc,
        0b1101 => Modifier::PreDec,
        0b1110 => Modifier::PostAddT0B,
        0b1111 => Modifier::PostSubT0B,
        _ => return None,
    })
}

/// The modifier of a dual operand's `MMM` field (Table 6-2; ARMS does not change them, SPRU371F §6.4.2) \[C\].
#[must_use]
#[inline]
pub const fn dual_modifier(field: u32) -> Modifier {
    match field & 7 {
        0 => Modifier::None,
        1 => Modifier::PostInc,
        2 => Modifier::PostDec,
        3 => Modifier::PostAddT0,
        4 => Modifier::PostAddT1,
        5 => Modifier::PostSubT0,
        6 => Modifier::PostSubT1,
        _ => Modifier::IndexT0,
    }
}

/// The modifier of a coefficient operand's `mm` field (`*CDP`, `*CDP+`, `*CDP-`, `*(CDP + T0/AR0)`) \[C\].
#[must_use]
#[inline]
pub const fn cmem_modifier(field: u32) -> Modifier {
    match field & 3 {
        0 => Modifier::None,
        1 => Modifier::PostInc,
        2 => Modifier::PostDec,
        _ => Modifier::PostAddT0,
    }
}

/// The modifier of a single CDP operand, [`MemMode::Cdp`]'s index `i` (`*CDP`, `*CDP+`, `*CDP-`, `*CDP(#K16)`,
/// `*+CDP(#K16)`), `k16` the operand's extension \[C\].
#[must_use]
#[inline]
pub const fn cdp_modifier(i: u8, k16: u16) -> Modifier {
    match i {
        0 => Modifier::None,
        1 => Modifier::PostInc,
        2 => Modifier::PostDec,
        3 => Modifier::Index(k16),
        _ => Modifier::PreAdd(k16),
    }
}

/// A 16-bit constant in TI's hex style: `0FFFFh`, `2D00h`, and plain digits below ten.
pub(crate) struct Hex(pub u32);

impl fmt::Display for Hex {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0 < 10 {
            return write!(f, "{}", self.0);
        }
        let mut buf = [0u8; 12];
        let mut n = 0;
        let mut v = self.0;
        while v > 0 {
            let d = (v & 0xF) as u8;
            buf[n] = if d < 10 { b'0' + d } else { b'A' + d - 10 };
            n += 1;
            v >>= 4;
        }
        if buf[n - 1] >= b'A' {
            f.write_str("0")?;
        }
        while n > 0 {
            n -= 1;
            write!(f, "{}", buf[n] as char)?;
        }
        f.write_str("h")
    }
}

/// A signed constant: `-12h`, `7`.
pub(crate) struct SHex(pub i32);

impl fmt::Display for SHex {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0 < 0 {
            write!(f, "-{}", Hex(self.0.unsigned_abs()))
        } else {
            write!(f, "{}", Hex(self.0 as u32))
        }
    }
}

/// A program address: six hex digits and `h` (`082FE86h`).
pub(crate) struct PAddr(pub u32);

impl fmt::Display for PAddr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "0{:06X}h", self.0 & 0x00FF_FFFF)
    }
}

/// Writes the condition `c` (seven bits, Table 6-2 pp. 6-16/6-17); `None` for a reserved code.
#[must_use]
pub fn cond_text(c: u8) -> Option<CondText> {
    let c = c & 0x7F;
    let group = c >> 4;
    let low = c & 0x0F;
    Some(match group {
        0..=5 => CondText::Reg {
            reg: REGS[low as usize],
            rel: ["== #0", "!= #0", "< #0", "<= #0", "> #0", ">= #0"][group as usize],
        },
        6 => match low {
            0..=3 => CondText::Overflow { acc: low, not: false },
            4 => CondText::Text("TC1"),
            5 => CondText::Text("TC2"),
            6 => CondText::Text("CARRY"),
            8 => CondText::Text("TC1 & TC2"),
            9 => CondText::Text("TC1 & !TC2"),
            10 => CondText::Text("!TC1 & TC2"),
            11 => CondText::Text("!TC1 & !TC2"),
            _ => return None,
        },
        _ => match low {
            0..=3 => CondText::Overflow { acc: low, not: true },
            4 => CondText::Text("!TC1"),
            5 => CondText::Text("!TC2"),
            6 => CondText::Text("!CARRY"),
            8 => CondText::Text("TC1 | TC2"),
            9 => CondText::Text("TC1 | !TC2"),
            10 => CondText::Text("!TC1 | TC2"),
            11 => CondText::Text("!TC1 | !TC2"),
            12 => CondText::Text("TC1 ^ TC2"),
            13 => CondText::Text("TC1 ^ !TC2"),
            14 => CondText::Text("!TC1 ^ TC2"),
            15 => CondText::Text("!TC1 ^ !TC2"),
            _ => return None,
        },
    })
}

/// A condition's text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CondText {
    /// `src RELOP #0`.
    Reg {
        /// The register.
        reg: &'static str,
        /// The comparison with 0.
        rel: &'static str,
    },
    /// `overflow(ACx)` or `!overflow(ACx)`.
    Overflow {
        /// The accumulator.
        acc: u8,
        /// Negated.
        not: bool,
    },
    /// A status-bit condition.
    Text(&'static str),
}

impl fmt::Display for CondText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            CondText::Reg { reg, rel } => write!(f, "{reg} {rel}"),
            CondText::Overflow { acc, not } => {
                write!(f, "{}overflow(AC{acc})", if not { "!" } else { "" })
            }
            CondText::Text(t) => f.write_str(t),
        }
    }
}

/// Writes the dual-AR operand `v` (six bits `XXX MMM`, p. 6-20/6-21).
pub(crate) fn fmt_dual(f: &mut fmt::Formatter<'_>, v: u32, m: Modes) -> fmt::Result {
    let n = (v >> 3) & 7;
    let t0 = if m.c54cm { "AR0" } else { "T0" };
    match v & 7 {
        0 => write!(f, "*AR{n}"),
        1 => write!(f, "*AR{n}+"),
        2 => write!(f, "*AR{n}-"),
        3 => write!(f, "*(AR{n} + {t0})"),
        4 => write!(f, "*(AR{n} + T1)"),
        5 => write!(f, "*(AR{n} - {t0})"),
        6 => write!(f, "*(AR{n} - T1)"),
        _ => write!(f, "*AR{n}({t0})"),
    }
}

/// Writes the single memory operand byte `a` with its extension value `ext` (Table 6-2 pp. 6-15/6-16).
pub(crate) fn fmt_mem(f: &mut fmt::Formatter<'_>, a: u8, ext: u32, m: Modes, mmap: bool) -> fmt::Result {
    let t0 = if m.c54cm { "AR0" } else { "T0" };
    match mem_mode(a) {
        MemMode::Direct(d) => {
            if mmap {
                match crate::mmr::name(d) {
                    Some(name) => write!(f, "mmap(@{name})"),
                    None => write!(f, "mmap(@{})", Hex(u32::from(d))),
                }
            } else if m.cpl {
                write!(f, "*SP(#{})", Hex(u32::from(d)))
            } else {
                write!(f, "@{}", Hex(u32::from(d)))
            }
        }
        MemMode::Abs16 => write!(f, "*abs16(#{})", Hex(ext & 0xFFFF)),
        MemMode::Abs23 => write!(f, "*(#{})", Hex(ext & 0x007F_FFFF)),
        MemMode::Port16 => write!(f, "port(#{})", Hex(ext & 0xFFFF)),
        MemMode::Cdp(i) => match i {
            0 => f.write_str("*CDP"),
            1 => f.write_str("*CDP+"),
            2 => f.write_str("*CDP-"),
            3 => write!(f, "*CDP(#{})", SHex(i32::from(ext as u16 as i16))),
            _ => write!(f, "*+CDP(#{})", SHex(i32::from(ext as u16 as i16))),
        },
        MemMode::Ar { n, code } => {
            let k = SHex(i32::from(ext as u16 as i16));
            match (code, m.arms) {
                (0b0000, _) => write!(f, "*AR{n}"),
                (0b0001, _) => write!(f, "*AR{n}+"),
                (0b0010, _) => write!(f, "*AR{n}-"),
                (0b0011, _) => write!(f, "*(AR{n} + {t0})"),
                (0b0100, _) => write!(f, "*(AR{n} - {t0})"),
                (0b0101, _) => write!(f, "*AR{n}({t0})"),
                (0b0110, _) => write!(f, "*AR{n}(#{k})"),
                (0b0111, _) => write!(f, "*+AR{n}(#{k})"),
                (_, true) => write!(f, "*AR{n}(short(#{}))", code - 8),
                (0b1001, false) => write!(f, "*(AR{n} + T1)"),
                (0b1010, false) => write!(f, "*(AR{n} - T1)"),
                (0b1011, false) => write!(f, "*AR{n}(T1)"),
                (0b1100, false) => write!(f, "*+AR{n}"),
                (0b1101, false) => write!(f, "*-AR{n}"),
                (0b1110, false) => write!(f, "*(AR{n} + T0B)"),
                (0b1111, false) => write!(f, "*(AR{n} - T0B)"),
                // PPP1 0001 is the special group, decoded above; 1000 cannot reach here
                _ => write!(f, "*AR{n}(?)"),
            }
        }
    }
}
