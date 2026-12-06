// SPDX-License-Identifier: MPL-2.0

//! The node's part of the `runner` section (version 2), after the machine's countdowns: the state of the step's
//! observers (interrupt delivery, the I-bit observer, the NOR tripwire, `--watch-pc`, the boot guard's folds), so a
//! restored run reports what the saved one would have.
//!
//! The boot guard is `ngfxe-emu-instruments`' ([`BootGuard`]; the fold: `docs/formats/hash-folds.md`): the node folds
//! at the fold point ([`BootGuard::step`]), bounds the plain batch and the sleep skip with [`BootGuard::next`], and
//! ends this part with the folds taken ([`BootGuard::visit_taken`]).

use ngfxe_emu_instruments::bootguard::BootGuard;
use ngfxe_emu_state::Visitor;

/// The node's part of the `runner` section: every observer counter of the step (the section less the machine's
/// countdowns).
#[derive(Clone, Debug, Default)]
pub struct RunnerPart {
    /// Interrupts delivered.
    pub n_irq_delivered: u64,
    /// The step of the first delivery.
    pub irq_first_step: u64,
    /// The IRQ vector's literal at the first delivery (four counted reads at 0x38).
    pub irq_first_vec: u32,
    /// Whether an IRQ was delivered yet.
    pub irq_first_seen: bool,
    /// Fetches while the die answered status, not the array.
    pub n_nor_bad_fetch: u64,
    /// Fetches from another bank while one works.
    pub n_nor_rww_fetch: u64,
    /// IRQs delivered while the NOR was not answering the array.
    pub n_irq_nor_busy: u64,
    /// FIQs delivered while the NOR was not answering the array.
    pub n_fiq_nor_busy: u64,
    /// The I-bit observer: the step of the last set.
    pub i_set_step: u64,
    /// ... of the last clear.
    pub i_clr_step: u64,
    /// Sets seen.
    pub n_i_set: u64,
    /// Clears seen.
    pub n_i_clr: u64,
    /// The pc of the last set.
    pub i_set_pc: u32,
    /// The pc of the last clear.
    pub i_clr_pc: u32,
    /// The lr at the last set.
    pub i_set_lr: u32,
    /// CPSR.I at the last look (−1: none yet).
    pub i_prev: i32,
    /// `--watch-pc` hit.
    pub watch_hit: bool,
    /// ... at this step.
    pub watch_at: u64,
    /// ... with these registers.
    pub watch_regs: [u32; 16],
    /// The boot guard (`--fold-at`).
    pub guard: BootGuard,
}

impl RunnerPart {
    /// As the runner starts it: `i_prev = -1`, everything else zero.
    #[must_use]
    pub fn new() -> RunnerPart {
        RunnerPart {
            i_prev: -1,
            ..RunnerPart::default()
        }
    }

    /// The part's visit, after the machine's head; the folds already taken last, so a restored run asking for the same
    /// step reports the fold its history took.
    pub fn visit(&mut self, v: &mut dyn Visitor) {
        v.field("r->n_irq_delivered");
        v.u64(&mut self.n_irq_delivered);
        v.field("r->irq_first_step");
        v.u64(&mut self.irq_first_step);
        v.field("r->irq_first_vec");
        v.u32(&mut self.irq_first_vec);
        v.field("r->irq_first_seen");
        v.bool(&mut self.irq_first_seen);
        v.field("r->n_nor_bad_fetch");
        v.u64(&mut self.n_nor_bad_fetch);
        v.field("r->n_nor_rww_fetch");
        v.u64(&mut self.n_nor_rww_fetch);
        v.field("r->n_irq_nor_busy");
        v.u64(&mut self.n_irq_nor_busy);
        v.field("r->n_fiq_nor_busy");
        v.u64(&mut self.n_fiq_nor_busy);
        v.field("r->i_set_step");
        v.u64(&mut self.i_set_step);
        v.field("r->i_clr_step");
        v.u64(&mut self.i_clr_step);
        v.field("r->n_i_set");
        v.u64(&mut self.n_i_set);
        v.field("r->n_i_clr");
        v.u64(&mut self.n_i_clr);
        v.field("r->i_set_pc");
        v.u32(&mut self.i_set_pc);
        v.field("r->i_clr_pc");
        v.u32(&mut self.i_clr_pc);
        v.field("r->i_set_lr");
        v.u32(&mut self.i_set_lr);
        v.field("r->i_prev");
        v.int(&mut self.i_prev);
        v.field("r->watch_hit");
        v.bool(&mut self.watch_hit);
        v.field("r->watch_at");
        v.u64(&mut self.watch_at);
        v.field("r->watch_regs");
        v.u32s(&mut self.watch_regs);
        self.guard.visit_taken(v);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_are_taken_once_and_carried_by_the_section() {
        let mut r = RunnerPart::new();
        r.guard.at(795).unwrap();
        r.guard.at(794).unwrap();
        assert!(r.guard.at(794).is_err(), "a step twice");
        assert_eq!(r.guard.next(0), Some(794));
        r.guard.step(794, 0x0100_0240, &[0; 16], 0x53);
        assert_eq!(r.guard.next(0), Some(795));
        let lines: alloc::vec::Vec<alloc::string::String> = r.guard.report().collect();
        assert_eq!(lines[0], "FOLD step=795 NOT REACHED");
        assert!(lines[1].starts_with("FOLD step=794 h=0x"));
        let bytes = ngfxe_emu_state::save("runner", &mut Part(&mut r)).unwrap();
        assert_eq!(
            bytes.len(),
            178 + 16,
            "the section's 218 less the machine's 40, and one fold"
        );
        let mut q = RunnerPart::new();
        q.guard.at(794).unwrap();
        ngfxe_emu_state::load("runner", &mut Part(&mut q), &bytes).unwrap();
        assert_eq!(q.guard.points()[0], r.guard.points()[1]);
        assert_eq!(q.i_prev, -1);
    }

    struct Part<'a>(&'a mut RunnerPart);

    impl ngfxe_emu_state::Visit for Part<'_> {
        fn visit(&mut self, v: &mut dyn Visitor) {
            self.0.visit(v);
        }
    }
}
