// SPDX-License-Identifier: MPL-2.0

//! Accesses that end nothing. The run stops after an instruction that reached a model, for the device phase to take in
//! what the access moved ([`crate::node`]). An access that moved nothing a phase looks at leaves it nothing to do: the
//! MPU goes on, and the phase comes at the next due as if there had been no access. Software waits for the DiskOnChip,
//! the 32 kHz timer and a UART's transmitter by such reads, millions a second in the chip's start. EPOC waits for some
//! microseconds by an MPU timer: it writes the clock manager's registers as they stand, stops the timer, loads and
//! starts it and reads its count until it is 0, 19 accesses a wait and 2,500 waits in the first third of a second after
//! a touch \[C: the 7710's accesses counted\]. The start alone moves something. And the drivers move USB's bytes
//! themselves, two by two through one register: half a million reads for a song of a megabyte.
//!
//! **What moves nothing**: an access to one of these models after which its next due and its lines are what they were
//! and no effect is queued ([`Devs::rest`]). What a model holds may move, as the DiskOnChip's place in a page does.
//!
//! | Model | Accesses | What a phase looks at |
//! |---|---|---|
//! | the DiskOnChip | all | its due, its line |
//! | the 32 kHz timer, the MicroWire | reads | its due |
//! | an MPU timer | all | its due |
//! | a UART | reads of `LSR` | its due |
//! | an interrupt handler | all | its two outputs |
//! | the clock manager | reads; writes of `ARM_CKCTL`, `ARM_IDLECT1` and `ARM_IDLECT2` | the register's value |
//! | the USB controller | all | the cable's due, its two interrupts; a read, or a write of `DATA`, moves neither |
//!
//! Every effect a model queues, a net's edge among them, is seen beside these.
//!
//! **Exact.** The access lies before the end of the batch, which is no later than the next due, so the phase left out
//! would have found no model due, and an instrument that wants to see each access has every phase. The state is the same
//! byte for byte (`tests/programs.rs`).
//!
//! **Beside a DSP that runs** such an access ends the batch, for the DSP to be brought to its time, and that is all the
//! phase does ([`Needs::Dsp`]). An access to one of the blocks most phases have to do with leaves it a near phase
//! ([`Needs::Near`], [`Fab::device_phase`]).

use ngfxe_emu_core::{Effects, EffectsMark, Time, Timed};
#[cfg(mpu_xlat)]
use ngfxe_emu_core::{Origin, Width};
use ngfxe_ip_omap::omap1::intc::{FIQ, IRQ, Intc};
#[cfg(mpu_xlat)]
use ngfxe_ip_omap::omap1::timer;
use ngfxe_ip_omap::omap1::{clocks, uart};
use ngfxe_ip_omap::w2fc;

use crate::devs::Devs;
#[cfg(mpu_xlat)]
use crate::devs::answer;
use crate::fabric::{Fab, Needs};
use crate::map::Answer;

/// What a device phase looks at of a model an access reached.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(crate) struct Rest {
    due: Time,
    /// Its lines: held and pulsed to the board, an interrupt handler's two outputs, or the USB controller's.
    line: (bool, bool),
    /// The clock manager's register, whose orders a phase carries out.
    clocks: u32,
    queued: EffectsMark,
}

/// Whether an access at `off` of the model `what` (`write`: a store) may end nothing.
#[inline]
const fn may(what: Answer, off: u32, write: bool) -> bool {
    match what {
        Answer::BootDevice | Answer::Timer(_) | Answer::Level1 | Answer::Level2 | Answer::Usb => true,
        Answer::Timer32k | Answer::Uwire => !write,
        Answer::Uart(_) => !write && off & !3 == uart::LSR,
        Answer::Clkm => !write || matches!(off & !3, clocks::CKCTL | clocks::IDLECT1 | clocks::IDLECT2),
        _ => false,
    }
}

