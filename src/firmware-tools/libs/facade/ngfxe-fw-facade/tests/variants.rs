// SPDX-License-Identifier: MPL-2.0

//! A package's variants (`ngfxe_fw_facade::package::variants`, the default tier) on a synthesised package
//! (`ngfxe-testkit`'s builders): a product-type file whose templates name the packs by a letter; five product-code
//! files (two rows that lay the same files, an operator's content, a row whose content pack is missing, a row of
//! another product); and packs read for what they say of themselves (a language pack's letter and languages named by
//! the kb, a content pack's files). The same files as an installer and unpacked into an archive's folder give the same
//! entries; a pack no product code names is an entry by its letter; a file the letter's template names that is no
//! language pack (the main image here, as on a real package) is none. Packs of the other byte order (the 6230's), which
//! lie in their Phoenix containers, list the same.

use ngfxe_bytes::Memory;
use ngfxe_fw_core::Error;
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_facade::package::{PackageVariant, type_stated, variants};
use ngfxe_fw_facade::{Config, HostServices, Session};
use ngfxe_testkit::synth::isc::{IsFile, IsSetSpec, build};
use ngfxe_testkit::synth::launcher::installer_b;
use ngfxe_testkit::synth::phoenix::{Token, container, records_from_image};
use ngfxe_testkit::synth::ppm::{ChunkSpec, FmanEntry, SubSpec, WindowSpec, fman_chunk, window};
use ngfxe_testkit::synth::zip;

const TYPE_INI: &str = "[ProductInfo]\r\nProductType=AB-12\r\n[Flashing]\r\nImageFile=ab12_01.000\r\n\
                        ImageFileVersion=01.00\r\nPPMFile=ab12_01.00?\r\nContentFile=ab12_01.00.ucp_?\r\n";

fn code_ini(product: &str, group: &str, ppm: &str, content: &str) -> Vec<u8> {
    format!(
        "[ProductInfo]\r\nProductType={product}\r\nDescription={group}\r\nPpmId={ppm}\r\nContentPackageId={content}\r\n"
    )
    .into_bytes()
}

/// The byte order a package's packs are in.
#[derive(Clone, Copy, PartialEq)]
enum Order {
    Big,
    Little,
}

/// A pack's file: a big-endian window as it is, a little-endian one in its container, which says where it is laid.
fn pack(w: &WindowSpec) -> Vec<u8> {
    let b = window(w);
    if w.big_endian {
        return b;
    }
    let areas = Token::erase_areas(&[(0x0094_0000, 0x00B3_FFFF)]);
    let records = records_from_image(0x0094_0000, &b, 0x400, &[]);
    container(0xA2, &[Token::asciiz(0xC2, "TIKU BT2"), areas], &records)
}

/// A language pack of letter `letter` naming `langs` (`(name, id)`).
fn language_pack(order: Order, letter: &str, langs: &[(&[u8; 4], u32)]) -> Vec<u8> {
    let mut subs: Vec<SubSpec> = langs
        .iter()
        .map(|(name, id)| SubSpec {
            id: *id,
            name: **name,
            flags: [0x98, 0, 0, 0],
            body: vec![0; 4],
        })
        .collect();
    subs.push(SubSpec {
        id: 0x35,
        name: *b"COMM",
        flags: [0x80, 0, 0, 0],
        body: vec![0; 4],
    });
    let mut l = [0u8; 4];
    l[..letter.len()].copy_from_slice(letter.as_bytes());
    pack(&WindowSpec {
        big_endian: order == Order::Big,
        letter: l,
        ..WindowSpec::ppm(vec![ChunkSpec::new(b"TEXT", b"ABC0101", subs)])
    })
}

/// A content pack of `files` files under one folder.
fn content_pack(order: Order, files: usize) -> Vec<u8> {
    let mut e = vec![FmanEntry::folder("/", "Gallery")];
    e.extend((0..files).map(|i| FmanEntry::file("/Gallery/", &format!("f{i}.txt"), 1, b"x")));
    let big = order == Order::Big;
    pack(&WindowSpec {
        big_endian: big,
        chunks: vec![fman_chunk(&e, big)],
        ..WindowSpec::ucp(&e)
    })
}

