// SPDX-License-Identifier: MPL-2.0

//! The addressing modes: the `AAAA AAAI` byte (SPRU375G Table 6-2 pp. 6-16..6-17), the dual `XXX MMM` / `YYY MMM`
//! fields (p. 6-21..6-22), the coefficient `mm` field (p. 6-21), and the address generation of SPRU375G chapter 3
//! and SPRU371F chapter 6, in both page models.
//!
//! Choices and readings:
//!
//! - Table 6-2 prints `*(ARn + T0)`, `*(ARn - T0)` and `*ARn(T0)` for both values of C54CM (p. 6-16); chapter 3's
//!   Tables 3-5..3-7 and Table 6-2's own `MMM` field give `AR0` when C54CM = 1, which is followed [C, erratum E3];
//!   the bit-reverse forms take `AR0B` likewise (Table 3-5 p. 3-10).
//! - Circular addressing (SPRU371F §6.11, US 6,658,578 §5.10.2): the index is the pointer's N low bits, N the
//!   smallest with 2^N > BK; a step wraps it by +/-BK inside `[0, BK)`; the pointer keeps its high bits; the address
//!   is the page and `BSA + pointer`. An offset (`*ARn(T0)`, `*ARn(#K16)`, `*ARn(short(#k3))`) wraps the same way
//!   ("both pointer modification and address generation are ... circular", SPRU375G p. 3-7) [S for the offsets].
//!   The contract the manual states — BK != 0, an index inside the buffer whenever the pointer is used, an offset or
//!   a programmed amount (a constant, T0, AR0, T1) of at most BK - 1 in absolute value, a BSA addition that stays
//!   below 10000h — stops as `Unspecified` when broken (SPRU371F §6.11.2). The +/-1 or +/-2 of an increment or a
//!   decrement is no programmed amount (the text names offsets and "a programmed amount (supplied by a constant or
//!   by T0, AR0, or T1)"): one of at most BK is defined by the one wrap \[C\]. With BK = 0 the pointer moves as a linear
//!   one, held to nothing (the delta register's `R2-CIRC-ZERO` \[D\], adopted), under `Rev2` only.
//! - Under `Lead3Mdp` the index may be anywhere (the delta register's `L3-CIRC-INDEX` \[D\], adopted): an operand that
//!   leaves its pointer alone reads `BSA + pointer` whatever BK holds, 0 included; one that moves or offsets it adds
//!   its step to the index and corrects once by BK, as US 6,363,470's Table 2 writes it \[R\]. What a move still needs:
//!   BK != 0 and an amount of at most BK, a programmed one too (`L3-CIRC-STEP` \[D\], adopted: the whole buffer brings
//!   the index back to where it was); the sum past FFFFh stops as before.
//! - Bit-reverse modes on a circular pointer: the address is `BSA + ARn` and ARn is not modified (p. 3-10) \[C\];
//!   under `Lead3Mdp` ARn moves with reverse carry as a linear pointer does and is held to no buffer -- BK and the
//!   index rules do not apply, a sum past FFFFh still stops (the delta register's `L3-REV-CIRC` \[D\]).
//! - Pointer arithmetic is modulo 64K (p. 3-7) \[C\].
//! - `Lead3Mdp` pages (US 6,658,578 Tables 26-28, 38, 54 \[R\]): AR0-AR5 through MDP05, AR6-AR7 through MDP67, CDP,
//!   DP-direct and `*abs16(#k16)` through MDP; stack accesses (and SP-direct, \[S\]) in page 0.

use crate::fault::Fault;
use crate::model::config::Config;
use crate::model::regs::Reg;
use crate::model::status::{self, Flag};
use crate::shared::{MachineState, PageModel};

/// The index register of an offset or step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Idx {
    /// T0 (AR0 when C54CM = 1).
    T0,
    /// T1.
    T1,
}

/// An AR indirect modifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArMod {
    /// `*ARn`.
    Plain,
    /// `*ARn+`.
    PostInc,
    /// `*ARn-`.
    PostDec,
    /// `*(ARn + T0/AR0/T1)`.
    PostAdd(Idx),
    /// `*(ARn - T0/AR0/T1)`.
    PostSub(Idx),
    /// `*ARn(T0/AR0/T1)`.
    Index(Idx),
    /// `*ARn(#K16)`.
    IndexK16,
    /// `*+ARn(#K16)`.
    PreAddK16,
    /// `*+ARn`.
    PreInc,
    /// `*-ARn`.
    PreDec,
    /// `*(ARn + T0B/AR0B)`.
    PostAddRev,
    /// `*(ARn - T0B/AR0B)`.
    PostSubRev,
    /// `*ARn(short(#k3))`, k3 = 1..7.
    Short(u8),
}

