// SPDX-License-Identifier: MPL-2.0

//! The PM reader on synthetic inputs (`ngfxe-testkit`'s builders, which share no code with this crate): the geometry of
//! one to four devices with padded or flush records and terminated or unterminated id lists; the page and record walk
//! with every finding the reference PMM reader makes, word for word; the FileManager with folders, children, fragments,
//! an unrecorded size and duplicates; `.pm` text round trips; hostile bytes.

use ngfxe_fmt_pm::filemanager::{Expected, FileManager, compare};
use ngfxe_fmt_pm::store::Code;
use ngfxe_fmt_pm::{Geometry, PmFile, Space, scan};
use ngfxe_fw_core::PrivacyPolicy;
use ngfxe_testkit::synth::mcu::{McuSpec, image};
use ngfxe_testkit::synth::pmm::{
    DeviceSpec, PageSpec, RecSpec, TablesSpec, fragment_index, lay_tables, object, pm_text, store,
};
use proptest::prelude::*;

/// A synthetic MCU image carrying `spec`'s tables at `0x8000`.
fn mcu_with(spec: &TablesSpec) -> (Vec<u8>, ngfxe_testkit::synth::pmm::Tables) {
    let mut img = image(&McuSpec {
        len: 0x2_0000,
        ..McuSpec::typical(7)
    });
    let t = lay_tables(&mut img, 0x8000, spec);
    (img, t)
}

fn dev(cat0: u8, cat1: u8, cat2: u8) -> DeviceSpec {
    DeviceSpec {
        cat0,
        cat1,
        cat2,
        cat3: None,
        class: 5,
    }
}

#[test]
fn the_geometry_is_found_for_every_table_shape() {
    let types: Vec<(u16, u32, u16, u16, u8)> = (1..=90u16).map(|id| (id * 3, 100, id % 5, 0, (id % 3) as u8)).collect();
    for (devices, pad, terminated) in [
        (vec![dev(2, 6, 95)], true, true),
        (vec![dev(2, 6, 95), dev(2, 2, 95)], false, true),
        (vec![dev(2, 6, 94), dev(2, 6, 90), dev(2, 6, 43)], true, true),
        (
            vec![dev(2, 6, 22), dev(2, 6, 18), dev(2, 6, 18), dev(2, 6, 22)],
            false,
            false,
        ),
    ] {
        let spec = TablesSpec {
            devices: devices.clone(),
            pad,
            types: types.clone(),
            terminated,
        };
        let (img, t) = mcu_with(&spec);
        let g = Geometry::locate(&img).unwrap();
        let what = format!("{} device(s)", devices.len());
        assert_eq!(g.table_at, t.table_at, "{what}");
        assert_eq!(g.devices_at, t.devices_at, "{what}");
        assert_eq!(g.pages, t.pages, "{what}");
        assert_eq!(g.ids_at, t.ids_at, "{what}");
        assert_eq!(g.desc_at, t.desc_at, "{what}");
        assert_eq!(g.sizes_at, t.sizes_at, "{what}");
        assert_eq!(g.id_list_terminated, terminated, "{what}");
        assert_eq!(g.n_types(), 91, "{what}");
        assert_eq!(g.max_id(), 270, "{what}");
        assert_eq!(g.devices.len(), devices.len(), "{what}");
        for (i, d) in devices.iter().enumerate() {
            let slots = g.device(i);
            assert_eq!(slots.len(), usize::from(d.cat0 + d.cat1 + d.cat2), "{what}");
            assert!(
                slots
                    .iter()
                    .take(usize::from(d.cat0))
                    .all(|s| s.category == Some(0) && s.sector == 0x2000)
            );
            assert!(
                slots
                    .iter()
                    .rev()
                    .take(usize::from(d.cat2))
                    .all(|s| s.category == Some(2) && s.sector == 0x1_0000)
            );
        }
        assert_eq!(g.record_type(3).unwrap().quota, 100);
        assert_eq!(
            g.never_erased(),
            g.ids_in_category(0)
                .into_iter()
                .chain(g.ids_in_category(1))
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect::<Vec<_>>()
        );
    }
}

