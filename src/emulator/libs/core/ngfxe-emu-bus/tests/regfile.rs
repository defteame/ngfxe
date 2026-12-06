// SPDX-License-Identifier: MPL-2.0

//! Register tables (dispatch and counts) and the device bracket's order through the bus: the context touched; a
//! device's raises and scheduler posts deferred, counted and drained FIFO before the access returns; a region-kind flip
//! applied at the end of the bracket, before the read's observer sees the region, and never counted
//! (`docs/architecture/machine.md#effects`).

use ngfxe_emu_bus::{
    Bus, BusObserver, DevId, Device, DeviceSet, Fidelity, Region, Rung, Slot, Stores, View, kind, regs, widths,
};
use ngfxe_emu_core::{
    Access, AccessCtx, BusChange, CallbackId, Ctx, Diag, Effects, FaultPolicy, NetId, Origin, RegionId, RegionKind,
    ResetKind, Time, ViewId, Width,
};

/// A fake register device: a control register that counts its reads and writes, a status, a command.
#[derive(Default)]
struct FakeDev {
    ctrl: u16,
    status: u16,
    n_reads: u32,
    n_writes: u32,
}

impl FakeDev {
    fn ctrl_rd(&mut self, _: &Access, _: &mut Effects) -> u32 {
        self.n_reads += 1;
        u32::from(self.ctrl)
    }
    fn ctrl_wr(&mut self, _: &Access, _: &mut Effects, v: u32) {
        self.n_writes += 1;
        self.ctrl = v as u16;
    }
    fn status_rd(&mut self, _: &Access, _: &mut Effects) -> u32 {
        u32::from(self.status)
    }
    fn cmd_wr(&mut self, _: &Access, _: &mut Effects, v: u32) {
        self.ctrl = v as u16;
    }
}

regs! {
    /// Offsets 0x00 CTRL (a WARN contract), 0x02 a reserved hole, 0x04 STATUS (read-only), 0x06 CMD (write-only,
    /// an ABORT contract).
    const FAKE: RegTable<FakeDev> = "fake" {
        0x00 FAKECTRL   L1 warn(0x00FF)  rw(FakeDev::ctrl_rd, FakeDev::ctrl_wr);
        0x02 reserved;
        0x04 FAKESTATUS L1 off           r(FakeDev::status_rd);
        0x06 FAKECMD    L0 abort(0x000F) w(FakeDev::cmd_wr);
    }
}

impl Device for FakeDev {
    const FIDELITY: Fidelity = Fidelity {
        device: "fake",
        rung: Rung::L1,
        target: Rung::L1,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        FAKE.read(self, a, fx)
    }
    fn write(&mut self, a: &Access, v: u32, fx: &mut Effects) {
        FAKE.write(self, a, v, fx);
    }
    fn peek(&self, off: u32, _: Width) -> Option<u32> {
        Some(FAKE.peek(off))
    }
    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        *self = FakeDev {
            status: 0xBEEF,
            ..FakeDev::default()
        };
    }
}

fn ac() -> AccessCtx {
    AccessCtx {
        origin: Origin {
            pc: 0x0109_0000,
            lr: 0x0109_0004,
            mode: 0,
        },
        ..AccessCtx::harness(Time(0))
    }
}

fn at(off: u32, w: Width, write: bool) -> Access {
    let k = if write {
        ngfxe_emu_core::AccessKind::Write
    } else {
        ngfxe_emu_core::AccessKind::Read
    };
    Access::new(&ac(), ngfxe_emu_core::AddrSpace::Data, off, w, k)
}

/// The declaration `xtask check-debt` reads (in a test, outside `src/`, so the checker does not look for its row).
const FAKE_FIDELITY: Fidelity = Fidelity {
    device: "fake",
    rung: Rung::L1,
    target: Rung::L2,
};

#[test]
fn fidelity_is_a_ladder() {
    assert!(FAKE_FIDELITY.in_debt(), "L1 below an L2 target is debt");
    assert!(
        !Fidelity {
            target: Rung::L1,
            ..FAKE_FIDELITY
        }
        .in_debt()
    );
    assert!(Rung::L0 < Rung::L1 && Rung::L2 < Rung::L3);
}

#[test]
fn the_table_is_the_recorded_one_slot_by_slot() {
    assert_eq!(FAKE.slots.len(), 4);
    assert!(matches!(FAKE.slot(0x00), Some(Slot::Reg(r)) if r.name == "FAKECTRL" && r.legal_mask == 0xFF));
    assert!(
        matches!(FAKE.slot(0x03), Some(Slot::Reserved)),
        "odd offsets share the halfword's slot (off >> 1)"
    );
    assert!(
        FAKE.slot(0x40).is_none(),
        "an offset past the table: the structural discovery hook"
    );
}