/// A CDP modifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CdpMod {
    /// `*CDP`.
    Plain,
    /// `*CDP+`.
    PostInc,
    /// `*CDP-`.
    PostDec,
    /// `*CDP(#K16)`.
    IndexK16,
    /// `*+CDP(#K16)`.
    PreAddK16,
    /// `*(CDP + T0/AR0)` (Cmem only).
    PostAddT0,
}

/// A decoded addressing mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// `@dma`: the 7-bit offset.
    Dma(u8),
    /// `*abs16(#k16)`.
    Abs16,
    /// `*(#k23)`.
    Abs23,
    /// `*port(#k16)`.
    Port,
    /// CDP indirect.
    Cdp(CdpMod),
    /// AR indirect: the register and the modifier.
    Ar(u8, ArMod),
}

/// Decodes an addressing byte (Table 6-2 pp. 6-16..6-17) under the current ARMS.
#[must_use]
pub fn decode_smem(a: u8, arms: bool) -> Mode {
    if a & 1 == 0 {
        return Mode::Dma(a >> 1);
    }
    let ppp = a >> 5;
    let b4 = (a >> 4) & 1;
    let mmm = (a >> 1) & 7;
    if b4 == 0 {
        let m = match mmm {
            0 => ArMod::Plain,
            1 => ArMod::PostInc,
            2 => ArMod::PostDec,
            3 => ArMod::PostAdd(Idx::T0),
            4 => ArMod::PostSub(Idx::T0),
            5 => ArMod::Index(Idx::T0),
            6 => ArMod::IndexK16,
            _ => ArMod::PreAddK16,
        };
        return Mode::Ar(ppp, m);
    }
    if mmm == 0 {
        return match ppp {
            0 => Mode::Abs16,
            1 => Mode::Abs23,
            2 => Mode::Port,
            3 => Mode::Cdp(CdpMod::Plain),
            4 => Mode::Cdp(CdpMod::PostInc),
            5 => Mode::Cdp(CdpMod::PostDec),
            6 => Mode::Cdp(CdpMod::IndexK16),
            _ => Mode::Cdp(CdpMod::PreAddK16),
        };
    }
    if arms {
        return Mode::Ar(ppp, ArMod::Short(mmm));
    }
    let m = match mmm {
        1 => ArMod::PostAdd(Idx::T1),
        2 => ArMod::PostSub(Idx::T1),
        3 => ArMod::Index(Idx::T1),
        4 => ArMod::PreInc,
        5 => ArMod::PreDec,
        6 => ArMod::PostAddRev,
        _ => ArMod::PostSubRev,
    };
    Mode::Ar(ppp, m)
}

/// Decodes a dual-access modifier `MMM` (Table 6-2 pp. 6-21..6-22).
#[must_use]
pub fn decode_dual(mmm: u8) -> ArMod {
    match mmm & 7 {
        0 => ArMod::Plain,
        1 => ArMod::PostInc,
        2 => ArMod::PostDec,
        3 => ArMod::PostAdd(Idx::T0),
        4 => ArMod::PostAdd(Idx::T1),
        5 => ArMod::PostSub(Idx::T0),
        6 => ArMod::PostSub(Idx::T1),
        _ => ArMod::Index(Idx::T0),
    }
}

/// Decodes a coefficient modifier `mm` (Table 6-2 p. 6-21).
#[must_use]
pub fn decode_cmem(mm: u8) -> CdpMod {
    match mm & 3 {
        0 => CdpMod::Plain,
        1 => CdpMod::PostInc,
        2 => CdpMod::PostDec,
        _ => CdpMod::PostAddT0,
    }
}

/// The access an operand makes: its size decides the step of `+`/`-` modifiers (SPRU375G Tables 3-5..3-8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// A 16-bit word.
    Word,
    /// A 32-bit long word.
    Long,
    /// One register bit.
    Bit,
    /// Two register bits.
    BitPair,
    /// The address only (`mar`), with the word step.
    Addr,
}

impl Access {
    fn step(self) -> i32 {
        match self {
            Access::Long | Access::BitPair => 2,
            _ => 1,
        }
    }

