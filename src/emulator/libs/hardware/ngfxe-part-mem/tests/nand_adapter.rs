// SPDX-License-Identifier: MPL-2.0

//! The NAND adapter through its device surface, driven as the TIKU EDGE firmware's driver drives it (05.50: its
//! initialisation at flash `0x115D54`, its command routine at `0x115CC0`, the NAND-id self-test through `0x11600E`).
//! The fixture's driver is a reconstruction of the driver's accesses, not part of the model.

use ngfxe_device_bench::{Cmd, Recorder};
use ngfxe_emu_bus::{Device, Stores};
use ngfxe_emu_core::{Access, AccessCtx, AccessKind, AddrSpace, Ctx, FaultPolicy, NetId, ResetKind, Time, Width};
use ngfxe_part_mem::nand::{
    ARRAY_BYTES, BLOCKS, DONE, NandAdapter, NandAdapterConfig, NandDev, PAGE_BYTES, PAGES, REG_BASE, SPARE_BASE,
    SPARE_BYTES, STATUS_BUSY, STATUS_ERROR, cmd, reg,
};
use ngfxe_part_mem::nor::CellOrder;

/// The net the board wires the adapter's interrupt to (GENIO28 on the TIKU EDGE boards): any id serves the test.
const IRQ: NetId = NetId(28);
/// The driver's wait: a million polls, then its error \[C:fw\].
const POLLS: u32 = 1_000_000;
/// The driver's failure word \[C:fw\].
const FAILED: u16 = 0x80;
/// A command the driver never writes.
const UNCARRIED: u16 = 0x77;

struct Fx {
    ctx: Ctx,
    stores: Stores,
    nand: NandAdapter,
    nets: Recorder,
}

impl Fx {
    fn new() -> Fx {
        let mut ctx = Ctx::new("nand-adapter");
        ctx.fx.set_fault_policy(FaultPolicy::Zero);
        let mut stores = Stores::new();
        let array = NandAdapter::add_array(&mut stores, None).unwrap();
        Fx {
            ctx,
            stores,
            nand: NandAdapter::new(
                NandAdapterConfig {
                    irq: Some(IRQ),
                    ..NandAdapterConfig::default()
                },
                array,
            ),
            nets: Recorder::default(),
        }
    }

