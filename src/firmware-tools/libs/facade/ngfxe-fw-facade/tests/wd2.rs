// SPDX-License-Identifier: MPL-2.0

//! WD2 packages and their pairs of core and variant.
//!
//! - A synthesised WD2 package (`ngfxe-testkit`'s `synth::wd2`, as an installer and unpacked into an archive's
//!   folder): a product-type file whose `ImageFile` is empty and whose `PPMFile` is `?`, three product codes naming one
//!   core (`[Flashing] ImageFile`, `ImageFileVersion`) and two variants by their whole file names (`PpmId`), no content
//!   pack. Two entries, each complete, its variant read as an extension ROM: its id from `lang.txt`, its languages from
//!   its resources' `.rNN` suffixes, no letter. A row whose variant the package lacks is an incomplete entry. The
//!   cores of a package of several are listed by its product codes alone. A package of variants alone lists them beside
//!   the package with the core.
//! - Firmware trials (`--ignored`; each skips, and says so, without `NGFXE_FIRMWARES` or the 7610's shelf): the 7610's
//!   first package (EA 1.0, MCU 4.0421.4), the phone's own build: its core and its `.26` variant laid, both of Nokia's
//!   digests matching over the ranges and with the MD5s measured on the shelf \[C:run, 2026-12-11\]; its listing
//!   pairing `.26` with that core under its product codes; the core's `@flash:cpu` reading die 1's files, and the
//!   variant's read as its extension ROM; and the ISA boundary its image's tables name, on that pair and on the last
//!   core's (EA 7.0, MCU 7.0642.0) with its first complete entry's variant; and the DSP program each carries, read by its
//!   own reset handler through the DSP's window (`ngfxe-fw-mcu`'s `wd2::dsp`), on those two cores and the China
//!   package's (CH 7.0, MCU 7.0642.0).
//! - A developer's check (`--ignored`; it skips, and says so, without `NGFXE_WD2_ROM_DUMP`, the shelf, or a package of
//!   the dump's build on it): `NGFXE_WD2_ROM_DUMP` names a 7610's ROM dump, the core ROM as a running phone reads it
//!   (`wd2::is_dump`). Its tree reads whole; its build is found on the shelf by the version its `sw.txt` spells, the
//!   core by its digest entry 1, the variant by its boot block; and every byte of it is the pair's laid flash, the
//!   window's span as the phone reads it, the FAID area a laid flash leaves blank, or flash the build leaves alone
//!   (`wd2::dump`). The runs are printed by address and kind; no byte of the dump is.

use ngfxe_bytes::{Memory, ReadAt};
use ngfxe_digest::sha256_hex;
use ngfxe_fw_core::ctx::{DefaultCtx, OpCtx};
use ngfxe_fw_core::{Error, Limits, NodeId};
use ngfxe_fw_facade::decrypt::{DecryptOpts, checksum_closes};
use ngfxe_fw_facade::package::{self, PackageVariant, variants};
use ngfxe_fw_facade::phoenix::FlashFile;
use ngfxe_fw_facade::{Config, HostServices, Session, wd2};
use ngfxe_fw_mcu::wd2::dsp::{self as wd2_dsp, Claim};
use ngfxe_fw_mcu::wd2::{Reading, check};
use ngfxe_testkit::Root;
use ngfxe_testkit::synth::isc::{IsFile, IsSetSpec, build};
use ngfxe_testkit::synth::launcher::installer_b;
use ngfxe_testkit::synth::wd2 as syn;
use ngfxe_testkit::synth::zip;
use ngfxe_testkit::trial::{root_or_skip, say, skip};

// ---- a synthesised package ------------------------------------------------------------------------------------------

/// The type file as a WD2 package's reads: no main image of its own, the variant named whole by each product code.
const TYPE_INI: &str = "\r\n[ProductInfo]\r\nProductType=XW-01\r\n\r\n[MTC]\r\nModeTransitionTimeOut=35000\r\n\r\n\
                        [Flashing]\r\nImageFile=\r\nPPMFile=?\r\nImageSettings=SPEEDUP\r\nPpmSettings=SPEEDUP\r\n\
                        FactorySetEnabled=1\r\n";

/// A product code's file: its group, the variant's whole file name, its core and the core's version.
fn code_ini(group: &str, variant: &str) -> Vec<u8> {
    format!(
        "[ProductInfo]\r\nProductType=XW-01\r\nPpmId={variant}\r\nDescription={group}\r\n\
         RestoreDefaultRestore=1\r\n\r\n[Flashing]\r\nImageFile=XW01PE10001.C1\r\nImageFileVersion=1.0001.1\r\n\r\n\
         [Modes]\r\nDefault=Test\r\n"
    )
    .into_bytes()
}

/// The package's files: `(name, bytes)`; `more` codes added.
fn files(more: &[(&str, &str, &str)]) -> Vec<(String, Vec<u8>)> {
    let c = syn::core(0x7D02);
    let a = syn::variant(&c, 0x26, "26", &[1, 2]);
    let b = syn::variant(&c, 0x27, "27", &[3, 157]);
    let mut out = vec![
        ("XW_01.ini".to_owned(), TYPE_INI.as_bytes().to_vec()),
        ("0600001.ini".to_owned(), code_ini("Region A", "XW01PE10001.26")),
        ("0600002.ini".to_owned(), code_ini("Region A SWAP", "XW01PE10001.26")),
        ("0600003.ini".to_owned(), code_ini("Region B", "XW01PE10001.27")),
        ("XW01PE10001.C1".to_owned(), c.file),
        ("XW01PE10001.26".to_owned(), a.file),
        ("XW01PE10001.27".to_owned(), b.file),
        ("readme.txt".to_owned(), b"a synthetic package\r\n".to_vec()),
    ];
    out.extend(
        more.iter()
            .map(|(code, group, variant)| (format!("{code}.ini"), code_ini(group, variant))),
    );
    out
}

