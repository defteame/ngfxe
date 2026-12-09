// SPDX-License-Identifier: MPL-2.0

//! The tools' host services over `ngfxe-host`: files, spill, sinks with the git-tree refusal, the export write, the
//! roots.
//!
//! The only tools crate that touches the filesystem:
//!
//! - [`FileSource`]: positional reads (`seek_read` on Windows, `pread` on Unix);
//! - [`TempFileSpill`]: `ngfxe-fw-vfs`'s spill store, as create-new temporary files removed on drop;
//! - [`FsSink`]: extraction that never overwrites and refuses a target inside a git work tree unless told otherwise
//!   (`Guard::OutputInGitTree`);
//! - [`open_path`]: a host file as a session root;
//! - [`write_file`]: the command line's and the studio's export write (the git-tree and replace refusals, the atomic
//!   write);
//! - [`set_time`]: a saved file dated as the phone dated it;
//! - [`library_root`]: the data root a firmware library is read from, by its generation.
//!
//! Built on `ngfxe-host` (the git-tree test, the atomic write, the roots, the exit codes); [`roots`], [`exit`] and
//! [`portable`] are re-exported for the tools.

#![deny(
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects
)]

mod file;
mod sink;
mod spill;
mod write;

use std::sync::Arc;

use ngfxe_fw_vfs::HostServices;

pub use file::{FileSource, open_path};
/// The tools' exit codes: the host services' table, which `ngfxe` returns too.
pub use ngfxe_host::exit;
/// Where a desktop program keeps what it writes (the studio's program uses it through this layer).
pub use ngfxe_host::portable;
pub use ngfxe_host::roots;
pub use sink::{FsSink, FsSinkOptions};
pub use spill::TempFileSpill;
pub use write::{in_git_tree, set_time, write_file};

use ngfxe_fw_core::Generation;

/// The data root a firmware library is read from (DCT-4's data package installers, BB5's, DCT-3's packages), by the
/// generation each is kept for.
#[must_use]
pub const fn library_root(library: Generation) -> roots::Root {
    match library {
        Generation::Dct4 => roots::Root::Firmwares,
        Generation::Bb5 => roots::Root::Bb5Firmwares,
        Generation::Dct3 => roots::Root::Dct3Firmwares,
    }
}

/// The native host services: temporary-file spill in `spill_dir`.
#[must_use]
pub fn services(spill_dir: std::path::PathBuf) -> HostServices {
    HostServices {
        spill: Arc::new(TempFileSpill::new(spill_dir)),
    }
}

#[cfg(test)]
mod tests;
