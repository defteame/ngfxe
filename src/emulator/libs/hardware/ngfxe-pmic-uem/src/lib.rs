// SPDX-License-Identifier: MPL-2.0

//! The UEM companion (UEMK_EDGE, UEMEK, UEMCLite): interrupts, RTC, power key and sequence, watchdog, charger, ADC, SIM
//! supply, audio out. It sits behind CBUS device 1 (a UEMEK also at device 2).
//!
//! Device 1 holds thirty-two CBUS registers. Five are a different register on the read port than on the write port,
//! one runs a starvation timer that powers the phone off, one returns a 10-bit ADC result, and four form an interrupt
//! controller whose output, UEMINT, is CTSI source 0x400.
//!
//! [`Uem`] saves the `upp.uem` section (version [`STATE_VERSION`]). Every register, tick, reset and input keeps the
//! behaviour the goldens record: the values read, the raises and lowers of UEMINT, the watchdog's scheduler posts
//! (deferred and counted inside a bracket, cancel-and-post outside one), the counters and the stderr lines. Latent
//! defects (the watchdog's 32-bit delta) are kept and documented where they live; fixing one is a golden move.
//!
//! [`Backend`] picks the register model by register map: UEMK_EDGE serves both UEMK parts (UEMK_EDGE and UEMK 4.4),
//! UEMEK, the early UEM and UEMCLite each serve themselves. The operations take one generic, [`UemPorts`], for what
//! the UEM calls in the models around it; the node implements it. The UEMEK's second device
//! ([`uemek::Uemek`]) and LLE mode's DBUS target ([`dbus::Dbus`]) each save a separate section, which the node
//! registers only for a UEMEK or in LLE mode.
//!
//! `no_std`; no allocation per access (only the rare stderr lines allocate), no `dyn` on the access path, no host
//! access, no global state.

#![no_std]

extern crate alloc;

mod backend;
mod cbus;
mod consts;
pub mod dbus;
pub mod level;
mod out;
mod ports;
mod regs;
mod uem;
pub mod uemek;

pub use backend::{Backend, UEMCLITE_MODE_NAMES};
pub use cbus::Transfer;
pub use consts::{
    ADC_CH_BSI, ADC_CH_BTEMP, ADC_CH_HEAD, ADC_CH_HOOK, ADC_CH_ICHAR, ADC_CH_VBAT, ADC_CH_VCHAR, ADC_CHANNELS,
    ADC_MASK, CBCTRL_CH_SHIFT, CBCTRL_START, CBUS_DEVICE, NREGS, POWERUP_US, RTCCALR_RESET, SECTION, STATE_VERSION,
    STATUS_CHARGER, STATUS_PWRONX, WDR_KICK, WDR_RESET, audio, cha, int, mode, off_cause, on_cause, reg,
};
pub use out::{Buzzer, Lights, Vibra, buzzfreq_word};
pub use ports::{ChargeSwitch, UemPorts};
pub use regs::{UEMCLITE_REGS, UEMEK_REGS, UEMK_EDGE_REGS, reg_bits, reg_name};
pub use uem::{BoardLevels, RtcState, SecurityResponse, Uem, adc_sample_delay_us};