/// The later images' shape: 12-byte device records with a fourth category, the content image's pages, and descriptors
/// naming it, with the id list terminated or not.
#[test]
fn the_later_images_four_categories_are_read() {
    let dev4 = |cat0, cat1, cat2, cat3| DeviceSpec {
        cat3: Some(cat3),
        ..dev(cat0, cat1, cat2)
    };
    let types: Vec<(u16, u32, u16, u16, u8)> = (1..=90u16).map(|id| (id * 3, 100, id % 5, 0, (id % 4) as u8)).collect();
    for terminated in [true, false] {
        let devices = vec![dev4(2, 6, 24, 12), dev4(2, 2, 24, 12), dev4(2, 2, 12, 6)];
        let (img, t) = mcu_with(&TablesSpec {
            devices: devices.clone(),
            pad: false,
            types: types.clone(),
            terminated,
        });
        let g = Geometry::locate(&img).unwrap();
        assert_eq!(
            (g.table_at, g.devices_at, g.ids_at, g.desc_at),
            (t.table_at, t.devices_at, t.ids_at, t.desc_at)
        );
        assert_eq!(g.id_list_terminated, terminated);
        assert_eq!(g.devices.iter().map(|d| d.first_page).collect::<Vec<_>>(), [0, 44, 84]);
        assert_eq!(g.devices[0].categories, [(0, 2), (2, 6), (8, 24), (32, 12)]);
        assert_eq!(g.n_types(), 91);
        assert_eq!(g.ids_in_category(3).len(), types.iter().filter(|t| t.4 == 3).count());
        let d0 = g.device(0);
        assert!(
            d0.iter()
                .skip(32)
                .all(|s| s.category == Some(3) && s.sector == 0x1_0000)
        );
        assert_eq!(g.category_ranges(0)[3], (3, 0x0190_0000, 0x0190_0000 + 12 * 0x1_0000));
    }
}

/// The RH-20-shaped geometry used below: one device (2, 6, 95); ids 1..=80 cycle categories 2, 2, 1, 0.
fn rh20_like() -> Geometry {
    let (img, _) = mcu_with(&TablesSpec::one_device(80));
    Geometry::locate(&img).unwrap()
}

#[test]
fn a_clean_store_reads_without_a_finding() {
    let g = rh20_like();
    // id 3 is category 0 (3 % 4 = 3 -> cats[3] = 0); id 2 category 1; id 1 category 2
    let pages = [
        PageSpec::active(
            0x01FF_C000,
            0x2000,
            vec![RecSpec::live(3, 0, b"abc"), RecSpec::live(7, 0, b"")],
        ),
        PageSpec {
            status: 0xFFFC,
            ..PageSpec::active(0x01FF_E000, 0x2000, Vec::new())
        },
        PageSpec::active(0x01FF_0000, 0x2000, vec![RecSpec::live(2, 0, &[1; 10])]),
        PageSpec {
            status: 0xFFFC,
            ..PageSpec::active(0x01FF_2000, 0x2000, Vec::new())
        },
        PageSpec::active(0x01A0_0000, 0x1_0000, vec![RecSpec::live(1, 0, &[2; 33])]),
    ];
    let (flat, _) = store(0x01A0_0000, 0x60_0000, &pages);
    let s = scan(&Space::flat(0x01A0_0000, &flat), &g, 0);
    assert!(s.problems.is_empty(), "{:?}", s.problems);
    assert_eq!(s.records.len(), 4);
    assert_eq!(s.pages.len(), 103, "every page of the device is mapped");
    let p0 = &s.pages[0];
    assert_eq!(
        (p0.records, p0.free, p0.generation, p0.status_word),
        (2, 8178 - 20 - 16, 1, 0xFFCC)
    );
    let r = s.records[0];
    assert_eq!(
        (r.id, r.sub, r.len, r.total, r.cat, r.addr),
        (3, 0, 3, 20, Some(0), 0x01FF_C00C)
    );
    assert_eq!(r.payload(&Space::flat(0x01A0_0000, &flat)), Some(&b"abc"[..]));
    assert_eq!(s.used_pages(), 3);
}