/// The package's files, its packs in the byte order `o`: `(name, bytes)`.
fn files(o: Order) -> Vec<(String, Vec<u8>)> {
    vec![
        ("ab_12.ini".into(), TYPE_INI.as_bytes().to_vec()),
        // the main image: its name is the language pack template's with `0` (ab12_01.00?), and it is no pack
        ("ab12_01.000".into(), vec![0xA5; 64]),
        ("0000000.ini".into(), code_ini("AB-12", "Bench", "a", "a")),
        ("0510001.ini".into(), code_ini("AB-12", "Euro A", "a", "a")),
        ("0510002.ini".into(), code_ini("AB-12", "SWAP Euro A", "a", "a")),
        ("0510003.ini".into(), code_ini("AB-12", "An Operator", "a", "OPR")),
        ("0510004.ini".into(), code_ini("AB-12", "Euro B", "b", "b")),
        ("0510005.ini".into(), code_ini("ZZ-99", "Another product", "a", "a")),
        (
            "ab12_01.00a".into(),
            language_pack(o, "A", &[(b"EN00", 0x01), (b"UK00", 0x29), (b"ZZ99", 0x63)]),
        ),
        (
            "ab12_01.00b".into(),
            language_pack(o, "B", &[(b"ENGL", 0x01), (b"RUSS", 0x0F)]),
        ),
        (
            "ab12_01.00c".into(),
            language_pack(o, "C", &[(b"EN00", 0x01), (b"ZH10", 0x17)]),
        ),
        ("ab12_01.00.ucp_a".into(), content_pack(o, 3)),
        ("ab12_01.00.ucp_OPR".into(), content_pack(o, 5)),
        ("ab12_01.00.ucp_c".into(), content_pack(o, 2)),
        ("readme.txt".into(), b"a synthetic package\r\n".to_vec()),
    ]
}

fn installer(o: Order) -> Vec<u8> {
    let set = build(&IsSetSpec::new(
        &[""],
        files(o).into_iter().map(|(n, b)| IsFile::new(&n, 0, b, true)).collect(),
    ));
    installer_b(&set).bytes
}

fn unpacked_zip(o: Order) -> Vec<u8> {
    let entries: Vec<zip::Entry> = files(o)
        .into_iter()
        .map(|(n, b)| zip::Entry {
            name: format!("Products/AB-12/{n}"),
            data: b,
            method: zip::Method::Stored,
        })
        .collect();
    zip::build(&entries, &[])
}

fn listing(bytes: Vec<u8>, name: &str) -> Result<Vec<PackageVariant>, Error> {
    let s = Session::new(Config::default(), HostServices::default()).unwrap();
    let d = DefaultCtx::default();
    let ctx = d.ctx();
    let root = s.open_source(Memory::source(bytes), name, &ctx).unwrap();
    variants(&s, root, "AB-12", &ctx)
}

