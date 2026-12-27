// SPDX-License-Identifier: MPL-2.0

//! Polling a controller's empty `SOURCE` during the quiet window. The MCU still reads through the bus, including
//! the controller, its drain and the observer. An empty read changes no source or count in the controller
//! \[D: `SysIcv::source_rd` counts only a source it serves\]. It need not force an early device phase on its own.
//!
//! The same holds for a word the MCU stores to the timers that moves no request of theirs, as most stores of the kernel's
//! busy-wait: the DSP does not reach that block, and all a store moves there is the requests and the zeros' times. A zero
//! it brings nearer ends the quiet window at its time.

use ngfxe_emu_bus::{Le, View, kind};
use ngfxe_emu_core::{Effects, Timed, Width};
use ngfxe_ip_wd2::sysicv::{BANK, FIQ_BASE, IRQ_BASE, SIZE, reg};
use ngfxe_ip_wd2::systimer;

use super::Fab;
use crate::answer::{Answer, of_row};
use crate::devs::Devs;

/// Check the actual mapped device as well as the register offset. A moved or aliased
/// region must go through the ordinary device phase.
fn controller(r: &ngfxe_emu_bus::Region, w: Width) -> bool {
    if r.kind != kind::MMIO || r.alias_delta != 0 || !r.accepts(w) || r.size != SIZE {
        return false;
    }
    let model = r.dev.and_then(|id| of_row(usize::from(id.0)));
    matches!(
        (r.base, model),
        (IRQ_BASE, Some(Answer::Icv)) | (FIQ_BASE, Some(Answer::Ficv))
    )
}

/// The timers' block, looked at as [`controller`] looks at a controller's.
fn timers(r: &ngfxe_emu_bus::Region) -> bool {
    r.kind == kind::MMIO
        && r.alias_delta == 0
        && r.accepts(Width::W32)
        && (r.base, r.size) == (systimer::BASE, systimer::SPAN)
        && r.dev.and_then(|id| of_row(usize::from(id.0))) == Some(Answer::Timers)
}

/// An aligned word at one of the two controllers' three source registers.
#[inline]
fn source(pa: u32, w: Width) -> bool {
    w == Width::W32
        && [IRQ_BASE, FIQ_BASE].into_iter().any(|base| {
            let off = pa.wrapping_sub(base);
            off < SIZE && off % BANK == reg::SOURCE
        })
}

#[inline]
fn clear(fx: &Effects) -> bool {
    !fx.is_live()
        && !fx.in_callback()
        && fx.pending_abort().is_none()
        && !fx.tracing()
        && !fx.has_diags()
        && !fx.has_trace()
}

/// Whether nothing waits for the end of step `now`, and the quiet window, which ends at `until`, stands after it.
#[inline]
pub(crate) fn before(fx: &Effects, now: u64, until: u64) -> bool {
    now.saturating_add(1) < until && !fx.touched() && clear(fx)
}

fn serves(view: &View<Le>, pa: u32, w: Width) -> bool {
    view.region_at(pa)
        .and_then(|i| view.region(i))
        .is_some_and(|r| controller(r, w))
}

/// Whether `view` has a controller's source at `pa`.
#[inline]
pub(crate) fn is_source(view: &View<Le>, pa: u32, w: Width) -> bool {
    source(pa, w) && serves(view, pa, w)
}

/// Whether the source at `pa` ([`is_source`]) names no request.
#[inline]
#[cfg_attr(not(mcu_xlat), allow(dead_code, reason = "the translator's"))]
pub(crate) fn is_empty(d: &Devs, pa: u32) -> bool {
    let (icv, off) = match pa.wrapping_sub(IRQ_BASE) {
        off if off < SIZE => (&d.icv, off),
        _ => (&d.ficv, pa.wrapping_sub(FIQ_BASE)),
    };
    icv.source((off / BANK) as usize) == 0
}

/// The place in the timers' block of the word at `pa`, where `view` has them there.
#[inline]
pub(crate) fn timer(view: &View<Le>, pa: u32) -> Option<u32> {
    let r = view.region_at(pa).and_then(|i| view.region(i))?;
    (timers(r) && pa.is_multiple_of(4)).then_some(pa.wrapping_sub(systimer::BASE))
}

