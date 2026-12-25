// SPDX-License-Identifier: MPL-2.0

//! The register handlers the table dispatches to (the table is `crate::regs`).

use super::*;

impl Uem {
    /// Every readable register's table entry: its pure reader at the handler's `now`.
    pub(crate) fn rd(&mut self, a: &Access, _: &mut Effects) -> u32 {
        match self.backend.readers().get((a.off >> 1) as usize) {
            Some(Some(r)) => r(self, self.now),
            _ => 0,
        }
    }

    pub(crate) fn r_00(&self, _: u64) -> u32 {
        u32::from(self.version_r)
    }

    /// `RTCDR`: the days, eight bits; it counts (midnight on the counter increments it) and wraps \[D\].
    pub(crate) fn r_01(&self, now: u64) -> u32 {
        ((self.rtc_total(now) / SECONDS_PER_DAY) & 0xFF) as u32
    }

    /// Any write clears the days, once the firmware has folded them into its own date; the time of day and the second's
    /// phase stay. The DCT-4 firmware writes 0; S60's clock driver writes back the days it read and then waits until
    /// they read 0 \[C:fw for the wait, D for the clear\].
    pub(crate) fn wr_01(&mut self, _: &Access, _: &mut Effects, _: u32) {
        let now = self.now;
        self.rtc_rebase(now, self.rtc_total(now) % SECONDS_PER_DAY);
    }

    /// `RTCHAR`: bit 7 set requests a counter load at the next second tick.
    pub(crate) fn wr_03(&mut self, _: &Access, _: &mut Effects, v: u32) {
        self.reg[0x03] = (v & 0x00FF) as u16;
        if v & u32::from(RTCHAR_LOAD) != 0 {
            self.n_rtc_load_requests = self.n_rtc_load_requests.wrapping_add(1);
        }
    }

    /// `UEMID2R`: the high 8 of the firmware's 24, through the mask.
    pub(crate) fn r_05(&self, _: u64) -> u32 {
        self.int_pending() >> 16
    }

    /// Write-1-to-clear [C for the writes; D that 1 clears].
    pub(crate) fn wr_05(&mut self, _: &Access, fx: &mut Effects, v: u32) {
        self.int_raw2 &= !(v as u8);
        self.int_update(fx);
    }

    /// `UEMIM2R`, 1 = masked; every write moves UEMINT.
    pub(crate) fn wr_06(&mut self, _: &Access, fx: &mut Effects, v: u32) {
        self.reg[0x06] = (v & 0x00FF) as u16;
        self.int_update(fx);
    }

    /// `SUGR`: the SIM supply (bit 3 = VSIM); the SIM UART hears every write (`UemPorts::sim_supply`).
    pub(crate) fn wr_08(&mut self, _: &Access, _: &mut Effects, v: u32) {
        self.reg[0x08] = (v & 0x00FF) as u16;
        self.sim_notify();
    }

    /// `ADCSDR`: a non-zero delay code arms a sample in the next transmitted burst; any write cancels one set for a
    /// burst and not yet taken.
    pub(crate) fn wr_09(&mut self, _: &Access, _: &mut Effects, v: u32) {
        self.reg[0x09] = (v & 0x00FF) as u16;
        self.adc_sample_at = NEVER;
    }

    /// `CBCRegR`: bit 3 selects VSIM's 3 V; the SIM UART hears every write (`UemPorts::sim_supply`).
    pub(crate) fn wr_0b(&mut self, _: &Access, _: &mut Effects, v: u32) {
        self.reg[0x0B] = (v & 0x00FF) as u16;
        self.sim_notify();
    }

    /// Entering 1 Hz mode starts the PWM's cycles; a new duty inside it does not restart them \[S\].
    fn pwm_update(&mut self, now: u64) {
        let c = self.char_ctrl();
        let is1hz = c & (cha::PWM | cha::HZ1) == (cha::PWM | cha::HZ1);
        if is1hz && !self.pwm_1hz {
            self.pwm_start = now;
            self.pwm_next = now.wrapping_add(self.ticks_per_second);
        }
        if !is1hz {
            self.pwm_next = NEVER;
        }
        self.pwm_1hz = is1hz;
    }

    /// `CharCtrlR`, five bits: the battery hears first (`UemPorts::charge_note`), then the switch's mode.
    pub(crate) fn wr_0d(&mut self, _: &Access, _: &mut Effects, v: u32) {
        let now = self.now;
        self.charge_note(now);
        self.reg[0x0D] = (v & 0x001F) as u16;
        self.pwm_update(now);
    }

