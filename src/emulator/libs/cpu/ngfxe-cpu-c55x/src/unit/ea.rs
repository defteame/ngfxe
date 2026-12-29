// SPDX-License-Identifier: MPL-2.0

//! The address engine: every memory operand (`Smem`, `Lmem`, `Baddr`, `Xmem`/`Ymem`, `Cmem`) to an effective address
//! in both page models, with the pointer modifications, circular and bit-reversed addressing, the qualifiers, byte and
//! long-word access (SPRU371F chapter 6, SPRU374G chapter 3 and Table 6-2) \[C:doc\].
//!
//! The page models ([`PageModel`]): the 16-bit offset every mode forms is the same in both; the 7-bit main data page
//! differs for the pointer modes only.
//!
//! | Mode | Revision 2 | The Lead3 (MDP) |
//! |---|---|---|
//! | `@dma` (DP direct) | `DPH:(DP + dma)` | `MDP:(DP + dma)`; MDP is the register at DPH's address \[R\] |
//! | `*SP(dma)` (CPL = 1) | `SPH:(SP + dma)` | the same \[S\] |
//! | `*abs16(#k16)` | `DPH:k16` | `MDP:k16` |
//! | `*(#k23)` | `k23` | `k23` |
//! | `*ARn…` | `ARnH:ARn…` | `MDP05:ARn…` (n ≤ 5), `MDP67:ARn…` (n ≥ 6) \[R: US 6,363,470 Table 1; C: the reset handler's table reads\] |
//! | `*CDP…` | `CDPH:CDP…` | `MDP:CDP…` \[R: US 6,363,470 Table 1 pages CDP by MDP; MDP05 an \[U\] alternative\] |
//!
//! With `mmap()` a direct operand is MMR `dma` (DPH, DP and CPL taken as 0). The words `60h`–`7Fh` past the MMRs are
//! out of its reach and stop (SPRU374G p. 5-237) unless the bus's core reaches them (`crate::facts::MmapHigh`). With
//! `port()` an operand is in I/O space: `PDP:dma` (PDP direct), the pointer's offset (the indirect modes), `k16`
//! (`port(#k16)`). A data address in page 0 below `0x60` is an MMR ([`Ea::data`]).
//!
//! The indirect modes ([`Modifier`]): an address `page:(offset)`, the offset formed from the pointer by the modifier,
//! before (`*+ARn`, `*-ARn`, `*+ARn(#K16)`) or after (`*ARn+`, `*(ARn ± T0/AR0/T1)`, bit-reversed) the access, or not
//! modified (`*ARn`, `*ARn(T0/AR0/T1/#K16/short(#k3))`). A step of 1 is a word or a single bit, of 2 a long word or a
//! bit pair; T0 is AR0 when C54CM = 1; with ARMS = 1 (control mode) the codes of the T1, `*+ARn`, `*-ARn` and
//! bit-reversed modes are `*ARn(short(#1..7))` (Table 6-2). Every addition wraps at 64K words (SPRU374G §3.4.2)
//! \[C:doc\]: a pointer never carries into its page.
//!
//! Circular addressing (§6.11) \[C:doc\]: a pointer is circular when its ARnLC/CDPLC bit is set, or for every pointer
//! of an instruction with `.CR`; `.LR` makes every pointer linear. Its buffer size is BK03 (AR0–AR3, and every AR when
//! C54CM = 1), BK47 (AR4–AR7) or BKC (CDP); its start BSA01/23/45/67/BSAC by pairs. The pointer's low bits are its
//! index, moved modulo BK with the high bits kept ([`circ_step`]); the address is `page:(BSAxx + pointer)`. The rules
//! §6.11.2 states for a buffer are: a size of at least one word; an index from 0 to BK − 1; an offset or a programmed
//! step (a constant, T0, AR0, T1) of at most BK − 1 in absolute value; BSAxx plus the pointer not past FFFFh. They
//! define nothing when broken ("make sure…", "must not…", "not supported"), so a broken one stops the core
//! ([`circ_check`]) \[C:doc\], but where the programs show what the chip does:
//!
//! - The index is held to no range (the delta register's `L3-CIRC-INDEX` and `R2-CIRC-INDEX` \[D\]). An operand that
//!   leaves its pointer where it is addresses BSAxx plus the pointer, whatever the pointer and the buffer's size, as two
//!   firmwares' speech filters need (their `*AR7` is the MMR AC3H, its BK47 another routine's or never written); one
//!   that moves it makes the one comparison and the one correction of US 6,363,470's Table 2 \[R\] from wherever the
//!   index is, as a music decoder needs whose pointer stands at BK before it steps back.
//! - On revision 2 a pointer moves as a linear one with a size of 0 (`R2-CIRC-ZERO` \[D\]: a speech encoder walks its
//!   tables so).
//! - On the Lead3 a programmed step may be the whole buffer (`L3-CIRC-STEP` \[D\]: a ring's reader steps back by its
//!   fill, which is BK when the ring is full). From any index of N bits, one correction after such a step leaves an
//!   index of N bits.
//! - On revision 2 a step may be longer than the buffer (`R2-CIRC-STEP` \[D\]: a music decoder steps its pointers back
//!   by two words with a step of its ring and two more). It has the one correction as any other step. Where that leaves
//!   an index of more than N bits, or one below 0, no source says what the chip does, and the core stops.
//!
//! BOFxx or BSAxx: the Lead3's era names the start registers BOFxx (US 6,363,470, TI's 1998 filing), where the physical
//! address is the offset added to the pointer, whose high bits are kept \[R\]. That is revision 2's BSAxx rule
//! \[C:doc, SPRU371F §6.11.2, Example 6-3\], and the firmware's MDI rings need exactly it: BSA23 = `0x6000` and
//! BSA45 = `0x60FA` with BK = 250, two rings back to back that no pointer-aligned (C54x) buffer could place, indexed
//! by the element cursors \[D: the delta register's row `L3-CIRC-BSA`\]. So the Lead3's BOFxx are BSAxx, behaviour
//! and MMR addresses alike.
//!
//! Bit-reversed addressing (`*(ARn ± T0B)`, §6.5.3.9) \[C:doc\]: the pointer moves by T0 (AR0 when C54CM = 1) with the
//! carry propagated from the most significant bit down, over all 16 bits. A pointer configured circular has its BSAxx
//! added, moves with reverse carry all the same and is held to no buffer (BK does not apply): the manual's note, whose
//! last clause reads two ways, as the programs of both cores need it (the delta register's `L3-REV-CIRC` \[D\]: an
//! FFT's bit-reversed copy into a buffer at BSA23, BK03 = 24 at its first call with indices to 254; `R2-REV-CIRC` \[D\]:
//! an OMAP phone's, into one at BSA01).
//!
//! Dual operands (`Xmem`/`Ymem`, §6.4.2; `Cmem`, §6.4.4) \[C:doc\]: every address of an instruction is formed from the
//! registers as they were before it, so two operands through one pointer see the same value, and the updates are made
//! after. Two updates of one pointer stop (the assembler rejects them, SPRU374G §3.4.2), but an `Xmem` and a `Ymem` that
//! leave one auxiliary register at one value move it once, both address units writing the result both computed (the
//! delta register's `L3-DUAL-ONE-MOD` and `R2-DUAL-ONE-MOD` \[D\]: v4's circular FIR is the FIR of its taps only so,
//! and a speech coder's sums pair the right coefficients only so). The C bus (a dual read's Ymem), the F bus (a dual
//! write's Xmem) and the B bus (a coefficient read) do not reach the MMRs (SPRU371F Table 6-20): such an access is
//! refused ([`Exec::refuse`]). But one, on revision 2: a word read as Ymem raises the bus error, gives 0 and the program
//! goes on (the delta register's `R2-YMEM-MMR` \[D\]: a video filter reads through a list's end and drops the result).
//!
//! Register bits (`Baddr`, §6.8): `@bitoffset` is the bit number itself; a pointer holds a bit number, circular
//! buffers of bits included; no absolute mode and no qualifier reaches a register bit.
//!
//! Bytes (`high_byte()`/`low_byte()`) are the high or low half of a data word; a byte of an MMR is refused (§6.7), a
//! byte in I/O space stops \[S: `port()` qualifies word accesses only, SPRU374G p. 5-363\].
//!
//! Long words: the most significant word at the address formed, the least at [`Ea::lsw`] (SPRU371F §3.3.2).
//!
//! Parts: this file holds the vocabulary ([`Size`], [`Dual`], [`Half`], [`Stage`]), the pages, the circular and
//! bit-reversed arithmetic and the qualifiers. The pointers and the modifier tables are `ngfxe-isa-c55x`'s
//! (`operand`: [`Ptr`], [`Modifier`], [`ar_modifier`]'s table, [`dual_modifier`], [`cmem_modifier`],
//! [`cdp_modifier`]), re-exported here. The rest, their public functions re-exported here:
//!
//! | Part | What |
//! |---|---|
//! | `stage` | an access staged (linear, circular, a lane) and committed, one, two or three at once, the address placed |
//! | `operand` | the operand entry points the units call: single, dual and coefficient operands, the address-only forms, bytes |
//! | `tests` | the entry points the A unit's own rows do not reach |

