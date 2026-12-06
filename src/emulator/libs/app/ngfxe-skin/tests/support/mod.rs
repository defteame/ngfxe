// SPDX-License-Identifier: MPL-2.0

//! What the skin crate's tests over the built-in packages share: the packages, each opened from its folder's files
//! ([`built_in`]).

use std::path::{Path, PathBuf};

use ngfxe_skin::v5::{Folder, MANIFEST};

/// The built-in packages, each opened from its folder's files whatever its schema, in their folders' order.
#[allow(
    clippy::disallowed_methods,
    reason = "a test reads the repository's built-in packages (the crate itself reads no file)"
)]
pub(crate) fn built_in() -> Vec<Folder> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../../modules/ngfxe-assets/skins");
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.join(MANIFEST).is_file())
        .collect();
    dirs.sort();
    dirs.iter()
        .map(|d| {
            let files: Vec<(String, Vec<u8>)> = std::fs::read_dir(d)
                .unwrap_or_else(|e| panic!("{}: {e}", d.display()))
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.is_file())
                .map(|p| {
                    let name = p
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let bytes = std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
                    (name, bytes)
                })
                .collect();
            Folder::from_files(files)
                .unwrap_or_else(|e| panic!("{}: {e}", d.display()))
                .0
        })
        .collect()
}
