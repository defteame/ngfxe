// SPDX-License-Identifier: MPL-2.0

use std::collections::BTreeMap;

use ngfxe_fw_kb::census::Slot;

use super::{Library, SiliconSet, date_key, is_model, products_tsv, rollup, version_key};
use crate::jsonl::to_line;
use crate::record::{
    Bb5Device, Bb5Facts, CareFacts, ContainerFacts, Depth, Dsp, DspProgram, IMAGE_SCHEMA, Identity, ImageKind,
    ImageRecord, ImageRef, Locator, Names, PackageManifest, PackageOutcome, PackageRecord, PlainFacts, Platform,
    RegionTable, Silicon, Software,
};

fn digest(c: char) -> String {
    std::iter::repeat_n(c, 64).collect()
}

/// An MCU image: container key `key`, plaintext `plain`, version, date, designators, its DSP program `code`.
fn mcu(key: char, plain: char, version: &str, date: &str, designators: &[&str], code: char) -> ImageRecord {
    let mut r = ImageRecord::new(
        digest(key),
        9_000_000,
        format!("img-{key}"),
        ImageKind::Mcu,
        Platform::Tiku,
    );
    r.container = Some(ContainerFacts {
        format: "phoenix.a2".to_owned(),
        role: "McuTiku".to_owned(),
        asic_ids: vec!["1052".to_owned()],
        ..ContainerFacts::default()
    });
    r.plain = Some(PlainFacts {
        base: 0,
        len: 9_000_000,
        sha256: digest(plain),
    });
    r.identity = Some(Identity {
        source: "identity-block".to_owned(),
        version: version.to_owned(),
        date: date.to_owned(),
        product: designators[0].to_owned(),
        designators: designators.iter().map(|d| (*d).to_owned()).collect(),
        models: designators
            .iter()
            .map(|d| ["Nokia 9990".to_owned(), (*d).to_owned()])
            .collect(),
    });
    r.silicon = Some(Silicon {
        regions: Some(RegionTable {
            at: 0x1000,
            init: vec![],
            empty: (0..12u32).map(|k| 0x0C20_0000 + k * 0x1_0000).collect(),
        }),
        ..Silicon::default()
    });
    r.dsp = Some(Dsp {
        interfaces: vec!["MADI".to_owned(), "MDI".to_owned()],
        programs: vec![DspProgram {
            slot: Slot::Adsp,
            at: 0x80_0000,
            len: 640_000,
            code_id: digest(code),
            rule: "tiku-heads".to_owned(),
            vec: None,
            walk: None,
        }],
    });
    r.names = Some(Names {
        selftests: vec!["ST_NAND_FLASH_ID_TEST".to_owned()],
        ..Names::default()
    });
    r
}

fn package(key: char, member: &str, types: &[&str], images: &[&ImageRecord]) -> PackageRecord {
    let locator = Locator {
        archive: "a.zip".to_owned(),
        member: member.to_owned(),
        size: 1,
        root: String::new(),
    };
    let mut p = PackageRecord::new(digest(key), locator, PackageOutcome::Ok);
    p.format = Some("installer.pe".to_owned());
    p.files = 10;
    p.manifest = (!types.is_empty()).then(|| PackageManifest {
        product_types: types.iter().map(|t| (*t).to_owned()).collect(),
        product_codes: 15,
        ..PackageManifest::default()
    });
    p.images = images
        .iter()
        .map(|i| ImageRef {
            key: i.key.clone(),
            name: i.name.clone(),
            kind: i.kind,
            size: i.size,
        })
        .collect();
    p
}

