// SPDX-License-Identifier: MPL-2.0

//! Another package of a version the tests run (the default tier): another region's or an operator's, and one that gives
//! other files the tested ones' names. Each is the version, and its images have ids of their own, never the tested one's.
//! On synthetic packages with the 6220's file names (an installer's files are known by them); no firmware byte is in
//! them.

use ngfxe_emu_factory::personal;
use ngfxe_emu_factory::support::FileRole;
use ngfxe_emu_factory::variant::{NOT_TRIALLED, mark};
use ngfxe_testkit::synth::die::{PPM_AREAS, WINDOW_BASE, enciphered_main, ppm_of};
use ngfxe_testkit::synth::isc::{IsFile, IsSetSpec, build};
use ngfxe_testkit::synth::launcher::installer_b;
use ngfxe_testkit::synth::phoenix::{container, records_from_image, typical_mcu_tokens};
use ngfxe_testkit::synth::ppm::{FmanEntry, WindowSpec, window};

type Named = (String, Vec<u8>);

const BUILD: &str = "rh20-0634";
const TYPE: &str = "RH-20";
const VERSION: &str = "6.34";

/// The flash file of the pack `plain`.
fn flash(plain: &[u8]) -> Vec<u8> {
    let records = records_from_image(WINDOW_BASE, plain, 0x4000, &[]);
    container(0xA2, &typical_mcu_tokens(&PPM_AREAS), &records)
}

/// The installer of 6.34 with the language packs of these letters, the contents of these ids and these product codes,
/// each with its pack and its content.
fn installer(languages: &[&str], contents: &[&str], codes: &[(&str, &str, &str)]) -> Named {
    let text = |name: String, t: String| IsFile::new(&name, 0, t.into_bytes(), false);
    let mut files = vec![text(
        String::from("rh_20.ini"),
        format!(
            "[ProductInfo]\r\nProductType={TYPE}\r\n[Flashing]\r\nImageFile=rh2040pra06.340\r\n\
             ImageFileVersion=06.34\r\nPPMFile=rh2040_06.34?\r\nContentFile=rh2040_06.34.ucp_?\r\n"
        ),
    )];
    for (code, ppm, content) in codes {
        files.push(text(
            format!("{code}.ini"),
            format!(
                "[ProductInfo]\r\nProductType={TYPE}\r\nDescription=Group {code}\r\nPpmId={ppm}\r\n\
                 ContentPackageId={content}\r\n"
            ),
        ));
    }
    let mut add = |name: String, bytes: Vec<u8>| files.push(IsFile::new(&name, 0, bytes, true));
    add(String::from("rh2040pra06.340"), enciphered_main(VERSION, TYPE, 0x1D2C));
    for l in languages {
        add(format!("rh2040_06.34{l}"), flash(&ppm_of(VERSION, TYPE, l)));
    }
    for id in contents {
        let plain = window(&WindowSpec::ucp(&[FmanEntry::file("/", "a.txt", 1, id.as_bytes())]));
        add(format!("rh2040_06.34.ucp_{id}"), flash(&plain));
    }
    (
        String::from("setup.exe"),
        installer_b(&build(&IsSetSpec::new(&[""], files))).bytes,
    )
}

/// What the installer is known as, and the images it offers: each one's id, and whether it is the tested one.
fn known(given: Named) -> Vec<(String, bool)> {
    let i = personal::identify(&given.0, &given.1);
    assert_eq!(
        (i.role, i.builds.as_slice()),
        (Some(FileRole::Installer), &[String::from(BUILD)][..]),
        "{}",
        i.what
    );
    let offers = personal::offers(BUILD, &[given]).expect("its variants");
    offers.into_iter().map(|o| (o.die, o.reference)).collect()
}

/// Another region's package, without the tested variant's files: the version's, its variants each under its own id.
#[test]
fn a_package_without_the_tested_variant_is_the_version_s() {
    let given = installer(
        &["e", "s"],
        &["e", "s", "OPR"],
        &[("0510960", "e", "e"), ("0510980", "s", "s"), ("0513812", "s", "OPR")],
    );
    let offered = known(given);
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
    let offered = known(installer(
        &["g"],
        &["g"],
        &[("0510965", "g", "g"), ("0510966", "g", "g")],
    ));
    assert_eq!(offered, [(String::from("rh20-0634-0510965"), false)]);
}
