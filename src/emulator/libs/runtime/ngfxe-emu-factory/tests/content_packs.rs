// SPDX-License-Identifier: MPL-2.0

//! Content packs given loose (the default tier): each goes with the language pack its name says by the package rule's
//! `content_id`, and an operator's with none; on a synthetic package of a version of the 3100 no build registers.

use ngfxe_emu_factory::personal::{self, MemberKind};
use ngfxe_emu_factory::set::{self, Choice};
use ngfxe_fw_facade::set::Set;
use ngfxe_testkit::synth::die::{PPM_AREAS, WINDOW_BASE, enciphered_main, ppm_of};
use ngfxe_testkit::synth::phoenix::{container, records_from_image, typical_mcu_tokens};
use ngfxe_testkit::synth::ppm::{FmanEntry, WindowSpec, window};

type Named = (String, Vec<u8>);

/// The package's key, its version and its type.
const KEY: u16 = 0x1D2C;
const VERSION: &str = "9.98";
const RH19: &str = "RH-19";
/// The build's id: a version no build registers.
const BUILD: &str = "rh19-v0998";

/// The flash file of the pack `plain`.
fn flash(plain: &[u8]) -> Vec<u8> {
    let records = records_from_image(WINDOW_BASE, plain, 0x4000, &[]);
    container(0xA2, &typical_mcu_tokens(&PPM_AREAS), &records)
}

fn language(letter: &str) -> Named {
    (format!("rh19__09.98{letter}"), flash(&ppm_of(VERSION, RH19, letter)))
}

/// The content pack of id `id`.
fn content(id: &str) -> Named {
    let plain = window(&WindowSpec::ucp(&[FmanEntry::file("/", "a.txt", 1, id.as_bytes())]));
    (format!("rh19__09.98.ucp_{id}"), flash(&plain))
}

/// The main image with the language packs of these letters and the content packs of these ids.
fn files(languages: &[&str], contents: &[&str]) -> Vec<Named> {
    let main = ("rh19__09.980".to_owned(), enciphered_main(VERSION, RH19, KEY));
    core::iter::once(main)
        .chain(languages.iter().map(|l| language(l)))
        .chain(contents.iter().map(|id| content(id)))
        .collect()
}

/// The language pack and the content `choice`'s recipe lays, by name, or why the set makes no recipe.
fn laid(given: Vec<Named>, choice: Choice) -> Result<(String, String), String> {
    let s = Set::open(given).unwrap();
    let found = set::found(&s);
    let (r, _) = set::recipe(BUILD, &s, &found[0], choice)?;
    Ok((r.ppm, r.ucp))
}

fn pack(letter: &str) -> Choice {
    Choice::Variant(format!("pack-{letter}"))
}

/// Each language pack is laid with the content named after it, whatever else is beside it.
#[test]
fn a_content_goes_with_the_language_pack_its_name_says() {
    let given = files(&["b", "c", "d"], &["ora_pl", "xd1", "xc1", "xb1"]);
    let want = |l: &str| Ok((format!("rh19__09.98{l}"), format!("rh19__09.98.ucp_x{l}1")));
    assert_eq!(laid(given.clone(), Choice::Reference), want("c"));
    for l in ["b", "d"] {
        assert_eq!(laid(given.clone(), pack(l)), want(l));
    }
    let offered: Vec<_> = personal::offers(BUILD, &given)
        .unwrap()
        .into_iter()
        .map(|o| (o.letter.unwrap(), o.complete, o.kind))
        .collect();
    assert_eq!(
        offered,
        ["b", "c", "d"].map(|l| (l.to_owned(), true, personal::OfferKind::Standard))
    );
}