fn library() -> Library {
    // 05.35 released twice (containers a and b, one plaintext); 05.50 once; the 6230b's package carries 05.35
    let a = mcu('a', '1', "05.35", "10-02-05", &["RH-900", "RH-901"], 'd');
    let b = mcu('b', '1', "05.35", "10-02-05", &["RH-900", "RH-901"], 'd');
    let c = mcu('c', '2', "05.50", "11-07-05", &["RH-900", "RH-901"], 'e');
    let packages = [
        package('p', "dp159.exe", &["RH-900"], &[&a]),
        package('q', "dp165.exe", &["RH-900"], &[&b]),
        package('r', "dp172.exe", &["RH-900"], &[&c]),
        package('s', "dp136.exe", &["RH-901"], &[&a]),
        package('t', "readme.zip", &[], &[]),
    ];
    let images: String = [&a, &b, &c].iter().map(|r| to_line(*r).unwrap() + "\n").collect();
    let packages: String = packages.iter().map(|r| to_line(r).unwrap() + "\n").collect();
    Library::read(&images, &packages).unwrap()
}

#[test]
fn builds_are_distinct_plaintexts_and_a_shared_build_counts_under_each_product() {
    let r = rollup(&library());
    assert_eq!(r.builds.len(), 2, "two containers of one plaintext are one build");
    assert_eq!(r.programs.len(), 2);
    assert_eq!(r.silicon.len(), 1);
    assert_eq!(r.unattributed.get("ok"), Some(&1));
    let rh900 = r.products.iter().find(|p| p.designator == "RH-900").unwrap();
    let rh901 = r.products.iter().find(|p| p.designator == "RH-901").unwrap();
    assert_eq!(
        (rh900.packages["ok"], rh900.builds.len(), rh900.versions.clone()),
        (3, 2, vec!["05.35".to_owned(), "05.50".to_owned()])
    );
    assert_eq!(rh900.image_kinds["mcu"], 3);
    assert_eq!(rh900.programs["adsp"].len(), 2);
    // the 6230b's one package carries 05.35; its image names RH-28, and so does 05.50's
    assert_eq!(
        (rh901.packages["ok"], rh901.builds.len(), rh901.product_codes),
        (1, 2, 15)
    );
    assert_eq!(rh900.models, ["Nokia 9990"]);
    assert_eq!(rh900.selftest_counts, Some((1, 1)));
    assert_eq!(rh900.dsp_interfaces, ["MADI", "MDI"]);
}

#[test]
fn a_package_that_names_nothing_is_counted_under_its_shelf() {
    // a language pack on the 6230's shelf, a failed file there, a variant update that names its product, and a
    // package on a shelf no product names
    let ppm = ImageRecord::new(digest('1'), 5, "rh900.ppm".to_owned(), ImageKind::Ppm, Platform::Tiku);
    let mut variant = ImageRecord::new(digest('2'), 5, "v.V01".to_owned(), ImageKind::Variant, Platform::Wd2);
    variant.identity = Some(Identity {
        source: "sw.txt".to_owned(),
        version: "5.0504.2".to_owned(),
        date: "04-02-05".to_owned(),
        product: "RM-990".to_owned(),
        designators: vec!["RM-990".to_owned()],
        models: Vec::new(),
    });
    let on = |mut p: PackageRecord, archive: &str, member: &str, outcome: PackageOutcome| {
        p.locator.archive = archive.to_owned();
        p.locator.member = member.to_owned();
        p.outcome = outcome;
        p
    };
    let packages = [
        on(
            package('p', "", &[], &[&ppm]),
            "non-Symbian/9990 RH-900.zip",
            "lang.exe",
            PackageOutcome::Ok,
        ),
        on(
            package('q', "", &[], &[]),
            "non-Symbian/9990 RH-900.zip",
            "notes.rar",
            PackageOutcome::Failed,
        ),
        on(
            package('r', "", &[], &[&variant]),
            "9990 RH-900.zip",
            "update.exe",
            PackageOutcome::Ok,
        ),
        on(
            package('s', "", &[], &[&ppm]),
            "9992.zip",
            "x.exe",
            PackageOutcome::Locked,
        ),
        // a loose file: its own name is not a shelf, its folder is
        on(
            package('t', "", &[], &[&ppm]),
            "9993 RH-902/RH900_lang.exe",
            "",
            PackageOutcome::Ok,
        ),
    ];
    let images: String = [&ppm, &variant].iter().map(|r| to_line(*r).unwrap() + "\n").collect();
    let packages: String = packages.iter().map(|r| to_line(r).unwrap() + "\n").collect();
    let r = rollup(&Library::read(&images, &packages).unwrap());
    let row = |d: &str| r.products.iter().find(|p| p.designator == d).unwrap();
    assert_eq!(
        row("RH-900").shelf_packages,
        BTreeMap::from([("ok".to_owned(), 1), ("failed".to_owned(), 1)])
    );
    assert!(row("RH-900").packages.is_empty(), "nothing in them names the product");
    // the variant's own identity is evidence of the firmware: the package is the 3230's, whatever its shelf
    assert_eq!(row("RM-990").packages["ok"], 1);
    assert!(row("RM-990").shelf_packages.is_empty());
    assert_eq!(row("RH-902").shelf_packages["ok"], 1);
    assert_eq!(r.unattributed, BTreeMap::from([("locked".to_owned(), 1)]));
    // how each package was placed, in the records' order
    assert_eq!(
        r.packages.iter().map(|a| a.basis).collect::<Vec<_>>(),
        ["shelf", "shelf", "identities", "", "shelf"]
    );
    let tsv = products_tsv(&r);
    let line = tsv.lines().find(|l| l.starts_with("RH-900\t")).unwrap();
    assert!(line.contains("\tfailed:1 ok:1 [D]\t"), "{line}");
}