mod operand;
mod stage;

pub use operand::{
    address, address_phase, baddr, cmem, dual, dual_cmem, lmem, modify, modify3, read_byte, smem, smem_and_next,
    smem_cmem, smem_cmem_next, write_byte,
};
pub(crate) use operand::{dual_address_only, dual_updates};
pub use stage::stage;

use stage::{commit_one, commit_three, commit_two, lane, place, place_lane, twice};

pub use ngfxe_isa_c55x::operand::{Modifier, Ptr, cdp_modifier, cmem_modifier, dual_modifier};

use ngfxe_isa_c55x::decode::RowId;
use ngfxe_isa_c55x::operand::MemMode;
use ngfxe_isa_c55x::table::{Qual, ROWS};

use crate::bus::C55xBus;
use crate::config::PageModel;
use crate::const_str::{contains, eq};
use crate::exec::{Ea, Exec, Seen};
use crate::fault::Fault;
use crate::predecode::Op;
use crate::regs::PDP_MASK;
use crate::status::Mode;
use crate::stop::Stop;

/// The operand's size: a pointer steps by it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Size {
    /// A word (`Smem`, `Xmem`, `Ymem`, `Cmem`) or a single register bit: ±1.
    Word,
    /// A long word (`Lmem`, `dbl()`) or a register bit pair: ±2.
    Long,
}

