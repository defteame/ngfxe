// SPDX-License-Identifier: MPL-2.0

//! The probes, with hand-written numbers: the MMIO hook on a two-register device (the guest's values unchanged, the
//! histogram's cells, the window's lines and budget), the pc histogram, the register log's shared budget, the watch's
//! lines and counts, and the tables' order. Option parsing is tested in `tests/tests/probes.rs`.

use ngfxe_emu_bus::{Bus, DevId, DeviceSet, Region, Stores, View, kind, widths};
use ngfxe_emu_core::{Access, AccessCtx, Ctx, Diag, Effects, NetId, Time, ViewId};
use ngfxe_emu_instruments::observer::Observer;
use ngfxe_emu_instruments::probe::{PC_HIST_LIMIT, Probe, ProbeConfig, ProbeError, Probes};

/// A two-register device: +0 reads 0xBEEF, +2 reads back what was written.
#[derive(Default)]
struct Dev2 {
    r2: u16,
}

impl DeviceSet for Dev2 {
    fn read(&mut self, _: DevId, a: &Access, _: &mut Stores, _: &mut Effects) -> u32 {
        if a.off == 0 { 0xBEEF } else { u32::from(self.r2) }
    }
    fn write(&mut self, _: DevId, a: &Access, v: u32, _: &mut Stores, _: &mut Effects) {
        if a.off == 2 {
            self.r2 = v as u16;
        }
    }
    fn raise(&mut self, _: NetId) {}
    fn lower(&mut self, _: NetId) {}
}

struct Fix {
    views: [View; 1],
    stores: Stores,
    ctx: Ctx,
    dev: Dev2,
    obs: Observer<Probes>,
}

impl Fix {
    fn new() -> Fix {
        let stores = Stores::new();
        let mut view = View::new(ViewId(0));
        view.add(
            Region {
                widths: widths::W16,
                dev: Some(DevId(0)),
                ..Region::new("dev2", 0x0600_0000, 4, kind::MMIO)
            },
            &stores,
        )
        .unwrap();
        Fix {
            views: [view],
            stores,
            ctx: Ctx::new("probe"),
            dev: Dev2::default(),
            obs: Observer::with_probe(Probes::default()),
        }
    }

    fn bus(&mut self) -> Bus<'_, Dev2, Observer<Probes>> {
        Bus {
            views: &mut self.views,
            view: 0,
            stores: &mut self.stores,
            devs: &mut self.dev,
            ctx: &mut self.ctx,
            obs: &mut self.obs,
        }
    }

    fn probe(&self) -> &Probe {
        self.obs.probe.get().expect("armed")
    }

    fn lines(&mut self) -> Vec<String> {
        let mut v = Vec::new();
        self.ctx.drain_diags(|d| {
            if let Diag::Line { text, .. } = d.diag {
                v.push(text);
            }
        });
        v
    }
}

fn ac() -> AccessCtx {
    AccessCtx {
        origin: ngfxe_emu_core::Origin {
            pc: 0x0100_0100,
            lr: 0,
            mode: 0,
        },
        attrs: ngfxe_emu_core::AccessAttrs::CPU,
        ..AccessCtx::harness(Time(0))
    }
}

