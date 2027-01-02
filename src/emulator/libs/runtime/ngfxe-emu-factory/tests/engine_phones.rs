// SPDX-License-Identifier: MPL-2.0

//! The phones with an application engine (the 7710's, the 9500's) in whatever a person gives: each version's editions
//! from installers, archives and folders, its build named by the engine's version, a registered build's editions its
//! variants, and the words for what is still to give. On synthesised packages in those phones' forms; no firmware byte
//! is in them.

use ngfxe_emu_factory::personal::{self, FileKind, Identified, MemberKind, Offer, OfferKind};
use ngfxe_emu_factory::support::FileRole;
use ngfxe_testkit::synth::isc::{IsFile, IsSetSpec, build};
use ngfxe_testkit::synth::launcher::installer_b;
use ngfxe_testkit::synth::{engine, zip};

/// The builds the catalogue registers, by their modems' versions: engines 04.10.0 and 05.22(07).
const RM12: &str = "rm12-v02300";
const RA2: &str = "ra2-v4.55.01";
/// The package the factory knows to hold the 9500's 05.22(01) whole.
const WITH_CORE: &str = "RA-2_v_43.0_CCS_MCU_5.22_emea.exe";

type Named = (String, Vec<u8>);

fn named(name: &str, bytes: impl Into<Vec<u8>>) -> Named {
    (name.to_owned(), bytes.into())
}

/// A modem's image by its form alone: no image of the engine's.
fn modem() -> Vec<u8> {
    vec![0xA2, 0, 0, 0, 4, 0, 0, 0, 0]
}

/// The 9500's product-type file of a package whose codes name their files whole.
fn ra2_type() -> Named {
    let rules = "[ProductInfo]\r\nProductType=RA_2\r\n[Flashing]\r\nImageFile=NONE\r\nAdspFile=?\r\n\
                 AdspCpFile=?\r\nAdspCp2File=?\r\n";
    named("RA_2.ini", rules)
}

/// A 9500 edition of the version whose files begin `stem`: its product code's file, and, where `held`, its variant and
/// user disk.
fn ra2_edition(code: &str, group: &str, (stem, image): (&str, &str), number: &str, text: &str) -> Vec<Named> {
    let ini = format!(
        "[ProductInfo]\r\nProductType=RA-2\r\nDescription={group}\r\nAdspSwId={stem}.c01\r\n\
         AdspCpId={stem}.l{number}\r\nAdspCp2Id={stem}.u{number}\r\n[Flashing]\r\nImageFile={image}\r\n"
    );
    vec![
        named(&format!("{code}.ini"), ini),
        named(&format!("{stem}.l{number}"), engine::variant(text)),
        named(&format!("{stem}.u{number}"), engine::user_disk()),
    ]
}

const OLD: (&str, &str) = ("RA2n5221", "RA2_5221.4900");
const TESTED: (&str, &str) = ("RA2n5227", "RA2_5227.5501");

/// The 9500's 05.22(01): its type file, core and modem's image, and two editions.
fn old_version() -> Vec<Named> {
    [
        vec![
            ra2_type(),
            named("RA2_5221.4900", modem()),
            named("RA2n5221.c01", engine::core("001C03060505.22(01)")),
        ],
        ra2_edition("0516733", "RA-2 EMEA  Euro English", OLD, "01", "001V03060505.22(01)"),
        ra2_edition("0521087", "O2 - UK", OLD, "109", "001V03060505.22(01)"),
    ]
    .concat()
}

/// An operator's edition of 05.22(01) without that version's core and modem's image.
fn operators() -> Vec<Named> {
    [
        vec![ra2_type()],
        ra2_edition("0523395", "Vodafone DE", OLD, "158", "003V03060505.22(01)"),
    ]
    .concat()
}

/// An installer with `files` in the product's folder.
fn installer(name: &str, files: Vec<Named>) -> Named {
    let set = files.into_iter().map(|(n, b)| IsFile::new(&n, 1, b, true)).collect();
    named(name, installer_b(&build(&IsSetSpec::new(&["", "RA-2"], set))).bytes)
}

/// An archive with `files` in a folder of it.
fn archive(name: &str, files: Vec<Named>) -> Named {
    let entry = |(n, data)| zip::Entry {
        name: format!("unpacked/RA-2/{n}"),
        data,
        method: zip::Method::Stored,
    };
    named(name, zip::build(&files.into_iter().map(entry).collect::<Vec<_>>(), &[]))
}

/// `files` in a folder.
fn folder(files: Vec<Named>) -> Vec<Named> {
    files.into_iter().map(|(n, b)| (format!("9500/RA-2/{n}"), b)).collect()
}

