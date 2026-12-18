// SPDX-License-Identifier: MPL-2.0

//! The boundary and its interrupts (SPRU371F chapter 5): a hardware reset, the requests latched, IDLE, NMI
//! or the highest-priority interrupt taken (its context saved, its vector read); INTM as acceptance sees
//! it and the INTM window's bookkeeping; the reset vector read; a program byte; IFR/IER's flags.

use super::*;

impl Reference {
    pub(super) fn step_in(&self, st: &mut MachineState, w: &mut Writes, lines: &Lines) -> Result<Outcome, Stop> {
        if lines.reset {
            self.hard_reset(st)?;
            return Ok(Outcome::Interrupt { vector: 0 });
        }
        st.ifr[0] |= lines.request[0] & 0xFFFC;
        st.ifr[1] |= lines.request[1] & 0x07FF;
        // a detected NMI waits until a boundary takes it (SPRS076O §3.5.2: "when NMI is activated, the interrupt is
        // always performed") [C], even one raised at a boundary that takes nothing
        st.nmi_pending |= lines.nmi;
        let enabled = |st: &MachineState| st.ifr[0] & st.ier[0] != 0 || st.ifr[1] & st.ier[1] != 0;
        if st.idle {
            if !(st.nmi_pending || enabled(st)) {
                return Ok(Outcome::Idle);
            }
            st.idle = false;
        }
        let gate = !self.cfg.knobs.stack_init_gate || st.stack_init == 3;
        if st.xcc & 0x80 == 0 && gate {
            if st.nmi_pending {
                st.nmi_pending = false;
                let at = st.pc;
                self.take(st, w, 1, true, at)?;
                w.twice(at)?;
                return Ok(Outcome::Interrupt { vector: 1 });
            }
            if !self.intm_seen(st)
                && let Some(v) = PRIORITY[2..].iter().copied().find(|&v| pending(st, v))
            {
                // The mutation tests' IfrNotCleared (the `faults` feature only): the flag left set
                if !self.cfg.fault(Fault::IfrNotCleared) {
                    clear_flag(st, v);
                }
                let at = st.pc;
                self.take(st, w, v, true, at)?;
                w.twice(at)?;
                return Ok(Outcome::Interrupt { vector: v });
            }
        }
        self.packet(st, w)
    }

    /// INTM as interrupt acceptance sees it (SPRU371F §2.10.2.8): before revision 2.2 the INTM the packet five back
    /// found; from revision 2.2 (the knob 0) set while INTM or any of the five packets' INTM is.
    fn intm_seen(&self, st: &MachineState) -> bool {
        let now = if self.cfg.fault(Fault::IntmBit) {
            // The mutation tests' IntmBit (the `faults` feature only): the bit above INTM's place
            place(self.cfg.model, Flag::Intm).is_some_and(|(r, b)| st.st[r] >> (b + 1) & 1 == 1)
        } else {
            flag(self.cfg.model, st, Flag::Intm)
        };
        let found = st.intm_lag ^ every(now);
        if self.cfg.knobs.intm_window == 0 {
            now || found != 0
        } else {
            found & 0x10 != 0
        }
    }

    /// A hardware reset (SPRU371F Table 5-6, §5.5.1): every register to its reset value, the stack configuration
    /// from the reset vector's bits 29-28 as the page model reads them ([`stack_config`]), interrupts gated until SP
    /// and SSP are written.
    fn hard_reset(&self, st: &mut MachineState) -> Result<(), Stop> {
        let model = self.cfg.model;
        let latches = st.mmr_latch;
        *st = MachineState::default();
        st.mmr_latch = latches;
        st.st = status::hw_reset(model, self.cfg.knobs.mpnmc_reset);
        st.stack_init = 0;
        if model == PageModel::Lead3Mdp {
            st.idle_ack = (st.st[3] & 0x3) as u8;
        }
        self.enter_reset_vector(st)
    }

    /// Reads the reset vector: the stack configuration its bits 29-28 select under the page model ([`stack_config`])
    /// and the ISR address. The hardware reset and the `reset` instruction both read it (SPRU371F §5.5.2: "when
    /// reading the reset interrupt vector, the CPU uses bits 29 and 28 ... to determine which stack configuration to
    /// use" \[C\]).
    pub(super) fn enter_reset_vector(&self, st: &mut MachineState) -> Result<(), Stop> {
        let base = u32::from(st.ivpd) << 8;
        let b0 = self.prog(base);
        let Some(mode) = stack_config(self.cfg.model, (b0 >> 4) & 3, self.cfg.knobs.lead3_fast_return) else {
            return Err(Stop::Unspecified {
                pc: st.pc,
                what: "a reset vector with the reserved stack configuration 11b (SPRU371F Table 4-2)",
            });
        };
        st.stack_mode = mode;
        st.pc = self.isr_address(base);
        Ok(())
    }

    /// A program byte as memory holds it before the packet's writes: the fetch, and the instruction buffer queue a local
    /// loop's code is judged by, come before the packet's write phase (SPRU371F §1.4) \[C\], never through the
    /// packet's own pending stores.
    pub(super) fn prog(&self, a: u32) -> u8 {
        let word = self.mem.data_word(a >> 1);
        if a & 1 == 0 { (word >> 8) as u8 } else { word as u8 }
    }

