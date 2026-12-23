// SPDX-License-Identifier: MPL-2.0

//! The packs a build keeps enciphered (the default tier): read with the build's own main image wherever a pack is read
//! (`window::window_of`, a file set, a package's variants), on the flash files `ngfxe_testkit::synth::die::enciphered`
//! makes, in both forms a build lays such a pack in.

use ngfxe_bytes::Memory;
use ngfxe_fw_core::Limits;
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_facade::decrypt::{DataCipher, DecryptOpts, checksum_closes, decrypt_file};
use ngfxe_fw_facade::package::{flash_set, product_folder, variants};
use ngfxe_fw_facade::phoenix::FlashFile;
use ngfxe_fw_facade::set::{NaiFile, Set, What};
use ngfxe_fw_facade::window::{nai, window, window_of};
use ngfxe_fw_facade::{Config, HostServices, Session};
use ngfxe_testkit::synth::die::{
    CLEAR, ENCIPHERED_BASE, ENCIPHERED_IMAGE_END, PPM_AREAS, WINDOW_BASE, enciphered, nai_of, ppm,
};
use ngfxe_testkit::synth::phoenix::{container, records_from_image, typical_mcu_tokens};
use ngfxe_testkit::synth::zip;

/// A key of the tests'.
const KEY: u16 = 0x1D2C;

/// What the build of the main image `file` reads its data files with.
fn cipher(file: Vec<u8>) -> DataCipher {
    let f = FlashFile::parse(file, &Limits::default()).unwrap();
    let d = decrypt_file(&f, &DecryptOpts::default()).unwrap();
    assert!(checksum_closes(&d.report), "{:?}", d.report);
    d.data_cipher().unwrap()
}

/// A flash file of `bytes` at `base`.
fn fls(base: u32, bytes: &[u8], areas: &[(u32, u32)]) -> Vec<u8> {
    container(
        0xA2,
        &typical_mcu_tokens(areas),
        &records_from_image(base, bytes, 0x4000, &[]),
    )
}

/// The window, where it starts and the erase areas, with the build's main image alone; on its own the file is no pack,
/// and neither is it another build's.
#[test]
fn a_pack_is_read_with_its_build_s_main_image() {
    let limits = Limits::default();
    for shared in [false, true] {
        let (main, pack) = enciphered(&ppm(), KEY, shared);
        let k = cipher(main);
        let alone = window(pack.clone(), &limits).unwrap_err().to_string();
        assert!(alone.contains("not a PPM/UCP container"), "{alone}");

        let w = window_of(pack.clone(), &limits, || Some(k.clone())).unwrap();
        assert_eq!(w.bytes, ppm(), "shared {shared}");
        let (file, at) = if shared {
            (ENCIPHERED_IMAGE_END & !0xFFFF, ENCIPHERED_IMAGE_END)
        } else {
            (ENCIPHERED_BASE, ENCIPHERED_BASE)
        };
        assert_eq!((w.base, w.erase_areas), (Some(at), vec![(file, file | 0xF_FFFF)]));

        // the whole file in plaintext, from its own base
        let (base, plain) = k
            .decrypt(&FlashFile::parse(pack.clone(), &limits).unwrap())
            .unwrap()
            .unwrap();
        assert_eq!((base, plain.len()), (file, ppm().len() + (at - file) as usize));
        assert!(plain.ends_with(&ppm()));

        let other = cipher(enciphered(&ppm(), KEY ^ 0x0101, shared).0);
        let why = window_of(pack, &limits, || Some(other)).unwrap_err().to_string();
        assert!(why.contains("another build's pack"), "{why}");
        assert!(format!("{k:?}").contains("redacted"), "the key is never shown");
    }
}

/// A pack in plaintext is read as it stands, its build's main image never asked for; a file the build has the phone
/// read in the clear is never deciphered.
#[test]
fn what_is_plaintext_is_never_deciphered() {
    let limits = Limits::default();
    let k = cipher(enciphered(&ppm(), KEY, false).0);
    let mut asked = false;
    let plain = fls(WINDOW_BASE, &ppm(), &PPM_AREAS);
    let w = window_of(plain, &limits, || {
        asked = true;
        None
    });
    assert_eq!((w.unwrap().base, asked), (Some(WINDOW_BASE), false));
    let stranger = fls(CLEAR.0, &[0x5A; 0x400], &[(CLEAR.0, CLEAR.1 - 1)]);
    let f = FlashFile::parse(stranger, &limits).unwrap();
    assert_eq!(k.decrypt(&f).unwrap(), None);
}

