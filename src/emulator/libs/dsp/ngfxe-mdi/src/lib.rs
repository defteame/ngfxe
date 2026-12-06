// SPDX-License-Identifier: MPL-2.0

//! The MDI mailbox's codec and the DSP programs' message vocabulary: geometry, rings and records, the transcript and
//! its tap.
//!
//! The MDI is the MCU↔DSP mailbox in the API RAM. This crate is pure: everything takes the backing store as
//! `(buf, mask, addr)` and knows no machine, no device and no interrupt, so a test runs it against a plain array. The
//! machine's MDI block (the store, the `mdi` section, the interrupt logic) is `ngfxe_ip_upp::mdi`.
//!
//! **The three rules** (each measured twice \[C\]: on DCT-3/MAD2 and on RH-20's own `hw_mdi_*`):
//!
//! 1. *Faithful producer*: advance your own cursor, never the peer's ([`Ring::advance_head`] and
//!    [`Ring::advance_tail`] each write one cell).
//! 2. *Records may straddle the wrap*: [`produce`] and [`Ring::read_elems`] run on modulo the slot count rather than
//!    relocating a record.
//! 3. *Reserve one slot*: usable capacity is [`M2D_CAPACITY`] = 249 of 250 ([`Ring::space`]).
//!
//! - **The geometry** ([`WIN_BASE`] …, [`Layout`]): the first layout's constants and a DSP program's own layout, which
//!   the node builds from the program's descriptor.
//! - **The ring** ([`Ring`], [`rd16`], [`wr16`]): the cells and a ring's cursor arithmetic, as the reference
//!   implementation (`docs/architecture/overview.md#the-reference-implementation`) does it.
//! - **The records** ([`produce`], [`consume`], [`Window`]): the record layer and the window's six counters.
//! - [`transcript`] and [`tap`]: the canonical transcript and the tap that writes it from the API RAM; [`mdit`], its
//!   file.
//! - [`msg`]: the DSP programs' message vocabulary: the resources, the message ids and layer 1's codes the MCU and
//!   the DSP's code exchange. [`dspmif`]: the DSP memory interface's register offsets and its start value.
//!
//! `no_std` + `alloc`; no host access, no global state, no floating point; nothing allocates per record on the hot
//! path (a [`transcript::Transcript`] allocates only when it keeps what it is given).

#![no_std]

extern crate alloc;

pub mod dspmif;
mod geometry;
pub mod mdit;
pub mod msg;
mod record;
mod ring;
pub mod tap;
pub mod transcript;

pub use geometry::{
    API_SIZE, CURSOR_BASE, CURSOR_END, D2M_BASE, D2M_HEAD, D2M_TAIL, DSP_FN_HI, DSP_FN_LO, ELEM_BYTES, Layout,
    M2D_BASE, M2D_CAPACITY, M2D_HEAD, M2D_TAIL, MACHINE_MASK, MAX_API_BYTES, MAX_MSG_WORDS, MAX_RECORD_BYTES,
    MAX_SLOTS, RECORD_BYTES, SLOTS, STORE_BYTES, WIN_BASE, WIN_SIZE,
};
/// The ISI/PhoNet record header \[C\]: its offsets, the DSP mailbox's media and device bytes, the length and the
/// elements a record occupies (`ngfxe-phonet`'s, read by both sides of the mailbox).
pub use ngfxe_phonet::isi;
pub use record::{Consumed, Counters, MdiResult, Produced, Window, consume, produce};
pub use ring::{Ring, off, rd16, wr16};
pub use tap::MdiTap;
pub use transcript::{Dir, Entry, Transcript, TranscriptSink};
