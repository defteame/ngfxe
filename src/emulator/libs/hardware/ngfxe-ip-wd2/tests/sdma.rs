// SPDX-License-Identifier: MPL-2.0

//! SDMA's device tests, against Nokia's register tool's rows (eight `IOCV` channels).

use ngfxe_device_bench::{Bench, assert_rows, tool_access};
use ngfxe_emu_bus::{Backing, Bus, DecodeGeometry, DevId, DeviceSet, Le, NoObserver, Region, Stores, View, kind};
use ngfxe_emu_core::{
    Access, AccessAttrs, AccessCtx, AddrSpace, Ctx, Effects, FaultPolicy, MasterId, NetId, Origin, Time, ViewId, Width,
};
use ngfxe_emu_state::{load, save};
use ngfxe_ip_wd2::sdma::{self, REGS, Sdma, Transfer, reg};

/// SDMA as the register tool lists the "TikuEdge v1.1" device's: `(offset, name, access code)`.
const TOOL_ROWS: [(u32, &str, u32); 96] = [
    (0x000, "IOCV[0].ID", 3),
    (0x004, "IOCV[0].MODE", 3),
    (0x008, "IOCV[0].COMMAND", 3),
    (0x00C, "IOCV[0].BUFFER", 3),
    (0x010, "IOCV[0].GAUGE", 3),
    (0x014, "IOCV[0].SRCP", 3),
    (0x018, "IOCV[0].SRCI", 3),
    (0x01C, "IOCV[0].SRCS", 2),
    (0x020, "IOCV[0].DSTP", 3),
    (0x024, "IOCV[0].DSTI", 3),
    (0x028, "IOCV[0].DSTS", 2),
    (0x02C, "IOCV[0].COUNT", 3),
    (0x040, "IOCV[1].ID", 3),
    (0x044, "IOCV[1].MODE", 3),
    (0x048, "IOCV[1].COMMAND", 3),
    (0x04C, "IOCV[1].BUFFER", 3),
    (0x050, "IOCV[1].GAUGE", 3),
    (0x054, "IOCV[1].SRCP", 3),
    (0x058, "IOCV[1].SRCI", 3),
    (0x05C, "IOCV[1].SRCS", 2),
    (0x060, "IOCV[1].DSTP", 3),
    (0x064, "IOCV[1].DSTI", 3),
    (0x068, "IOCV[1].DSTS", 2),
    (0x06C, "IOCV[1].COUNT", 3),
    (0x080, "IOCV[2].ID", 3),
    (0x084, "IOCV[2].MODE", 3),
    (0x088, "IOCV[2].COMMAND", 3),
    (0x08C, "IOCV[2].BUFFER", 3),
    (0x090, "IOCV[2].GAUGE", 3),
    (0x094, "IOCV[2].SRCP", 3),
    (0x098, "IOCV[2].SRCI", 3),
    (0x09C, "IOCV[2].SRCS", 2),
    (0x0A0, "IOCV[2].DSTP", 3),
    (0x0A4, "IOCV[2].DSTI", 3),
    (0x0A8, "IOCV[2].DSTS", 2),
    (0x0AC, "IOCV[2].COUNT", 3),
    (0x0C0, "IOCV[3].ID", 3),
    (0x0C4, "IOCV[3].MODE", 3),
    (0x0C8, "IOCV[3].COMMAND", 3),
    (0x0CC, "IOCV[3].BUFFER", 3),
    (0x0D0, "IOCV[3].GAUGE", 3),
    (0x0D4, "IOCV[3].SRCP", 3),
    (0x0D8, "IOCV[3].SRCI", 3),
    (0x0DC, "IOCV[3].SRCS", 2),
    (0x0E0, "IOCV[3].DSTP", 3),
    (0x0E4, "IOCV[3].DSTI", 3),
    (0x0E8, "IOCV[3].DSTS", 2),
    (0x0EC, "IOCV[3].COUNT", 3),
    (0x100, "IOCV[4].ID", 3),
    (0x104, "IOCV[4].MODE", 3),
    (0x108, "IOCV[4].COMMAND", 3),
    (0x10C, "IOCV[4].BUFFER", 3),
    (0x110, "IOCV[4].GAUGE", 3),
    (0x114, "IOCV[4].SRCP", 3),
    (0x118, "IOCV[4].SRCI", 3),
    (0x11C, "IOCV[4].SRCS", 2),
    (0x120, "IOCV[4].DSTP", 3),
    (0x124, "IOCV[4].DSTI", 3),
    (0x128, "IOCV[4].DSTS", 2),
    (0x12C, "IOCV[4].COUNT", 3),
    (0x140, "IOCV[5].ID", 3),
    (0x144, "IOCV[5].MODE", 3),
    (0x148, "IOCV[5].COMMAND", 3),
    (0x14C, "IOCV[5].BUFFER", 3),
    (0x150, "IOCV[5].GAUGE", 3),
    (0x154, "IOCV[5].SRCP", 3),
    (0x158, "IOCV[5].SRCI", 3),
    (0x15C, "IOCV[5].SRCS", 2),
    (0x160, "IOCV[5].DSTP", 3),
    (0x164, "IOCV[5].DSTI", 3),
    (0x168, "IOCV[5].DSTS", 2),
    (0x16C, "IOCV[5].COUNT", 3),
    (0x180, "IOCV[6].ID", 3),
    (0x184, "IOCV[6].MODE", 3),
    (0x188, "IOCV[6].COMMAND", 3),
    (0x18C, "IOCV[6].BUFFER", 3),
    (0x190, "IOCV[6].GAUGE", 3),
    (0x194, "IOCV[6].SRCP", 3),
    (0x198, "IOCV[6].SRCI", 3),
    (0x19C, "IOCV[6].SRCS", 2),
    (0x1A0, "IOCV[6].DSTP", 3),
    (0x1A4, "IOCV[6].DSTI", 3),
    (0x1A8, "IOCV[6].DSTS", 2),
    (0x1AC, "IOCV[6].COUNT", 3),
    (0x1C0, "IOCV[7].ID", 3),
    (0x1C4, "IOCV[7].MODE", 3),
    (0x1C8, "IOCV[7].COMMAND", 3),
    (0x1CC, "IOCV[7].BUFFER", 3),
    (0x1D0, "IOCV[7].GAUGE", 3),
    (0x1D4, "IOCV[7].SRCP", 3),
    (0x1D8, "IOCV[7].SRCI", 3),
    (0x1DC, "IOCV[7].SRCS", 2),
    (0x1E0, "IOCV[7].DSTP", 3),
    (0x1E4, "IOCV[7].DSTI", 3),
    (0x1E8, "IOCV[7].DSTS", 2),
    (0x1EC, "IOCV[7].COUNT", 3),
];

