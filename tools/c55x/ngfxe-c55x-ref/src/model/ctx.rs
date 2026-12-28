// SPDX-License-Identifier: MPL-2.0

//! What one instruction's semantics sees and writes.
//!
//! **Read-before-write, per phase** (SPRU375G §2.2: "a particular register or memory location can only be written once
//! per pipeline phase"): a packet runs in two stages. The address stage resolves both members' operands and runs the
//! address-phase instructions (those whose pipeline column is `AD` in SPRU375G chapter 5) against the state before the
//! packet; their writes (pointer modifications included) are then applied. The execute stage runs the other
//! instructions against that state, and their writes, then the memory writes (the write phase), are applied last. So a
//! member never sees its partner's execute-phase writes, and every member sees both members' address-phase writes [S:
//! the pipeline's phase order, SPRU371F §1.7]. The same register (or status bit, or memory word) written twice in one
//! phase — by one member or by both — stops as `Unspecified` ("the value of that status bit becomes undefined",
//! SPRU375G p. 2-4), but for the delta register's rows: under the Lead3 a status bit both members write takes the
//! second member's value (`L3-PAIR-STATUS` \[S\]), on revision 2 CARRY does (`R2-PAIR-CARRY` \[S\]), and under the
//! Lead3 a data word both write with one value is written once (`L3-PAIR-ONE-WORD` \[D\]).

use alloc::vec::Vec;

use crate::fault::Fault;
use crate::model::addr::{Qual, Resolved, Target};
use crate::model::alu::Modes;
use crate::model::config::Config;
use crate::model::mmr;
use crate::model::regs::{self, Reg};
use crate::model::status::{self, Flag, place};
use crate::shared::{MachineState, Memory, PageModel, RawInsn, Stop, Sym};

/// The pipeline phase of a write.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Phase {
    /// The address phase.
    Ad,
    /// The execute phase.
    X,
    /// The write phase (stores, and the registers stores reach through the MMR map).
    W,
}

/// One register write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wr {
    /// The register.
    pub reg: Reg,
    /// The bits written.
    pub mask: u64,
    /// Their values.
    pub value: u64,
    /// The phase.
    pub phase: Phase,
}

/// Where a memory write goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Loc {
    /// A data word (not an MMR).
    Data(u32),
    /// An I/O word.
    Io(u16),
}

/// A control-flow effect, applied after the packet's writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flow {
    /// A branch.
    Goto(u32),
    /// A call.
    Call(u32),
    /// `return`.
    Return,
    /// `return_int`.
    ReturnInt,
    /// `intr(k5)` (true: sets INTM) or `trap(k5)` (false).
    Intr(u8, bool),
    /// `reset`.
    SoftReset,
    /// `idle`.
    Idle,
    /// A single repeat: the count loaded into RPTC.
    Repeat(u16),
    /// `while (cond && (RPTC < k8)) repeat`: the condition field and k8.
    RepeatCond(u8, u8),
    /// A block repeat: the last instruction's address and whether it is local.
    Block(u32, bool),
    /// An execute-conditionally: its form (true = `AD_unit`) and the condition's value.
    Xcc(bool, bool),
}

/// One member's writes.
#[derive(Clone, Debug, Default)]
pub struct Log {
    /// Register writes.
    pub regs: Vec<Wr>,
    /// Memory writes.
    pub mem: Vec<(Loc, u16)>,
    /// The control-flow effect.
    pub flow: Option<Flow>,
    /// A store reached ST1 through its protected alias (0x07): the ASM/T2 coupling applies (`Rev2`).
    pub st1_alias: bool,
    /// The instruction read a word of I/O space through its port qualifier ([`port_direction`] judges it).
    pub io_read: core::cell::Cell<bool>,
    /// The instruction wrote an MMR through a memory operand (a soft-dual's Xmem's or Ymem's write: `L3-SD-UNDECIDED`
    /// (8)).
    pub mmr_write: bool,
    /// The instruction read an MMR through an operand whose bus reaches none ([`Ops::bus_error`]).
    pub bus_error: core::cell::Cell<bool>,
}

