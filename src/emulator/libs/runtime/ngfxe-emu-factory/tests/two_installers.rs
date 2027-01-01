// SPDX-License-Identifier: MPL-2.0

//! A version of two installers, one with the phone's software and one with the tested variant (`BuildPins`'
//! `variant_package`): either alone is known for what it is and the other asked for by its name, and the two together
//! offer the variants of both. On synthetic packages with the 6600's file names (its files are known by them) and
//! variants that read as extension ROMs, as an offer that is complete needs; no firmware byte is in them. Such a
//! phone's files unpacked, whatever their version, offer what their package does.

use ngfxe_emu_factory::NoLibrary;
use ngfxe_emu_factory::personal::{self, FileKind, Packages};
use ngfxe_emu_factory::support::FileRole;
use ngfxe_testkit::synth::isc::{IsFile, IsSetSpec, build};
use ngfxe_testkit::synth::launcher::installer_b;
use ngfxe_testkit::synth::wd2 as syn;

const BUILD: &str = "nhl10-v5.53.0";
/// The two installers' usual names, which the words ask for.
const SOFTWARE: &str = "NHL-10_dp_EUR_v_5_0_MCUSW5_53_0.exe";
const LANGUAGES: &str = "NHL-10_dp_EUR_v_5_06_MCUSW5_53_0.exe";

type Named = (String, Vec<u8>);

/// A product code's file: its group and its variant.
fn code(code: &str, group: &str, variant: &str) -> Named {
    let ini = format!(
        "[ProductInfo]\r\nProductType=NHL-10\r\nPpmId=NHL105530.{variant}\r\nDescription={group}\r\n\r\n\
         [Flashing]\r\nImageFile=NHL105530.C1\r\nImageFileVersion=5.53.0\r\n"
    );
    (format!("{code}.ini"), ini.into_bytes())
}

/// The variant `id` of the core, whose resources are of `languages`.
fn variant(id: &str, languages: &[u16]) -> Named {
    let seed = u64::from_str_radix(id, 16).expect("two hexadecimal digits");
    let v = syn::variant(&syn::core(0x7D02), seed, id, languages);
    (format!("NHL105530.{id}"), v.file)
}

/// The first installer's files: the type file, the core and a variant for India.
fn software() -> Vec<Named> {
    let ini = "[ProductInfo]\r\nProductType=NHL-10\r\n\r\n[Flashing]\r\nImageFile=\r\nPPMFile=?\r\n";
    vec![
        ("nhl_10.ini".to_owned(), ini.as_bytes().to_vec()),
        ("NHL105530.C1".to_owned(), syn::core(0x7D02).file),
        variant("A3", &[1, 59, 70]),
        code("0514186", "India", "A3"),
    ]
}

/// The second one's: the tested variant and another, no core and no type file.
fn languages() -> Vec<Named> {
    vec![
        variant("02", &[1, 2, 3]),
        variant("05", &[1, 13]),
        code("0508522", "Euro-A", "02"),
        code("0508523", "Euro-A SWAP", "02"),
        code("0508528", "Euro-D", "05"),
    ]
}

/// An installer `name` that keeps `files` in the product's folder, beside its own, as Nokia's do.
fn installer(name: &str, files: Vec<Named>) -> Named {
    let mut set = vec![IsFile::new("setup.dll", 0, b"a setup's own file".to_vec(), true)];
    set.extend(files.into_iter().map(|(n, b)| {
        let small = b.len() < 0x1000;
        IsFile::new(&n, 1, b, small)
    }));
    let set = build(&IsSetSpec::new(&["", "NHL-10"], set));
    (name.to_owned(), installer_b(&set).bytes)
}

fn first() -> Named {
    installer("first.exe", software())
}

fn second() -> Named {
    installer("second.exe", languages())
}

