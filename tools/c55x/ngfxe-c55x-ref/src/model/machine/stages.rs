// SPDX-License-Identifier: MPL-2.0

//! The packet's address stage: a condition code evaluated (the conditional repeat), the members'
//! operands resolved and the pointer modifications, SP and SSP moved, the address-stage rows run.

use super::*;

impl Reference {
    /// Evaluates a condition code on `st` (the conditional repeat).
    pub(super) fn eval_cond(
        &self,
        st: &MachineState,
        log: &mut Log,
        code: u32,
        pc: u32,
        next: u32,
    ) -> Result<bool, Stop> {
        let insn = RawInsn {
            row: crate::shared::RowId(1),
            len: 0,
            fields: crate::shared::Fields::new(),
        };
        let ops = Ops::default();
        let mut c = Ctx {
            cfg: &self.cfg,
            st,
            mem: &self.mem,
            insn: &insn,
            ops: &ops,
            pc,
            next,
            phase: Phase::X,
            log,
        };
        sem::cond(&mut c, code)
    }

    /// The address stage of a packet's members against `pre` (`at` = the packet's address and the next one's): the
    /// operands resolved, the pointer modifications and the address-stage rows logged; a member that ran whole in
    /// this stage loses its execute stage.
    pub(super) fn address_stage(
        &self,
        pre: &MachineState,
        members: &mut [Member],
        qual: Qual,
        at: (u32, u32),
        logs: &mut [Log],
        ops: &mut [Ops],
    ) -> Result<(), Stop> {
        let (pc, next) = at;
        for (i, m) in members.iter_mut().enumerate() {
            if !m.ad {
                continue;
            }
            ops[i] = self.resolve(pre, m, qual, pc)?;
            for (k, p) in [ops[i].smem, ops[i].x, ops[i].y, ops[i].c].into_iter().enumerate() {
                let Some(p) = p else { continue };
                if let Some((r, v)) = p.ptr {
                    // the delta register's L3-DUAL-ONE-MOD [D] (adopted): under the Lead3 an Xmem and a Ymem that leave
                    // one auxiliary register at one value move it once -- both address units write the one result they
                    // computed; v4's circular FIR is the FIR of its taps only so. A soft-dual packet's Xmem (its first
                    // member's operand) and Ymem (its second's) likewise (`L3-SD-MEM`): the second's write of the value
                    // the first's writes is that one write; two values are one register written twice in the address
                    // phase, which stops below
                    let xmem = match k {
                        2 => ops[i].x,
                        0 if i == 1 && m.soft.is_some() => ops[0].smem,
                        _ => None,
                    };
                    let once = self.cfg.model == PageModel::Lead3Mdp
                        && matches!(r, Reg::Ar(_))
                        && xmem.and_then(|x| x.ptr) == Some((r, v));
                    if once {
                        continue;
                    }
                    logs[i].regs.push(Wr {
                        reg: r,
                        mask: 0xFFFF,
                        value: u64::from(v),
                        phase: Phase::Ad,
                    });
                }
            }
            // a stack instruction moves SP (and SSP) here, whether its execute stage runs or not: SPRU371F Figure 1-7
            // lists "SP during pushes and pops" among the address phase's registers [C], and "operations performed in
            // the address phase are always executed" under `if (cond) execute(D_unit)` (SPRU375G p. 5-163), so a false
            // execute(D_unit) and a failing conditional repeat's iterations move them too. SSP moves only for
            // `popboth()`/`pshboth()` and in the 32-bit configuration -- revision 2's: under the Lead3 those rows stop
            // as delta rows and no reset selects that configuration, so its pushes and pops move SP alone (`L3-STACK`)
            if let Some((d, both)) = sem::stack_step(m.insn.row.0) {
                logs[i].regs.push(Wr {
                    reg: Reg::Sp,
                    mask: 0xFFFF,
                    value: u64::from(pre.sp.wrapping_add(d as u16)),
                    phase: Phase::Ad,
                });
                if both || pre.stack_mode == 2 {
                    logs[i].regs.push(Wr {
                        reg: Reg::Ssp,
                        mask: 0xFFFF,
                        value: u64::from(pre.ssp.wrapping_add(d as u16)),
                        phase: Phase::Ad,
                    });
                }
            }
            let swap = if m.insn.row.0 == 132 {
                field(&m.insn, Sym::KUns)
            } else {
                0
            };
            if sem::stage(m.insn.row.0, swap) == Stage::Ad {
                let mut c = Ctx {
                    cfg: &self.cfg,
                    st: pre,
                    mem: &self.mem,
                    insn: &m.insn,
                    ops: &ops[i],
                    pc,
                    next,
                    phase: Phase::Ad,
                    log: &mut logs[i],
                };
                sem::run(&mut c)?;
                m.x = false;
            }
        }
        Ok(())
    }

