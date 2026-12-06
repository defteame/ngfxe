// SPDX-License-Identifier: MPL-2.0

//! The tripwire: the instruction forms the vendored core is known to get wrong, watched for as the firmware runs.
//!
//! It watches the 14 forms mGBA fails SingleStepTests on, and the Thumb `MUL` C taint with its SPSR shadows. The set
//! stays mGBA's, not "the forms this core gets wrong": its counts are saved state and its report line is parsed
//! (`tripwire N of 14`). It only looks; nothing here changes what the core does.

use core::fmt;

use crate::regs::{mode, psr, select_bank};

/// The watched forms, in their saved order.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum TripForm {
    /// LDM/STM with Rn = R15.
    LsmRn15 = 0,
    /// LDR/STR with Rn = R15 and writeback.
    LdstRn15Wb,
    /// STR with Rd = R15.
    StrRd15,
    /// LDRH/STRH/LDRSB/LDRSH with Rn = R15 and writeback.
    LdsthRn15Wb,
    /// STRH with Rd = R15.
    StrhRd15,
    /// MRS of a missing SPSR, or MRS Rd = R15.
    Mrs,
    /// MSR of a PSR bit the core does not keep.
    Msr,
    /// MULS/MLAS/MULLS/MLALS (the C flag).
    MulS,
    /// MUL/MLA/MULL/MLAL with an R15 operand.
    MulR15,
    /// SWP/SWPB with an R15 operand.
    SwpR15,
    /// Thumb BLX(2) (ARMv5 only).
    ThumbBlx2,
    /// The C flag a MUL left, read.
    MulCRead,
    /// A halfword access at an odd address.
    BusOddHalf,
    /// A word access not word-aligned.
    BusUnalignedWord,
}

/// The number of forms.
pub const TRIP_N: usize = 14;

const NAMES: [&str; TRIP_N] = [
    "LDM/STM with Rn = R15",
    "LDR/STR with Rn = R15 and writeback",
    "STR with Rd = R15",
    "LDRH/STRH/LDRSB/LDRSH with Rn = R15 and writeback",
    "STRH with Rd = R15",
    "MRS of a missing SPSR, or MRS Rd = R15",
    "MSR of a PSR bit the core does not keep",
    "MULS/MLAS/MULLS/MLALS (the C flag)",
    "MUL/MLA/MULL/MLAL with an R15 operand",
    "SWP/SWPB with an R15 operand",
    "Thumb BLX(2) (ARMv5 only)",
    "the C flag a MUL left, read",
    "halfword access at an odd address",
    "word access not word-aligned",
];

const FORMS: [TripForm; TRIP_N] = [
    TripForm::LsmRn15,
    TripForm::LdstRn15Wb,
    TripForm::StrRd15,
    TripForm::LdsthRn15Wb,
    TripForm::StrhRd15,
    TripForm::Mrs,
    TripForm::Msr,
    TripForm::MulS,
    TripForm::MulR15,
    TripForm::SwpR15,
    TripForm::ThumbBlx2,
    TripForm::MulCRead,
    TripForm::BusOddHalf,
    TripForm::BusUnalignedWord,
];

impl TripForm {
    /// The form's name, as the report prints it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        NAMES[self as usize]
    }

    /// The form of index `i`, in their saved order.
    #[must_use]
    pub const fn from_index(i: usize) -> Option<Self> {
        if i < TRIP_N { Some(FORMS[i]) } else { None }
    }
}

/// A first execution of a form: what the run announces on stderr.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct TripHit {
    /// The form.
    pub form: TripForm,
    /// The instruction's address.
    pub pc: u32,
    /// The opcode (a bus form: the address).
    pub op: u32,
    /// Thumb state.
    pub thumb: bool,
    /// The machine step.
    pub step: u64,
}

impl fmt::Display for TripHit {
    /// The run's line, without the trailing newline.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let bus = (self.form as u8) >= TripForm::BusOddHalf as u8;
        let width = if bus {
            8
        } else if self.thumb {
            4
        } else {
            8
        };
        write!(
            f,
            "TRIPWIRE {} at pc=0x{:08X} {}=0x{:0width$X} ({}) step {}: a form the vendored core fails \
             SingleStepTests on (tests/golden/singlestep).  This is a finding.",
            self.form.name(),
            self.pc,
            if bus { "addr" } else { "op" },
            self.op,
            if self.thumb { "Thumb" } else { "ARM" },
            self.step,
        )
    }
}

