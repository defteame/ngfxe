// SPDX-License-Identifier: MPL-2.0

//! The packages of a phone with an application engine read together (`ngfxe_fw_facade::package::Pool`, the default
//! tier), on synthesised packages in the two phones' forms: the 9500's product codes, which name the engine's files by
//! its product-type file's rules or whole, a later package of variants without their core, a user disk only the file of
//! the factory settings names, two versions in one package; and the same flash files with no settings file beside them.
//! No firmware byte is in them.

use ngfxe_bytes::Memory;
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_facade::package::{Edition, Pool, bytes, stated_version};
use ngfxe_fw_facade::{Config, HostServices, Session};
use ngfxe_testkit::synth::{engine, zip};

type Named = (String, Vec<u8>);

fn named(name: &str, bytes: impl Into<Vec<u8>>) -> Named {
    (name.to_owned(), bytes.into())
}

/// A product code's file that names each of its flash files.
fn code(modem: &str, group: &str, files: [&str; 3]) -> Vec<u8> {
    let [core, variant, disk] = files;
    format!(
        "[ProductInfo]\r\nProductType=RA-2\r\nDescription={group}\r\nAdspSwId={core}\r\nAdspCpId={variant}\r\n\
         AdspCp2Id={disk}\r\n[Flashing]\r\nImageFile={modem}\r\n"
    )
    .into_bytes()
}

/// The 9500's product-type file of a package whose codes name their files whole.
const WHOLE: &str = "[ProductInfo]\r\nProductType=RA_2\r\n[Flashing]\r\nImageFile=NONE\r\nAdspFile=?\r\n\
                     AdspCpFile=?\r\nAdspCp2File=?\r\n";

/// A package: its files in the product's folder of an archive.
fn package(files: Vec<Named>) -> Vec<u8> {
    let entry = |(name, data)| zip::Entry {
        name: format!("RA-2/{name}"),
        data,
        method: zip::Method::Stored,
    };
    zip::build(&files.into_iter().map(entry).collect::<Vec<_>>(), &[])
}

/// The editions of the 9500 in `given`.
fn editions(given: &[Named]) -> Vec<Edition> {
    let s = Session::new(Config::default(), HostServices::default()).expect("a session");
    let d = DefaultCtx::default();
    let open = |(name, bytes): &Named| {
        let node = s.open_source(Memory::source(bytes.clone()), name, &d.ctx());
        (name.clone(), node.expect("it opens"))
    };
    let given: Vec<_> = given.iter().map(open).collect();
    Pool::of(&s, &given, &d.ctx()).expect("a pool").editions(&s, "RA-2")
}

/// An edition in words: its codes, its version, its files, each one that is not there with a `!`.
fn words(e: &Edition) -> String {
    let codes: Vec<&str> = e.rows.iter().map(|r| r.code.as_str()).collect();
    let file =
        |f: &ngfxe_fw_facade::package::EngineFile| format!("{}{}", if f.at.is_none() { "!" } else { "" }, f.name);
    let files: Vec<String> = e.files().map(file).collect();
    format!(
        "{} {} {}",
        codes.join("+"),
        e.version.as_deref().unwrap_or("-"),
        files.join(" ")
    )
}

fn all_words(given: &[Named]) -> Vec<String> {
    editions(given).iter().map(words).collect()
}

/// A package of 05.22(07), its core with two variants; the second code gives the first one's files.
fn first() -> Named {
    let c01 = ["RA2n5227.c01", "RA2n5227.l01", "RA2n5227.u01"];
    let c06 = ["RA2n5227.c01", "RA2n5227.l06", "RA2n5227.u06"];
    let files = vec![
        named("RA_2.ini", WHOLE),
        named("0516733.ini", code("RA2_5227.5501", "Euro English", c01)),
        named("0516926.ini", code("RA2_5227.5501", "South Africa", c01)),
        named("0516778.ini", code("RA2_5227.5501", "German", c06)),
        named("RA2_5227.5501", [0xA2, 0, 0, 0, 4, 0, 0, 0, 0]),
        named("RA2n5227.c01", engine::core("001C03110505.22(07)")),
        named("RA2n5227.l01", engine::variant("001V03110505.22(07)")),
        named("RA2n5227.u01", engine::user_disk()),
        named("RA2n5227.l06", engine::variant("003V03110505.22(07)")),
        named("RA2n5227.u06", engine::user_disk()),
    ];
    named("first.zip", package(files))
}