fn installer(files: Vec<(String, Vec<u8>)>) -> Vec<u8> {
    let set = build(&IsSetSpec::new(
        &[""],
        files
            .into_iter()
            .map(|(n, b)| {
                let small = b.len() < 0x1000;
                IsFile::new(&n, 0, b, small)
            })
            .collect(),
    ));
    installer_b(&set).bytes
}

/// The installer as the 7610's lays its files: the setup's own at the set's top level, the product's in its folder
/// (`XW-01/`).
fn installer_in_folder(files: Vec<(String, Vec<u8>)>) -> Vec<u8> {
    let mut set = vec![IsFile::new("setup.dll", 0, b"a setup's own file".to_vec(), true)];
    set.extend(files.into_iter().map(|(n, b)| {
        let small = b.len() < 0x1000;
        IsFile::new(&n, 1, b, small)
    }));
    installer_b(&build(&IsSetSpec::new(&["", "XW-01"], set))).bytes
}

fn unpacked_zip(files: Vec<(String, Vec<u8>)>) -> Vec<u8> {
    let entries: Vec<zip::Entry> = files
        .into_iter()
        .map(|(n, b)| zip::Entry {
            name: format!("Products/XW-01/{n}"),
            data: b,
            method: zip::Method::Stored,
        })
        .collect();
    zip::build(&entries, &[])
}

/// The synthetic package's table (its product, `XW-01`).
fn listing(bytes: Vec<u8>, name: &str) -> Result<Vec<PackageVariant>, Error> {
    listing_of(bytes, name, "XW-01")
}

/// The table of `product`'s package `bytes`, named `name`.
fn listing_of(bytes: Vec<u8>, name: &str, product: &str) -> Result<Vec<PackageVariant>, Error> {
    let s = Session::new(Config::default(), HostServices::default()).unwrap();
    let d = DefaultCtx::default();
    let ctx = d.ctx();
    let root = s.open_source(Memory::source(bytes), name, &ctx).unwrap();
    variants(&s, product_root(&s, root, product, &ctx), product, &ctx)
}

/// Where a package's product's files lie: the folder of its product-type file where its set keeps them in one, as the
/// factory reads a WD2 package (its `files_at`), else the package.
fn product_root(s: &Session, root: NodeId, product: &str, ctx: &OpCtx<'_>) -> NodeId {
    package::product_folder(s, root, product, ctx).unwrap().unwrap_or(root)
}

/// An entry's `(mcu, version, variant, content, letter, id)`.
fn files_of(e: &PackageVariant) -> [Option<&str>; 6] {
    [
        e.mcu.as_deref(),
        e.version.as_deref(),
        e.ppm.as_deref(),
        e.content.as_deref(),
        e.letter.as_deref(),
        e.pack_id.as_deref(),
    ]
}

fn languages(e: &PackageVariant) -> Vec<(&str, u32)> {
    e.languages.iter().map(|l| (l.name.as_str(), l.id)).collect()
}

fn check_listing(v: &[PackageVariant]) {
    let codes: Vec<Option<&str>> = v.iter().map(|e| e.code.as_deref()).collect();
    assert_eq!(
        codes,
        [Some("0600001"), Some("0600003")],
        "two variants, by lowest code"
    );
    let a = &v[0];
    assert_eq!(
        a.codes().collect::<Vec<_>>(),
        ["0600001", "0600002"],
        "the rows that lay one pair"
    );
    assert_eq!(a.group(), Some("Region A"));
    assert_eq!(
        files_of(a),
        [
            Some("XW01PE10001.C1"),
            Some("1.0001.1"),
            Some("XW01PE10001.26"),
            None,
            None,
            Some("26")
        ],
        "the core and its version from the product code, the variant whole, no content and no letter"
    );
    assert_eq!(languages(a), [("01", 1), ("02", 2)]);
    assert_eq!((a.content_files, a.complete), (None, true));
    let b = &v[1];
    assert_eq!(files_of(b)[2..], [Some("XW01PE10001.27"), None, None, Some("27")]);
    assert_eq!(languages(b), [("03", 3), ("157", 157)]);
    let english =
        |e: &PackageVariant| -> Vec<Option<String>> { e.languages.iter().map(|l| l.english.clone()).collect() };
    assert_eq!(english(a), [Some("English".to_owned()), Some("French".to_owned())]);
    assert_eq!(
        english(b),
        [Some("German".to_owned()), None],
        "a number the table lacks keeps its number"
    );
    assert!(b.complete);
}

#[test]
fn a_wd2_package_lists_its_variants_complete_without_content() {
    check_listing(&listing(installer(files(&[])), "package.exe").unwrap());
    check_listing(&listing(unpacked_zip(files(&[])), "unpacked.zip").unwrap());
    // the product's files in a folder of the set, beside the setup's own (the 7610's package)
    check_listing(&listing(installer_in_folder(files(&[])), "package.exe").unwrap());
}

