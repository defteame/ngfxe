// SPDX-License-Identifier: MPL-2.0

//! What an import takes in (`ngfxe_app_shell::intake`), on synthetic files (`ngfxe_testkit::synth::mcu`: an identity
//! block over a spin, no firmware): an image a phone ngfxe runs takes is taken, identified as a listing identifies it;
//! a Java app, a file of no identity, an empty one, the firmware of a phone ngfxe does not run and one of a phone it
//! runs that no machine takes are each left out with why; and what a listing judged unusable is only what it read. And
//! the variant an image is named by that was made while its build had another reference variant.
//!
//! `gen ts`'s intake cases (`src/emulator/libs/app/ngfxe-core/src/generated/intake-cases.json`): why an import leaves
//! out a file of each extension it sends elsewhere, and its words for any other file, which the demo core's import
//! (`src/emulator/apps/ngfxe-app-ui/src/core/mockIntake.ts`) reads. Beside them the family marks
//! (`family-marks.json`): the bytes a family's images carry at their head, by which a page that loads a family's
//! modules apart tells such an image before it takes it in, and loads that family's module first (`@ngfxe/core`'s
//! `familyOfHead`): today's modules know none of the family's images. `the_intake_cases_are_current` runs with the
//! crate's tests; `write_the_intake_cases`, ignored, writes the files; `cargo xtask gen ts [--check]` runs the pair.

use std::path::Path;

use ngfxe_app_model::content;
use ngfxe_app_shell::image::{PhoneImage, identify_file, model_name};
use ngfxe_app_shell::intake::{self, Models};
use ngfxe_testkit::generated::Generator;
use ngfxe_testkit::synth::mcu;
use serde_json::{Map, Value, json};

/// Where the intake cases go, from the repository's root.
const INTAKE_CASES: &str = "src/emulator/libs/app/ngfxe-core/src/generated/intake-cases.json";

/// Where the family marks go, from the repository's root.
const FAMILY_MARKS: &str = "src/emulator/libs/app/ngfxe-core/src/generated/family-marks.json";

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

/// A synthetic TIKU image (`ngfxe_testkit::synth::tiku`: the header's marks over seeded noise, no firmware) whose
/// identity block names `product` as the 6230's builds spell the field, after their flash files (`RH12_-` for RH-12),
/// which DCT-4's own reading refuses and the TIKU images' rule reads.
fn tiku_image_of(product: &str) -> Vec<u8> {
    use ngfxe_testkit::synth::tiku::{TikuSpec, image};
    let mut img = image(&TikuSpec::typical(7));
    let field = format!("{}_-", product.replace('-', ""));
    let block = format!("V 05.50\n17-10-05\n{field}\n(test)\0");
    img[0x8000..0x8000 + block.len()].copy_from_slice(block.as_bytes());
    img
}

/// The model this build leaves out that a listing names the image `bytes` by (`PhoneImage::held`).
fn held(bytes: &[u8]) -> Option<&'static str> {
    let mut img = PhoneImage::default();
    identify_file(&mut img, bytes);
    assert!(img.product.is_empty() || img.held.is_none(), "{}", img.product);
    img.held.map(|h| h.product)
}

/// A flash image of a model this version leaves out (the 6230's, its family being brought up) says what it is and that
/// the model is not in this version, never that it is no flash image: in a build without the family, as today's
/// modules are, whatever page holds them. A listing names it by the model.
#[cfg(not(feature = "tiku"))]
#[test]
fn a_flash_image_of_a_model_this_version_leaves_out_says_what_it_is() {
    assert!(!Models::read().runs("RH-12"));
    assert_eq!(held(&tiku_image_of("RH-12")), Some("RH-12"));
    assert_eq!(held(&tiku_image_of(NONE)), None);
    assert_eq!(
        judge("images/final.nor", "final.nor", &tiku_image_of("RH-12")).unwrap_err(),
        "final.nor: This is the Nokia 6230's flash image (RH-12). The 6230 isn't available in this version of ngfxe yet."
    );
    // a TIKU image of a phone no catalogue names: named by its designator, as any other's
    assert_eq!(
        judge("images/x.nor", "x.nor", &tiku_image_of(NONE)).unwrap_err(),
        format!("x.nor: the {NONE}'s firmware: ngfxe does not run this phone")
    );
}