#[test]
fn a_core_takes_the_version_its_packages_variants_state() {
    let core = |key: char| {
        let mut r = ImageRecord::new(
            digest(key),
            25_000_000,
            format!("core-{key}"),
            ImageKind::Core,
            Platform::Wd2,
        );
        r.plain = Some(PlainFacts {
            base: 0,
            len: 2_700_000,
            sha256: digest(key.to_ascii_uppercase()),
        });
        r
    };
    let variant = |key: char, version: &str, designator: &str| {
        let mut r = ImageRecord::new(
            digest(key),
            3_000_000,
            format!("var-{key}"),
            ImageKind::Variant,
            Platform::Wd2,
        );
        r.identity = Some(Identity {
            source: "sw.txt".to_owned(),
            version: version.to_owned(),
            date: "10-11-06".to_owned(),
            product: designator.to_owned(),
            designators: vec![designator.to_owned()],
            models: Vec::new(),
        });
        r
    };
    let (mut old, mut new) = (core('a'), core('b'));
    // each core holds an identity block of its own in its first 4 MiB, with a label that is not the phone's
    for c in [&mut old, &mut new] {
        c.software = Some(Software {
            core_block: Some(Identity {
                source: "identity-block".to_owned(),
                version: "RD22.3".to_owned(),
                date: "24-02-04".to_owned(),
                product: "RH-904".to_owned(),
                designators: vec!["RH-904".to_owned()],
                models: Vec::new(),
            }),
            ..Software::default()
        });
    }
    let (v1, v2, v3) = (
        variant('1', "6.0522.0", "RH-904"),
        variant('2', "7.0642.0", "RH-904"),
        variant('3', "7.0642.0", "RH-905"),
    );
    let packages = [
        // the old core alone with its variant; the new core alone with its own; a package carrying both
        package('p', "ea6.exe", &["RH-904"], &[&old, &v1]),
        package('q', "ea7.exe", &["RH-904"], &[&new, &v2]),
        package('r', "us7.exe", &["RH-905"], &[&new, &v3]),
        package('s', "ea7-01.exe", &["RH-904"], &[&old, &new, &v2]),
    ];
    let images: String = [&old, &new, &v1, &v2, &v3]
        .iter()
        .map(|r| to_line(*r).unwrap() + "\n")
        .collect();
    let packages: String = packages.iter().map(|r| to_line(r).unwrap() + "\n").collect();
    let r = rollup(&Library::read(&images, &packages).unwrap());
    assert_eq!(r.builds.len(), 2, "variants are not builds");
    let by_version = |v: &str| r.builds.iter().find(|b| b.version == v).unwrap();
    assert!(by_version("6.0522.0").version_from_variants);
    assert_eq!(by_version("6.0522.0").designators, ["RH-904"]);
    assert_eq!(by_version("7.0642.0").designators, ["RH-904", "RH-905"]);
    let tsv = products_tsv(&r);
    let row = tsv.lines().find(|l| l.starts_with("RH-905\t")).unwrap();
    assert!(row.contains("7.0642.0 [D]"), "{row}");
    // the block's label is its own column, never the build's version
    assert!(row.contains("\tRD22.3 [C:fw]\t"), "{row}");
    assert!(r.builds.iter().all(|b| b.version != "RD22.3"));
}