    /// The adapter as its node's dispatch makes it for an access.
    fn dev(&mut self) -> NandDev<'_> {
        NandDev {
            nand: &mut self.nand,
            stores: &mut self.stores,
        }
    }

    /// The array as the node's stores hold it.
    fn array(&self) -> &[u8] {
        self.nand.array(&self.stores)
    }

    fn access(&self, off: u32, w: Width, k: AccessKind) -> Access {
        Access::new(&AccessCtx::harness(Time(0)), AddrSpace::Data, off, w, k)
    }

    fn write(&mut self, off: u32, w: Width, v: u32) {
        let a = self.access(off, w, AccessKind::Write);
        let cb = self.ctx.fx.enter_callback(true);
        NandDev {
            nand: &mut self.nand,
            stores: &mut self.stores,
        }
        .write(&a, v, &mut self.ctx.fx);
        if self.ctx.fx.leave_callback(cb) {
            self.ctx.drain(&mut self.nets);
        }
    }

    fn read(&mut self, off: u32, w: Width) -> u32 {
        let a = self.access(off, w, AccessKind::Read);
        let cb = self.ctx.fx.enter_callback(false);
        let v = NandDev {
            nand: &mut self.nand,
            stores: &mut self.stores,
        }
        .read(&a, &mut self.ctx.fx);
        if self.ctx.fx.leave_callback(cb) {
            self.ctx.drain(&mut self.nets);
        }
        v
    }

    fn wr(&mut self, r: u32, v: u16) {
        self.write(REG_BASE + r, Width::W16, u32::from(v));
    }

    fn rd(&mut self, r: u32) -> u16 {
        self.read(REG_BASE + r, Width::W16) as u16
    }

    /// The driver's command routine (`0x115CC0`): busy polled clear, done cleared, the address words, the command,
    /// done polled set; `None` where a wait ran out (the driver's `0x80`).
    fn command(&mut self, block: u16, page: u16, buffer: u16, command: u16) -> Option<()> {
        (0..POLLS).find(|_| self.rd(reg::STATUS) & STATUS_BUSY == 0)?;
        let i = self.rd(reg::INTERRUPT);
        self.wr(reg::INTERRUPT, i & 0x7FFF);
        self.wr(reg::BLOCK, block);
        self.wr(reg::PAGE, ((page & 0x1F) << 8) + 1);
        self.wr(reg::BUFFER, buffer);
        self.wr(reg::COMMAND, command);
        (0..POLLS).find(|_| self.rd(reg::INTERRUPT) & DONE != 0).map(|_| ())
    }

    /// The driver's initialisation (`0x115D54`) with `main()`'s configuration `0x3042`: the identity word it traces, or
    /// the driver's failure.
    fn initialise(&mut self) -> Result<u16, u16> {
        let config = 0x3042u16;
        self.wr(reg::COMMAND, cmd::RESET_INIT);
        for v in ((config >> 2) << 2..).take(4) {
            self.wr(reg::CONFIG, v);
            if self.rd(reg::CONFIG) != v {
                return Err(FAILED);
            }
        }
        self.wr(reg::CONFIG, config);
        let i = self.rd(reg::INTERRUPT);
        self.wr(reg::INTERRUPT, i & 0x7FFF);
        let _ = self.command(5, 5, 7, cmd::LOAD); // its result unused [C:fw]
        (0..POLLS)
            .find(|_| self.rd(reg::STATUS) & STATUS_BUSY == 0)
            .ok_or(FAILED)?;
        self.wr(reg::COMMAND, cmd::RESET);
        (0..POLLS)
            .find(|_| self.rd(reg::STATUS) & STATUS_BUSY == 0)
            .ok_or(FAILED)?;
        Ok(self.rd(reg::IDENTITY))
    }

    /// The NAND-id self-test (`0x98762` → `0xCF032` → `0x11600E`): command `0x0C` into buffer 0, then its first two
    /// bytes, each non-zero; `true` where it passes.
    fn nand_id_test(&mut self) -> bool {
        if self.command(0, 0, 0, cmd::READ_ID).is_none() {
            return false;
        }
        let (maker, device) = (self.read(0, Width::W8), self.read(1, Width::W8));
        maker != 0 && device != 0
    }

    /// The driver's read (`0x115E76`): the command into buffer `n`, its error word, then the page's 512 bytes and its
    /// 16 spare bytes copied out of the buffer; a load's error is the status's bits 3–6 \[C:fw\].
    fn read_page(&mut self, block: u16, page: u16, n: u16, command: u16) -> Result<(Vec<u8>, Vec<u8>), u16> {
        self.command(block, page, n, command).ok_or(FAILED)?;
        let error = (self.rd(reg::STATUS) & 0x7F) >> 3;
        if error != 0 {
            return Err(error);
        }
        let n = u32::from(n);
        let data = (0..PAGE_BYTES as u32)
            .map(|k| self.read(n * PAGE_BYTES as u32 + k, Width::W8) as u8)
            .collect();
        let spare = (0..SPARE_BYTES as u32)
            .map(|k| self.read(SPARE_BASE + n * SPARE_BYTES as u32 + k, Width::W8) as u8)
            .collect();
        Ok((data, spare))
    }

    /// The driver's write (`0x115F4C`): the spare bytes, then the data, copied into buffer `n` where given, then the
    /// command; a program's error is the status's bit 7, as `0x20` \[C:fw\].
    fn write_page(
        &mut self,
        (block, page, n): (u16, u16, u16),
        data: Option<&[u8]>,
        spare: Option<&[u8]>,
        command: u16,
    ) -> Result<(), u16> {
        let n32 = u32::from(n);
        for (k, b) in spare.unwrap_or_default().iter().enumerate() {
            self.write(
                SPARE_BASE + n32 * SPARE_BYTES as u32 + k as u32,
                Width::W8,
                u32::from(*b),
            );
        }
        for (k, b) in data.unwrap_or_default().iter().enumerate() {
            self.write(n32 * PAGE_BYTES as u32 + k as u32, Width::W8, u32::from(*b));
        }
        self.command(block, page, n, command).ok_or(FAILED)?;
        match (self.rd(reg::STATUS) & STATUS_ERROR) >> 2 {
            0 => Ok(()),
            e => Err(e),
        }
    }

    /// The driver's erase (`0x115FFA`): `0x94` on page 0 through buffer 4; its error is the status's bit 7, as `0x10`
    /// \[C:fw\].
    fn erase_block(&mut self, block: u16) -> Result<(), u16> {
        self.command(block, 0, 4, cmd::ERASE).ok_or(FAILED)?;
        match (self.rd(reg::STATUS) & STATUS_ERROR) >> 3 {
            0 => Ok(()),
            e => Err(e),
        }
    }

    /// The driver's bad-block test (`0x1160FE`): page 0 loaded with the mode bit (`0x103`), then its sixth spare byte,
    /// erased in a good block \[C:fw\].
    fn is_bad(&mut self, block: u16) -> bool {
        let _ = self.command(block, 0, 0, cmd::LOAD | cmd::MODE);
        self.read(SPARE_BASE + 5, Width::W8) != 0xFF
    }

    /// The driver's copy (`0x1160A0`): the source page loaded (`0x00`, with the mode bit where asked), then programmed
    /// from the same buffer (`0x85`, likewise) \[C:fw\].
    fn copy_page(&mut self, from: (u16, u16), to: (u16, u16), mode: bool) -> Option<()> {
        let m = if mode { cmd::MODE } else { 0 };
        self.command(from.0, from.1, 3, cmd::LOAD_FOR_COPY | m)?;
        self.command(to.0, to.1, 3, cmd::PROGRAM | m)
    }
}

