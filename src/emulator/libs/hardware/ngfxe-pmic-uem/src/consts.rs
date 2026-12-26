// SPDX-License-Identifier: MPL-2.0

//! The UEM's numbers, each with its evidence.

/// CBUS registers per device: `MAX_CBUS_REGS = 32`, in all 20 assert-bearing images \[C\].
pub const NREGS: usize = 32;

/// The UEM is CBUS device 1, hard-coded at both `hw_cbus_*` call sites in all 30 images \[C\].
pub const CBUS_DEVICE: u8 = 1;

/// ADC multiplexer slots: 14, from `cmp r0,#0x0D` against the assert `channel <= HW_AD_HOOK` at 04.08 `0x0134B294`
/// \[C\] (not the service manual's 11 external inputs).
pub const ADC_CHANNELS: u8 = 14;
/// Channel 13, the headset hook switch [C: the assert names it].
pub const ADC_CH_HOOK: u8 = 13;
/// Channel 5, the Pop-Port's accessory line (ACI), also HEADINT: a basic headset's detect, an identified accessory's
/// line.
pub const ADC_CH_HEAD: u8 = 5;
/// Channel 6, BSI: gates LOCAL mode (`<= 0x0F`) [C for the site, D for the net].
pub const ADC_CH_BSI: u8 = 6;
/// Channel 1, BTEMP [C for the site, D for the net].
pub const ADC_CH_BTEMP: u8 = 1;
/// Channel 9, VCHAR: the reading a charger changes \[D\].
pub const ADC_CH_VCHAR: u8 = 9;
/// Channel 10, ICHAR: the charge current [R TriX].
pub const ADC_CH_ICHAR: u8 = 10;
/// Channel 12, VBAT [R TriX; the board's measured "Battery low" threshold agrees].
pub const ADC_CH_VBAT: u8 = 12;
/// Every ADC input's reading until a board says otherwise: 0x0180 clears the `<= 0x0F` LOCAL gate on channels 1 and 6
/// \[S\].
pub(crate) const ADC_DEFAULT: u16 = 0x0180;
/// The ADC result's ten bits (not eleven): the literal `0x002303FF` at 04.08 flash `0x0134B338` \[C\].
pub const ADC_MASK: u16 = 0x03FF;

/// UEMCLite's `ADCSmpR`, the read side of 0x19: the battery's sample in a transmitted burst \[C:fw: 7.02 reads it, ten
/// bits, at `0x0112FDEE`\].
pub(crate) const REG_ADCSMP: u8 = 0x19;

/// The registers behind the UEM's outputs to the board: DriverPWMR 0x0F, DriverR 0x10, VCLKR 0x11 (write side), BPWMR
/// 0x13 (write side), BuzzFreqR 0x18.
pub(crate) const OUTPUT_REGS: u32 = (1 << 0x0F) | (1 << 0x10) | (1 << 0x11) | (1 << 0x13) | (1 << 0x18);

/// `CBCtrlR` (0x19): the channel in bits 15:12 \[C\].
pub const CBCTRL_CH_SHIFT: u32 = 12;
/// `CBCtrlR` bit 11: start a conversion \[C\].
pub const CBCTRL_START: u16 = 0x0800;
/// `CBCtrlR` bit 6: self-clearing by the driver's shadow bookkeeping \[D\].
pub(crate) const CBCTRL_SELFCLR: u16 = 0x0040;

/// `WDR` (0x12, write side): bits 5:0, Nokia's descriptor `0x0012003F`, identical in all 30 images \[C\].
pub(crate) const WDR_MASK: u8 = 0x3F;
/// The kick value the firmware writes: 32 s \[D\].
pub const WDR_KICK: u8 = 0x20;
/// The reset default, "the longest watchdog time selected" [C service manual]: 63 s on the seconds reading \[D\].
pub const WDR_RESET: u8 = 0x3F;

/// `RTCMAR` at the backup domain's first power-up: with `RTCHAR`'s 0x1F, an alarm at 31:00, an hour that never comes.
/// The firmware's first boot expects this of an unwritten UEM \[D\].
pub(crate) const RTCMAR_RESET: u16 = 0x00;
/// `RTCHAR` at the backup domain's first power-up \[D\].
pub(crate) const RTCHAR_RESET: u16 = 0x1F;
/// `RTCCALR` at the backup domain's first power-up \[D\].
pub const RTCCALR_RESET: u16 = 0xC0;