#[test]
fn a_row_whose_variant_the_package_lacks_is_incomplete() {
    let v = listing(
        unpacked_zip(files(&[("0600004", "Region C", "XW01PE10001.28")])),
        "unpacked.zip",
    )
    .unwrap();
    assert_eq!(v.len(), 3);
    let c = &v[2];
    assert_eq!(
        (c.code.as_deref(), c.ppm.as_deref(), c.complete),
        (Some("0600004"), None, false)
    );
    assert!(v[..2].iter().all(|e| e.complete));
}

/// A package of several cores names each by its product codes, once, in the codes' order; a core it lacks is left out.
#[test]
fn a_wd2_package_names_its_cores_by_its_product_codes() {
    let of_core = |core: &str| -> Vec<u8> {
        String::from_utf8(code_ini("Region D", "XW01PE10001.27"))
            .unwrap()
            .replace("XW01PE10001.C1", core)
            .into_bytes()
    };
    let mut f = files(&[]);
    f.extend([
        ("0600000.ini".to_owned(), of_core("XW01PE10002.C2")),
        ("0600008.ini".to_owned(), of_core("XW01PE10003.C1")),
        ("0600009.ini".to_owned(), of_core("XW01PE10002.C2")),
        ("XW01PE10002.C2".to_owned(), syn::core(0x7D03).file),
    ]);
    let s = Session::new(Config::default(), HostServices::default()).unwrap();
    let d = DefaultCtx::default();
    let ctx = d.ctx();
    let root = s
        .open_source(Memory::source(installer_in_folder(f)), "package.exe", &ctx)
        .unwrap();
    assert_eq!(
        package::main_images(&s, product_root(&s, root, "XW-01", &ctx), "XW-01", &ctx).unwrap(),
        ["XW01PE10002.C2", "XW01PE10001.C1"]
    );
    assert!(matches!(
        package::main_images(&s, product_root(&s, root, "XW-02", &ctx), "XW-02", &ctx),
        Err(Error::NotFound)
    ));
}

// ---- the 7610's first package (firmware trials) ---------------------------------------------------------------------

/// The shelf archive and the package in it.
const SHELF: &str = "7610 RH-51.zip";
const PACKAGE: &str = "7610 RH-51/RH-51_dp_EA_v_1_0_MCU4_0421_4-Jun03-115058.exe";
const PACKAGE_SHA256: &str = "5813976604e049d5b474017e74325887fd62cd2337c2db92864fddf5a557a86e";
/// The package's product.
const PRODUCT: &str = "RH-51";
/// Its core and the variant the measured phone runs.
const CORE: &str = "RH51_52PE404214.C1";
const VARIANT: &str = "RH51PE404214.26";

/// The shelf's EA 7.0 package (MCU 7.0642.0), the 7610's last core, and its digest.
const PACKAGE_7: &str = "7610 RH-51/RH-51_dp_EA_v_7_0_MCU7_0642_0.exe";
const PACKAGE_7_SHA256: &str = "c951122ceaafba0f875ccdea8161aeedd95af93245ac7965ece15519250a7324";
/// The shelf's China CH 7.0 package (MCU 7.0642.0), its core of its own, and its digest.
const PACKAGE_CH7: &str = "7610 RH-51/RH-51_dp_CH_v_7_0_MCU7_0642_0.exe";
const PACKAGE_CH7_SHA256: &str = "da144a22a99012fcf52be1c61ce564f31c671a36f08ab65282fcbc5f4eee2401";

/// The package's bytes, checked against its SHA-256; `None`, a loud skip, without the firmware root or the shelf.
fn package_or_skip(test: &str) -> Option<Vec<u8>> {
    package_named(test, PACKAGE, PACKAGE_SHA256)
}

/// Package `name` of the shelf, checked against `sha256`; `None`, a loud skip, without the firmware root or the
/// shelf.
fn package_named(test: &str, name: &str, sha256: &str) -> Option<Vec<u8>> {
    let root = root_or_skip(test, Root::Firmwares, SHELF)?;
    let bytes = ngfxe_testkit::files::zip_member(&root.path(SHELF), name)
        .unwrap_or_else(|e| panic!("{test}: {SHELF}!{name}: {e}"));
    assert_eq!(sha256_hex(&bytes).to_string(), sha256, "{test}: the package {name}");
    Some(bytes)
}

