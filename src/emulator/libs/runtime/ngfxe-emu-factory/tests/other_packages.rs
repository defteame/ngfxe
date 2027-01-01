// SPDX-License-Identifier: MPL-2.0

//! Another package of a version the tests run (the default tier): another region's or an operator's, and one that gives
//! other files the tested ones' names. Each is the version, and its images have ids of their own, never the tested one's.
//! And the package of a version the catalogue has by its name alone, made as any untested version's. On synthetic
//! packages with the 6220's and the 3220's file names (an installer's files are known by them); no firmware byte is in
//! them.

use ngfxe_catalogue::CATALOGUE;
use ngfxe_emu_factory::support::FileRole;
use ngfxe_emu_factory::variant::{NOT_TESTED, NOT_TRIALLED, mark};
use ngfxe_emu_factory::{FileError, Host, personal};
use ngfxe_testkit::synth::die::{PPM_AREAS, WINDOW_BASE, enciphered_main, ppm_of};
use ngfxe_testkit::synth::isc::{IsFile, IsSetSpec, build};
use ngfxe_testkit::synth::launcher::installer_b;
use ngfxe_testkit::synth::phoenix::{container, records_from_image, typical_mcu_tokens};
use ngfxe_testkit::synth::ppm::{FmanEntry, WindowSpec, window};

type Named = (String, Vec<u8>);

const BUILD: &str = "rh20-0634";
/// The 3220's 04.94, which the catalogue has by its name alone.
const BY_NAME: &str = "rh37-v0494";

/// A version as its package spells it: its type designator, its version in the images and in the type file, and the
/// names of its main image, of its language packs and of its contents, the last two without their letters.
struct Version {
    of: &'static str,
    stated: &'static str,
    written: &'static str,
    main: &'static str,
    pack: &'static str,
    content: &'static str,
}

const V0634: Version = Version {
    of: "RH-20",
    stated: "6.34",
    written: "06.34",
    main: "rh2040pra06.340",
    pack: "rh2040_06.34",
    content: "rh2040_06.34.ucp_",
};
const V0494: Version = Version {
    of: "RH-37",
    stated: "4.94",
    written: "04.94",
    main: "rh37__04.940",
    pack: "rh37__04.94",
    content: "rh37__04.94.image_",
};

/// The flash file of the pack `plain`.
fn flash(plain: &[u8]) -> Vec<u8> {
    let records = records_from_image(WINDOW_BASE, plain, 0x4000, &[]);
    container(0xA2, &typical_mcu_tokens(&PPM_AREAS), &records)
}

/// The installer of `v` with the language packs of these letters, the contents of these ids and these product codes,
/// each with its pack and its content.
fn installer(v: &Version, languages: &[&str], contents: &[&str], codes: &[(&str, &str, &str)]) -> Named {
    let Version {
        of,
        stated,
        written,
        main,
        pack,
        content,
    } = v;
    let text = |name: String, t: String| IsFile::new(&name, 0, t.into_bytes(), false);
    let mut files = vec![text(
        format!("{}.ini", of.to_lowercase().replace('-', "_")),
        format!(
            "[ProductInfo]\r\nProductType={of}\r\n[Flashing]\r\nImageFile={main}\r\n\
             ImageFileVersion={written}\r\nPPMFile={pack}?\r\nContentFile={content}?\r\n"
        ),
    )];
    for (code, ppm, id) in codes {
        files.push(text(
            format!("{code}.ini"),
            format!(
                "[ProductInfo]\r\nProductType={of}\r\nDescription=Group {code}\r\nPpmId={ppm}\r\n\
                 ContentPackageId={id}\r\n"
            ),
        ));
    }
    let mut add = |name: String, bytes: Vec<u8>| files.push(IsFile::new(&name, 0, bytes, true));
    add(String::from(*main), enciphered_main(stated, of, 0x1D2C));
    for l in languages {
        add(format!("{pack}{l}"), flash(&ppm_of(stated, of, l)));
    }
    for id in contents {
        let plain = window(&WindowSpec::ucp(&[FmanEntry::file("/", "a.txt", 1, id.as_bytes())]));
        add(format!("{content}{id}"), flash(&plain));
    }
    (
        String::from("setup.exe"),
        installer_b(&build(&IsSetSpec::new(&[""], files))).bytes,
    )
}

