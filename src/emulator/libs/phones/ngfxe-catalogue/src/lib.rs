// SPDX-License-Identifier: MPL-2.0

//! The catalogue of the enabled families, the only way to their products, and the resolver from an image to a legal
//! board.
//!
//! - [`CATALOGUE`]: the enabled families' products, boards, pairings and builds in a fixed order (`upp` by default,
//!   `tiku` and `wd2` off by default); [`Catalogue::reference`] is the four reference boards.
//! - [`resolve()`]: image identity → pairing → the first legal board, or `--board`; no default board.
//! - [`machine_config_hash`]: the configuration hash snapshots and traces carry ([`hash`]).
//! - [`Catalogue::board_list`]: `--board list`.
//! - [`face`], [`card`], [`fitted`]: a board as a skin, a launcher and a kept phone read it.
//! - [`modelled()`]: whether this build can model a board; the resolver refuses one it cannot.
//! - [`dsp`]: the DSP slots as firmware data.
//! - [`support`]: the table of what this ngfxe runs and builds, as the apps show it.
//! - [`ids`]: product slugs, build ids and die ids.
//! - [`held`]: the models of the families a build may leave out, named for a build without them, and the models the
//!   apps hold back until they run at real time.
//! - [`network`]: what the apps' operator network gives a phone beyond its defaults.
//! - [`lights`], [`connectors`], [`composition()`]: a board's lights, connectors and paired components held to their
//!   rules.
//! - [`caps`]: the content caps indexes, which link no catalogue.
//! - [`media`]: a board's flash dies.
//! - [`corrections`]: the UPP8M v3 dies' ids as the boards had them before their correction, for earlier snapshots.
//!
//! The image identity is an input here ([`FirmwareIdentity`]); `ngfxe-fw-mcu` parses the image.

#![no_std]

extern crate alloc;

pub mod caps;
pub mod card;
pub mod catalogue;
pub mod composition;
pub mod connectors;
pub mod corrections;
mod cstr;
pub mod dsp;
pub mod face;
pub mod fitted;
pub mod hash;
pub mod held;
pub mod ids;
pub mod lights;
mod list;
pub mod media;
pub mod modelled;
pub mod network;
pub mod resolve;
pub mod support;

pub use catalogue::{CATALOGUE, Catalogue, REFERENCE_BOARDS, ReferenceView, is_reference};
pub use composition::composition;
pub use hash::{machine_config_hash, machine_config_id, machine_digest, pinned_digest};
pub use list::{OnePackage, one_package};
pub use modelled::{modelled, modelled_with};
pub use resolve::{FirmwareIdentity, Refusal, RefusalKind, Resolved, legal, mcusw_cmp};

/// Resolves an image identity and an optional `--board` against [`CATALOGUE`].
pub fn resolve(identity: &FirmwareIdentity<'_>, board: Option<&str>) -> Result<Resolved, Refusal> {
    CATALOGUE.resolve(identity, board)
}

/// The content caps (`ngfxe_desc::content`) of the build whose product carries `designator` and whose MCU software is
/// `version`, spelled as in the image's identity (`RH-20`, `a4.08`); `None` when no family measured that build. The
/// install flow plans with it.
///
/// It reads each family's flat caps index ([`caps`]), so a module that links only this (the PC module) carries no
/// catalogue. [`Catalogue::content_caps`] is the same lookup over a catalogue.
#[must_use]
pub fn content_caps(designator: &str, version: &str) -> Option<&'static ngfxe_desc::content::ContentCaps> {
    caps::for_build(designator, catalogue::version_spelled(version)?)
}
