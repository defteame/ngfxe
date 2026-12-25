// SPDX-License-Identifier: MPL-2.0

//! IPv4, ICMP echo, UDP, a TCP whose state is plain data, and DNS messages.
//!
//! [`wire`] reads and writes the packets, [`tcp`] keeps connections, [`dns`] reads a query and writes its answer.
//! Nothing here opens a socket, reads a clock or draws a random number: the caller hands in packets and the time, and
//! takes packets out.
//!
//! The operator's IP network (`ngfxe-ipnet`) and a PC at a phone's port (`ngfxe-pc`) both use it.
//!
//! `no_std` + `alloc`.

#![no_std]

extern crate alloc;

pub mod dns;
pub mod tcp;
pub mod wire;
