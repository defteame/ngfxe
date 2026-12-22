// SPDX-License-Identifier: MPL-2.0

//! The built-in sounds' folder of a native core (`Options::sounds`): the one named is the one used, and a core whose
//! folder holds no sounds does not start, saying which folder it looked in. No phone runs.

#![cfg(all(feature = "native", not(target_arch = "wasm32")))]
#![allow(clippy::disallowed_methods, reason = "a trial: its files")]

use std::path::PathBuf;
use std::sync::Arc;

use ngfxe_app_driver::native::{NativeCore, Options, Outlet, Roots};
use ngfxe_testkit::scratch::TempDir;

/// A page that hears nothing.
struct Deaf;

impl Outlet for Deaf {
    fn event(&self, _envelope: String) {}
    fn frame(&self, _message: Vec<u8>) {}
}

/// A core over scratch folders, its sounds in `sounds`: whether it started, or why not.
fn started(scratch: &TempDir, sounds: Option<PathBuf>) -> Result<(), String> {
    let options = Options {
        sounds,
        ..Options::new(Roots::under(&scratch.path().join("data")), false)
    };
    NativeCore::start(options, Arc::new(Deaf)).map(NativeCore::stop)
}

#[test]
fn a_core_without_its_sounds_folder_does_not_start_and_says_so() {
    let scratch = TempDir::new("native-sounds").expect("a scratch directory");
    let folder = scratch.path().join("the sounds");
    // the repository's own folder is there, and is no stand-in for the one named
    for made in [false, true] {
        if made {
            std::fs::create_dir_all(&folder).unwrap();
        }
        let why = started(&scratch, Some(folder.clone())).expect_err("no sounds: no core");
        assert!(why.starts_with("The built-in sounds are missing: "), "{why}");
        assert!(
            why.contains(&folder.display().to_string()) && why.contains("sounds.yaml"),
            "{why}"
        );
    }
    std::fs::write(folder.join("sounds.yaml"), "schema: a trial's\n").unwrap();
    started(&scratch, Some(folder)).expect("the folder named is taken");
    started(&scratch, None).expect("the folder found, where none is named");
}