impl Devs {
    /// What a phase looks at of the model `what`, for an access at `off` (`write`: a store): `None` for one whose
    /// accesses all end the batch.
    #[inline]
    pub(crate) fn rest(&self, what: Answer, off: u32, write: bool, fx: &Effects) -> Option<Rest> {
        if !may(what, off, write) {
            return None;
        }
        let mut r = Rest {
            due: Time::NEVER,
            line: (false, false),
            clocks: 0,
            queued: fx.mark(),
        };
        let outputs = |i: &Intc| (i.out(IRQ), i.out(FIQ));
        match what {
            Answer::BootDevice => {
                let doc = self.doc.as_ref()?;
                (r.due, r.line) = (doc.next_due(), (doc.asks(), doc.pulsed()));
            }
            Answer::Timer32k => r.due = self.timer32k.next_due(),
            Answer::Timer(n) => r.due = self.timers[usize::from(n) % 3].next_due(),
            Answer::Uart(n) => r.due = self.uarts[usize::from(n) % 3].next_due(),
            Answer::Uwire => r.due = self.uwire.next_due(),
            Answer::Level1 => r.line = outputs(&self.level1),
            Answer::Level2 => r.line = outputs(&self.level2),
            Answer::Clkm => r.clocks = self.clkm.value(off),
            // a FIFO's place moves, and no more
            Answer::Usb if !write || off & !3 == w2fc::DATA => {}
            Answer::Usb => {
                r.due = self.socket.as_deref().map_or(Time::NEVER, |s| s.next_due(&self.usb));
                r.line = (self.usb.general_irq(), self.usb.packets_irq());
            }
            _ => return None,
        }
        Some(r)
    }
}

impl Fab {
    /// Whether an access now may end nothing. What an earlier one left behind is forgotten: this one may reach no model.
    #[inline]
    pub(crate) fn may_rest(&mut self) -> bool {
        (self.d.rested, self.d.near) = (false, false);
        self.quiet && self.reached() < self.until && !self.cx.fx.touched() && self.clear()
    }

    /// After an access that might ([`Fab::may_rest`]): the batch goes on where it moved nothing and the DSP doesn't run,
    /// and the phase has little to do where it does or a block was reached that a near phase looks at.
    #[inline]
    pub(crate) fn rests(&mut self) {
        let needs = if self.d.rested && self.clear() {
            if self.d.side.runs() { Needs::Dsp } else { Needs::Nothing }
        } else if self.d.near && self.cx.fx.pending_abort().is_none() {
            Needs::Near
        } else {
            return;
        };
        if self.cx.fx.take_touched() {
            self.needs = self.needs.max(needs);
        }
    }

    /// Whether a translated run may make the access at `pa` itself: the bus refuses nothing of it, and it is one that may
    /// end nothing ([`Devs::rest`]).
    #[cfg(mpu_xlat)]
    pub(crate) fn may_reach(&self, pa: u32, w: Width, write: bool) -> bool {
        let Some(r) = self.view.region_at(pa).and_then(|i| self.view.region(i)) else {
            return false;
        };
        if self.d.side.runs() && crate::map::shared(pa) {
            // the DSP is brought to the access first, and needs the memories the run has
            return false;
        }
        let off = pa.wrapping_sub(r.base);
        let rests = |dev| match answer(dev).1 {
            Answer::BootDevice => self.d.doc.is_some(),
            what => may(what, off, write),
        };
        r.accepts(w) && r.dev.is_some_and(rests)
    }

    /// Whether the word at `pa` is an MPU timer's count, and which one's.
    #[cfg(mpu_xlat)]
    #[inline]
    pub(crate) fn counts(pa: u32) -> Option<usize> {
        timer::BASES.iter().position(|base| base + timer::READ == pa)
    }

    /// The count of MPU timer `n` for the access at hand, one that may end nothing ([`Fab::may_rest`]), where the timer
    /// has passed no zero by then: the word the bus would bring, and all that the access would leave. The software of
    /// both phones starts timer 3 when it has nothing to do and reads it until it is 0, 216 reads a time \[C: counted\].
    #[cfg(mpu_xlat)]
    #[inline]
    pub(crate) fn count(&mut self, n: usize, pa: u32, origin: &Origin) -> Option<u32> {
        let v = self.d.timers[n].down.count_before_zero(self.reached())?;
        self.obs.poll.read(&mut self.cx.fx, origin.pc, pa, v, 4, 0);
        if !self.clear() {
            // the detector has a line to tell
            self.cx.fx.touch();
        } else if self.d.side.runs() {
            self.needs = self.needs.max(Needs::Dsp);
        }
        Some(v)
    }

