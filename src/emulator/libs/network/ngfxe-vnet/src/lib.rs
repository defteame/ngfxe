// SPDX-License-Identifier: MPL-2.0

//! The virtual GSM network: cell, BSC/MSC, SMSC, call control, GPRS, the host script API. One cell, and behind it
//! enough BSC, MSC, SMSC and SGSN for a handset to camp, register, send and receive text messages, make and take calls
//! and attach to GPRS, behind the radio boundary [`ngfxe_um::AirL2`].
//!
//! **The cell.** A BTS transmitting on TS0 of its BCCH carrier what 3GPP TS 45.002 combination IV puts there (one CCCH
//! not combined with SDCCHs, nine CCCH blocks): FCCH, SCH, TS 44.018's System Information on the BCCH, paging and
//! access grants on the CCCH. It answers an access burst with an SDCCH/8 on another timeslot (combination VII). Behind
//! each dedicated channel sit the network side of LAPDm (`ngfxe_gsm::lapdm`) and the procedures of 44.018 (RR), 24.008
//! (MM, CC) and 24.011 (SMS); GPRS is opt-in (`gprs=1`: RLC/MAC on a PDCH, LLC, GMM). One cell only: no handover,
//! hopping or ciphering (`docs/reference/known-limitations.md#other-limits`).
//!
//! **Where it meets the phone.** In LLE mode at the radio interface: `ngfxe-bts` sends each downlink burst as the
//! complex baseband samples the phone's MFI hands its DSP, on the carrier and at the gain the firmware sets in the RF
//! chip, and hears the samples the DSP transmits; the phone's own DSP code modulates, demodulates and decodes them.
//! `ngfxe-bts` drives this engine through [`AirL2`] ([`Vnet`] is its `ngfxe_bts::Engine`), so nothing of the engine
//! changes. In HLE mode a model replaces the DSP's layer 1 and exchanges 23-octet layer-2 blocks with the network
//! through [`AirL2`]. Either way the firmware's GSM/GPRS stack above layer 1 runs unchanged.
//!
//! **Time.** The network has no tick: its clock [`Vnet::now`] advances only through [`AirL2::clock`]. The far end's
//! timed actions run from the runner's 4,096-step network pump ([`Vnet::pump`], item 17 of
//! `docs/architecture/machine.md#the-step`); LAPDm's T200 and the release guard count the downlink blocks the DSP
//! pulls.
//!
//! **State** is saved field for field and buffer for buffer (fixed arrays with their stale tails, wrapping unsigned
//! counters) in the `net` section ([`SECTION`], version [`STATE_VERSION`]; `state.rs`). A layout change takes a new
//! version and moves the schema goldens (`tests/golden/schema/`). The host's script is the run's input, not state.
//!
//! **Lines.** The protocol trace (`VNET …`, under `--dsp-log`) and the host's lines (`NET …`, unless `--quiet`) go to
//! the caller's [`Effects`] with [`Effects::print`], in their pinned order.
//!
//! **Who holds it.** The assembly builds the network beside the phone and hands the node whose radio camps on it one
//! port, `ngfxe_bts::Network` (`handset.rs`). The assembly calls the host's side itself (the script, the pump, the
//! operator's services in `operator.rs`); no node names this crate.
//!
//! `no_std` + `alloc`; no host access, no global state; no allocation on the steady path (a line allocates only when
//! printed).

#![no_std]

extern crate alloc;

use core::fmt;

use ngfxe_emu_core::net_options::Internet;

pub use ngfxe_emu_core::Effects;
pub use ngfxe_um::{AirClock, AirL2, Cs, L2Block, PdchBlock, UmBlock, UmChan};

pub mod broadcast;
mod bss;
mod cc;
pub mod cell;
mod clock;
pub mod farend;
pub mod gprs;
mod handset;
mod host;
pub mod mailbox;
pub mod mms;
mod msc;
mod operator;
pub mod ota;
pub mod position;
mod second;
mod sections;
pub mod services;
mod smart;
mod smsc;
mod state;
pub mod stream;
mod twin;

// The burst front end's settings, speech source and codec, re-exported: the assembly reaches the radio layer only
// through the network.
use bss::AGCH_Q;
pub use bss::{
    CALL_PAGE_TRIES, CHAN_SDCCH8, CHAN_TCHF, Call, CallState, DED, Dedicated, HOST_MAX, Lines, NetConfig, NetStatus,
    OtherCall, PAGE_TRIES, Purpose, SUBCH, SmsState, Subscriber, Vnet, Wait,
};
pub use cell::{A3A8, Auc, VnetCell};
pub use gprs::sgsn::{GmmState, Sgsn};
pub use gprs::{DlState, DlTbf, Gprs, Poll, UlTbf};
pub use host::{BadEvent, HostEv};
pub use ngfxe_bts::AirConfig;
pub use ngfxe_bts::speech::{Codec, Speech};
/// The operator's Sync service, as a computer at the phone has it for a while.
pub use ngfxe_ipnet::sync::Service as SyncService;
pub use ota::{Carry, Handset, Ota, Settings, SettingsFormat, Takes};
pub use sections::NetSection;
use smsc::SMS_Q;
pub use smsc::{HeldSms, SC_RETRY_S};
pub use state::{SECTION, STATE_VERSION};

/// A NUL-terminated string in a fixed buffer, shown up to the NUL with non-UTF-8 bytes as U+FFFD (only the host's
/// text, UTF-8, is not ASCII).
pub(crate) struct CStr<'a>(pub(crate) &'a [u8]);

impl fmt::Display for CStr<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for chunk in ngfxe_gsm::ie::cstr(self.0).utf8_chunks() {
            f.write_str(chunk.valid())?;
            if !chunk.invalid().is_empty() {
                f.write_str("\u{FFFD}")?;
            }
        }
        Ok(())
    }
}

/// Octets, each as a space and two upper-case hex digits.
pub(crate) struct Hex<'a>(pub(crate) &'a [u8]);

impl fmt::Display for Hex<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for b in self.0 {
            write!(f, " {b:02X}")?;
        }
        Ok(())
    }
}

/// A `VNET …` protocol-trace line, printed only with the trace on.
macro_rules! vlog {
    ($n:expr, $fx:expr, $($a:tt)*) => {
        if $n.log {
            $fx.print(ngfxe_emu_core::Stream::Stdout, format_args!($($a)*));
        }
    };
}

/// A `NET  …` line for the host, printed unless quiet.
macro_rules! vout {
    ($n:expr, $fx:expr, $($a:tt)*) => {
        if $n.out {
            $fx.print(ngfxe_emu_core::Stream::Stdout, format_args!($($a)*));
        }
    };
}

pub(crate) use {vlog, vout};

/// Adds one to a counter, wrapping at 2^32 (saved counters wrap).
pub(crate) fn inc(c: &mut u32) {
    *c = c.wrapping_add(1);
}