/// The tripwire's state, saved in the `cpu` section.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Tripwire {
    /// Executions of each form.
    pub n: [u64; TRIP_N],
    /// The first execution's address, per form.
    pub first_pc: [u32; TRIP_N],
    /// The first execution's opcode (a bus form: the address).
    pub first_op: [u32; TRIP_N],
    /// The first execution's step.
    pub first_step: [u64; TRIP_N],
    /// ARM instructions checked.
    pub n_arm: u64,
    /// Thumb instructions checked.
    pub n_thumb: u64,
    /// Thumb MULs whose C flag was left tainted.
    pub n_thumb_mul: u64,
    /// The C a MUL left is live.
    pub c_taint: bool,
    /// The MUL that set it.
    pub c_taint_pc: u32,
    /// The taint an exception's SPSR saved, by SPSR bank: 0 none (User/System), FIQ, IRQ, SVC, ABT, UND.
    pub shadow: [bool; 6],
    /// No announcements (a build fact).
    pub quiet: bool,
    /// First hits not yet announced, in the order they happened (not state: drained after every call).
    pending: [Option<TripHit>; 4],
}

/// CS, CC, HI, LS: the conditions that read C.
const fn cond_reads_c(cond: u32) -> bool {
    matches!(cond, 0x2 | 0x3 | 0x8 | 0x9)
}

#[derive(Copy, Clone, PartialEq, Eq)]
enum CEffect {
    Leaves,
    Reads,
    Writes,
}

/// What a Thumb instruction does to C.
const fn thumb_c(op: u32, r: &[u32; 16]) -> CEffect {
    match op >> 11 {
        0x00 => {
            if (op >> 6) & 0x1F != 0 {
                CEffect::Writes
            } else {
                CEffect::Leaves
            }
        }
        0x01..=0x03 => CEffect::Writes,
        0x04 => CEffect::Leaves,
        0x05..=0x07 => CEffect::Writes,
        0x08 => {
            if (op & 0xFC00) == 0x4000 {
                match (op >> 6) & 0xF {
                    0x2 | 0x3 | 0x4 | 0x7 => {
                        if r[((op >> 3) & 7) as usize] & 0xFF != 0 {
                            CEffect::Writes
                        } else {
                            CEffect::Leaves
                        }
                    }
                    0x5 | 0x6 => CEffect::Reads,
                    0x9..=0xB => CEffect::Writes,
                    _ => CEffect::Leaves,
                }
            } else if (op & 0xFF00) == 0x4500 {
                CEffect::Writes
            } else {
                CEffect::Leaves
            }
        }
        0x1A | 0x1B => {
            let cond = (op >> 8) & 0xF;
            if cond < 0xE && cond_reads_c(cond) {
                CEffect::Reads
            } else {
                CEffect::Leaves
            }
        }
        _ => CEffect::Leaves,
    }
}

/// ARM: the shifter operand's carry-out, for a logical op with S set: does it write C?
const fn arm_shifter_writes_c(op: u32, r: &[u32; 16]) -> bool {
    if op & 0x0200_0000 != 0 {
        return (op >> 8) & 0xF != 0;
    }
    if op & 0x10 != 0 {
        return r[((op >> 8) & 0xF) as usize] & 0xFF != 0;
    }
    let ty = (op >> 5) & 3;
    let amount = (op >> 7) & 0x1F;
    !(ty == 0 && amount == 0)
}

/// ARM: does the register operand use RRX (ROR #0), which reads C?
const fn arm_rrx(op: u32) -> bool {
    op & 0x0200_0000 == 0 && op & 0x10 == 0 && ((op >> 5) & 3) == 3 && ((op >> 7) & 0x1F) == 0
}

