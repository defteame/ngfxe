// SPDX-License-Identifier: MPL-2.0

//! Pre-built dies: the `ngfxe.images/1` manifest, gzip and SHA-256 checks, the offer's model, fetching into the die
//! cache. This is the read side, which every frontend links: a fetched die lands where `ngfxe factory build` would put
//! it. Publishing is `ngfxe-images-publish`'s.
//!
//! The web's twin: a browser does not run this crate. `@ngfxe/core`'s worker reads the manifest, judges each image's
//! fit, builds the offer and checks what comes down (with `crypto.subtle` and `DecompressionStream`), then installs a
//! die through the web core's `import`. Its rules are held to these by the cases of the test target `cases`
//! (`tests/cases/`): a Vitest test runs the twin over every case and must give every answer, words included.
//!
//! No built-in server: a die is Nokia's firmware, so the library reads only the server it is given
//! (`NGFXE_IMAGE_SERVER` or a frontend's setting; empty is none), and each frontend names its own (README.md). The
//! manifest holds no firmware byte; a published folder is refused inside a git work tree.
//!
//! The factory revision and machine behaviour are given, and the die cache's layout is the factory's documented one,
//! so the web build links the pure half (all but `source`, `net` and `store`) without a machine.

pub mod cache;
pub mod gzip;
pub mod listing;
pub mod manifest;
pub mod offer;
pub mod verify;

#[cfg(not(target_arch = "wasm32"))]
pub mod net;
#[cfg(not(target_arch = "wasm32"))]
pub mod source;
#[cfg(not(target_arch = "wasm32"))]
pub mod store;

pub use manifest::{Image, Manifest, ManifestError, SCHEMA};
pub use offer::{Action, Fit, Group, Local, Row, This, Transfer};
pub use verify::VerifyError;