fn identify((name, bytes): &Named) -> Identified {
    personal::identify(name, bytes)
}

/// An offer in words: its die, its codes, its kind, what it lacks.
fn words(o: &Offer) -> String {
    let codes: Vec<&str> = o.rows.iter().map(|r| r.code.as_str()).collect();
    let kind = match o.kind {
        OfferKind::Standard => "standard",
        OfferKind::Country => "country",
        OfferKind::Operator => "operator",
    };
    let lacks = o.lacks.as_deref().map(|l| format!(", lacks {l}")).unwrap_or_default();
    let tested = if o.reference { ", reference" } else { "" };
    format!("{} [{}] {kind}{tested}{lacks}", o.die, codes.join(" "))
}

fn offers(build: &str, files: &[Named]) -> Vec<String> {
    let of = personal::offers(build, files).expect("the offers");
    assert!(of.iter().all(|o| o.complete == o.lacks.is_none()));
    of.iter().map(words).collect()
}

/// A version no product lists is a build named by its engine's version, whether it comes in an installer, an archive or
/// a folder: its editions are its variants, the product's reference code's its own die.
#[test]
fn a_version_is_a_build_named_by_its_engine() {
    let id = "ra2-v5.22.1";
    let what = "(RA-2 MCU 05.22(01), untested version); its flash loader is in a package of the Nokia 9300";
    let exe = installer("RA-2.exe", old_version());
    for given in [exe.clone(), archive("unpacked.zip", old_version())] {
        let i = identify(&given);
        assert_eq!(
            (i.role, i.builds.as_slice()),
            (Some(FileRole::Installer), &[id.to_owned()][..])
        );
        assert_eq!(i.what, format!("a data package installer {what}"));
        assert!(i.without_software.is_empty());
        let rows = personal::unlisted_rows(&given.0, &i);
        let [row] = rows.as_slice() else {
            panic!("one model's row")
        };
        let b = &row.builds[0];
        assert_eq!((b.build.as_str(), b.firmware.as_str()), (id, "V 05.22(01)"));
        let files: Vec<_> = b.files.iter().map(|f| (f.role, f.name.as_str())).collect();
        assert_eq!(files[0], (FileRole::Installer, given.0.as_str()));
        assert_eq!(files[1].0, FileRole::LoaderPackage);
        assert_eq!(
            offers(id, &[given]),
            [
                "ra2-v5.22.1 [0516733] standard, reference",
                "ra2-v5.22.1-0521087 [0521087] operator",
            ]
        );
    }
    let i = personal::identify_files("9500", folder(old_version()));
    assert_eq!(
        (i.role, i.builds.as_slice()),
        (Some(FileRole::Installer), &[id.to_owned()][..])
    );
    assert_eq!(offers(id, &folder(old_version())).len(), 2);
}

/// An edition without its core names the file and a package that holds it, on its card and where it is built; with that
/// package beside it, it is whole.
#[test]
fn an_edition_without_its_core_names_the_package_with_it() {
    let id = "ra2-v5.22.1";
    let second = installer("later.exe", operators());
    let i = identify(&second);
    assert_eq!(i.role, Some(FileRole::VariantInstaller));
    assert_eq!(i.without_software, [(id.to_owned(), Some(WITH_CORE.to_owned()))]);
    let rows = personal::unlisted_rows("later.exe", &i);
    let files: Vec<_> = rows[0].builds[0]
        .files
        .iter()
        .map(|f| (f.role, f.name.as_str()))
        .collect();
    assert_eq!(
        files[..2],
        [
            (FileRole::Installer, WITH_CORE),
            (FileRole::VariantInstaller, "later.exe")
        ]
    );
    let lacks = format!("{WITH_CORE} for RA2_5221.4900 and RA2n5221.c01");
    assert_eq!(
        offers(id, std::slice::from_ref(&second)),
        [format!("ra2-v5.22.1-0523395 [0523395] operator, lacks {lacks}")]
    );
    let why = personal::engine_recipe(id, Some("0523395"), std::slice::from_ref(&second))
        .expect("its build")
        .unwrap_err();
    assert_eq!(
        why,
        format!("The Nokia 9500 Communicator's 05.22(01) also needs {lacks}")
    );
    let both = [second, installer("first.exe", old_version())];
    let r = personal::engine_recipe(id, Some("0523395"), &both)
        .expect("its build")
        .expect("its recipe");
    assert_eq!(
        (r.build.as_str(), r.mcu.as_str()),
        ("ra2-v5.22.1-0523395", "RA2_5221.4900")
    );
    let l = r.loader.as_deref().expect("its loader");
    assert_eq!(l.files, ["RA2n5221.c01", "RA2n5221.l158", "RA2n5221.u158"]);
    // and the other phone's package is still to give
    let why = personal::packages(&r, &both).map(|_| ()).unwrap_err();
    assert!(
        why.contains("the package of the Nokia 9300 for its flash loader"),
        "{why}"
    );
}

