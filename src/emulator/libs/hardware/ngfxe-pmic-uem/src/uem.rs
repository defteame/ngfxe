// SPDX-License-Identifier: MPL-2.0

//! The UEM: its state, its construction and its [`Device`] face. The behaviour is in the submodules, one `impl Uem`
//! each.

mod cbus;
mod charge;
mod handlers;
mod irq;
mod pins;
mod power;
mod report;
mod rtc;
mod ticks;
mod watchdog;

use core::fmt;

use ngfxe_emu_bus::{Device, Fidelity, Rung, Slot};
use ngfxe_emu_core::{
    Access, AccessKind, AddrSpace, CallbackId, Ctx, EffectSink, Effects, NetId, ResetKind, ResultCode, Stream, Width,
};
use ngfxe_emu_state::{Visit, Visitor};

use crate::backend::Backend;
use crate::cbus::Transfer;
use crate::consts::{
    ADC_CH_HEAD, ADC_CH_HOOK, ADC_CH_ICHAR, ADC_CH_VBAT, ADC_CH_VCHAR, ADC_CHANNELS, ADC_DEFAULT, ADC_MASK,
    CBCTRL_CH_SHIFT, CBCTRL_SELFCLR, CBCTRL_START, IM1R_RESET, IM2R_RESET, NEVER, NREGS, OUTPUT_REGS, POWERUP_US,
    RTCCALR_RESET, RTCHAR_LOAD, RTCHAR_RESET, RTCMAR_RESET, RTCSR_READY, SECONDS_PER_DAY, STATUS_CHARGER,
    STATUS_PWRONX, STATUS_SIMCARD, WD_MAX_EVENTS, WDR_MASK, WDR_RESET, cha, int, mode, off_cause, on_cause,
};
use crate::ports::{ChargeSwitch, PortCall, PortQueue, UemPorts};
use crate::regs::{REG_BITS, reg_bits, reg_name};
use crate::uemek::{self, Uemek};

/// `SecR1R..SecR4R`, the read port of registers 0x1B-0x1E: the UEM security response, four build facts. At least one
/// must be non-zero or `hw_pmm.c` (04.08 `0x0134C954`) takes the `0x0134C9C6` branch \[C\]. The values are unknown;
/// the default is a visible placeholder \[S\].
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct SecurityResponse(pub [u16; 4]);

impl Visit for SecurityResponse {
    fn visit(&mut self, v: &mut dyn Visitor) {
        for w in self.0 {
            v.field("u->secr[k]");
            v.fact(u64::from(w), "a security response word");
        }
    }
}

/// Everything the backup cell keeps while the phone is off: the RTC counter and its alarm and calibration registers
/// (the `--rtc` file's content).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct RtcState {
    /// `days * 86400 + time of day`.
    pub seconds: u64,
    /// `RTCMAR`.
    pub mar: u8,
    /// `RTCHAR`.
    pub har: u8,
    /// `RTCCALR`.
    pub cal: u8,
}

/// What a board gives its UEM before the first step: the default scenario's ADC readings and the levels its charger
/// input and accessory connector put on the ADC.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct BoardLevels<'a> {
    /// `(channel, reading)` pairs, applied in order.
    pub adc: &'a [(u8, u16)],
    /// VCHAR with a charger in.
    pub vchar_in: u16,
    /// VCHAR with no charger.
    pub vchar_out: u16,
    /// ICHAR while the switch passes the charger's current.
    pub ichar_on: u16,
    /// ICHAR while it does not.
    pub ichar_off: u16,
    /// The ACI line with a basic headset plugged in.
    pub detect_in: u16,
    /// The ACI line with nothing plugged in.
    pub detect_out: u16,
    /// HookInt with nothing plugged in.
    pub hook_open: u16,
    /// HookInt with a headset in, its button up.
    pub hook_up: u16,
    /// HookInt with the button down.
    pub hook_down: u16,
}

