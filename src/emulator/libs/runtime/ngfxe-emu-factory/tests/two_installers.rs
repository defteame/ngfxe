// SPDX-License-Identifier: MPL-2.0

//! A version of two installers, one with the phone's software and one with the tested variant (`BuildPins`'
//! `variant_package`): either alone is known for what it is and the other asked for by its name, and the two together
//! offer the variants of both. On synthetic packages with the 6600's file names (its files are known by them) and
//! variants that read as extension ROMs, as an offer that is complete needs; no firmware byte is in them.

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

/// An installer `name` that keeps `files` in the product's folder, as Nokia's do.
fn installer(name: &str, files: Vec<Named>) -> Named {
    let files = files.into_iter().map(|(n, b)| {
        let small = b.len() < 0x1000;
        IsFile::new(&n, 1, b, small)
    });
    let set = build(&IsSetSpec::new(&["", "NHL-10"], files.collect()));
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

/// The list a person chooses from: the first installer's own variants, and with the second one its own beside them, the
/// tested one marked and named as the build.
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
    let row = |die: &str, groups: &[&str], reference: bool| {
        (
            die.to_owned(),
            groups.iter().map(|g| (*g).to_owned()).collect::<Vec<_>>(),
            reference,
            true,
        )
    };
    let india = row("nhl10-v5.53.0-0514186", &["India"], false);
    assert_eq!(offers(&[first()]).as_deref(), Ok(&[india.clone()][..]));
    assert_eq!(
        offers(&[second(), first()]).as_deref(),
        Ok(&[
            india,
            row(BUILD, &["Euro-A", "Euro-A SWAP"], true),
            row("nhl10-v5.53.0-0508528", &["Euro-D"], false),
        ][..])
    );
    assert_eq!(
        offers(&[second()]).expect_err("no core"),
        format!("V 5.53.0 also needs the installer with the phone's software: add {SOFTWARE}")
    );
}
