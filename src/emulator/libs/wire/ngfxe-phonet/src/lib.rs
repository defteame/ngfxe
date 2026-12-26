// SPDX-License-Identifier: MPL-2.0

//! FBUS v2 framing (the codec under the PC's engines), the ISI header, and the messages of the phone's services a PC
//! asks: the file system's, the phonebook's, the text messages', the calendar's and the security service's. And
//! what a person has on a SIM card, in the card's own records ([`sim`]), and the contacts of a phone that must not be
//! asked for them, in the records of its memory ([`store`]).
//!
//! Nothing here is snapshot state: a restore re-plugs the host links. `no_std` + `alloc`, no host access, no global
//! state.

#![no_std]

extern crate alloc;

pub mod cal;
pub mod fbus;
pub mod fs;
pub mod isi;
pub mod pbk;
pub mod scan;
pub mod security;
pub mod sim;
pub mod sms;
pub mod store;
pub mod text;