/// The MMIO hook on the two-register device.
#[test]
fn the_mmio_hook_counts_logs_and_changes_nothing() {
    let mut f = Fix::new();
    let ac = ac();
    // without the probe ...
    let v0 = f.bus().read16(&ac, 0x0600_0000);
    // ... and with it: the histogram and a window on +2 alone
    let cfg = ProbeConfig {
        mmio_hist: true,
        windows: vec![(0x0600_0002, 0x0600_0002)],
        ..ProbeConfig::default()
    };
    assert!(cfg.wants_mmio());
    f.obs.probe = Probes::arm(&cfg).unwrap();
    assert_eq!(f.bus().read16(&ac, 0x0600_0000), v0, "the guest sees the same value");
    assert_eq!(v0, 0xBEEF);
    f.bus().write16(&ac, 0x0600_0002, 0x1234);
    assert_eq!(f.bus().read16(&ac, 0x0600_0002), 0x1234);
    assert_eq!(f.bus().read16(&ac, 0x0600_0002), 0x1234);
    // the histogram: (dev2,+0,R) x1, (dev2,+2,W) x1, (dev2,+2,R) x2
    let (cells, dropped) = f.probe().hist().unwrap();
    assert_eq!((cells.len(), dropped), (3, 0));
    let cell = |off, w| cells.iter().find(|c| c.off == off && c.write == w).unwrap();
    assert_eq!(cell(2, false).n, 2);
    assert_eq!(cell(2, true).n, 1);
    assert_eq!(cell(2, true).last_value, 0x1234);
    // the window covers +2 only: one write and two reads were logged
    assert_eq!(f.probe().log_counts(), (3, 0));
    assert_eq!(
        f.lines(),
        [
            "MMIO Wh dev2    +0x002 <- 0x1234  pc=0x01000100 lr=0x00000000 @0",
            "MMIO Rh dev2    +0x002 -> 0x1234  pc=0x01000100 lr=0x00000000 @0",
            "MMIO Rh dev2    +0x002 -> 0x1234  pc=0x01000100 lr=0x00000000 @0",
        ]
    );
    // the cap is honoured and the overflow counted
    f.obs.probe.get_mut().unwrap().set_log_max(3);
    let _ = f.bus().read16(&ac, 0x0600_0002);
    assert_eq!(f.probe().log_counts(), (3, 1));
    assert!(f.lines().is_empty());
    // the report: the busiest first, then the order the cells were first touched
    let r = f.probe().report(40);
    assert_eq!(
        r.lines(),
        [
            "mmio-log  3 line(s), 1 dropped past --mmio-log-max",
            "mmio-hist 3 distinct (block, offset, dir)",
            "  dev2     +0x002 R n=3          first pc=0x01000100 @0  last pc=0x01000100 v=0x1234",
            "  dev2     +0x000 R n=1          first pc=0x01000100 @0  last pc=0x01000100 v=0xBEEF",
            "  dev2     +0x002 W n=1          first pc=0x01000100 @0  last pc=0x01000100 v=0x1234",
        ]
    );
}

/// The pc histogram's buckets.
#[test]
fn the_pc_histogram_counts_buckets() {
    let mut p = Probe::new(&ProbeConfig {
        pc_hist: true,
        ..ProbeConfig::default()
    })
    .unwrap();
    for _ in 0..10 {
        p.pc(0x0138_CF34);
    }
    p.pc(0x0138_CF3E); // the same 16-byte bucket
    p.pc(0x0900_0000); // above the table
    assert_eq!(p.pc_counts(0x0138_CF34), Some((11, 1, 12)));
    assert_eq!(PC_HIST_LIMIT, 0x0200_0000);
    let r = p.report(40).pc_hist.unwrap();
    assert_eq!(
        r.lines(),
        [
            "pc-hist   12 step(s) sampled, 1 outside the table",
            "  0x0138CF30..0x0138CF3F   91.67%  11"
        ]
    );
}

/// The register log shares the window log's budget; its lines wait for an `Effects`; registers outside its set, or
/// past 31, are not logged.
#[test]
fn the_register_log_shares_the_budget() {
    let mut p = Probe::new(&ProbeConfig {
        windows: vec![(0x10, 0x10)],
        uem_regs: 1 << 0x10 | 1 << 0x11,
        log_max: 2,
        ..ProbeConfig::default()
    })
    .unwrap();
    let a = AccessCtx {
        origin: ngfxe_emu_core::Origin {
            pc: 0x0134_B47E,
            lr: 0x0134_B46D,
            mode: 0x13,
        },
        ..AccessCtx::harness(Time(0))
    };
    p.uem_reg(209_109, &a, 0x10, Some("DriverR"), 0x81, true);
    p.uem_reg(209_110, &a, 0x12, Some("WDR"), 0x20, true); // not in the set
    p.uem_reg(209_111, &a, 40, None, 0, false); // past 31
    p.uem_reg(209_112, &a, 0x11, None, 0x1A, false);
    p.uem_reg(209_113, &a, 0x11, None, 0x1A, false); // past the budget
    assert_eq!(p.log_counts(), (2, 1));
    let mut out: Vec<Diag> = Vec::new();
    p.flush(&mut out);
    let text: Vec<String> = out.iter().map(ToString::to_string).collect();
    assert_eq!(
        text,
        [
            "UEM  W  0x10 DriverR      <- 0x0081  pc=0x0134B47E lr=0x0134B46D @209109",
            "UEM  R  0x11 ?            -> 0x001A  pc=0x0134B47E lr=0x0134B46D @209112",
        ]
    );
    let mut again: Vec<Diag> = Vec::new();
    p.flush(&mut again);
    assert!(again.is_empty(), "each line is handed over once");
    assert_eq!(
        p.report(40).lines(),
        ["mmio-log  2 line(s), 1 dropped past --mmio-log-max"],
        "the summary counts both logs"
    );
}

