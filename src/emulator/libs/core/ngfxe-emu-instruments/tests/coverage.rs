// SPDX-License-Identifier: MPL-2.0

//! The coverage table on a real bus, with hand-written numbers: a view of two blocks, one with a register table and one
//! without, and a gap past them. Every class, the guest's values with the table armed or not, the catch-all and its
//! cap, the report's text and the rows' order.

use ngfxe_emu_bus::{
    Backing, Bus, DevId, Device, DeviceSet, Fidelity, RegRow, Region, Rung, Stores, View, kind, regs, widths,
};
use ngfxe_emu_core::{
    Access, AccessAttrs, AccessCtx, Ctx, Effects, FaultPolicy, NetId, Origin, ResetKind, Time, ViewId, Width,
};
use ngfxe_emu_instruments::coverage::{Block, Class, Coverage, UNDECODED_CAP};
use ngfxe_emu_instruments::observer::Observer;
use ngfxe_emu_instruments::probe::{Probe, ProbeConfig, Probes};

/// The block with a table.
const TABLED: u32 = 0x0600_0000;
/// The block dispatched by hand.
const BY_HAND: u32 = 0x0601_0000;
/// An address nothing decodes.
const GAP: u32 = 0x0700_0000;

#[derive(Default)]
struct Regs {
    latch: u16,
}

impl Regs {
    fn live_rd(&mut self, _: &Access, _: &mut Effects) -> u32 {
        0x1234
    }
    fn latch_rd(&mut self, _: &Access, _: &mut Effects) -> u32 {
        u32::from(self.latch)
    }
    fn latch_wr(&mut self, _: &Access, _: &mut Effects, v: u32) {
        self.latch = v as u16;
    }
    fn only_wr(&mut self, _: &Access, _: &mut Effects, _: u32) {}
}

regs! {
    /// +0 a live register, +2 a default, +4 write-only, +6 a hole, +8 past the table's slots.
    const REGS: RegTable<Regs> = "regs" {
        0x0 LIVE  L1 off r(Regs::live_rd);
        0x2 PLAIN L0 off rw(Regs::latch_rd, Regs::latch_wr);
        0x4 ONLYW L1 off w(Regs::only_wr);
        0x6 reserved;
    }
}

impl Device for Regs {
    const FIDELITY: Fidelity = Fidelity {
        device: "regs",
        rung: Rung::L1,
        target: Rung::L1,
    };
    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        REGS.read(self, a, fx)
    }
    fn write(&mut self, a: &Access, v: u32, fx: &mut Effects) {
        REGS.write(self, a, v, fx);
    }
    fn peek(&self, _: u32, _: Width) -> Option<u32> {
        None
    }
    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {}
}

#[derive(Default)]
struct Devs {
    regs: Regs,
    hand: [u16; 4],
}

impl DeviceSet for Devs {
    fn read(&mut self, d: DevId, a: &Access, _: &mut Stores, fx: &mut Effects) -> u32 {
        if d == DevId(0) {
            Device::read(&mut self.regs, a, fx)
        } else {
            u32::from(self.hand[(a.off >> 1) as usize])
        }
    }
    fn write(&mut self, d: DevId, a: &Access, v: u32, _: &mut Stores, fx: &mut Effects) {
        if d == DevId(0) {
            Device::write(&mut self.regs, a, v, fx);
        } else {
            self.hand[(a.off >> 1) as usize] = v as u16;
        }
    }
    fn raise(&mut self, _: NetId) {}
    fn lower(&mut self, _: NetId) {}
}

struct Fix {
    views: [View; 1],
    stores: Stores,
    ctx: Ctx,
    devs: Devs,
    obs: Observer<Probes>,
}

impl Fix {
    /// The view; the table armed when `coverage`, over its two blocks.
    fn new(coverage: bool) -> Fix {
        let stores = Stores::new();
        let mut view = View::new(ViewId(0));
        for (name, base, dev) in [("tabled", TABLED, 0), ("byhand", BY_HAND, 1)] {
            view.add(
                Region {
                    widths: widths::W16,
                    dev: Some(DevId(dev)),
                    ..Region::new(name, base, 8, kind::MMIO)
                },
                &stores,
            )
            .unwrap();
        }
        let mut probes = Probes::arm(&ProbeConfig {
            coverage,
            ..ProbeConfig::default()
        })
        .unwrap();
        if let Some(c) = probes.get_mut().and_then(Probe::coverage_mut) {
            c.set_blocks(alloc_blocks());
        }
        let mut ctx = Ctx::new("coverage");
        ctx.fx.set_fault_policy(FaultPolicy::Zero);
        Fix {
            views: [view],
            stores,
            ctx,
            devs: Devs::default(),
            obs: Observer::with_probe(probes),
        }
    }