/// The UEM companion: the register file, the ADC, the RTC's backup domain, the interrupt controller, the watchdog, the
/// power state machine, the world at its pins, the charge switch, the burst sample and every counter.
///
/// The fields are the `upp.uem` section in its order: `#[derive(Visit)]` writes it, marks included. The ports are not
/// fields; every operation that can reach one takes a [`UemPorts`]. Two fields are transient and not saved: the time a
/// register handler reads and the port calls a handler recorded.
#[derive(Clone, Debug, ngfxe_emu_state::Visit)]
#[schema(prefix = "u->")]
pub struct Uem {
    /// The register model: wiring.
    #[skip(wiring)]
    backend: Backend,
    /// The UEMEK's second device and further A/D inputs ([`Uemek`]), `None` on a part with one CBUS device. Whether it
    /// is there is wiring (the backend's); what it holds is saved in [`uemek::SECTION`], never in this section.
    #[skip(wiring)]
    uemek: Option<Uemek>,
    /// Whether the board's lights follow DLIGHT's level as it is ([`Uem::set_light_by_level`]).
    #[skip(wiring)]
    pub(crate) light_by_level: bool,
    /// Whether the board's KLIGHT LEDs are lit at any level, with no switch ([`Uem::set_klight_by_level`]).
    #[skip(wiring)]
    pub(crate) klight_by_level: bool,
    /// Whether the board wires its FM receiver to MIC3 ([`Uem::set_fm_by_mic3`]).
    #[skip(wiring)]
    pub(crate) fm_by_mic3: bool,
    /// `MicGainCtrl` as the phone sets it for its own microphone, where the board records it ([`Uem::set_mic_gain`]).
    #[skip(wiring)]
    pub(crate) mic_gain: Option<u8>,
    /// ... and in a video clip, where that is another ([`Uem::set_clip_gain`]).
    #[skip(wiring)]
    pub(crate) clip_gain: Option<u8>,
    /// The last value written to each register's write port.
    #[state]
    pub reg: [u16; NREGS],
    /// The read port of 0x1B-0x1E, the security response: build facts.
    #[state]
    pub secr: SecurityResponse,
    /// Board-declared `UEMStatusR` bits forced set on every read: the backup cell's state (the self-test wiring's
    /// `uem_status_set`).
    #[fact("the board's forced status bits")]
    pub status_set: u16,
    /// Board-declared `UEMStatusR` bits forced clear on every read.
    #[fact("the board's cleared status bits")]
    pub status_clear: u16,
    /// Register 0x00 `VersionR`, the backend's ([`Backend::version_r`]).
    #[fact("VersionR")]
    pub version_r: u16,
    /// The 6-bit version field of `0x1A[15:10]` \[S: the UEMK_EDGE version code is not known\].
    #[fact("the version field of 0x1A")]
    pub version_1a: u16,
    /// The ADC inputs: the world's readings, which no reset moves.
    #[mark(0x5545_0001)]
    #[state]
    pub adc: [u16; ADC_CHANNELS as usize],
    /// The last conversion, ten bits: the read port of 0x1A.
    #[state]
    pub adc_result: u16,
    /// The last conversion's channel.
    #[state]
    pub adc_channel: u8,
    /// Conversions started.
    #[state]
    pub n_adc_conversions: u64,
    /// Conversions started on a channel the multiplexer does not have (14 and 15 on the UEMK, 15 on the UEMEK).
    #[state]
    pub n_adc_bad_channel: u64,
    /// The RTC counter at the anchor: `days * 86400 + time of day`; `RTCDR` is the days mod 256.
    #[state]
    pub rtc_base_s: u64,
    /// The machine time the anchor was set.
    #[state]
    pub rtc_anchor: u64,
    /// The backup domain has been powered: a later power-on reset keeps it.
    #[state]
    pub rtc_started: bool,
    /// The counter value events have been generated up to.
    #[state]
    pub rtc_seen: u64,
    /// The machine time of the counter's next second boundary.
    #[state]
    pub rtc_next: u64,
    /// `RTCHAR` writes with bit 7 set: counter loads requested.
    #[state]
    pub n_rtc_load_requests: u64,
    /// Counter loads that landed.
    #[state]
    pub n_rtc_loads: u64,
    /// Events latched for `UEMID1R`, masked or not.
    #[mark(0x5545_0002)]
    #[state]
    pub int_raw1: u16,
    /// Events latched for `UEMID2R`.
    #[state]
    pub int_raw2: u8,
    /// UEMINT as last driven: an enabled event is pending.
    #[state]
    pub int_line: bool,
    /// The board connects UEMINT to the fabric.
    #[fact("whether UEMINT is wired")]
    pub int_wired: bool,
    /// UEMINT's interrupt source when connected (CTSI 0x400 on the UPP).
    #[fact("UEMINT's interrupt source")]
    pub int_source: u32,
    /// UEMINT raises made.
    #[state]
    pub n_int_raise: u64,
    /// UEMINT lowers made.
    #[state]
    pub n_int_lower: u64,
    /// Events latched, per bit of the 24.
    #[state]
    pub n_int_events: [u64; 24],
    /// The watchdog runs.
    #[state]
    pub wd_armed: bool,
    /// Its timeout in seconds (`WDR`).
    #[state]
    pub wd_timeout_s: u8,
    /// The deadline every evaluation compares `now` with; the scheduler event is only a wake-up hint.
    #[state]
    pub wd_deadline: u64,
    /// Scheduler events posted and not fired.
    #[state]
    pub wd_events: u8,
    /// The deadline of the last one posted.
    #[state]
    pub wd_event_deadline: u64,
    /// Reloads (`WDR` writes of a non-zero timeout).
    #[state]
    pub n_wd_reloads: u64,
    /// Deadlines that passed with no reload.
    #[state]
    pub n_wd_starvations: u64,
    /// The power mode ([`mode`]).
    #[mark(0x5545_0003)]
    #[state]
    pub power_mode: u8,
    /// Why `PWR_OFF` latched ([`off_cause`]).
    #[state]
    pub off_cause: u8,
    /// What started the last power-up ([`on_cause`]).
    #[state]
    pub on_cause: u8,
    /// PURX, the UEM-driven reset line (active low), is asserted.
    #[state]
    pub purx_asserted: bool,
    /// In `RESET`: when the power-up sequence ends.
    #[state]
    pub purx_release_at: u64,
    /// The machine time of the last power-off.
    #[state]
    pub off_at: u64,
    /// The machine time of the last PURX release.
    #[state]
    pub on_at: u64,
    /// Power-offs, over the model's life.
    #[state]
    pub n_power_offs: u64,
    /// Power-ons, over the model's life.
    #[state]
    pub n_power_ons: u64,
    /// `PWRONX` grounded: the power key held.
    #[state]
    pub power_key_down: bool,
    /// VCHAR above VCHDET+: a charger in.
    #[state]
    pub charger_present: bool,
    /// VCHAR's reading with a charger in (0: leave channel 9 to the scenario).
    #[fact("VCHAR with a charger")]
    pub vchar_present: u16,
    /// VCHAR's reading with none.
    #[fact("VCHAR without a charger")]
    pub vchar_absent: u16,
    /// ICHAR's reading with the switch passing the charger's current (both 0: leave channel 10 to the scenario).
    #[fact("ICHAR with the switch closed")]
    pub ichar_on: u16,
    /// ICHAR's reading with the switch open or no charger.
    #[fact("ICHAR with the switch open")]
    pub ichar_off: u16,
    /// Channel 5 (the ACI line) with a basic headset in.
    #[fact("the ACI line with a headset")]
    pub headset_in: u16,
    /// Channel 5 with nothing plugged in.
    #[fact("the ACI line with nothing")]
    pub headset_out: u16,
    /// Channel 13 (HookInt) with nothing plugged in.
    #[fact("HookInt with nothing")]
    pub hook_open: u16,
    /// Channel 13 with a headset, its button up.
    #[fact("HookInt with the button up")]
    pub hook_up: u16,
    /// Channel 13 with the button down.
    #[fact("HookInt with the button down")]
    pub hook_down: u16,
    /// A headset is in the accessory connector.
    #[state]
    pub headset_present: bool,
    /// Its button is held.
    #[state]
    pub hook_pressed: bool,
    /// The charge switch is in 1 Hz mode.
    #[state]
    pub pwm_1hz: bool,
    /// When 1 Hz mode began: the first cycle's on-phase.
    #[state]
    pub pwm_start: u64,
    /// The next cycle's start (`UEMID1R` bit 5).
    #[state]
    pub pwm_next: u64,
    /// 1 Hz cycles begun while on.
    #[state]
    pub n_pwm_cycles: u64,
    /// When the armed burst sample is taken; `u64::MAX`: none.
    #[state]
    pub adc_sample_at: u64,
    /// Bursts the transmitter reported.
    #[state]
    pub n_tx_bursts: u64,
    /// Burst samples taken (`UEMID1R` bit 12 raised).
    #[state]
    pub n_adc_samples: u64,
    /// The machine clock: the watchdog's seconds and the RTC's second in machine ticks.
    #[mark(0x5545_0004)]
    #[fact("the machine clock")]
    pub ticks_per_second: u64,
    /// The watchdog's scheduler callback id (0: no timer bound).
    #[fact("the watchdog's callback")]
    pub wd_cb: u16,
    /// Its scheduler context id.
    #[fact("the watchdog's scheduler id")]
    pub ctx_id: u16,
    /// A starvation latches `PWR_OFF` (strict) or is counted and re-armed (permissive).
    #[fact("the watchdog mode (--wdt-*)")]
    pub destructive_watchdog: bool,
    /// CBUS reads that reached the register file.
    #[state]
    pub n_cbus_reads: u64,
    /// CBUS writes that reached the register file.
    #[state]
    pub n_cbus_writes: u64,
    /// CBUS transfers to another device, refused.
    #[state]
    pub n_bad_device: u64,
    /// CBUS transfers to a register past `MAX_CBUS_REGS`, refused.
    #[state]
    pub n_bad_reg: u64,
    /// CBUS transfers at a width other than the register's declared one, carried on at the declared width.
    #[state]
    pub n_width_mismatch: u64,
    /// `UEMStatusR` bit 2, SIMCardDet: a card in the holder.
    #[state]
    pub sim_card_det: bool,
    /// The machine time a register handler reads, set by every entry point. It is not the access's time: a CBUS
    /// retirement replays the launching store's context (`crate::cbus`).
    #[skip(transient)]
    now: u64,
    /// Port calls recorded by a handler, applied by its entry point (`crate::ports`).
    #[skip(transient)]
    calls: PortQueue,
}