/// The image of a two-node phone's modem is a UPP phone's, with no marks of a family at its head: a build without the
/// family tells it by its identity, names it in a listing and says why an import leaves it out.
#[cfg(not(feature = "upp-omap1"))]
#[test]
fn a_two_node_phone_s_image_is_told_by_its_identity() {
    assert!(!Models::read().runs("RA-2"));
    let image = image_of("RA-2");
    assert_eq!(intake::family_of_head(&image), None);
    assert_eq!(held(&image), Some("RA-2"));
    assert_eq!(held(&image_of(NONE)), None);
    // the family beside the words, for a page that offers it; no other file left out names one
    let family = |bytes: &[u8]| {
        let at = Path::new("images/final.nor");
        intake::judge(&Models::read(), at, "final.nor", bytes)
            .expect_err("left out")
            .family
    };
    assert_eq!(family(&image).as_deref(), Some("upp-omap1"));
    assert_eq!(family(&image_of(NONE)), None);
    assert_eq!(family(b"no image"), None);
    assert_eq!(
        judge("images/final.nor", "final.nor", &image).unwrap_err(),
        "final.nor: This is the Nokia 9500 Communicator's flash image (RA-2). The 9500 Communicator isn't available in \
         this version of ngfxe yet."
    );
}

/// With the family, the same image is the 9500's, taken, with the slot for a memory card its application engine has. A
/// phone of one node without a socket has none.
#[cfg(feature = "upp-omap1")]
#[test]
fn a_two_node_phone_s_image_is_taken_where_the_build_holds_it() {
    assert!(Models::read().runs("RA-2"));
    let slot = |product: &str| {
        let image = image_of(product);
        assert_eq!(held(&image), None);
        let img = judge("images/final.nor", "final.nor", &image).expect("taken");
        assert_eq!(img.product, product);
        img.machine.expect("its machine").face.card_slot
    };
    assert!(slot("RA-2"));
    assert!(!slot(RUNS));
}

/// A WD2 core's head (`ngfxe_testkit::synth::wd2`) on a flash image as long as each model's of the family, whose
/// identity is in its ROM drive, which a build without the family does not read: told by its family's marks and named
/// by its length. One of no model's length names none, and is never said to be no flash image.
#[cfg(not(feature = "wd2"))]
#[test]
fn an_image_of_a_family_whose_identity_this_build_cannot_read_says_whose_it_is() {
    let mut image = ngfxe_testkit::synth::wd2::core(0x7610).rom;
    let models = ngfxe_catalogue::held::HELD_BACK.iter().filter(|h| h.family == "wd2");
    for h in models {
        image.resize(usize::try_from(h.image_bytes).expect("a length"), 0xFF);
        let short = h.model.strip_prefix("Nokia ").unwrap_or(h.model);
        assert_eq!(held(&image), Some(h.product));
        assert_eq!(
            judge("images/final.nor", "final.nor", &image).unwrap_err(),
            format!(
                "final.nor: This is the {}'s flash image ({}). The {short} isn't available in this version of ngfxe yet.",
                h.model, h.product
            )
        );
        image.pop();
        assert_eq!(held(&image), None);
        assert_eq!(
            judge("images/final.nor", "final.nor", &image).unwrap_err(),
            "final.nor: This is firmware of a Nokia phone that isn't available in this version of ngfxe yet."
        );
    }
}

