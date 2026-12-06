// SPDX-License-Identifier: MPL-2.0

//! The PMM geometry ([`PmmGeometry`]) read out of synthetic images (`ngfxe-testkit`'s tables, never cut from firmware):
//! the pages, devices, categories and class sizes as laid, a second device, and each [`GeometryError`] (no directory,
//! no page table, no device records, a class size that is not a sector less 14, a page the tables do not describe). The
//! PMM writer's words for each are `ngfxe-fw-write`'s `tests/pmm.rs`.

use ngfxe_fw_mcu::pmdir::{GeometryError, PmmGeometry};
use ngfxe_testkit::synth::mcu::{McuSpec, image};
use ngfxe_testkit::synth::pmm::{DeviceSpec, Tables, TablesSpec, lay_tables};

/// A synthetic MCU image with `spec`'s tables at `0x8000`, and where they went.
fn laid(spec: &TablesSpec) -> (Vec<u8>, Tables) {
    let mut img = image(&McuSpec {
        len: 0x2_0000,
        ..McuSpec::typical(11)
    });
    let t = lay_tables(&mut img, 0x8000, spec);
    (img, t)
}

#[test]
fn the_geometry_as_read_out_of_the_image() {
    let (img, _) = laid(&TablesSpec::one_device(80));
    let g = PmmGeometry::from_image(&img).unwrap();
    assert_eq!(g.pages.len(), 103);
    assert_eq!(g.devices.len(), 1);
    assert_eq!(g.categories(), [(0, 2), (2, 6), (8, 95)]);
    assert_eq!(g.rec_id_max, 80);
    assert_eq!(g.page_size(0).unwrap(), 0x1FF2);
    assert_eq!(g.page_size(8).unwrap(), 0xFFF2);
    assert_eq!(g.page_addr(8).unwrap(), 0x01A0_0000);
    assert_eq!(g.category_pages(1), (2..8).collect::<Vec<_>>());
    // two devices, flush: device 0 is used
    let (img2, _) = laid(&TablesSpec {
        devices: vec![
            DeviceSpec {
                cat0: 2,
                cat1: 6,
                cat2: 95,
                cat3: None,
                class: 5,
            },
            DeviceSpec {
                cat0: 2,
                cat1: 2,
                cat2: 95,
                cat3: None,
                class: 6,
            },
        ],
        pad: false,
        ..TablesSpec::one_device(80)
    });
    let g2 = PmmGeometry::from_image(&img2).unwrap();
    assert_eq!((g2.pages.len(), g2.devices.len(), g2.devices[0].n_pages), (202, 2, 103));
}

#[test]
fn each_fault_of_the_tables_is_its_error() {
    let spec = TablesSpec::one_device(80);
    let read = |fault: &dyn Fn(&mut Vec<u8>, &Tables)| {
        let (mut img, t) = laid(&spec);
        fault(&mut img, &t);
        PmmGeometry::from_image(&img)
    };
    assert_eq!(
        PmmGeometry::from_image(&vec![0u8; 0x1000]),
        Err(GeometryError::NoDirectory)
    );
    // the page table erased: the directory is found, no page address runs back from its id list
    assert_eq!(
        read(&|img, t| img[t.table_at..t.ids_at].fill(0)),
        Err(GeometryError::NoPageTable)
    );
    // the device records erased: nothing in the 64 bytes before the table accounts for its 103 pages
    let (_, t) = laid(&spec);
    assert_eq!(
        read(&|img, t| img[t.devices_at..t.table_at].fill(0)),
        Err(GeometryError::NoDevices {
            n_pages: 103,
            window: 64,
            table_off: t.table_at,
        })
    );
    // class 1's size one short of a 16 KiB sector less 14
    assert_eq!(
        read(&|img, t| img[t.sizes_at + 4..t.sizes_at + 8].copy_from_slice(&0x3FF1u32.to_be_bytes())),
        Err(GeometryError::SizeClass { class: 1, size: 0x3FF1 })
    );
    // page 8's class byte names no class of the five; page 103 is past the table
    let (mut img, _) = laid(&spec);
    let at = PmmGeometry::from_image(&img).unwrap().class_off + 8;
    img[at] = 5;
    let g = PmmGeometry::from_image(&img).unwrap();
    assert_eq!(g.page_size(8), Err(GeometryError::PageClass { page: 8 }));
    assert_eq!(g.page_size(103), Err(GeometryError::PageClass { page: 103 }));
    assert_eq!(g.page_addr(103), Err(GeometryError::PageClass { page: 103 }));
}
