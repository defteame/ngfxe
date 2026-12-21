// SPDX-License-Identifier: MPL-2.0

//! The emulator's test support: the toy phone node (a node crate template), the run-ahead node, the 9500-shaped toy
//! pair, and trial programs made in code. Emulator-side fixtures live here because `ngfxe-testkit` holds only what the
//! tools crates' tests may use (the base crates, `ngfxe-fw-core` and the host services).
//!
//! - [`phone`]: the toy phone node, the template a node crate starts from.
//! - [`run_ahead`]: real cores, an ARM MCU and one or two Lead3 DSPs on one fabric, in a twin and a fast shape.
//! - [`pair`]: two toy nodes joined as the Nokia 9500's modem and application engine are, for a joined machine.
//! - [`synthetic`]: the synthetic trial's program (744 bytes made in code), opened where no die is needed.
//!
//! What a crate's own tests share without a machine stays beside that crate: the session protocol's value generator
//! (`ngfxe_emu_proto::testing`, feature `testing`), the DCT-4 die's DSP side on the Lead3 core's bare bus
//! (`ngfxe_c55x_kit::dct4`), the content the install tests use (`ngfxe_content::fixture`, feature `fixture`).
//!
//! **The tools-track rule.** `repo-policy.toml`'s allow-list for the tools track does not hold this crate, and
//! `check-layers` follows every tools-track crate's dependencies transitively, dev-dependencies included, so no tools
//! crate can reach it.

pub mod pair;
pub mod phone;
pub mod run_ahead;
pub mod synthetic;