    fn rd(&mut self, addr: u32) -> u32 {
        let mut bus = Bus {
            views: &mut self.views,
            view: 0,
            stores: &mut self.stores,
            devs: &mut self.devs,
            ctx: &mut self.ctx,
            obs: &mut self.obs,
        };
        u32::from(bus.read16(&ac(0x0100_0000), addr))
    }

    fn wr(&mut self, addr: u32, v: u32) {
        let mut bus = Bus {
            views: &mut self.views,
            view: 0,
            stores: &mut self.stores,
            devs: &mut self.devs,
            ctx: &mut self.ctx,
            obs: &mut self.obs,
        };
        bus.write16(&ac(0x0100_0000), addr, v as u16);
    }

    fn table(&self) -> &Coverage {
        self.obs.probe.get().and_then(Probe::coverage).unwrap()
    }
}

fn ac(pc: u32) -> AccessCtx {
    AccessCtx {
        origin: Origin { pc, lr: 0, mode: 0 },
        attrs: AccessAttrs::CPU,
        ..AccessCtx::harness(Time(0))
    }
}

/// The region for a test's direct access (a listed block's address never uses it).
fn tabled() -> Region {
    Region::new("tabled", TABLED, 8, kind::MMIO)
}

fn alloc_blocks() -> Vec<Block> {
    vec![
        Block::of_table("TABLED", TABLED, 8, &REGS),
        Block::no_table("BYHAND", BY_HAND, 8),
    ]
}

/// Touches each register as its class needs.
fn touch(f: &mut Fix) -> Vec<u32> {
    let reads = vec![f.rd(TABLED), f.rd(TABLED + 2), f.rd(TABLED + 4), f.rd(TABLED + 6)];
    f.wr(TABLED + 2, 7);
    f.wr(TABLED, 1);
    let more = [f.rd(TABLED + 2), f.rd(BY_HAND + 2), f.rd(GAP), f.rd(GAP)];
    f.wr(GAP + 4, 0x55);
    reads.into_iter().chain(more).collect()
}

fn row<'a>(c: &'a Coverage, block: &str, off: u32) -> &'a ngfxe_emu_instruments::coverage::Row {
    c.table().find(|r| r.block == block && r.off == off).unwrap()
}

#[test]
fn every_class_is_reached_and_counted() {
    let mut f = Fix::new(true);
    touch(&mut f);
    let c = f.table();

    let live = row(c, "TABLED", 0);
    assert_eq!((live.class, live.name, live.rung), (Class::Misused, "LIVE", Some(1)));
    assert_eq!((live.reads, live.writes), (1, 1), "the read-only register written");

    let plain = row(c, "TABLED", 2);
    assert_eq!((plain.class, plain.name), (Class::Default, "PLAIN"));
    assert_eq!((plain.reads, plain.writes), (2, 1));
    assert!(plain.off_the_path(), "a default read");

    let only = row(c, "TABLED", 4);
    assert_eq!(only.class, Class::Misused, "the write-only register read");
    assert_eq!(row(c, "TABLED", 6).class, Class::Reserved);

    let hand = row(c, "BYHAND", 2);
    assert_eq!((hand.class, hand.name, hand.rung), (Class::NoTable, "", None));
    assert!(!hand.off_the_path(), "no table: listed, unjudged");

    let s = c.summary();
    assert_eq!((s.blocks, s.touched, s.rows), (2, 2, 5));
    assert_eq!((s.not_modelled, s.defaults_read, s.misused, s.undecoded), (0, 1, 3, 2));
    assert_eq!(s.off_the_path(), 6);
}

#[test]
fn an_offset_no_slot_holds_is_not_modelled() {
    let mut blocks = alloc_blocks();
    blocks[0] = Block::of_table("TABLED", TABLED, 0x20, &REGS);
    let mut c = Coverage::new(blocks);
    let ac = ac(0x0100_0040);
    c.access(&tabled(), &ac, TABLED + 0x10, 0x77, false);
    c.access(&tabled(), &ac, TABLED + 0x10, 0x78, true);
    let r = row(&c, "TABLED", 0x10);
    assert_eq!((r.class, r.reads, r.writes), (Class::NotModelled, 1, 1));
    assert_eq!((r.first_pc, r.first_value), (0x0100_0040, 0x77));
    assert_eq!(c.summary().not_modelled, 1);
}