/// The port qualifiers' directions, judged per instruction once it ran: `readport()` may qualify "any instruction
/// making a word single data memory access Smem or Xmem that is used in a read operation", `writeport()` one "used in a
/// write operation" (SPRU375G p. 5-328) \[C\]. An instruction that reads and writes its operand (`Smem = Smem | k16`,
/// `cbit(Smem, src)`) is both, so either qualifier moves both accesses to I/O space -- the firmware's `OR #k16`
/// read-modify-writes of I/O ports carry `writeport()` on every build \[D\]; a load under `writeport()` and a store
/// under `readport()` are no form the page allows: illegal.
///
/// # Errors
/// [`Stop::Illegal`] for a qualifier against the instruction's direction.
pub fn port_direction(ops: &Ops, log: &Log, pc: u32) -> R {
    if !ops.qual.port {
        return Ok(());
    }
    let io_write = log.mem.iter().any(|(l, _)| matches!(l, Loc::Io(_)));
    if ops.qual.port_write && log.io_read.get() && !io_write {
        return Err(Stop::Illegal {
            pc,
            what: "a read through writeport() by an instruction that writes nothing there (SPRU375G p. 5-328)",
        });
    }
    if !ops.qual.port_write && io_write && !log.io_read.get() {
        return Err(Stop::Illegal {
            pc,
            what: "a write through readport() by an instruction that reads nothing there (SPRU375G p. 5-328)",
        });
    }
    Ok(())
}

/// The resolved operands of one instruction.
#[derive(Clone, Copy, Debug, Default)]
pub struct Ops {
    /// The addressing-byte operand (Smem, Lmem, Baddr, `mar`).
    pub smem: Option<Resolved>,
    /// Xmem.
    pub x: Option<Resolved>,
    /// Ymem.
    pub y: Option<Resolved>,
    /// Cmem.
    pub c: Option<Resolved>,
    /// The qualifiers.
    pub qual: Qual,
    /// The addressing-byte operand is a soft-dual's Ymem at an MMR: a word read of it is a bus error
    /// (`L3-SD-YMEM-MMR`).
    pub bus_error: bool,
}

/// The context of one instruction in one stage.
pub struct Ctx<'a> {
    /// The configuration.
    pub cfg: &'a Config,
    /// The state this stage reads.
    pub st: &'a MachineState,
    /// Memory before the packet.
    pub mem: &'a Memory,
    /// The instruction.
    pub insn: &'a RawInsn,
    /// Its operands.
    pub ops: &'a Ops,
    /// The packet's address.
    pub pc: u32,
    /// The address after the packet.
    pub next: u32,
    /// The phase this stage's register writes carry.
    pub phase: Phase,
    /// The writes.
    pub log: &'a mut Log,
}

/// A stop the semantics raise.
pub type R<T = ()> = Result<T, Stop>;

