// SPDX-License-Identifier: MPL-2.0

//! Phone skins: the `ngfxe.skin/5` format and checks, outlines, hit-testing, the `.ngfxe-skin` zip, and the
//! package-making tools (overview: `docs/architecture/apps.md#phone-skins`). The tools are the cutout, the fit of key
//! outlines to the pictures, and SVG import. The format is [`v5`]: its package of looks as types, read from its JSON
//! (an earlier schema is refused), written as its canonical text, checked, held to a phone's face, and the folder or
//! zip that holds it. Every outline is a ring of points ([`ring`]). Skins and the machine meet only in the face's
//! names: its displays, keys, lights and poses ([`Device`]). The modules are listed in the README.
//!
//! Making a package is the tools' job: the cutout and the fit (feature `make`, which takes `picture` with it) are built
//! only into `ngfxe skin` and `cargo xtask skins`. A frontend links the format (the package, its checks, the fit to a
//! face, the folder and its zip), and the desktop also the decoders (`picture`), for a person's own TIFF.
//!
//! Host-free: bytes in, packages and words out. Reading and writing files is the apps' job; nothing here touches the
//! host, so every target builds it. No machine reads a skin.
//!
//! Small in the web's machine module: there this crate runs only when a face is built or a package imported, so the
//! module's profile compiles it for size (`Cargo.toml`: `profile.wasm-machine.package.ngfxe-skin`), and its entry
//! points ([`v5::Package::parse`], [`v5::Package::check`], [`v5::Package::fit`], [`v5::Folder::from_files`],
//! [`v5::Folder::check`]) are never inlined, so a caller compiled for speed does not inline their bodies at its own
//! level.

pub mod check;
pub mod convert;
#[cfg(feature = "make")]
pub mod cutout;
pub mod device;
#[cfg(feature = "make")]
pub mod fit;
pub mod geom;
pub mod image;
#[cfg(feature = "picture")]
pub mod picture;
pub mod ring;
pub mod v5;
pub mod zip;

pub use check::Report;
pub use device::Device;
pub use image::{Format, Picture};