/// The watch: every entry on a pc counts; the first `--watch-max` hits print the registers; a pc given twice is watched
/// twice; bit 0 is ignored; the bloom test never misses.
#[test]
fn the_watch_prints_its_first_hits_and_counts_the_rest() {
    let mut p = Probe::new(&ProbeConfig {
        watch: vec![0x0138_D5A7, 0x0144_7708, 0x0138_D5A6],
        watch_max: 2,
        ..ProbeConfig::default()
    })
    .unwrap();
    assert!(p.watch_maybe(0x0138_D5A6), "the Thumb bit is dropped");
    assert!(!p.watch_maybe(0x0138_D5A8));
    let mut regs = [0u32; 16];
    for (i, r) in regs.iter_mut().enumerate() {
        *r = 0x1111_1111 * i as u32;
    }
    regs[15] = 0x0138_D5A6;
    let mut out: Vec<Diag> = Vec::new();
    for step in [100, 200, 300] {
        p.watch_hit(&mut out, 0x0138_D5A6, step, &regs, 0x6000_003F);
    }
    assert_eq!(out.len(), 4, "two entries, two lines each");
    assert_eq!(
        out[0].to_string(),
        "WATCH 0x0138D5A6 #1 @100 r0=00000000 r1=11111111 r2=22222222 r3=33333333 r4=44444444 r5=55555555 \
         r6=66666666 r7=77777777 sp=DDDDDDDD lr=EEEEEEEE cpsr=6000003F"
    );
    assert!(
        out[1].to_string().starts_with("WATCH 0x0138D5A6 #1 @100 "),
        "the second entry"
    );
    assert!(out[3].to_string().starts_with("WATCH 0x0138D5A6 #2 @200 "));
    let hits: Vec<(u32, u64)> = p.watches().collect();
    assert_eq!(hits, [(0x0138_D5A6, 3), (0x0144_7708, 0), (0x0138_D5A6, 3)]);
    assert_eq!(
        p.report(40).lines(),
        [
            "watch     0x0138D5A6 hits=3",
            "watch     0x01447708 hits=0",
            "watch     0x0138D5A6 hits=3"
        ]
    );
}

/// The configuration's refusals, and an empty slot costs nothing: no probe, no table.
#[test]
fn refusals_and_the_empty_slot() {
    let nine = ProbeConfig {
        windows: vec![(0, 0); 9],
        ..ProbeConfig::default()
    };
    assert_eq!(Probe::new(&nine).unwrap_err(), ProbeError::Windows);
    let back = ProbeConfig {
        windows: vec![(0x10, 0x08)],
        ..ProbeConfig::default()
    };
    assert_eq!(Probe::new(&back).unwrap_err(), ProbeError::Window);
    let many = ProbeConfig {
        watch: vec![0; 65],
        ..ProbeConfig::default()
    };
    assert_eq!(Probe::new(&many).unwrap_err(), ProbeError::Watches);
    let empty = Probes::arm(&ProbeConfig::default()).unwrap();
    assert!(empty.get().is_none() && !empty.per_step());
    let steps = Probes::arm(&ProbeConfig {
        pc_hist: true,
        ..ProbeConfig::default()
    })
    .unwrap();
    assert!(steps.per_step(), "--pc-hist looks at every step");
}

/// The histogram's cap: the first 4,096 distinct cells in the order touched; later new ones dropped and counted,
/// the table saying so.
#[test]
fn the_histogram_fills_and_says_so() {
    let mut f = Fix::new();
    f.obs.probe = Probes::arm(&ProbeConfig {
        mmio_hist: true,
        ..ProbeConfig::default()
    })
    .unwrap();
    let region = Region::new("big", 0, 0x10_0000, kind::MMIO);
    let p = f.obs.probe.get_mut().unwrap();
    let a = ac();
    let mut sink: Vec<Diag> = Vec::new();
    for off in 0..4097u32 {
        p.mmio(&mut sink, 7, &a, &region, off * 2, off, 2, false);
    }
    p.mmio(&mut sink, 8, &a, &region, 0, 9, 2, false); // an old cell still counts
    let (cells, dropped) = p.hist().unwrap();
    assert_eq!((cells.len(), dropped), (4096, 1));
    assert_eq!((cells[0].n, cells[0].last_value, cells[0].first_step), (2, 9, 7));
    let r = p.report(2);
    assert_eq!(
        r.lines(),
        [
            "mmio-hist 4096 distinct (block, offset, dir)  -- TABLE FULL, cells dropped",
            "  big      +0x000 R n=2          first pc=0x01000100 @7  last pc=0x01000100 v=0x9",
            "  big      +0x002 R n=1          first pc=0x01000100 @7  last pc=0x01000100 v=0x1",
            "  ... 4094 more cell(s) not shown",
        ]
    );
}
