// SPDX-License-Identifier: MPL-2.0

//! Power: off, and back on (the power-up sequence, PURX, the causes), and the resets.

use super::*;

impl Uem {
    // --- power: off, and back on ------------------------------------------------------------------------------

    /// `PWR_OFF`, for both causes. Every regulator but VRTC drops: the battery is told first, the SIM loses VSIM,
    /// UEMINT goes low and the latches clear; PURX stays asserted. A charger still in triggers a power-up at once.
    pub(super) fn latch_power_off(&mut self, fx: &mut Effects, now: u64, cause: u8) {
        self.charge_note(now);
        self.power_mode = mode::PWR_OFF;
        self.off_cause = cause;
        self.purx_asserted = true;
        self.wd_armed = false;
        self.off_at = now;
        self.n_power_offs = self.n_power_offs.wrapping_add(1);
        self.int_raw1 = 0;
        self.int_raw2 = 0;
        self.adc_sample_at = NEVER;
        self.int_update(fx);
        self.calls.push(PortCall::Sim { sugr: 0, cbcreg: 0 });
        if self.charger_present {
            self.power_up(now, on_cause::CHARGER);
        }
    }

    /// A power-on trigger while off: enter `RESET` and time the sequence; a no-op when not off.
    pub(super) fn power_up(&mut self, now: u64, cause: u8) {
        if self.power_mode != mode::PWR_OFF {
            return;
        }
        self.power_mode = mode::RESET;
        self.on_cause = cause;
        self.purx_asserted = true;
        self.purx_release_at = now.wrapping_add(u64::from(POWERUP_US).wrapping_mul(self.ticks_per_second) / 1_000_000);
    }

    /// Completes a power-up whose sequence has run its course: call it every step while the mode is `RESET`. At PURX
    /// release the register file comes up as from a power-on reset (the backup domain kept), the watchdog runs at its
    /// longest, the cause's event latches (masked) and the SIM UART is told its supply. Returns `true` on the step PURX
    /// is released.
    pub fn power_tick<P: UemPorts + ?Sized>(&mut self, cx: &mut Ctx, ports: &mut P) -> bool {
        if self.power_mode != mode::RESET || cx.now < self.purx_release_at {
            return false;
        }
        let now = cx.now;
        self.charge_note(now);
        // the battery stayed in, so the clock ran on
        self.power_on_reset(cx, true);
        self.on_at = now;
        self.n_power_ons = self.n_power_ons.wrapping_add(1);
        match self.on_cause {
            on_cause::POWER_KEY => self.int_event(&mut cx.fx, int::PWRONX),
            on_cause::RTC_ALARM => self.int_event(&mut cx.fx, int::RTC_ALARM),
            on_cause::CHARGER => self.int_event(&mut cx.fx, int::EM),
            _ => {}
        }
        self.sim_notify();
        self.flush(cx, ports);
        true
    }

    /// The power mode ([`mode`]): the runner polls it after every step.
    #[must_use]
    pub const fn power_mode(&self) -> u8 {
        self.power_mode
    }

    /// The power mode as the machine reads it: on (`PWR_ON`), the power-up sequence (`RESET`), or off (every other
    /// mode).
    #[must_use]
    pub const fn power_state(&self) -> ngfxe_emu_core::PowerMode {
        match self.power_mode {
            mode::PWR_ON => ngfxe_emu_core::PowerMode::On,
            mode::RESET => ngfxe_emu_core::PowerMode::PowerUp,
            _ => ngfxe_emu_core::PowerMode::Off,
        }
    }

    /// The part's half of the next wake at step `now`, its steps turned into the machine's ticks by `ticks`: PURX's
    /// release while the sequence runs, else the armed RTC alarm, else nothing; neither before `now`.
    #[must_use]
    pub fn power_wake(&self, now: u64, ticks: impl Fn(u64) -> u64) -> ngfxe_emu_core::PowerWake {
        use ngfxe_emu_core::{PowerWake, Time};
        if self.power_mode == mode::RESET {
            return PowerWake::Sequence(Time(ticks(self.purx_release_at.max(now))));
        }
        match self.alarm_next(now) {
            Some(t) => PowerWake::Alarm(Time(ticks(t.max(now)))),
            None => PowerWake::Never,
        }
    }

