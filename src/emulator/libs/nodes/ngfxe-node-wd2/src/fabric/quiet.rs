// SPDX-License-Identifier: MPL-2.0

//! Polling a controller's empty `SOURCE` during the quiet window. The MCU still reads through the bus, including
//! the controller, its drain and the observer. An empty read changes no source or count in the controller
//! \[D: `SysIcv::source_rd` counts only a source it serves\]. It need not force an early device phase on its own.

use ngfxe_emu_bus::kind;
use ngfxe_emu_core::{Effects, Width};
use ngfxe_ip_wd2::sysicv::{BANK, FIQ_BASE, IRQ_BASE, SIZE, reg};

use super::Fab;
use crate::answer::{Answer, of_row};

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

#[inline]
fn before(fx: &Effects, now: u64, until: u64) -> bool {
    now.saturating_add(1) < until && !fx.touched() && clear(fx)
}

impl Fab {
    /// An earlier access or input, or a device due at the coming phase, always keeps that phase.
    #[inline]
    pub(crate) fn quiet_poll(&self, pa: u32, w: Width) -> bool {
        source(pa, w)
            && before(&self.cx.fx, self.cx.now, self.quiet_until)
            && self.stop.is_none()
            && !self.mem.stores.has_hits()
            && self.serves(pa, w)
    }

    /// Whether the word at `pa` is a controller's source.
    pub(crate) fn is_source(&self, pa: u32, w: Width) -> bool {
        source(pa, w) && self.serves(pa, w)
    }

    fn serves(&self, pa: u32, w: Width) -> bool {
        self.view
            .region_at(pa)
            .and_then(|i| self.view.region(i))
            .is_some_and(|r| controller(r, w))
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
    use ngfxe_emu_core::{FaultPolicy, NetId};

    use super::*;
    use crate::answer::answer;
    use crate::map::BLOCKS;
    use ngfxe_emu_bus::{DevId, Region};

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
        use ngfxe_emu_core::{Access, AccessCtx, AccessKind, AddrSpace, Time};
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
