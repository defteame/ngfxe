// SPDX-License-Identifier: MPL-2.0

//! The PMM writer on synthetic images (`ngfxe-testkit`'s builders): the packing byte for byte (page headers, end
//! markers, records, the odd pad, spares, the flat span), the SW-type record, the virgin set, and every refusal in the
//! recorded words, the geometry's among them (the geometry itself is read and tested in `ngfxe-fw-mcu`,
//! `tests/pmm_geometry.rs`). The reader (`ngfxe-fmt-pm`) re-reads written images in `tests/tests/` (the two share no
//! code, not even in tests).

use std::collections::BTreeMap;

use ngfxe_fw_mcu::pmdir::{PmmGeometry, find_sw_type};
use ngfxe_fw_write::pmm::{self, Options, PageStatus, PmAreas, PmmRefusal, SwType, VirginIdentity};
use ngfxe_testkit::reference::mcu_checksum;
use ngfxe_testkit::synth::mcu::{BASE, McuSpec, image};
use ngfxe_testkit::synth::pmm::{DeviceSpec, Tables, TablesSpec, lay_tables};

/// A synthetic MCU image with `spec`'s tables at `0x8000` and its checksum closed again.
fn mcu_with(spec: &TablesSpec) -> Vec<u8> {
    mcu_with_fault(spec, |_, _| {})
}

/// As [`mcu_with`], with `fault` done to the tables before the checksum is closed.
fn mcu_with_fault(spec: &TablesSpec, fault: impl FnOnce(&mut [u8], &Tables)) -> Vec<u8> {
    let mut img = image(&McuSpec {
        len: 0x2_0000,
        ..McuSpec::typical(11)
    });
    let t = lay_tables(&mut img, 0x8000, spec);
    fault(&mut img, &t);
    let sum = mcu_checksum(&img);
    img[0x26..0x28].copy_from_slice(&sum.to_be_bytes());
    img
}

fn be16(b: &[u8], at: usize) -> u16 {
    u16::from_be_bytes([b[at], b[at + 1]])
}

