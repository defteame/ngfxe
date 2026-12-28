// SPDX-License-Identifier: MPL-2.0

//! The static die on synthetic inputs (`ngfxe-testkit`'s builders): the assembly (MCU runs with the hole left erased,
//! the window at its base, the PMM pages at their addresses, `0xFF` everywhere else, the size from the page table),
//! every check passing on a good build and each required check refusing its own fault; and where the laid die coincides
//! with it (the MCU's image, the window, the flat PMM at its base: the measured static die's case, `tests/corpus.rs`).

use ngfxe_fw_core::Verdict;
use ngfxe_fw_mcu::pmdir::PmmGeometry;
use ngfxe_fw_write::die::{self, DieCheck, DieSize, DieSpec, McuInput, SizeBasis, UnitData, WindowInput, WindowMode};
use ngfxe_fw_write::lay::{DieBoard, Spec, lay};
use ngfxe_fw_write::layout::Nor;
use ngfxe_fw_write::pmm::{self, Options, PmAreas};
use ngfxe_testkit::reference::mcu_checksum;
use ngfxe_testkit::synth::die::{MCU_AREAS, PPM_AREAS, RUNS, WINDOW_BASE, mcu, ppm};
use ngfxe_testkit::synth::mcu::{BASE, McuSpec, image};
use ngfxe_testkit::synth::pmm::{TablesSpec, lay_tables};
use ngfxe_testkit::synth::ppm::{WindowSpec, window};

fn spec<'a>(mcu: &'a [u8], win: &'a [u8], pmm: Option<&'a pmm::Written>) -> DieSpec<'a> {
    DieSpec {
        base: BASE,
        size: DieSize::Auto,
        mcu: McuInput {
            plain: mcu,
            runs: Some(&RUNS),
            erase_areas: Some(&MCU_AREAS),
        },
        window: Some(WindowInput {
            bytes: win,
            base: WINDOW_BASE,
            erase_areas: Some(&PPM_AREAS),
            mode: WindowMode::Ppm,
        }),
        pmm,
        unit: UnitData::default(),
        blobs: &[],
    }
}

fn written(mcu: &[u8]) -> pmm::Written {
    let mut areas: PmAreas<'_> = PmAreas::new();
    areas.entry(3).or_default().insert(0, b"abc");
    areas.entry(1).or_default().insert(0, b"q");
    pmm::import_pm(mcu, &areas, &Options::default()).unwrap()
}

fn failed(r: &die::AssemblyRefused) -> Vec<&'static str> {
    r.failures().map(|c| c.id).collect()
}

#[test]
fn a_good_die_passes_every_check_and_is_the_laid_die() {
    let m = mcu();
    let w = ppm();
    let p = written(&m);
    let d = die::assemble(&spec(&m, &w, Some(&p))).unwrap();
    assert_eq!(
        d.image.len(),
        0x0100_0000,
        "the page table's top page ends at 0x02000000"
    );
    assert_eq!(d.size_basis, SizeBasis::PmmPageTable);
    for c in &d.checks {
        assert_ne!(c.verdict, Verdict::Fail, "{}: {}", c.id, c.detail);
    }
    assert_eq!(d.checks.iter().map(|c| c.id).collect::<Vec<_>>().len(), 12);
    assert!(d.image[0x2C..0x64].iter().all(|b| *b == 0xFF), "the hole");
    assert_eq!(&d.image[..0x2C], &m[..0x2C]);
    assert_eq!(&d.image[0x80_0000..0x80_0000 + w.len()], &w[..]);
    assert!(d.image[0x80_0000 + w.len()..0xA0_0000].iter().all(|b| *b == 0xFF));
    // the laid die of the same inputs: `--firmware mcu --ppm win --pmm flat --pmm-base <its base>`
    let board = DieBoard {
        id: "synthetic",
        nor: Nor {
            base: BASE,
            size: 0x0100_0000,
        },
    };
    let laid = lay(
        &board,
        &Spec {
            pmm_base: p.base,
            ..Spec::firmware("mcu", &m).with_ppm("win", &w).with_pmm("pmm", &p.flat)
        },
    )
    .unwrap();
    assert!(laid.die == d.image, "the static die is the laid die");
}

