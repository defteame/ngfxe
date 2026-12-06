// SPDX-License-Identifier: MPL-2.0

//! The MCU's windows onto the banks it shares with the DSP in the one fabric: `ngfxe_subsys_lead3::fabric::banks` (a
//! device over the banks' stores, and the MCU's and BRAIN's half of the ownership monitor), with the node's masters
//! named ([`crate::masters::Named`]).

pub(crate) use ngfxe_subsys_lead3::fabric::banks::Window;

/// The MCU's windows onto the shared banks, the node's masters named.
pub(crate) type BankWindows = ngfxe_subsys_lead3::fabric::banks::BankWindows<crate::masters::Named>;