/// In a file set: the pack given before its main image is a language pack; without the image it is a data file of some
/// build that states nothing.
#[test]
fn a_set_reads_the_packs_of_its_main_images() {
    for shared in [false, true] {
        let (main, pack) = enciphered(&ppm(), KEY, shared);
        let file = |name: &str, bytes: &Vec<u8>| (name.to_owned(), bytes.clone());
        let set = Set::open(vec![file("p/zz.00t", &pack), file("p/zz.000", &main)]).unwrap();
        assert!(matches!(&set.members[1].what, What::MainImage(m) if m.key.is_some()));
        match &set.members[0].what {
            What::LanguagePack(l) => {
                assert_eq!((l.version.as_deref(), l.letter.as_str()), (Some("z9.99"), "t"));
                assert_eq!(l.languages, ["ENGL"]);
            }
            other => unreachable!("not a language pack: {other:?}"),
        }
        let alone = Set::open(vec![file("p/zz.00t", &pack)]).unwrap();
        assert_eq!(alone.members[0].what, What::DataFile);
        assert!(alone.members[0].what.is_flash());
    }
}

/// In a package: the pack its files name is read with the main image they name.
#[test]
fn a_package_s_variants_read_its_enciphered_packs() {
    let (main, pack) = enciphered(&ppm(), KEY, false);
    let entry = |name: &str, data: &[u8]| zip::Entry {
        name: format!("Products/AB-12/{name}"),
        data: data.to_vec(),
        method: zip::Method::Stored,
    };
    let package = zip::build(
        &[
            entry(
                "ab_12.ini",
                b"[ProductInfo]\r\nProductType=AB-12\r\n[Flashing]\r\nImageFile=ab1201.000\r\nPPMFile=ab1201.00?\r\n",
            ),
            entry(
                "0510001.ini",
                b"[ProductInfo]\r\nProductType=AB-12\r\nDescription=Euro A\r\nPpmId=a\r\n",
            ),
            entry("ab1201.000", &main),
            entry("ab1201.00a", &pack),
        ],
        &[],
    );
    let s = Session::new(Config::default(), HostServices::default()).unwrap();
    let d = DefaultCtx::default();
    let ctx = d.ctx();
    let root = s.open_source(Memory::source(package), "unpacked.zip", &ctx).unwrap();
    let v = variants(&s, root, "AB-12", &ctx).unwrap();
    assert_eq!(v.len(), 1, "{v:?}");
    assert_eq!(
        (v[0].code.as_deref(), v[0].ppm.as_deref(), v[0].letter.as_deref()),
        (Some("0510001"), Some("ab1201.00a"), Some("t"))
    );
    let languages: Vec<&str> = v[0].languages.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(languages, ["ENGL"]);
    // its type file has no template for a content: the package flashes none, and the entry lacks none
    assert!(v[0].content.is_none() && v[0].complete, "{v:?}");
}

/// An installation set that keeps the phone's files in a folder of their own, beside the installer's: the product's
/// folder is where its type file lies, and the package's table is read there.
#[test]
fn a_product_s_folder_is_where_its_type_file_lies() {
    let (main, pack) = enciphered(&ppm(), KEY, false);
    let entry = |name: &str, data: &[u8]| zip::Entry {
        name: name.to_owned(),
        data: data.to_vec(),
        method: zip::Method::Stored,
    };
    let package = zip::build(
        &[
            entry("set/setup.ini", b"[Startup]\r\nAppName=x\r\n"),
            entry(
                "set/ab-12/ab_12.ini",
                b"[ProductInfo]\r\nProductType=AB-12\r\n[Flashing]\r\nImageFile=ab1201.000\r\nPPMFile=ab1201.00?\r\n",
            ),
            entry("set/ab-12/ab1201.000", &main),
            entry("set/ab-12/ab1201.00t", &pack),
        ],
        &[],
    );
    let s = Session::new(Config::default(), HostServices::default()).unwrap();
    let d = DefaultCtx::default();
    let ctx = d.ctx();
    let root = s.open_source(Memory::source(package), "unpacked.zip", &ctx).unwrap();
    let folder = product_folder(&s, root, "AB-12", &ctx)
        .unwrap()
        .expect("the product's folder");
    let v = variants(&s, folder, "AB-12", &ctx).unwrap();
    assert_eq!(
        v.iter()
            .map(|e| (e.code.as_deref(), e.letter.as_deref(), e.complete))
            .collect::<Vec<_>>(),
        [(None, Some("t"), true)],
        "the pack no product code names"
    );
    let flashes = flash_set(&s, folder, "AB-12", None, &ctx).unwrap();
    assert_eq!(
        flashes.mcu.as_deref(),
        Some("ab1201.000"),
        "what it flashes, read there"
    );
    assert_eq!(product_folder(&s, root, "CD-34", &ctx).unwrap(), None);
}