/// `UEMStatusR` (0x1F) bit 1: reads 1 while the power key is held [D, strong].
pub const STATUS_PWRONX: u16 = 0x0002;
/// `UEMStatusR` bit 2: a SIM card in the holder (SIMCardDet) [C use].
pub(crate) const STATUS_SIMCARD: u16 = 0x0004;
/// `UEMStatusR` bit 3: the charger-detect level [D, high].
pub const STATUS_CHARGER: u16 = 0x0008;

/// Register-file indices a node reads the UEM's state by: the wire register numbers (`reg[n]`), named as in
/// [`crate::UEMK_EDGE_REGS`].
pub mod reg {
    /// `SUGR` (0x08): bit 3, VSIM on, the SIM UART's supply (`UemPorts::sim_supply`).
    pub const SUGR: usize = 0x08;
    /// `CBCRegR` (0x0B): bit 3, VSIM's 3 V, the SIM UART's supply (`UemPorts::sim_supply`).
    pub const CBCREG: usize = 0x0B;
    /// The companion's `AudioCtrlR`: slot `0x17` (UEMK_EDGE's byte offset `0x2E`) \[C: the name\].
    pub const AUDIO_CTRL: usize = 0x17;
}

/// `AudioCtrlR` ([`reg::AUDIO_CTRL`]) bits: the companion's audio paths powered.
pub mod audio {
    /// `AudioCtrlR`'s bit 12: the companion's codec powered for a sound \[S\]. The MCU sets it first (`0x1000`, then
    /// the others) and clears it alone, last, around every sound (RM-37 03.10, from the start-up beep on) \[C: the
    /// MCU's CBUS writes\] (`ngfxe_ip_upp::uif::codec`).
    pub const CODEC_ON: u16 = 0x1000;
    /// `AudioCtrlR`'s bit 13: the companion's microphone path powered \[S\]. It is set when the voice recorder opens
    /// and cleared when it stops; bit 12 is cleared between them once the recorder's start tone has played (RH-20
    /// 04.08: `0x1DC7` → `0x3DC7` with `E8/19`, `0x3DCF` → `0x2DCF`, → `0x0DCF` with `E8/1E`; `AudioBiasR` bit 0 set
    /// and cleared with it) \[C: the MCU's CBUS writes\].
    pub const MIC_ON: u16 = 0x2000;