impl Ctx<'_> {
    /// The row.
    #[must_use]
    pub fn row(&self) -> u16 {
        self.insn.row.0
    }

    /// The `nth` field with symbol `sym` (0-based); a row without it is a table error and panics.
    #[must_use]
    pub fn f(&self, sym: Sym, nth: usize) -> u32 {
        self.insn
            .fields
            .as_slice()
            .iter()
            .filter(|(s, _)| *s == sym)
            .nth(nth)
            .map(|(_, v)| *v)
            .unwrap_or_else(|| panic!("row {} has no field {sym:?} #{nth}", self.row()))
    }

    /// The field if present.
    #[must_use]
    pub fn fo(&self, sym: Sym, nth: usize) -> Option<u32> {
        self.insn
            .fields
            .as_slice()
            .iter()
            .filter(|(s, _)| *s == sym)
            .nth(nth)
            .map(|(_, v)| *v)
    }

    /// An `Unspecified` stop.
    #[must_use]
    pub fn undef(&self, what: &'static str) -> Stop {
        Stop::Unspecified { pc: self.pc, what }
    }

    /// The page model.
    #[must_use]
    pub fn model(&self) -> PageModel {
        self.cfg.model
    }

    /// A status flag (0 when the layout lacks it).
    #[must_use]
    pub fn flag(&self, f: Flag) -> bool {
        status::flag(self.cfg.model, self.st, f)
    }

    /// The mode bits.
    #[must_use]
    pub fn modes(&self) -> Modes {
        Modes {
            m40: self.flag(Flag::M40),
            satd: self.flag(Flag::Satd),
            sxmd: self.flag(Flag::Sxmd),
            c54cm: self.flag(Flag::C54cm),
            frct: self.flag(Flag::Frct),
            rdm: self.flag(Flag::Rdm),
            smul: self.flag(Flag::Smul),
            sata: self.flag(Flag::Sata),
            c16: self.flag(Flag::C16),
            carry: self.flag(Flag::Carry),
        }
    }

    /// A register's value.
    #[must_use]
    pub fn reg(&self, r: Reg) -> u64 {
        regs::get(self.st, r)
    }

    /// ACn.
    #[must_use]
    pub fn ac(&self, n: u32) -> u64 {
        self.st.ac[(n & 3) as usize]
    }

    /// Tn.
    #[must_use]
    pub fn t(&self, n: u32) -> u16 {
        self.st.t[(n & 3) as usize]
    }

    /// The 16 LSBs of a register (an accumulator's bits 15-0).
    #[must_use]
    pub fn r16(&self, r: Reg) -> u16 {
        self.reg(r) as u16
    }

    /// Writes all of `r`.
    pub fn set(&mut self, r: Reg, v: u64) {
        let mask = r.full();
        self.set_mask(r, mask, v);
    }

    /// Writes `r`'s bits under `mask`.
    pub fn set_mask(&mut self, r: Reg, mask: u64, v: u64) {
        let phase = self.phase;
        self.log.regs.push(Wr {
            reg: r,
            mask: mask & r.full(),
            value: v & mask & r.full(),
            phase,
        });
    }

    /// Writes a status flag (ignored when the layout lacks it).
    pub fn set_flag(&mut self, f: Flag, on: bool) {
        if let Some((r, b)) = place(self.cfg.model, f) {
            self.set_mask(Reg::St(r as u8), 1 << b, u64::from(on) << b);
        }
    }

    /// Sets ACOVn (an overflow; a clear flag is never written by an arithmetic result).
    pub fn acov(&mut self, n: u32, ovf: bool) {
        // The mutation tests' AcovIndex (the `faults` feature only): the neighbour's flag
        let n = if self.cfg.fault(Fault::AcovIndex) { n ^ 1 } else { n };
        if ovf {
            self.set_flag(Flag::Acov((n & 3) as u8), true);
        }
    }

    /// Writes ACn (40 bits).
    pub fn set_ac(&mut self, n: u32, v: u64) {
        self.set(Reg::Ac((n & 3) as u8), v);
    }

    /// Writes a 16-bit register. T2 carries the ASM coupling when C54CM = 1 (`Rev2`, SPRU371F §2.10.2.1: "whenever
    /// T2 is loaded, the five least significant bits are copied to ASM").
    pub fn set16(&mut self, r: Reg, v: u16) {
        self.set(r, u64::from(v));
        if r == Reg::T(2) && self.cfg.model == PageModel::Rev2 && self.flag(Flag::C54cm) {
            self.set_mask(Reg::St(1), 0x1F, u64::from(v & 0x1F));
        }
    }

    /// Writes an `FDDD` register: an accumulator gets the 40-bit value, the others its 16 LSBs.
    pub fn set_dst(&mut self, r: Reg, v: u64) {
        match r {
            Reg::Ac(_) => self.set(r, v),
            _ => self.set16(r, v as u16),
        }
    }

    /// Records a control-flow effect.
    ///
    /// # Errors
    /// When the instruction already has one (a table error).
    pub fn flow(&mut self, f: Flow) -> R {
        if self.log.flow.is_some() {
            return Err(self.undef("two control-flow effects in one instruction"));
        }
        self.log.flow = Some(f);
        Ok(())
    }

    /// The addressing-byte operand's resolution.
    ///
    /// # Errors
    /// Never for a row with an addressing byte (the stages resolve it first).
    pub fn smem(&self) -> R<Resolved> {
        self.ops.smem.ok_or_else(|| self.undef("no Smem operand resolved"))
    }

    /// Is a data address an MMR under this configuration?
    #[must_use]
    pub fn mmr_of(&self, a: u32) -> Option<u8> {
        mmr_offset(self.cfg, a)
    }

    /// RPTC (MMR 44h) accessed by a packet a single repeat repeats (CFCT's bit 7 set before it): the counter "must not
    /// be accessed when it is being decremented in the repeat single mechanism" (SPRU375G pp. 5-361, 5-363, 5-365,
    /// 5-368, 5-369; the conditional repeat's is the same counter \[S\]), and what such an access reads or leaves no
    /// page says \[U\]; the core stops too. The Lead3 reads it: the iterations left after this one (`L3-RPTC-READ`
    /// \[S\]), which is what the packet's state holds.
    fn rptc_in_repeat(&self, off: u8, write: bool) -> R {
        if off == 0x44 && self.st.loop_ctx & 0x80 != 0 && (write || self.cfg.model == PageModel::Rev2) {
            return Err(self.undef(
                "RPTC accessed by the instruction a single repeat repeats (SPRU375G p. 5-361: \"must not be accessed \
                 when it is being decremented\")",
            ));
        }
        Ok(())
    }

    /// Reads a 16-bit word at `t` (data, MMR or I/O).
    ///
    /// # Errors
    /// An unknown MMR; RPTC under a single repeat; a register-bit target. A read of I/O space is noted for
    /// [`port_direction`].
    pub fn rd(&self, t: Target) -> R<u16> {
        match t {
            Target::Data(a) => match self.mmr_of(a) {
                Some(_) if self.ops.bus_error && self.ops.smem.is_some_and(|s| s.target == t) => {
                    // the C bus reaches no MMR (SPRU371F Table 6-20): the bus error, and no value the documents
                    // assure; 0, as the core gives [S]
                    self.log.bus_error.set(true);
                    Ok(0)
                }
                Some(off) => {
                    self.rptc_in_repeat(off, false)?;
                    mmr::read(self.st, self.cfg.model, off).ok_or(Stop::UnknownMmr { pc: self.pc, addr: a })
                }
                None => Ok(self.mem.data_word(a)),
            },
            Target::Io(a) => {
                self.log.io_read.set(true);
                Ok(self.mem.io_word(u32::from(a)))
            }
            Target::Bit(_) => Err(self.undef("a word access through a bit address")),
        }
    }

    /// Writes a 16-bit word at `t`.
    ///
    /// # Errors
    /// An unknown MMR; RPTC under a single repeat; a register-bit target.
    pub fn wr(&mut self, t: Target, v: u16) -> R {
        match t {
            Target::Data(a) => match self.mmr_of(a) {
                Some(off) => {
                    self.rptc_in_repeat(off, true)?;
                    self.log.mmr_write = true;
                    let ws = mmr::write(self.st, self.cfg.model, off, v).map_err(|e| match e {
                        mmr::WriteError::Unknown => Stop::UnknownMmr { pc: self.pc, addr: a },
                        mmr::WriteError::ReadOnly => {
                            self.undef("a write to MMR 37h, a read-only word under the Lead3 (L3-MMR-37) [S]")
                        }
                    })?;
                    for w in ws {
                        self.log.regs.push(Wr {
                            reg: w.reg,
                            mask: w.mask,
                            value: w.value,
                            phase: Phase::W,
                        });
                        if w.reg == Reg::T(2) && self.cfg.model == PageModel::Rev2 && self.flag(Flag::C54cm) {
                            self.log.regs.push(Wr {
                                reg: Reg::St(1),
                                mask: 0x1F,
                                value: u64::from(v & 0x1F),
                                phase: Phase::W,
                            });
                        }
                    }
                    if self.cfg.model == PageModel::Rev2 && off == 0x07 {
                        self.log.st1_alias = true;
                    }
                    if off == 0x39 {
                        // an instruction that loads BRC1 loads BRS1 too (SPRU371F Table 2-2 note 3)
                        self.log.regs.push(Wr {
                            reg: Reg::Brs1,
                            mask: 0xFFFF,
                            value: u64::from(v),
                            phase: Phase::W,
                        });
                    }
                    Ok(())
                }
                None => {
                    self.log.mem.push((Loc::Data(a & 0x7F_FFFF), v));
                    Ok(())
                }
            },
            Target::Io(a) => {
                self.log.mem.push((Loc::Io(a), v));
                Ok(())
            }
            Target::Bit(_) => Err(self.undef("a word access through a bit address")),
        }
    }

    /// Reads a long word: (MSW at the address, LSW at its partner) as `MSW << 16 | LSW`.
    ///
    /// # Errors
    /// As [`Ctx::rd`]; an I/O target (long words are data-space only, SPRU375G Table 3-1).
    pub fn rd32(&self, t: Target) -> R<u32> {
        match t {
            Target::Data(a) => {
                let hi = self.rd(Target::Data(a))?;
                let lo = self.rd(Target::Data(crate::model::addr::lsw_addr(a)))?;
                Ok(u32::from(hi) << 16 | u32::from(lo))
            }
            _ => Err(self.undef("a long-word access outside data space")),
        }
    }

    /// Writes a long word.
    ///
    /// # Errors
    /// As [`Ctx::rd32`].
    pub fn wr32(&mut self, t: Target, v: u32) -> R {
        match t {
            Target::Data(a) => {
                self.wr(Target::Data(a), (v >> 16) as u16)?;
                self.wr(Target::Data(crate::model::addr::lsw_addr(a)), v as u16)
            }
            _ => Err(self.undef("a long-word access outside data space")),
        }
    }

    /// Reads the Smem operand.
    ///
    /// # Errors
    /// As [`Ctx::rd`].
    pub fn rd_smem(&self) -> R<u16> {
        let t = self.smem()?.target;
        self.rd(t)
    }

    /// Writes the Smem operand.
    ///
    /// # Errors
    /// As [`Ctx::wr`].
    pub fn wr_smem(&mut self, v: u16) -> R {
        let t = self.smem()?.target;
        self.wr(t, v)
    }

    /// Reads the Lmem operand.
    ///
    /// # Errors
    /// As [`Ctx::rd32`].
    pub fn rd_lmem(&self) -> R<u32> {
        let t = self.smem()?.target;
        self.rd32(t)
    }

    /// Writes the Lmem operand.
    ///
    /// # Errors
    /// As [`Ctx::wr32`].
    pub fn wr_lmem(&mut self, v: u32) -> R {
        let t = self.smem()?.target;
        self.wr32(t, v)
    }

    /// Is `t` an MMR?
    fn is_mmr(&self, t: Target) -> bool {
        matches!(t, Target::Data(a) if self.mmr_of(a).is_some())
    }

    /// Reads Xmem / Ymem / Cmem. The buses that carry a Ymem read (CAB) and a Cmem read (BAB) cannot reach the MMRs
    /// (SPRU371F Table 6-20: a bus-error interrupt, after which "the functionality of the instruction ... cannot be
    /// assured"): a stop, but for a Ymem under `Rev2`, which raises the bus error and reads 0 \[S\] (the delta
    /// register's `R2-YMEM-MMR` \[D\]).
    ///
    /// # Errors
    /// An operand the row lacks; an MMR on those buses; as [`Ctx::rd`].
    pub fn rd_op(&self, which: u8) -> R<u16> {
        let r = match which {
            b'x' => self.ops.x,
            b'y' => self.ops.y,
            _ => self.ops.c,
        }
        .ok_or_else(|| self.undef("a dual operand not resolved"))?;
        if which != b'x' && self.is_mmr(r.target) {
            if which == b'y' && self.cfg.model == PageModel::Rev2 {
                self.log.bus_error.set(true);
                return Ok(0);
            }
            return Err(self.undef("a Ymem or Cmem read of an MMR (a bus error, SPRU371F Table 6-20)"));
        }
        self.rd(r.target)
    }

    /// Writes Xmem / Ymem. A dual write's Xmem (FAB) cannot reach the MMRs (SPRU371F Table 6-20): a stop.
    ///
    /// # Errors
    /// As [`Ctx::rd_op`].
    pub fn wr_op(&mut self, which: u8, v: u16) -> R {
        let r = match which {
            b'x' => self.ops.x,
            b'y' => self.ops.y,
            _ => self.ops.c,
        }
        .ok_or_else(|| self.undef("a dual operand not resolved"))?;
        if which == b'x' && self.is_mmr(r.target) {
            return Err(self.undef("a dual write's Xmem on an MMR (a bus error, SPRU371F Table 6-20)"));
        }
        self.wr(r.target, v)
    }
}

/// The MMR offset of data address `a` under `cfg`, if it is one: word offsets 00h-5Fh of page 0, or of every page
/// under the `mmr_every_page` knob.
#[must_use]
pub fn mmr_offset(cfg: &Config, a: u32) -> Option<u8> {
    let a = a & 0x7F_FFFF;
    let off = a & 0xFFFF;
    let in_page = a >> 16 == 0 || cfg.knobs.mmr_every_page;
    (in_page && off < 0x60).then_some(off as u8)
}
