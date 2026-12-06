// SPDX-License-Identifier: MPL-2.0

//! A view over an arena: the plain path reads and writes a member through its owner's box, its region resolved once,
//! and answers as the store would: the store's bytes, a write marked in the member's dirty map and watches, 0 past the
//! store's end, and a remap or changed wiring resolved again.

use ngfxe_device_bench::NoDevices;
use ngfxe_emu_bus::{Backing, Bus, NoObserver, Region, Stores, View, kind};
use ngfxe_emu_core::{AccessCtx, BusChange, Ctx, RegionId, Time, ViewId, Width};

/// An owner of 64 KiB and a member of 8 KiB behind it in one arena, a view with a region over each.
fn arena_view() -> (Stores, View, [ngfxe_emu_core::StoreId; 2]) {
    let mut s = Stores::new();
    let nor = s.add("nor", (0..0x1_0000u32).map(|i| i as u8).collect());
    let ram = s.add_zeroed("ram", 0x2000);
    s.track_dirty(ram, 12);
    s.watch(ram, 0x1000, 0x10);
    s.make_arena(nor, &[ram]).expect("an arena");
    let mut v = View::new(ViewId(0));
    v.add(
        Region {
            backing: Some(Backing { store: nor, offset: 0 }),
            writable: false,
            ..Region::new("nor", 0x0100_0000, 0x1_0000, kind::FLASH)
        },
        &s,
    )
    .expect("the owning store's region");
    v.add(
        Region {
            backing: Some(Backing { store: ram, offset: 0 }),
            ..Region::new("ram", 0x0200_0000, 0x2000, kind::RAM)
        },
        &s,
    )
    .expect("the member's region");
    (s, v, [nor, ram])
}

#[test]
fn a_member_is_read_and_written_through_its_owners_box() {
    let (mut s, mut v, [nor, ram]) = arena_view();
    assert_eq!(
        v.read_plain(&s, 0x0100_0004, Width::W32),
        Some(0x0405_0607),
        "the owning store's own bytes"
    );
    assert!(v.write_plain(&mut s, 0x0200_1008, Width::W16, 0xBEEF));
    assert_eq!(
        &s.bytes(ram)[0x1008..0x100A],
        &[0xBE, 0xEF],
        "the member's bytes as the store holds them"
    );
    assert_eq!(v.read_plain(&s, 0x0200_1008, Width::W16), Some(0xBEEF));
    assert_eq!(
        s.dirty(ram).expect("tracked").chunks().collect::<Vec<_>>(),
        [1],
        "the member's dirty map"
    );
    let mut hits = Vec::new();
    s.take_hits(|h| hits.push(h));
    assert_eq!(hits, [(ram, 0x1008, 2)], "the member's watch");
    assert_eq!(&s.bytes(nor)[..4], &[0, 1, 2, 3], "the owning store untouched");
}

#[test]
fn a_remap_and_a_changed_wiring_are_resolved_again() {
    let (mut s, mut v, [nor, ram]) = arena_view();
    s.bytes_mut(ram)[0x1FFC..].copy_from_slice(&[9, 8, 7, 6]);
    s.bytes_mut(ram)[..2].copy_from_slice(&[5, 5]);
    // the member's region moved onto the owning store's last 8 KiB: its bytes, not the member's
    v.apply(&BusChange::Remap {
        view: ViewId(0),
        region: RegionId(1),
        store: nor,
        offset: 0xE000,
    });
    assert_eq!(
        v.read_plain(&s, 0x0200_0000, Width::W16),
        Some(0x0001),
        "the owning store's bytes 0xE000-0xE001"
    );
    // past the store's end (the owning store's last word reaches no further): 0, as the full path answers
    v.apply(&BusChange::Remap {
        view: ViewId(0),
        region: RegionId(1),
        store: nor,
        offset: 0xFFFE,
    });
    assert_eq!(
        v.read_plain(&s, 0x0200_0002, Width::W16),
        Some(0),
        "past the owning store's own part: 0, not the member's 5, 5 behind it"
    );
    // the wiring changed at build: back to the member
    v.region_mut(1).expect("the region").backing = Some(Backing { store: ram, offset: 0 });
    assert_eq!(v.read_plain(&s, 0x0200_1FFC, Width::W32), Some(0x0908_0706));
}

/// The bus's full path (a DMA's, a runner's access) reads and writes a member through its owner's box too, the
/// member's dirty map and watch marked as the plain path marks them.
#[test]
fn the_full_path_reaches_a_member_through_its_owners_box() {
    let (mut s, v, [nor, ram]) = arena_view();
    let mut views = [v];
    let mut ctx = Ctx::new("arena");
    let (mut d, mut o) = (NoDevices, NoObserver);
    let ac = AccessCtx::harness(Time(0));
    let mut b = Bus {
        views: &mut views,
        view: 0,
        stores: &mut s,
        devs: &mut d,
        ctx: &mut ctx,
        obs: &mut o,
    };
    b.write32(&ac, 0x0200_1004, 0x1122_3344);
    assert_eq!(b.read32(&ac, 0x0200_1004), 0x1122_3344);
    assert_eq!(b.read16(&ac, 0x0100_0010), 0x1011, "the owning store's own bytes");
    assert_eq!(&s.bytes(ram)[0x1004..0x1008], &[0x11, 0x22, 0x33, 0x44]);
    let mut hits = Vec::new();
    s.take_hits(|h| hits.push(h));
    assert_eq!(hits, [(ram, 0x1004, 4)], "the member's watch");
    assert_eq!(
        &s.bytes(nor)[0x1004..0x1008],
        &[4, 5, 6, 7],
        "the owning store untouched"
    );
}

/// A store outside any arena answers as the store does whatever happens to its bytes: lent, its region reads 0; put
/// back, its bytes again, even when resolved while lent.
#[test]
fn a_store_outside_the_arena_keeps_its_own_end() {
    let mut s = Stores::new();
    let iram = s.add("iram", (0..0x100u32).map(|i| i as u8).collect());
    let mut v = View::new(ViewId(0));
    v.add(
        Region {
            backing: Some(Backing { store: iram, offset: 0 }),
            ..Region::new("iram", 0x1000, 0x100, kind::RAM)
        },
        &s,
    )
    .expect("the region");
    assert_eq!(v.read_plain(&s, 0x1010, Width::W16), Some(0x1011));
    let lent = s.lend(iram);
    assert_eq!(v.read_plain(&s, 0x1010, Width::W16), Some(0), "lent: empty, 0");
    // its wiring changed while lent: resolved again then
    v.region_mut(0).expect("the region").backing = Some(Backing { store: iram, offset: 0 });
    assert_eq!(v.read_plain(&s, 0x1010, Width::W16), Some(0));
    s.put_back(iram, lent);
    assert_eq!(
        v.read_plain(&s, 0x10FE, Width::W16),
        Some(0xFEFF),
        "put back: its bytes to its end"
    );
}