/// A later package: an operator's variant of the same version without its core and modem's image, and another version
/// with a core that is its own.
fn later() -> Named {
    let old = ["RA2n5227.c01", "RA2n5227.l158", "RA2n5227.u158"];
    let new = ["RA2n6270.c01", "RA2n6270.l01", "RA2n6270.u01"];
    let files = vec![
        named("RA_2.ini", WHOLE),
        named("0523395.ini", code("RA2_5227.5501", "An Operator", old)),
        named("0516733.ini", code("RA2_6270.6440", "Euro English", new)),
        named("RA2n5227.l158", engine::variant("003V03110505.22(07)")),
        named("RA2n5227.u158", engine::user_disk()),
        named("RA2_6270.6440", [0xA2, 0, 0, 0, 4, 0, 0, 0, 0]),
        named("RA2n6270.c01", engine::core("001C14030606.27(00)")),
        named("RA2n6270.l01", engine::variant("001V14030606.27(00)")),
        named("RA2n6270.u01", engine::user_disk()),
    ];
    named("later.zip", package(files))
}

/// Each product code is an edition of its engine's version; codes that lay the same files are one.
#[test]
fn each_code_names_an_edition_of_its_engines_version() {
    assert_eq!(
        all_words(&[first()]),
        [
            "0516733+0516926 05.22(07) RA2_5227.5501 RA2n5227.c01 RA2n5227.l01 RA2n5227.u01",
            "0516778 05.22(07) RA2_5227.5501 RA2n5227.c01 RA2n5227.l06 RA2n5227.u06",
        ]
    );
    let of = editions(&[first()]);
    assert!(of.iter().all(Edition::is_whole));
    let e = of[1].entry();
    assert_eq!(
        (e.code.as_deref(), e.letter.as_deref(), e.complete),
        (Some("0516778"), Some("06"), true)
    );
    let laid = [&e.mcu, &e.core, &e.ppm, &e.content].map(|n| n.clone().unwrap_or_default());
    assert_eq!(laid, ["RA2_5227.5501", "RA2n5227.c01", "RA2n5227.l06", "RA2n5227.u06"]);
}

/// A later package's variant without its core says what it lacks, and is whole beside the package with it, whichever is
/// given first; both versions' one code stays an edition of each.
#[test]
fn a_variants_core_is_found_in_another_package() {
    let lacking = "0523395 05.22(07) !RA2_5227.5501 !RA2n5227.c01 RA2n5227.l158 RA2n5227.u158";
    let new = "0516733 06.27(00) RA2_6270.6440 RA2n6270.c01 RA2n6270.l01 RA2n6270.u01";
    assert_eq!(all_words(&[later()]), [new, lacking]);
    let missing = editions(&[later()]).pop().expect("the operator's");
    assert!(!missing.is_whole());
    assert_eq!(missing.lacks().collect::<Vec<_>>(), ["RA2_5227.5501", "RA2n5227.c01"]);
    for given in [[first(), later()], [later(), first()]] {
        let mut of = all_words(&given);
        of.sort();
        assert_eq!(
            of,
            [
                "0516733 06.27(00) RA2_6270.6440 RA2n6270.c01 RA2n6270.l01 RA2n6270.u01",
                "0516733+0516926 05.22(07) RA2_5227.5501 RA2n5227.c01 RA2n5227.l01 RA2n5227.u01",
                "0516778 05.22(07) RA2_5227.5501 RA2n5227.c01 RA2n5227.l06 RA2n5227.u06",
                "0523395 05.22(07) RA2_5227.5501 RA2n5227.c01 RA2n5227.l158 RA2n5227.u158",
            ]
        );
    }
}