impl Tripwire {
    /// A fresh tripwire.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Its part of the `cpu` section. `quiet` is a build fact (saved, compared on load).
    pub(crate) fn visit(&mut self, v: &mut dyn ngfxe_emu_state::Visitor) {
        v.field("t->n");
        v.u64s(&mut self.n);
        v.field("t->first_pc");
        v.u32s(&mut self.first_pc);
        v.field("t->first_op");
        v.u32s(&mut self.first_op);
        v.field("t->first_step");
        v.u64s(&mut self.first_step);
        v.field("t->n_arm");
        v.u64(&mut self.n_arm);
        v.field("t->n_thumb");
        v.u64(&mut self.n_thumb);
        v.field("t->n_thumb_mul");
        v.u64(&mut self.n_thumb_mul);
        v.field("t->c_taint");
        v.bool(&mut self.c_taint);
        v.field("t->c_taint_pc");
        v.u32(&mut self.c_taint_pc);
        v.field("t->shadow");
        v.bools(&mut self.shadow);
        v.field("t->quiet");
        v.fact(u64::from(self.quiet), "whether the tripwire announces on stderr");
    }

    fn hit(&mut self, f: TripForm, pc: u32, op: u32, thumb: bool, step: u64) {
        let i = f as usize;
        let first = self.n[i] == 0;
        self.n[i] += 1;
        if !first {
            return;
        }
        self.first_pc[i] = pc;
        self.first_op[i] = op;
        self.first_step[i] = step;
        if !self.quiet {
            let h = TripHit {
                form: f,
                pc,
                op,
                thumb,
                step,
            };
            if let Some(slot) = self.pending.iter_mut().find(|s| s.is_none()) {
                *slot = Some(h);
            }
        }
    }

    /// Takes the first hits of the last call, in order.
    pub fn drain(&mut self) -> impl Iterator<Item = TripHit> + use<> {
        let p = self.pending;
        self.pending = [None; 4];
        p.into_iter().flatten()
    }

    /// Whether a first hit is waiting to be announced.
    #[must_use]
    #[inline(always)]
    pub fn has_pending(&self) -> bool {
        self.pending[0].is_some()
    }

    /// [`Tripwire::insn`]'s fast path: with no C taint live, an instruction `thumb_plain` or `arm_plain` passes is
    /// only counted. On `false` nothing was done, and the caller calls [`Tripwire::insn`].
    #[inline(always)]
    pub fn insn_plain(&mut self, op: u32, thumb: bool) -> bool {
        if self.c_taint {
            return false;
        }
        if thumb {
            if !thumb_plain(op & 0xFFFF) {
                return false;
            }
            self.n_thumb += 1;
            return true;
        }
        if arm_plain(op) {
            self.n_arm += 1;
            return true;
        }
        false
    }

    /// Checks an instruction before it executes: `op` (a Thumb halfword in the low 16 bits), the CPSR and registers it
    /// will read, and its address.
    #[inline]
    pub fn insn(&mut self, op: u32, thumb: bool, cpsr: u32, r: &[u32; 16], pc: u32, step: u64) {
        if !thumb {
            if !self.c_taint && arm_plain(op) {
                self.n_arm += 1;
            } else {
                self.arm(op, cpsr, r, pc, step);
            }
            return;
        }
        let h = op & 0xFFFF;
        self.n_thumb += 1;
        if !thumb_plain(h) || self.c_taint {
            self.thumb_slow(h, r, pc, step);
        }
    }

    /// A Thumb instruction `insn` could not pass by (already counted).
    fn thumb_slow(&mut self, op: u32, r: &[u32; 16], pc: u32, step: u64) {
        if is_thumb_blx2(op) {
            self.hit(TripForm::ThumbBlx2, pc, op, true, step);
        }
        if is_thumb_mul(op) {
            self.n_thumb_mul += 1;
            self.c_taint = true;
            self.c_taint_pc = pc;
            return;
        }
        if !self.c_taint {
            return;
        }
        match thumb_c(op, r) {
            CEffect::Reads => self.hit(TripForm::MulCRead, pc, op, true, step),
            CEffect::Writes => self.c_taint = false,
            CEffect::Leaves => {}
        }
    }