fn be32(b: &[u8], at: usize) -> u32 {
    u32::from_be_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// The later images: a directory without its terminator and a fourth category, in 12-byte device records, read; and a
/// record of each category laid in its own pages (category 0's at the top, category 3's in the content image's pages).
#[test]
fn the_later_images_store_is_written() {
    let devices = vec![
        DeviceSpec {
            cat0: 2,
            cat1: 6,
            cat2: 24,
            cat3: Some(12),
            class: 5,
        },
        DeviceSpec {
            cat0: 2,
            cat1: 2,
            cat2: 24,
            cat3: Some(12),
            class: 7,
        },
    ];
    // id 1's quota above 64 KiB, as the later images' FileManager data (record 158: 1,000,000 bytes): a list read two
    // bytes off then fails the descriptors' own test, as on the images (the reference's search reads such a list off
    // where every quota is small: the reader's page classes are what tell the layouts apart there, ngfxe-fmt-pm)
    let types: Vec<(u16, u32, u16, u16, u8)> = (1..=80u16)
        .map(|id| {
            (
                id,
                if id == 1 { 0x0010_0000 } else { 64 * u32::from(id) },
                3,
                0,
                (id % 4) as u8,
            )
        })
        .collect();
    for terminated in [true, false] {
        let img = mcu_with(&TablesSpec {
            devices: devices.clone(),
            pad: false,
            types: types.clone(),
            terminated,
        });
        let g = PmmGeometry::from_image(&img).unwrap();
        assert_eq!((g.pages.len(), g.devices.len(), g.devices[0].n_pages), (84, 2, 44));
        assert_eq!(g.categories(), [(0, 2), (2, 6), (8, 24), (32, 12)]);
        assert_eq!(g.category_pages(3), (32..44).collect::<Vec<_>>());
        assert_eq!(g.page_addr(32).unwrap(), 0x0190_0000);
        // ids 4 (category 0), 3 (category 3)
        let recs = [(4, 0, &b"zero"[..]), (3, 1, &b"three"[..])];
        let w = pmm::import_pm(&img, &areas(&recs), &Options::default()).unwrap();
        let at = |id: u16| w.records.iter().find(|r| r.id == id).map(|r| (r.cat, r.page, r.addr));
        assert_eq!(at(4), Some((0, 0, 0x01FF_C000 + 0x0C)));
        assert_eq!(at(3), Some((3, 32, 0x0190_0000 + 0x0C)));
        assert_eq!(w.base, 0x0190_0000, "the flat image spans from the lowest page written");
    }
}

/// The 3100's 03.10 shape: two devices of the same 31 pages, an unterminated list and the class sizes of 8 to 64 KiB
/// sectors alone (its flash has no 128 KiB sector): a store is written into it, each record in its category's pages.
#[test]
fn a_store_is_written_where_the_flash_has_no_128_kib_sector() {
    let device = DeviceSpec {
        cat0: 2,
        cat1: 6,
        cat2: 23,
        cat3: None,
        class: 5,
    };
    let spec = TablesSpec {
        devices: vec![device; 2],
        pad: false,
        terminated: false,
        ..TablesSpec::one_device(117)
    };
    let img = mcu_with_fault(&spec, |img, t| {
        img[t.sizes_at + 16..t.sizes_at + 20].copy_from_slice(&0x5A5A_5A5Au32.to_be_bytes());
    });
    // ids: 3 -> category 0, 2 -> category 1, 1 -> category 2
    let recs = [(3, 0, &b"abc"[..]), (2, 0, &[0x22; 10][..]), (1, 0, &[0x11; 33][..])];
    let w = pmm::import_pm(&img, &areas(&recs), &Options::default()).unwrap();
    let at = |id: u16| w.records.iter().find(|r| r.id == id).map(|r| (r.cat, r.page, r.addr));
    assert_eq!(at(3), Some((0, 0, 0x01FF_C000 + 0x0C)));
    assert_eq!(at(2).map(|(c, p, _)| (c, p)), Some((1, 2)));
    assert_eq!(at(1), Some((2, 8, 0x01A0_0000 + 0x0C)));
    assert_eq!(w.base, 0x01A0_0000);
}

fn areas<'a>(v: &'a [(u32, u32, &'a [u8])]) -> PmAreas<'a> {
    let mut m: PmAreas<'a> = BTreeMap::new();
    for (a, s, b) in v {
        m.entry(*a).or_default().insert(*s, *b);
    }
    m
}

#[test]
fn a_pm_is_laid_page_by_page() {
    // ids: 3 -> category 0 (quota 192, count 3); 2 -> category 1 (quota 128, count 2); 1 -> category 2 (64, 1)
    let img = mcu_with(&TablesSpec::one_device(80));
    let odd = [0x11u8; 33];
    let recs = [
        (3, 0, &b"abc"[..]),
        (3, 1, &b""[..]),
        (2, 0, &[0x22; 10][..]),
        (1, 0, &odd[..]),
    ];
    let w = pmm::import_pm(&img, &areas(&recs), &Options::default()).unwrap();
    assert_eq!(w.base, 0x01A0_0000, "the lowest written page: category 2's first");
    assert_eq!(w.flat.len(), 0x0200_0000 - 0x01A0_0000);
    let at = |addr: u32| (addr - w.base) as usize;
    // pages: 0 (cat 0) in use, 1 its spare; 2 (cat 1) in use, 3 spare; 8 (cat 2) in use, 9 spare
    let pages: Vec<(usize, u16)> = w.pages.iter().map(|p| (p.page, p.status_word)).collect();
    assert_eq!(
        pages,
        [
            (0, 0xFFCC),
            (1, 0xFFFC),
            (2, 0xFFCC),
            (3, 0xFFFC),
            (8, 0xFFCC),
            (9, 0xFFFC)
        ]
    );
    let p0 = at(0x01FF_C000);
    assert_eq!(
        &w.flat[p0..p0 + 12],
        &[0xF0, 0xF0, 0, 2, 0xFF, 0xFF, 0xFF, 0xCC, 0, 0, 0, 1]
    );
    assert_eq!(be16(&w.flat, p0 + 0x2000 - 2), 0xF0F0);
    // the records of page 0: 3/0 then 3/1
    let r = p0 + 12;
    assert_eq!(&w.flat[r..r + 8], &[0xFF, 0x30, 0, 3, 0, 0, 0xFF, 0xFF]);
    assert_eq!((be32(&w.flat, r + 8), be32(&w.flat, r + 12)), (3, 20));
    assert_eq!(&w.flat[r + 16..r + 19], b"abc");
    assert_eq!(w.flat[r + 19], 0xFF, "the odd pad byte stays erased");
    assert_eq!((be16(&w.flat, r + 20 + 4), be32(&w.flat, r + 20 + 8)), (1, 0));
    // category 2: the odd record, then erased
    let p8 = at(0x01A0_0000);
    assert_eq!(&w.flat[p8 + 12 + 16..p8 + 12 + 16 + 33], &odd);
    assert_eq!(w.flat[p8 + 12 + 16 + 33], 0xFF);
    // a spare page: header and end marker only
    let p9 = at(0x01A1_0000);
    assert_eq!(&w.flat[p9 + 6..p9 + 8], &[0xFF, 0xFC]);
    assert!(w.flat[p9 + 12..p9 + 0x1_0000 - 2].iter().all(|b| *b == 0xFF));
    // an unused page, never touched
    assert!(w.flat[at(0x01A2_0000)..at(0x01A3_0000)].iter().all(|b| *b == 0xFF));
    assert_eq!(w.records.len(), 4);
    let summary = w.summary();
    assert_eq!(summary[0], "page  cat  addr         usable  status  recs   state");
    assert_eq!(summary[1], "0     0    0x01FFC000   8178    0xFFCC  2      0x0030");
    assert_eq!(
        summary[8],
        "4 records, 46 payload bytes, 112 bytes on flash (cat 0: 36 B, cat 1: 26 B, cat 2: 50 B)"
    );
    assert_eq!(summary[9], "  I-QUOTA record 2 uses 10 of 128 quota bytes");
    assert_eq!(summary[10], "  I-QUOTA record 3 uses 3 of 192 quota bytes");
    // 0xFF30 pages on request
    let w2 = pmm::import_pm(
        &img,
        &areas(&recs),
        &Options {
            page_status: PageStatus::ActiveC0,
            generation: 7,
            spare_pages: 0,
            ..Options::default()
        },
    )
    .unwrap();
    assert_eq!(w2.pages.len(), 3);
    assert_eq!(
        &w2.flat[at(0x01FF_C000) + 6..at(0x01FF_C000) + 12],
        &[0xFF, 0x30, 0, 0, 0, 7]
    );
}

/// Two flashes of a modem that keeps few records, as an image names them: device 0's parameter sectors of 8 KiB, device
/// 1's four of 16 KiB in a flash that ends at `0x01400000`, five of 64 KiB below them.
fn two_flashes() -> TablesSpec {
    TablesSpec {
        devices: vec![
            DeviceSpec {
                cat0: 2,
                cat1: 6,
                cat2: 23,
                cat3: None,
                class: 5,
            },
            DeviceSpec {
                cat0: 2,
                cat1: 2,
                cat2: 5,
                cat3: None,
                class: 12,
            },
        ],
        pad: false,
        ..TablesSpec::one_device(32)
    }
}

/// Device 1's pages of [`two_flashes`], each a sector: its address and length.
fn small_flash() -> Vec<(u32, u32)> {
    let top = [0x013F_8000, 0x013F_C000, 0x013F_0000, 0x013F_4000].map(|a| (a, 0x4000));
    top.into_iter()
        .chain((0..5).map(|k| (0x013A_0000 + 0x1_0000 * k, 0x1_0000)))
        .collect()
}

/// Lays device 1's pages and their classes over the tables of [`two_flashes`].
fn lay_small_flash(img: &mut [u8], t: &Tables) {
    let classes = t.desc_at + 12 * 33;
    for (k, (at, len)) in small_flash().into_iter().enumerate() {
        img[t.table_at + 4 * (31 + k)..][..4].copy_from_slice(&at.to_be_bytes());
        img[classes + 31 + k] = if len == 0x4000 { 1 } else { 3 };
    }
}

/// The fitted flash's sectors named: the records go into its device's pages, the spare beside them, and the flat image
/// ends with that flash. A flash the image names no device for is refused.
#[test]
fn a_store_is_written_for_the_fitted_flash() {
    let img = mcu_with_fault(&two_flashes(), lay_small_flash);
    // id 3 is of category 0
    let recs = [(3, 0, &b"abc"[..]), (3, 1, &b"de"[..])];
    let on = |sectors: Vec<(u32, u32)>| {
        let opts = Options {
            sectors,
            ..Options::default()
        };
        pmm::import_pm(&img, &areas(&recs), &opts)
    };
    let w = on(small_flash()).unwrap();
    let pages: Vec<_> = w.pages.iter().map(|p| (p.addr, p.sector, p.status_word)).collect();
    assert_eq!(pages, [(0x013F_8000, 0x4000, 0xFFCC), (0x013F_C000, 0x4000, 0xFFFC)]);
    assert_eq!((w.base, w.flat.len()), (0x013F_8000, 0x8000));
    assert_eq!(
        w.records.iter().map(|r| r.addr).collect::<Vec<_>>(),
        [0x013F_800C, 0x013F_8020]
    );
    assert_eq!(
        &w.flat[0x3FFE..0x4002],
        &[0xF0; 4],
        "the page's end marker, then the spare's magic"
    );
    assert_eq!(on(Vec::new()).unwrap().base, 0x01FF_C000, "device 0's without");
    assert_eq!(
        on(vec![(0x013F_0000, 0x1_0000)]).unwrap_err().to_string(),
        "none of the image's 2 flash-device config records lays its pages in the fitted flash's sectors"
    );
}

#[test]
fn refusals_carry_the_recorded_words() {
    let img = mcu_with(&TablesSpec::one_device(80));
    let r = |v: &[(u32, u32, &[u8])]| {
        pmm::import_pm(&img, &areas(v), &Options::default())
            .unwrap_err()
            .to_string()
    };
    assert_eq!(r(&[(999, 0, b"x")]), ".pm area 999 is not a PM record id in this image");
    assert_eq!(r(&[(1, 0, &[0; 65])]), ".pm area 1: 65 B exceeds the 64 B quota");
    assert_eq!(r(&[(0, 0, b"x")]), ".pm area 0: 1 B exceeds the 0 B quota");
    assert_eq!(
        r(&[(0, 0, b"")]),
        "record id 0 outside the valid 1..80 range this build declares"
    );
    // a record larger than a 64 KiB page: id 80 (category 2, quota 5120) is too small; widen with a custom directory
    let big = mcu_with(&TablesSpec {
        types: vec![(1, 200_000, 1, 0, 2)]
            .into_iter()
            .chain((2..=70).map(|id| (id, 64, 1, 0, 1)))
            .collect(),
        ..TablesSpec::one_device(0)
    });
    let huge = vec![0u8; 65_522 - 16 - 15];
    let e = pmm::import_pm(&big, &areas(&[(1, 0, &huge)]), &Options::default()).unwrap_err();
    assert_eq!(
        e.to_string(),
        "record 1/0 needs 65508 B, page 8 holds 65506 B: this record must be fragmented, which the import does not synthesise"
    );
    // category 0 has two 8 KiB pages: 5 records of 4 KiB fill them
    let full = mcu_with(&TablesSpec {
        types: (1..=70)
            .map(|id| (id, 5000, 1, 0, if id <= 5 { 0 } else { 2 }))
            .collect(),
        ..TablesSpec::one_device(0)
    });
    let k4 = vec![1u8; 4000];
    let v: Vec<(u32, u32, &[u8])> = (1..=5).map(|id| (id, 0, &k4[..])).collect();
    assert_eq!(
        pmm::import_pm(&full, &areas(&v), &Options::default()).unwrap_err(),
        PmmRefusal::OutOfPages { cat: 0 }
    );
    assert_eq!(
        pmm::import_pm(
            &img,
            &areas(&[(1, 0, b"x")]),
            &Options {
                sw_type: Some(SwType::Auto),
                ..Options::default()
            }
        )
        .unwrap_err()
        .to_string(),
        "this image runs no ST_SW_TYPE_VALIDITY_TEST (or its expected string was not found); --sw-type auto has nothing to provision"
    );
    assert_eq!(
        pmm::sw_type_payload("longer").unwrap_err().to_string(),
        "SW type 'longer' is longer than the 5 characters + NUL the record holds"
    );
}

/// The geometry's errors (`ngfxe-fw-mcu`'s `GeometryError`, each read there) are the writer's refusals, in the recorded
/// words.
#[test]
fn a_geometry_refusal_carries_the_recorded_words() {
    let spec = TablesSpec::one_device(80);
    let refusal = |img: &[u8]| pmm::import_pm(img, &areas(&[(1, 0, &b"x"[..])]), &Options::default()).unwrap_err();
    let fault = |f: &dyn Fn(&mut [u8], &Tables)| refusal(&mcu_with_fault(&spec, f));
    let none = refusal(&vec![0u8; 0x1000]);
    assert_eq!(none, PmmRefusal::NoDirectory);
    assert_eq!(none.to_string(), "no PM type directory in this image");
    assert_eq!(
        fault(&|img, t| img[t.table_at..t.ids_at].fill(0)).to_string(),
        "no PMM page address table before the id list"
    );
    // the device record and its pad, 12 bytes from 0x8000, erased: the table is at 0x800C
    assert_eq!(
        fault(&|img, t| img[t.devices_at..t.table_at].fill(0)).to_string(),
        "no run of flash-device config records before the page table accounts for 103 pages (searched 64 bytes back \
         from 0x800C)"
    );
    assert_eq!(
        fault(&|img, t| img[t.sizes_at + 4..t.sizes_at + 8].copy_from_slice(&0x3FF1u32.to_be_bytes())).to_string(),
        "size class 1 = 16369 is not (sector - 14)"
    );
    // area 1 is category 2's, whose first page is 8: its class byte names no class of the five
    let class_off = PmmGeometry::from_image(&mcu_with(&spec)).unwrap().class_off;
    assert_eq!(
        fault(&|img, _| img[class_off + 8] = 5).to_string(),
        "the page-class table does not describe page 8"
    );
}

/// Plants an `ST_SW_TYPE_VALIDITY_TEST` self-test into `img`: the name, a test row pointing at a Thumb function whose
/// first instruction loads the expected string's address from a literal.
fn plant_sw_test(img: &mut [u8], text: &[u8]) {
    let name_at = 0x1_0000usize;
    img[name_at..name_at + 25].copy_from_slice(b"ST_SW_TYPE_VALIDITY_TEST\0");
    let str_at = 0x1_0040usize;
    img[str_at..str_at + 6].fill(0);
    img[str_at..str_at + text.len()].copy_from_slice(text);
    let fn_at = 0x1_0100usize;
    img[fn_at..fn_at + 2].copy_from_slice(&0x4800u16.wrapping_add(4).to_be_bytes()); // LDR r0, [pc, #16]
    let lit = ((BASE + fn_at as u32 + 4) & !3) + 16;
    let lit_at = (lit - BASE) as usize;
    img[lit_at..lit_at + 4].copy_from_slice(&(BASE + str_at as u32).to_be_bytes());
    let row = 0x1_0200usize;
    img[row..row + 4].copy_from_slice(&(BASE + fn_at as u32 + 1).to_be_bytes());
    img[row + 4..row + 8].copy_from_slice(&(BASE + name_at as u32).to_be_bytes());
}

#[test]
fn the_sw_type_record_replaces_the_pms() {
    let mut spec = TablesSpec::one_device(80);
    spec.types[3] = (4, 211, 18, 0, 1); // record 4: 18 sub-indices, category 1
    let mut img = mcu_with(&spec);
    plant_sw_test(&mut img, b"9999z");
    let found = find_sw_type(&img).unwrap();
    assert_eq!(found.text, "9999z");
    assert_eq!(found.test_fn, BASE + 0x1_0100);
    let w = pmm::import_pm(
        &img,
        &areas(&[(4, 15, b"from the pm"), (4, 3, b"S")]),
        &Options {
            sw_type: Some(SwType::Auto),
            ..Options::default()
        },
    )
    .unwrap();
    let rec = w.records.iter().find(|r| (r.id, r.sub) == (4, 15)).unwrap();
    let p = (rec.addr - w.base) as usize + 16;
    assert_eq!(&w.flat[p..p + 16], &pmm::sw_type_payload("9999z").unwrap());
    assert_eq!(rec.len, 16);
    let s = w.sw_type.as_ref().unwrap();
    assert_eq!(
        (s.text.as_str(), s.test_row, s.test_fn, s.literal, s.string_va),
        (
            "9999z",
            BASE + 0x1_0200,
            BASE + 0x1_0100,
            found.literal,
            BASE + 0x1_0040
        )
    );
    // the record's quota counts the SW type
    let e = pmm::import_pm(
        &img,
        &areas(&[(4, 0, &[0; 200])]),
        &Options {
            sw_type: Some(SwType::Text("7250i".into())),
            ..Options::default()
        },
    )
    .unwrap_err();
    assert_eq!(
        e.to_string(),
        "record 4: 216 B with the SW type exceeds the 211 B quota"
    );
}

#[test]
fn the_virgin_set() {
    // the never-erased ids of RH-20 04.08 with their quotas and counts, the rest category 2
    let never: [(u16, u32, u16, u8); 9] = [
        (1, 1378, 30, 0),
        (7, 84, 4, 0),
        (53, 14, 1, 0),
        (208, 40, 1, 0),
        (217, 32, 1, 0),
        (4, 207, 18, 1),
        (5, 78, 1, 1),
        (120, 1024, 7, 1),
        (218, 3, 2, 1),
    ];
    let mut types: Vec<(u16, u32, u16, u16, u8)> = never.iter().map(|(i, q, c, k)| (*i, *q, *c, 0, *k)).collect();
    types.extend((300..361).map(|id| (id, 100, 1, 0, 2))); // 71 types: the descriptors stay 4-aligned
    let img = mcu_with(&TablesSpec {
        types,
        ..TablesSpec::one_device(0)
    });
    let v = pmm::virgin(&img, &VirginIdentity::default(), &Options::default()).unwrap();
    let mut per_id: BTreeMap<u16, u32> = BTreeMap::new();
    for r in &v.records {
        *per_id.entry(r.id).or_default() += r.len;
    }
    for (id, q, _, _) in never {
        assert_eq!(per_id[&id], q, "record {id} uses its quota exactly");
    }
    assert_eq!(
        v.records.iter().filter(|r| r.id == 4).count(),
        19,
        "0..17 and the IMEI at 18"
    );
    assert_eq!(v.warnings[0].code, "W-SUBIDX");
    assert_eq!(
        v.warnings[0].message,
        "IMEI at record 4 sub 18, but the type directory declares count 18 (sub-indices 0..17)"
    );
    // the IMEI: 15 Luhn-valid digits and a NUL, built at run time
    let imei = v.records.iter().find(|r| (r.id, r.sub) == (4, 18)).unwrap();
    let p = (imei.addr - v.base) as usize + 16;
    let digits = &v.flat[p..p + 15];
    assert!(ngfxe_testkit::imei::is_luhn_valid(std::str::from_utf8(digits).unwrap()));
    assert_eq!(v.flat[p + 15], 0);
    assert_eq!(v.pages.len(), 4, "categories 0 and 1: a page and a spare each");
    assert_eq!(v.base, 0x01FF_0000);
}
