// SPDX-License-Identifier: MPL-2.0

//! What an import takes in (`ngfxe_app_shell::intake`), on synthetic files (`ngfxe_testkit::synth::mcu`: an identity
//! block over a spin, no firmware): an image a phone ngfxe runs takes is taken, identified as a listing identifies it;
//! a Java app, a file of no identity, an empty one, the firmware of a phone ngfxe does not run and one of a phone it
//! runs that no machine takes are each left out with why; and what a listing judged unusable is only what it read.
//!
//! `gen ts`'s intake cases (`src/emulator/libs/app/ngfxe-core/src/generated/intake-cases.json`): why an import leaves
//! out a file of each extension it sends elsewhere, and its words for any other file, which the demo core's import
//! (`src/emulator/apps/ngfxe-app-ui/src/core/mockIntake.ts`) reads. `the_intake_cases_are_current` runs with the
//! crate's tests; `write_the_intake_cases`, ignored, writes the file; `cargo xtask gen ts [--check]` runs the pair.

use std::path::Path;

use ngfxe_app_model::content;
use ngfxe_app_shell::image::{PhoneImage, model_name};
use ngfxe_app_shell::intake::{self, Models};
use ngfxe_testkit::generated::Generator;
use ngfxe_testkit::synth::mcu;
use serde_json::{Map, Value, json};

/// Where the intake cases go, from the repository's root.
const INTAKE_CASES: &str = "src/emulator/libs/app/ngfxe-core/src/generated/intake-cases.json";

/// A synthetic MCU image whose identity block names `product` (version 04.08), over the spin image.
fn image_of(product: &str) -> Vec<u8> {
    let mut img = mcu::spin(0x4000);
    mcu::stamp(&mut img, &[&format!("V 04.08\n23-09-26\n{product}\n(test)")]);
    img
}

/// What an import makes of the file `name`, to be kept at `path`: the judgement and the models read for it; a file left
/// out as `<name>: <why>`.
fn judge(path: &str, name: &str, bytes: &[u8]) -> Result<PhoneImage, String> {
    intake::judge(&Models::read(), Path::new(path), name, bytes).map_err(|l| format!("{}: {}", l.name, l.why))
}

/// A phone ngfxe runs.
const RUNS: &str = "RH-20";
/// A designator no catalogue names.
const NONE: &str = "QQ-77";

#[test]
fn an_image_a_phone_ngfxe_runs_takes_is_taken_identified() {
    assert!(Models::read().runs(RUNS));
    let img = judge("images/mine.nor", "mine.nor", &image_of(RUNS)).expect("taken");
    assert!(img.ok && img.judged, "{}", img.why);
    assert_eq!(img.product, RUNS);
    assert_eq!(img.version, "04.08");
    assert!(!Models::read().unusable(&img));
}

#[test]
fn a_java_app_is_left_out_with_the_way_to_install_it() {
    // a JAR's first bytes and enough of them to be read past the sizes no image has
    let mut jar = b"PK\x03\x04".to_vec();
    jar.extend(std::iter::repeat_n(0x5A, 27_000));
    assert_eq!(
        judge("images/Poly3D.jar", "Poly3D.jar", &jar).unwrap_err(),
        "Poly3D.jar: a Java app: install it on a running phone (Phone › Install content…)"
    );
    // the same bytes under a name that says nothing: not a flash image
    assert_eq!(
        judge("images/Poly3D", "Poly3D", &jar).unwrap_err(),
        "Poly3D: not a flash image"
    );
    // a skin package picked as an image: where it goes
    assert_eq!(
        judge("images/a.ngfxe-skin", "a.ngfxe-skin", &jar).unwrap_err(),
        "a.ngfxe-skin: a skin: import it in the Skin editor (Import…)"
    );
}

#[test]
fn files_that_are_no_image_are_left_out_by_their_size_or_bytes() {
    assert_eq!(judge("images/e", "e", &[]).unwrap_err(), "e: an empty file");
    assert_eq!(
        judge("images/notes.txt", "notes.txt", b"short notes").unwrap_err(),
        "notes.txt: not a flash image"
    );
    // the spin image: an MCU image's shape and no identity block, which no catalogue pairs
    assert_eq!(
        judge("images/spin.bin", "spin.bin", &mcu::spin(0x4000)).unwrap_err(),
        "spin.bin: not a flash image"
    );
}