/// Each says what it holds and where the rest is, whatever the file is named.
#[test]
fn either_installer_alone_is_known_and_names_the_other() {
    let id = |(name, bytes): &Named| personal::identify(name, bytes);
    let i = id(&first());
    assert_eq!((i.role, i.kind), (Some(FileRole::Installer), FileKind::Installer));
    assert_eq!(
        (i.builds.as_slice(), i.without_variant.as_slice()),
        (&[BUILD.to_owned()][..], &[BUILD.to_owned()][..])
    );
    assert_eq!(
        i.what,
        format!("a data package installer (NHL-10 MCU 5.53.0); the languages of the tested variant are in {LANGUAGES}")
    );
    let i = id(&second());
    assert_eq!(
        (i.role, i.kind),
        (Some(FileRole::VariantInstaller), FileKind::Installer)
    );
    assert_eq!(i.builds, [BUILD]);
    assert!(i.without_variant.is_empty());
    assert_eq!(
        i.what,
        format!(
            "a second installer (NHL-10 MCU 5.53.0): languages without the phone's software, which is in {SOFTWARE}"
        )
    );
    // one package with everything is an installer as any other
    let i = id(&installer(
        "whole.exe",
        software().into_iter().chain(languages()).collect(),
    ));
    assert_eq!(i.role, Some(FileRole::Installer));
    assert!(i.without_variant.is_empty(), "{:?}", i.without_variant);
    assert_eq!(i.what, "a data package installer (NHL-10 MCU 5.53.0)");
}

/// The tested variant is laid from the two, whichever is given first; a variant of the first installer from it alone.
/// The one still to give is asked for by its name.
#[test]
fn the_tested_variant_asks_for_the_installer_still_to_give() {
    let r = ngfxe_emu_factory::recipe(BUILD, &NoLibrary).expect("its recipe");
    assert_eq!(
        (r.installer.as_str(), r.variant_installer.as_deref()),
        (SOFTWARE, Some(LANGUAGES))
    );
    let laid = |files: &[Named]| personal::packages(&r, files);
    for files in [[first(), second()], [second(), first()]] {
        let (recipe, packages) = laid(&files).expect("both given");
        assert_eq!(recipe, r);
        assert!(matches!(packages, Packages { variant: Some(_), .. }));
    }
    let whole = installer("whole.exe", software().into_iter().chain(languages()).collect());
    let (recipe, packages) = laid(&[whole]).expect("one that holds both");
    assert_eq!((recipe.variant_installer, packages.variant.is_some()), (None, false));
    assert_eq!(
        laid(&[first()]).expect_err("no variant"),
        format!("V 5.53.0 also needs its second installer: add {LANGUAGES}")
    );
    assert_eq!(
        laid(&[second()]).expect_err("no core"),
        format!("V 5.53.0 also needs the installer with the phone's software: add {SOFTWARE}")
    );
}

/// The list a person chooses from: the first installer's own variants, and with the second one its own beside them. The
/// files made up here have the tested variant's names and are not the tested ones, so each image has an id of its own.
#[test]
fn the_two_offer_the_variants_of_both() {
    let offers = |files: &[Named]| {
        personal::offers(BUILD, files).map(|o| {
            o.into_iter()
                .map(|o| {
                    (
                        o.die,
                        o.rows.into_iter().filter_map(|r| r.group).collect::<Vec<_>>(),
                        o.reference,
                        o.complete,
                    )
                })
                .collect::<Vec<_>>()
        })
    };
    let row = |die: &str, groups: &[&str]| {
        (
            die.to_owned(),
            groups.iter().map(|g| (*g).to_owned()).collect::<Vec<_>>(),
            false,
            true,
        )
    };
    let india = row("nhl10-v5.53.0-0514186", &["India"]);
    assert_eq!(offers(&[first()]).as_deref(), Ok(&[india.clone()][..]));
    assert_eq!(
        offers(&[second(), first()]).as_deref(),
        Ok(&[
            india,
            row("nhl10-v5.53.0-0508522", &["Euro-A", "Euro-A SWAP"]),
            row("nhl10-v5.53.0-0508528", &["Euro-D"]),
        ][..])
    );
    assert_eq!(
        offers(&[second()]).expect_err("no core"),
        format!("V 5.53.0 also needs the installer with the phone's software: add {SOFTWARE}")
    );
}