    /// An ARM instruction's checks.
    fn arm(&mut self, op: u32, cpsr: u32, r: &[u32; 16], pc: u32, step: u64) {
        self.n_arm += 1;
        let cond = op >> 28;
        if cond == 0xF {
            return;
        }
        if self.c_taint && cond_reads_c(cond) {
            self.hit(TripForm::MulCRead, pc, op, false, step);
        }
        if !ngfxe_isa_arm::cond::passes(cond, cpsr) {
            return;
        }
        let m = cpsr & psr::MODE;
        let rn = (op >> 16) & 0xF;
        let rd = (op >> 12) & 0xF;
        let rs = (op >> 8) & 0xF;
        let rm = op & 0xF;

        // multiplies
        if (op & 0x0FC0_00F0) == 0x0000_0090 || (op & 0x0F80_00F0) == 0x0080_0090 {
            let lng = op & 0x0080_0000 != 0;
            let acc = op & 0x0020_0000 != 0;
            if op & 0x0010_0000 != 0 {
                self.hit(TripForm::MulS, pc, op, false, step);
                self.c_taint = true;
                self.c_taint_pc = pc;
            }
            if rn == 15 || rs == 15 || rm == 15 || ((lng || acc) && rd == 15) {
                self.hit(TripForm::MulR15, pc, op, false, step);
            }
            return;
        }
        // SWP
        if (op & 0x0FB0_0FF0) == 0x0100_0090 {
            if rn == 15 || rd == 15 || rm == 15 {
                self.hit(TripForm::SwpR15, pc, op, false, step);
            }
            return;
        }
        // halfword and signed transfers
        if (op & 0x0E00_0090) == 0x0000_0090 && ((op >> 5) & 3) != 0 {
            let p = op & 0x0100_0000 != 0;
            let w = op & 0x0020_0000 != 0;
            let l = op & 0x0010_0000 != 0;
            if rn == 15 && (w || !p) {
                self.hit(TripForm::LdsthRn15Wb, pc, op, false, step);
            }
            if !l && rd == 15 {
                self.hit(TripForm::StrhRd15, pc, op, false, step);
            }
            return;
        }
        // MRS
        if (op & 0x0FBF_0FFF) == 0x010F_0000 {
            let spsr = op & 0x0040_0000 != 0;
            if (spsr && select_bank(m) == 0) || rd == 15 {
                self.hit(TripForm::Mrs, pc, op, false, step);
            }
            return;
        }
        // MSR
        if (op & 0x0FB0_FFF0) == 0x0120_F000 || (op & 0x0FB0_F000) == 0x0320_F000 {
            let v = if op & 0x0200_0000 != 0 {
                (op & 0xFF).rotate_right(((op >> 8) & 0xF) * 2)
            } else {
                r[rm as usize]
            };
            let c = op & 0x0001_0000 != 0;
            let x = op & 0x0002_0000 != 0;
            let s = op & 0x0004_0000 != 0;
            let f = op & 0x0008_0000 != 0;
            let mut bad = (x && v & 0x0000_FF00 != 0) || (s && v & 0x00FF_0000 != 0) || (f && v & 0x0F00_0000 != 0);
            if op & 0x0040_0000 != 0 {
                let b = select_bank(m);
                if b == 0 {
                    bad = true;
                }
                if c && v & 0x10 == 0 {
                    bad = true;
                }
                if f && b != 0 {
                    self.shadow[b] = false;
                }
            } else {
                if c && v & 0x20 != 0 {
                    bad = true;
                }
                if c && m != mode::USER && !mode::is_valid(v & psr::MODE) {
                    bad = true;
                }
                if f {
                    self.c_taint = false;
                }
            }
            if bad {
                self.hit(TripForm::Msr, pc, op, false, step);
            }
            return;
        }
        // data processing (and BX, whose bit 4 fails the RRX test)
        if (op & 0x0C00_0000) == 0 {
            let opc = (op >> 21) & 0xF;
            let sflag = op & 0x0010_0000 != 0;
            let reads = opc == 0x5 || opc == 0x6 || opc == 0x7 || arm_rrx(op);
            if self.c_taint && reads {
                self.hit(TripForm::MulCRead, pc, op, false, step);
            }
            if !sflag {
                return;
            }
            if rd == 15 && opc != 0x8 && opc != 0x9 && opc != 0xA && opc != 0xB {
                let b = select_bank(m);
                if b != 0 {
                    self.c_taint = self.shadow[b];
                }
                return;
            }
            let logical = opc == 0x0 || opc == 0x1 || opc == 0x8 || opc == 0x9 || opc >= 0xC;
            let writes = if logical {
                arm_shifter_writes_c(op, r) || arm_rrx(op)
            } else {
                !(opc == 0x5 || opc == 0x6 || opc == 0x7)
            };
            if writes {
                self.c_taint = false;
            }
            return;
        }
        // single data transfer
        if (op & 0x0C00_0000) == 0x0400_0000 {
            if (op & 0x0200_0010) == 0x0200_0010 {
                return;
            }
            let p = op & 0x0100_0000 != 0;
            let w = op & 0x0020_0000 != 0;
            let l = op & 0x0010_0000 != 0;
            if self.c_taint && op & 0x0200_0000 != 0 && ((op >> 5) & 3) == 3 && ((op >> 7) & 0x1F) == 0 {
                self.hit(TripForm::MulCRead, pc, op, false, step);
            }
            if rn == 15 && (w || !p) {
                self.hit(TripForm::LdstRn15Wb, pc, op, false, step);
            }
            if !l && rd == 15 {
                self.hit(TripForm::StrRd15, pc, op, false, step);
            }
            return;
        }
        // block transfer
        if (op & 0x0E00_0000) == 0x0800_0000 {
            if rn == 15 {
                self.hit(TripForm::LsmRn15, pc, op, false, step);
            }
            if (op & 0x0050_0000) == 0x0050_0000 && op & 0x8000 != 0 {
                let b = select_bank(m);
                if b != 0 {
                    self.c_taint = self.shadow[b];
                }
            }
        }
    }