/// A register's read handler (`fn(&Uem, now) -> value`): every UEM reader is pure (no read has a side effect), so
/// `peek` routes through the same functions.
pub(crate) type PureRead = fn(&Uem, u64) -> u32;

impl Uem {
    /// Builds the model before any power-on reset: every register zero, the inputs at rest, every ADC input at
    /// `ADC_DEFAULT` (0x0180), `VersionR` the backend's, the security response `{1, 0, 0, 0}`, no timer bound, the
    /// permissive watchdog; a UEMEK with its second device ([`Uemek::new`]).
    ///
    /// # Errors
    ///
    /// [`ResultCode::ErrInval`] for a zero `ticks_per_second` (a board fact, never guessed).
    pub fn new(backend: Backend, ticks_per_second: u64) -> Result<Uem, ResultCode> {
        if ticks_per_second == 0 {
            return Err(ResultCode::ErrInval);
        }
        Ok(Uem {
            backend,
            uemek: match backend {
                Backend::UemkEdge | Backend::Uem44 | Backend::UemcLite => None,
                Backend::Uemek => Some(Uemek::new()),
            },
            light_by_level: false,
            klight_by_level: false,
            fm_by_mic3: false,
            mic_gain: None,
            clip_gain: None,
            reg: [0; NREGS],
            secr: SecurityResponse([0x0001, 0, 0, 0]),
            status_set: 0,
            status_clear: 0,
            version_r: backend.version_r(),
            version_1a: 0,
            adc: [ADC_DEFAULT; ADC_CHANNELS as usize],
            adc_result: 0,
            adc_channel: 0,
            n_adc_conversions: 0,
            n_adc_bad_channel: 0,
            rtc_base_s: 0,
            rtc_anchor: 0,
            rtc_started: false,
            rtc_seen: 0,
            rtc_next: 0,
            n_rtc_load_requests: 0,
            n_rtc_loads: 0,
            int_raw1: 0,
            int_raw2: 0,
            int_line: false,
            int_wired: false,
            int_source: 0,
            n_int_raise: 0,
            n_int_lower: 0,
            n_int_events: [0; 24],
            wd_armed: false,
            wd_timeout_s: 0,
            wd_deadline: 0,
            wd_events: 0,
            wd_event_deadline: 0,
            n_wd_reloads: 0,
            n_wd_starvations: 0,
            power_mode: mode::NO_SUPPLY,
            off_cause: off_cause::NONE,
            on_cause: on_cause::BATTERY,
            purx_asserted: false,
            purx_release_at: 0,
            off_at: 0,
            on_at: 0,
            n_power_offs: 0,
            n_power_ons: 0,
            power_key_down: false,
            charger_present: false,
            vchar_present: 0,
            vchar_absent: 0,
            ichar_on: 0,
            ichar_off: 0,
            headset_in: 0,
            headset_out: 0,
            hook_open: 0,
            hook_up: 0,
            hook_down: 0,
            headset_present: false,
            hook_pressed: false,
            pwm_1hz: false,
            pwm_start: 0,
            pwm_next: NEVER,
            n_pwm_cycles: 0,
            adc_sample_at: NEVER,
            n_tx_bursts: 0,
            n_adc_samples: 0,
            ticks_per_second,
            wd_cb: CallbackId::NONE.0,
            ctx_id: 0,
            destructive_watchdog: false,
            n_cbus_reads: 0,
            n_cbus_writes: 0,
            n_bad_device: 0,
            n_bad_reg: 0,
            n_width_mismatch: 0,
            sim_card_det: false,
            now: 0,
            calls: PortQueue::default(),
        })
    }