impl Fab {
    /// An earlier access or input, or a device due at the coming phase, always keeps that phase.
    #[inline]
    pub(crate) fn quiet_poll(&self, pa: u32, w: Width) -> bool {
        source(pa, w)
            && before(&self.cx.fx, self.cx.now, self.quiet_until)
            && !self.halted()
            && !self.mem.stores.has_hits()
            && serves(&self.view, pa, w)
    }

    /// Whether the MCU's store at `pa` is of the timers', the step untouched before it.
    #[inline]
    pub(super) fn quiet_store(&self, pa: u32) -> bool {
        // the address first: most stores on this path are of other blocks
        pa.wrapping_sub(systimer::BASE) < systimer::SPAN && !self.cx.fx.touched() && timer(&self.view, pa).is_some()
    }

    /// After the MCU's store to the timers by `pc` ([`Fab::quiet_store`]), whose requests were `asks`. Where they are as
    /// they were the step is as untouched as before, and the quiet window ends at the next zero at the latest: at one
    /// due at this step's end the phase comes as ever. A stretch goes on unless the window ends sooner now.
    pub(super) fn timers_stored(&mut self, pc: u32, asks: u8) {
        if self.d.timers.asks() == asks {
            debug_assert!(clear(&self.cx.fx), "such a store leaves nothing for the step's end");
            let _ = self.cx.fx.take_touched();
            let until = self.quiet_until;
            self.window_ends_by(super::tick_at(self.d.timers.next_due()));
            if self.long.on && self.quiet_until == until {
                return;
            }
        }
        self.loud_access(pc);
    }

    /// Whether the word at `pa` is a controller's source.
    pub(crate) fn is_source(&self, pa: u32, w: Width) -> bool {
        is_source(&self.view, pa, w)
    }
}

/// Restore only the untouched state established before the read. Any later access still marks its own touch.
#[inline]
pub(super) fn finish(fx: &mut Effects, value: u32, abort: bool) {
    if value == 0 && !abort && clear(fx) {
        let _ = fx.take_touched();
    }
}

#[cfg(test)]
mod tests {
    use ngfxe_emu_core::{AddrSpace, FaultPolicy, NetId, ViewId};

    use super::*;
    use crate::answer::answer;
    use crate::map::BLOCKS;
    use ngfxe_emu_bus::{DecodeGeometry, DevId, Region, Stores, widths};

    #[test]
    fn a_moved_or_aliased_register_does_not_qualify() {
        for (base, which) in [(IRQ_BASE, Answer::Icv), (FIQ_BASE, Answer::Ficv)] {
            let index = BLOCKS.iter().position(|b| answer(b) == which).unwrap();
            let mut r = Region::new("source", base, SIZE, kind::MMIO);
            assert!(!controller(&r, Width::W32));
            r.dev = Some(DevId(index as u16));
            assert!(controller(&r, Width::W32));
            r.alias_delta = 4;
            assert!(!controller(&r, Width::W32));
            r.alias_delta = 0;
            r.base = if base == IRQ_BASE { FIQ_BASE } else { IRQ_BASE };
            assert!(!controller(&r, Width::W32));
        }
    }

    #[test]
    fn a_moved_or_aliased_timer_does_not_qualify() {
        let index = BLOCKS.iter().position(|b| answer(b) == Answer::Timers).unwrap();
        let icv = BLOCKS.iter().position(|b| answer(b) == Answer::Icv).unwrap();
        let mut r = Region::new("timers", systimer::BASE, systimer::SPAN, kind::MMIO);
        assert!(!timers(&r), "no model");
        r.dev = Some(DevId(index as u16));
        assert!(timers(&r));
        for change in [
            |r: &mut Region, icv: usize| r.dev = Some(DevId(icv as u16)),
            |r: &mut Region, _| r.alias_delta = 4,
            |r: &mut Region, _| r.base += systimer::STRIDE,
            |r: &mut Region, _| r.size -= systimer::STRIDE,
            |r: &mut Region, _| r.kind = kind::RAM,
            |r: &mut Region, _| r.widths = widths::W8 | widths::W16,
        ] {
            let mut other = r;
            change(&mut other, icv);
            assert!(!timers(&other), "{other:?}");
        }
        // and of the timers' own, the words alone, where they are in the view
        let mut view = View::<Le>::with_geometry(ViewId(0), AddrSpace::Data, DecodeGeometry::DEFAULT);
        assert_eq!(timer(&view, systimer::BASE), None);
        view.add(r, &Stores::new()).expect("the timers' region");
        for off in (0..systimer::SPAN + 8).chain([4u32.wrapping_neg()]) {
            let word = off < systimer::SPAN && off % 4 == 0;
            assert_eq!(timer(&view, systimer::BASE.wrapping_add(off)), word.then_some(off));
        }
        let at = view.region_at(systimer::BASE).expect("a region");
        view.region_mut(at).expect("the timers' region").dev = Some(DevId(icv as u16));
        assert_eq!(timer(&view, systimer::BASE), None, "another device there");
    }