#[test]
fn each_required_check_refuses_its_fault() {
    let m = mcu();
    let w = ppm();
    let p = written(&m);
    // `size`: an explicit size short of the window
    let s = DieSpec {
        size: DieSize::Explicit(0x40_0000),
        ..spec(&m, &w, None)
    };
    assert_eq!(failed(&die::assemble(&s).unwrap_err()), ["size"]);
    // `erase-areas`: no erase areas; the window outside its container's
    let s = DieSpec {
        mcu: McuInput {
            erase_areas: None,
            ..spec(&m, &w, None).mcu
        },
        ..spec(&m, &w, None)
    };
    assert_eq!(failed(&die::assemble(&s).unwrap_err()), ["erase-areas"]);
    let s = DieSpec {
        window: Some(WindowInput {
            erase_areas: Some(&[(0x0180_0000, 0x0180_000F)]),
            ..spec(&m, &w, None).window.unwrap()
        }),
        ..spec(&m, &w, None)
    };
    assert_eq!(failed(&die::assemble(&s).unwrap_err()), ["erase-areas"]);
    // `hole`: a flat image without its run map
    let s = DieSpec {
        mcu: McuInput {
            runs: None,
            ..spec(&m, &w, None).mcu
        },
        ..spec(&m, &w, None)
    };
    assert_eq!(failed(&die::assemble(&s).unwrap_err()), ["hole"]);
    // `plaintext-guard`, `checksum`, `entry`: not a decrypted image
    let mut bad = m.clone();
    bad[0x28..0x2C].copy_from_slice(b"KaeP");
    let r = die::assemble(&spec(&bad, &w, None)).unwrap_err();
    assert_eq!(failed(&r), ["plaintext-guard"], "the checksum starts at +0x100");
    let mut bad = m.clone();
    bad[0x100] = 0xE1;
    assert_eq!(
        failed(&die::assemble(&spec(&bad, &w, None)).unwrap_err()),
        ["plaintext-guard", "checksum", "entry"]
    );
    // `window`: a container, not a window; a window away from +0x8C
    let s = DieSpec {
        window: Some(WindowInput {
            bytes: b"\xA2\x00\x00\x00\x10not a window",
            ..spec(&m, &w, None).window.unwrap()
        }),
        ..spec(&m, &w, None)
    };
    assert_eq!(failed(&die::assemble(&s).unwrap_err()), ["window"]);
    let s = DieSpec {
        window: Some(WindowInput {
            base: 0x0190_0000,
            erase_areas: Some(&PPM_AREAS),
            ..spec(&m, &w, None).window.unwrap()
        }),
        ..spec(&m, &w, None)
    };
    assert_eq!(failed(&die::assemble(&s).unwrap_err()), ["window"]);
    // `overlap`: a blob over programmed bytes; one into erased bytes is laid
    let blob: [(u32, &[u8]); 1] = [(0x0180_0000, b"XX")];
    let s = DieSpec {
        blobs: &blob,
        ..spec(&m, &w, Some(&p))
    };
    assert_eq!(failed(&die::assemble(&s).unwrap_err()), ["overlap"]);
    let blob: [(u32, &[u8]); 1] = [(0x0190_0000, b"XX")];
    let d = die::assemble(&DieSpec {
        blobs: &blob,
        ..spec(&m, &w, Some(&p))
    })
    .unwrap();
    assert_eq!(&d.image[0x90_0000..0x90_0002], b"XX");
    // `unit-data` and the hole: unit data only with the allow flag
    let faid = [0x42u8; 14];
    let s = DieSpec {
        unit: UnitData {
            faid: Some(&faid),
            pm208: None,
            allow: false,
        },
        ..spec(&m, &w, None)
    };
    assert_eq!(failed(&die::assemble(&s).unwrap_err()), ["unit-data"]);
    let d = die::assemble(&DieSpec {
        unit: UnitData {
            faid: Some(&faid),
            pm208: None,
            allow: true,
        },
        ..spec(&m, &w, None)
    })
    .unwrap();
    assert_eq!(&d.image[0x2C..0x3A], &faid);
    // `pairing` is advisory: a PPM of another build still builds
    let other = window(&WindowSpec {
        banner: b"V y1.00\n02-02-02\nYY-1".to_vec(),
        ..WindowSpec::ppm(Vec::new())
    });
    let d = die::assemble(&spec(&m, &other, None)).unwrap();
    let pairing = d.checks.iter().find(|c| c.id == "pairing").unwrap();
    assert_eq!(pairing.verdict, Verdict::Fail);
    assert!(!pairing.required);
}