#[test]
fn the_export_has_one_tagged_row_per_product() {
    let tsv = products_tsv(&rollup(&library()));
    let lines: Vec<&str> = tsv.lines().collect();
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0].split('\t').count(), super::TSV_COLUMNS.len());
    let row: Vec<&str> = lines[1].split('\t').collect();
    assert_eq!(row.len(), super::TSV_COLUMNS.len());
    assert_eq!(row[0], "RH-900");
    let col = |name: &str| row[super::TSV_COLUMNS.iter().position(|c| *c == name).unwrap()];
    assert_eq!(col("versions"), "05.35 05.50 [C:fw]");
    assert_eq!(col("version_first_last"), "05.35..05.50 [C:fw]");
    assert_eq!(col("asic_ids"), "1052 [C:fw]");
    assert_eq!(col("arm_core"), "[U]", "no coprocessor census in these records");
    assert_eq!(col("hw_blocks"), "12 [C:fw]");
    // a TIKU program's end is derived, so its count, its length and its identity are
    assert_eq!(col("dsp_programs"), "adsp:2 [D]");
    assert_eq!(col("dsp_code_ids"), "adsp:dddddddddddddddd,eeeeeeeeeeeeeeee [D]");
    assert_eq!(col("ram"), "[U]");
    assert_eq!(col("ram_marks"), "[U]");
    assert!(col("source").starts_with("packages pppppppppppppppp,"));
}

#[test]
fn versions_and_dates_sort_by_their_numbers() {
    let mut v = ["05.50", "a4.08", "10.01", "3.0510.0ch", "3.0505.2"];
    v.sort_by_key(|x| version_key(x));
    assert_eq!(v, ["3.0505.2", "3.0510.0ch", "a4.08", "05.50", "10.01"]);
    assert!(date_key("31-12-04") < date_key("01-01-05"));
    assert!(date_key("01.06.06") < date_key("04-11-2008"));
    assert!(date_key("31-12-03") < date_key("02-Apr-04") && date_key("02-Apr-04") < date_key("01-05-04"));
    assert_eq!(date_key("12-Aug-05"), (2005, 8, 12));
    assert_eq!(date_key("soon"), (0, 0, 0));
}

#[test]
fn a_silicon_set_reads_ram_from_the_tables_of_its_platform() {
    use crate::record::{BootMap, MmuRow};
    let mut r = ImageRecord::new(digest('a'), 1, "x".to_owned(), ImageKind::Mcu, Platform::Tiku);
    assert!(SiliconSet::of(&r).is_none());
    r.silicon = Some(Silicon {
        mmu: vec![
            MmuRow {
                start_mb: 0,
                end_mb: 11,
                desc: 0xE,
            },
            MmuRow {
                start_mb: 0xA0,
                end_mb: 0xA4,
                desc: 0xC0E,
            },
            MmuRow {
                start_mb: 0xA4,
                end_mb: 0xA8,
                desc: 0xC02,
            },
            MmuRow {
                start_mb: 0xC0,
                end_mb: 0xC1,
                desc: 0xC02,
            },
        ],
        ..Silicon::default()
    });
    let s = SiliconSet::of(&r).unwrap();
    assert_eq!((s.ram.clone(), s.blocks_digest()), (vec![8 << 20], None));
    // TIKU's hardware rows start at 0x08000000; a DCT-4 table's start at 0x04000000 and it has RAM marks
    let hw: Vec<u32> = (0..12u32).map(|k| 0x0C30_0000 + k * 0x1000).collect();
    let mut empty = vec![0x000C_0000, 0x0500_0000];
    empty.extend(&hw);
    r.silicon.as_mut().unwrap().regions = Some(RegionTable {
        at: 0,
        init: Vec::new(),
        empty,
    });
    let s = SiliconSet::of(&r).unwrap();
    assert_eq!((s.blocks.clone(), s.ram_marks.clone()), (hw.clone(), Vec::new()));
    assert!(s.blocks_digest().is_some());
    r.platform = Platform::Dct4;
    let s = SiliconSet::of(&r).unwrap();
    assert_eq!(s.blocks.len(), 13);
    assert_eq!(s.ram_marks, [0x000C_0000]);
    r.platform = Platform::Wd2;
    r.silicon = Some(Silicon {
        boot_maps: vec![BootMap {
            at: 0x644,
            rows: vec![[0, 0xA000, 0x3280_0021], [0x0A00_0000, 0x0100_0000, 0x9993_0022]],
        }],
        ..Silicon::default()
    });
    assert_eq!(SiliconSet::of(&r).unwrap().ram, vec![16 << 20]);
    assert_eq!(IMAGE_SCHEMA, r.schema);
}

