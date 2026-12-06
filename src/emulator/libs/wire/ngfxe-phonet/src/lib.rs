// SPDX-License-Identifier: MPL-2.0

//! FBUS v2 framing (the codec under the PC's engines), the ISI header, and the Phonet file system's messages.
//!
//! Nothing here is snapshot state: a restore re-plugs the host links. `no_std` + `alloc`, no host access, no global
//! state.

#![no_std]

extern crate alloc;

pub mod fbus;
pub mod fs;
pub mod isi;
pub mod text;
