// SPDX-License-Identifier: MPL-2.0

//! The bands' carriers (3GPP TS 45.005 §2): each band's ARFCNs in runs, in the order layer 1's power scan sweeps
//! them. Defined in `ngfxe-net-vocab` (through `ngfxe-emu-core`), which the RF part (`ngfxe-part-rf`) also reads.

pub use ngfxe_emu_core::band::{Arfcns, DCS1800, GSM900, PCS1900};