    /// The register model.
    #[must_use]
    pub const fn backend(&self) -> Backend {
        self.backend
    }

    /// The UEMEK's second device and further A/D inputs, `None` on a part with one CBUS device.
    #[must_use]
    pub const fn uemek(&self) -> Option<&Uemek> {
        self.uemek.as_ref()
    }

    /// The same, mutable (the node's section visit, a test's or a scenario's inputs).
    pub const fn uemek_mut(&mut self) -> Option<&mut Uemek> {
        self.uemek.as_mut()
    }

    /// Whether the part answers CBUS device `device`: its own ([`CBUS_DEVICE`](crate::CBUS_DEVICE)), or its second when
    /// it has one ([`Backend::second_device`]).
    #[must_use]
    pub fn answers(&self, device: u8) -> bool {
        device == crate::CBUS_DEVICE || self.second(device)
    }

    /// Whether `device` is the part's second CBUS device ([`Backend::second_device`]); [`Uem::new`] builds its file.
    #[must_use]
    pub(crate) fn second(&self, device: u8) -> bool {
        self.backend.second_device() == Some(device)
    }

    /// Register `reg` of CBUS device `device` when that is the part's second (a UEMEK's device 2's file); 0 for any
    /// other device and past the file's end.
    #[must_use]
    pub fn device_reg(&self, device: u8, reg: u32) -> u16 {
        match self.uemek.as_ref() {
            Some(ek) if self.second(device) => ek.reg.get(reg as usize).copied().unwrap_or(0),
            _ => 0,
        }
    }