    /// An exception entered from outside the instruction stream (or SWI, taken by the binding): `mode` is the CPSR mode
    /// it entered.
    pub fn exception(&mut self, mode: u32) {
        let b = select_bank(mode & psr::MODE);
        if b != 0 {
            self.shadow[b] = self.c_taint;
        }
    }

    /// A data access the CPU made; a misaligned one hits its form.
    pub fn data(&mut self, addr: u32, size: u8, pc: u32, step: u64) {
        if size == 2 && addr & 1 != 0 {
            self.hit(TripForm::BusOddHalf, pc, addr, false, step);
        } else if size == 4 && addr & 3 != 0 {
            self.hit(TripForm::BusUnalignedWord, pc, addr, false, step);
        }
    }

    /// Writes the run's report lines, each ending in a newline.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, w: &mut impl fmt::Write) -> fmt::Result {
        let forms = self.n.iter().filter(|&&n| n != 0).count();
        writeln!(
            w,
            "tripwire  {forms} of {TRIP_N} failing form(s) executed  (checked {} ARM, {} Thumb; {} Thumb MUL, the C \
             flag it left read {} time(s))",
            self.n_arm,
            self.n_thumb,
            self.n_thumb_mul,
            self.n[TripForm::MulCRead as usize]
        )?;
        for (i, name) in NAMES.iter().enumerate() {
            if self.n[i] != 0 {
                writeln!(
                    w,
                    "  TRIPWIRE {:<50} x{}  first at pc=0x{:08X} 0x{:08X} step {}",
                    name, self.n[i], self.first_pc[i], self.first_op[i], self.first_step[i]
                )?;
            }
        }
        Ok(())
    }
}

/// Thumb `BLX Rm` (BLX(2)): ARMv5's, undefined here, a tripwire form.
const fn is_thumb_blx2(h: u32) -> bool {
    (h & 0xFF80) == 0x4780
}

/// Thumb `MUL`: the carry taint's source.
const fn is_thumb_mul(h: u32) -> bool {
    (h & 0xFFC0) == 0x4340
}

/// A Thumb halfword the checks pass by while no C taint is live: neither BLX(2) nor a `MUL` (the Thumb side of
/// [`arm_plain`]).
#[must_use]
#[inline(always)]
pub(crate) const fn thumb_plain(h: u32) -> bool {
    !is_thumb_blx2(h) && !is_thumb_mul(h)
}