/// The modem images of the two phones of the `upp-omap1` family are as long as each other, so no length tells them
/// apart: each is named by its identity block, which every build reads. One whose block says nothing gets a plain
/// refusal (`files_that_are_no_image_are_left_out_by_their_size_or_bytes`).
#[test]
fn a_modem_image_of_a_phone_with_two_nodes_is_named_by_its_identity() {
    let models = Models::read();
    let held = ngfxe_catalogue::held::HELD_BACK.iter();
    // a build that offers the family takes them
    for h in held.filter(|h| h.family == "upp-omap1" && !models.runs(h.product)) {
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

/// With the family, the same ROM dump is refused by name, in the family's reading's words, and a file with the
/// family's marks that is no board's boot slot says so.
#[cfg(feature = "wd2")]
#[test]
fn an_image_of_the_family_that_is_no_die_says_why_in_its_reading_s_words() {
    let core = ngfxe_testkit::synth::wd2::core(0x7610);
    assert_eq!(held(&core.rom), None);
    let why = judge("images/x.nor", "x.nor", &core.rom).unwrap_err();
    assert!(why.starts_with("x.nor: is a ROM dump"), "{why}");
    let mut cut = core.rom.clone();
    cut.truncate(cut.len() - 0x1000);
    let why = judge("images/x.nor", "x.nor", &cut).unwrap_err();
    assert!(why.contains("a die is its board's boot slot"), "{why}");
}

/// An image made while its build had another reference variant is named by the language pack its stamp says it was
/// laid from: the variant of that pack where the product lists it, else the pack's letters. One of today's
/// reference variant is named by no stamp, nor is one whose stamp does not say.
#[cfg(feature = "wd2")]
#[test]
fn an_image_of_an_earlier_reference_variant_keeps_its_name() {
    let of = |build: &str, ppm: &str| {
        let stamp = json!({ "build": build, "key": { "factory": 5, "recipe": { "ppm": ppm } } });
        ngfxe_app_shell::image::factory_variant_of(stamp.to_string().as_bytes())
    };
    for (build, earlier, name, today) in [
        ("rh51-v4.0421.4", "RH51PE404214.26", "Russia", "RH51PE404214.02"),
        ("nhl10-v5.53.0", "NHL105530.A3", "India", "NHL105530.02"),
    ] {
        assert_eq!(of(build, earlier).as_deref(), Some(name), "{build}");
        assert_eq!(of(build, today), None, "{build}: the reference variant");
        assert_eq!(of(build, ""), None, "{build}: the stamp does not say");
    }
    assert_eq!(
        of("rh51-v4.0421.4", "RH51PE404214.07").as_deref(),
        Some("language pack 07"),
        "a pack no variant of the product names"
    );
}

/// With the family, the same image is the 6230's, taken.
#[cfg(feature = "tiku")]
#[test]
fn a_flash_image_of_the_family_is_taken_where_the_build_holds_it() {
    assert!(Models::read().runs("RH-12"));
    assert_eq!(held(&tiku_image_of("RH-12")), None);
    let img = judge("images/final.nor", "final.nor", &tiku_image_of("RH-12")).expect("taken");
    assert_eq!(img.product, "RH-12");
    // the operator's streaming server runs for its player, which takes its access point from the operator
    let m = img.machine.expect("its machine");
    assert!(m.traits.stream && m.face.stream_menu.is_none());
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

/// The WD2 family's marks, as the shell's table has them ([`intake::FAMILY_MARKS`]).
fn wd2_marks() -> [(usize, [u8; 4]); 2] {
    intake::FAMILY_MARKS
        .iter()
        .find(|(family, _)| *family == "wd2")
        .map(|(_, marks)| *marks)
        .expect("the WD2 family's marks")
}

/// The family marks: the shell's table ([`intake::FAMILY_MARKS`]), for each family whose modules a page loads apart
/// the bytes its images carry at their head, each at its offset, its name the catalogue's, as `@ngfxe/core`'s
/// FAMILIES has it.
fn family_marks() -> String {
    let families: Vec<Value> = intake::FAMILY_MARKS
        .iter()
        .map(|(family, marks)| {
            json!({
                "family": family,
                "marks": marks.iter().map(|(at, bytes)| json!({ "at": at, "bytes": bytes })).collect::<Vec<_>>(),
            })
        })
        .collect();
    let v = json!({
        "about": "@generated by cargo xtask gen ts from ngfxe-app-shell's tests/intake.rs; do not edit.",
        "families": families,
    });
    let mut text = serde_json::to_string_pretty(&v).expect("the marks are JSON");
    text.push('\n');
    text
}

/// The family marks say what the shell's rule says: an image with the TIKU marks at their offsets is the family's, and
/// one with only the first of them, or with none, is not; the TIKU marks are the rule's own.
#[test]
fn the_family_marks_are_the_rule_the_shell_reads_images_by() {
    let v: Value = serde_json::from_str(&family_marks()).expect("JSON");
    let marks = v["families"][0]["marks"].as_array().expect("marks");
    let mut head = vec![0xFF_u8; 0x1000];
    let lay = |n: usize, head: &mut [u8]| {
        let at = usize::try_from(marks[n]["at"].as_u64().expect("at")).expect("an offset");
        for (k, b) in marks[n]["bytes"].as_array().expect("bytes").iter().enumerate() {
            head[at + k] = u8::try_from(b.as_u64().expect("a byte")).expect("a byte");
        }
    };
    assert_eq!(v["families"][0]["family"], "tiku");
    let marked = ngfxe_fw_mcu::tiku::header::marked;
    assert!(!marked(&head));
    lay(0, &mut head);
    assert!(!marked(&head), "the first mark alone");
    lay(1, &mut head);
    assert!(marked(&head));
}

/// The WD2 marks are what a WD2 core carries at its head: a synthetic core's ROM (`ngfxe_testkit::synth::wd2`, its
/// boot block as the phones' cores lay theirs) carries both, its digest table names the core entry from that address,
/// and its header's base is the ROM's; the TIKU marks are not in it, nor the WD2 marks in a TIKU image.
#[test]
fn the_wd2_marks_are_a_wd2_core_s_head() {
    let core = ngfxe_testkit::synth::wd2::core(0x7610);
    let head = &core.rom;
    for (at, bytes) in wd2_marks() {
        assert_eq!(&head[at..at + 4], &bytes, "at 0x{at:X}");
    }
    let table = ngfxe_fw_mcu::wd2::digests(head).expect("its digest table");
    let entry = table
        .iter()
        .find(|d| d.entry == ngfxe_fw_mcu::wd2::CORE_ENTRY)
        .expect("its core entry");
    assert_eq!(entry.first.to_le_bytes(), wd2_marks()[1].1);
    assert_eq!(
        wd2_marks()[0].0,
        0x8C,
        "the EKA1 ROM header's `iRomBase` (`ngfxe_fmt_symbian::rom`'s `+0x8C`)"
    );
    assert!(!ngfxe_fw_mcu::tiku::header::marked(head));
    let tiku = ngfxe_testkit::synth::tiku::image(&ngfxe_testkit::synth::tiku::TikuSpec::typical(7));
    assert!(
        wd2_marks()
            .iter()
            .any(|(at, bytes)| tiku.get(*at..*at + 4) != Some(bytes.as_slice()))
    );
}

fn run(mut g: Generator) {
    g.keep(INTAKE_CASES, &intake_cases(), "the shell's intake makes");
    g.keep(FAMILY_MARKS, &family_marks(), "the firmware's headers say");
    g.finish();
}

#[test]
fn the_intake_cases_are_current() {
    run(Generator::check("ts"));
}

#[test]
#[ignore = "writes src/emulator/libs/app/ngfxe-core/src/generated/intake-cases.json and family-marks.json"]
fn write_the_intake_cases() {
    run(Generator::write("ts"));
}
