// SPDX-License-Identifier: MPL-2.0

//! The `space` section (version 1): a round trip into a twin view saves back identically and restores RAM, region
//! kinds, writability, wait states, counters and the unmapped table; a machine laid out differently is refused by its
//! facts.

use ngfxe_emu_bus::{Backing, Bus, DevId, DeviceSet, NoObserver, Region, SpaceState, Stores, View, kind, widths};
use ngfxe_emu_core::{
    Access, AccessCtx, BusChange, Ctx, Effects, FaultPolicy, NetId, RegionId, RegionKind, ResultCode, Time, ViewId,
};
use ngfxe_emu_state::{load, save};

struct NoDevs;

impl DeviceSet for NoDevs {
    fn read(&mut self, _: DevId, _: &Access, _: &mut Stores, _: &mut Effects) -> u32 {
        0x5A
    }
    fn write(&mut self, _: DevId, _: &Access, _: u32, _: &mut Stores, _: &mut Effects) {}
    fn raise(&mut self, _: NetId) {}
    fn lower(&mut self, _: NetId) {}
}

struct Machine {
    views: [View; 1],
    stores: Stores,
    ctx: Ctx,
}

impl Machine {
    fn bus<'a>(&'a mut self, devs: &'a mut NoDevs, obs: &'a mut NoObserver) -> Bus<'a, NoDevs, NoObserver> {
        Bus {
            views: &mut self.views,
            view: 0,
            stores: &mut self.stores,
            devs,
            ctx: &mut self.ctx,
            obs,
        }
    }
    fn state(&mut self) -> SpaceState<'_> {
        SpaceState {
            view: &mut self.views[0],
            stores: &mut self.stores,
        }
    }
}

fn machine(extra: bool) -> Machine {
    let mut stores = Stores::new();
    let ram = stores.add_zeroed("ram", 0x1_0000);
    let rom = stores.add_zeroed("rom", 0x2000);
    let mut v = View::new(ViewId(0));
    v.add(
        Region {
            exec_ok: true,
            backing: Some(Backing { store: ram, offset: 0 }),
            ..Region::new("ram", 0, 0x1_0000, kind::RAM)
        },
        &stores,
    )
    .unwrap();
    v.add(
        Region {
            writable: false,
            exec_ok: true,
            backing: Some(Backing { store: rom, offset: 0 }),
            ..Region::new("rom", 0x0084_0000, 0x2000, kind::ROM)
        },
        &stores,
    )
    .unwrap();
    v.add(
        Region {
            widths: widths::W16,
            dev: Some(DevId(0)),
            ..Region::new("mmio", 0x0600_0000, 0x100, kind::MMIO)
        },
        &stores,
    )
    .unwrap();
    v.add(
        Region {
            alias_delta: -0x0084_0000,
            writable: false,
            ..Region::new("alias", 0x0900_0000, 0x2000, kind::ROM)
        },
        &stores,
    )
    .unwrap();
    if extra {
        let s = stores.add_zeroed("extra", 0x1000);
        v.add(
            Region {
                backing: Some(Backing { store: s, offset: 0 }),
                ..Region::new("extra", 0x0010_0000, 0x1000, kind::RAM)
            },
            &stores,
        )
        .unwrap();
    }
    let mut ctx = Ctx::new("space");
    ctx.fx.set_fault_policy(FaultPolicy::Zero);
    Machine {
        views: [v],
        stores,
        ctx,
    }
}

#[test]
fn a_space_round_trips_into_a_twin() {
    let mut a = machine(false);
    let ac = AccessCtx::harness(Time(0));
    let (mut d, mut o) = (NoDevs, NoObserver);
    {
        let mut b = a.bus(&mut d, &mut o);
        for i in 0..64u32 {
            b.write32(&ac, 0x1000 + i * 4, i * 0x0101_0101);
        }
        let _ = b.read16(&ac, 0x0600_0002);
        let _ = b.read32(&ac, 0x0200_0000); // unmapped, recorded
        b.write8(&ac, 0x0084_0000, 1); // a ROM write: faulted, recorded
        let _ = b.read32(&ac, 0x0900_0010); // the alias reads through
    }
    // a device changed a region's kind, writability and wait states (the NOR's attach does all three)
    for c in [
        BusChange::RegionKind {
            view: ViewId(0),
            region: RegionId(1),
            kind: kind::MMIO,
        },
        BusChange::RegionWritable {
            view: ViewId(0),
            region: RegionId(1),
            writable: true,
        },
        BusChange::RegionWaitStates {
            view: ViewId(0),
            region: RegionId(1),
            ws: [[1, 2], [3, 4]],
        },
    ] {
        a.views[0].apply(&c);
    }
    let s = save("space", &mut a.state()).unwrap();
    let mut b = machine(false);
    load("space", &mut b.state(), &s).unwrap();
    assert_eq!(save("space", &mut b.state()).unwrap(), s, "the twin saves identically");
    assert_eq!(
        b.stores.bytes(ngfxe_emu_core::StoreId(0)),
        a.stores.bytes(ngfxe_emu_core::StoreId(0))
    );
    assert_eq!(b.views[0].counters(), a.views[0].counters());
    assert_eq!(b.views[0].unmapped_sites(), a.views[0].unmapped_sites());
    let r = b.views[0].region(1).unwrap();
    assert_eq!((r.kind, r.writable, r.ws), (kind::MMIO, true, [[1, 2], [3, 4]]));
    // the ROM's contents are its owner's to save, not the space's: only RAM is in the section
    let ram_only = 8 + 4 * (8 + 8 + 1 + 8 + 8 + 1 + 4 + 8 + 1) + 0x1_0000 + 4 * 8 + 16 * 28 + 8;
    assert_eq!(s.len(), ram_only);
}

/// The kind is a number on the wire: one this build names no constant for loads, and saves back as the same byte.
#[test]
fn a_kind_this_build_does_not_name_round_trips() {
    let unnamed = RegionKind(0xEE);
    let mut a = machine(false);
    a.views[0].region_mut(1).unwrap().kind = unnamed;
    let s = save("space", &mut a.state()).unwrap();
    let mut b = machine(false);
    load("space", &mut b.state(), &s).unwrap();
    assert_eq!(b.views[0].region(1).unwrap().kind, unnamed);
    assert_eq!(save("space", &mut b.state()).unwrap(), s);
}

#[test]
fn a_machine_laid_out_differently_is_refused() {
    let mut a = machine(false);
    let s = save("space", &mut a.state()).unwrap();
    let mut b = machine(true);
    let e = load("space", &mut b.state(), &s).unwrap_err();
    assert_eq!(e.code, ResultCode::ErrMismatch);
    assert_eq!(
        e.why,
        "space: the number of regions is 4 (0x4) in the snapshot and 5 (0x5) in this machine"
    );
    // a region the snapshot holds as RAM with no backing here
    let mut c = machine(false);
    c.views[0].region_mut(0).unwrap().backing = None;
    let e = load("space", &mut c.state(), &s).unwrap_err();
    assert_eq!(
        (e.code, e.why.as_str()),
        (
            ResultCode::ErrMismatch,
            "region ram holds RAM in the snapshot and has no backing here"
        )
    );
    // a bad unmapped-site count is a refusal, never an index past the table
    let mut bad = s.clone();
    let at = bad.len() - 8;
    bad[at..at + 4].copy_from_slice(&17u32.to_le_bytes());
    let e = load("space", &mut machine(false).state(), &bad).unwrap_err();
    assert_eq!(e.code, ResultCode::ErrFormat);
}