#[test]
fn a_register_is_named_by_its_offset() {
    assert_eq!(FAKE.name_at(0x00), Some("FAKECTRL"));
    assert_eq!(FAKE.name_at(0x01), Some("FAKECTRL"), "the halfword's slot");
    assert_eq!(FAKE.name_at(0x06), Some("FAKECMD"));
    assert_eq!(FAKE.name_at(0x02), None, "a reserved hole has no name");
    assert_eq!(FAKE.name_at(0x40), None, "past the table");
}

/// A register table's dispatch, with its counts.
#[test]
fn regfile_reference_cases() {
    let mut d = FakeDev {
        status: 0xBEEF,
        ..FakeDev::default()
    };
    let mut fx = Effects::default();
    // a named slot dispatches to its own function
    d.write(&at(0x00, Width::W16, true), 0x0055, &mut fx);
    assert_eq!((d.ctrl, d.n_writes), (0x0055, 1));
    assert_eq!(d.read(&at(0x00, Width::W16, false), &mut fx), 0x0055);
    assert_eq!(d.read(&at(0x04, Width::W16, false), &mut fx), 0xBEEF);

    // a DECLARED read-only slot: ignored and reported, NOT an unknown access, and no abort
    let before = fx.counters().n_unknown_writes;
    d.write(&at(0x04, Width::W16, true), 0x1234, &mut fx);
    assert_eq!(fx.counters().n_unknown_writes, before);
    assert_eq!(fx.counters().n_ro_writes, 1);
    assert_eq!(d.status, 0xBEEF);
    assert!(
        fx.pending_abort().is_none(),
        "a modelled read-only register must not abort"
    );

    // a RESERVED slot is named, so not unknown — but it has no accessors: counted apart, announced louder
    assert_eq!(d.read(&at(0x02, Width::W16, false), &mut fx), 0);
    assert_eq!(fx.counters().n_reserved_access, 1);

    // an offset past the table under ZERO: reads 0, counted, no abort
    fx.set_fault_policy(FaultPolicy::Zero);
    let before = fx.counters().n_unknown_reads;
    assert_eq!(d.read(&at(0x40, Width::W16, false), &mut fx), 0);
    assert_eq!(fx.counters().n_unknown_reads, before + 1);
    assert!(fx.pending_abort().is_none(), "ZERO policy must not raise an abort");

    // under the default ABORT policy the same access latches an abort naming the device, UNMODELLED
    let mut fx = Effects::default();
    let _ = d.read(&at(0x40, Width::W16, false), &mut fx);
    let ab = *fx.pending_abort().unwrap();
    assert!(ab.unmodelled && !ab.bus);
    assert_eq!(
        (ab.addr, ab.pc, ab.lr, ab.region),
        (0x40, 0x0109_0000, 0x0109_0004, "fake")
    );

    // ONES answers width-correctly
    let mut fx = Effects::new(FaultPolicy::Ones);
    assert_eq!(d.read(&at(0x40, Width::W8, false), &mut fx), 0xFF);
    assert_eq!(d.read(&at(0x40, Width::W16, false), &mut fx), 0xFFFF);
    assert_eq!(d.read(&at(0x40, Width::W32, false), &mut fx), 0xFFFF_FFFF);

    // L1c WARN: a write outside the legal mask is announced and still lands
    let mut fx = Effects::default();
    d.n_writes = 0;
    d.write(&at(0x00, Width::W16, true), 0xFF00, &mut fx);
    assert_eq!(d.n_writes, 1);
    assert!(fx.pending_abort().is_none(), "WARN contract must not abort");
    // L1c ABORT: announced, and a model stop instead of the write
    d.write(&at(0x06, Width::W16, true), 0x00F0, &mut fx);
    assert_eq!(d.ctrl, 0xFF00, "the write did not land");
    let ab = *fx.pending_abort().unwrap();
    assert!(!ab.unmodelled && ab.is_write);
    // a write-only slot read: counted and announced
    assert_eq!(d.read(&at(0x06, Width::W16, false), &mut fx), 0);
    assert_eq!(fx.counters().n_wo_reads, 1);

    let mut lines = Vec::new();
    fx.drain_diags(|d| lines.push(format!("{d}")));
    assert_eq!(
        lines,
        [
            "[L1c] fake.FAKECTRL (+0x000): wrote 0x0000FF00, bits 0x0000FF00 are outside the declared contract 0x000000FF  (pc=0x01090000)",
            "[L1c] fake.FAKECMD (+0x006): wrote 0x000000F0, bits 0x000000F0 are outside the declared contract 0x0000000F  (pc=0x01090000)",
            "[reg] fake.FAKECMD (+0x006): read of a write-only register (pc=0x01090000)",
        ]
    );
    assert_eq!(FAKE.peek(0x00), 0, "a table's peek answers 0 for every offset");
    assert!(matches!(
        Diag::RegReserved {
            dev: "fake",
            off: 2,
            write: None,
            pc: 0
        },
        Diag::RegReserved { .. }
    ));
}