    #[test]
    fn only_the_six_controller_words_qualify() {
        for (base, model) in [(IRQ_BASE, Answer::Icv), (FIQ_BASE, Answer::Ficv)] {
            let block = BLOCKS
                .iter()
                .find(|b| b.span().is_some_and(|s| s.base == base))
                .expect("controller");
            assert_eq!(answer(block), model);
            assert_eq!(block.span().expect("placed").size, SIZE);
            for off in 0..SIZE {
                assert_eq!(source(base + off, Width::W32), matches!(off, 0x14 | 0x54 | 0x94));
                assert!(!source(base + off, Width::W16));
                assert!(!source(base + off, Width::W8));
            }
        }
        assert!(!source(IRQ_BASE - BANK + reg::SOURCE, Width::W32));
        assert!(!source(FIQ_BASE + SIZE + reg::SOURCE, Width::W32));
    }

    #[test]
    fn only_an_empty_read_leaves_the_controller_unchanged() {
        use ngfxe_emu_bus::Device;
        use ngfxe_emu_core::{Access, AccessCtx, AccessKind, Time};
        use ngfxe_ip_wd2::sysicv::{BANKS, SysIcv};

        for bank in 0..BANKS {
            let mut icv = SysIcv::new();
            icv.raise(bank as u32, 0).expect("valid source");
            let read = Access::new(
                &AccessCtx::harness(Time::ZERO),
                AddrSpace::Data,
                bank as u32 * BANK + reg::SOURCE,
                Width::W32,
                AccessKind::Read,
            );
            for enabled in [false, true] {
                icv.enable[bank] = u32::from(enabled);
                let mut expected = icv.clone();
                expected.n_served += u64::from(enabled);
                let mut fx = Effects::new(FaultPolicy::Zero);
                let cb = fx.enter_callback(false);
                let value = Device::read(&mut icv, &read, &mut fx);
                assert!(fx.leave_callback(cb));
                finish(&mut fx, value, false);
                assert_eq!(value, u32::from(enabled));
                assert_eq!(fx.touched(), enabled);
                assert_eq!(icv, expected);
            }
        }
    }

    #[test]
    fn a_due_phase_or_an_earlier_touch_stands() {
        let mut fx = Effects::new(FaultPolicy::Zero);
        assert!(!before(&fx, 9, 9));
        assert!(!before(&fx, 9, 10));
        assert!(before(&fx, 9, 11));
        assert!(!before(&fx, u64::MAX, u64::MAX));
        fx.touch();
        assert!(!before(&fx, 9, 11));
    }

    #[test]
    fn keep_a_served_request_an_abort_a_trace_or_a_queued_effect() {
        let mut fx = Effects::new(FaultPolicy::Zero);
        let cb = fx.enter_callback(false);
        assert!(fx.leave_callback(cb));
        finish(&mut fx, 0, false);
        assert!(!fx.touched());
        fx.touch();
        finish(&mut fx, 1, false);
        assert!(fx.touched());
        finish(&mut fx, 0, true);
        assert!(fx.touched());
        fx.set_tracing(true);
        finish(&mut fx, 0, false);
        assert!(fx.touched());
        fx.set_tracing(false);
        fx.raise(NetId(0));
        finish(&mut fx, 0, false);
        assert!(fx.touched());
    }
}