    /// A power mode's name, `None` past the backend's modes.
    #[must_use]
    pub fn power_mode_name(&self, m: u8) -> Option<&'static str> {
        self.backend.state_name(m)
    }

    /// PURX is asserted.
    #[must_use]
    pub const fn purx(&self) -> bool {
        self.purx_asserted
    }

    /// Why `PWR_OFF` latched, as a phrase for a log line, `""` while powered (parsed by the scenario report,
    /// `src/emulator/libs/host/ngfxe-scenarios/src/report.rs`).
    #[must_use]
    pub const fn off_cause_str(&self) -> &'static str {
        match self.off_cause {
            off_cause::WDR_ZERO => "the firmware wrote WDR = 0 (hw_uem_poweroff)",
            off_cause::WDR_STARVED => "the UEM watchdog starved: no WDR reload in time",
            _ => "",
        }
    }

    /// What started the last power-up, as a phrase for a log line.
    #[must_use]
    pub const fn on_cause_str(&self) -> &'static str {
        match self.on_cause {
            on_cause::BATTERY => "the battery",
            on_cause::POWER_KEY => "the power key",
            on_cause::CHARGER => "the charger",
            on_cause::RTC_ALARM => "the RTC alarm",
            _ => "",
        }
    }

    // --- resets -----------------------------------------------------------------------------------------------

    /// A reset of `kind` (the device's reset op). A block reset does nothing. PURX re-acknowledges the watchdog
    /// ("internally acknowledged at the rising edge of the PURX signal", RH-20 service manual \[C\]) and clears no
    /// register. A power-on reset, and a software reset alike, takes the power-on path: the register file to its reset
    /// values (the RTC's backup domain kept once started), every source masked, no event, the watchdog at its longest,
    /// `PWR_ON` with PURX released. On a part without a backup cell ([`Backend::has_backup_battery`]) a power-on reset
    /// is the battery put in, so the clock starts anew; switched off and on with its battery in, it runs on.
    pub fn reset(&mut self, kind: ResetKind, cx: &mut Ctx) {
        match kind {
            ResetKind::Block => {}
            ResetKind::Purx => {
                if self.wd_armed {
                    self.wd_deadline = cx
                        .now
                        .wrapping_add(u64::from(self.wd_timeout_s).wrapping_mul(self.ticks_per_second));
                }
                self.wd_schedule(cx);
            }
            ResetKind::PowerOn => self.power_on_reset(cx, false),
            ResetKind::Software => self.power_on_reset(cx, true),
        }
    }

    /// `supplied`: the battery was in all the time.
    fn power_on_reset(&mut self, cx: &mut Ctx, supplied: bool) {
        let now = cx.now;
        let rtc_kept = self.rtc_started && (supplied || self.backend.has_backup_battery());
        let rtc_regs = [self.reg[0x02], self.reg[0x03], self.reg[0x04]];
        self.reg = [0; NREGS];
        if rtc_kept {
            self.reg[0x02..0x05].copy_from_slice(&rtc_regs);
        } else {
            self.reg[0x02] = RTCMAR_RESET;
            self.reg[0x03] = RTCHAR_RESET;
            self.reg[0x04] = RTCCALR_RESET;
        }
        self.reg[0x16] = IM1R_RESET;
        self.reg[0x06] = IM2R_RESET;
        if let Some(ek) = self.uemek.as_mut() {
            ek.power_on_reset();
        }
        self.int_raw1 = 0;
        self.int_raw2 = 0;
        self.int_update(&mut cx.fx);
        self.adc_result = 0;
        self.adc_channel = 0;
        self.pwm_1hz = false;
        self.pwm_next = NEVER;
        self.adc_sample_at = NEVER;
        if !rtc_kept {
            self.rtc_base_s = 0;
            self.rtc_anchor = now;
            self.rtc_started = true;
        }
        self.rtc_resync(now);
        self.reg[0x12] = u16::from(WDR_RESET);
        self.wd_timeout_s = WDR_RESET;
        self.wd_armed = true;
        self.wd_deadline = now.wrapping_add(u64::from(WDR_RESET).wrapping_mul(self.ticks_per_second));
        self.wd_events = 0;
        self.wd_event_deadline = 0;
        if self.wd_cb != CallbackId::NONE.0 {
            let _ = cx.sched.cancel(CallbackId(self.wd_cb), self.ctx_id);
        }
        self.power_mode = mode::PWR_ON;
        self.off_cause = off_cause::NONE;
        self.purx_asserted = false;
        self.wd_schedule(cx);
    }
}