    fn isr_address(&self, vec: u32) -> u32 {
        (u32::from(self.prog(vec + 1)) << 16 | u32::from(self.prog(vec + 2)) << 8 | u32::from(self.prog(vec + 3)))
            & 0xFF_FFFF
    }

    /// The vector address of interrupt `v` (SPRU371F Table 2-12).
    fn vector(st: &MachineState, v: u8) -> u32 {
        let ptr = if (16..=23).contains(&v) { st.ivph } else { st.ivpd };
        u32::from(ptr) << 8 | u32::from(v) << 3
    }

    /// Takes interrupt `v`: the context save for `ret`, INTM (when `set_intm`), DBGM, EALLOW, the vector.
    pub(super) fn take(
        &self,
        st: &mut MachineState,
        w: &mut Writes,
        v: u8,
        set_intm: bool,
        ret: u32,
    ) -> Result<(), Stop> {
        let model = self.cfg.model;
        // the vector is read before the context save: SPRU371F Table 5-3 lists the branch through the vector and the
        // save as actions "while branching", in no order, so a save that overwrites the vector's own record is [U];
        // the record as it was [S, the core's order too]
        // The mutation tests' VectorPointer (the `faults` feature only): every vector through IVPD
        let vec = if self.cfg.fault(Fault::VectorPointer) {
            u32::from(st.ivpd) << 8 | u32::from(v) << 3
        } else {
            Self::vector(st, v)
        };
        let target = self.isr_address(vec);
        let fast = st.stack_mode == 0;
        let ret = ret & 0xFF_FFFF;
        let (hi, lo) = if fast {
            (
                u16::from(st.cfct) << 8 | ((st.reta >> 16) & 0xFF) as u16,
                st.reta as u16,
            )
        } else {
            (u16::from(st.loop_ctx) << 8 | ((ret >> 16) & 0xFF) as u16, ret as u16)
        };
        let (sp, ssp) = (st.sp, st.ssp);
        let ssp_words = [st.st[0] & 0xFE00, st.dbstat, hi];
        // The mutation tests' ContextOrder (the `faults` feature only): ST1_55 and ST2_55 swapped
        let sp_words = if self.cfg.fault(Fault::ContextOrder) {
            [st.st[1], st.st[2], lo]
        } else {
            [st.st[2], st.st[1], lo]
        };
        for i in 0..3u16 {
            let a = self.stack_addr(st, ssp.wrapping_sub(i + 1))?;
            w.mem.push((Loc::Data(a), ssp_words[usize::from(i)]));
            let b = self.stack_addr(st, sp.wrapping_sub(i + 1))?;
            w.mem.push((Loc::Data(b), sp_words[usize::from(i)]));
        }
        st.sp = sp.wrapping_sub(3);
        st.ssp = ssp.wrapping_sub(3);
        if fast {
            st.reta = ret;
            st.cfct = st.loop_ctx;
        }
        st.loop_ctx = 0;
        st.xcc = 0;
        if set_intm {
            set_flag(model, st, Flag::Intm, true);
        }
        // the ISR's first packet comes after the branch, behind every INTM in flight [S, the core's order too]
        st.intm_lag = 0;
        set_flag(model, st, Flag::Dbgm, true);
        set_flag(model, st, Flag::Eallow, false);
        st.pc = target;
        Ok(())
    }

    /// INTM in the pipeline after a packet (the knob's docs): the INTM the packet found joins the five, the oldest
    /// leaves; `flushed` (an interrupt's entry, `reti`, the reset, an `idle` that waits) leaves none in flight.
    pub(super) fn intm_window(&self, pre: &MachineState, st: &mut MachineState, flushed: bool) {
        let model = self.cfg.model;
        if flushed {
            st.intm_lag = 0;
            return;
        }
        let (before, after) = (flag(model, pre, Flag::Intm), flag(model, st, Flag::Intm));
        let found = (pre.intm_lag ^ every(before)) << 1 | u8::from(before);
        st.intm_lag = (found ^ every(after)) & 0x1F;
    }
}

/// Five packets' INTM, each `v`.
fn every(v: bool) -> u8 {
    if v { 0x1F } else { 0 }
}

/// Is interrupt `v` pending and enabled?
fn pending(st: &MachineState, v: u8) -> bool {
    let (reg, bit) = flag_bit(v);
    st.ifr[reg] & st.ier[reg] & (1 << bit) != 0
}

/// IFR/IER position of maskable vector `v` (SPRU371F Figures 2-12, 2-13): 2-15 in register 0, 16-23 bits 0-7 of
/// register 1, 24-26 bits 8-10.
fn flag_bit(v: u8) -> (usize, u8) {
    match v {
        2..=15 => (0, v),
        16..=23 => (1, v - 16),
        _ => (1, v - 16),
    }
}

fn clear_flag(st: &mut MachineState, v: u8) {
    let (reg, bit) = flag_bit(v);
    st.ifr[reg] &= !(1 << bit);
}