/// The installer as `build`'s, known as that alone, and the images it offers: each one's id, and whether it is the tested
/// one.
fn known(build: &str, given: Named) -> Vec<(String, bool)> {
    let i = personal::identify(&given.0, &given.1);
    assert_eq!(
        (i.role, i.builds.as_slice()),
        (Some(FileRole::Installer), &[String::from(build)][..]),
        "{}",
        i.what
    );
    let offers = personal::offers(build, &[given]).expect("its variants");
    offers.into_iter().map(|o| (o.die, o.reference)).collect()
}

/// Another region's package, without the tested variant's files: the version's, its variants each under its own id.
#[test]
fn a_package_without_the_tested_variant_is_the_version_s() {
    let given = installer(
        &V0634,
        &["e", "s"],
        &["e", "s", "OPR"],
        &[("0510960", "e", "e"), ("0510980", "s", "s"), ("0513812", "s", "OPR")],
    );
    let offered = known(BUILD, given);
    let mut dies: Vec<&str> = offered.iter().map(|(d, _)| d.as_str()).collect();
    dies.sort_unstable();
    assert_eq!(dies, ["rh20-0634-0510960", "rh20-0634-0510980", "rh20-0634-0513812"]);
    assert!(
        offered
            .iter()
            .all(|(d, tested)| !tested && mark(d) == Some(NOT_TRIALLED))
    );
}

/// A package whose files have the tested variant's names and are not the tested ones: an image of its own.
#[test]
fn files_of_the_tested_names_that_differ_are_a_variant_of_their_own() {
    let given = installer(&V0634, &["g"], &["g"], &[("0510965", "g", "g"), ("0510966", "g", "g")]);
    let offered = known(BUILD, given);
    assert_eq!(offered, [(String::from("rh20-0634-0510965"), false)]);
}

/// A host with no file and no place for one.
struct Nothing;

impl Host for Nothing {
    fn firmware(&self, rel: &str) -> Result<Vec<u8>, FileError> {
        Err(FileError::Absent(rel.to_owned()))
    }

    fn corpus(&self, rel: &str) -> Result<Vec<u8>, FileError> {
        Err(FileError::Absent(rel.to_owned()))
    }

    fn read(&self, _rel: &str) -> Option<Vec<u8>> {
        None
    }

    fn write(&self, _rel: &str, _bytes: &[u8]) -> Result<(), String> {
        Ok(())
    }

    fn remove(&self, _rel: &str) {}
}

/// Every version the catalogue has by its name alone is made from a person's files as any untested version is: asked for
/// with no files, the build says what to add, and not that it is no firmware.
#[test]
fn a_version_known_by_its_name_alone_is_built() {
    let named = CATALOGUE.builds().filter(|(_, b)| b.pins.is_none());
    let ids: Vec<&str> = named.map(|(_, b)| b.id).collect();
    assert!(ids.contains(&BY_NAME), "{ids:?}");
    let refused: Vec<(&str, String)> = ids
        .into_iter()
        .filter_map(|id| {
            let why = personal::build_given(id, Vec::new(), &Nothing).err()?.to_string();
            (!why.contains("is not among these files")).then_some((id, why))
        })
        .collect();
    assert!(refused.is_empty(), "{refused:#?}");
}

/// The package of such a version: known as it, and its variants offered as an untested version's.
#[test]
fn the_package_of_a_version_known_by_its_name_alone_offers_it() {
    let given = installer(
        &V0494,
        &["e", "s"],
        &["e", "s"],
        &[("0517328", "e", "e"), ("0517398", "s", "s")],
    );
    let offered = known(BY_NAME, given);
    assert_eq!(offered.len(), 2, "{offered:?}");
    for (die, tested) in offered {
        assert!(die.starts_with(BY_NAME) && !tested, "{die}");
        assert_eq!(mark(&die), Some(NOT_TESTED), "{die}");
    }
}
