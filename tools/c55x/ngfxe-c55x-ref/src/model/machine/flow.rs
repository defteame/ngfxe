// SPDX-License-Identifier: MPL-2.0

//! The stacks (SPRU371F chapter 4): a stack word's address and its read, a call's context save,
//! `return`, `return_int` (the loop context a return restores), the `reset` instruction.

use super::*;

/// A loop context a return restores (from the stacks, or CFCT on the fast return): a block-repeat code SPRU371F Table
/// 2-11 defines (0 none, 2 and 3 level 0, 7, 8 and 9 both levels), the conditional-repeat bit only with the
/// single-repeat bit; bits 5-4, which the table leaves unused, dropped \[S\]. Any other value is one no call or
/// interrupt saves, whose meaning the sources do not give: the return stops, as the core does.
fn restored(ctx: u8, pc: u32) -> Result<u8, Stop> {
    let undef = |what: &'static str| Stop::Unspecified { pc, what };
    if !matches!(ctx & 0x0F, 0 | 2 | 3 | 7 | 8 | 9) {
        return Err(undef(
            "a return restoring a block-repeat code SPRU371F Table 2-11 does not define",
        ));
    }
    if ctx & 0x40 != 0 && ctx & 0x80 == 0 {
        return Err(undef(
            "a return restoring a conditional single repeat without a single repeat",
        ));
    }
    Ok(ctx & !0x30)
}

impl Reference {
    /// A stack word's data address (`Rev2`: SPH's page; `Lead3Mdp`: page 0 \[R\]); the MMR block stops (SPRU371F
    /// Table 6-20).
    pub(super) fn stack_addr(&self, st: &MachineState, p: u16) -> Result<u32, Stop> {
        let page = match self.cfg.model {
            PageModel::Rev2 => u32::from(st.sph & 0x7F),
            PageModel::Lead3Mdp => 0,
        };
        let a = page << 16 | u32::from(p);
        if crate::model::ctx::mmr_offset(&self.cfg, a).is_some() {
            return Err(Stop::Unspecified {
                pc: st.pc,
                what: "a stack access to the MMR block (SPRU371F Table 6-20)",
            });
        }
        Ok(a)
    }

    /// A stack word as memory holds it before the packet's writes: a return reads the stack before a parallel store's
    /// write phase (SPRU371F §1.4) \[C\], so `*AR1 = T0 || return` with AR1 at the stack's top returns to the word it
    /// found, not to T0 (the packet's pending store).
    fn pop(&self, st: &MachineState, p: u16) -> Result<u16, Stop> {
        let a = self.stack_addr(st, p)?;
        Ok(self.mem.data_word(a))
    }

    /// A call's context save (SPRU371F §§4.4.1, 4.4.3).
    pub(super) fn call(&self, st: &mut MachineState, w: &mut Writes, ret: u32) -> Result<(), Stop> {
        let (hi, lo) = if st.stack_mode == 0 {
            (
                u16::from(st.cfct) << 8 | ((st.reta >> 16) & 0xFF) as u16,
                st.reta as u16,
            )
        } else {
            (u16::from(st.loop_ctx) << 8 | ((ret >> 16) & 0xFF) as u16, ret as u16)
        };
        let (ssp, sp) = (st.ssp.wrapping_sub(1), st.sp.wrapping_sub(1));
        w.mem.push((Loc::Data(self.stack_addr(st, ssp)?), hi));
        w.mem.push((Loc::Data(self.stack_addr(st, sp)?), lo));
        st.ssp = ssp;
        st.sp = sp;
        if st.stack_mode == 0 {
            st.reta = ret & 0xFF_FFFF;
            st.cfct = st.loop_ctx;
        }
        // The mutation tests' CallKeepsLoop (the `faults` feature only): the context kept
        if !self.cfg.fault(Fault::CallKeepsLoop) {
            st.loop_ctx = 0;
        }
        Ok(())
    }

    /// `return` (SPRU375G p. 5-372; SPRU371F §4.4).
    pub(super) fn ret(&self, st: &mut MachineState) -> Result<(), Stop> {
        let hi = self.pop(st, st.ssp)?;
        let lo = self.pop(st, st.sp)?;
        if st.stack_mode == 0 {
            st.pc = st.reta;
            st.loop_ctx = restored(st.cfct, st.pc)?;
            st.cfct = (hi >> 8) as u8;
            st.reta = u32::from(hi & 0xFF) << 16 | u32::from(lo);
        } else {
            st.loop_ctx = restored((hi >> 8) as u8, st.pc)?;
            st.pc = u32::from(hi & 0xFF) << 16 | u32::from(lo);
        }
        st.ssp = st.ssp.wrapping_add(1);
        st.sp = st.sp.wrapping_add(1);
        Ok(())
    }

    /// `return_int` (SPRU375G p. 5-374): the return address and loop context, then DBSTAT, ST1, ST0 bits 15-9, ST2.
    pub(super) fn reti(&self, st: &mut MachineState) -> Result<(), Stop> {
        let model = self.cfg.model;
        let (ssp, sp) = (st.ssp, st.sp);
        let hi = self.pop(st, ssp)?;
        let lo = self.pop(st, sp)?;
        let dbstat = self.pop(st, ssp.wrapping_add(1))?;
        let st1 = self.pop(st, sp.wrapping_add(1))?;
        let st0 = self.pop(st, ssp.wrapping_add(2))?;
        let st2 = self.pop(st, sp.wrapping_add(2))?;
        if st.stack_mode == 0 {
            st.pc = st.reta;
            st.loop_ctx = restored(st.cfct, st.pc)?;
            st.cfct = (hi >> 8) as u8;
            st.reta = u32::from(hi & 0xFF) << 16 | u32::from(lo);
        } else {
            st.loop_ctx = restored((hi >> 8) as u8, st.pc)?;
            st.pc = u32::from(hi & 0xFF) << 16 | u32::from(lo);
        }
        st.dbstat = dbstat;
        st.st[1] = st1;
        st.st[0] = (st.st[0] & 0x01FF) | (st0 & 0xFE00);
        let keep2 =
            !status::writable(model, 2) & !place(model, Flag::Dbgm).map_or(0, |(r, b)| if r == 2 { 1 << b } else { 0 });
        let (fm, fv) = status::fixed_read(model, 2);
        st.st[2] = ((st.st[2] & keep2) | (st2 & !keep2)) & !fm | fv;
        st.ssp = ssp.wrapping_add(3);
        st.sp = sp.wrapping_add(3);
        st.intm_lag = 0;
        Ok(())
    }

    /// The `reset` instruction (SPRU375G p. 5-413, Table 5-5; SPRU371F §5.5.2): ST0-ST2 to their reset values (ST0's
    /// DP field and so DP 15-7 cleared), IFR0/IFR1 cleared, T2 cleared (`Rev2`, through ASM), no context save \[S\],
    /// the loop context cleared \[S\], then the reset ISR through the current IVPD with the stack configuration re-read
    /// as the hardware reset reads it ([`stack_config`]).
    pub(super) fn soft_reset(&self, st: &mut MachineState) -> Result<(), Stop> {
        let model = self.cfg.model;
        let s = status::sw_reset(model);
        st.st[0] = s[0];
        st.st[1] = s[1];
        st.st[2] = s[2];
        st.dp &= 0x7F;
        st.ifr = [0, 0];
        if model == PageModel::Rev2 {
            st.t[2] = 0;
        }
        st.intm_lag = 0;
        st.loop_ctx = 0;
        st.xcc = 0;
        self.enter_reset_vector(st)
    }
}