/// A NAI file of the tests': its `LIST` chunk of the form `NAI\0`, then bytes of no meaning.
fn nai_file() -> Vec<u8> {
    let mut b = b"LIST\0\0\x01\0NAI\0".to_vec();
    b.extend((0..0x400u32).map(|i| (i * 7) as u8));
    b
}

/// A NAI file is read as it stands, or with its build's main image where the build keeps it enciphered; a pack is no
/// NAI file, and neither is a NAI file under another build's key.
#[test]
fn a_nai_file_is_read_as_it_stands_or_with_its_build_s_main_image() {
    let limits = Limits::default();
    let plain = fls(
        ENCIPHERED_BASE,
        &nai_file(),
        &[(ENCIPHERED_BASE, ENCIPHERED_BASE | 0xF_FFFF)],
    );
    let w = nai(plain, &limits, || None).unwrap();
    assert_eq!((w.base, w.bytes), (Some(ENCIPHERED_BASE), nai_file()));
    let (main, file) = enciphered(&nai_file(), KEY, false);
    let k = cipher(main);
    let w = nai(file.clone(), &limits, || Some(k.clone())).unwrap();
    assert_eq!(
        (w.base, w.bytes.as_slice()),
        (Some(ENCIPHERED_BASE), nai_file().as_slice())
    );
    let why = |r: Result<_, ngfxe_fw_core::Error>| r.unwrap_err().to_string();
    assert!(why(nai(file.clone(), &limits, || None)).contains("no NAI file"));
    let other = cipher(enciphered(&nai_file(), KEY ^ 0x0101, false).0);
    assert!(why(nai(file, &limits, || Some(other))).contains("no NAI file"));
    assert!(why(nai(fls(WINDOW_BASE, &ppm(), &PPM_AREAS), &limits, || None)).contains("no NAI file"));
}

/// A set knows a NAI file by what it holds, in plaintext or read with its build's main image, and by what it states:
/// its version, its type and its variant's letters. Without that main image it says nothing; a file with no such chunk
/// states nothing.
#[test]
fn a_set_knows_a_nai_file_and_what_it_states() {
    let nai = nai_of("9.99", "ZZ-0", "ed");
    let what = |files: Vec<(&str, Vec<u8>)>| {
        let files = files.into_iter().map(|(n, b)| (n.to_owned(), b)).collect();
        let set = Set::open(files).unwrap();
        set.members.last().unwrap().what.clone()
    };
    let stated = What::Nai(NaiFile {
        version: Some("9.99".to_owned()),
        product: Some("ZZ-0".to_owned()),
        letters: Some("ed".to_owned()),
    });
    let areas = [(ENCIPHERED_BASE, ENCIPHERED_BASE | 0xF_FFFF)];
    assert_eq!(what(vec![("a", fls(ENCIPHERED_BASE, &nai, &areas))]), stated);
    let (main, file) = enciphered(&nai, KEY, false);
    assert_eq!(what(vec![("m", main.clone()), ("a", file.clone())]), stated);
    assert_eq!(what(vec![("a", file.clone())]), What::DataFile);
    let (other, _) = enciphered(&nai, KEY ^ 0x0101, false);
    assert_eq!(what(vec![("m", other), ("a", file)]), What::DataFile);
    let bare = fls(ENCIPHERED_BASE, &nai_file(), &areas);
    assert_eq!(what(vec![("m", main), ("a", bare)]), What::Nai(NaiFile::default()));
}