    fn is_bit(self) -> bool {
        matches!(self, Access::Bit | Access::BitPair)
    }
}

/// The instruction qualifiers that change addressing (SPRU375G pp. 5-87, 5-175, 5-213, 5-328).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Qual {
    /// `mmap()`: DP-direct accesses go to the MMRs.
    pub mmap: bool,
    /// `readport()` / `writeport()`: the operand is in I/O space (Smem; Xmem under `readport()`, Ymem under
    /// `writeport()`, SPRU375G p. 5-328).
    pub port: bool,
    /// The port qualifier is `writeport()` (only writes may reach I/O) rather than `readport()` (only reads).
    pub port_write: bool,
    /// `linear()`.
    pub linear: bool,
    /// `circular()`.
    pub circular: bool,
}

/// Where an operand points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// A 23-bit data word address.
    Data(u32),
    /// A 16-bit I/O address.
    Io(u16),
    /// A register bit number.
    Bit(u16),
}

/// A resolved operand: its target, the pointer modification it makes (applied in the address phase), and for
/// `if (ARn_mod != #0)` the value compared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Resolved {
    /// The target.
    pub target: Target,
    /// The pointer written by the modifier and its new value.
    pub ptr: Option<(Reg, u16)>,
    /// The pointer's value as `if (ARn_mod != #0) goto` compares it: premodified or not modified.
    pub compared: Option<u16>,
}

/// Why an operand cannot resolve: behaviour the sources leave undefined (a stop).
pub type Undef = &'static str;

/// The mode bits and registers address generation reads.
struct Ctx<'a> {
    st: &'a MachineState,
    cfg: &'a Config,
}

impl Ctx<'_> {
    fn flag(&self, f: Flag) -> bool {
        status::flag(self.cfg.model, self.st, f)
    }

    fn c54cm(&self) -> bool {
        self.flag(Flag::C54cm)
    }

    fn idx(&self, i: Idx) -> u16 {
        match i {
            Idx::T0 if self.c54cm() => self.st.ar[0],
            Idx::T0 => self.st.t[0],
            Idx::T1 => self.st.t[1],
        }
    }

    /// The circular buffer of pointer `n` (0..=7 an AR, 8 CDP): (BK, BSA).
    fn buffer(&self, n: u8) -> (u16, u16) {
        if n == 8 {
            return (self.st.bk[2], self.st.bsa[4]);
        }
        // BK03 serves every AR when C54CM = 1 (SPRU371F Table 2-2 note, §6.11.3)
        // The mutation tests' C54cmBk (the `faults` feature only): AR4-AR7 keep BK47 under C54CM
        let bk = if n < 4 || (self.c54cm() && !self.cfg.fault(Fault::C54cmBk)) {
            self.st.bk[0]
        } else {
            self.st.bk[1]
        };
        (bk, self.st.bsa[usize::from(n / 2)])
    }

    /// The 7-bit main data page of pointer `n` (0..=7 an AR, 8 CDP).
    fn page(&self, n: u8) -> u32 {
        u32::from(
            match (self.cfg.model, n) {
                (PageModel::Rev2, 8) => self.st.cdph,
                (PageModel::Rev2, _) => self.st.arh[usize::from(n)],
                (PageModel::Lead3Mdp, 8) => self.st.dph,
                // The mutation tests' PageChoice (the `faults` feature only): AR5 through MDP67
                (PageModel::Lead3Mdp, 5) if self.cfg.fault(Fault::PageChoice) => self.st.mdp67,
                (PageModel::Lead3Mdp, 0..=5) => self.st.mdp05,
                (PageModel::Lead3Mdp, _) => self.st.mdp67,
            } & 0x7F,
        )
    }
}

/// Circular pointer arithmetic: `p` stepped by `step` inside a buffer of `bk` words (see the module notes); a
/// `programmed` step (an offset, a constant, T0, AR0, T1) of at most BK - 1 under `Rev2`, any other of at most BK.
///
/// # Errors
/// When the manuals' contract is broken (under `Lead3Mdp` BK = 0, which is linear under `Rev2`; a step past its limit;
/// under `Rev2` an index outside the buffer).
pub fn circ(model: PageModel, p: u16, step: i32, bk: u16, programmed: bool) -> Result<u16, Undef> {
    circ_at(model, p, step, bk, programmed, false)
}