/// A language file made for another build of the version: its edition cannot be built, and the words name the file, why
/// the one here does not count and the package with the right one; the others can.
#[test]
fn a_language_file_of_another_build_is_still_to_give() {
    let id = "ra2-v4.51.0";
    let (core, variant) = ("001C10020504.51(00)", "003V10020504.51(00)");
    let [core_file, _] = engine::made_together(core, variant, &[("a/one.app", b"a program")]);
    let [_, misfit] = engine::made_together(core, variant, &[("a/one.app", b"a longer program")]);
    let of = ("RA2n4510", "RA2_4510.390");
    let edition = |code: &str, number: &str| {
        let mut files = ra2_edition(code, "An Operator", of, number, variant);
        files[1].1.clone_from(&misfit);
        files
    };
    let files = [
        vec![
            ra2_type(),
            named("RA2_4510.390", modem()),
            named("RA2n4510.c01", core_file),
        ],
        ra2_edition("0516733", "Euro English", of, "01", "001V10020504.51(00)"),
        edition("0521088", "110"),
        edition("0521328", "120"),
    ];
    let given = [installer("RA-2.exe", files.concat())];
    let another = |n: u8| format!("another RA2n4510.l{n} (the one here was made for another build of this version)");
    let lacks = format!("RA-2_dp_emea_v_42_0_SW_04_51_00.exe for {}", another(110));
    assert_eq!(
        offers(id, &given),
        [
            "ra2-v4.51.0 [0516733] standard, reference".to_owned(),
            format!("ra2-v4.51.0-0521088 [0521088] operator, lacks {lacks}"),
            format!("ra2-v4.51.0-0521328 [0521328] operator, lacks {}", another(120)),
        ]
    );
    let why = personal::engine_recipe(id, Some("0521088"), &given).expect("its build");
    assert_eq!(
        why.unwrap_err(),
        format!("The Nokia 9500 Communicator's 04.51(00) also needs {lacks}")
    );
}

/// A region's own installer may bring a language file that none of its product codes names, and codes whose files are
/// all in another package: it is a package of its version as well, and beside that other one its codes are whole.
#[test]
fn an_installer_with_a_language_no_code_names_is_a_package() {
    let id = "ra2-v5.22.1";
    let mut files = ra2_edition("0521455", "Movistar Spain", OLD, "130", "");
    files.truncate(1);
    files.extend(ra2_edition("0516734", "Arabic", OLD, "03", "001V03060505.22(01)").split_off(1));
    files.push(ra2_type());
    let region = installer("region.exe", files);
    let i = identify(&region);
    assert_eq!(
        (i.role, i.builds.as_slice()),
        (Some(FileRole::VariantInstaller), &[id.to_owned()][..])
    );
    assert_eq!(i.without_software, [(id.to_owned(), Some(WITH_CORE.to_owned()))]);
    let in_folder = personal::identify_files("9500", folder(vec![region.clone()]));
    assert_eq!(in_folder.role, Some(FileRole::VariantInstaller));
    let mut first = old_version();
    first.extend(ra2_edition("0521455", "", OLD, "130", "001V03060505.22(01)").split_off(1));
    let both = [region, installer("first.exe", first)];
    assert!(offers(id, &both).contains(&String::from("ra2-v5.22.1-0521455 [0521455] operator")));
}