/// A session over the package, its root and the node named `name` in it.
fn member(s: &Session, root: NodeId, name: &str) -> NodeId {
    let d = DefaultCtx::default();
    package::find(s, root, name, &d.ctx()).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn flash_file(s: &Session, n: NodeId) -> FlashFile {
    FlashFile::parse(package::bytes(s, n).unwrap(), &Limits::default()).unwrap()
}

#[test]
#[ignore = "a firmware trial: the 7610's first package from NGFXE_FIRMWARES"]
fn the_7610s_first_pair_laid_matches_both_digests() {
    let test = "wd2::the_7610s_first_pair_laid_matches_both_digests";
    let Some(bytes) = package_or_skip(test) else {
        return;
    };
    let s = Session::new(Config::default(), HostServices::default()).unwrap();
    let d = DefaultCtx::default();
    let root = s.open_source(Memory::source(bytes), "package.exe", &d.ctx()).unwrap();
    let core = flash_file(&s, member(&s, root, CORE));
    let variant = flash_file(&s, member(&s, root, VARIANT));
    let laid = wd2::lay(&core, Some(&variant), &DecryptOpts::default()).unwrap();
    assert!(checksum_closes(&laid.report), "{test}: the core's key proven");
    let flash: &dyn ReadAt = &*laid.flash;
    let got: Vec<(u8, u32, u32, String, bool)> = check(flash)
        .unwrap()
        .into_iter()
        .map(|c| {
            (
                c.digest.entry,
                c.digest.first,
                c.digest.last,
                ngfxe_bytes::hex::Hex(&c.digest.md5).to_string(),
                matches!(c.reading, Reading::Matches(_)),
            )
        })
        .collect();
    assert_eq!(
        got,
        [
            (
                0,
                0x51C0_0000,
                0x51E0_CFFF,
                String::from("120c5992aaf7388266a9c8220d21fed8"),
                true
            ),
            (
                1,
                0x5000_9000,
                0x518F_2FFF,
                String::from("9a5a9a14eadd95fe41a7c02983d0ed82"),
                true
            ),
        ],
        "{test}"
    );
    assert_eq!(
        laid.extension_at,
        Some(0x02C0_0000),
        "{test}: the early builds' variants lie at 0x02C00000"
    );
    say(&format!("{test}: PASS ({} bytes of flash laid)", flash.len()));
}

#[test]
#[ignore = "a firmware trial: the 7610's first package from NGFXE_FIRMWARES"]
fn the_7610s_first_package_pairs_26_with_its_core() {
    let test = "wd2::the_7610s_first_package_pairs_26_with_its_core";
    let Some(bytes) = package_or_skip(test) else {
        return;
    };
    let v = listing_of(bytes, "package.exe", PRODUCT).unwrap();
    let e = v
        .iter()
        .find(|e| e.ppm.as_deref().is_some_and(|p| p.eq_ignore_ascii_case(VARIANT)))
        .unwrap_or_else(|| panic!("{test}: no entry lays {VARIANT}"));
    assert_eq!(e.mcu.as_deref(), Some(CORE), "{test}");
    assert_eq!(e.version.as_deref(), Some("4.0421.4"), "{test}");
    assert!(
        !e.rows.is_empty() && e.code.is_some(),
        "{test}: under its product codes"
    );
    assert!(e.complete, "{test}: complete without content");
    assert_eq!((e.letter.as_deref(), e.content.as_deref()), (None, None), "{test}");
    assert!(e.pack_id.is_some() && !e.languages.is_empty(), "{test}: {e:?}");
    say(&format!(
        "{test}: PASS: {} entries; .26 under {:?}, id {:?}, {} languages",
        v.len(),
        e.codes().collect::<Vec<_>>(),
        e.pack_id,
        e.languages.len()
    ));
}

#[test]
#[ignore = "a firmware trial: the 7610's first package from NGFXE_FIRMWARES"]
fn the_7610s_core_lists_die_1_and_its_variant_reads_as_an_extension_rom() {
    let test = "wd2::the_7610s_core_lists_die_1_and_its_variant_reads_as_an_extension_rom";
    let Some(bytes) = package_or_skip(test) else {
        return;
    };
    let s = Session::new(Config::default(), HostServices::default()).unwrap();
    let d = DefaultCtx::default();
    let ctx = d.ctx();
    let root = s.open_source(Memory::source(bytes), "package.exe", &ctx).unwrap();
    let flash = |name: &str| {
        let n = member(&s, root, name);
        let path = format!("{}!/@flash:cpu", s.path_of(n).unwrap().as_str());
        let cpu = s.resolve(&path, &ctx).unwrap();
        let format = s
            .interpretation(cpu, &ctx)
            .unwrap()
            .map(|c| c.format.as_str().to_owned());
        (cpu, format)
    };
    let (cpu, format) = flash(CORE);
    assert_eq!(format.as_deref(), Some("symbian.rom.eka1"), "{test}");
    // the version file lies in die 1 (virtual 0x51000000 on, flash 0x02000000 on)
    let sw = format!("{}!/System/Versions/sw.txt", s.path_of(cpu).unwrap().as_str());
    let sw = package::bytes(&s, s.resolve(&sw, &ctx).unwrap()).unwrap();
    let units: Vec<u16> = sw.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    let text = String::from_utf16_lossy(&units);
    assert!(text.contains("4.0421.4"), "{test}: sw.txt read from die 1: {text:?}");
    let (_, format) = flash(VARIANT);
    assert_eq!(
        format.as_deref(),
        Some("symbian.ext-rom.eka1"),
        "{test}: not read as a core"
    );
    let facts = wd2::variant_facts(&flash_file(&s, member(&s, root, VARIANT)))
        .unwrap()
        .unwrap();
    say(&format!(
        "{test}: PASS: .26 states id {:?}, languages {:?}",
        facts.id, facts.languages
    ));
}

/// The ISA boundary of a package's core laid with a variant: `pair` names them, else the package's first complete entry
/// (its core and its variant, as the listing pairs them).
fn boundary_of(bytes: Vec<u8>, pair: Option<(&str, &str)>, test: &str) -> (String, String, wd2::IsaBoundary) {
    let s = Session::new(Config::default(), HostServices::default()).unwrap();
    let d = DefaultCtx::default();
    let root = s.open_source(Memory::source(bytes), "package.exe", &d.ctx()).unwrap();
    let (core_name, variant_name) = match pair {
        Some((c, v)) => (c.to_owned(), v.to_owned()),
        None => {
            let v = variants(&s, product_root(&s, root, PRODUCT, &d.ctx()), PRODUCT, &d.ctx()).unwrap();
            let e = v
                .iter()
                .find(|e| e.complete && e.mcu.is_some() && e.ppm.is_some())
                .unwrap_or_else(|| panic!("{test}: no complete entry"));
            (e.mcu.clone().unwrap(), e.ppm.clone().unwrap())
        }
    };
    let core = flash_file(&s, member(&s, root, &core_name));
    let variant = flash_file(&s, member(&s, root, &variant_name));
    let laid = wd2::lay(&core, Some(&variant), &DecryptOpts::default()).unwrap();
    let flash: &dyn ReadAt = &*laid.flash;
    let b = wd2::isa_boundary(flash)
        .unwrap()
        .unwrap_or_else(|why| panic!("{test}: {core_name} with {variant_name}: {why}"));
    (core_name, variant_name, b)
}

/// The ISA boundary resolved by the image's own tables on two of the 7610's builds: the first package's (4.0421.4, its
/// `.26` variant) and the last core's (EA 7.0, 7.0642.0, the core it shares with the 6670's boards, its first complete
/// entry's variant `.02`), each its own addresses, every step of the resolution passing \[C:run\]. The cellular
/// software's link table lies at the same flash address in both.
#[test]
#[ignore = "a firmware trial: two of the 7610's packages from NGFXE_FIRMWARES"]
fn the_7610s_isa_boundary_is_its_tables_on_two_builds() {
    let test = "wd2::the_7610s_isa_boundary_is_its_tables_on_two_builds";
    let Some(first) = package_or_skip(test) else {
        return;
    };
    let (core, variant, b) = boundary_of(first, Some((CORE, VARIANT)), test);
    say(&format!("{test}: {core} with {variant}: {b:x?}"));
    assert_eq!(
        b,
        wd2::IsaBoundary {
            down: 0x5289_8FDC,
            up: 0x5042_6E74,
            driver: 0x5042_6CB0,
            module: 0x5042_A5E0,
            link_table: 0x8_1808,
        },
        "{test}: 4.0421.4"
    );
    let Some(last) = package_named(test, PACKAGE_7, PACKAGE_7_SHA256) else {
        return;
    };
    let (core, variant, b) = boundary_of(last, None, test);
    say(&format!("{test}: {core} with {variant}: {b:x?}"));
    assert_eq!(
        (core.as_str(), b),
        (
            "RH51_52_67_68PE706420.C1",
            wd2::IsaBoundary {
                down: 0x5289_8F10,
                up: 0x5042_9EC4,
                driver: 0x5042_9D00,
                module: 0x5042_D620,
                link_table: 0x8_1808,
            }
        ),
        "{test}: 7.0642.0"
    );
    say(&format!("{test}: PASS"));
}

/// The DSP program a package's core carries (its first complete entry's pair laid, or `pair`), read by the core's own
/// reset handler: the core's name and the reading.
fn dsp_of(bytes: Vec<u8>, pair: Option<(&str, &str)>, test: &str) -> (String, wd2_dsp::Wd2Dsp) {
    let s = Session::new(Config::default(), HostServices::default()).unwrap();
    let d = DefaultCtx::default();
    let root = s.open_source(Memory::source(bytes), "package.exe", &d.ctx()).unwrap();
    let (core_name, variant_name) = match pair {
        Some((c, v)) => (c.to_owned(), v.to_owned()),
        None => {
            let v = variants(&s, product_root(&s, root, PRODUCT, &d.ctx()), PRODUCT, &d.ctx()).unwrap();
            let e = v
                .iter()
                .find(|e| e.complete && e.mcu.is_some() && e.ppm.is_some())
                .unwrap_or_else(|| panic!("{test}: no complete entry"));
            (e.mcu.clone().unwrap(), e.ppm.clone().unwrap())
        }
    };
    let core = flash_file(&s, member(&s, root, &core_name));
    let variant = flash_file(&s, member(&s, root, &variant_name));
    let laid = wd2::lay(&core, Some(&variant), &DecryptOpts::default()).unwrap();
    let mut head = vec![0u8; 0x8_0000];
    let n = laid.flash.read_at(0, &mut head).unwrap();
    head.truncate(n);
    let w = wd2_dsp::read(&head).unwrap_or_else(|e| panic!("{test}: {core_name}: {e}"));
    (core_name, w)
}

/// A reading's numbers: the boot block (flash, bytes, link), the copy table's records and bytes, the C runtime's
/// records and words, `IVPD`/`IVPH`, `main`, the program's end and its unclaimed spans.
#[derive(Debug, PartialEq, Eq)]
struct Numbers {
    block: (u32, u32, u32),
    copies: (usize, u64),
    cinit: (usize, u64),
    ivp: (Option<u16>, Option<u16>),
    main: Option<u32>,
    end: u32,
    unclaimed: Vec<(u32, u32)>,
}

fn numbers(w: &wd2_dsp::Wd2Dsp) -> Numbers {
    let b = &w.boot;
    let cinit = b.cinit.as_ref().map_or((0, 0), |c| {
        (c.records.len(), c.records.iter().map(|r| u64::from(r.words)).sum())
    });
    let unclaimed = w
        .census
        .iter()
        .filter(|c| c.0 == Claim::Unclaimed)
        .map(|c| (c.1, c.2))
        .collect();
    Numbers {
        block: w.block,
        copies: (b.sections.len(), b.copied_bytes()),
        cinit,
        ivp: (b.ivpd, b.ivph),
        main: b.main,
        end: w.end,
        unclaimed,
    }
}

/// The DSP program each of three 7610 cores carries, read by its own reset handler through the DSP's window \[C:run\]:
/// the head (the vector table's 254 bytes, the boot block linked at `0x820100`, where the copy table's fourth record
/// continues it), eight copy records from the flash window, the C runtime's records, the vectors moved to `0x800100`,
/// `main` at `0x82028C`, and every program byte claimed but a span of some 27 KB that no table, record or data-page
/// load reaches, six bytes past the fill tables and two between two records. On 4.0421.4 the
/// program's end, the last byte a claim covers, is the catalogue's for the build (`0xA000` + 454,624 bytes); the last
/// core and the China core carry one program.
#[test]
#[ignore = "a firmware trial: three of the 7610's packages from NGFXE_FIRMWARES"]
fn the_7610s_dsp_program_is_read_by_its_own_handler_on_three_builds() {
    let test = "wd2::the_7610s_dsp_program_is_read_by_its_own_handler_on_three_builds";
    let Some(first) = package_or_skip(test) else {
        return;
    };
    let (core, w) = dsp_of(first, Some((CORE, VARIANT)), test);
    say(&format!("{test}: {core}: {:x?}", numbers(&w)));
    assert_eq!(
        numbers(&w),
        Numbers {
            block: (0xA104, 19_208, 0x82_0100),
            copies: (8, 383_893),
            cinit: (287, 3_300),
            ivp: (Some(0x8001), Some(0x8001)),
            main: Some(0x82_028C),
            end: 0x7_8FE0,
            unclaimed: vec![(0x1_101C, 27_360), (0x1_7BBC, 6), (0x5_50D6, 2)],
        },
        "{test}: 4.0421.4"
    );
    let classes = |w: &wd2_dsp::Wd2Dsp| {
        let n = |c| w.vectors.iter().filter(|v| v.class == c).count();
        use ngfxe_fw_mcu::dsp::VectorClass::{Live, Reset, Stub};
        (n(Reset), n(Live), n(Stub))
    };
    assert_eq!(classes(&w), (1, 13, 18), "{test}: 4.0421.4's vectors");
    for (name, sha, want_core) in [
        (PACKAGE_7, PACKAGE_7_SHA256, "RH51_52_67_68PE706420.C1"),
        (PACKAGE_CH7, PACKAGE_CH7_SHA256, "RH51_67PE706420.C2"),
    ] {
        let Some(bytes) = package_named(test, name, sha) else {
            return;
        };
        let (core, w) = dsp_of(bytes, None, test);
        say(&format!("{test}: {core}: {:x?}", numbers(&w)));
        assert_eq!(
            (core.as_str(), numbers(&w)),
            (
                want_core,
                Numbers {
                    block: (0xA104, 19_212, 0x82_0100),
                    copies: (8, 384_890),
                    cinit: (289, 3_307),
                    ivp: (Some(0x8001), Some(0x8001)),
                    main: Some(0x82_028C),
                    end: 0x7_9134,
                    unclaimed: vec![(0x1_1026, 27_362), (0x1_7BC8, 6), (0x5_50D6, 2)],
                }
            ),
            "{test}: {name}"
        );
        assert_eq!(classes(&w), (1, 13, 18), "{test}: {name}'s vectors");
    }
    say(&format!("{test}: PASS"));
}

/// A WD2 package that holds no product-type file, its product codes' files at the installation set's top beside its
/// core and variants (as the 7610's EA 5.03 \[C:fw\]): it has no table read the usual way; read by the WD2 rules
/// (`package::WithoutTypeFile::Wd2Rules`) it has the table of the same package with its product-type file.
#[test]
fn a_wd2_package_without_its_type_file_reads_by_the_wd2_rules() {
    let with: Vec<(String, Vec<u8>)> = files(&[]);
    let without: Vec<(String, Vec<u8>)> = with.iter().filter(|(n, _)| n != "XW_01.ini").cloned().collect();
    let s = Session::new(Config::default(), HostServices::default()).unwrap();
    let d = DefaultCtx::default();
    let ctx = d.ctx();
    let open = |bytes: Vec<u8>, name: &str| s.open_source(Memory::source(bytes), name, &ctx).unwrap();
    let (a, b) = (
        open(installer(with), "with.exe"),
        open(installer(without.clone()), "without.exe"),
    );
    let read = |root, rules| package::variants_or(&s, root, "XW-01", rules, &ctx);
    let expected = read(a, package::WithoutTypeFile::Nothing).unwrap();
    assert_eq!(expected.len(), 2, "the package with its type file: two entries");
    assert_eq!(
        read(b, package::WithoutTypeFile::Nothing),
        Err(Error::NotFound),
        "no table the usual way"
    );
    assert_eq!(
        read(b, package::WithoutTypeFile::Wd2Rules).unwrap(),
        expected,
        "the same table by the WD2 rules"
    );
    assert_eq!(
        package::main_images_or(&s, b, "XW-01", package::WithoutTypeFile::Wd2Rules, &ctx).unwrap(),
        ["XW01PE10001.C1"],
        "its main image, the one its codes lay"
    );
    let set = package::flash_set_or(
        &s,
        b,
        "XW-01",
        Some("0600003"),
        package::WithoutTypeFile::Wd2Rules,
        &ctx,
    )
    .unwrap();
    assert_eq!(
        (set.mcu.as_deref(), set.ppm.as_deref(), set.group.as_deref()),
        (Some("XW01PE10001.C1"), Some("XW01PE10001.27"), Some("Region B")),
        "a code's flash set by the rules"
    );
    // a folder of the files is found by the product its codes name, and read there
    let c = open(installer_in_folder(without), "folder.exe");
    assert_eq!(
        read(c, package::WithoutTypeFile::Wd2Rules),
        Err(Error::NotFound),
        "no codes at the set's top"
    );
    let folder = |rules| package::product_folder_or(&s, c, "XW-01", rules, &ctx).unwrap();
    assert_eq!(
        folder(package::WithoutTypeFile::Nothing),
        None,
        "no type file to find it by"
    );
    let folder = folder(package::WithoutTypeFile::Wd2Rules).expect("the codes' folder");
    assert_eq!(
        read(folder, package::WithoutTypeFile::Wd2Rules).unwrap(),
        expected,
        "the same table in its folder"
    );
}

/// A version in two packages: one with the core, the type file and one variant, the other with the other variant and its
/// product codes alone, in a folder of its set (the 6600's EUR 5.0 and EUR 5.06 \[C:fw\]). By itself the second has no
/// table; beside the first it lists its own variant, complete, the entry a single package of them all has. A code of the
/// second whose variant the first holds is no entry of the second's.
#[test]
fn a_package_of_variants_alone_lists_them_beside_the_one_with_the_core() {
    let all = files(&[("0600005", "Region D", "XW01PE10001.27")]);
    let of = |names: &[&str]| -> Vec<(String, Vec<u8>)> {
        let of: Vec<_> = all
            .iter()
            .filter(|(n, _)| names.contains(&n.as_str()))
            .cloned()
            .collect();
        assert_eq!(of.len(), names.len(), "{names:?}");
        of
    };
    let major = of(&["XW_01.ini", "0600003.ini", "XW01PE10001.C1", "XW01PE10001.27"]);
    let minor = of(&["0600001.ini", "0600002.ini", "0600005.ini", "XW01PE10001.26"]);
    let s = Session::new(Config::default(), HostServices::default()).unwrap();
    let d = DefaultCtx::default();
    let ctx = d.ctx();
    let open = |bytes: Vec<u8>, name: &str| s.open_source(Memory::source(bytes), name, &ctx).unwrap();
    let whole = variants(&s, open(installer(files(&[])), "whole.exe"), "XW-01", &ctx).unwrap();
    let major = open(installer_in_folder(major), "major.exe");
    let core = product_root(&s, major, "XW-01", &ctx);
    let minor = open(installer_in_folder(minor), "minor.exe");
    assert_eq!(
        variants(&s, product_root(&s, minor, "XW-01", &ctx), "XW-01", &ctx),
        Err(Error::NotFound),
        "no table by itself"
    );
    let beside = package::variants_beside(&s, minor, "XW01PE10001.26", core, "XW-01", &ctx).unwrap();
    assert_eq!(beside, whole[..1], "its own variant, as the whole package lists it");
    let own = variants(&s, core, "XW-01", &ctx).unwrap();
    assert_eq!(own, whole[1..], "the first package's own table, with the other variant");
    // the package with the core must state the product's type file
    assert_eq!(
        package::variants_beside(&s, minor, "XW01PE10001.26", minor, "XW-01", &ctx),
        Err(Error::NotFound),
        "no type file beside it"
    );
}

// ---- a 7610's ROM dump against its build (a developer's check) -----------------------------------------------------

/// The variable naming a ROM dump of a 7610 to check: the core ROM as a running phone reads it, `iRomSize` bytes.
const DUMP_VAR: &str = "NGFXE_WD2_ROM_DUMP";

/// The core file and the variant file of `bytes` (a package) whose boot blocks the dump's is: the core whose digest
/// entry 1 is the dump's, the variant whose boot block the dump's is but for the FAID area. Every file of the
/// package's installation set is looked at, in its folders too (a minor package holds variants alone, no type file).
fn pair_of(bytes: Vec<u8>, dump: &[u8], test: &str) -> (Option<Named>, Option<Named>) {
    let s = Session::new(Config::default(), HostServices::default()).unwrap();
    let d = DefaultCtx::default();
    let ctx = d.ctx();
    let root = s.open_source(Memory::source(bytes), "package.exe", &ctx).unwrap();
    let mut folders = vec![package::find(&s, root, "@is", &ctx).unwrap()];
    let mut files = Vec::new();
    while let Some(folder) = folders.pop() {
        for k in s.children(folder, &ctx).unwrap().iter() {
            if s.node(*k).unwrap().source.is_some() {
                files.push(*k);
            } else {
                folders.push(*k);
            }
        }
    }
    let head = |f: &FlashFile| {
        let (base, cpu) = f.flash_cpu().ok()?;
        let mut b = vec![0u8; BOOT_BLOCK];
        (base == 0 && cpu.read_exact_at(0, &mut b).is_ok()).then_some(b)
    };
    let core_entry = |b: &[u8]| check_entry(b, 1);
    let (mut core, mut variant) = (None, None);
    for k in &files {
        let Ok(b) = package::bytes(&s, *k) else {
            continue;
        };
        if !wd2::is_flash_file(&b) {
            continue;
        }
        let name = package::last_segment(s.path_of(*k).unwrap().as_str()).to_owned();
        let f = FlashFile::parse(b, &Limits::default()).unwrap_or_else(|e| panic!("{test}: {name}: {e}"));
        let Some(h) = head(&f) else {
            continue;
        };
        let is_variant = wd2::extension(&f).unwrap().is_some();
        if is_variant {
            let same = |r: std::ops::Range<usize>| h.get(r.clone()) == dump.get(r);
            if same(0..0x12C) && same(0x164..BOOT_BLOCK) {
                variant = Some((name, f));
            }
        } else if core_entry(&h).is_some() && core_entry(&h) == core_entry(dump) {
            core = Some((name, f));
        }
    }
    (core, variant)
}

/// A flash file and its name in its package.
type Named = (String, FlashFile);

/// A boot block's bytes the pair is told by: through Nokia's digest table.
const BOOT_BLOCK: usize = 0x8F30;

/// Digest entry `entry` of a boot block: its range and MD5.
fn check_entry(boot: &[u8], entry: u8) -> Option<(u32, u32, [u8; 16])> {
    ngfxe_fw_mcu::wd2::digests(boot)?
        .into_iter()
        .find(|d| d.entry == entry)
        .map(|d| (d.first, d.last, d.md5))
}

#[test]
#[ignore = "a developer's check: a 7610's ROM dump named by NGFXE_WD2_ROM_DUMP, its build from NGFXE_FIRMWARES"]
fn a_7610_dump_is_its_build_laid_but_for_the_phone_s_own_runs() {
    let test = "wd2::a_7610_dump_is_its_build_laid_but_for_the_phone_s_own_runs";
    let Some(path) = ngfxe_testkit::corpus::process_env(DUMP_VAR) else {
        skip(test, &format!("{DUMP_VAR} is not set"));
        return;
    };
    let dump = ngfxe_testkit::files::read(std::path::Path::new(&path)).unwrap_or_else(|e| panic!("{test}: {e}"));
    assert!(
        wd2::is_dump(&dump, dump.len() as u64),
        "{test}: {DUMP_VAR} names no WD2 ROM dump (a core ROM's virtual space, iRomSize bytes)"
    );
    // its tree whole, read as the ROM it holds
    let s = Session::new(Config::default(), HostServices::default()).unwrap();
    let d = DefaultCtx::default();
    let n = s
        .open_source(Memory::source(dump.clone()), "dump.rom", &d.ctx())
        .unwrap();
    assert_eq!(
        s.outcome(n, &d.ctx()).unwrap(),
        ngfxe_fw_core::Outcome::Supported,
        "{test}"
    );
    let sw = ngfxe_fmt_symbian::summarise(&dump)
        .and_then(|s| s.versions.into_iter().find(|(f, _)| f.eq_ignore_ascii_case("sw.txt")))
        .map(|(_, text)| text)
        .unwrap_or_else(|| panic!("{test}: the dump's tree holds no sw.txt"));
    // its build's packages on the shelf: "V 6.0522.0" in MCU6_0522_0's, the largest first (a core's package is)
    let version: String = sw
        .lines()
        .next()
        .and_then(|l| l.strip_prefix("V "))
        .unwrap_or_else(|| panic!("{test}: sw.txt names no version"))
        .trim_end_matches(|c: char| c.is_ascii_alphabetic())
        .replace('.', "_");
    let mcu = format!("_MCU{version}");
    let Some(root) = root_or_skip(test, Root::Firmwares, SHELF) else {
        return;
    };
    let shelf = root.path(SHELF);
    let mut packages: Vec<(String, u64)> = ngfxe_testkit::files::zip_listing(&shelf)
        .unwrap()
        .into_iter()
        .filter(|(name, _, _)| name.contains(&mcu) && name.to_ascii_lowercase().ends_with(".exe"))
        .map(|(name, size, _)| (name, size))
        .collect();
    packages.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let (mut core, mut variant) = (None, None);
    for (name, _) in &packages {
        let bytes = ngfxe_testkit::files::zip_member(&shelf, name).unwrap();
        let (c, v) = pair_of(bytes, &dump, test);
        core = core.or(c);
        variant = variant.or(v);
        if core.is_some() && variant.is_some() {
            break;
        }
    }
    let (Some((core_name, core)), Some((variant_name, variant))) = (core, variant) else {
        let n = packages.len();
        skip(
            test,
            &format!("no core and variant of {SHELF}'s {n} packages with {mcu} lay this dump"),
        );
        return;
    };
    let laid = wd2::lay(&core, Some(&variant), &DecryptOpts::default()).unwrap();
    assert!(checksum_closes(&laid.report), "{test}: the core's key proven");
    let got = wd2::dump::compare(&laid, &Memory::new(dump.clone()), wd2::dump::ALIAS).unwrap();
    say(&format!(
        "{test}: {core_name} with {variant_name}: {} bytes, {} the same",
        got.len, got.same
    ));
    for r in &got.runs {
        say(&format!(
            "{test}:   {}: {:#010x}..{:#010x} (flash {:#x}..{:#x}, {} bytes)",
            r.kind,
            r.virt.start,
            r.virt.end,
            r.flash.start,
            r.flash.end,
            r.len()
        ));
    }
    assert!(got.explained(), "{test}: every byte the build's or the phone's own");
    assert!(
        got.bytes(wd2::dump::Kind::Alias) > 0,
        "{test}: the window's span as the phone reads it"
    );
    say(&format!("{test}: PASS"));
}
