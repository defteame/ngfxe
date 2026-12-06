// SPDX-License-Identifier: MPL-2.0

//! `gen ts`: holds `src/emulator/libs/app/ngfxe-core/src/generated/sound-credits.json` (the app's and the site's
//! *Credits and licences*) to what [`ngfxe_sounds::manifest::web_credits`] makes of
//! `modules/ngfxe-assets/sounds/sounds.json`. These tests hold it, not a program that links the crate.
//! `the_web_credits_are_current` checks and writes nothing; `write_the_web_credits`, ignored, writes the file.
//! `cargo xtask gen ts [--check]` runs the pair with the rest of `gen ts`.

use ngfxe_sounds::manifest::{Manifest, web_credits};
use ngfxe_testkit::generated::Generator;

/// The pages' credits.
const SOUND_CREDITS: &str = "src/emulator/libs/app/ngfxe-core/src/generated/sound-credits.json";

/// One run of the pair: the file held to what the manifest makes.
fn run(mut g: Generator) {
    let manifest = format!("{}/{}", ngfxe_sounds::DIR, ngfxe_sounds::MANIFEST);
    let text = ngfxe_testkit::golden::repo_file(&manifest).expect("the manifest");
    let text = String::from_utf8(text).expect("the manifest is text");
    let m = Manifest::parse(&text).expect("the manifest reads");
    g.keep(SOUND_CREDITS, &web_credits(&m), "the manifest makes");
    g.finish();
}

#[test]
fn the_web_credits_are_current() {
    run(Generator::check("ts"));
}

#[test]
#[ignore = "writes src/emulator/libs/app/ngfxe-core/src/generated/sound-credits.json"]
fn write_the_web_credits() {
    run(Generator::write("ts"));
}