    /// Whether the control word `r` powers the sound's path and the microphone's.
    #[must_use]
    pub const fn paths(r: u16) -> (bool, bool) {
        (r & CODEC_ON != 0, r & MIC_ON != 0)
    }
    /// `AudioCtrlR`'s microphone input and gain as the MCU programs them for the internal microphone in a call or a
    /// recording: `MicSel` 3 (MIC1, 20 dB; bits 11 and 10) and `MicGainCtrl` 12 (bits 7–4) \[C: the MCU's writes\].
    /// A UEMEK's [`crate::Uem::codec_control`] gives these where the board doesn't record its own microphone's gain
    /// ([`crate::Uem::set_mic_gain`]) \[S\].
    pub const MIC_REFERENCE: u16 = 0x0CC0;
    /// `AudioCtrlR`'s `MicSel`, bits 14, 11 and 10: the microphone's input and its first amplifier \[C:fw: Phoenix's\].
    pub const MIC_SEL: u16 = 0x4C00;
    /// `AudioCtrlR`'s `MicGainCtrl`, bits 7–4: the second amplifier's code, 1.5 dB a step \[C:fw: Phoenix's\].
    pub const MIC_GAIN: u16 = 0x00F0;
    /// Where [`MIC_GAIN`]'s code sits.
    pub const MIC_GAIN_SHIFT: u32 = 4;
    /// The code of [`MIC_REFERENCE`]'s gain.
    pub const MIC_GAIN_REFERENCE: u8 = 12;
    /// `AudioCtrlR`'s bits 13–8 (`ADCEna`, `DACEna`, `MicSel` and `RXAOSel`), all 0 while the FM receiver's sound is on
    /// the outputs \[D\]. The radio opening writes `0x1BDC` → `0x3BDC` → `0x33DC` → `0x30DC` → `0x00DC` (6220 06.34;
    /// `0x00D9` on 6610i 03.10 and 7250i 05.41) and its switch-off `0x10DC` → `0x18DC` → `0x1BDC`. A call passes
    /// `0x30xx` (the converters on) and never clears all six; only the power-on value does, before the boot's first
    /// audio write \[C:run: `--uem-log` over the radio and two calls\].
    pub const FM_ROUTE_MASK: u16 = 0x3F00;
    /// The early UEM's FM route selects MIC3 (MicSel zero) and enables bit 14. The stock radio menu writes
    /// `0x30F9` → `0x70F9` → `0x72AC` on opening the route \[C:run\].
    pub const FM_ROUTE_EARLY_MASK: u16 = 0x4C00;
    /// The early UEM's MIC3 route enabled, in [`FM_ROUTE_EARLY_MASK`].
    pub const FM_ROUTE_EARLY: u16 = 0x4000;
    /// The FM route's gain in Q16 for each `GainCtrl` (bits 3–0), the outputs' amplifier: 2 dB quieter a step up
    /// \[C:fw: the steps, Phoenix's\]. 1 is 4, the early UEM's setting at the radio's loudest \[C:run\].
    pub(crate) const FM_OUT_Q16: [u32; 16] = [
        164_619, 130_762, 103_868, 82_505, 65_536, 52_057, 41_350, 32_846, 26_090, 20_724, 16_462, 13_076, 10_387,
        8250, 6554, 5206,
    ];
    /// The FM route's gain in Q16 for each `MicGainCtrl` (bits 7–4), the inputs' second amplifier: 1.5 dB louder a step
    /// up \[C:fw: the steps, Phoenix's\]. 1 is 10, the early UEM's setting at the radio's loudest \[C:run\].
    pub(crate) const FM_IN_Q16: [u32; 16] = [
        11_654, 13_851, 16_462, 19_565, 23_253, 27_636, 32_846, 39_037, 46_396, 55_142, 65_536, 77_890, 92_572,
        110_022, 130_762, 155_410,
    ];
}

/// `CharCtrlR` (0x0D) bits, as `hw_charger_pwm_set` sets them [C for the writes; D for the meanings].
pub mod cha {
    /// 1 Hz PWM; 0 = 32 Hz.
    pub const HZ1: u16 = 0x01;
    /// The charge switch forced open, at 32 Hz and with the software PWM off. At 1 Hz it does nothing: the firmware
    /// sets or clears it with the other two and leaves it as it stands when it sets 1 Hz, and the 7610 and the 6230,
    /// switched off with an empty battery, set it just before they start to charge at 1 Hz \[C:fw RH-51 04.0421.4 and
    /// RH-12 05.50 for the writes; D\].
    pub const SWOFF: u16 = 0x02;
    /// The charging cut-off: 5.1 V, 0 = 3.6 V.
    pub const OVV: u16 = 0x04;
    /// Software PWM control on.
    pub const PWM: u16 = 0x08;
    /// Backup-cell charging on.
    pub const BACKUP: u16 = 0x10;
}