    /// Binds the starvation timer to a scheduler callback the caller owns; the id maps to the instance in its holder,
    /// never a file-scope pointer. Unbound, the deadline still advances and a service still latches, but nothing wakes
    /// the run loop.
    pub fn bind_timer(&mut self, cb: CallbackId, ctx_id: u16) {
        self.wd_cb = cb.0;
        self.ctx_id = ctx_id;
    }

    /// The watchdog's mode: strict latches `PWR_OFF` on a starvation, permissive counts it and re-arms. The model's
    /// default is permissive; the runner's is strict (`--wdt-permissive` clears it).
    pub fn set_destructive(&mut self, on: bool) {
        self.destructive_watchdog = on;
    }

    /// Whether the board's light circuit follows DLIGHT's level as it is, 15 at full and 0 dark, with no switch
    /// ([`Uem::lights`]). A board's wiring: no reset moves it and no section holds it.
    pub fn set_light_by_level(&mut self, on: bool) {
        self.light_by_level = on;
    }

    /// Whether the board's KLIGHT circuit has no switch and its LEDs are lit at any level of `DriverPWMR` 7:4 above 0
    /// ([`Uem::lights`]): the 1100's torch, which 08.11 lights without `DriverR` bit 1 and holds at a steady current by
    /// the level \[C:fw, C:run\]. A board's wiring: no reset moves it and no section holds it.
    pub fn set_klight_by_level(&mut self, on: bool) {
        self.klight_by_level = on;
    }