    /// `CharPWMR`, the 1 Hz duty in 1/255: the battery hears first (`UemPorts::charge_note`).
    pub(crate) fn wr_0e(&mut self, _: &Access, _: &mut Effects, v: u32) {
        let now = self.now;
        self.charge_note(now);
        self.reg[0x0E] = (v & 0x00FF) as u16;
    }

    /// `RTCSR` (the read side of 0x11): seconds 0-59, bit 7 set on a running RTC \[D\].
    pub(crate) fn r_11(&self, now: u64) -> u32 {
        (self.rtc_seconds(now) % 60) | RTCSR_READY
    }

    /// `RTCMR` (the read side of 0x12): minutes 0-59; a read of 0x12 is not `WDR` \[C\].
    pub(crate) fn r_12(&self, now: u64) -> u32 {
        (self.rtc_seconds(now) / 60) % 60
    }

    /// `WDR` (the write side): a timeout in seconds arms or reloads the watchdog \[D\]. 0 powers off even with
    /// `destructive_watchdog` off: it is the firmware's own request (`hw_uem_poweroff`, one site per image \[C\]).
    pub(crate) fn wr_12(&mut self, _: &Access, fx: &mut Effects, v: u32) {
        let now = self.now;
        let t = (v & u32::from(WDR_MASK)) as u8;
        self.reg[0x12] = u16::from(t);
        if t == 0 {
            fx.print(
                Stream::Stderr,
                format_args!("[uem] WDR <- 0x00: power off (hw_uem_poweroff)"),
            );
            self.latch_power_off(fx, now, off_cause::WDR_ZERO);
            return;
        }
        self.wd_timeout_s = t;
        self.wd_armed = true;
        self.wd_deadline = now.wrapping_add(u64::from(t).wrapping_mul(self.ticks_per_second));
        self.n_wd_reloads = self.n_wd_reloads.wrapping_add(1);
        if fx.in_callback() {
            self.wd_schedule_deferred(fx, now);
        } else if self.wd_cb != CallbackId::NONE.0 {
            // a handler reaches no scheduler, and every entry point brackets its access: only a `Device::write`
            // outside a bracket gets here.
            fx.invariant("uem: WDR written outside a device bracket (the watchdog's wake-up is not posted)");
        }
    }

    /// `RTCHR` (the read side of 0x13): hours 0-23.
    pub(crate) fn r_13(&self, now: u64) -> u32 {
        self.rtc_seconds(now) / 3600
    }

    /// `UEMID1R`: the low 16, through the mask.
    pub(crate) fn r_15(&self, _: u64) -> u32 {
        self.int_pending() & 0xFFFF
    }

    /// Write-1-to-clear.
    pub(crate) fn wr_15(&mut self, _: &Access, fx: &mut Effects, v: u32) {
        self.int_raw1 &= !(v as u16);
        self.int_update(fx);
    }

    /// `UEMIM1R`, 1 = masked: every write moves UEMINT.
    pub(crate) fn wr_16(&mut self, _: &Access, fx: &mut Effects, v: u32) {
        self.reg[0x16] = (v & 0xFFFF) as u16;
        self.int_update(fx);
    }