/// A BB5 core: container key `key`, with or without a version file's identity.
fn bb5_core(key: char, identity: Option<(&str, &str)>) -> ImageRecord {
    let mut r = ImageRecord::new(
        digest(key),
        90_000_000,
        format!("core-{key}"),
        ImageKind::Core,
        Platform::Bb5,
    );
    r.bb5 = Some(Box::new(Bb5Facts {
        asic_ids: vec!["0103192101003000".to_owned()],
        ape_algorithm: Some("ABC1710  LAYER ALG".to_owned()),
        devices: vec![Bb5Device {
            asic: "CMT".to_owned(),
            device: "NOR".to_owned(),
            ..Bb5Device::default()
        }],
        soc_names: vec!["RAP3G".to_owned()],
        ..Bb5Facts::default()
    }));
    r.silicon = Some(Silicon::default());
    r.identity = identity.map(|(version, designator)| Identity {
        source: "sw.txt".to_owned(),
        version: version.to_owned(),
        date: "01-02-08".to_owned(),
        product: designator.to_owned(),
        designators: vec![designator.to_owned()],
        models: Vec::new(),
    });
    r
}

#[test]
fn a_care_package_names_its_product_and_gives_a_bare_core_its_version() {
    // the core carries no version file; its one package's packing lists name the type and state one version
    let core = bb5_core('a', None);
    let mut p = package('p', "RH-940_EMEA_30.0.011_v7.02.exe", &[], &[&core]);
    p.care = Some(CareFacts {
        lists: 2,
        product_types: vec!["RH-940".to_owned()],
        sw_versions: vec!["30.0.011".to_owned()],
        groups: vec!["EMEA".to_owned()],
        ..CareFacts::default()
    });
    let lib = Library {
        images: [(core.key.clone(), core)].into_iter().collect(),
        packages: vec![p],
    };
    let r = rollup(&lib);
    assert_eq!(
        (r.packages[0].basis, r.packages[0].types.as_slice()),
        ("care", &["RH-940".to_owned()][..])
    );
    let b = &r.builds[0];
    assert_eq!(
        (b.version.as_str(), b.version_from_package, b.depth),
        ("30.0.011", true, Some(Depth::Full))
    );
    let row = &r.products[0];
    assert_eq!(
        (row.designator.as_str(), row.generations.as_slice(), row.depth),
        ("RH-940", &["bb5".to_owned()][..], Some(Depth::Full))
    );
    assert_eq!(row.cells.care_versions, ["30.0.011"]);
    assert_eq!(row.cells.bb5_devices, ["CMT:NOR"]);
    let set = r.silicon.first().unwrap();
    assert_eq!(set.asic_ids, ["0103192101003000"], "a BB5 file's ids are its token's");
    assert_eq!(
        (set.ape.as_slice(), set.soc_names.as_slice()),
        (&["ABC1710 LAYER ALG".to_owned()][..], &["RAP3G".to_owned()][..])
    );
    // two packages that state different versions leave the core without one
    let core = bb5_core('a', None);
    let mut one = package('p', "x.exe", &["RH-940"], &[&core]);
    one.manifest.as_mut().unwrap().versions = vec!["1.0".to_owned()];
    let mut two = package('q', "y.exe", &["RH-940"], &[&core]);
    two.manifest.as_mut().unwrap().versions = vec!["2.0".to_owned()];
    let lib = Library {
        images: [(core.key.clone(), core)].into_iter().collect(),
        packages: vec![one, two],
    };
    let r = rollup(&lib);
    assert!(r.builds[0].version.is_empty() && !r.builds[0].version_from_package);
}

