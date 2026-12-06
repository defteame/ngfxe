// SPDX-License-Identifier: MPL-2.0

//! The burst modem: an [`AirBurst`](crate::burst::AirBurst) to the samples a receive window holds
//! ([`Iq`](crate::iq::Iq) in an [`IqFormat`](crate::iq::IqFormat)), and a window's samples back to a burst's bits.
//!
//! - [`gmsk`]: 45.004 §2's modulator in fixed point.
//! - [`channel`]: a seeded channel, its generator in state: a raw bit-error rate injected before modulation (graded by
//!   45.008's RXQUAL classes), additive white Gaussian noise at an Eb/N0, frequency and timing offsets, a static
//!   second path.
//! - [`demod`]: the reference receiver, for the tests and for the network hearing a handset that modulates its own
//!   bursts (`ngfxe-bts`'s `uplink`). The handset's receiver is always its own DSP code.
//!
//! The network takes an uplink [`AirBurst`](crate::burst::AirBurst)'s bits as they are, from a caller that has them or
//! from the reference receiver's decision.
//!
//! Integer arithmetic throughout ([`crate::fixed`]): the same seed and bursts give the same samples on every host and
//! in the web build.

pub mod channel;
pub mod demod;
pub mod gmsk;