/// The table is the tool's: each row is the channel's register of that name (the tool's `IOCV[c].` prefix), reading
/// and writing as its code says.
#[test]
fn the_table_is_the_tools() {
    assert_rows(&REGS, "IOCV", &TOOL_ROWS, |_, code| tool_access(code));
    assert_eq!((sdma::BASE, sdma::SIZE, sdma::CHANNELS), (0x0C3A_3000, 0x200, 8));
}

/// A store: every channel's words keep what is written (the write-only `SRCS`/`DSTS` read back through the model, not
/// the bus); a `COMMAND` write is counted and moves nothing.
#[test]
fn a_store_that_moves_nothing() {
    let mut b = Bench::new("sdma-store").strict();
    let mut d = Sdma::new();
    for c in 0..8u32 {
        let o = c * sdma::CHANNEL;
        b.wr32(&mut d, o + reg::SRCP, 0x0C12_2000 + c);
        b.wr32(&mut d, o + reg::DSTP, 0x0800_0000 + c);
        b.wr32(&mut d, o + reg::SRCS, 4);
        b.wr32(&mut d, o + reg::COUNT, 0x100);
        b.wr32(&mut d, o + reg::COMMAND, 1);
        assert_eq!(b.rd32(&mut d, o + reg::SRCP), 0x0C12_2000 + c);
        assert_eq!(b.rd32(&mut d, o + reg::COMMAND), 1);
        assert_eq!(d.word(c as usize, reg::SRCS), 4);
        assert_eq!(b.rd32(&mut d, o + reg::COUNT), 0x100, "nothing moved");
    }
    assert_eq!(d.n_commands, 8);
    assert_eq!(b.refused(), (0, 0, 0, 0, 0));
    b.rd32(&mut d, reg::DSTS);
    assert_eq!(b.refused(), (0, 0, 0, 1, 0), "the write-only DSTS");
}

/// Every channel's `ID` reads the id the boot block's check wants, whatever is written.
#[test]
fn every_channel_answers_its_id() {
    let mut b = Bench::new("sdma-id").strict();
    let mut d = Sdma::new();
    for c in 0..8u32 {
        let o = c * sdma::CHANNEL;
        b.wr32(&mut d, o + reg::MODE, 1);
        b.wr32(&mut d, o + reg::ID, 2);
        assert_eq!(b.rd32(&mut d, o + reg::ID), sdma::CHANNEL_ID);
    }
    assert_eq!(b.refused(), (0, 0, 0, 0, 0));
}