/// The 24 interrupt sources in the firmware's composite numbering, `(UEMID2R << 16) | UEMID1R`, each bit from 06.34's
/// own handler registrations [C for the bits, D for the names].
pub mod int {
    /// RTCS, slot 17: the second tick.
    pub const RTC_SEC: u32 = 0x0000_0001;
    /// RTCM, slot 18: the minute tick.
    pub const RTC_MIN: u32 = 0x0000_0002;
    /// RTCD, slot 19: the day tick.
    pub const RTC_DAY: u32 = 0x0000_0004;
    /// RTCA, slot 16: the alarm.
    pub const RTC_ALARM: u32 = 0x0000_0008;
    /// The power key, slot 3 [C bit].
    pub const PWRONX: u32 = 0x0000_0200;
    /// EM, slot 10: the charger going in or out.
    pub const EM: u32 = 0x0000_0010;
    /// Slot 0: the SIM card-detect line changed.
    pub const SIM: u32 = 0x0000_0040;
    /// Slot 14: the ADC's end of measurement.
    pub const ADC: u32 = 0x0000_1000;
    /// Slot 8: HEAD, the accessory-detect line.
    pub const HEAD: u32 = 0x0000_2000;
    /// Slot 9: HOOK, the headset button.
    pub const HOOK: u32 = 0x0000_4000;
    /// Slot 13: one per cycle of the 1 Hz charging PWM.
    pub const PWM_CYCLE: u32 = 0x0000_0020;
    /// Slot 11, UEMID2R bit 0: VBAT over the charging cut-off (named, never generated).
    pub const OVV: u32 = 0x0001_0000;
    /// Every bit the two ID registers can hold: 16 + 8.
    pub const ALL: u32 = 0x00FF_FFFF;
}

/// `UEMIM1R` after a power-on reset: everything masked \[S\]; 1 = masked \[C\].
pub(crate) const IM1R_RESET: u16 = 0xFFFF;
/// `UEMIM2R` after a power-on reset.
pub(crate) const IM2R_RESET: u16 = 0x00FF;

/// The seven-mode family's power modes, as a `u8`.
pub mod mode {
    /// No supply.
    pub const NO_SUPPLY: u8 = 0;
    /// The backup cell alone.
    pub const BACK_UP: u8 = 1;
    /// Off: every regulator but VRTC down, PURX held.
    pub const PWR_OFF: u8 = 2;
    /// The power-up sequence is running.
    pub const RESET: u8 = 3;
    /// On.
    pub const PWR_ON: u8 = 4;
    /// Sleep (never entered by the model).
    pub const SLEEP: u8 = 5;
    /// Protection (never entered by the model).
    pub const PROTECTION: u8 = 6;
    /// How many: 7 for this family.
    pub const COUNT: u8 = 7;
}

/// Why `PWR_OFF` latched.
pub mod off_cause {
    /// On.
    pub const NONE: u8 = 0;
    /// The firmware wrote `WDR = 0` (`hw_uem_poweroff`, 04.08 `0x0134CF9E`).
    pub const WDR_ZERO: u8 = 1;
    /// The watchdog's deadline passed with no reload.
    pub const WDR_STARVED: u8 = 2;
}

/// What started the last power-up: SYSMOD p.25's four triggers \[C\].
pub mod on_cause {
    /// None.
    pub const NONE: u8 = 0;
    /// The battery: the machine's first power-up.
    pub const BATTERY: u8 = 1;
    /// The power key pressed while off.
    pub const POWER_KEY: u8 = 2;
    /// A charger connected while off.
    pub const CHARGER: u8 = 3;
    /// The RTC reached its alarm while off.
    pub const RTC_ALARM: u8 = 4;
}

/// The power-up sequence, trigger to PURX release: 240.5 ms (SYSMOD pp.25-26 and the 3105 scope capture \[C\]). In
/// microseconds, so a machine clock divides it exactly.
pub const POWERUP_US: u32 = 240_500;

/// The state section's version.
pub const STATE_VERSION: u32 = 2;

/// The UEM's section leaf (`upp.uem` on the UPP node, `cmt.uem` on a modem node of that id).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("uem", STATE_VERSION);

/// Cap on outstanding watchdog wake-ups posted from inside a register write, where the deferred queue has no cancel.
/// Reaching it costs late detection, never wrong state.
pub(crate) const WD_MAX_EVENTS: u8 = 16;

/// Seconds a day.
pub(crate) const SECONDS_PER_DAY: u64 = 86_400;

/// `RTCHAR` bit 7: load the counter with `RTCHAR:RTCMAR:00` at the next second tick.
pub(crate) const RTCHAR_LOAD: u16 = 0x80;

/// `RTCSR` bit 7: always reads 1 on a running RTC \[D\]; what clears it is \[U\].
pub(crate) const RTCSR_READY: u32 = 0x80;

/// "Never" in machine ticks.
pub(crate) const NEVER: u64 = u64::MAX;
