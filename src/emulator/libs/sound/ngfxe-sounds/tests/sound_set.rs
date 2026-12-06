// SPDX-License-Identifier: MPL-2.0

//! `gen sounds`: holds `src/emulator/libs/sound/ngfxe-sounds/src/set.rs` to what
//! [`ngfxe_sounds::manifest::set_rs`] makes of `modules/ngfxe-assets/sounds/sounds.json`. `the_sound_set_is_current`
//! checks and writes nothing; `write_the_sound_set`, ignored, writes the file. `cargo xtask gen sounds [--check]` runs
//! the pair.

use ngfxe_sounds::manifest::{Manifest, set_rs};
use ngfxe_testkit::generated::Generator;

/// The set's Rust.
const SET_RS: &str = "src/emulator/libs/sound/ngfxe-sounds/src/set.rs";

/// One run of the pair: the file held to what the manifest makes, the manifest's SHA-256 as the set's identity.
fn run(mut g: Generator) {
    let manifest = format!("{}/{}", ngfxe_sounds::DIR, ngfxe_sounds::MANIFEST);
    let bytes = ngfxe_testkit::golden::repo_file(&manifest).expect("the manifest");
    let text = String::from_utf8(bytes).expect("the manifest is text");
    let m = Manifest::parse(&text).expect("the manifest reads");
    let set = ngfxe_digest::sha256_hex(m.text().as_bytes());
    g.keep(SET_RS, &set_rs(&m, &set), "the manifest makes");
    g.finish();
}

#[test]
fn the_sound_set_is_current() {
    run(Generator::check("sounds"));
}

#[test]
#[ignore = "writes src/emulator/libs/sound/ngfxe-sounds/src/set.rs"]
fn write_the_sound_set() {
    run(Generator::write("sounds"));
}