/// The section round-trips (`sdma`: 96 words and a count); the reset clears the words.
#[test]
fn the_section_round_trips() {
    let mut b = Bench::new("sdma-section").strict();
    let mut d = Sdma::new();
    b.wr32(&mut d, 7 * sdma::CHANNEL + reg::MODE, 0xA5);
    b.wr32(&mut d, reg::COMMAND, 3);
    // the start, handed to the node within the access: no state of the section's
    assert_eq!(d.take_started(), Some(0));
    let bytes = save(sdma::SECTION.name, &mut d).unwrap();
    assert_eq!(bytes.len(), 96 * 4 + 8);
    let mut back = Sdma::new();
    load(sdma::SECTION.name, &mut back, &bytes).unwrap();
    assert_eq!(back, d);
    back.reset_state();
    assert_eq!(back.word(7, reg::MODE), 0);
}

/// A `COMMAND` write with the start bit hands its channel to the node once, the lowest first; a stop hands none. The
/// master's view of the die's own space is the MCU's moved up by `0x04000000`; the SDRAM is where the MCU has it.
#[test]
fn a_start_is_handed_over_once() {
    let mut b = Bench::new("sdma-start").strict();
    let mut d = Sdma::new();
    b.wr32(&mut d, 5 * sdma::CHANNEL + reg::COMMAND, sdma::START);
    b.wr32(&mut d, sdma::CHANNEL + reg::COMMAND, sdma::START);
    b.wr32(&mut d, 2 * sdma::CHANNEL + reg::COMMAND, 0);
    assert_eq!(d.take_started(), Some(1));
    assert_eq!(d.take_started(), Some(5));
    assert_eq!(d.take_started(), None);
    assert_eq!(
        d.word(5, reg::COMMAND),
        sdma::START,
        "the register keeps what is written"
    );
    assert_eq!(Sdma::mcu_address(0x103C_B008), 0x0C3C_B008);
    assert_eq!(Sdma::mcu_address(0x1034_857C), 0x0C34_857C);
    assert_eq!(Sdma::mcu_address(0x0A15_5100), 0x0A15_5100);
}

/// The display port's FIFO as a transfer sees it: every word stored, in order, with its width.
#[derive(Default)]
struct Fifo {
    words: Vec<(u32, Width, u32)>,
}

impl DeviceSet for Fifo {
    fn read(&mut self, _: DevId, _: &Access, _: &mut Stores, _: &mut Effects) -> u32 {
        0
    }
    fn write(&mut self, _: DevId, a: &Access, v: u32, _: &mut Stores, _: &mut Effects) {
        self.words.push((a.off, a.width, v));
    }
    fn raise(&mut self, _: NetId) {}
    fn lower(&mut self, _: NetId) {}
}

/// The SDRAM's place on both dies, and where the test puts its port.
const RAM: u32 = 0x0A00_0000;
const PORT: u32 = 0x0C12_1200;

/// A little-endian fabric: 4 KiB of SDRAM, and a port of 16 bytes ([`Fifo`]).
struct Fab {
    view: [View<Le>; 1],
    stores: Stores,
    fifo: Fifo,
    ctx: Ctx,
    obs: NoObserver,
}

impl Fab {
    fn new() -> Fab {
        let mut stores = Stores::new();
        let store = stores.add("sdram", vec![0u8; 0x1000].into_boxed_slice());
        let mut view = [View::<Le>::with_geometry(
            ViewId(0),
            AddrSpace::Data,
            DecodeGeometry::DEFAULT,
        )];
        let ram = Region {
            backing: Some(Backing { store, offset: 0 }),
            ..Region::new("sdram", RAM, 0x1000, kind::RAM)
        };
        view[0].add(ram, &stores).unwrap();
        let port = Region {
            dev: Some(DevId(0)),
            ..Region::new("port", PORT, 0x10, kind::MMIO)
        };
        view[0].add(port, &stores).unwrap();
        let mut ctx = Ctx::new("sdma-transfer");
        ctx.fx.set_fault_policy(FaultPolicy::Zero);
        Fab {
            view,
            stores,
            fifo: Fifo::default(),
            ctx,
            obs: NoObserver,
        }
    }

    fn bus(&mut self) -> Bus<'_, Fifo, NoObserver, Le> {
        Bus {
            views: &mut self.view,
            view: 0,
            stores: &mut self.stores,
            devs: &mut self.fifo,
            ctx: &mut self.ctx,
            obs: &mut self.obs,
        }
    }
}

/// SDMA's access context in the tests.
fn master() -> AccessCtx {
    AccessCtx {
        master: MasterId(3),
        origin: Origin {
            pc: 0x5031_BEC0,
            lr: 0,
            mode: 0,
        },
        attrs: AccessAttrs::DMA,
        time: Time(0),
    }
}