#[test]
fn a_block_no_model_answers_is_all_not_modelled() {
    let mut c = Coverage::new(vec![Block::unmodelled("BIF", 0x0601_0A00, 2)]);
    c.access(&tabled(), &ac(0), 0x0601_0A00, 0, false);
    assert_eq!(row(&c, "BIF", 0).class, Class::NotModelled);
}

#[test]
fn a_block_of_two_tables_answers_for_both() {
    let two = [
        RegRow {
            off: 0,
            name: "A",
            rung: Rung::L1,
            read: true,
            write: true,
        },
        RegRow {
            off: 0x20,
            name: "B",
            rung: Rung::L2,
            read: true,
            write: false,
        },
    ];
    let mut c = Coverage::new(vec![Block::of_rows("TWO", 0x100, 0x40, two)]);
    c.access(&tabled(), &ac(0), 0x120, 0, false);
    let r = row(&c, "TWO", 0x20);
    assert_eq!((r.class, r.name, r.rung), (Class::Modelled, "B", Some(2)));
}

#[test]
fn a_region_no_block_lists_is_counted_under_its_own_name() {
    let mut c = Coverage::new(alloc_blocks());
    let ac = ac(0);
    let window = Region::new("window", 0x0C00_0000, 0x100, kind::MMIO);
    c.access(&window, &ac, 0x0C00_0010, 0, true);
    let r = row(&c, "window", 0x10);
    assert_eq!((r.class, r.writes), (Class::NoTable, 1));
    assert_eq!(c.summary().rows, 1);
    assert_eq!(c.summary().touched, 0, "a block is a listed one");
    assert!(
        c.lines()
            .iter()
            .any(|l| l.starts_with("  window") && l.contains("(a region)"))
    );
}

/// A window over a store is no list of registers: one row, whatever the offset, and not in the registers' count.
#[test]
fn a_window_over_a_store_is_counted_whole() {
    let mut stores = Stores::new();
    let store = stores.add_zeroed("flash", 0x1000);
    let flash = Region {
        backing: Some(Backing { store, offset: 0 }),
        ..Region::new("flash", 0x0100_0000, 0x1000, kind::MMIO)
    };
    let mut c = Coverage::new(alloc_blocks());
    let ac = ac(0);
    c.access(&flash, &ac, 0x0100_0010, 0, false);
    c.access(&flash, &ac, 0x0100_0800, 0, false);
    c.access(&flash, &ac, 0x0100_0800, 1, true);
    let r = row(&c, "flash", 0);
    assert_eq!((r.class, r.reads, r.writes), (Class::Memory, 2, 1));
    assert!(!r.off_the_path());
    assert_eq!(c.table().count(), 1);
    assert_eq!(c.summary().rows, 0);
    let l = c.lines();
    let at = l
        .iter()
        .position(|x| x == "coverage: memory windows, counted whole")
        .unwrap();
    assert_eq!(
        l[at + 1].split_whitespace().collect::<Vec<_>>(),
        ["flash", "reads", "2", "writes", "1"]
    );
}

/// Nothing the table does reaches the machine: every value read, the context's counts and the device's state are those
/// of the run without it.
#[test]
fn the_guest_reads_what_it_reads_without_the_table() {
    let (mut on, mut off) = (Fix::new(true), Fix::new(false));
    assert_eq!(touch(&mut on), touch(&mut off));
    assert_eq!(on.devs.regs.latch, off.devs.regs.latch);
    assert_eq!(on.devs.hand, off.devs.hand);
    assert_eq!(on.ctx.fx.touched(), off.ctx.fx.touched());
}

#[test]
fn the_catch_all_keeps_one_row_an_address_and_width() {
    let mut f = Fix::new(true);
    touch(&mut f);
    let rows: Vec<_> = f.table().undecoded_rows().cloned().collect();
    assert_eq!(rows.len(), 2);
    assert_eq!((rows[0].addr, rows[0].size), (GAP, 2));
    assert_eq!((rows[0].reads, rows[0].writes), (2, 0));
    assert_eq!((rows[1].addr, rows[1].writes), (GAP + 4, 1));
    assert_eq!(rows[0].view, 0);
    assert_eq!(rows[0].limit, 0x1000_0000, "the view's decode limit");
}

#[test]
fn the_catch_all_stops_at_its_cap_and_says_so() {
    let mut c = Coverage::new(Vec::new());
    let ac = ac(0);
    let n = UNDECODED_CAP as u32;
    for k in 0..n + 3 {
        c.undecoded(&ac, (ViewId(0), 1 << 32), k * 4, 4, false);
    }
    // a row the table holds goes on counting past the cap
    c.undecoded(&ac, (ViewId(0), 1 << 32), 0, 4, false);
    let s = c.summary();
    assert_eq!((s.undecoded, s.undecoded_dropped), (UNDECODED_CAP, 3));
    assert_eq!(c.undecoded_rows().next().unwrap().reads, 2);
    assert!(
        c.lines()
            .iter()
            .any(|l| l.contains("3 undecoded accesses past 4096 rows"))
    );
}