    /// Whether nothing waits for a phase and no instrument looks on.
    #[inline]
    fn clear(&self) -> bool {
        let fx = &self.cx.fx;
        !fx.is_live() && fx.pending_abort().is_none() && !fx.tracing() && !fx.has_diags()
    }
}

#[cfg(test)]
mod tests {
    use alloc::boxed::Box;

    use ngfxe_cpu_arm::ArmBus as _;
    use ngfxe_emu_bus::{Le, Stores, View};
    use ngfxe_emu_core::{AddrSpace, Ctx, Origin, Time, ViewId};
    use ngfxe_ip_omap::omap1::clocks::Orders;
    use ngfxe_ip_omap::omap1::intc::{self, IRQ};
    use ngfxe_ip_omap::w2fc;

    use super::{Fab, Needs};
    use crate::boot::Boot;
    use crate::builder::{GEOMETRY, map};
    use crate::map::{Answer, BLOCKS, row};

    #[test]
    fn an_access_that_moved_nothing_speaks_for_itself_alone() {
        let mut stores = Stores::new();
        let mut view = View::<Le>::with_geometry(ViewId(0), AddrSpace::Data, GEOMETRY);
        map(&mut view, &mut stores, 1 << 20).unwrap();
        let cx = Ctx::new(crate::NODE);
        let mut f = Fab::new(view, stores, cx, Box::default(), Boot::Unknown, false);
        f.until = Time(1);
        let _ = f.cx.fx.take_touched();
        let base = |what| BLOCKS[row(what).unwrap()].base;
        let (timer, other) = (base(Answer::Timer32k), base(Answer::Rtc));

        f.read32(timer, &Origin::default());
        assert!(!f.cx.fx.touched(), "the count's read ends nothing");
        f.read32(other, &Origin::default());
        assert!(f.cx.fx.take_touched(), "a clock's read ends the batch");

        // the USB controller's FIFO and its choice of one end nothing; an interrupt let out does
        let usb = base(Answer::Usb);
        f.d.usb.set_attached(true);
        f.write16(usb + w2fc::EP_NUM, w2fc::select::FIFO | 1, &Origin::default());
        f.read16(usb + w2fc::DATA, &Origin::default());
        f.write16(usb + w2fc::DATA, 1, &Origin::default());
        assert!(!f.cx.fx.touched());
        f.write16(usb + w2fc::IRQ_EN, w2fc::interrupt::STATE, &Origin::default());
        assert!(f.cx.fx.take_touched() && f.d.usb.general_irq());

        // with every phase asked for, the read's own word stays: the next access does not take it
        f.quiet = false;
        f.read32(timer, &Origin::default());
        assert!(f.d.rested && f.cx.fx.take_touched());
        f.quiet = true;
        assert!(f.may_rest() && !f.d.rested);

        // a register of the clocks written as it stands orders nothing; another value does
        let clocks = base(Answer::Clkm);
        let stands = f.d.clkm.value(0);
        f.write32(clocks, stands, &Origin::default());
        assert!(!f.cx.fx.touched() && f.d.clkm.take_orders() == Orders::NONE);
        f.write32(clocks, stands ^ 1, &Origin::default());
        assert!(f.cx.fx.take_touched() && f.d.clkm.take_orders() == Orders::CLOCKS);

        // a handler's mask moves its output only where a source asks
        let handler = base(Answer::Level1) + intc::MIR;
        f.write32(handler, !0x20, &Origin::default());
        assert!(!f.cx.fx.touched(), "no source asks");
        f.write32(handler, !0, &Origin::default());
        f.d.level1.pulse(5);
        assert!(!f.cx.fx.touched());
        f.write32(handler, !0x20, &Origin::default());
        let near = |f: &mut Fab| core::mem::take(&mut f.needs) == Needs::Near && !f.cx.fx.touched();
        assert!(
            near(&mut f) && f.d.level1.out(IRQ),
            "a handler's output is a near phase's"
        );
        f.d.level2.pulse(5);
        f.write32(base(Answer::Level2) + intc::MIR, !0x20, &Origin::default());
        assert!(near(&mut f) && f.d.level2.out(IRQ));
    }
}