/// An early package's product-type file names the files by their endings, and the file of the factory settings beside a
/// code names the user disk the code's own leaves out.
#[test]
fn an_early_codes_user_disk_is_named_by_its_factory_settings() {
    let rules = "[ProductInfo]\r\nProductType=RA-2\r\n[Flashing]\r\nImageFile=RA2_4510.390\r\n\
                 AdspFile=RA2n4510.c01\r\nAdspCpFile=RA2n4510.l?\r\nAdspCp2File=RA2n4510.u?\r\n";
    let own = "[ProductInfo]\r\nProductType=RA-2\r\nDescription=Euro English\r\nAdspCpId=01\r\n";
    let files = vec![
        named("RA_2.ini", rules),
        named("0516733.ini", own),
        named("0516733_rfs.ini", format!("{own}AdspCp2Id=01\r\n")),
        named("RA2_4510.390", [0xA2, 0, 0, 0, 4, 0, 0, 0, 0]),
        named("RA2n4510.c01", engine::core("001C10020504.51(00)")),
        named("RA2n4510.l01", engine::variant("001V10020504.51(00)")),
        named("RA2n4510.u01", engine::user_disk()),
    ];
    assert_eq!(
        all_words(&[named("early.zip", package(files))]),
        ["0516733 04.51(00) RA2_4510.390 RA2n4510.c01 RA2n4510.l01 RA2n4510.u01"]
    );
}

/// A code's file that names the variant of another version than its core's: the core takes no languages of another's, so
/// the edition has the files of the core's name, lacking until they are given. Another package's file of that code that
/// names the right ones comes first. A file that gives no number means the only variant of the core's name.
#[test]
fn a_core_takes_its_own_versions_variant_alone() {
    const CODE: &str = "0521328";
    let swisscom = |variant: [&str; 2]| {
        let [l, u] = variant;
        named(
            &format!("{CODE}.ini"),
            code("RA2_4510.390", "Swisscom", ["RA2n4511.c01", l, u]),
        )
    };
    let numbered = |n: u8, number: u8| {
        [
            named(
                &format!("RA2n451{n}.l{number}"),
                engine::variant(&format!("003V10020504.51(0{n})")),
            ),
            named(&format!("RA2n451{n}.u{number}"), engine::user_disk()),
        ]
    };
    let edition = |n: u8| numbered(n, 120);
    let type_file = || named("RA_2.ini", WHOLE);
    let core = |variant| {
        vec![
            type_file(),
            swisscom(variant),
            named("RA2_4510.390", [0xA2, 0, 0, 0, 4, 0, 0, 0, 0]),
            named("RA2n4511.c01", engine::core("001C15120404.51(01)")),
        ]
    };
    // the named ones are another version's, whether they are here or not
    let wrong = core(["RA2n4510.l120", "RA2n4510.u120"]);
    let first = named("first.zip", package([wrong.clone(), edition(0).to_vec()].concat()));
    let alone = named("alone.zip", package(wrong));
    let whole = "0521328 04.51(01) RA2_4510.390 RA2n4511.c01 RA2n4511.l120 RA2n4511.u120";
    for given in [&first, &alone] {
        assert_eq!(
            all_words(std::slice::from_ref(given)),
            ["0521328 04.51(01) RA2_4510.390 RA2n4511.c01 !RA2n4511.l120 !RA2n4511.u120"]
        );
    }
    let given = [vec![first.clone()], edition(1).to_vec()].concat();
    assert_eq!(all_words(&given), [whole]);
    let later = [
        vec![type_file(), swisscom(["RA2n4511.l120", "RA2n4511.u120"])],
        edition(1).to_vec(),
    ]
    .concat();
    let later = named("later.zip", package(later));
    for given in [[first.clone(), later.clone()], [later, first]] {
        assert_eq!(all_words(&given), [whole]);
    }
    let no_number = [core(["RA2n4510.l?", "RA2n4510.u?"]), edition(1).to_vec()].concat();
    let two = [no_number.clone(), numbered(1, 133).to_vec()].concat();
    assert_eq!(all_words(&[named("only.zip", package(no_number))]), [whole]);
    assert_eq!(
        all_words(&[named("two.zip", package(two))]),
        ["0521328 04.51(01) RA2_4510.390 RA2n4511.c01 !RA2n4511.l? !RA2n4511.u?"]
    );
}