/// Another main image of the registered version, as another region's package holds: a build of its own, known by its
/// digest too, from the installer as from its file alone; two such in one package are two builds.
#[test]
fn another_main_image_of_the_version_is_a_build_of_its_own() {
    let core = |name: &str, seed: u64| {
        let c = syn::core_named(seed, &["V 5.53.0", "30-12-04", "NHL-10", "(c) NMP."]);
        let v = syn::variant(&c, seed, "31", &[1, 31]);
        let alone = personal::identify(name, &c.file);
        assert!(
            matches!(alone.builds.as_slice(), [b] if b.starts_with("nhl10-v5.53.0-p")),
            "{:?}: {}",
            alone.builds,
            alone.what
        );
        (
            alone.builds.concat(),
            [(name.to_owned(), c.file), (format!("{name}.v"), v.file)],
        )
    };
    let (c6, c7) = (core("NHL105530.C6", 0x6006), core("NHL105530.C7", 0x7007));
    let ini = |code: &str, core: &str| {
        let ini = format!(
            "[ProductInfo]\r\nProductType=NHL-10\r\nPpmId={core}.v\r\nDescription=China\r\n\r\n\
             [Flashing]\r\nImageFile={core}\r\nImageFileVersion=5.53.0\r\n"
        );
        (format!("{code}.ini"), ini.into_bytes())
    };
    let type_ini = "[ProductInfo]\r\nProductType=NHL-10\r\n\r\n[Flashing]\r\nImageFile=\r\nPPMFile=?\r\n";
    let mut files = vec![
        ("nhl_10.ini".to_owned(), type_ini.as_bytes().to_vec()),
        ini("0511111", "NHL105530.C6"),
        ini("0511112", "NHL105530.C7"),
    ];
    files.extend(c6.1.clone());
    files.extend(c7.1.clone());
    let (name, bytes) = installer("china.exe", files);
    let i = personal::identify(&name, &bytes);
    assert_eq!(i.role, Some(FileRole::Installer), "{}", i.what);
    assert_eq!(i.builds, [c6.0.clone(), c7.0.clone()]);
    for (id, code) in [(&c6.0, "0511111"), (&c7.0, "0511112")] {
        let offers = personal::offers(id, &[(name.clone(), bytes.clone())]).expect("its variants");
        let dies: Vec<&str> = offers.iter().map(|o| o.die.as_str()).collect();
        assert_eq!(dies, [format!("{id}-{code}")]);
        assert_eq!(
            ngfxe_emu_factory::variant::mark(id),
            Some(ngfxe_emu_factory::variant::NOT_TESTED)
        );
    }
}

