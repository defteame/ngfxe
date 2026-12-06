// SPDX-License-Identifier: MPL-2.0

//! The built-in skin packages compiled in (`docs/architecture/apps.md#phone-skins`; `ngfxe.skin/5`): every package
//! under `modules/ngfxe-assets/skins/<id>/` is read with `ngfxe-skin` and checked with the files a page loads of it
//! (`ngfxe_skin::v5::Folder::check`: its manifest, its outlines, each picture's kind and size), so a bad package fails
//! the build, and listed in `$OUT_DIR/skins.rs` in id order: its id, its manifest's canonical text (written to
//! `$OUT_DIR/skins/<id>.json`, `include_str!`) and each picture a page loads with its SHA-256, bytes and pixel size,
//! computed from the file (the manifest records none of them). Only what ships is read (`Package::shipped`): originals
//! are held outside the repository, in ngfxe-originals, and the build does not need them; `cargo xtask skins check`
//! holds the cutouts to their originals where available.
//!
//! The core gets the manifests and the pictures' facts only: the page fetches the pictures beside itself
//! (`cargo xtask web` copies the packages there; the desktop app embeds them with the page), and the core carries none
//! of their bytes.

#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_macros,
    reason = "a build script: it reads the skin packages and cargo's environment, writes into OUT_DIR and speaks to \
              cargo by printing (the shell's own code touches no file and prints nothing)"
)]

use std::fmt::Write as _;
use std::path::PathBuf;

use ngfxe_skin::v5::Folder;

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    let manifest_dir = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR"));
    let assets = manifest_dir.join("../../../../../modules/ngfxe-assets/skins");
    // a directory: cargo looks at everything below it
    println!("cargo::rerun-if-changed={}", assets.display());
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(&assets)
        .unwrap_or_else(|e| {
            panic!(
                "the skin packages {} cannot be listed ({e}): where they are a submodule's (ngfxe-assets), it is not \
                 checked out -- ngfxe builds only with its submodules: run `git submodule update --init` (or clone \
                 with `--recurse-submodules`)",
                assets.display()
            )
        })
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();
    let texts = out.join("skins");
    std::fs::create_dir_all(&texts).expect("OUT_DIR is writable");
    let mut rows = String::new();
    for dir in dirs {
        let name = dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        // the folder's files as `<id>/<file>`: the opener reads its manifest and keeps the files it names; the check
        // holds the id to the folder's name
        let mut files = Vec::new();
        for e in std::fs::read_dir(&dir).unwrap_or_else(|e| panic!("the skin package {name} cannot be listed: {e}")) {
            let path = e.unwrap_or_else(|e| panic!("the skin package {name}: {e}")).path();
            if path.is_file() {
                let file = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let bytes = std::fs::read(&path)
                    .unwrap_or_else(|e| panic!("the skin package {name}: {} cannot be read: {e}", path.display()));
                files.push((format!("{name}/{file}"), bytes));
            }
        }
        let (folder, _) = Folder::from_files(files).unwrap_or_else(|e| panic!("the skin package {name}: {e}"));
        let r = folder.check();
        assert!(r.is_ok(), "the skin package {name} is not right: {}", r.why());
        let canonical = texts.join(format!("{name}.json"));
        std::fs::write(&canonical, folder.package.to_json()).expect("OUT_DIR is writable");
        let sizes = folder.sizes();
        let mut pictures = String::new();
        let mut seen: Vec<&str> = Vec::new();
        for (_, _, pic) in folder.package.pictures() {
            if seen.contains(&pic.file.as_str()) {
                continue;
            }
            seen.push(&pic.file);
            let bytes = folder.file(&pic.file).unwrap_or_default();
            let [w, h] = sizes
                .get(&pic.file)
                .copied()
                .unwrap_or_else(|| panic!("the skin package {name}: {} gives no pixel size", pic.file));
            let _ = writeln!(
                pictures,
                "            Shipped {{ file: {:?}, sha256: {:?}, bytes: {}, size: [{w}, {h}] }},\n",
                pic.file,
                ngfxe_digest::sha256_hex(bytes).to_string(),
                bytes.len(),
            );
        }
        let _ = write!(
            rows,
            "    Builtin {{\n        id: {:?},\n        manifest: include_str!({:?}),\n        pictures: &[\n{pictures}        \
             ],\n    }},\n",
            folder.package.id,
            canonical.display().to_string(),
        );
    }
    let text = format!(
        "/// The built-in skin packages (the build script's table): each one's id, its manifest's canonical text and \
         each picture a page loads, every one checked with `ngfxe-skin` when built.\npub static BUILTIN: &[Builtin] = \
         &[\n{rows}];\n"
    );
    std::fs::write(out.join("skins.rs"), text).expect("OUT_DIR is writable");
}