/// A code's file that names its variant in the user disk's place too: the user disk is the one of the variant's number,
/// here or lacking.
#[test]
fn a_variant_named_for_the_user_disk_has_its_own() {
    let variant = ["RA2n4510.c01", "RA2n4510.l104", "RA2n4510.l104"];
    let mut files = vec![
        named("RA_2.ini", WHOLE),
        named("0520568.ini", code("RA2_4510.390", "Indonesia", variant)),
        named("RA2_4510.390", [0xA2, 0, 0, 0, 4, 0, 0, 0, 0]),
        named("RA2n4510.c01", engine::core("001C10020504.51(00)")),
        named("RA2n4510.l104", engine::variant("003V10020504.51(00)")),
    ];
    let edition = "0520568 04.51(00) RA2_4510.390 RA2n4510.c01 RA2n4510.l104";
    assert_eq!(
        all_words(&[named("without.zip", package(files.clone()))]),
        [format!("{edition} !RA2n4510.u104")]
    );
    files.push(named("RA2n4510.u104", engine::user_disk()));
    assert_eq!(
        all_words(&[named("with.zip", package(files))]),
        [format!("{edition} RA2n4510.u104")]
    );
}

/// A variant made for another build of its version, whose file system takes the core's files from places they are not
/// at: the edition has the file of its name that was made for the core, with the user disk beside it, wherever that is;
/// without one it lacks its variant and says that the one here is another build's.
#[test]
fn a_variant_of_another_build_is_none_of_the_cores() {
    const TEXTS: [&str; 2] = ["001C10020504.51(00)", "003V10020504.51(00)"];
    let [core, fits] = engine::made_together(
        TEXTS[0],
        TEXTS[1],
        &[("a/one.app", b"a program"), ("a/two.app", b"another")],
    );
    let longer = vec![0x5A; 0x1800];
    let [other_core, misfit] = engine::made_together(
        TEXTS[0],
        TEXTS[1],
        &[("a/one.app", longer.as_slice()), ("a/two.app", b"another")],
    );
    assert_ne!(fits, misfit);
    let code = |id: &str, n: u8| {
        let files = ["RA2n4510.c01", &format!("RA2n4510.l{n}"), &format!("RA2n4510.u{n}")];
        named(&format!("{id}.ini"), code("RA2_4510.390", "An Operator", files))
    };
    let of = |name: &str, codes: Vec<Named>, core: &[u8], variant: &[u8], disk: Vec<u8>| {
        let files = vec![
            named("RA_2.ini", WHOLE),
            named("RA2_4510.390", [0xA2, 0, 0, 0, 4, 0, 0, 0, 0]),
            named("RA2n4510.c01", core),
            named("RA2n4510.l110", variant),
            named("RA2n4510.u110", disk),
        ];
        named(name, package([codes, files].concat()))
    };
    let disk = engine::file(&[(engine::USER_DISK, vec![0xE5; 0x80])]);
    let first = of(
        "first.zip",
        vec![code("0521088", 110), code("0521441", 110)],
        &core,
        &misfit,
        engine::user_disk(),
    );
    let later = of("later.zip", vec![code("0521088", 110)], &core, &fits, disk.clone());

    let alone = editions(std::slice::from_ref(&first));
    assert_eq!(
        alone.iter().map(words).collect::<Vec<_>>(),
        ["0521088+0521441 04.51(00) RA2_4510.390 RA2n4510.c01 !RA2n4510.l110 RA2n4510.u110"]
    );
    let other: Vec<&str> = (alone[0].files())
        .filter(|f| f.of_another_build)
        .map(|f| f.name.as_str())
        .collect();
    assert_eq!(other, ["RA2n4510.l110"]);

    // with the later package each code has its files, whichever is given first
    let whole = "04.51(00) RA2_4510.390 RA2n4510.c01 RA2n4510.l110 RA2n4510.u110";
    for given in [[first.clone(), later.clone()], [later.clone(), first.clone()]] {
        let s = Session::new(Config::default(), HostServices::default()).expect("a session");
        let d = DefaultCtx::default();
        let open = |(name, bytes): &Named| {
            let node = s.open_source(Memory::source(bytes.clone()), name, &d.ctx());
            (name.clone(), node.expect("it opens"))
        };
        let given: Vec<_> = given.iter().map(open).collect();
        let of = (Pool::of(&s, &given, &d.ctx()).expect("a pool")).editions(&s, "RA-2");
        assert_eq!(
            of.iter().map(words).collect::<Vec<_>>(),
            [format!("0521088 {whole}"), format!("0521441 {whole}")]
        );
        for e in &of {
            let bytes = |i: usize| bytes(&s, e.engine[i].at.expect("it is there")).expect("its bytes");
            assert!(bytes(1) == fits && bytes(2) == disk, "{}", words(e));
        }
    }

    // flash files alone: one edition of the two variants' name; and the core may be the one that is another build's
    let loose = |variants: &[&Vec<u8>], cores: &[&Vec<u8>]| {
        let mut files = vec![
            named("RA2_4510.390", [0xA2, 0, 0, 0, 4, 0, 0, 0, 0]),
            named("RA2n4510.u110", engine::user_disk()),
        ];
        for (name, all) in [("RA2n4510.c01", cores), ("RA2n4510.l110", variants)] {
            let one = |(i, b): (usize, &&Vec<u8>)| named(&format!("{i}/{name}"), (*b).clone());
            files.extend(all.iter().enumerate().map(one));
        }
        all_words(&files)
    };
    for (variants, cores) in [
        (vec![&misfit, &fits], vec![&core]),
        (vec![&misfit], vec![&core, &other_core]),
    ] {
        assert_eq!(loose(&variants, &cores), [format!(" {whole}")]);
    }
    assert_eq!(
        loose(&[&misfit], &[&core]),
        [format!(" {}", whole.replace(" RA2n4510.l110", " !RA2n4510.l110"))]
    );
}