fn check(v: &[PackageVariant]) {
    let codes: Vec<Option<&str>> = v.iter().map(|e| e.code.as_deref()).collect();
    assert_eq!(
        codes,
        [Some("0510001"), Some("0510003"), Some("0510004"), None],
        "by lowest code, then by letter; another product's row is none of them, nor is the code of zeros"
    );
    let a = &v[0];
    assert_eq!(
        a.codes().collect::<Vec<_>>(),
        ["0510001", "0510002"],
        "the rows that lay one set of files"
    );
    assert_eq!(a.group(), Some("Euro A"), "known by its lowest code's group");
    assert_eq!(
        (
            a.mcu.as_deref(),
            a.version.as_deref(),
            a.ppm.as_deref(),
            a.content.as_deref()
        ),
        (
            Some("ab12_01.000"),
            Some("01.00"),
            Some("ab12_01.00a"),
            Some("ab12_01.00.ucp_a")
        )
    );
    assert_eq!(
        (a.letter.as_deref(), a.content_files, a.complete),
        (Some("A"), Some(3), true)
    );
    let names: Vec<(&str, u32, Option<&str>, Option<&str>)> = a
        .languages
        .iter()
        .map(|l| (l.name.as_str(), l.id, l.tag.as_deref(), l.english.as_deref()))
        .collect();
    assert_eq!(
        names,
        [
            ("EN00", 0x01, Some("en"), Some("English")),
            ("UK00", 0x29, Some("uk"), Some("Ukrainian")),
            ("ZZ99", 0x63, None, None),
        ],
        "in the pack's order, COMM left out, a name the table lacks by its name alone"
    );
    assert_eq!(a.languages[1].own.as_deref(), Some("Українська"));
    let op = &v[1];
    assert_eq!(
        (op.group(), op.content.as_deref(), op.content_files, op.complete),
        (Some("An Operator"), Some("ab12_01.00.ucp_OPR"), Some(5), true),
        "an operator's content is an entry of its own"
    );
    assert_eq!(
        op.languages, a.languages,
        "the one language pack, read once, the same facts"
    );
    let b = &v[2];
    assert_eq!(
        (b.content.as_deref(), b.letter.as_deref(), b.complete),
        (None, Some("B"), false),
        "a row whose content pack the package lacks is listed, not complete"
    );
    let c = &v[3];
    assert_eq!(
        (
            c.rows.len(),
            c.letter.as_deref(),
            c.content.as_deref(),
            c.content_files,
            c.complete
        ),
        (0, Some("C"), Some("ab12_01.00.ucp_c"), Some(2), true),
        "a pack no code names, by its letter, with the content pack of its letter"
    );
    assert_eq!(c.group(), None);
}

#[test]
fn an_installer_s_variants_are_its_rows_kept_by_the_files_they_lay() {
    check(&listing(installer(Order::Big), "AB-12_DP.exe").unwrap());
}

#[test]
fn the_files_unpacked_into_an_archive_list_the_same_variants() {
    check(&listing(unpacked_zip(Order::Big), "unpacked.zip").unwrap());
}

#[test]
fn packs_of_the_other_byte_order_list_the_same_variants() {
    check(&listing(installer(Order::Little), "AB-12_DP.exe").unwrap());
    check(&listing(unpacked_zip(Order::Little), "unpacked.zip").unwrap());
}

/// A package says whose it is by its type file wherever that lies, with no product asked for.
#[test]
fn a_package_states_its_type_from_a_folder_of_its_own() {
    let of = |bytes: Vec<u8>| {
        let s = Session::new(Config::default(), HostServices::default()).unwrap();
        let d = DefaultCtx::default();
        let root = s.open_source(Memory::source(bytes), "x.zip", &d.ctx()).unwrap();
        type_stated(&s, root, &d.ctx()).unwrap()
    };
    let stated = Some(("AB-12".to_owned(), Some("01.00".to_owned())));
    assert_eq!(of(unpacked_zip(Order::Big)), stated);
    assert_eq!(of(installer(Order::Big)), stated);
    let none = zip::Entry {
        name: "notes/settings.ini".to_owned(),
        data: b"[Window]\r\nLeft=1\r\n".to_vec(),
        method: zip::Method::Stored,
    };
    assert_eq!(of(zip::build(&[none], &[])), None);
}