#[test]
fn every_finding_in_pmm_reads_words() {
    let g = rh20_like();
    let mut bad_total = RecSpec::live(1, 0, b"xy");
    bad_total.total = Some(19); // odd
    let mut reserve = RecSpec::live(1, 5, b"z");
    reserve.total = Some(64);
    let mut torn = RecSpec::live(1, 6, b"");
    torn.status = 0x0000; // decodes to 0xC000: not dispatched
    let pages = [
        // cat 0: magic, version, end marker, generation
        PageSpec {
            magic: 0x1234,
            ..PageSpec::active(0x01FF_C000, 0x2000, Vec::new())
        },
        PageSpec {
            version: 3,
            end_marker: false,
            generation: 0,
            ..PageSpec::active(
                0x01FF_E000,
                0x2000,
                vec![RecSpec::live(3, 0, b"a"), RecSpec::live(3, 0, b"b")],
            )
        },
        // cat 1: a live record in a formatted page; a record of category 0 here; an unknown id; a sub over its count
        PageSpec {
            status: 0xFFFC,
            ..PageSpec::active(
                0x01FF_0000,
                0x2000,
                vec![
                    RecSpec::live(2, 0, b"q"),
                    RecSpec::live(3, 1, b"w"),
                    RecSpec::live(81, 0, b"e"),
                    RecSpec::live(6, 9, b"r"),
                ],
            )
        },
        // cat 2: a reserved record, then a bad total
        PageSpec::active(0x01A0_0000, 0x1_0000, vec![reserve, bad_total]),
        PageSpec::active(0x01A1_0000, 0x1_0000, vec![torn]),
        PageSpec::active(
            0x01A2_0000,
            0x1_0000,
            vec![RecSpec::live(1, 7, &vec![0; 65522 - 16 - 8])],
        ),
    ];
    let (flat, _) = store(0x01A0_0000, 0x60_0000, &pages);
    let s = scan(&Space::flat(0x01A0_0000, &flat), &g, 0);
    let got: Vec<String> = s
        .problems
        .iter()
        .map(|p| format!("{} {}", p.code.as_str(), p.message))
        .collect();
    // the synthetic directory: id n has category [2, 2, 1, 0][n % 4], count_a n % 7, quota 64 n
    let want = [
        "E-MAGIC page 0 at 0x01FFC000: magic 0x1234",
        "E-VERSION page 1: format version 3",
        "E-ENDMARK page 1: no 0xF0F0 end marker at 0x01FFFFFE",
        "E-GEN page 1: generation counter 0",
        "E-CAT record 3/1 is in a category 1 page but the directory says category 0",
        "E-RID record id 81 at 0x01FF0030 outside 1..80",
        "E-RIDDIR record id 81 at 0x01FF0030 is not in the type directory",
        "W-SUBIDX record 6 sub 9 >= declared count 6",
        "E-PSTATE page 2: 4 live records but status 0xFFFC decodes to state 0x0003 (formatted), not an active state",
        "W-RESERVE record 1/5 at 0x01A0000C: 64 B reserved for 18 B",
        "W-SUBIDX record 1 sub 5 >= declared count 1",
        "E-TOTAL record 1/0 at 0x01A0004C: total 19, expected 18",
        "E-RSTATE page 9 at 0x01A1000C: status 0x0000 -> 0xC000",
        "W-SUBIDX record 1 sub 7 >= declared count 1",
        "W-TAIL page 10: only 8 free bytes after the last record",
        "E-DUP record 3/0 appears live 2 times",
        "E-QUOTA record 1 uses 65499 B of its 64 B quota",
        "W-NOSPARE category 0 has no formatted spare page",
    ];
    assert_eq!(got, want);
    assert_eq!(g.record_type(2).unwrap().category, 1);
    assert!(s.problems.iter().all(|p| p.code != Code::EScan));
    assert_eq!(s.errors().count(), 12);
    assert_eq!(s.warnings().count(), 6);
}