/// Flash files with no settings file are editions by what they state, loose as well as in a folder: no product code,
/// the variant's number for a name. Without its user disk, and without a modem's image, one says what it lacks.
#[test]
fn flash_files_alone_are_an_edition_by_what_they_state() {
    let files = vec![
        named("9500/RA2_5227.5501", [0xA2, 0, 0, 0, 4, 0, 0, 0, 0]),
        named("9500/RA2n5227.c01", engine::core("001C03110505.22(07)")),
        named("9500/RA2n5227.l01", engine::variant("001V03110505.22(07)")),
        named("9500/RA2n5227.u01", engine::user_disk()),
    ];
    let whole = " 05.22(07) RA2_5227.5501 RA2n5227.c01 RA2n5227.l01 RA2n5227.u01";
    assert_eq!(all_words(&files), [whole]);
    let e = editions(&files)[0].entry();
    assert_eq!((e.code, e.letter.as_deref(), e.complete), (None, Some("01"), true));
    let of = editions(&files[1..3]);
    assert_eq!(
        of.iter().map(words).collect::<Vec<_>>(),
        [" 05.22(07) RA2n5227.c01 RA2n5227.l01 !RA2n5227.u01"]
    );
    assert!(!of[0].is_whole() && of[0].modem.is_none());
    // another phone's files of the same form are none of its editions
    let others: Vec<Named> = files
        .iter()
        .map(|(n, b)| (n.replace("RA2", "RA6"), b.clone()))
        .collect();
    assert!(editions(&others).is_empty());
}

/// The version is the text of a core's system or a variant's language, in either phone's form; of nothing else.
#[test]
fn a_flash_file_states_its_engines_version() {
    for (text, version) in [
        ("V4.10.0 0538 RM-12", Some("4.10.0")),
        ("Vc4.58.0 0633 RM-12", Some("4.58.0")),
        ("V3.26 0519 RM-12", Some("3.26.0")),
        ("001C03110505.22(07)", Some("05.22(07)")),
        ("Tetra v7", None),
        ("StartUp Logo", None),
    ] {
        assert_eq!(stated_version(&engine::core(text)).as_deref(), version, "{text}");
        assert_eq!(stated_version(&engine::variant(text)).as_deref(), version, "{text}");
    }
    let elsewhere = engine::file(&[(0x10, engine::image("V4.10.0 0443 RM-12"))]);
    for none in [engine::user_disk(), elsewhere, vec![0xA2; 64], Vec::new()] {
        assert_eq!(stated_version(&none), None);
    }
}
