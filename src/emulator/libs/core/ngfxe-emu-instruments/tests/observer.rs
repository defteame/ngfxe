// SPDX-License-Identifier: MPL-2.0

//! The instruments on a real bus (`ngfxe_emu_bus::Bus`), in the order of one access: a read's DR4T record after the
//! device and its drain, a write's before the device, MMIO or MEM by the region's kind, nothing for a memory read; a
//! device's own record (like the OSMO window's) right after its write's record; the `POLL` line after the device's own
//! line of the same access; and the trace written to a DR4T file that reads back.

use ngfxe_emu_bus::{Backing, Bus, DevId, Device, DeviceSet, Fidelity, Region, Rung, Stores, View, kind, widths};
use ngfxe_emu_core::trace::tag;
use ngfxe_emu_core::{
    Access, AccessAttrs, AccessCtx, Ctx, Diag, Effects, MasterId, NetId, Origin, ResetKind, Stream, Time, TraceRec,
    ViewId, Width,
};
use ngfxe_emu_instruments::observer::Observer;
use ngfxe_emu_instruments::trace::{Dr4t, Dr4tWriter, Header};

const DEV: DevId = DevId(0);
const DEV_BASE: u32 = 0x0600_0000;

/// A device that answers `0xBEEF`, prints a line on each read and, like the OSMO window, writes its own trace record
/// from inside the write that closes a "message" (offset 4).
#[derive(Default)]
struct Chatty {
    reads: u32,
}

impl Device for Chatty {
    const FIDELITY: Fidelity = Fidelity {
        device: "chatty",
        rung: Rung::L1,
        target: Rung::L1,
    };
    fn read(&mut self, _: &Access, fx: &mut Effects) -> u32 {
        self.reads += 1;
        fx.print(Stream::Stderr, format_args!("chatty read {}", self.reads));
        0xBEEF
    }
    fn write(&mut self, a: &Access, value: u32, fx: &mut Effects) {
        if a.off == 4 && fx.tracing() {
            fx.trace(TraceRec {
                ts: 77,
                addr: DEV_BASE + 4,
                value,
                is_write: true,
                tag: tag::OSMO,
                ..TraceRec::default()
            });
        }
    }
    fn peek(&self, _: u32, _: Width) -> Option<u32> {
        None
    }
    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {}
}

struct Devs(Chatty);

impl DeviceSet for Devs {
    fn read(&mut self, _: DevId, a: &Access, _: &mut Stores, fx: &mut Effects) -> u32 {
        self.0.read(a, fx)
    }
    fn write(&mut self, _: DevId, a: &Access, value: u32, _: &mut Stores, fx: &mut Effects) {
        self.0.write(a, value, fx);
    }
    fn raise(&mut self, _: NetId) {}
    fn lower(&mut self, _: NetId) {}
}

struct Node {
    views: [View; 1],
    stores: Stores,
    ctx: Ctx,
    devs: Devs,
    obs: Observer,
}

impl Node {
    fn new() -> Node {
        let mut stores = Stores::new();
        let ram = stores.add_zeroed("ram", 0x1000);
        let mut view = View::new(ViewId(0));
        view.add(
            Region {
                backing: Some(Backing { store: ram, offset: 0 }),
                ..Region::new("ram", 0, 0x1000, kind::RAM)
            },
            &stores,
        )
        .unwrap();
        view.add(
            Region {
                widths: widths::W16,
                dev: Some(DEV),
                ..Region::new("chatty", DEV_BASE, 0x10, kind::MMIO)
            },
            &stores,
        )
        .unwrap();
        let mut ctx = Ctx::new("observer");
        ctx.fx.set_tracing(true);
        let mut obs = Observer::new();
        obs.poll.k = 3;
        Node {
            views: [view],
            stores,
            ctx,
            devs: Devs(Chatty::default()),
            obs,
        }
    }

