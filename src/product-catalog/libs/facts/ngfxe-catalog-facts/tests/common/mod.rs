// SPDX-License-Identifier: MPL-2.0

//! A copy of the repository's facts and pictures in a scratch folder, for a test that writes to them.

use std::path::{Path, PathBuf};

use ngfxe_testkit::scratch::TempDir;

/// The repository's root: five folders above this package's.
fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../..")
}

/// `from` copied under `to`, folder by folder.
fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("mkdir");
    for e in std::fs::read_dir(from).expect("list") {
        let e = e.expect("entry");
        let target = to.join(e.file_name());
        if e.file_type().expect("type").is_dir() {
            copy(&e.path(), &target);
        } else {
            std::fs::copy(e.path(), target).expect("copy");
        }
    }
}

/// A scratch root holding the facts at their place and the pictures in `images/`, and that folder.
pub(crate) fn scratch_catalog(name: &str) -> (TempDir, PathBuf) {
    let scratch = TempDir::new(name).expect("scratch");
    let root = scratch.path();
    copy(
        &repo().join(ngfxe_catalog_facts::ROOT),
        &root.join(ngfxe_catalog_facts::ROOT),
    );
    copy(
        &repo().join("modules/ngfxe-assets/product-catalog"),
        &root.join("images"),
    );
    let images = root.join("images");
    (scratch, images)
}