/// The engine's version of a registered build is that build: its package's editions are variants of it, never a second
/// build, and a package may hold one version whole and another without its core. The files made up here have the tested
/// variant's names and are not the tested ones, so its image has an id of its own. Where nobody chooses, the edition
/// with the tested variant's number is laid.
#[test]
fn a_registered_builds_engine_is_that_build() {
    let tested = [
        vec![
            named("RA2_5227.5501", modem()),
            named("RA2n5227.c01", engine::core("001C03110505.22(07)")),
        ],
        ra2_edition(
            "0516733",
            "RA-2 EMEA  Euro English",
            TESTED,
            "01",
            "001V03110505.22(07)",
        ),
        ra2_edition("0516778", "RA-2 EMEA  German", TESTED, "06", "003V03110505.22(07)"),
        operators(),
    ]
    .concat();
    let given = installer("RA-2.exe", tested);
    let i = identify(&given);
    assert_eq!(i.role, Some(FileRole::Installer));
    assert_eq!(i.builds, [RA2, "ra2-v5.22.1"]);
    assert_eq!(
        i.without_software,
        [("ra2-v5.22.1".to_owned(), Some(WITH_CORE.to_owned()))]
    );
    assert_eq!(
        offers(RA2, std::slice::from_ref(&given)),
        [
            "ra2-v4.55.01-0516733 [0516733] standard",
            "ra2-v4.55.01-0516778 [0516778] standard",
        ]
    );
    let r = personal::engine_recipe(RA2, None, std::slice::from_ref(&given))
        .expect("its build")
        .expect("its recipe");
    assert_eq!(r.build, "ra2-v4.55.01-0516733");
    let r = personal::engine_recipe(RA2, Some("0516778"), &[given])
        .expect("its build")
        .expect("its recipe");
    assert_eq!(r.build, "ra2-v4.55.01-0516778");
    assert!(r.title.ends_with("RA-2 EMEA  German"), "{}", r.title);
}

/// The 7710's: each code names its three files whole, a region's core has its region's letter, and its loader lies in the
/// same package. Flash files given alone are an edition without a code, by the variant's number.
#[test]
fn the_7710s_versions_and_editions_are_its_engines() {
    let edition = |code: &str, group: &str, [modem, core, variant]: [&str; 3]| {
        let ini = format!(
            "[ProductInfo]\r\nProductType=RM-12\r\nDescription={group}\r\nAdspSwId={core}\r\n\
             McuSwId={modem}\r\nAdspCpId={variant}\r\n"
        );
        named(&format!("{code}.ini"), ini)
    };
    let rules = "[ProductInfo]\r\nProductType=RM-12\r\n[Flashing]\r\nImageFile=?\r\nAdspFile=?\r\nAdspCPFile=?\r\n";
    let files = vec![
        named("RM_12.ini", rules),
        edition(
            "0519382",
            "Euro1",
            ["rm12pr410002.300", "RM12mPR4.10.0.c1u", "RM12mPR4.10.0.V01"],
        ),
        edition(
            "0519383",
            "Euro2 CV",
            ["rm12pr410002.300", "RM12mPR4.10.0.c1u", "RM12mPR4.10.0.V02"],
        ),
        edition(
            "0519466",
            "China",
            ["rm12pr458002.310", "RM12mPRc4.58.0.c2u", "RM12mPRc4.58.0.V18"],
        ),
        named("rm12pr410002.300", modem()),
        named("RM12mPR4.10.0.c1u", engine::core("V4.10.0 0538 RM-12")),
        named("RM12mPR4.10.0.V01", engine::variant("V4.10.0 ID01 RM-12")),
        named("RM12mPR4.10.0.V02", engine::variant("V4.10.0 ID02 RM-12")),
        named("rm12pr458002.310", modem()),
        named("RM12mPRc4.58.0.c2u", engine::core("Vc4.58.0 0633 RM-12")),
        named("RM12mPRc4.58.0.V18", engine::variant("Vc4.58.0 ID18 RM-12")),
    ];
    let given = installer("RM-12.exe", files.clone());
    let i = identify(&given);
    assert_eq!(i.builds, [RM12, "rm12-v4.58.0"]);
    assert_eq!(
        offers(RM12, std::slice::from_ref(&given)),
        [
            "rm12-v02300-0519382 [0519382] standard",
            "rm12-v02300-0519383 [0519383] country"
        ]
    );
    assert_eq!(
        offers("rm12-v4.58.0", &[given]),
        ["rm12-v4.58.0-0519466 [0519466] standard"]
    );
    let loose: Vec<Named> = files.into_iter().skip(8).collect();
    let i = personal::identify_files("7710", loose.clone());
    assert_eq!(i.builds, ["rm12-v4.58.0"]);
    assert_eq!(offers("rm12-v4.58.0", &loose), ["rm12-v4.58.0-pack-18 [] standard"]);
    let r = personal::engine_recipe("rm12-v4.58.0", None, &loose)
        .expect("its build")
        .expect("its recipe");
    assert_eq!(r.build, "rm12-v4.58.0-pack-18");
    // the loader a person leaves out is asked for
    let why = personal::packages(&r, &loose).map(|_| ()).unwrap_err();
    assert!(why.contains("for its flash loader: add RM-12_DP_EMEA_v5"), "{why}");
}