/// The phone's partition blocks at the array's top, which its first start writes before it formats the rest \[C:run:
/// 05.50's first start on an erased array, its command stream\].
const TOP: [u16; 5] = [998, 997, 1022, 1021, 1023];
/// The blocks its format writes a header to: 1 to 995 \[C:run\].
const FORMATTED: core::ops::RangeInclusive<u16> = 1..=995;

/// A made-up header for block `b` (the test's own bytes, not the firmware's): its data the block's own, its spare
/// bytes one mark for every block, the sixth left erased (a good block).
fn header(b: u16) -> (Vec<u8>, Vec<u8>) {
    let data = (0..PAGE_BYTES).map(|k| (k as u16 ^ b) as u8).collect();
    let mut spare: Vec<u8> = (0..SPARE_BYTES as u8).map(|k| 0xA0 | k).collect();
    spare[5] = 0xFF;
    (data, spare)
}

/// The phone's first start on an erased array, as its command stream shows it \[C:run: 05.50\], round-trips: every
/// block reads good; the partition blocks at the top get their first two pages (each written twice, its data then
/// its data and spare bytes); then each formatted block is erased, its first page's data written (`0x85`) and its
/// spare bytes after (`0x18A`). Every page reads back as written by the driver's two loads (`0x03`, `0x00`), every
/// other page erased, every block still good; a second format of a block gives the same bytes. A data program
/// carries the buffer's spare bytes as they stand, here the last header's mark, the same for every block.
#[test]
fn the_first_start_s_format_round_trips() {
    let mut f = Fx::new();
    f.initialise().unwrap();
    assert!(
        (0..BLOCKS as u16).all(|b| !f.is_bad(b)),
        "an erased array: every block good"
    );
    for b in TOP {
        f.erase_block(b).unwrap();
        for p in 0..2 {
            let (data, spare) = header(b * 2 + p);
            f.write_page((b, p, 0), Some(&data), None, cmd::PROGRAM).unwrap();
            f.write_page((b, p, 0), Some(&data), Some(&spare), cmd::PROGRAM)
                .unwrap();
        }
    }
    for b in FORMATTED {
        let (data, spare) = header(b);
        f.erase_block(b).unwrap();
        f.write_page((b, 0, 0), Some(&data), None, cmd::PROGRAM).unwrap();
        f.write_page((b, 0, 0), None, Some(&spare), cmd::PROGRAM_SPARE | cmd::MODE)
            .unwrap();
    }
    for b in FORMATTED {
        let (data, spare) = header(b);
        assert_eq!(f.read_page(b, 0, 1, cmd::LOAD), Ok((data, spare.clone())), "block {b}");
        assert_eq!(f.read_page(b, 0, 2, cmd::LOAD_FOR_COPY).map(|x| x.1), Ok(spare));
        assert_eq!(
            f.read_page(b, 1, 1, cmd::LOAD | cmd::MODE),
            Ok((vec![0xFF; PAGE_BYTES], vec![0xFF; SPARE_BYTES])),
            "block {b}'s next page erased"
        );
        assert!(!f.is_bad(b));
    }
    for b in TOP {
        for p in 0..2 {
            let (data, spare) = header(b * 2 + p);
            assert_eq!(f.read_page(b, p, 0, cmd::LOAD_FOR_COPY), Ok((data, spare)));
        }
    }
    // a format again: the same bytes
    let before = f.array().to_vec();
    let (data, spare) = header(7);
    f.erase_block(7).unwrap();
    f.write_page((7, 0, 0), Some(&data), None, cmd::PROGRAM).unwrap();
    f.write_page((7, 0, 0), None, Some(&spare), cmd::PROGRAM_SPARE).unwrap();
    assert!(f.array() == before.as_slice());
    let written = FORMATTED.count() + 2 * TOP.len();
    let pages = f
        .array()
        .chunks(PAGE_BYTES + SPARE_BYTES)
        .filter(|c| c.iter().any(|&b| b != 0xFF))
        .count();
    assert_eq!(pages, written);
    assert_eq!(f.nand.n_unmodelled, 0);
}

