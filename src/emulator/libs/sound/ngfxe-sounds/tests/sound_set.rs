// SPDX-License-Identifier: MPL-2.0

//! `gen sounds`: holds `src/emulator/libs/sound/ngfxe-sounds/src/set.rs` to what
//! [`ngfxe_sounds::manifest::set_rs`] makes of `modules/ngfxe-assets/sounds/sounds.yaml`. `the_sound_set_is_current`
//! checks and writes nothing; `write_the_sound_set`, ignored, writes the file. `cargo xtask gen sounds [--check]` runs
//! the pair. `the_sets_identity_is_pinned` holds the identity a replay log names to its value.

use ngfxe_sounds::manifest::{Manifest, set_rs};
use ngfxe_testkit::generated::Generator;

/// The set's Rust.
const SET_RS: &str = "src/emulator/libs/sound/ngfxe-sounds/src/set.rs";

/// The set's identity as a replay log's header has named it since the set's last change, the Nokia 6230's AMR modes
/// (10.2, 7.95 and 4.75 kbit/s frames of the four test patterns): the SHA-256 of the records as JSON. A change of the
/// manifest's format leaves it; only a change of the sounds moves it. The set before it, `7f3723…`, is kept in
/// `history/` and still verifies (`tests/extends.rs`).
const IDENTITY: &str = "4153a38027e37288bd61bbf565cc385953b96e8b45f0f8b8cf5e3611a8599352";

/// The manifest, read.
fn manifest() -> Manifest {
    let manifest = format!("{}/{}", ngfxe_sounds::DIR, ngfxe_sounds::MANIFEST);
    let bytes = ngfxe_testkit::golden::repo_file(&manifest).expect("the manifest");
    let text = String::from_utf8(bytes).expect("the manifest is text");
    Manifest::parse(&text).expect("the manifest reads")
}

/// One run of the pair: the file held to what the manifest makes, the SHA-256 of its records as JSON as the set's
/// identity.
fn run(mut g: Generator) {
    let m = manifest();
    let set = ngfxe_digest::sha256_hex(m.identity().as_bytes());
    g.keep(SET_RS, &set_rs(&m, &set), "the manifest makes");
    g.finish();
}

/// The identity the set's Rust holds, and the one its records make, are the pinned one.
#[test]
fn the_sets_identity_is_pinned() {
    assert_eq!(ngfxe_digest::Hex(&ngfxe_sounds::SET_SHA256).to_string(), IDENTITY);
    assert_eq!(
        ngfxe_digest::sha256_hex(manifest().identity().as_bytes()).to_string(),
        IDENTITY
    );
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