    /// `CBCtrlR`: the start bit and bit 6 do not persist. A start converts the channel at once, with no ready bit and
    /// no interrupt (the driver only waits a fixed `delay(3)` \[C\]). ICHAR reads the switch-dependent level; a live
    /// source (`UemPorts::adc_input`) answers last. The slots are the backend's ([`Backend::adc_slots`]); on a UEMEK
    /// slot 8 converts the auxiliary input while device 2's selector chooses it ([`Uem::adc_input_on`]).
    pub(crate) fn wr_19(&mut self, _: &Access, fx: &mut Effects, v: u32) {
        let nv = (v & 0xFFFF) as u16;
        self.reg[0x19] = nv & !(CBCTRL_START | CBCTRL_SELFCLR);
        if nv & CBCTRL_START == 0 {
            return;
        }
        let ch = ((u32::from(nv) >> CBCTRL_CH_SHIFT) & 0x0F) as u8;
        self.adc_channel = ch;
        self.n_adc_conversions = self.n_adc_conversions.wrapping_add(1);
        if ch < self.backend.adc_slots() {
            let now = self.now;
            let ch = self.adc_input_on(ch);
            let mut stored = self.adc_stored(ch);
            if ch == ADC_CH_ICHAR && (self.ichar_on != 0 || self.ichar_off != 0) {
                stored = if self.charge_switch_at(Some(now)).0 {
                    self.ichar_on
                } else {
                    self.ichar_off
                };
            }
            // TEN bits: the converter's truncation; the query's answer (if a source is bound) replaces it.
            self.adc_result = stored & ADC_MASK;
            let charge = self.charge_switch(now);
            self.calls.push(PortCall::Adc {
                channel: ch,
                stored,
                charge,
            });
        } else {
            self.adc_result = 0;
            self.n_adc_bad_channel = self.n_adc_bad_channel.wrapping_add(1);
            match self.backend {
                Backend::UemkEdge | Backend::Uem44 | Backend::UemcLite => fx.print(
                    Stream::Stderr,
                    format_args!(
                        "[uem] CBCtrlR started a conversion on channel {ch}; only 0..{} exist (HW_AD_HOOK = 13)",
                        ADC_CHANNELS - 1
                    ),
                ),
                Backend::Uemek => fx.print(
                    Stream::Stderr,
                    format_args!(
                        "[uem] CBCtrlR started a conversion on channel {ch}; only 0..{} exist on the wire (channel {} \
                         is slot {} behind device {}'s selector)",
                        uemek::ADC_SLOTS - 1,
                        uemek::ADC_CH_AUX,
                        uemek::AUX_SLOT,
                        uemek::SECOND_DEVICE
                    ),
                ),
            }
        }
    }

    /// `ADCSmpR` (UEMCLite's read side of 0x19): the battery's voltage as the armed burst sampled it, ten bits; 0 while
    /// a sample is armed and not yet taken, and before the first \[D: 7.02 takes 0 for "no sample", `0x0112FDFA`\].
    /// The battery is read as it stands now, not kept from the burst \[S\]: the firmware reads it soon after.
    pub(crate) fn r_19_sample(&self, _: u64) -> u32 {
        if self.n_adc_samples == 0 || self.reg[0x09] & 0x00FF != 0 {
            return 0;
        }
        u32::from(self.adc_stored(ADC_CH_VBAT) & ADC_MASK)
    }

    /// `CBusADCR` (the read side of 0x1A): the ten-bit result, and the UEM version in bits 15:10; the two fields are
    /// independent \[C\].
    pub(crate) fn r_1a(&self, _: u64) -> u32 {
        (u32::from(self.version_1a & 0x3F) << 10) | u32::from(self.adc_result & ADC_MASK)
    }

    /// `SecR1R` (the read side of 0x1B).
    pub(crate) fn r_1b(&self, _: u64) -> u32 {
        u32::from(self.secr.0[0])
    }

    /// `SecR2R`.
    pub(crate) fn r_1c(&self, _: u64) -> u32 {
        u32::from(self.secr.0[1])
    }

    /// `SecR3R`.
    pub(crate) fn r_1d(&self, _: u64) -> u32 {
        u32::from(self.secr.0[2])
    }

    /// `SecR4R`.
    pub(crate) fn r_1e(&self, _: u64) -> u32 {
        u32::from(self.secr.0[3])
    }

    /// `UEMStatusR`: bit 1 the power key (1 while held), bit 2 SIMCardDet, bit 3 the charger level, then the
    /// board's forced bits (the backup cell) [C use].
    pub(crate) fn r_1f(&self, _: u64) -> u32 {
        let mut v = 0u16;
        if self.power_key_down {
            v |= STATUS_PWRONX;
        }
        if self.charger_present {
            v |= STATUS_CHARGER;
        }
        if self.sim_card_det {
            v |= STATUS_SIMCARD;
        }
        u32::from((v | self.status_set) & !self.status_clear)
    }

    /// A plain register's pure reader: the last written value under the register's field.
    pub(crate) fn r_plain<const REG: usize, const MASK: u16>(&self, _: u64) -> u32 {
        u32::from(self.reg[REG] & MASK)
    }

    /// A plain register's writer: store the value under the register's field.
    pub(crate) fn wr_plain<const REG: usize, const MASK: u16>(&mut self, _: &Access, _: &mut Effects, v: u32) {
        self.reg[REG] = (v as u16) & MASK;
    }
}