/// A file's pages written by the driver's writes and read back by its reads, as the phone writes a file \[C:run:
/// 05.50's first start\]: each page read first (`0x03`, `0x00`), then its data written with the mode bit (`0x185`)
/// and its spare bytes after (`0x18A`); read back by the two loads, with and without the mode bit. The block's pages
/// keep their own bytes, and a page programmed twice holds what both left (cells only fall).
#[test]
fn a_file_s_pages_round_trip() {
    let mut f = Fx::new();
    f.initialise().unwrap();
    let block = 512;
    f.erase_block(block).unwrap();
    let page = |p: u16| -> (Vec<u8>, Vec<u8>) {
        (
            (0..PAGE_BYTES).map(|k| (k as u16).wrapping_mul(p + 3) as u8).collect(),
            (0..SPARE_BYTES).map(|k| 0x40 + k as u8 + p as u8).collect(),
        )
    };
    for p in 0..PAGES as u16 {
        let (data, spare) = page(p);
        // the phone reads a page before it writes it: its spare bytes, then the whole page, into the write's buffer
        assert_eq!(
            f.read_page(block, p, 0, cmd::LOAD).map(|x| x.1),
            Ok(vec![0xFF; SPARE_BYTES])
        );
        assert!(f.read_page(block, p, 0, cmd::LOAD_FOR_COPY).is_ok());
        f.write_page((block, p, 0), Some(&data), None, cmd::PROGRAM | cmd::MODE)
            .unwrap();
        f.write_page((block, p, 0), None, Some(&spare), cmd::PROGRAM_SPARE | cmd::MODE)
            .unwrap();
    }
    for p in (0..PAGES as u16).rev() {
        let (data, spare) = page(p);
        assert_eq!(
            f.read_page(block, p, 5, cmd::LOAD_FOR_COPY | cmd::MODE),
            Ok((data, spare.clone()))
        );
        assert_eq!(f.read_page(block, p, 6, cmd::LOAD).map(|x| x.1), Ok(spare));
    }
    // a second program of page 0: what both left
    let (data, _) = page(0);
    f.write_page((block, 0, 0), Some(&[0xF3; PAGE_BYTES]), None, cmd::PROGRAM)
        .unwrap();
    let got = f.read_page(block, 0, 0, cmd::LOAD).unwrap().0;
    assert_eq!(got, data.iter().map(|b| b & 0xF3).collect::<Vec<_>>());
}