#[test]
fn a_placeholder_model_is_no_model() {
    // two cores whose `model.txt` spell a model and the platform's placeholder
    let mut named = bb5_core('a', Some(("V 10.0.001", "RH-940")));
    let mut blank = bb5_core('b', Some(("V 11.0.001", "RH-940")));
    named.identity.as_mut().unwrap().models = vec![["Q99".to_owned(), "RH-940".to_owned()]];
    blank.identity.as_mut().unwrap().models = vec![["NXX".to_owned(), "RH-940".to_owned()]];
    let p = package('p', "x.exe", &["RH-940"], &[&named, &blank]);
    let lib = Library {
        images: [(named.key.clone(), named), (blank.key.clone(), blank)]
            .into_iter()
            .collect(),
        packages: vec![p],
    };
    let r = rollup(&lib);
    assert_eq!(r.products[0].models, ["Q99"]);
    let models: Vec<usize> = r.builds.iter().map(|b| b.models.len()).collect();
    assert_eq!(
        models.iter().sum::<usize>(),
        1,
        "the placeholder's build names no model"
    );
    assert!(!is_model("N00") && !is_model("S60") && is_model("N99"));
}

#[test]
fn listed_and_sampled_packages_give_a_product_its_depth() {
    // RH-941: five packages listed, one of them walked as a sample; RH-942: listed only; RH-943: walked in full
    let listed = |member: &str, size: u64| {
        let mut p = package('z', member, &[], &[]);
        p.key = String::new();
        p.locator.archive = "9901 RH-941.zip".to_owned();
        p.locator.root = "whole".to_owned();
        p.locator.size = size;
        p.outcome = PackageOutcome::Listed;
        p.depth = Depth::Listed;
        p.format = None;
        let name = member.rsplit('/').next().unwrap();
        p.named = Some(crate::named::of_name(name));
        p
    };
    let core = bb5_core('a', Some(("20.0.015", "RH-941")));
    let mut sample = package('s', "", &[], &[&core]);
    sample.locator.archive = "stage/9901 RH-941/RH-941_EMEA_20.0.015_v2.0.exe".to_owned();
    sample.locator.root = "stage".to_owned();
    sample.locator.size = 500;
    sample.depth = Depth::Sampled;
    let full = bb5_core('b', Some(("7.1", "RH-943")));
    let whole = package('f', "RH-943_x.exe", &["RH-943"], &[&full]);
    let mut other = listed("9902 RH-942/RH-942_APAC_11.0.021_v1.0.exe", 9);
    other.locator.archive = "9902 RH-942.zip".to_owned();
    let lib = Library {
        images: [(core.key.clone(), core), (full.key.clone(), full)]
            .into_iter()
            .collect(),
        packages: vec![
            listed("9901 RH-941/RH-941_EMEA_10.0.010_v1.0.exe", 400),
            listed("9901 RH-941/RH-941_EMEA_20.0.015_v2.0.exe", 500),
            listed("9901 RH-941/RH-941_APAC_20.0.015_v2.01.exe", 501),
            sample,
            other,
            whole,
        ],
    };
    let r = rollup(&lib);
    let row = |d: &str| r.products.iter().find(|p| p.designator == d).unwrap();
    let a = row("RH-941");
    assert_eq!((a.depth, a.listed, a.listed_scanned), (Some(Depth::Sampled), 3, 1));
    assert_eq!(a.sampled, ["RH-941_EMEA_20.0.015_v2.0.exe"]);
    assert_eq!(a.listed_versions, ["10.0.010", "20.0.015"]);
    assert_eq!(a.listed_groups, ["APAC", "EMEA"]);
    assert_eq!((a.by_name, a.generations.as_slice()), (3, &["bb5".to_owned()][..]));
    assert_eq!(
        r.builds.iter().find(|b| b.version == "20.0.015").unwrap().depth,
        Some(Depth::Sampled)
    );
    let b = row("RH-942");
    assert_eq!(
        (b.depth, b.listed, b.listed_scanned, b.builds.len()),
        (Some(Depth::Listed), 1, 0, 0)
    );
    assert!(
        b.generations.is_empty(),
        "nothing of a listed product says its generation"
    );
    assert_eq!(row("RH-943").depth, Some(Depth::Full));
    let name = r.packages.iter().filter(|x| x.basis == "name").count();
    assert_eq!(name, 4);
    // the export: the first census's columns keep their places, the new ones follow, one cell each
    let tsv = products_tsv(&r);
    let mut lines = tsv.lines();
    let head: Vec<&str> = lines.next().unwrap().split('\t').collect();
    assert_eq!(head.len(), super::TSV_COLUMNS.len());
    assert_eq!((head[41], head[42], head[43]), ("source", "generation", "depth"));
    for line in lines {
        assert_eq!(line.split('\t').count(), head.len());
    }
    let cells: Vec<&str> = tsv
        .lines()
        .find(|l| l.starts_with("RH-941\t"))
        .unwrap()
        .split('\t')
        .collect();
    let col = |name: &str| cells[head.iter().position(|c| *c == name).unwrap()];
    assert_eq!(col("generation"), "bb5 [C:fw]");
    assert_eq!(col("depth"), "sampled [C:run]");
    assert_eq!(col("listed_packages"), "3 [C:run]");
    assert_eq!(col("scanned_of_listed"), "1 [C:run]");
    assert_eq!(col("listed_versions"), "10.0.010 20.0.015 [D]");
    assert_eq!(col("bb5_asic_ids"), "0103192101003000 [C:fw]");
    assert_eq!(col("packages_by_name"), "3 [D]");
}