#[test]
fn a_clean_run_says_so() {
    let mut c = Coverage::new(alloc_blocks());
    let ac = ac(0);
    // a read of a live register, a default only written
    c.access(&tabled(), &ac, TABLED, 0x1234, false);
    c.access(&tabled(), &ac, TABLED + 2, 1, true);
    let l = c.lines();
    assert_eq!(c.summary().off_the_path(), 0);
    assert_eq!(
        l[1],
        "coverage: not part of the run's identity; counted from the start or the restore"
    );
    assert_eq!(l[2], "coverage: empty on the path");
}

#[test]
fn the_report_puts_what_needs_work_first_most_read_first() {
    let mut f = Fix::new(true);
    touch(&mut f);
    let l = f.table().lines();
    assert_eq!(
        l[0],
        "coverage: 2 blocks, 2 touched; 5 registers touched: 0 not modelled, 1 defaults read, 3 misused or reserved; \
         2 undecoded"
    );
    assert_eq!(l[2], "coverage: not on the path yet, most-read first");
    let at = |what: &str| l.iter().position(|x| x.contains(what)).unwrap_or(usize::MAX);
    assert!(at("TABLED ONLYW +0x4") > 2);
    assert!(
        at("TABLED ONLYW +0x4") < at("TABLED PLAIN +0x2"),
        "misused before a default read"
    );
    assert!(at("TABLED PLAIN +0x2") < at("0x07000000"), "the undecoded rows last");
    assert!(at("0x07000000") < at("coverage: blocks"));
    assert!(
        l[at("0x07000000")].contains("view 0, limit 0x10000000"),
        "{}",
        l[at("0x07000000")]
    );
    assert!(
        l[at("0x07000000")].contains("first pc 0x01000000"),
        "{}",
        l[at("0x07000000")]
    );
    // a modelled register and a block's no-table row are not in the list of work
    assert!(!l.iter().take(at("coverage: blocks")).any(|x| x.contains("BYHAND")));
}

#[test]
fn the_blocks_table_counts_each_block() {
    let mut f = Fix::new(true);
    touch(&mut f);
    let l = f.table().lines();
    let line = |b: &str| {
        let row = l.iter().find(|x| x.starts_with(&format!("  {b}"))).unwrap();
        row.split_whitespace().skip(1).map(String::from).collect::<Vec<_>>()
    };
    // base, registers, touched, modelled, default, not modelled, no table
    assert_eq!(line("TABLED"), ["0x06000000", "3", "4", "0", "1", "0", "0"]);
    assert_eq!(line("BYHAND"), ["0x06010000", "-", "1", "0", "0", "0", "1"]);
}

#[test]
fn the_rows_are_every_row_sorted_so_that_two_runs_diff() {
    let mut f = Fix::new(true);
    touch(&mut f);
    let rows = f.table().rows();
    assert_eq!(
        rows,
        [
            "class\tblock\toffset\tname\trung\treads\twrites\tfirst_pc\tfirst_value",
            "no-table\tBYHAND\t0x2\t\t-\t1\t0\t0x01000000\t0x00000000",
            "misused\tTABLED\t0x0\tLIVE\tL1\t1\t1\t0x01000000\t0x00001234",
            "default\tTABLED\t0x2\tPLAIN\tL0\t2\t1\t0x01000000\t0x00000000",
            "misused\tTABLED\t0x4\tONLYW\tL1\t1\t0\t0x01000000\t0x00000000",
            "reserved\tTABLED\t0x6\t\t-\t1\t0\t0x01000000\t0x00000000",
            "undecoded\tview 0\t0x07000000\thalfword\t-\t2\t0\t0x01000000\t-",
            "undecoded\tview 0\t0x07000004\thalfword\t-\t0\t1\t0x01000000\t-",
        ]
    );
}

#[test]
fn unarmed_it_is_not_built() {
    assert!(Probes::arm(&ProbeConfig::default()).unwrap().get().is_none());
    let armed = Probes::arm(&ProbeConfig {
        coverage: true,
        ..ProbeConfig::default()
    })
    .unwrap();
    assert!(armed.get().is_some_and(Probe::wants_mmio));
    assert!(!armed.get().is_some_and(Probe::per_step), "the plain runs stay");
}