/// The driver's copy moves a page with its spare bytes to another block, through one buffer; a page off the array
/// sets the status's error bit, which the driver's program reads as `0x20`.
#[test]
fn a_copy_moves_a_page_and_its_spare_bytes() {
    let mut f = Fx::new();
    let (data, spare) = header(33);
    f.write_page((33, 4, 0), Some(&data), Some(&spare), cmd::PROGRAM)
        .unwrap();
    for mode in [false, true] {
        let to = if mode { 41 } else { 40 };
        assert_eq!(f.copy_page((33, 4), (to, 9), mode), Some(()));
        assert_eq!(
            f.read_page(to, 9, 2, cmd::LOAD_FOR_COPY),
            Ok((data.clone(), spare.clone()))
        );
    }
    assert_eq!(f.write_page((BLOCKS as u16, 0, 0), None, None, cmd::PROGRAM), Err(0x20));
    assert_eq!(f.erase_block(BLOCKS as u16), Err(0x10));
}

/// A block whose first page's sixth spare byte is programmed reads bad to the driver's test, until it is erased.
#[test]
fn a_block_marked_bad_reads_bad_until_it_is_erased() {
    let mut f = Fx::new();
    let mut mark = vec![0xFF; SPARE_BYTES];
    mark[5] = 0x00;
    f.write_page((200, 0, 0), None, Some(&mark), cmd::PROGRAM_SPARE)
        .unwrap();
    assert!(f.is_bad(200));
    assert!(!f.is_bad(199) && !f.is_bad(201));
    f.erase_block(200).unwrap();
    assert!(!f.is_bad(200));
}

#[test]
fn the_handshake_completes_and_the_nand_id_test_passes() {
    let mut f = Fx::new();
    assert_eq!(f.initialise(), Ok(0x0000), "the identity word the driver traces");
    assert_eq!(f.nand.reg(reg::CONFIG), 0x3042);
    assert!(f.nand_id_test());
    assert_eq!(f.nand.buffer(0)[..2], [0xEC, 0x39]);
    // the initialisation's load filled buffer 7 with erased bytes: a blank array
    assert!(f.nand.buffer(7).iter().all(|&b| b == 0xFF));
    assert_eq!(f.nand.n_unmodelled, 0);
    assert_eq!(f.ctx.fx.counters().n_unknown_reads, 0);
    assert_eq!(f.ctx.fx.counters().n_unknown_writes, 0);
}

/// Fills buffer `n` with `data` and its spare bytes with `spare`.
fn fill(f: &mut Fx, n: u32, data: u8, spare: u8) {
    for k in 0..PAGE_BYTES as u32 {
        f.write(n * PAGE_BYTES as u32 + k, Width::W8, u32::from(data));
    }
    for k in 0..SPARE_BYTES as u32 {
        f.write(SPARE_BASE + n * SPARE_BYTES as u32 + k, Width::W8, u32::from(spare));
    }
}

#[test]
fn the_array_keeps_a_page_and_its_spare_bytes_and_a_load_returns_them() {
    let mut f = Fx::new();
    fill(&mut f, 2, 0x5A, 0xA5);
    assert_eq!(f.command(7, 3, 2, cmd::PROGRAM), Some(()));
    // into another buffer, by the driver's plain load
    assert_eq!(f.command(7, 3, 4, cmd::LOAD), Some(()));
    assert!(f.nand.buffer(4).iter().all(|&b| b == 0x5A));
    assert_eq!(f.read(SPARE_BASE + 4 * SPARE_BYTES as u32, Width::W8), 0xA5);
    // bit 8 moves the same data: the driver's copy loads with it
    assert_eq!(f.command(7, 3, 5, cmd::LOAD_FOR_COPY | cmd::MODE), Some(()));
    assert!(f.nand.buffer(5).iter().all(|&b| b == 0x5A));
    // a page beside it stays erased
    assert_eq!(f.command(7, 4, 5, cmd::LOAD), Some(()));
    assert!(f.nand.buffer(5).iter().all(|&b| b == 0xFF));
}