#[test]
fn a_cdma_package_goes_to_the_types_of_the_model_its_name_carries() {
    // a model of the tools' product table: a row named by four digits alone, and every row that names it
    let table: Vec<_> = ngfxe_fw_kb::products::PRODUCTS.iter().collect();
    let model = table
        .iter()
        .flat_map(|p| p.names.iter().copied())
        .find(|n| n.len() == 4 && n.bytes().all(|c| c.is_ascii_digit()))
        .unwrap();
    let rows: Vec<String> = table
        .iter()
        .filter(|p| p.names.contains(&model))
        .map(|p| p.designator.to_owned())
        .collect();
    let nfp = |model: &str, key: char| {
        let name = format!("XYZ_A100V0400_{model}_E1.NFP");
        let mut p = package(key, "", &[], &[]);
        p.locator.archive = format!("{name}.exe");
        p.outcome = PackageOutcome::Locked;
        p.form = Some("diego-nfp".to_owned());
        p.named = Some(crate::named::of_name(&name));
        p
    };
    let lib = Library {
        images: BTreeMap::new(),
        packages: vec![nfp(model, 'n'), nfp("0000", 'm')],
    };
    let r = rollup(&lib);
    assert_eq!(r.packages[0].basis, "model");
    assert_eq!(r.packages[0].types, rows);
    let row = &r.products[0];
    assert_eq!(
        (row.generations.as_slice(), row.generation_derived),
        (&["dct4".to_owned()][..], true)
    );
    assert_eq!((row.depth, row.by_name), (Some(Depth::Full), 1));
    assert!(
        r.packages[1].types.is_empty(),
        "a model the table does not list names no type"
    );
    assert_eq!(r.unattributed.get("locked"), Some(&1));
    // the number with a variant letter the table does not spell: every row of that number
    let wider = super::types_of_model(&format!("{model}Q"));
    assert!(rows.iter().all(|d| wider.contains(d)));
    // the table is read whole: a row of every generation is found by each of its names
    for g in ngfxe_fw_core::Generation::ALL {
        let row = table.iter().find(|p| p.generation == g).unwrap();
        for name in row.names {
            assert!(
                super::types_of_model(name).iter().any(|d| d == row.designator),
                "{g}: `{name}`"
            );
        }
    }
}