/// [`circ`], the index wrapping only once it passes BK when `late` (the mutation tests' CircWrap, the `faults` feature
/// only).
fn circ_at(model: PageModel, p: u16, step: i32, bk: u16, programmed: bool, late: bool) -> Result<u16, Undef> {
    if bk == 0 {
        // the delta register's R2-CIRC-ZERO [D]: Table 2's one correction by BK is by nothing
        return match model {
            PageModel::Rev2 => Ok(p.wrapping_add(step as u16)),
            PageModel::Lead3Mdp => Err("circular addressing with a zero buffer size"),
        };
    }
    let n = 16 - bk.leading_zeros();
    let mask: u32 = (1u32 << n) - 1;
    let idx = u32::from(p) & mask;
    if model == PageModel::Rev2 && idx >= u32::from(bk) {
        return Err("a circular pointer outside its buffer");
    }
    let short = programmed && model == PageModel::Rev2;
    let limit = u32::from(bk) - u32::from(short);
    if step.unsigned_abs() > limit {
        return Err("a circular step larger than the buffer");
    }
    // US 6,363,470's Table 2: BK off once a step up reaches it, on once a step down passes 0 (a step down that stays
    // at or above BK, which only an index outside the buffer can make, is left)
    let mut ni = idx as i32 + step;
    if step >= 0 && ni >= i32::from(bk) + i32::from(late) {
        ni -= i32::from(bk);
    } else if ni < 0 {
        ni += i32::from(bk);
    }
    Ok(((u32::from(p) & !mask & 0xFFFF) | ni as u32) as u16)
}