#[test]
fn a_cell_only_falls_until_its_block_is_erased() {
    let mut f = Fx::new();
    fill(&mut f, 0, 0xF0, 0xFF);
    assert_eq!(f.command(9, 0, 0, cmd::PROGRAM), Some(()));
    fill(&mut f, 0, 0x3C, 0xFF);
    assert_eq!(f.command(9, 0, 0, cmd::PROGRAM | cmd::MODE), Some(()));
    assert_eq!(f.command(9, 0, 1, cmd::LOAD), Some(()));
    assert!(
        f.nand.buffer(1).iter().all(|&b| b == 0x30),
        "programmed twice, the two ANDed"
    );
    assert_eq!(f.command(9, 15, 0, cmd::ERASE), Some(()));
    assert_eq!(f.command(9, 0, 1, cmd::LOAD), Some(()));
    assert!(
        f.nand.buffer(1).iter().all(|&b| b == 0xFF),
        "any page of the block names it"
    );
}

#[test]
fn a_spare_only_program_touches_the_spare_bytes_alone() {
    let mut f = Fx::new();
    fill(&mut f, 0, 0x00, 0x77);
    assert_eq!(f.command(3, 1, 0, cmd::PROGRAM_SPARE), Some(()));
    assert_eq!(f.command(3, 1, 2, cmd::LOAD), Some(()));
    assert!(f.nand.buffer(2).iter().all(|&b| b == 0xFF));
    assert_eq!(f.read(SPARE_BASE + 2 * SPARE_BYTES as u32, Width::W8), 0x77);
}

#[test]
fn an_address_past_the_array_sets_the_status_s_error_bit() {
    let mut f = Fx::new();
    assert_eq!(f.command(BLOCKS as u16, 0, 0, cmd::LOAD), Some(()));
    assert_eq!(f.rd(reg::STATUS) & STATUS_ERROR, STATUS_ERROR);
    assert_eq!(f.command(0, PAGES as u16, 0, cmd::LOAD), Some(()));
    assert_eq!(f.rd(reg::STATUS) & STATUS_ERROR, STATUS_ERROR);
    assert_eq!(f.command(0, 0, 0, cmd::LOAD), Some(()));
    assert_eq!(f.rd(reg::STATUS) & STATUS_ERROR, 0, "the next command clears it");
}

#[test]
fn a_reset_keeps_the_array() {
    let mut f = Fx::new();
    fill(&mut f, 0, 0x11, 0x22);
    assert_eq!(f.command(1023, 15, 0, cmd::PROGRAM), Some(()));
    let mut ctx = Ctx::new("reset");
    f.dev().reset(ResetKind::PowerOn, &mut ctx);
    let last = (BLOCKS * PAGES - 1) * (PAGE_BYTES + SPARE_BYTES);
    assert!(f.array()[last..last + PAGE_BYTES].iter().all(|&b| b == 0x11));
    assert_eq!(f.array().len(), BLOCKS * PAGES * (PAGE_BYTES + SPARE_BYTES));
    assert_eq!(
        (f.array().len(), ARRAY_BYTES),
        (8_650_752, 8_650_752),
        "a saved state's cost, the medium's section alone"
    );
}

#[test]
fn a_command_the_model_does_not_carry_never_completes() {
    let mut f = Fx::new();
    f.initialise().unwrap();
    // the driver's wait runs out into its error
    assert_eq!(f.command(1, 0, 2, UNCARRIED), None);
    assert_eq!(f.nand.n_unmodelled, 1);
    assert_eq!(f.command(1, 0, 2, UNCARRIED), None);
    assert_eq!(f.nand.n_unmodelled, 2, "counted every time, announced once");
    // and the adapter still answers what it carries
    assert!(f.nand_id_test());
}