/// A designator before a model: a package whose name spells a model and no designator is its shelf's where the shelf
/// names a type (the shelf's type alone, counted apart), and the model's types' only on no such shelf.
#[test]
fn a_model_is_asked_only_where_no_designator_names_a_type() {
    // a model the table lists under two types, and one of them
    let table = ngfxe_fw_kb::products::PRODUCTS;
    let (model, types) = table
        .iter()
        .flat_map(|p| p.names.iter().copied())
        .find_map(|n| {
            let of = super::types_of_model(n);
            (of.len() == 2 && n.len() == 4 && n.bytes().all(|c| c.is_ascii_digit())).then_some((n, of))
        })
        .expect("a model number of two product types");
    // the shelf names a type the general grammar reads (a shelf is read by it alone)
    let shelved = types
        .iter()
        .find(|d| ngfxe_fw_kb::normalise(d).is_some())
        .expect("one of the two by the general grammar");
    let listed = |archive: &str, key: char| {
        let name = format!("{model}_04.00.exe");
        let mut p = package(key, &name, &[], &[]);
        p.locator.archive = archive.to_owned();
        p.outcome = PackageOutcome::Listed;
        p.depth = Depth::Listed;
        p.named = Some(crate::named::of_name(&name));
        p
    };
    let lib = Library {
        images: BTreeMap::new(),
        packages: vec![
            listed(&format!("shelves/{model} {shelved}.zip"), 's'),
            listed("shelves/loose.zip", 'l'),
        ],
    };
    let r = rollup(&lib);
    assert_eq!(
        (r.packages[0].basis, r.packages[0].types.as_slice()),
        ("shelf", std::slice::from_ref(shelved)),
        "the shelf's type alone"
    );
    assert_eq!((r.packages[1].basis, &r.packages[1].types), ("model", &types));
    let row = r.products.iter().find(|p| &p.designator == shelved).unwrap();
    assert_eq!(
        (
            row.shelf_packages.get("listed"),
            row.packages.get("listed"),
            row.by_name
        ),
        (Some(&1), Some(&1), 1),
        "one on its shelf, counted apart; one its own by its name's model"
    );
    assert!(r.unattributed.is_empty());
}

#[test]
fn a_dct3_image_of_another_processor_gets_no_core_class() {
    let mut r = ImageRecord::new(digest('a'), 1, "x".to_owned(), ImageKind::Mcu, Platform::Dct3);
    r.silicon = Some(Silicon {
        cp15: Some(crate::record::Cp15::default()),
        arch: Some(crate::record::ArchCounts {
            thumb_bl: 199,
            thumb_blx: 89,
            ..Default::default()
        }),
        ..Silicon::default()
    });
    let s = SiliconSet::of(&r).unwrap();
    assert_eq!((s.core.as_str(), s.arch.as_str()), ("not-arm", ""));
    r.silicon.as_mut().unwrap().arch = Some(crate::record::ArchCounts {
        thumb_bl: 40_000,
        arm_bx: 17,
        ..Default::default()
    });
    let s = SiliconSet::of(&r).unwrap();
    assert_eq!((s.core.as_str(), s.arch.as_str()), ("none", "v4t"));
}

#[test]
fn the_exports_header_holds_the_generations_columns_where_their_cells_are_written() {
    // the cells follow the listed packages' groups and come before the packages by name (`tsv`)
    let cols = super::TSV_COLUMNS;
    let at = cols.iter().position(|c| *c == "listed_groups").unwrap() + 1;
    let end = at + super::cells::COLUMNS.len();
    assert_eq!(&cols[at..end], super::cells::COLUMNS);
    assert_eq!(cols[end], "packages_by_name");
}