/// Another version's files under the same names but for the version are its table too, by the same product codes; a main
/// image of a version without its packs is none.
#[test]
fn another_version_s_files_beside_the_table_s_are_read_by_it() {
    let mut all = files(Order::Big);
    let another: Vec<(String, Vec<u8>)> = all
        .iter()
        .filter(|(n, _)| n.starts_with("ab12_01.00"))
        .map(|(n, b)| (n.replace("01.00", "02.50"), b.clone()))
        .collect();
    all.extend(another);
    all.push(("ab12_03.000".to_owned(), vec![0xA5; 64]));
    let set = all.into_iter().map(|(n, b)| IsFile::new(&n, 0, b, true)).collect();
    let v = listing(installer_b(&build(&IsSetSpec::new(&[""], set))).bytes, "x.exe").unwrap();
    let (own, other): (Vec<PackageVariant>, Vec<PackageVariant>) =
        v.into_iter().partition(|e| e.mcu.as_deref() == Some("ab12_01.000"));
    check(&own);
    assert!(
        other
            .iter()
            .all(|e| (e.mcu.as_deref(), e.version.as_deref()) == (Some("ab12_02.500"), Some("02.50")))
    );
    let codes = |v: &[PackageVariant]| v.iter().map(|e| (e.code.clone(), e.complete)).collect::<Vec<_>>();
    assert_eq!(codes(&other), codes(&own));
    assert_eq!(other[0].ppm.as_deref(), Some("ab12_02.50a"));
}

/// A phone with an application engine: each product code names the engine's files whole and no pack. The codes that lay
/// the same files are one entry, whole where each file is there; one whose variant is missing is not.
#[test]
fn an_application_engine_s_files_are_a_variant() {
    let type_ini = "[ProductInfo]\r\nProductType=AB-12\r\n[Flashing]\r\nImageFile=none\r\nAdspFile=?\r\n\
                    AdspCpFile=?\r\nAdspCp2File=?\r\n";
    let code = |group: &str, id: &str| {
        format!(
            "[ProductInfo]\r\nProductType=AB-12\r\nDescription={group}\r\nAdspSwId=ab12n1.c01\r\n\
             AdspCpId=ab12n1.l{id}\r\nAdspCp2Id=ab12n1.u{id}\r\n[Flashing]\r\nImageFile=AB12_1.001\r\n"
        )
        .into_bytes()
    };
    let file = |n: &str| (n.to_owned(), vec![0xA5; 64]);
    let files = vec![
        ("ab_12.ini".to_owned(), type_ini.as_bytes().to_vec()),
        ("0510001.ini".to_owned(), code("Euro English", "01")),
        ("0510002.ini".to_owned(), code("Euro English - SA", "01")),
        ("0510003.ini".to_owned(), code("Euro Nordic", "02")),
        ("0510004.ini".to_owned(), code("Euro Baltic", "03")),
        file("AB12_1.001"),
        file("ab12n1.c01"),
        file("ab12n1.l01"),
        file("ab12n1.u01"),
        file("ab12n1.l02"),
        file("ab12n1.u02"),
        file("ab12n1.u03"),
    ];
    let set = files.into_iter().map(|(n, b)| IsFile::new(&n, 0, b, true)).collect();
    let v = listing(installer_b(&build(&IsSetSpec::new(&[""], set))).bytes, "x.exe").unwrap();
    let rows: Vec<(Vec<&str>, Option<&str>, bool)> =
        v.iter().map(|e| (e.codes().collect(), e.group(), e.complete)).collect();
    assert_eq!(
        rows,
        [
            (vec!["0510001", "0510002"], Some("Euro English"), true),
            (vec!["0510003"], Some("Euro Nordic"), true),
            (vec!["0510004"], Some("Euro Baltic"), false),
        ]
    );
    assert!(
        v.iter()
            .all(|e| e.ppm.is_none() && e.content.is_none() && e.letter.is_none())
    );
}

#[test]
fn a_package_without_the_product_s_type_file_has_none_to_list() {
    let s = Session::new(Config::default(), HostServices::default()).unwrap();
    let d = DefaultCtx::default();
    let ctx = d.ctx();
    let root = s
        .open_source(Memory::source(installer(Order::Big)), "AB-12_DP.exe", &ctx)
        .unwrap();
    assert!(matches!(variants(&s, root, "CD-34", &ctx), Err(Error::NotFound)));
    let other = s
        .open_source(Memory::source(b"not a package".to_vec()), "x.bin", &ctx)
        .unwrap();
    assert!(matches!(variants(&s, other, "AB-12", &ctx), Err(Error::NotFound)));
}
