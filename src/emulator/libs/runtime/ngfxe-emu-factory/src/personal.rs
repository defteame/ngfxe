// SPDX-License-Identifier: MPL-2.0

//! A firmware image built from a person's own firmware package (`docs/guide/running-ngfxe.md#the-firmware-you-bring`):
//! the files they give, identified by their bytes, and a recipe's die built from them. Both apps' cores share this
//! host-free half (the desktop on its own thread, the browser's worker over its storage).
//!
//! - [`identify()`], [`identify_files`]: what a file or folder is (an installer, a product file, a package's files given
//!   loose), matched to the builds it serves.
//! - [`installers_of`]: a build's installers among the files given. A version whose reference variant lies in a package
//!   of its own (Nokia's later packages of a version hold variants alone) is built from two: one alone is named for
//!   what it is, and the refusal names the other. The variants the package with the main image holds itself are built
//!   from that one. A version whose own package lacks the flash loader its lay writes a medium with is built with
//!   another phone's package beside it, of which that one file is taken; without it the refusal names that phone and
//!   the package.
//! - A version no build registers ([`crate::unlisted`]) is identified and built as a registered build is; its die is
//!   `Unverified` and marked *not tested*.
//! - [`PersonalHost`]: the factory's [`Host`](crate::Host) over the files given and the host's die cache. The MCU image
//!   is decrypted from the person's installer, so a person's build needs no corpus (every recipe's MCU decrypted from
//!   its installer equals the corpus's image, `tests/tests/dct4_chain.rs` \[C\]).
//! - [`build()`]: the die of a recipe made from them, or the cache's when it already holds the recipe's reference die,
//!   and whether it is that die (the SHA-256 the golden tests run). [`build_package`] does the same from a package of
//!   one file or a set. [`build_given`] is the hosts' single call: a build from whatever files a person gave for it,
//!   for a version no build registers too.
//! - The installer alone is enough for a product whose package rule lists the source (`PmSource::Bare`): with no
//!   product file the build is its recipe without one ([`without_product_file`]), another die, `<build id>-bare`, held
//!   to the digest the build pins for it. For another product the refusal asks for the file.
//! - Progress: the stages a build reaches, passed to its host for a progress bar
//!   ([`Host::progress`](crate::Host::progress), [`Progress`](crate::Progress)).
//!
//! A build is cancelled between its stages ([`Host::cancelled`](crate::Host::cancelled)): the stage under way runs to
//! its end first.

mod build;
mod engine;
mod host;
mod identify;
mod installers;
mod offers;

pub use build::{Built, build, build_given, build_package};
pub use engine::engine_recipe;
pub use host::{PersonalHost, personal, without_product_file};
pub use identify::{
    FileKind, Identified, MemberKind, SetMember, identify, identify_files, looks_like_package, unlisted_rows,
};
pub use installers::{Installers, Packages, installers_of, packages};
pub use offers::{Offer, OfferKind, Offered, offers, variants, variants_of};