/// Flash files given one by one: each says what it is and of which version, the modem's image of which phone alone; and
/// together they are that version's edition, the reference variant's number its own die.
#[test]
fn flash_files_given_loose_are_known_by_their_content() {
    let id = "ra2-v5.22.1";
    let text = "001V03060505.22(01)";
    let files = [
        named("RA2_5221.4900", modem()),
        named("RA2n5221.c01", engine::core("001C03060505.22(01)")),
        named("RA2n5221.l01", engine::variant(text)),
        named("RA2n5221.u01", engine::user_disk()),
    ];
    let of = "of the RA-2 V 05.22(01), untested version";
    let want = [
        (
            MemberKind::MainImage,
            None,
            "the modem's software of the RA-2. It goes with more than one version: add the other files of yours"
                .to_owned(),
        ),
        (
            MemberKind::EngineCore,
            None,
            format!("the phone's software (its main flash file) {of}"),
        ),
        (
            MemberKind::LanguagePack,
            Some("01"),
            format!("a language file (01) {of}"),
        ),
        (
            MemberKind::ContentPack,
            Some("01"),
            format!("the user disk of a language file (01) {of}"),
        ),
    ];
    for (given, (kind, pack, what)) in files.iter().zip(want) {
        let i = identify(given);
        assert_eq!((i.role, i.what.as_str()), (Some(FileRole::FlashFile), what.as_str()));
        let [m] = i.members.as_slice() else {
            panic!("{}: one member", given.0)
        };
        assert_eq!((m.kind, m.pack.as_deref()), (kind, pack));
        assert_eq!(m.reference, pack.map(|_| true));
        if kind == MemberKind::MainImage {
            assert!(i.builds.is_empty());
            assert_eq!(i.modem_of, [RA2]);
        } else {
            assert_eq!(i.builds, [id]);
            assert!(i.modem_of.is_empty());
            let rows = personal::unlisted_rows(&given.0, &i);
            let asks = rows[0].builds[0].engine.as_ref().expect("its files");
            assert_eq!(asks.core, "the phone's software (like RA2n5227.c01)");
            assert_eq!(asks.user_disk.as_deref(), Some("its user disk (like RA2n5227.u01)"));
        }
    }
    assert_eq!(offers(id, &files), ["ra2-v5.22.1 [] standard, reference"]);
    let r = personal::engine_recipe(id, None, &files)
        .expect("its build")
        .expect("its recipe");
    assert_eq!((r.build.as_str(), r.mcu.as_str()), (id, "RA2_5221.4900"));
    // all of them in a folder are a set too, each told for what it is
    let i = personal::identify_files("9500", folder(files.to_vec()));
    assert_eq!((i.role, i.kind), (Some(FileRole::FlashFile), FileKind::FlashFile));
    assert_eq!((i.builds.as_slice(), i.members.len()), (&[id.to_owned()][..], 4));
    assert_eq!(i.modem_of, [RA2]);
    // a part of them in a folder or an archive is a set as well, with what it lacks still to give
    let part = [files[2].clone(), files[3].clone()];
    let of_folder = personal::identify_files("9500", folder(part.to_vec()));
    let of_archive = identify(&archive("part.zip", part.to_vec()));
    for (i, kind) in [(of_folder, FileKind::FlashFile), (of_archive, FileKind::Archive)] {
        assert_eq!((i.role, i.kind), (Some(FileRole::FlashFile), kind));
        assert_eq!((i.builds.as_slice(), i.members.len()), (&[id.to_owned()][..], 2));
    }
    let why = personal::engine_recipe(id, None, &part)
        .expect("its build")
        .unwrap_err();
    assert!(why.contains(&format!("{WITH_CORE} for RA2n5221.c01")), "{why}");
}

/// A registered build's own files are that build's, each by its content; another variant's number is no tested one.
#[test]
fn a_registered_builds_loose_files_are_its_own() {
    let core = identify(&named("ra2N5227.C01", engine::core("001C03110505.22(07)")));
    assert_eq!(
        (core.builds.as_slice(), core.members[0].kind),
        (&[RA2.to_owned()][..], MemberKind::EngineCore)
    );
    let other = identify(&named("RA2n5227.l16", engine::variant("001V03110505.22(07)")));
    assert_eq!(
        (other.members[0].pack.as_deref(), other.members[0].reference),
        (Some("16"), Some(false))
    );
    let modem = identify(&named("RA2_5227.5501", modem()));
    assert_eq!(
        (modem.builds.as_slice(), modem.modem_of.as_slice()),
        (&[RA2.to_owned()][..], &[RA2.to_owned()][..])
    );
}
