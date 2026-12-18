// SPDX-License-Identifier: MPL-2.0

//! The UEM's device tests. Their expected values are the model's contract and the firmware's facts. A level-2 test:
//! no ARM core, no firmware, no board data. Every test that drives a UEM ends with the section round trip
//! (`Bench::round_trip_at_end`).
//!
//! The parts in `uem/` hold the tests by subject (`adc::test_uem_adc`); `uemek` tests the UEMEK, `ueme` the 6230's
//! UEME on the UEMEK's model, and `uemclite` the 1600's UEMCLite. This file holds the call sites and `purx_at` they
//! share.

#[path = "uem/adc.rs"]
mod adc;
#[path = "uem/burst.rs"]
mod burst;
#[path = "uem/cbus.rs"]
mod cbus;
#[path = "uem/irq.rs"]
mod irq;
#[path = "uem/power.rs"]
mod power;
#[path = "uem/registers.rs"]
mod registers;
mod support;
#[path = "uem/uemclite.rs"]
mod uemclite;
#[path = "uem/ueme.rs"]
mod ueme;
#[path = "uem/uemek.rs"]
mod uemek;
#[path = "uem/watchdog.rs"]
mod watchdog;

use ngfxe_device_bench::round_trip_bytes;
use ngfxe_emu_bus::{Device, Rung, Slot};
use ngfxe_emu_core::{AccessCtx, FaultPolicy, ResetKind, ResultCode, Time};
use ngfxe_pmic_uem::{
    ADC_CH_BSI, ADC_CH_HOOK, ADC_CH_ICHAR, ADC_CH_VCHAR, ADC_CHANNELS, ADC_MASK, Backend, CBCTRL_CH_SHIFT,
    CBCTRL_START, CBUS_DEVICE, NREGS, POWERUP_US, RTCCALR_RESET, RtcState, STATUS_CHARGER, STATUS_PWRONX,
    SecurityResponse, UEMK_EDGE_REGS, Uem, WDR_KICK, WDR_RESET, adc_sample_delay_us, cha, int, mode, off_cause,
    reg_bits, reg_name,
};
use support::desc::{InitEntry, apply_poweron_table, desc_index, desc_mask};
use support::{Bench, TPS, UEMINT_SRC};

// Real 04.08 call sites, so a diagnostic points at the firmware behind the check.
const PC_HW_AD_READ: u32 = 0x0134_B2BC;
const PC_WDOG_KICK: u32 = 0x0134_D998;
const PC_UEM_INIT: u32 = 0x0134_D72C;
const PC_RTC_READ: u32 = 0x0115_1EEC;
const PC_RTC_CLRDAY: u32 = 0x0115_20E2;
const PC_UEM_ISR: u32 = 0x0122_E15E;
const PC_PWRKEY_Q: u32 = 0x010F_34D4;
const PC_ALARM_SET: u32 = 0x0115_1FC8;
const PC_EM_HANDLER: u32 = 0x0112_9C9E;
const PC_PWM_SET: u32 = 0x0111_2BD0;
const PC_SIM_ISR: u32 = 0x010E_0786;
const PC_HEAD_ISR: u32 = 0x0110_AD58;
const PC_AD_SAMPLE_SET: u32 = 0x010D_2712;
const PC_EM_SAMPLE: u32 = 0x0113_B606;

/// The tick at which a power-up sequence started at `t` releases PURX.
fn purx_at(t: u64) -> u64 {
    t + u64::from(POWERUP_US) * TPS / 1_000_000
}
