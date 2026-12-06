// SPDX-License-Identifier: MPL-2.0

//! `gen ts` for the image rules: the cases [`make`] builds, held to
//! `src/emulator/libs/app/ngfxe-core/src/generated/images-cases.json` by this crate's own tests, never by a program
//! that links the crate. `the_image_cases_are_current` checks and writes nothing; `write_the_image_cases`, ignored,
//! writes the file. `cargo xtask gen ts [--check]` runs the pair with the others of `gen ts`.

use ngfxe_testkit::generated::Generator;

mod make;

/// Where the generated cases go.
const IMAGES_CASES: &str = "src/emulator/libs/app/ngfxe-core/src/generated/images-cases.json";

/// Holds the file to what the rules make.
fn run(mut g: Generator) {
    g.keep(IMAGES_CASES, &make::json(), "the Rust types make");
    g.finish();
}

#[test]
fn the_image_cases_are_current() {
    run(Generator::check("ts"));
}

#[test]
#[ignore = "writes src/emulator/libs/app/ngfxe-core/src/generated/images-cases.json"]
fn write_the_image_cases() {
    run(Generator::write("ts"));
}
