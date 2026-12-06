// SPDX-License-Identifier: MPL-2.0

//! The MCU clock gate and the call timer, with CC1's write.

use super::*;

impl Ctsi {
    // --- the MCU clock gate ------------------------------------------------------------------

    /// CC1 bit 4: the MCU clock runs.
    #[must_use]
    pub const fn mcu_clock_on(&self) -> bool {
        self.cc1 & CC1_MCU_CLOCK != 0
    }

    /// With the clock stopped, an interrupt the CTSI would deliver (IRQ or FIQ, CPSR ignored) wakes it: bit 4 set, bit 5
    /// cleared, counted. It does not call the SIM clock port.
    fn mcu_clock_wake(&mut self, now: u64) -> bool {
        if self.cc1 & CC1_MCU_CLOCK != 0 {
            return true;
        }
        if !self.irq_active() && !self.fiq_active() {
            return false;
        }
        self.cc1 = (self.cc1 | CC1_MCU_CLOCK) & !CC1_DEEP_SLEEP;
        self.n_mcu_wakes = self.n_mcu_wakes.wrapping_add(1);
        if now > self.mcu_stopped_at {
            self.mcu_stopped_ticks = self.mcu_stopped_ticks.wrapping_add(now - self.mcu_stopped_at);
        }
        true
    }

    /// The runner's gate once per tick: true when the core may execute.
    pub fn mcu_clock_step(&mut self, now: u64) -> bool {
        self.mcu_clock_on() || self.mcu_clock_wake(now)
    }

    // --- the call timer ----------------------------------------------------------------------

    /// The system-type prescaler: SSSR bit 6/5/4/3 → 12/9/16/8, 12 otherwise \[D\].
    const fn ct_prescale(&self) -> u64 {
        if self.sssr & 0x0040 != 0 {
            12
        } else if self.sssr & 0x0020 != 0 {
            9
        } else if self.sssr & 0x0010 != 0 {
            16
        } else if self.sssr & 0x0008 != 0 {
            8
        } else {
            12
        }
    }

    /// `(CTCWCR + 1) × prescaler` system clocks in machine ticks; never 0.
    #[must_use]
    pub fn call_timer_period(&self) -> u64 {
        let clocks = (u64::from(self.ctcwcr) + 1).wrapping_mul(self.ct_prescale());
        let p = if self.machine_hz != 0 && self.sys_hz != 0 {
            clocks.wrapping_mul(self.machine_hz) / u64::from(self.sys_hz)
        } else {
            clocks
        };
        if p != 0 { p } else { 1 }
    }

    /// CC1 bit 11 runs the timer; the first tick is one period after it is set.
    fn ct_update(&mut self, now: u64) {
        let on = self.cc1 & CC1_CALL_TIMER != 0;
        if on == self.ct_running {
            return;
        }
        self.ct_running = on;
        if on {
            self.ct_next = now.wrapping_add(self.call_timer_period());
        }
    }

    /// Updates the call timer, then queues the SIM clock port's call for [`Ctsi::write_with`].
    pub(super) fn clock_changed(&mut self, now: u64) {
        self.ct_update(now);
        self.call = Some(Call::Clock {
            now,
            sfs: self.sfs,
            cc1: self.cc1,
        });
    }

    /// A write taking bit 4 from 1 to 0 is a stop of the MCU clock (counted; a deep one when bit 5 is set).
    pub(super) fn cc1_write(&mut self, now: u64, v: u16) {
        let old = self.cc1;
        self.cc1 = v;
        if old & CC1_MCU_CLOCK != 0 && v & CC1_MCU_CLOCK == 0 {
            self.n_mcu_stops = self.n_mcu_stops.wrapping_add(1);
            if v & CC1_DEEP_SLEEP != 0 {
                self.n_mcu_deep_stops = self.n_mcu_deep_stops.wrapping_add(1);
            }
            self.mcu_stopped_at = now;
        }
        self.clock_changed(now);
    }
}