/// Resolves an addressing mode for one operand.
///
/// `ext` is the addressing extension (k16, K16 or k23) when the mode carries one. `q` holds the instruction's
/// qualifiers (`mmap()`, `readport()`/`writeport()`, `linear()`, `circular()`): a pointer is circular when `circular()`
/// or its ARnLC/CDPLC bit says so and `linear()` does not. The stack page rule (`Lead3Mdp`: page 0) applies to
/// SP-direct.
///
/// # Errors
/// An undefined case (the message says which).
pub fn resolve(
    st: &MachineState,
    cfg: &Config,
    mode: Mode,
    ext: u32,
    access: Access,
    q: Qual,
) -> Result<Resolved, Undef> {
    let c = Ctx { st, cfg };
    let model = cfg.model;
    let bit = access.is_bit();
    // A Baddr names a bit in a register (SPRU371F §6.8). Neither the MMR page nor an I/O port
    // supplies that bit, even when the address uses the same encoding as a memory operand.
    if bit && (q.port || q.mmap) {
        return Err("a port or mmap qualifier on a register bit");
    }
    let none = |target| Resolved {
        target,
        ptr: None,
        compared: None,
    };
    if q.mmap && !matches!(mode, Mode::Dma(_)) {
        // mmap "can be paralleled with any instruction making a Smem or Lmem direct memory access (dma)" and "forces
        // the dma access to be relative to the memory-mapped register (MMR) data page" (SPRU375G p. 5-213): what it
        // does to an indirect, absolute or port(#k16) operand no source gives [U]
        return Err("mmap() on an operand other than a direct one");
    }
    match mode {
        Mode::Dma(off) => {
            let off = u16::from(off);
            if bit {
                // register-bit direct: the offset is the bit number (SPRU375G §3.3.3)
                return Ok(none(Target::Bit(off)));
            }
            if q.port {
                // PDP direct: PDP(8-0):Poffset (SPRU371F §6.9.2)
                return Ok(none(Target::Io((st.pdp & 0x1FF) << 7 | off)));
            }
            if q.mmap {
                // mmap acts as DPH = 0, CPL = 0, DP = 0 (SPRU371F §6.6.2) and reaches the MMRs, 0h-5Fh: "The
                // scratch-pad memory that is mapped between addresses 60h and 7Fh of each main data pages of 64K words
                // cannot be accessed through this mechanism" (SPRU375G p. 5-213), and what such an access does no
                // source gives [U]
                if off >= 0x60 {
                    return Err("mmap() of a word past the MMRs (60h-7Fh), which it does not reach");
                }
                return Ok(none(Target::Data(u32::from(off))));
            }
            if c.flag(Flag::Cpl) {
                let page = match model {
                    PageModel::Rev2 => u32::from(st.sph & 0x7F),
                    PageModel::Lead3Mdp => 0,
                };
                return Ok(none(Target::Data(page << 16 | u32::from(st.sp.wrapping_add(off)))));
            }
            let page = u32::from(st.dph & 0x7F);
            Ok(none(Target::Data(page << 16 | u32::from(st.dp.wrapping_add(off)))))
        }
        Mode::Abs16 => {
            if bit {
                return Err("a register-bit access through an absolute address");
            }
            if q.port {
                return Err("an I/O qualifier on *abs16(#k16)");
            }
            Ok(none(Target::Data(u32::from(st.dph & 0x7F) << 16 | (ext & 0xFFFF))))
        }
        Mode::Abs23 => {
            if bit {
                return Err("a register-bit access through an absolute address");
            }
            if q.port {
                return Err("an I/O qualifier on *(#k23)");
            }
            Ok(none(Target::Data(ext & 0x7F_FFFF)))
        }
        Mode::Port => {
            if bit {
                return Err("a register-bit access through *port(#k16)");
            }
            Ok(none(Target::Io((ext & 0xFFFF) as u16)))
        }
        Mode::Cdp(m) => {
            let circular = !q.linear && (q.circular || c.flag(Flag::Cdplc));
            let fixed = matches!(m, CdpMod::PostInc | CdpMod::PostDec);
            let (step, pre, index): (i32, bool, Option<i32>) = match m {
                CdpMod::Plain => (0, false, None),
                CdpMod::PostInc => (access.step(), false, None),
                CdpMod::PostDec => (-access.step(), false, None),
                CdpMod::IndexK16 => (0, false, Some(i32::from(ext as u16 as i16))),
                CdpMod::PreAddK16 => (i32::from(ext as u16 as i16), true, None),
                CdpMod::PostAddT0 => (i32::from(c.idx(Idx::T0) as i16), false, None),
            };
            if q.port && matches!(m, CdpMod::IndexK16 | CdpMod::PreAddK16) {
                return Err("an I/O qualifier on a K16 CDP mode");
            }
            let modifies = !matches!(m, CdpMod::Plain | CdpMod::IndexK16);
            generate(
                &c,
                8,
                st.cdp,
                Reg::Cdp,
                (step, fixed),
                pre,
                index,
                circular,
                None,
                access,
                q,
                modifies,
            )
        }
        Mode::Ar(n, m) => {
            let n = n & 7;
            let circular = !q.linear && (q.circular || c.flag(Flag::Arlc(n)));
            let p = st.ar[usize::from(n)];
            // The mutation tests' LongStep (the `faults` feature only): a long word's step of 1
            let s = if access == Access::Long && c.cfg.fault(Fault::LongStep) {
                1
            } else {
                access.step()
            };
            let t = |i: Idx| i32::from(c.idx(i) as i16);
            // the bit-reverse modes add the raw T0/AR0 pattern with reverse carry (p. 3-10)
            let raw = c.idx(Idx::T0);
            let fixed = matches!(m, ArMod::PostInc | ArMod::PostDec | ArMod::PreInc | ArMod::PreDec);
            let (step, pre, index, rev): (i32, bool, Option<i32>, Option<(u16, bool)>) = match m {
                ArMod::Plain => (0, false, None, None),
                ArMod::PostInc => (s, false, None, None),
                ArMod::PostDec => (-s, false, None, None),
                ArMod::PostAdd(i) => (t(i), false, None, None),
                ArMod::PostSub(i) => (-t(i), false, None, None),
                ArMod::Index(i) => (0, false, Some(t(i)), None),
                ArMod::IndexK16 => (0, false, Some(i32::from(ext as u16 as i16)), None),
                ArMod::PreAddK16 => (i32::from(ext as u16 as i16), true, None, None),
                ArMod::PreInc => (s, true, None, None),
                ArMod::PreDec => (-s, true, None, None),
                ArMod::PostAddRev => (0, false, None, Some((raw, false))),
                ArMod::PostSubRev => (0, false, None, Some((raw, true))),
                ArMod::Short(k) => (0, false, Some(i32::from(k)), None),
            };
            if q.port && matches!(m, ArMod::IndexK16 | ArMod::PreAddK16) {
                return Err("an I/O qualifier on a K16 AR mode");
            }
            let modifies = !matches!(m, ArMod::Plain | ArMod::Index(_) | ArMod::IndexK16 | ArMod::Short(_));
            generate(
                &c,
                n,
                p,
                Reg::Ar(n),
                (step, fixed),
                pre,
                index,
                circular,
                rev,
                access,
                q,
                modifies,
            )
        }
    }
}

