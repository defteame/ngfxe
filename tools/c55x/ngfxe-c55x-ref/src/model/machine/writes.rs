// SPDX-License-Identifier: MPL-2.0

//! A packet's writes: two to one memory word in a step, the one-write-a-phase rule (and the Lead3's
//! `L3-PAIR-STATUS` and revision 2's `R2-PAIR-CARRY`), the register writes applied, the stack pointers loaded, the
//! effects that follow.

use super::*;

impl Writes {
    /// One memory word written twice by one boundary: an instruction's own writes, a call's or an interrupt's context
    /// save with the two stack tops at one word. "In the event of a dual data write to the same address, the result is
    /// undefined" (SPRU371F §1.6 note) \[C\]: the step stops. This reference checked a packet's instruction writes
    /// only; the core checks every write of a step.
    pub(super) fn twice(&self, pc: u32) -> Result<(), Stop> {
        for (i, a) in self.mem.iter().enumerate() {
            if self.mem[..i].iter().any(|b| b.0 == a.0) {
                return Err(Stop::Unspecified {
                    pc,
                    what: "one memory word written twice in one step (SPRU371F section 1.6: undefined)",
                });
            }
        }
        Ok(())
    }
}

/// The writes of one phase must not overlap (SPRU375G p. 2-3: "a particular register or memory location can only be
/// written once per pipeline phase") -- but the delta register's `L3-PAIR-STATUS` \[S\] (adopted): under the Lead3 a
/// status bit both members write in one phase ("the value of that status bit becomes undefined", SPRU374G §2.2) takes
/// the second member's value, [`apply`] writing in the members' order (family B's packet path runs
/// `SFTL AC0, #1 || SFTL AR1, #-1`, both halves writing CARRY); on revision 2 CARRY alone does (`R2-PAIR-CARRY` \[S\]);
/// ST0's DP field (DP's rule, [`side_effects`]), one member's own two writes and revision 2's other bits stay undefined.
pub(super) fn conflicts(model: PageModel, logs: &[Log], phase: Phase, pc: u32) -> Result<(), Stop> {
    let ws: Vec<(usize, Wr)> = logs
        .iter()
        .enumerate()
        .flat_map(|(m, l)| l.regs.iter().map(move |&w| (m, w)))
        .filter(|(_, w)| w.phase == phase)
        .collect();
    for (i, (ma, a)) in ws.iter().enumerate() {
        for (mb, b) in &ws[..i] {
            let both = a.mask & b.mask;
            if a.reg != b.reg || both == 0 {
                continue;
            }
            let stands = match model {
                PageModel::Lead3Mdp => {
                    matches!(a.reg, Reg::St(_)) && !(a.reg == Reg::St(0) && both & u64::from(status::DP_FIELD) != 0)
                }
                PageModel::Rev2 => {
                    place(model, Flag::Carry).is_some_and(|(n, bit)| a.reg == Reg::St(n as u8) && both == 1 << bit)
                }
            };
            let second_stands = ma != mb && stands;
            if !second_stands {
                return Err(Stop::Unspecified {
                    pc,
                    what: WRITTEN_TWICE,
                });
            }
        }
    }
    Ok(())
}

/// Applies register writes in order.
pub(super) fn apply(_model: PageModel, st: &mut MachineState, ws: &[Wr]) -> Result<(), Stop> {
    for w in ws {
        let old = regs::get(st, w.reg);
        regs::put(st, w.reg, (old & !w.mask) | (w.value & w.mask));
    }
    Ok(())
}

/// The stack pointers a packet's members load (the stack-initialisation gate, SPRU371F §5.5.1 note 2: interrupts
/// "remain disabled until the stack pointers are initialized by a software write to each pointer"): bit 0 SP, bit 1
/// SSP. A load counts -- a write whose destination is the pointer: a move, a pop or `popboth()` into it, an MMR
/// store -- and the pointer's own arithmetic does not: `SP = SP + K8`, the stack instructions' moves [S: the note names
/// initialisation, which an increment of an uninitialised pointer is not; the core's reading too, not every write].
pub(super) fn stack_loads(members: &[Member], logs: &[Log]) -> u8 {
    let mut out = 0u8;
    for (m, l) in members.iter().zip(logs) {
        let row = m.insn.row.0;
        let moves = sem::stack_step(row).is_some();
        for w in &l.regs {
            let own = row == 99 || (moves && w.phase == Phase::Ad);
            match w.reg {
                Reg::Sp if !own => out |= 1,
                Reg::Ssp if !own => out |= 2,
                _ => {}
            }
        }
    }
    out
}

/// The effects that follow a packet's writes: ST0's DP field and DP 15-7 kept one (SPRU371F §2.10.1.3); the ST1
/// protected alias's ASM into T2 (`Rev2`, C54CM = 1, §2.10.2.1); an instruction's write of 0 to BRC0 clearing BRAF in
/// the C54x-compatible mode (§2.10.2.2). The stack-initialisation gate is [`stack_loads`].
pub(super) fn side_effects(
    model: PageModel,
    pre: &MachineState,
    post: &mut MachineState,
    logs: &[Log],
    ad: &[Wr],
    late: &[Wr],
    pc: u32,
) -> Result<(), Stop> {
    let all = ad.iter().chain(late.iter());
    let mut st0_dp = false;
    let mut dp = false;
    let mut brc0_zero = false;
    for w in all {
        brc0_zero |= w.reg == Reg::Brc0 && w.mask & 0xFFFF == 0xFFFF && w.value & 0xFFFF == 0;
        match w.reg {
            Reg::St(0) if w.mask & u64::from(status::DP_FIELD) != 0 => st0_dp = true,
            Reg::Dp => dp = true,
            _ => {}
        }
    }
    if st0_dp && dp {
        return Err(Stop::Unspecified {
            pc,
            what: "DP and ST0's DP field written in one packet",
        });
    }
    if st0_dp {
        post.dp = (post.dp & 0x7F) | ((post.st[0] & status::DP_FIELD) << 7);
    } else {
        post.st[0] = (post.st[0] & !status::DP_FIELD) | (post.dp >> 7);
    }
    if brc0_zero && flag(model, pre, Flag::C54cm) {
        // "an instruction writes 0 to the block-repeat counter, BRC0. BRAF is automatically cleared one cycle later"
        set_flag(model, post, Flag::Braf, false);
    }
    if model == PageModel::Rev2 && flag(model, pre, Flag::C54cm) && logs.iter().any(|l| l.st1_alias) {
        let asm = post.st[1] & status::ASM_MASK;
        post.t[2] = crate::model::alu::sx(u64::from(asm), 5) as u16;
    }
    Ok(())
}
