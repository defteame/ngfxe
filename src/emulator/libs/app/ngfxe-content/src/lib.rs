// SPDX-License-Identifier: MPL-2.0

//! Content for the phone: kinds sniffed from bytes, bounded parsers, the match with a build's content caps, install
//! plans (`docs/architecture/apps.md#content-install`). What a person drops onto the emulated phone (a Java app, a
//! tone, a picture, a business card, a calendar entry) is recognised from its bytes, checked with bounded parsers,
//! matched with what the build takes (`ngfxe_desc::content::ContentCaps`) and turned into an install plan, the route
//! and its ordered PC operations as data, then carried out as the virtual PC's jobs (`ngfxe_pc::job`) over the phone's
//! own cable or infrared, each built from the phone's answers to the ones before ([`Install`]). The phone's firmware
//! does the installing; nothing here writes the phone. Music and video clips are told from their frames ([`audio`]);
//! any other file goes only into a folder a person chose, as a PC's file browser puts one. The modules are listed in the
//! README.
//!
//! The Phonet file system's requests and answers that carry a plan's file-system operations, and the phone's file CRC
//! they are checked with, are [`ngfxe_phonet::fs`]'s; a JAR is read by `ngfxe-zip` on a JAR's rules ([`zip`]); the kinds,
//! the pictures' and tones' headers, the manifest and the JAD are `ngfxe-media`'s.
//!
//! The plans follow each build's content caps (`ngfxe-desc`), measured on its die \[C\] or derived from a sibling
//! build.
//!
//! `no_std` + `alloc`: it builds for `wasm32-unknown-unknown` and `wasm32v1-none` (the web build plans in its worker).
//! Every parser is fuzzed (`ngfxe-fuzz`'s `content` harness).
//!
//! Behind the feature `fixture`, never in a product's build: the content the tests install, made in code (a MIDlet's
//! class files, JAR and JAD, a MIDI file, a picture of each format, a vCard and a vCalendar).

#![no_std]

extern crate alloc;

pub mod audio;
pub mod drive;
#[cfg(feature = "fixture")]
pub mod fixture;
pub mod install;
pub mod midlet;
pub mod plan;
pub mod sniff;
pub mod versit;
pub mod why;
pub mod zip;

pub use drive::{DriveTo, path_on};
pub use install::{FolderPut, Install, JobOptions, Next};
/// What [`sniff()`] gives.
pub use ngfxe_media::Kind;
pub use plan::{
    Content, InstallPlan, Item, Options, PcOp, PlanFile, PutInto, Refusal, gather, gather_from, goes_into, no_route,
    plan, plan_all, plan_route, routes_for,
};
pub use sniff::sniff;
pub use why::Why;