#[test]
fn quotas_and_spares() {
    let g = rh20_like();
    // id 3 (category 0, quota 192) three times 70 bytes; the category's other page in use too: no spare
    let big = vec![7u8; 70];
    let pages = [
        PageSpec::active(
            0x01FF_C000,
            0x2000,
            vec![RecSpec::live(3, 0, &big), RecSpec::live(3, 1, &big)],
        ),
        PageSpec::active(0x01FF_E000, 0x2000, vec![RecSpec::live(3, 2, &big)]),
    ];
    let (flat, _) = store(0x01FF_C000, 0x4000, &pages);
    let s = scan(&Space::flat(0x01FF_C000, &flat), &g, 0);
    let got: Vec<String> = s
        .problems
        .iter()
        .map(|p| format!("{} {}", p.code.as_str(), p.message))
        .collect();
    assert_eq!(
        got,
        [
            "E-QUOTA record 3 uses 210 B of its 192 B quota",
            "W-NOSPARE category 0 has no formatted spare page"
        ]
    );
    assert_eq!(s.pages.len(), 2, "only the mapped pages are walked");
}

/// A FileManager: root (1) > Gallery (2) > Tones (3) with a simple file (10), a fragmented file (11), a file with
/// no recorded size (12), a folder the UCP does not list, and a duplicate object id (later wins).
fn filemanager_store() -> (Vec<u8>, Vec<u8>) {
    let root = 0x0FFF_FFFF;
    let piece1 = vec![0xAAu8; 300];
    let piece2 = vec![0xBBu8; 17];
    // the pieces go first; their addresses are known once laid: build twice
    let objects = |frag_addrs: &[u32]| {
        vec![
            RecSpec::live(157, 1, &object("Phone", 2, root, 0, 0, &[2])),
            RecSpec::live(157, 2, &object("Gallery", 2, 0x0001_0001, 0, 0, &[3])),
            RecSpec::live(157, 3, &object("Tones", 2, 0x0001_0002, 0, 0, &[10, 11])),
            RecSpec::live(157, 10, &object("old.mid", 0x40002, 0x0001_0003, 3, 1, &[])),
            RecSpec::live(157, 10, &object("a.mid", 0x40002, 0x0001_0003, 3, 1, &[])),
            RecSpec::live(157, 11, &object("big.jar", 0x10_0001, 0x0001_0003, 317, 2, &[])),
            RecSpec::live(157, 12, &object("photo.jpg", 0x2_0001, 0x0001_0003, 0, 3, &[])),
            RecSpec::live(157, 13, &object("Extra", 2, 0x0001_0002, 0, 0, &[])),
            RecSpec::live(158, 1, b"abc"),
            RecSpec {
                fraglink: 0,
                ..RecSpec::live(158, 2, &fragment_index(frag_addrs))
            },
            RecSpec::live(158, 3, b"\xFF\xD8\xFF\xE0jpeg"),
        ]
    };
    let frags = vec![
        RecSpec {
            fraglink: 1,
            ..RecSpec::live(158, 2, &piece1)
        },
        RecSpec {
            fraglink: 2,
            ..RecSpec::live(158, 2, &piece2)
        },
    ];
    let build = |addrs: &[u32]| {
        let mut recs = frags.clone();
        recs.extend(objects(addrs));
        store(0x01A0_0000, 0x2_0000, &[PageSpec::active(0x01A0_0000, 0x1_0000, recs)])
    };
    let (_, a) = build(&[0, 0]);
    let (flat, _) = build(&[a[0][0], a[0][1]]);
    let mut joined = piece1;
    joined.extend_from_slice(&piece2);
    (flat, joined)
}

fn fm_geometry() -> Geometry {
    // ids 157 and 158 in category 2
    let mut spec = TablesSpec::one_device(0);
    spec.types = (1..=90u16)
        .map(|id| (id, 4096, 0, 0, 1))
        .chain([(157, 1 << 20, 400, 0, 2), (158, 1 << 20, 400, 0, 2)])
        .collect();
    let (img, _) = mcu_with(&spec);
    Geometry::locate(&img).unwrap()
}