/// The address generation shared by AR and CDP (pointer `n`: 0..=7 or 8 for CDP); `step` with whether it is an
/// increment's or a decrement's fixed one. A modifying mode writes its pointer whatever its step: `*(AR1 + T0)` with
/// T0 = 0 writes AR1 unchanged -- a modification all the same, as SPRU371F §6.4.2's note counts them ("You can use the
/// same ARn for both operands only if one of the operands does not modify ARn") and SPRU375G §2.2's pair rule does
/// ("conflicting address mode modifications (for example, *AR2+ versus *AR2-)", p. 2-3) \[C\]: `*AR1+, *(AR1 + T1)`
/// with T1 = 0 stops.
#[allow(clippy::too_many_arguments)] // one call per pointer kind; the arguments are the table's columns
fn generate(
    c: &Ctx<'_>,
    n: u8,
    p: u16,
    reg: Reg,
    (step, fixed): (i32, bool),
    pre: bool,
    index: Option<i32>,
    circular: bool,
    rev: Option<(u16, bool)>,
    access: Access,
    q: Qual,
    modifies: bool,
) -> Result<Resolved, Undef> {
    let (bk, bsa) = c.buffer(n);
    let late = c.cfg.fault(Fault::CircWrap);
    let mv = |v: u16, d: i32, programmed: bool| -> Result<u16, Undef> {
        if circular {
            circ_at(c.cfg.model, v, d, bk, programmed, late)
        } else {
            Ok(v.wrapping_add(d as u16))
        }
    };
    // revision 2 holds a circular pointer inside its buffer whatever the operand does with it (SPRU371F §6.11.2 step
    // 5); the Lead3 holds none: an unmoved one is BSA + pointer, a moved one Table 2's (the delta register's
    // L3-CIRC-INDEX [D]), and a bit-reverse operand moves its pointer with reverse carry as a linear one, BK not read
    // (L3-REV-CIRC [D]: the firmware's FFT copies its output in bit-reversed order through a circular AR2, its index
    // running to 254 with BK03 = 24 at the boot's call)
    let held = circular && c.cfg.model == PageModel::Rev2;
    if held {
        circ(c.cfg.model, p, 0, bk, false)?;
    }
    let (offset, newp): (u16, Option<u16>) = if let Some((amount, sub)) = rev {
        if held {
            // bit-reverse on a circular pointer: BSA + ARn, ARn unmodified (SPRU375G p. 3-10) -- revision 2's rule
            (p, None)
        } else {
            // The mutation tests' BitRevWidth (the `faults` feature only): the reverse carry over bits 15-1, bit 0 kept
            let r = if c.cfg.fault(Fault::BitRevWidth) {
                (p & 1) | (crate::model::alu::bitrev_add(p & !1, amount & !1, sub) & !1)
            } else {
                crate::model::alu::bitrev_add(p, amount, sub)
            };
            (p, Some(r))
        }
    } else if let Some(i) = index {
        (mv(p, i, true)?, None)
    } else if step == 0 && !modifies {
        (p, None)
    } else if pre {
        let np = mv(p, step, !fixed)?;
        (np, Some(np))
    } else {
        (p, Some(mv(p, step, !fixed)?))
    };
    let compared = if pre { newp.unwrap_or(p) } else { p };
    let offset = if circular {
        // The mutation tests' CircBsa (the `faults` feature only): the buffer start not added
        let bsa = if c.cfg.fault(Fault::CircBsa) { 0 } else { bsa };
        let sum = u32::from(bsa) + u32::from(offset);
        if sum > 0xFFFF {
            return Err("a circular buffer address past FFFFh");
        }
        sum as u16
    } else {
        offset
    };
    let target = if access.is_bit() {
        Target::Bit(offset)
    } else if q.port {
        Target::Io(offset)
    } else {
        Target::Data(c.page(n) << 16 | u32::from(offset))
    };
    Ok(Resolved {
        target,
        ptr: newp.map(|v| (reg, v)),
        compared: Some(compared),
    })
}

/// The long-word partner of `a` (SPRU371F §3.3.2: complement the address's LSB).
#[must_use]
pub fn lsw_addr(a: u32) -> u32 {
    (a ^ 1) & 0x7F_FFFF
}