/// How an instruction uses its `Xmem` and `Ymem`: which bus cannot reach the MMRs (SPRU371F Table 6-20) and which
/// operand `port()` moves to I/O space (SPRU374G p. 5-363).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Dual {
    /// Both read (`ADD Xmem, Ymem, ACx`): Ymem on the C bus (no MMRs); `port()` read moves Xmem to I/O space.
    Read,
    /// Both written (`MOV ACx, Xmem, Ymem`): Xmem on the F bus (no MMRs); `port()` write moves Ymem to I/O space.
    Write,
    /// Xmem read, Ymem written (`MOV Xmem, Ymem`): either may be an MMR; each `port()` qualifier moves its operand.
    Move,
}

/// How row `row` uses its `Xmem` and `Ymem`, from its syntax \[C:doc\]: `MOV Xmem, Ymem`, `MOV dbl(Xmem), dbl(Ymem)`
/// (pp. 5-286, 5-287) and the parallel stores `… :: MOV HI(…), Ymem` (`MPYM`, `MACM`, `MASM`, `ADD`, `SUB`, `MOV`: pp.
/// 5-340, 5-191, 5-217, 5-38, 5-483, 5-321) move, `MOV ACx, Xmem, Ymem` (p. 5-307) writes, every other dual row reads.
/// The translator shares it ([`crate::xlat::dual_kind`]).
#[must_use]
#[inline(always)]
pub(crate) fn dual_kind(row: RowId) -> Dual {
    DUAL_KIND[usize::from(row)]
}

/// [`dual_kind`] of a row by its syntax.
const fn dual_kind_of(syntax: &str) -> Dual {
    if eq(syntax, "MOV {m}, {n}") || eq(syntax, "MOV dbl({m}), dbl({n})") || contains(syntax, ":: MOV HI(") {
        Dual::Move
    } else if eq(syntax, "MOV {s}, {m}, {n}") {
        Dual::Write
    } else {
        Dual::Read
    }
}