    fn bus(&mut self) -> Bus<'_, Devs, Observer> {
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

fn cpu(pc: u32) -> AccessCtx {
    AccessCtx {
        master: MasterId(0),
        origin: Origin {
            pc,
            lr: 0x0100_0101,
            mode: 0x13,
        },
        attrs: AccessAttrs::CPU,
        time: Time::ZERO,
    }
}

#[test]
fn records_and_lines_come_in_the_order_of_record() {
    let mut n = Node::new();
    n.ctx.now = 42;
    {
        let mut b = n.bus();
        b.write16(&cpu(0x1008), DEV_BASE + 4, 0x55AA); // its record, then the device's own
        b.write32(&cpu(0x100C), 0x100, 0x1234_5678); // memory: MEM
        let _ = b.read32(&cpu(0x1010), 0x100); // a memory read: nothing
        for _ in 0..3 {
            assert_eq!(b.read16(&cpu(0x1014), DEV_BASE), 0xBEEF);
        }
    }
    let mut recs = Vec::new();
    n.ctx.fx.drain_trace(|r| recs.push(*r));
    let got: Vec<(u32, bool, u8, u32)> = recs.iter().map(|r| (r.addr, r.is_write, r.tag, r.pc)).collect();
    assert_eq!(
        got,
        [
            (DEV_BASE + 4, true, tag::MMIO, 0x1008),
            (DEV_BASE + 4, true, tag::OSMO, 0),
            (0x100, true, tag::MEM, 0x100C),
            (DEV_BASE, false, tag::MMIO, 0x1014),
            (DEV_BASE, false, tag::MMIO, 0x1014),
            (DEV_BASE, false, tag::MMIO, 0x1014),
        ]
    );
    assert_eq!(
        (recs[0].ts, recs[0].lr, recs[0].size, recs[0].value),
        (42, 0x0100_0101, 2, 0x55AA)
    );
    assert_eq!(recs[3].value, 0xBEEF);

    // the POLL line lands after the device's line of the same access
    let mut lines = Vec::new();
    n.ctx.fx.drain_diags(|d| {
        if let Diag::Line { text, .. } = d {
            lines.push(text);
        }
    });
    assert_eq!(
        lines,
        [
            "chatty read 1",
            "chatty read 2",
            "chatty read 3",
            "POLL pc=00001014 addr=06000000 mask=???????? want=0000beef after=3 reads  [D1, 1 distinct value(s)]",
        ]
    );
    // drained into a DR4T file, the records read back and re-write byte for byte
    let mut w = Dr4tWriter::new(&Header::new(0x0123_4567_89AB_CDEF, 7));
    for r in &recs {
        w.record(r);
    }
    assert_eq!(w.records(), 6);
    let bytes = w.take_bytes();
    let t = Dr4t::read(&bytes).unwrap();
    assert_eq!(t.records().collect::<Vec<_>>(), recs);
    assert_eq!(t.write(), bytes);
}

#[test]
fn tracing_off_writes_nothing_and_the_poll_detector_still_watches() {
    let mut n = Node::new();
    n.ctx.fx.set_tracing(false);
    {
        let mut b = n.bus();
        b.write16(&cpu(0x1008), DEV_BASE + 4, 1);
        let _ = b.read16(&cpu(0x1014), DEV_BASE);
    }
    assert!(!n.ctx.fx.has_trace());
    assert_eq!(n.obs.poll.site(0x1014, DEV_BASE).unwrap().reads, 1);
}

/// A read of memory its master holds, which a window shows as a device ([`Observer::held`]): traced, and no poll.
#[test]
fn a_read_of_held_memory_is_traced_and_is_no_poll() {
    let mut n = Node::new();
    n.obs.held = true;
    let _ = n.bus().read16(&cpu(0x1014), DEV_BASE);
    assert!(n.ctx.fx.has_trace());
    assert!(n.obs.poll.sites().is_empty());
    n.obs.held = false;
    let _ = n.bus().read16(&cpu(0x1014), DEV_BASE);
    assert_eq!(n.obs.poll.site(0x1014, DEV_BASE).unwrap().reads, 1);
}

// --- the MMIO hook on a two-register device --------------------------------------------------------------------------

/// A two-register device: `+0` reads `0xBEEF`, `+2` reads back what was written.
#[derive(Default)]
struct Dev2 {
    r2: u16,
}

impl Device for Dev2 {
    const FIDELITY: Fidelity = Fidelity {
        device: "dev2",
        rung: Rung::L1,
        target: Rung::L1,
    };
    fn read(&mut self, a: &Access, _: &mut Effects) -> u32 {
        if a.off == 0 { 0xBEEF } else { u32::from(self.r2) }
    }
    fn write(&mut self, a: &Access, value: u32, _: &mut Effects) {
        if a.off == 2 {
            self.r2 = value as u16;
        }
    }
    fn peek(&self, _: u32, _: Width) -> Option<u32> {
        None
    }
    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {}
}

struct Devs2(Dev2);

impl DeviceSet for Devs2 {
    fn read(&mut self, _: DevId, a: &Access, _: &mut Stores, fx: &mut Effects) -> u32 {
        self.0.read(a, fx)
    }
    fn write(&mut self, _: DevId, a: &Access, value: u32, _: &mut Stores, fx: &mut Effects) {
        self.0.write(a, value, fx);
    }
    fn raise(&mut self, _: NetId) {}
    fn lower(&mut self, _: NetId) {}
}

/// A probe that sees every MMIO access: `(offset, write, value)`, the histogram's keys and last values.
#[derive(Default)]
struct Seen(Vec<(u32, bool, u32)>);

impl ngfxe_emu_bus::BusObserver for Seen {
    fn mmio_read(&mut self, _: &mut Effects, _: u64, _: &AccessCtx, r: &Region, addr: u32, value: u32, _: u8) {
        self.0.push((addr - r.base, false, value));
    }
    fn write(&mut self, _: &mut Effects, _: u64, _: &AccessCtx, r: &Region, addr: u32, value: u32, _: u8) {
        self.0.push((addr - r.base, true, value));
    }
}

/// The hook test's reads and writes, through a bus with observer `obs`.
fn dev2_accesses<O: ngfxe_emu_bus::BusObserver>(obs: &mut O) -> Vec<u32> {
    let mut stores = Stores::new();
    let mut view = View::new(ViewId(0));
    view.add(
        Region {
            widths: widths::W16,
            writable: true,
            dev: Some(DEV),
            ..Region::new("dev2", DEV_BASE, 4, kind::MMIO)
        },
        &stores,
    )
    .unwrap();
    let mut views = [view];
    let mut ctx = Ctx::new("observer");
    let mut devs = Devs2(Dev2::default());
    let mut b = Bus {
        views: &mut views,
        view: 0,
        stores: &mut stores,
        devs: &mut devs,
        ctx: &mut ctx,
        obs,
    };
    let mut got = vec![u32::from(b.read16(&cpu(0x0100_0100), DEV_BASE))];
    b.write16(&cpu(0x0100_0100), DEV_BASE + 2, 0x1234);
    got.push(u32::from(b.read16(&cpu(0x0100_0100), DEV_BASE + 2)));
    got.push(u32::from(b.read16(&cpu(0x0100_0100), DEV_BASE + 2)));
    got
}

/// A read with the instruments installed (the poll detector, tracing, a probe) returns what it returns without them;
/// the probe sees (dev2, +0, R) once, (+2, W) once with the value written, and (+2, R) twice.
#[test]
fn the_hook_cannot_change_a_value() {
    let bare = dev2_accesses(&mut ngfxe_emu_bus::NoObserver);
    assert_eq!(bare, [0xBEEF, 0x1234, 0x1234]);
    let mut obs = Observer {
        probe: Seen::default(),
        ..Observer::default()
    };
    assert_eq!(dev2_accesses(&mut obs), bare, "the guest sees the same values");
    assert_eq!(
        obs.probe.0,
        [
            (0, false, 0xBEEF),
            (2, true, 0x1234),
            (2, false, 0x1234),
            (2, false, 0x1234)
        ]
    );
    assert_eq!(obs.poll.site(0x0100_0100, DEV_BASE + 2).unwrap().reads, 2);
}