/// An ARM instruction the checks pass by, whatever its condition, while no C taint is live: one whose `Tripwire::arm`
/// path then only counts it.
#[must_use]
#[inline(always)]
pub(crate) const fn arm_plain(op: u32) -> bool {
    // branches and the coprocessor space
    if (op & 0x0E00_0000) == 0x0A00_0000 || (op & 0x0C00_0000) == 0x0C00_0000 {
        return true;
    }
    if (op & 0x0C00_0000) == 0 {
        // the multiplies, SWP and the halfword transfers (bit 25 clear, bits 7 and 4 set)
        if (op & 0x0200_0090) == 0x0000_0090 {
            return false;
        }
        // BX: `Tripwire::arm`'s data-processing path, without S
        if (op & 0x0FFF_FFF0) == 0x012F_FF10 {
            return true;
        }
        // MRS of the CPSR (bit 22 clear) to a register not the PC
        if (op & 0x0FFF_0FFF) == 0x010F_0000 {
            return (op & 0x0000_F000) != 0x0000_F000;
        }
        // with S (no MRS or MSR has it): only an Rd = PC form of the writing opcodes moves the taint (it reloads it
        // from the SPSR's shadow)
        if op & 0x0010_0000 != 0 {
            let opc = (op >> 21) & 0xF;
            return (op & 0x0000_F000) != 0x0000_F000 || (opc >= 0x8 && opc <= 0xB);
        }
        // without S: the test opcodes' space is MRS's and MSR's
        return (op & 0x0180_0000) != 0x0100_0000;
    }
    if (op & 0x0C00_0000) == 0x0400_0000 {
        // a single transfer hits only with Rn = PC written back (or post-indexed), or a store of the PC
        let p = op & 0x0100_0000 != 0;
        let w = op & 0x0020_0000 != 0;
        let l = op & 0x0010_0000 != 0;
        let rn15 = (op & 0x000F_0000) == 0x000F_0000;
        let rd15 = (op & 0x0000_F000) == 0x0000_F000;
        return !(rn15 && (w || !p)) && !(!l && rd15);
    }
    // a block transfer off a PC base, or `LDM^` with the PC, takes the full path
    if (op & 0x000F_0000) == 0x000F_0000 {
        return false;
    }
    (op & 0x0050_8000) != 0x0050_8000
}

#[cfg(test)]
mod tests {
    use super::{Tripwire, arm_plain};

    /// The sweep's opcodes: every value of bits 27–20 and 7–4, with Rn, Rd and Rm each r0 or the PC and bits 11–8 at
    /// 0, 1 or 15, under AL, EQ and the unconditional space.
    fn sweep() -> impl Iterator<Item = u32> {
        (0u32..256).flat_map(|hi| {
            (0u32..16).flat_map(move |mid| {
                [0u32, 15].into_iter().flat_map(move |rn| {
                    [0u32, 15].into_iter().flat_map(move |rd| {
                        [0u32, 1, 15].into_iter().flat_map(move |rs| {
                            [0u32, 15].into_iter().flat_map(move |rm| {
                                [0xEu32, 0x0, 0xF].into_iter().map(move |cond| {
                                    (cond << 28) | (hi << 20) | (rn << 16) | (rd << 12) | (rs << 8) | (mid << 4) | rm
                                })
                            })
                        })
                    })
                })
            })
        })
    }

    /// With no C taint live, `Tripwire::arm` only counts each opcode `arm_plain` passes, under every flag set, in User
    /// and in a mode with an SPSR, with a register shift of zero and not.
    #[test]
    fn arm_plain_only_counts() {
        let mut regs = [[0u32; 16], [0x0101_0101u32; 16]];
        regs[1][15] = 0x0000_8000;
        let base = Tripwire {
            shadow: [false, true, true, true, true, true],
            ..Tripwire::default()
        };
        let (mut plain, mut all) = (0u64, 0u64);
        for op in sweep() {
            all += 1;
            if !arm_plain(op) {
                continue;
            }
            plain += 1;
            for nzcv in 0u32..16 {
                for mode in [0x10u32, 0x12, 0x13] {
                    for r in &regs {
                        let mut t = base.clone();
                        t.arm(op, (nzcv << 28) | mode, r, 0x100, 7);
                        let mut want = base.clone();
                        want.n_arm += 1;
                        assert_eq!(t, want, "op {op:08X} cpsr {:08X}", (nzcv << 28) | mode);
                    }
                }
            }
        }
        // `BX`, `MRS` of the CPSR, data processing with S, single transfers off the PC without write-back
        for op in [
            0xE12F_FF1Eu32,
            0xE10F_0000,
            0xE1B0_0000,
            0xE250_1001,
            0xE59F_0010,
            0xE59F_0000,
        ] {
            assert!(arm_plain(op), "{op:08X}");
        }
        // and the forms that hit or move the taint are not
        for op in [
            0xE10F_F000u32,
            0xE14F_0000,
            0xE1B0_F000,
            0xE5BF_0004,
            0xE58F_F000,
            0xE0100091,
            0xE8FD_8000,
        ] {
            assert!(!arm_plain(op), "{op:08X}");
        }
        assert!(plain * 2 > all, "{plain} of {all}");
    }
}