/// A channel's registers as one transfer, as the 7610's kernel sets channel 1 for the display port (its source a row
/// of the SDRAM, its destination the port's FIFO in the master's view, words, the FIFO's pointer held); a size other
/// than 8, 16 or 32 bits gives none.
#[test]
fn the_registers_are_one_transfer() {
    let mut b = Bench::new("sdma-transfer").strict();
    let mut d = Sdma::new();
    let o = sdma::CHANNEL;
    for (r, v) in [
        (reg::SRCI, 4),
        (reg::SRCS, 0x20),
        (reg::DSTP, 0x1012_1208),
        (reg::DSTI, 0),
        (reg::DSTS, 0x20),
        (reg::SRCP, 0x0A1A_2280),
        (reg::COUNT, 0x6DF),
    ] {
        b.wr32(&mut d, o + r, v);
    }
    assert_eq!(
        d.transfer(1),
        Some(Transfer {
            src: 0x0A1A_2280,
            src_step: 4,
            src_width: Width::W32,
            dst: 0x1012_1208,
            dst_step: 0,
            dst_width: Width::W32,
            count: 0x6E0,
        })
    );
    b.wr32(&mut d, o + reg::DSTS, 0x18);
    assert_eq!(d.transfer(1), None, "no element of 24 bits");
    assert_eq!(d.transfer(0), None, "a channel never set: sizes of 0 bits");
}

/// A transfer moves its words at once, in order, from the SDRAM into the port's FIFO through the bus (the FIFO's address
/// taken down from the master's view, its pointer held); the channel is left with its pointers past the last element
/// and `COMMAND` 0.
#[test]
fn a_transfer_moves_its_words_in_order() {
    let mut f = Fab::new();
    let ac = master();
    for k in 0..6u32 {
        f.bus().write32(&ac, RAM + 0x100 + 4 * k, 0x1111_1111 * (k + 1));
    }
    let mut b = Bench::new("sdma-move").strict();
    let mut d = Sdma::new();
    let o = sdma::CHANNEL;
    for (r, v) in [
        (reg::SRCP, RAM + 0x100),
        (reg::SRCI, 4),
        (reg::SRCS, 0x20),
        (reg::DSTP, PORT + sdma::VIEW_OFFSET + 8),
        (reg::DSTI, 0),
        (reg::DSTS, 0x20),
        (reg::COUNT, 5),
        (reg::COMMAND, sdma::START),
    ] {
        b.wr32(&mut d, o + r, v);
    }
    assert_eq!(d.take_started(), Some(1));
    let mut t = d.transfer(1).expect("a word transfer");
    t.run(&mut f.bus(), &ac);
    let want: Vec<(u32, Width, u32)> = (0..6u32).map(|k| (8, Width::W32, 0x1111_1111 * (k + 1))).collect();
    assert_eq!(f.fifo.words, want);
    assert_eq!((t.src, t.dst, t.count), (RAM + 0x118, PORT + sdma::VIEW_OFFSET + 8, 0));
    d.finish(1, &t);
    assert_eq!(
        (d.word(1, reg::SRCP), d.word(1, reg::DSTP), d.word(1, reg::COMMAND)),
        (RAM + 0x118, PORT + sdma::VIEW_OFFSET + 8, 0)
    );
    assert_eq!(d.word(1, reg::COUNT), 5, "the count as written");
}

/// Halfwords from the SDRAM to the SDRAM, each pointer stepping by its own increment: the elements land in order, and a
/// step of 0 at the source repeats its element.
#[test]
fn halfwords_step_by_their_increments() {
    let mut f = Fab::new();
    let ac = master();
    for k in 0..4u32 {
        f.bus().write16(&ac, RAM + 0x200 + 2 * k, 0xA000 + k as u16);
    }
    let mut t = Transfer {
        src: RAM + 0x200,
        src_step: 2,
        src_width: Width::W16,
        dst: RAM + 0x300,
        dst_step: 4,
        dst_width: Width::W16,
        count: 4,
    };
    t.run(&mut f.bus(), &ac);
    let got: Vec<u16> = (0..4u32).map(|k| f.bus().read16(&ac, RAM + 0x300 + 4 * k)).collect();
    assert_eq!(got, [0xA000, 0xA001, 0xA002, 0xA003]);
    let mut held = Transfer {
        src: RAM + 0x200,
        src_step: 0,
        dst: RAM + 0x400,
        count: 3,
        ..t
    };
    held.run(&mut f.bus(), &ac);
    let got: Vec<u16> = (0..3u32).map(|k| f.bus().read16(&ac, RAM + 0x400 + 4 * k)).collect();
    assert_eq!(got, [0xA000; 3]);
    assert!(f.fifo.words.is_empty(), "nothing reached the port");
}