/// No PMM page table (`size`'s second basis): the size is the power of two from the base that holds the
/// containers' erase areas; without them, nothing sizes the die.
#[test]
fn a_die_without_a_page_table_is_sized_by_its_containers_areas() {
    let w = ppm();
    let mut m = mcu();
    // the PM type directory's id list gone: no geometry, no page table (the MCU's checksum is not the check here)
    let g = PmmGeometry::from_image(&m).unwrap();
    m[g.directory.ids_at..g.directory.ids_at + 2].copy_from_slice(&[0xFF, 0xFF]);
    assert!(PmmGeometry::from_image(&m).is_err());
    let s = spec(&m, &w, None);
    let d = die::assemble(&s);
    let checks = match &d {
        Ok(d) => &d.checks,
        Err(r) => &r.checks,
    };
    let dc01 = checks.iter().find(|c| c.id == "size").unwrap();
    assert_eq!(dc01.verdict, Verdict::Pass, "{}", dc01.detail);
    assert!(dc01.detail.contains("the containers' erase areas"), "{}", dc01.detail);
    if let Ok(d) = d {
        assert_eq!((d.image.len(), d.size_basis), (0x0100_0000, SizeBasis::Areas));
    }
    let none = DieSpec {
        mcu: McuInput {
            erase_areas: None,
            ..s.mcu
        },
        window: None,
        ..s
    };
    let r = die::assemble(&none).unwrap_err();
    assert!(failed(&r).contains(&"size"));
}

/// [`mcu`] with two flashes in its tables, the second one's pages `lower` bytes below the first one's.
fn two_flashes(lower: u32) -> Vec<u8> {
    let mut img = image(&McuSpec {
        len: 0x2_0000,
        ..McuSpec::typical(21)
    });
    let one = TablesSpec::one_device(80);
    let spec = TablesSpec {
        devices: [one.devices.clone(), one.devices.clone()].concat(),
        ..one
    };
    let t = lay_tables(&mut img, 0x8000, &spec);
    for (k, page) in t.pages.iter().enumerate().skip(t.pages.len() / 2) {
        img[t.table_at + 4 * k..][..4].copy_from_slice(&(page - lower).to_be_bytes());
    }
    let sum = mcu_checksum(&img);
    img[0x26..0x28].copy_from_slice(&sum.to_be_bytes());
    img
}

/// `size` where the image names more than one flash: the page table's where they end at one address; where they do not,
/// the containers' erase areas', and without those the size has to be given.
#[test]
fn flashes_that_end_at_different_addresses_do_not_size_the_die() {
    let w = ppm();
    let same = two_flashes(0);
    let g = PmmGeometry::from_image(&same).unwrap();
    assert_eq!(
        (g.devices.len(), g.end_of(0), g.end_of(1), g.end_of(2)),
        (2, Some(0x0200_0000), Some(0x0200_0000), None)
    );
    let d = die::assemble(&spec(&same, &w, None)).unwrap();
    assert_eq!((d.image.len(), d.size_basis), (0x0100_0000, SizeBasis::PmmPageTable));

    let m = two_flashes(0x80_0000);
    let g = PmmGeometry::from_image(&m).unwrap();
    assert_eq!((g.end_of(0), g.end_of(1)), (Some(0x0200_0000), Some(0x0180_0000)));
    // the containers' areas: a flash of 8 MiB, no window
    let s = DieSpec {
        window: None,
        ..spec(&m, &w, None)
    };
    let said = |r: &[DieCheck]| r.iter().find(|c| c.id == "size").unwrap().detail.clone();
    let areas = match die::assemble(&s) {
        Ok(d) => {
            assert_eq!((d.image.len(), d.size_basis), (0x80_0000, SizeBasis::Areas));
            said(&d.checks)
        }
        Err(r) => {
            assert!(!failed(&r).contains(&"size"), "{r}");
            said(&r.checks)
        }
    };
    assert_eq!(
        areas,
        "8388608 B at base 0x01000000: the image names flashes of different sizes; the power of two that holds the \
         containers' erase areas"
    );
    let none = DieSpec {
        mcu: McuInput {
            erase_areas: None,
            ..s.mcu
        },
        ..s
    };
    let r = die::assemble(&none).unwrap_err();
    assert!(failed(&r).contains(&"size"));
    assert_eq!(
        said(&r.checks),
        "the image names flashes of different sizes: give the size"
    );
}