/// A package's files unpacked, in a folder or one by one, offer the variants its installer does, under the same ids: a
/// variant goes with the core whose ROM's digest it repeats, so one of another core in the same folder is that core's.
/// Under names that say nothing a variant is known by its own id.
#[test]
fn the_files_of_any_version_unpacked_offer_what_their_package_does() {
    let version = |v: &str, seed: u64| syn::core_named(seed, &[v, "30-12-04", "NHL-10", "(c) NMP."]);
    let (core, other) = (version("V 5.27.0", 0x2700), version("V 4.17.0", 0x1700));
    let ini = |code: &str, group: &str, core: &str, variant: &str| {
        let ini = format!(
            "[ProductInfo]\r\nProductType=NHL-10\r\nPpmId={core}.{variant}\r\nDescription={group}\r\n\r\n\
             [Flashing]\r\nImageFile={core}.C1\r\nImageFileVersion=\r\n"
        );
        (format!("{code}.ini"), ini.into_bytes())
    };
    let pack = |c: &syn::Core, stem: &str, id: &str, languages: &[u16]| {
        let v = syn::variant(c, 0x40, id, languages);
        (format!("{stem}.{id}"), v.file)
    };
    let type_ini = "[ProductInfo]\r\nProductType=NHL-10\r\n\r\n[Flashing]\r\nImageFile=\r\nPPMFile=?\r\n";
    let files = vec![
        ("nhl_10.ini".to_owned(), type_ini.as_bytes().to_vec()),
        ini("0508522", "Euro-A", "NHL105270", "02"),
        ini("0508523", "Euro-A SWAP", "NHL105270", "02"),
        ini("0508528", "Euro-D", "NHL105270", "05"),
        ini("0514186", "India", "NHL104170", "02"),
        ("NHL105270.C1".to_owned(), core.file.clone()),
        pack(&core, "NHL105270", "02", &[1, 2, 3]),
        pack(&core, "NHL105270", "05", &[1, 13]),
        ("NHL104170.C1".to_owned(), other.file.clone()),
        pack(&other, "NHL104170", "02", &[1, 59]),
    ];
    let offers = |build: &str, files: &[Named]| {
        let all = personal::offers(build, files).expect("its variants").into_iter();
        let mut all: Vec<_> = all
            .map(|o| {
                let languages: Vec<String> = o.languages.into_iter().map(|l| l.name).collect();
                (o.die, o.letter, languages, o.reference, o.complete)
            })
            .collect();
        all.sort();
        all
    };
    let folder: Vec<Named> = files
        .iter()
        .map(|(n, b)| (format!("6600/flash/{n}"), b.clone()))
        .collect();
    let i = personal::identify_files("6600", folder.clone());
    assert_eq!(i.role, Some(FileRole::FlashFile), "{}", i.what);
    let package = installer("any.exe", files.clone());
    for (build, dies) in [
        ("nhl10-v5.27.0", &["nhl10-v5.27.0", "nhl10-v5.27.0-0508528"][..]),
        ("nhl10-v4.17.0", &["nhl10-v4.17.0-0514186"]),
    ] {
        assert!(i.builds.iter().any(|b| b == build), "{:?}", i.builds);
        let all = offers(build, std::slice::from_ref(&package));
        assert_eq!(all.iter().map(|(die, ..)| die.as_str()).collect::<Vec<_>>(), dies);
        assert!(all.iter().all(|(.., complete)| *complete), "{all:?}");
        assert_eq!(offers(build, &folder), all, "{build}: a folder");
        assert_eq!(offers(build, &files), all, "{build}: loose");
    }
    // names that say nothing, and no product code
    let plain = |n: &str, from: &str| {
        let (_, b) = files.iter().find(|(x, _)| x == from).expect("one of them");
        (n.to_owned(), b.clone())
    };
    let bare = [
        plain("a", "NHL105270.C1"),
        plain("b", "NHL105270.05"),
        plain("c", "NHL104170.02"),
    ];
    let names = |l: &[&str]| l.iter().map(|x| (*x).to_owned()).collect::<Vec<_>>();
    assert_eq!(
        offers("nhl10-v5.27.0", &bare),
        [(
            "nhl10-v5.27.0-pack-05".to_owned(),
            Some("05".to_owned()),
            names(&["01", "13"]),
            false,
            true
        )]
    );
    let alone = personal::identify("b", &bare[1].1);
    assert_eq!(
        alone.what,
        "a language pack (pack 05, 2 languages) of a Symbian phone: give it together with the phone's software it is \
         for (the main flash file)"
    );
}

/// The loose files of another type of a Symbian phone, which shares its main image, are that type's by what their
/// variants state; beside the phone's own variant they are left out.
#[test]
fn the_variants_of_another_type_are_not_the_phone_s() {
    let lines = |t: &'static str| ["V 4.0998.2", "01-10-04", t, "(c)NMP"];
    let core = syn::core_named(0x5252, &lines("RH-51"));
    let pack = |id: &str, t: &'static str| {
        let v = syn::variant_named(&core, 0x43, (id, &[1, 2]), &lines(t));
        (format!("x.{id}"), v.file)
    };
    let main = ("x.C1".to_owned(), core.file.clone());
    let words = "the Nokia 7610b (RH-52) V 4.0998.2. ngfxe has another type of this phone, the RH-51.";
    let i = personal::identify_files("a folder", vec![main.clone(), pack("43", "RH-52"), pack("44", "RH-52")]);
    assert_eq!(
        (i.role, i.builds.len(), i.what),
        (None, 0, format!("the files of a data package of {words}"))
    );
    let both = vec![main, pack("43", "RH-52"), pack("02", "RH-51")];
    let i = personal::identify_files("a folder", both.clone());
    assert_eq!(i.builds, ["rh51-v4.0998.2"], "{}", i.what);
    let offers = personal::offers("rh51-v4.0998.2", &both).expect("its own variant");
    assert_eq!(
        offers.iter().map(|o| o.letter.as_deref()).collect::<Vec<_>>(),
        [Some("02")]
    );
    assert_eq!(
        personal::identify("x.43", &pack("43", "RH-52").1).what,
        "a language pack (pack 43, 2 languages) of the Nokia 7610b (RH-52). ngfxe has another type of this phone, the \
         RH-51."
    );
}
