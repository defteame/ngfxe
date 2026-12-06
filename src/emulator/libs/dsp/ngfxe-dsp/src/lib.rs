// SPDX-License-Identifier: MPL-2.0

//! The MDI boundary of the UPP's MCU-DSP mailbox: the mailbox model's contract and ports, Null, Replay and Shadow's
//! comparator. What crosses the mailbox (its geometry, rings, records, the transcript, its file and the tap) is
//! `ngfxe_mdi`'s, whatever implementation is behind it. ISA-neutral, not chip-neutral: the contract is the UPP's
//! mailbox (DSPMIF's write, the CTSI's registered event and sleep port, the API RAM through [`MdiPort`]).
//!
//! - [`MailboxModel`] ([`model`]): the contract of a timed model behind the mailbox, implemented by [`NullDsp`],
//!   [`ReplayDsp`] and `ngfxe-dsp-hle-mdi`'s `HleDsp` (the HLE, a fast stand-in for the DSP's program). LLE mode, the
//!   default, implements none of it: the DSP's own code runs on ngfxe's Lead3 core as the node's agent
//!   (`ngfxe-subsys-lead3`, which does not depend on this crate), and the MCU meets it through the hardware.
//! - [`ports`]: [`DspPorts`], a model's only way out. The HLE's back doors go through them (the list is
//!   `ngfxe-dsp-hle-mdi`'s README, *The back doors*).
//! - [`mdi`]: [`MdiPort`], the HLE's port onto the API RAM and the mailbox's records, and [`WindowPort`], the port over
//!   a codec window and a buffer.
//! - [`slot`]: [`DspSlot`], what sits behind one DSP's interface ([`DspImpl`]).
//! - [`shadow`]: `Shadow`'s comparator, the DSP's d2m records paired against a model's predictions per message class.
//!
//! `no_std` + `alloc`; no host access, no global state, no floating point; nothing allocates per record on the hot
//! path.
//!
//! [`DspImpl`]: ngfxe_emu_core::DspImpl

#![no_std]

extern crate alloc;

pub mod mdi;
pub mod model;
pub mod null;
pub mod ports;
pub mod replay;
pub mod shadow;
pub mod slot;

pub use mdi::{MdiPort, WindowPort};
pub use model::MailboxModel;
pub use null::NullDsp;
pub use ports::{Arrivals, DspPorts, DynWiring, McuPeek, MicPort, NoPort, SccRead, SleepPort, Tone, VoicePort, Wiring};
pub use replay::{ReplayDsp, ReplayStats};
pub use slot::{DspSlot, ShadowHalf};