/// A flash image of a model the apps hold back until it is verified at real time (`ngfxe_catalogue::held`) says what it
/// is and that the model is not in this version, never that ngfxe does not run it.
#[test]
fn a_flash_image_of_a_model_the_apps_hold_back_says_what_it_is() {
    for h in ngfxe_catalogue::held::HELD_FROM_APPS {
        assert!(!Models::read().runs(h.product), "{}", h.product);
        let short = h.model.strip_prefix("Nokia ").unwrap_or(h.model);
        assert_eq!(
            judge("images/final.nor", "final.nor", &image_of(h.product)).unwrap_err(),
            format!(
                "final.nor: This is the {}'s flash image ({}). The {short} isn't available in this version of ngfxe yet.",
                h.model, h.product
            )
        );
    }
}

#[test]
fn a_phone_s_firmware_is_named_and_said_why() {
    // a phone ngfxe does not run: named by its designator where the catalogue names it nothing else
    assert!(!Models::read().runs(NONE));
    assert_eq!(
        judge("images/other.bin", "other.bin", &image_of(NONE)).unwrap_err(),
        format!("other.bin: the {NONE}'s firmware: ngfxe does not run this phone")
    );
    // a phone ngfxe runs, by its name as Home says it, and why no machine takes this image: its entry does not decode
    let mut broken = image_of(RUNS);
    broken[0x100..0x104].fill(0xFF);
    let line = judge("images/broken.bin", "broken.bin", &broken).unwrap_err();
    assert!(
        line.starts_with(&format!(
            "broken.bin: the {}'s firmware ({RUNS}): does not decode",
            model_name(RUNS)
        )),
        "{line}"
    );
    assert!(line.ends_with(""), "{line}");
    // two products: no phone can run it
    let mut two = image_of(RUNS);
    let other = format!("V 04.08\n23-09-26\n{NONE}\n(test)");
    let at = mcu::IDENT_AT + 0x200;
    two[at..at + other.len()].copy_from_slice(other.as_bytes());
    two[at + other.len()] = 0;
    let line = judge("images/two.bin", "two.bin", &two).unwrap_err();
    assert!(
        line.contains("naming two phones") && line.ends_with("no phone can run it"),
        "{line}"
    );
}

#[test]
fn only_what_was_read_is_judged_unusable() {
    // the listing's image whose file could not be read says so, and is never taken for one no phone runs
    let held = PhoneImage {
        why: "in use in another tab".to_owned(),
        ..PhoneImage::default()
    };
    assert!(!Models::read().unusable(&held));
    let jar = judge("images/x.jar", "x.jar", &[0x5A; 4096]);
    assert!(jar.is_err());
}

/// The intake cases: for a skin, each content kind *Install content…* offers and each firmware package file, by
/// extension, why the import leaves it out; and why it leaves out any other file.
fn intake_cases() -> String {
    let exts = [ngfxe_skin::v5::EXTENSION]
        .into_iter()
        .chain(content::offered())
        .chain(content::PACKAGE_EXTS);
    let mut elsewhere = Map::new();
    for ext in exts {
        let why = intake::elsewhere(&format!("x.{ext}")).unwrap_or_else(|| panic!("{ext} is sent elsewhere"));
        elsewhere.insert(ext.to_owned(), Value::String(why));
    }
    let v = json!({
        "about": "@generated by cargo xtask gen ts from ngfxe-app-shell's tests/intake.rs; do not edit.",
        "elsewhere": elsewhere,
        "not_an_image": intake::NOT_AN_IMAGE,
    });
    let mut text = serde_json::to_string_pretty(&v).expect("the cases are JSON");
    text.push('\n');
    text
}

fn run(mut g: Generator) {
    g.keep(INTAKE_CASES, &intake_cases(), "the shell's intake makes");
    g.finish();
}

#[test]
fn the_intake_cases_are_current() {
    run(Generator::check("ts"));
}

#[test]
#[ignore = "writes src/emulator/libs/app/ngfxe-core/src/generated/intake-cases.json"]
fn write_the_intake_cases() {
    run(Generator::write("ts"));
}