#[test]
fn the_filemanager_reads_folders_files_and_fragments() {
    let g = fm_geometry();
    let (flat, joined) = filemanager_store();
    let space = Space::flat(0x01A0_0000, &flat);
    let s = scan(&space, &g, 0);
    let fm = FileManager::read(&space, &s);
    assert_eq!(fm.objects.len(), 7);
    assert_eq!(fm.data_records, 5);
    assert_eq!(fm.path(1), "/", "the object under the root is not in the path");
    assert_eq!(fm.path(3), "/Gallery/Tones");
    assert_eq!(fm.objects[&3].children, [10, 11]);
    let files = fm.files();
    let by: std::collections::BTreeMap<&str, &ngfxe_fmt_pm::filemanager::File<'_>> =
        files.iter().map(|f| (f.path.as_str(), f)).collect();
    assert_eq!(
        by["/Gallery/Tones/a.mid"].data,
        Some(&b"abc"[..]),
        "the later object with id 10 wins"
    );
    assert_eq!(
        by["/Gallery/Tones/big.jar"].data,
        Some(&joined[..]),
        "the index's pieces, by address"
    );
    assert!(
        !by["/Gallery/Tones/photo.jpg"].bad(),
        "size 0: not recorded, never a disagreement"
    );
    let (ex, bad) = fm.extraction();
    assert!(bad.is_empty());
    assert_eq!(
        ex.keys().map(String::as_str).collect::<Vec<_>>(),
        [
            "Gallery/Tones/a.mid",
            "Gallery/Tones/big.jar",
            "Gallery/Tones/photo.jpg"
        ]
    );
    let listing = fm.listing();
    assert_eq!(listing[0].0, "/");
    assert_eq!(listing.len(), 7);
    // compare, in the reference reader's words
    let c = compare(
        &fm,
        &[
            Expected {
                path: "/Gallery",
                name: "Tones",
                folder: true,
                data: b"",
            },
            Expected {
                path: "/Gallery",
                name: "Missing",
                folder: true,
                data: b"",
            },
            Expected {
                path: "/Gallery/Tones",
                name: "a.mid",
                folder: false,
                data: b"abc",
            },
            Expected {
                path: "/Gallery/Tones",
                name: "big.jar",
                folder: false,
                data: b"no",
            },
            Expected {
                path: "/Gallery/Tones",
                name: "none.mid",
                folder: false,
                data: b"x",
            },
        ],
    );
    assert_eq!(
        c.problems,
        [
            "MISSING folder /Gallery/Missing",
            "DIFFERS /Gallery/Tones/big.jar: 317 bytes vs 2 bytes in the UCP",
            "MISSING /Gallery/Tones/none.mid"
        ]
    );
    assert_eq!((c.identical, c.bytes, c.folders, c.ok()), (1, 3, 2, false));
    assert_eq!(
        c.summary(),
        "-- 1 UCP file(s) byte-identical on the die (3 bytes), 2 UCP folder(s), 3 problem(s)"
    );
}

#[test]
fn pm_text_round_trips() {
    let areas: Vec<ngfxe_testkit::synth::pmm::PmArea> = vec![
        (1, vec![(0, vec![0xAB; 600]), (3, vec![])]),
        (4, vec![(3, b"SERIAL\0".to_vec()), (17, vec![1, 2, 3])]),
    ];
    for wrap in [None, Some(64), Some(1023)] {
        let pm = PmFile::parse(&pm_text(&areas, wrap));
        assert!(pm.is_well_formed(), "{:?}", pm.malformed);
        let all = PrivacyPolicy::reveal_unit_data_everywhere();
        for (area, recs) in &areas {
            for (sub, bytes) in recs {
                assert_eq!(pm.get(*area, *sub).unwrap().value(&all, None).unwrap(), &bytes[..]);
            }
        }
        assert_eq!(pm.record_count(), 4);
        assert_eq!(pm.get(4, 3).unwrap().shape(), "withheld");
    }
}

proptest! {
    #[test]
    fn hostile_images_never_panic(bytes in proptest::collection::vec(any::<u8>(), 0..4096), seed in any::<u64>()) {
        let _ = Geometry::locate(&bytes);
        // a real geometry over hostile flash
        let g = rh20_like();
        let mut flat = bytes.clone();
        flat.resize(0x4000, 0xFF);
        flat[..2].copy_from_slice(&[0xF0, 0xF0]);
        let _ = seed;
        let space = Space::flat(0x01FF_C000, &flat);
        let s = scan(&space, &g, 0);
        let _ = FileManager::read(&space, &s);
        let _ = PmFile::parse(&bytes);
    }
}
