// SPDX-License-Identifier: MPL-2.0

//! Rust against Rust: `ngfxe-ab`, a branch's A/B of two `ngfxe` binaries on the same dies, every file compared,
//! golden moves named. The legs and the verdict are [`ab`]'s; `regions` names an address for the DR4T comparison and
//! [`scratch`] keeps runs outside every git tree. The cache, the dies and the job quota come from the test kit
//! (`ngfxe_testkit::corpus`, `ngfxe_testkit::trial::jobs`); step counts are read as the runner reads them
//! (`ngfxe_emu_spec::count::parse_count_all`).
//!
//! Nothing here ships: `cargo xtask parity ab …` builds the two `ngfxe` binaries and runs `ngfxe-ab` in the `gate`
//! profile, and `ngfxe-tests` runs its negative controls (`tests/tests/parity_ab.rs`).

pub mod ab;
pub mod error;
mod regions;
pub mod scratch;

pub use error::Error;
pub use scratch::Scratch;