// --- the bracket through the bus ----------------------------------------------------------------------------------

const DEV_FAKE: DevId = DevId(0);
const DEV_NOR: DevId = DevId(1);
const CB_DONE: CallbackId = CallbackId(0x10);

/// A register device that raises and posts from inside its callbacks, and a NOR-like device that flips its region
/// between array and command kind.
struct Devs {
    fake: FakeDev,
    nor_region: RegionId,
    nor_kind: RegionKind,
    fabric: Vec<(bool, u16)>,
}

impl DeviceSet for Devs {
    fn read(&mut self, dev: DevId, a: &Access, _: &mut Stores, fx: &mut Effects) -> u32 {
        match dev {
            DEV_FAKE => {
                fx.raise(NetId(0x405));
                self.fake.read(a, fx)
            }
            _ => {
                // a status read ends the command: back to array kind
                self.nor_kind = kind::FLASH;
                fx.bus_change(BusChange::RegionKind {
                    view: ViewId(0),
                    region: self.nor_region,
                    kind: kind::FLASH,
                });
                0x0080
            }
        }
    }
    fn write(&mut self, dev: DevId, a: &Access, v: u32, _: &mut Stores, fx: &mut Effects) {
        match dev {
            DEV_FAKE => {
                fx.raise(NetId(0x406));
                fx.lower(NetId(0x406));
                fx.defer_schedule(1000, CB_DONE, 0).unwrap();
                self.fake.write(a, v, fx);
            }
            _ => {
                self.nor_kind = kind::MMIO;
                fx.bus_change(BusChange::RegionKind {
                    view: ViewId(0),
                    region: self.nor_region,
                    kind: kind::MMIO,
                });
            }
        }
    }
    fn raise(&mut self, net: NetId) {
        self.fabric.push((true, net.0));
    }
    fn lower(&mut self, net: NetId) {
        self.fabric.push((false, net.0));
    }
}