    /// Whether the board wires its FM receiver's sound to MIC3, so that the radio is heard by the early UEM's route and
    /// level whatever the register model ([`Uem::fm_route`], [`Uem::fm_gain`]). A board's wiring: no reset moves it and
    /// no section holds it.
    pub fn set_fm_by_mic3(&mut self, on: bool) {
        self.fm_by_mic3 = on;
    }

    /// The gain the phone gives its own microphone (MIC1) in a call, `MicGainCtrl`'s code: with it
    /// [`Uem::codec_control`] follows the input and the gain the phone selects, a headset's microphone on MIC2 and
    /// nothing on MIC3. `None`, as built: a board that doesn't record it. A board's wiring: no reset moves it and no
    /// section holds it.
    pub fn set_mic_gain(&mut self, own: Option<u8>) {
        self.mic_gain = own;
    }

    /// The gain the phone gives its own microphone while it records a video clip, `MicGainCtrl`'s code, where that is
    /// another than in a call ([`Uem::set_mic_gain`]). `None`, as built: the call's. A board's wiring, as the call's is.
    pub fn set_clip_gain(&mut self, own: Option<u8>) {
        self.clip_gain = own;
    }

    /// Connects UEMINT to the fabric as `source`. Unconnected, the UEM still latches and answers; it raises nothing.
    pub fn connect_int(&mut self, source: NetId) {
        self.int_wired = true;
        self.int_source = u32::from(source.0);
    }

    /// What the runner does to the UEM before the first step: the board's ADC readings in order, its charger levels and
    /// no charger, its accessory levels, no headset and the button up. The inputs change no power state here, so no
    /// port is reached.
    pub fn apply_board(&mut self, cx: &mut Ctx, levels: &BoardLevels<'_>) {
        for &(ch, v) in levels.adc {
            self.set_adc(ch, v);
        }
        self.vchar_present = levels.vchar_in;
        self.vchar_absent = levels.vchar_out;
        self.ichar_on = levels.ichar_on;
        self.ichar_off = levels.ichar_off;
        self.set_charger(cx, &mut (), false);
        self.headset_in = levels.detect_in;
        self.headset_out = levels.detect_out;
        self.hook_open = levels.hook_open;
        self.hook_up = levels.hook_up;
        self.hook_down = levels.hook_down;
        self.set_headset(cx, false);
        self.set_hook(cx, false);
    }
}

/// `ADCSDR`'s delay code in microseconds, as the model takes it: the firmware's conversion `(us - 93) / 61 + 2` (06.34
/// `0x0111263A`) inverted at the low end of each code's interval \[D\], 32 µs for code 1 \[S\], 0 for 0.
#[must_use]
pub const fn adc_sample_delay_us(code: u8) -> u32 {
    match code {
        0 => 0,
        1 => 32,
        c => 93 + (c as u32 - 2) * 61,
    }
}

/// The register file is reached through CBUS alone ([`Uem::cbus_read`], [`Uem::cbus_write`]). The trait gives the
/// known-limitations row, the peek and the reset; its `read` and `write` dispatch through the table at the last CBUS
/// access's time, as the trait requires.
impl Device for Uem {
    /// Its known-limitations row (`ngfxe-pmic-uem::uem`).
    const FIDELITY: Fidelity = Fidelity {
        device: "uem",
        rung: Rung::L1,
        target: Rung::L2,
    };

    /// A register read at `a.off = reg << 1`.
    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        self.dispatch_read(a, fx)
    }

    /// A register write at `a.off = reg << 1`.
    fn write(&mut self, a: &Access, value: u32, fx: &mut Effects) {
        self.dispatch_write(a, value, fx);
    }

    /// Every reader is pure, so a peek is a read, at the last access's time.
    fn peek(&self, off: u32, _: Width) -> Option<u32> {
        Some(self.peek_at(self.now, off))
    }

    /// As [`Uem::reset`].
    fn reset(&mut self, kind: ResetKind, cx: &mut Ctx) {
        Uem::reset(self, kind, cx);
    }
}