/// An operator's content goes with no language pack by its name: it is told as what it is, and where nothing says which
/// pack it goes with, a variant that has no other content is refused with the words that say so.
#[test]
fn an_operator_s_content_goes_with_no_language_pack_by_its_name() {
    let given = files(&["b", "d"], &["ora_pl"]);
    assert_eq!(
        laid(given.clone(), pack("b")).unwrap_err(),
        "V 09.98's variant b: its content is not among these files (rh19__09.98.ucp_ora_pl is an operator's: its \
         name does not say which language pack it goes with)"
    );
    assert_eq!(
        laid(files(&["b"], &["xd1"]), pack("b")).unwrap_err(),
        "V 09.98's variant b: its content is not among these files"
    );
    let told = |f: &Named| {
        let i = personal::identify(&f.0, &f.1);
        let m = i.members.first().expect("one member").clone();
        assert_eq!(
            (m.kind, m.builds.as_slice()),
            (MemberKind::ContentPack, &[BUILD.to_owned()][..])
        );
        (i.what, m.pack, m.reference)
    };
    assert_eq!(
        told(&content("ora_pl")),
        (
            "a content package of V 09.98 (pack ora_pl, an operator's)".to_owned(),
            None,
            Some(false)
        )
    );
    assert_eq!(
        told(&content("xb1")),
        (
            "a content package of V 09.98 (pack xb1)".to_owned(),
            Some("b".to_owned()),
            Some(false)
        )
    );
    assert_eq!(told(&content("xc1")).2, Some(true));
}

/// An operator's content goes with the language pack a product-code file of the package lays it with, beside the retail
/// one of that pack; and with no such file, an only one goes with an only language pack.
#[test]
fn an_operator_s_content_goes_with_the_language_pack_its_code_says() {
    let code = |code: &str, ppm: &str, content: &str| {
        let ini = format!(
            "[ProductInfo]\r\nProductType={RH19}\r\nDescription=Group {code}\r\nPpmId={ppm}\r\n\
             ContentPackageId={content}\r\n"
        );
        (format!("{code}.ini"), ini.into_bytes())
    };
    let mut given = files(&["b", "d"], &["ora_pl", "xb1"]);
    given.extend([
        code("0500001", "b", "xb1"),
        code("0500002", "b", "ora_pl"),
        code("0500003", "b", "ora_pl"),
    ]);
    let slug = |s: &str| Choice::Variant(s.to_owned());
    let want = |id: &str| Ok(("rh19__09.98b".to_owned(), format!("rh19__09.98.ucp_{id}")));
    assert_eq!(laid(given.clone(), slug("0500001")), want("xb1"));
    assert_eq!(laid(given.clone(), slug("0500002")), want("ora_pl"));
    let offered: Vec<_> = personal::offers(BUILD, &given)
        .unwrap()
        .into_iter()
        .map(|o| (o.die, o.complete, o.kind))
        .collect();
    assert_eq!(
        offered,
        [
            ("rh19-v0998-0500001", true, personal::OfferKind::Standard),
            ("rh19-v0998-0500002", true, personal::OfferKind::Operator),
            ("rh19-v0998-pack-d", false, personal::OfferKind::Operator),
        ]
        .map(|(die, whole, kind)| (die.to_owned(), whole, kind))
    );
    assert_eq!(laid(files(&["b"], &["ora_pl"]), pack("b")), want("ora_pl"));
}

/// The files of a package of another type of the phone, with the main image both types share, are that type's: refused
/// in the words its installer is. The product's own type file beside them says nothing against them.
#[test]
fn the_files_of_another_type_s_package_are_not_the_product_s() {
    let type_file = |t: &str| {
        let ini = format!("[ProductInfo]\r\nProductType={t}\r\n[Flashing]\r\nImageFile=rh19__09.980\r\n");
        (format!("{t}.ini"), ini.into_bytes())
    };
    let with = |types: &[&str]| {
        let mut given = files(&["c"], &["xc1"]);
        given.extend(types.iter().map(|t| type_file(t)));
        given
    };
    let words = "the Nokia 3100b (RH-50) V 09.98. ngfxe has another type of this phone, the RH-19.";
    let i = personal::identify_files("a folder", with(&["RH-50"]));
    assert_eq!(
        (i.role, i.builds.len(), i.what),
        (None, 0, format!("the files of a data package of {words}"))
    );
    for types in [&[RH19][..], &["RH-50", RH19], &["ZZ-99"]] {
        let i = personal::identify_files("a folder", with(types));
        assert_eq!(i.builds, [BUILD], "{types:?}: {}", i.what);
    }
}