/// Records the region kind each observer call sees (after a read's access, before a write's), as the trace reads it.
#[derive(Default)]
struct KindSeen(Vec<(&'static str, RegionKind)>);

impl BusObserver for KindSeen {
    fn mmio_read(&mut self, _: &mut Effects, _: u64, _: &AccessCtx, r: &Region, _: u32, _: u32, _: u8) {
        self.0.push(("read", r.kind));
    }
    fn write(&mut self, _: &mut Effects, _: u64, _: &AccessCtx, r: &Region, _: u32, _: u32, _: u8) {
        self.0.push(("write", r.kind));
    }
}

struct Node {
    views: [View; 1],
    stores: Stores,
    ctx: Ctx,
    devs: Devs,
    obs: KindSeen,
}

impl Node {
    fn bus(&mut self) -> Bus<'_, Devs, KindSeen> {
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

fn node() -> Node {
    let mut stores = Stores::new();
    let nor = stores.add_zeroed("nor", 0x1000);
    let mut view = View::new(ViewId(0));
    view.add(
        Region {
            widths: widths::W16,
            dev: Some(DEV_FAKE),
            ..Region::new("fake", 0x0600_0000, 0x10, kind::MMIO)
        },
        &stores,
    )
    .unwrap();
    let r = view
        .add(
            Region {
                writable: false,
                dev: Some(DEV_NOR),
                backing: Some(ngfxe_emu_bus::Backing { store: nor, offset: 0 }),
                ..Region::new("nor", 0x0100_0000, 0x1000, kind::FLASH)
            },
            &stores,
        )
        .unwrap();
    let mut ctx = Ctx::new("bracket");
    ctx.sched.register(CB_DONE, "done").unwrap();
    ctx.fx.set_fault_policy(FaultPolicy::Zero);
    Node {
        views: [view],
        stores,
        ctx,
        devs: Devs {
            fake: FakeDev {
                status: 0xBEEF,
                ..FakeDev::default()
            },
            nor_region: RegionId(r),
            nor_kind: kind::FLASH,
            fabric: Vec::new(),
        },
        obs: KindSeen::default(),
    }
}

#[test]
fn the_bracket_defers_counts_and_drains_before_the_access_returns() {
    let mut n = node();
    n.ctx.now = 500;
    let a = ac();
    assert!(!n.ctx.fx.touched());
    n.bus().write16(&a, 0x0600_0000, 0x0012);
    // drained before the write returned: FIFO, raise and lower of one source both applied, the post at the drain
    assert_eq!(n.devs.fabric, [(true, 0x406), (false, 0x406)]);
    assert_eq!(n.ctx.sched.events()[0].deadline, 1500);
    let c = *n.ctx.fx.counters();
    assert_eq!((c.n_defer_posted, c.n_defer_drained), (3, 3));
    assert!(n.ctx.fx.touched(), "every bracket ends the quiet window");
    assert!(!n.ctx.fx.in_callback(), "the bracket leaves the flag clear");
    assert_eq!(n.views[0].counters().n_writes, 1);
    // a read: the device's raise is drained before the observer sees the value
    assert_eq!(n.bus().read16(&a, 0x0600_0000), 0x0012);
    assert_eq!(n.devs.fabric.last(), Some(&(true, 0x405)));
    assert_eq!(n.ctx.fx.counters().n_defer_posted, 4);
    assert!(n.ctx.at_boundary().is_ok());
}

#[test]
fn a_region_flip_applies_at_the_end_of_the_bracket_and_is_never_counted() {
    let mut n = node();
    let a = ac();
    // a write to the NOR's window: dispatched to the device although the region is FLASH kind; the observer saw the
    // kind BEFORE the access; the flip to MMIO applied at the drain
    n.bus().write16(&a, 0x0100_0000, 0x00FF);
    assert_eq!(n.views[0].region(1).unwrap().kind, kind::MMIO);
    assert_eq!(n.obs.0, [("write", kind::FLASH)]);
    // now a read goes to the device (MMIO kind); the flip back to FLASH applies before the observer sees the region
    let g = n.views[0].generation();
    assert_eq!(n.bus().read16(&a, 0x0100_0000), 0x0080);
    assert_eq!(
        n.obs.0[1],
        ("read", kind::FLASH),
        "the trace record reads the kind AFTER the access"
    );
    assert!(
        n.views[0].generation() > g,
        "every region change bumps the view's generation"
    );
    // back in array kind, a read comes from the backing, and nothing was counted as deferred work
    assert_eq!(n.bus().read16(&a, 0x0100_0000), 0);
    assert_eq!(n.ctx.fx.counters().n_defer_posted, 0);
    assert_eq!(n.ctx.fx.counters().n_defer_drained, 0);
}

/// A nested access is counted as an invariant failure and served; the outer callback's flag is kept, and only the outer
/// access drains.
#[test]
fn a_nested_access_is_counted_and_served() {
    let mut n = node();
    let a = ac();
    let outer = n.ctx.fx.enter_callback(false);
    let v = n.bus().device_read(DEV_FAKE, &a, 0x04, Width::W16);
    assert_eq!(v, 0xBEEF);
    assert_eq!(n.ctx.fx.counters().n_invariant_fail, 1);
    assert!(n.ctx.fx.in_callback(), "the outer callback's flag is kept");
    assert!(n.devs.fabric.is_empty(), "only the outermost access drains");
    n.bus().device_write(DEV_FAKE, &a, 0x00, Width::W16, 0x0011);
    assert_eq!(n.ctx.fx.counters().n_invariant_fail, 2);
    assert_eq!(n.devs.fake.ctrl, 0x0011);
    assert!(n.ctx.fx.leave_callback(outer));
    n.bus().drain();
    assert_eq!(
        n.devs.fabric.len(),
        3,
        "the outer drain applies everything the nested ones deferred"
    );
    let mut lines = Vec::new();
    n.ctx.drain_diags(|d| lines.push(format!("{d}")));
    assert_eq!(
        lines,
        [
            "INVARIANT bracket: nested device read -- a model re-entered the bus (step 0)",
            "INVARIANT bracket: nested device write -- a model re-entered the bus (step 0)",
        ]
    );
}

/// A tick-context bracket straight into a device (the CBUS retiring into the UEM): no space counter moves and no
/// observer sees it.
#[test]
fn a_direct_bracket_bypasses_the_space() {
    let mut n = node();
    let a = ac();
    n.bus().device_write(DEV_FAKE, &a, 0x00, Width::W16, 0x0033);
    assert_eq!(n.devs.fake.ctrl, 0x0033);
    assert_eq!((n.views[0].counters().n_reads, n.views[0].counters().n_writes), (0, 0));
    assert!(n.obs.0.is_empty());
    assert_eq!(n.ctx.fx.counters().n_defer_posted, 3);
    assert!(n.ctx.fx.touched());
}
