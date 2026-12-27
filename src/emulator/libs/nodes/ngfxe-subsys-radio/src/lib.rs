// SPDX-License-Identifier: MPL-2.0

//! The radio's join as nodes compose it: the modem front end's windows and sequencers to the board's RF die, the noise
//! floor and the cell's air. It says what the receive path hears, and where the transmit samples go. The node owns the
//! parts and lends them for a call ([`Join`]): the UPP's MFI (its receive and transmit
//! paths and its sequencers, `ngfxe_ip_upp::mfi`), the board's RF die (`ngfxe_part_rf::RfDie`), the noise floor
//! (`ngfxe_subsys_lead3::rx`) and, with a cell on the air, the cell's air ([`CellAir`]). The network is the world's,
//! handed to the node as the radio layer's port (`ngfxe_bts::Network`) and lent with a call that may advance it.
//!
//! The receiver follows the CTSI's receive window. With no cell on the air each completed block is the noise floor's.
//! With one, the burst front end (`ngfxe_bts::Bts`, section `net.air`) is pushed a frame at a time at the network's due
//! time and heard at each window sample instant (`Bts::hear`), at the carrier and the gain the RF die is set to. The
//! running block's samples are heard before anything changes them (a frame pushed, a sequencer's entry, a DSP write
//! reaching the die or the sequencers), so each sample sees the die and the air as at its instant. A completed block
//! goes into the MFI's FIFO. The transmit window's samples go to the network's receiver when the window closes, on the
//! uplink of the channel the die transmits on.
//!
//! The level \[S, calibrated on RM-37's builds\]: a signal of P dBm at the antenna through the receive chain's gain G dB
//! (0 dB before a gain word) has an amplitude of `REF_AMP · 10^((P + G − CAL_DBM) / 20)` LSB ([`cell_format`]); the
//! cell's own noise floor goes through the same gain.
//!
//! On a board whose RF die names a receive delay a completed block travels the delay line ([`RxDelay`]) to the MFI's FIFO,
//! with the network on or off alike; a block still on its way at the window's close is dropped.
//!
//! The UPP's and TIKU's nodes hold the same join of their own with this delay line, the UPP's with the scheduled frames
//! its other RF dies need too; both can take this one over.

#![no_std]

mod cell;
mod delay;
mod join;

pub use cell::{
    CAL_DBM, CELL_SECTION, CELL_STATE_VERSION, CellAir, CellRx, CellTx, REF_AMP, TX_FORMAT, TX_WORDS, cell_carrier,
    cell_format,
};
pub use delay::{DELAY_BLOCKS, DELAY_SECTION, DELAY_STATE_VERSION, RxDelay};
pub use join::{Events, Join, due};