#[test]
fn the_done_bit_drives_the_interrupt_net() {
    let mut f = Fx::new();
    f.wr(reg::COMMAND, cmd::RESET);
    assert!(f.nand.irq_level());
    let i = f.rd(reg::INTERRUPT);
    f.wr(reg::INTERRUPT, i & 0x7FFF);
    assert!(!f.nand.irq_level());
    assert_eq!(f.nets.log, [Cmd::Raise(IRQ.0), Cmd::Lower(IRQ.0)]);
    // without a net, nothing is raised
    let mut stores = Stores::new();
    let array = NandAdapter::add_array(&mut stores, None).unwrap();
    let mut quiet = NandAdapter::new(NandAdapterConfig::default(), array);
    let a = f.access(REG_BASE + reg::COMMAND, Width::W16, AccessKind::Write);
    let cb = f.ctx.fx.enter_callback(true);
    NandDev {
        nand: &mut quiet,
        stores: &mut stores,
    }
    .write(&a, u32::from(cmd::RESET), &mut f.ctx.fx);
    let mut nets = Recorder::default();
    if f.ctx.fx.leave_callback(cb) {
        f.ctx.drain(&mut nets);
    }
    assert!(quiet.irq_level() && nets.log.is_empty());
}

#[test]
fn the_buffers_assemble_their_bytes_in_the_view_s_order() {
    for (order, half, word) in [
        (CellOrder::Le, 0x3412, 0x7856_3412),
        (CellOrder::Be, 0x1234, 0x1234_5678),
    ] {
        let mut f = Fx::new();
        f.nand.cfg.order = order;
        for (i, b) in [0x12u8, 0x34, 0x56, 0x78].into_iter().enumerate() {
            f.write(PAGE_BYTES as u32 + i as u32, Width::W8, u32::from(b));
        }
        assert_eq!(f.nand.buffer(1)[..4], [0x12, 0x34, 0x56, 0x78], "{order:?}");
        assert_eq!(f.read(PAGE_BYTES as u32, Width::W16), half, "{order:?}");
        assert_eq!(f.read(PAGE_BYTES as u32, Width::W32), word, "{order:?}");
        // the spare buffers sit at 0x1000, sixteen bytes each
        f.write(0x1000 + 16, Width::W16, half);
        assert_eq!(f.read(0x1000 + 16, Width::W8), 0x12, "{order:?}");
        assert_eq!(f.nand.peek(PAGE_BYTES as u32, Width::W32), Some(word));
    }
}

#[test]
fn an_offset_outside_the_buffers_and_the_file_reaches_the_discovery_hook() {
    let mut f = Fx::new();
    let _ = f.read(0x1200, Width::W16);
    let _ = f.rd(0x30);
    f.wr(0x30, 1);
    assert_eq!(f.ctx.fx.counters().n_unknown_reads, 2);
    assert_eq!(f.ctx.fx.counters().n_unknown_writes, 1);
}

/// The array is the node's medium: laid as given, or erased where nothing is laid; a medium of another length is
/// refused with a message; an erase lands in the node's store.
#[test]
fn the_array_is_a_store_laid_as_given() {
    let mut stores = Stores::new();
    let mut laid = vec![0xFFu8; ARRAY_BYTES];
    laid[..PAGE_BYTES].fill(0x42);
    let array = NandAdapter::add_array(&mut stores, Some(laid.into_boxed_slice())).unwrap();
    let mut f = Fx::new();
    f.stores = stores;
    f.nand = NandAdapter::new(NandAdapterConfig::default(), array);
    assert_eq!(f.command(0, 0, 3, cmd::LOAD), Some(()));
    assert!(f.nand.buffer(3).iter().all(|&b| b == 0x42), "the page as laid");
    assert_eq!(f.command(0, 0, 3, cmd::ERASE), Some(()));
    assert!(
        f.array()[..PAGE_BYTES].iter().all(|&b| b == 0xFF),
        "erased in the store"
    );
    let why = NandAdapter::add_array(&mut Stores::new(), Some(vec![0u8; 16].into_boxed_slice())).unwrap_err();
    assert_eq!(
        why,
        "the NAND laid is 16 bytes; its array is 8650752 (1024 blocks of 16 pages of 512 + 16 bytes)"
    );
    let fresh = Fx::new();
    assert!(fresh.array().iter().all(|&b| b == 0xFF), "nothing laid: erased");
}
