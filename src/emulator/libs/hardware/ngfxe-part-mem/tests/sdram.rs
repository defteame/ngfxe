// SPDX-License-Identifier: MPL-2.0

//! The SDRAM on the bus: TIKU's 8 MiB die at `0x0A000000` as a plain store. Nothing aliases inside it, every width
//! works, it is fetchable, and an access just past it is unmapped, never a wrap onto its start.

use ngfxe_device_bench::NoDevices;
use ngfxe_emu_bus::{Bus, NoObserver, Stores, View};
use ngfxe_emu_core::{AccessCtx, Ctx, FaultPolicy, Time, ViewId};
use ngfxe_part_mem::sdram::Sdram;

/// TIKU's SDRAM: 64 Mbit, 4M × 16 \[C\], at the base the firmware links it to \[C\].
const SDRAM: Sdram = Sdram::new("sdram", 0x0080_0000);
const BASE: u32 = 0x0A00_0000;

struct Fx {
    views: [View; 1],
    stores: Stores,
    ctx: Ctx,
    devs: NoDevices,
    obs: NoObserver,
}

impl Fx {
    fn new() -> Fx {
        let mut views = [View::new(ViewId(0))];
        let mut stores = Stores::new();
        let mut ctx = Ctx::new("sdram");
        // an access past the die is counted and answered with zeros, not a stop
        ctx.fx.set_fault_policy(FaultPolicy::Zero);
        let store = SDRAM.add_store(&mut stores);
        views[0].add(SDRAM.region(BASE, store, true), &stores).unwrap();
        Fx {
            views,
            stores,
            ctx,
            devs: NoDevices,
            obs: NoObserver,
        }
    }

    fn bus(&mut self) -> Bus<'_, NoDevices, NoObserver> {
        Bus {
            views: &mut self.views,
            view: 0,
            stores: &mut self.stores,
            devs: &mut self.devs,
            ctx: &mut self.ctx,
            obs: &mut self.obs,
        }
    }
}

#[test]
fn the_die_is_its_size_and_nothing_aliases_inside_it() {
    let mut f = Fx::new();
    let ac = AccessCtx::harness(Time(0));
    // the store is exactly the die
    assert_eq!(f.stores.len(), 1);
    // distinct values at the first byte, the halves' boundary, a power-of-two stride and the last word
    let marks = [
        (0x0000_0000, 0x1111_1111u32),
        (0x0040_0000, 0x2222_2222),
        (0x0020_0000, 0x3333_3333),
        (0x007F_FFFC, 0x4444_4444),
    ];
    for (off, v) in marks {
        f.bus().write32(&ac, BASE + off, v);
    }
    for (off, v) in marks {
        assert_eq!(f.bus().read32(&ac, BASE + off), v, "+{off:#x}");
    }
    // every width
    f.bus().write8(&ac, BASE + 0x10, 0xA5);
    f.bus().write16(&ac, BASE + 0x12, 0x5AA5);
    assert_eq!(
        (f.bus().read8(&ac, BASE + 0x10), f.bus().read16(&ac, BASE + 0x12)),
        (0xA5, 0x5AA5)
    );
    // past the die: unmapped, never the die's start
    let before = f.views[0].counters().n_unmapped;
    assert_eq!(f.bus().read32(&ac, BASE + SDRAM.bytes), 0);
    assert_eq!(f.views[0].counters().n_unmapped, before + 1);
    assert_eq!(f.bus().read32(&ac, BASE), 0x1111_1111);
}

#[test]
fn an_executable_die_must_be_a_power_of_two_aligned_to_its_size() {
    let mut stores = Stores::new();
    let odd = Sdram::new("odd", 0x0060_0000);
    let store = odd.add_store(&mut stores);
    let mut view = View::new(ViewId(0));
    assert!(view.add(odd.region(BASE, store, true), &stores).is_err());
    assert!(view.add(odd.region(BASE, store, false), &stores).is_ok());
}