    /// Resolves a member's operands against `st`.
    fn resolve(&self, st: &MachineState, m: &Member, qual: Qual, pc: u32) -> Result<Ops, Stop> {
        let row = m.insn.row.0;
        let plan = sem::plan(row);
        let undef = |what: &'static str| Stop::Unspecified { pc, what };
        let mut ops = Ops { qual, ..Ops::default() };
        let arms = flag(self.cfg.model, st, Flag::Arms);
        let mut indirect = plan.dual.is_some() || plan.cmem.is_some();
        if let Some(acc) = plan.smem {
            // a soft-dual packet's Xmem or Ymem: a dual AR indirect operand with Table 6-2's MMM codes, ARMS changing
            // none (SPRU375G §3.4.2: "the ARMS status bit does not affect the set of dual AR indirect operands" [C];
            // `L3-SD-MEM`); otherwise the operand byte as the row reads it alone
            let mode = match m.soft {
                Some((ar, md)) => Mode::Ar(ar, addr::decode_dual(md)),
                None => addr::decode_smem(field(&m.insn, Sym::Smem) as u8, arms),
            };
            indirect |= matches!(mode, Mode::Ar(..) | Mode::Cdp(_));
            if row == 393 && !matches!(mode, Mode::Ar(..)) {
                return Err(undef(
                    "if (ARn_mod != #0) goto with an addressing byte that is not AR indirect",
                ));
            }
            let ext = m
                .insn
                .fields
                .as_slice()
                .iter()
                .find(|(s, _)| matches!(s, Sym::Ext16 | Sym::Ext24))
                .map_or(0, |(_, v)| *v);
            ops.smem = Some(addr::resolve(st, &self.cfg, mode, ext, acc, qual).map_err(undef)?);
        }
        if (qual.linear || qual.circular) && !indirect {
            return Err(Stop::Illegal {
                pc,
                what: "linear() or circular() on an instruction with no indirect operand (SPRU375G pp. 5-87, 5-175)",
            });
        }
        if let Some(acc) = plan.dual {
            // readport() reaches a read Xmem, writeport() a written Ymem (SPRU375G p. 5-328); mmap() only DP-direct
            let qx = Qual {
                port: qual.port && !qual.port_write,
                mmap: false,
                ..qual
            };
            let qy = Qual {
                port: qual.port && qual.port_write,
                mmap: false,
                ..qual
            };
            let (xa, xm) = (field(&m.insn, Sym::XAr) as u8, field(&m.insn, Sym::XMod) as u8);
            let (ya, ym) = (field(&m.insn, Sym::YAr) as u8, field(&m.insn, Sym::YMod) as u8);
            ops.x = Some(addr::resolve(st, &self.cfg, Mode::Ar(xa, addr::decode_dual(xm)), 0, acc, qx).map_err(undef)?);
            // The mutation tests' DualOrder (the `faults` feature only): Ymem's address from the state Xmem's
            // modification leaves
            let moved;
            let sy = match ops.x.and_then(|x| x.ptr) {
                Some((Reg::Ar(n), v)) if self.cfg.fault(Fault::DualOrder) => {
                    let mut s = st.clone();
                    s.ar[usize::from(n & 7)] = v;
                    moved = s;
                    &moved
                }
                _ => st,
            };
            ops.y = Some(addr::resolve(sy, &self.cfg, Mode::Ar(ya, addr::decode_dual(ym)), 0, acc, qy).map_err(undef)?);
        }
        if let Some(acc) = plan.cmem {
            let q = Qual {
                port: false,
                mmap: false,
                ..qual
            };
            let mm = field(&m.insn, Sym::Cmem) as u8;
            ops.c = Some(addr::resolve(st, &self.cfg, Mode::Cdp(addr::decode_cmem(mm)), 0, acc, q).map_err(undef)?);
        }
        Ok(ops)
    }
}