/// Every row's [`dual_kind`], found from its syntax at compile time.
static DUAL_KIND: [Dual; ROWS.len()] = {
    let mut k = [Dual::Read; ROWS.len()];
    let mut i = 0;
    while i < ROWS.len() {
        k[i] = dual_kind_of(ROWS[i].syntax);
        i += 1;
    }
    k
};

/// A byte of a data word (`high_byte()`, `low_byte()`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Half {
    /// Bits 15–8.
    High,
    /// Bits 7–0.
    Low,
}

/// What the address stage computes for one pointer operand.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Stage {
    /// The pointer.
    pub ptr: Ptr,
    /// The pointer value the operand uses (pre-modified, offset or unchanged), before a buffer's start is added.
    pub index: u16,
    /// The 16-bit address in the pointer's page (or I/O address, or bit number): `index`, plus BSAxx when circular.
    pub offset: u16,
    /// The pointer's new value, if the operand changes it.
    pub update: Option<u16>,
}

/// The page auxiliary register `n` addresses in (its high part in revision 2, MDP05 or MDP67 on the Lead3).
#[must_use]
pub(crate) fn ar_page(page: PageModel, r: Seen<'_>, n: u8) -> u8 {
    match page {
        PageModel::Rev2 => r.arh(n),
        PageModel::Lead3Mdp => {
            if n & 7 <= 5 {
                r.mdp05()
            } else {
                r.mdp67()
            }
        }
    }
}

/// The page CDP addresses in: CDPH in revision 2, MDP on the Lead3 (US 6,363,470 Table 1) \[R\].
#[must_use]
pub(crate) fn cdp_page(page: PageModel, r: Seen<'_>) -> u8 {
    match page {
        PageModel::Rev2 => r.cdph(),
        PageModel::Lead3Mdp => r.dph(),
    }
}

/// The buffer size and start of pointer `p`'s circular buffer (SPRU371F Table 6-26; with C54CM = 1, BK03 for every
/// AR, §6.11.3) \[C:doc\].
#[must_use]
pub(crate) fn buffer(r: Seen<'_>, c54cm: bool, p: Ptr) -> (u16, u16) {
    match p {
        Ptr::Ar(n) => {
            let n = n & 7;
            let bk = if n < 4 || c54cm { r.bk(0) } else { r.bk(1) };
            (bk, r.bsa(n / 2))
        }
        Ptr::Cdp => (r.bk(2), r.bsa(4)),
    }
}

/// The bits of a circular pointer that are its index in a buffer of `bk` words, `bk` not 0: the N low ones, N the
/// smallest with 2^N > `bk`.
const fn index_bits(bk: u16) -> u16 {
    let n = 16 - bk.leading_zeros();
    if n >= 16 { u16::MAX } else { (1u16 << n) - 1 }
}

/// `index` moved by `step` in a buffer of `size` words, by US 6,363,470's Table 2 \[R\]: one sum, one comparison, one
/// correction; `late` the mutation tests' off-by-one wrap.
const fn corrected(index: i32, step: i32, size: i32, late: bool) -> i32 {
    let s = index + step;
    if step >= 0 {
        if s > size || (s == size && !late) { s - size } else { s }
    } else if s < 0 {
        s + size
    } else {
        s
    }
}

/// Pointer `v` moved by `step` in a circular buffer of `bk` words (SPRU371F §6.11.2; US 6,363,470 \[R\]): its low N
/// bits (N the smallest with 2^N > `bk`) are the index, moved modulo `bk` (`bk` subtracted once the index reaches it,
/// added once it goes below 0); its high bits are kept. With no words the correction is none, and the pointer moves
/// linearly over its 16 bits (`R2-CIRC-ZERO`).
#[must_use]
pub fn circ_step(v: u16, step: i32, bk: u16) -> u16 {
    circ_step_at(v, step, bk, false)
}

/// [`circ_step`], the mutation tests' off-by-one wrap when `late`.
fn circ_step_at(v: u16, step: i32, bk: u16, late: bool) -> u16 {
    if bk == 0 {
        return v.wrapping_add(step as u16);
    }
    let mask = index_bits(bk);
    let moved = corrected(i32::from(v & mask), step, i32::from(bk), late);
    (v & !mask) | ((moved as u16) & mask)
}

