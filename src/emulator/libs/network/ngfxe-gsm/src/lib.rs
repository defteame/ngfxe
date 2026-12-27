// SPDX-License-Identifier: MPL-2.0

//! Pure 3GPP codecs: IEs, CSN.1, LAPDm, RR/MM/CC/SMS/GMM/SM, LLC, SNDCP, RLC/MAC, TDMA, 45.003 channel coding, 45.002
//! bursts. Each module cites its 3GPP clauses.
//!
//! Every encoder's octets are fixed to the byte, padding included, and so are the quirks a caller or a saved buffer
//! can see: a NUL-terminated string written into a fixed buffer leaves the bytes after its NUL (such buffers are
//! saved whole), and unsigned arithmetic wraps at its width ([`tdma::t3p`] of a non-SCH frame). The virtual network
//! (`ngfxe-vnet`) and the HLE's layer 1 (`ngfxe-dsp-hle-mdi`) both build on these codecs, so they agree on every
//! block.
//!
//! Pure means no host access, no global state and no allocation on any codec path (`no_std` + `alloc`). Two parts
//! keep state that a snapshot saves through their `Visit`: [`lapdm`]'s link, in the network's `net` section, and
//! [`coding::interleave`]'s block-diagonal interleavers, in the burst front end's `net.air`.
//!
//! [`coding`] and [`burst`] serve LLE mode only: in HLE mode the HLE and the virtual network exchange layer-2 blocks.

#![no_std]

extern crate alloc;

pub mod band;
pub mod burst;
pub mod cbs;
pub mod coding;
pub mod csn1;
pub mod ie;
pub mod l3;
pub mod lapdm;
pub mod lcs;
pub mod llc;
pub mod rlcmac;
pub mod sm;
pub mod sms;
pub mod sndcp;
pub mod ss;
pub mod tdma;

/// The spare padding octet `0010 1011`, filling the octets a message leaves unused: a LAPDm frame past its information
/// field (44.006 fill octets), System Information and assignment rest octets past their last field (44.018 s10.5.2,
/// which also defines CSN.1's L and H by it: [`csn1`]) and an RLC/MAC block past its message or data (44.060 s11).
pub const PAD: u8 = 0x2B;
