// SPDX-License-Identifier: MPL-2.0

//! A person's own package of a build of the family being brought up (`tiku`), through the factory module's portable
//! half as the browser runs it: the 6230's 05.50 installer identified as that build's, and its image built from it
//! alone over a die cache in memory by the package's own first boot, byte for byte the image and the NAND beside it
//! that `ngfxe factory build rh12-v0550` makes from the same package (its newest in the factory's cache, where there is
//! one). Skips loudly without the installer (the library's firmware root and index), and fails instead under
//! `NGFXE_REQUIRE_CORPUS`.

#![cfg(not(target_arch = "wasm32"))]
#![allow(
    clippy::print_stderr,
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "a trial: its files, its words, the build's time"
)]

use std::path::PathBuf;

use ngfxe_testkit::corpus::{self, Root};
use ngfxe_testkit::trial::{require_inputs, say};
use ngfxe_web_factory::module;

/// The build.
const BUILD: &str = "rh12-v0550";
/// Its installer, by the first sixteen digits of its SHA-256 (the build's pinned package).
const INSTALLER: &str = "60b33b2961156448";

fn installer_or_skip(test: &str) -> Option<(String, Vec<u8>)> {
    let found = corpus::resolve(Root::Firmwares)
        .ok()
        .flatten()
        .and_then(|(dir, _)| Some(dir.join(corpus::library_located(Root::Firmwares, INSTALLER).ok()??)));
    let Some(path): Option<PathBuf> = found else {
        assert!(
            !require_inputs(),
            "{test}: the installer is absent and NGFXE_REQUIRE_CORPUS is set"
        );
        say(&format!(
            "SKIP {test}: no {BUILD} installer (NGFXE_FIRMWARES, NGFXE_LIBRARY)"
        ));
        return None;
    };
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    Some((name, bytes))
}

#[test]
fn a_persons_6230_installer_is_identified_and_built() {
    let Some((name, bytes)) = installer_or_skip("a person's 6230 installer") else {
        return;
    };
    let x = module::identify(&name, &bytes);
    assert_eq!(x["role"], "installer", "{x}");
    assert_eq!(x["builds"], serde_json::json!([BUILD]), "{x}");
    assert_eq!(module::refusal(BUILD), None, "this module makes it");
    let t0 = std::time::Instant::now();
    let out = module::build(BUILD, None, vec![(name, bytes)], &|_, _, _| {}).expect("built");
    eprintln!("built {} in {:.1} s", out.die_rel, t0.elapsed().as_secs_f64());
    assert!(out.die_rel.starts_with(&format!("{BUILD}/r")), "{}", out.die_rel);
    assert_eq!(out.die.len(), 0x0100_0000);
    // its NAND beside it, formatted by the first boot (not erased)
    let nand_rel = out.die_rel.replace("final.nor", "final.nand");
    let rels: Vec<&str> = out.media.iter().map(|(r, _)| r.as_str()).collect();
    assert_eq!(rels, [nand_rel.as_str()]);
    let nand = &out.media[0].1;
    assert!(nand.iter().any(|&b| b != 0xFF), "the NAND is erased");
    // the factory's own build of the same package, where the cache has it: the same image and NAND
    if let Some(die) = corpus::die(BUILD) {
        let theirs = std::fs::read(&die).unwrap_or_else(|e| panic!("{}: {e}", die.display()));
        assert!(theirs == out.die, "{} differs from the image built here", die.display());
        let beside = die.with_extension("nand");
        if let Ok(theirs) = std::fs::read(&beside) {
            assert!(&theirs == nand, "{} differs from the NAND built here", beside.display());
        }
    }
}