/// Whether pointer `v` of a circular buffer of `bk` words may be moved by `step` (an offset, a constant, T0, AR0, T1 or
/// the ±1 or ±2 of an increment or a decrement), by SPRU371F §6.11.2's rules \[C:doc\] as far as they stop the core.
/// A step of at most `bk` in absolute value may be made from anywhere: one subtraction or addition moves an index inside
/// the buffer back inside (the manual asks for a word less of a programmed one, "make sure that the absolute value of
/// that amount is less than or equal to (buffer size − 1)": `L3-CIRC-STEP`, `R2-CIRC-STEP`). Past that the Lead3
/// stops, as it does with no words in the buffer ("initialize the … buffer size register"). Revision 2 moves the
/// pointer of a buffer of no words as a linear one (`R2-CIRC-ZERO`), and makes a longer step whose one correction
/// leaves an index of N bits (`R2-CIRC-STEP`). The rule for the index ("load the selected pointer … with a value from 0
/// to (buffer size − 1)") stops nothing (`L3-CIRC-INDEX`, `R2-CIRC-INDEX`).
///
/// # Errors
/// [`Stop::Invalid`] naming the broken rule: the ISS stops where no source decides.
pub fn circ_check(page: PageModel, v: u16, step: i32, bk: u16) -> Result<(), Stop> {
    let rev2 = page == PageModel::Rev2;
    if bk == 0 {
        if rev2 {
            return Ok(());
        }
        return Err(Stop::Invalid(
            "circular addressing with a zero buffer size (SPRU371F §6.11.2: undefined)",
        ));
    }
    if step.unsigned_abs() > u32::from(bk) {
        let mask = index_bits(bk);
        let moved = corrected(i32::from(v & mask), step, i32::from(bk), false);
        if !rev2 || moved < 0 || moved > i32::from(mask) {
            return Err(Stop::Invalid(
                "a circular step larger than the buffer allows (SPRU371F §6.11.2: undefined)",
            ));
        }
    }
    Ok(())
}

/// `a + b` with the carry propagated from bit 15 down to bit 0 and out (`*(ARn + T0B)`, SPRU371F §6.5.3.9) \[C:doc\].
#[must_use]
pub const fn rev_add(a: u16, b: u16) -> u16 {
    a.reverse_bits().wrapping_add(b.reverse_bits()).reverse_bits()
}

/// `a - b` with the borrow propagated from bit 15 down (`*(ARn - T0B)`).
#[must_use]
pub const fn rev_sub(a: u16, b: u16) -> u16 {
    a.reverse_bits().wrapping_sub(b.reverse_bits()).reverse_bits()
}

/// The mutation tests' narrowed reversal: bits 14–0 reversed among themselves, bit 15 left in place.
const fn rev15(v: u16) -> u16 {
    ((v & 0x7FFF).reverse_bits() >> 1) | (v & 0x8000)
}

/// The reverse-carry move of `*(ARn ± T0B)`, the mutation tests' width fault applied when `narrow`.
const fn rev_move(a: u16, b: u16, sub: bool, narrow: bool) -> u16 {
    if narrow {
        let (ra, rb) = (rev15(a), rev15(b));
        rev15(if sub { ra.wrapping_sub(rb) } else { ra.wrapping_add(rb) })
    } else if sub {
        rev_sub(a, b)
    } else {
        rev_add(a, b)
    }
}

const fn join(page: u8, off: u16) -> u32 {
    (page as u32) << 16 | off as u32
}

/// The page pointer `p` addresses in, the mutation tests' page fault applied. The only place a pointer's data page is
/// chosen, so the CDP-page tripwire hooks here ([`Exec::cdp_access`]).
#[inline(always)]
fn page<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, p: Ptr) -> u8 {
    let model = x.cfg().page;
    match p {
        Ptr::Ar(5) if model == PageModel::Lead3Mdp && x.fault(Fault::PageChoice) => x.ad().mdp67(),
        Ptr::Ar(n) => ar_page(model, x.ad(), n),
        Ptr::Cdp => {
            x.cdp_access();
            cdp_page(model, x.ad())
        }
    }
}

