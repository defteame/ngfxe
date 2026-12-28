// SPDX-License-Identifier: MPL-2.0

//! The PMM geometry ([`PmmGeometry`]) read out of synthetic images (`ngfxe-testkit`'s tables, never cut from firmware):
//! the pages, devices, categories and class sizes as laid, a second device, the fitted flash's device, the four class
//! sizes of a flash with no 128 KiB sector, and each [`GeometryError`] (no directory, no page table, no device records, a class size that is not
//! a sector less 14, a page the tables do not describe). The PMM writer's words for each are `ngfxe-fw-write`'s
//! `tests/pmm.rs`.

use ngfxe_bytes::endian::Order;
use ngfxe_fw_mcu::pmdir::{GeometryError, PmmGeometry, link_base};
use ngfxe_testkit::synth::little;
use ngfxe_testkit::synth::mcu::{McuSpec, image};
use ngfxe_testkit::synth::phone::{self, PhoneSpec};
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

/// The 3100's 03.10 shape: two devices of the same 31 pages, an unterminated list, and the class sizes of 8 to 64 KiB
/// sectors alone (its flash has no 128 KiB sector), the word after them no class size.
#[test]
fn four_class_sizes_where_the_flash_has_no_128_kib_sector() {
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
    let (mut img, t) = laid(&spec);
    img[t.sizes_at + 16..t.sizes_at + 20].copy_from_slice(&0x5A5A_5A5Au32.to_be_bytes());
    let g = PmmGeometry::from_image(&img).unwrap();
    assert_eq!((g.pages.len(), g.devices.len(), g.devices[0].n_pages), (62, 2, 31));
    assert_eq!((g.directory.len(), g.rec_id_max), (118, 117));
    assert_eq!(g.categories(), [(0, 2), (2, 6), (8, 23)]);
    assert_eq!(g.class_size, [0x1FF2, 0x3FF2, 0x7FF2, 0xFFF2]);
    assert_eq!((g.page_size(0).unwrap(), g.page_size(8).unwrap()), (0x1FF2, 0xFFF2));
    // a page of class 4 needs the fifth size: the word after the four is refused as one
    img[g.class_off + 8] = 4;
    assert_eq!(
        PmmGeometry::from_image(&img),
        Err(GeometryError::SizeClass {
            class: 4,
            size: 0x5A5A_5A5A
        })
    );
    // the five sizes are read as before
    let (img, _) = laid(&spec);
    assert_eq!(PmmGeometry::from_image(&img).unwrap().class_size.len(), 5);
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

/// An image that names two flashes: the store lies in device 0's pages until the fitted flash is named, then in its own.
#[test]
fn the_fitted_flash_s_device_is_taken() {
    let (mut img, t) = laid(&two_flashes());
    lay_small_flash(&mut img, &t);
    let g = PmmGeometry::from_image(&img).unwrap();
    assert_eq!((g.directory.len(), g.pages.len(), g.devices.len()), (33, 40, 2));
    assert_eq!((g.device, g.category_pages(1)), (0, (2..8).collect::<Vec<_>>()));
    // the whole flash: 58 sectors of 64 KiB below the pages, then its own
    let flash: Vec<(u32, u32)> = (0..58)
        .map(|k| (0x0100_0000 + 0x1_0000 * k, 0x1_0000))
        .chain(small_flash())
        .collect();
    let f = g.clone().fitted(&flash).unwrap();
    assert_eq!((f.device, f.categories()), (1, &[(0u8, 2u8), (2, 2), (4, 5)][..]));
    let pages = |cat| -> Vec<u32> {
        let of = f.category_pages(cat);
        of.iter().map(|&p| f.page_addr(p).unwrap()).collect()
    };
    assert_eq!(pages(0), [0x013F_8000, 0x013F_C000]);
    assert_eq!(pages(1), [0x013F_0000, 0x013F_4000]);
    assert_eq!(pages(2), (0..5).map(|k| 0x013A_0000 + 0x1_0000 * k).collect::<Vec<_>>());
    // a flash of 8 KiB sectors at that top is neither's
    let other: Vec<(u32, u32)> = (0..8).map(|k| (0x013F_0000 + 0x2000 * k, 0x2000)).collect();
    assert_eq!(g.fitted(&other), Err(GeometryError::NotFitted { devices: 2 }));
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

/// A little-endian image's tables (the 6230's shape: the same ones, each number turned, the pages' addresses from 0) read
/// as the big-endian image's; read in the other order there is no directory.
#[test]
fn a_little_endian_image_s_tables_read_the_same() {
    let nor = little::image(&PhoneSpec::default(), &[]);
    let little = PmmGeometry::from_image_in(Order::Little, &nor[..0x2_0000]).unwrap();
    let big = PmmGeometry::from_image(&phone::mcu()).unwrap();
    let from_0: Vec<u32> = big.pages.iter().map(|p| p - link_base(Order::Big)).collect();
    assert_eq!((little.order, big.order), (Order::Little, Order::Big));
    assert_eq!(little.pages, from_0);
    assert_eq!(little.directory, big.directory);
    assert_eq!(little.devices, big.devices);
    assert_eq!(
        (&little.page_class, &little.class_size),
        (&big.page_class, &big.class_size)
    );
    assert_eq!(
        PmmGeometry::from_image(&nor[..0x2_0000]),
        Err(GeometryError::NoDirectory)
    );
    assert_eq!(
        PmmGeometry::from_image_in(Order::Little, &phone::mcu()),
        Err(GeometryError::NoDirectory)
    );
}