/// An instruction's operand qualifiers, as the engine reads them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Quals {
    mmap: bool,
    read_port: bool,
    write_port: bool,
    /// `.CR` (`Some(true)`) or `.LR` (`Some(false)`).
    circ: Option<bool>,
}

impl Quals {
    const fn port(self) -> bool {
        self.read_port || self.write_port
    }
}

#[inline(always)]
fn quals<B: C55xBus>(op: &Op<B>) -> Result<Quals, Stop> {
    let q = op.insn.quals();
    let (cr, lr) = (q.has(Qual::Cr), q.has(Qual::Lr));
    if cr && lr {
        return Err(Stop::Invalid(".CR and .LR on one instruction"));
    }
    Ok(Quals {
        mmap: q.has(Qual::Mmap),
        read_port: q.has(Qual::PortRead),
        write_port: q.has(Qual::PortWrite),
        circ: if cr {
            Some(true)
        } else if lr {
            Some(false)
        } else {
            None
        },
    })
}

/// Whether pointer `p` is circular: `.CR`/`.LR`, else its ARnLC/CDPLC bit (SPRU374G pp. 5-149, 5-161) \[C:doc\].
#[inline(always)]
fn circular<B: C55xBus, const P: bool>(x: &Exec<'_, B, P>, q: Quals, p: Ptr) -> bool {
    q.circ.unwrap_or_else(|| {
        x.ad_mode(match p {
            Ptr::Ar(n) => Mode::arlc(n),
            Ptr::Cdp => Mode::Cdplc,
        })
    })
}

/// A single memory operand (`AAAA AAAI`) as the modes read it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Operand {
    Direct(u16),
    Abs16(u16),
    Abs23(u32),
    Port16(u16),
    /// A pointer, its modifier, and whether the operand carries a K16 extension (no I/O access through those).
    Ind(Ptr, Modifier, bool),
}

/// [`ngfxe_isa_c55x::operand::ar_modifier`], with the engine's stop for a code it does not assign.
///
/// # Errors
/// [`Stop::Invalid`] for code `1000`, which the special group (`PPP1 0001`) takes.
pub const fn ar_modifier(code: u8, arms: bool, k16: u16) -> Result<Modifier, Stop> {
    match ngfxe_isa_c55x::operand::ar_modifier(code, arms, k16) {
        Some(m) => Ok(m),
        None => Err(Stop::Invalid("an AR operand code the table does not assign")),
    }
}

/// The single operand, as its byte's reading resolved at decode ([`Op::form`]) gives it; ARMS is read only for the
/// codes it changes (Table 6-2's `1001`–`1111`).
#[inline(always)]
fn single<B: C55xBus, const P: bool>(x: &Exec<'_, B, P>, op: &Op<B>) -> Result<Operand, Stop> {
    // a soft-dual member: its dual operand stands for its operand byte (the delta register's L3-SD-MEM): Table 6-2's
    // MMM codes, which ARMS does not change
    if let Some(code) = op.dual {
        return Ok(Operand::Ind(
            Ptr::Ar((code >> 3) & 7),
            dual_modifier(u32::from(code)),
            false,
        ));
    }
    let (Some(form), Some((_, ext))) = (op.form, op.mem()) else {
        return Err(Stop::Invalid("the row has no memory operand"));
    };
    let k16 = ext as u16;
    Ok(match form {
        MemMode::Direct(d) => Operand::Direct(u16::from(d)),
        MemMode::Abs16 => Operand::Abs16(k16),
        MemMode::Abs23 => Operand::Abs23(ext & 0x7F_FFFF),
        MemMode::Port16 => Operand::Port16(k16),
        MemMode::Cdp(i) => Operand::Ind(Ptr::Cdp, cdp_modifier(i, k16), i >= 3),
        MemMode::Ar { n, code } => Operand::Ind(
            Ptr::Ar(n),
            ar_modifier(code, code >= 9 && x.ad_mode(Mode::Arms), k16)?,
            matches!(code, 0b0110 | 0b0111),
        ),
    })
}

#[cfg(test)]
mod tests;
