// SPDX-License-Identifier: MPL-2.0

//! NAND behind an adapter (`ngfxe-desc`'s `NandKind::BehindAdapter`): the TIKU EDGE boards' "combo adapter + 64M NAND"
//! on the flash interface's chip select 1. The processor sees the adapter's eight page buffers, their spare bytes and a
//! file of 16-bit registers on a NOR-like bus, never the NAND's latches. Its window (the board's `0x02000000` on the
//! 6230):
//!
//! | Offset | What |
//! |---|---|
//! | `+0x0000`–`+0x0FFF` | eight 512-byte data buffers, `n × 512` |
//! | `+0x1000`–`+0x107F` | eight 16-byte spare buffers, `0x1000 + n × 16` |
//! | `+0x1400` | the adapter's identity word (read once at initialisation and traced) |
//! | `+0x1402`, `+0x1404`, `+0x1406` | the block; the page (`<< 8`) and the count; the buffer a command uses |
//! | `+0x1420` | the command: a write starts it |
//! | `+0x1422` | the configuration word: what is written reads back |
//! | `+0x1440` | the status: bit 15 busy, bit 7 an error |
//! | `+0x1442` | the interrupt word: bit 15 done; written back with the bit clear, it clears |
//! | `+0x144A`, `+0x144C`, `+0x144E` | three words a driver sets |
//!
//! The TIKU EDGE firmware's driver (05.50) \[C:fw\]: its initialisation writes command `0xF3`, writes the
//! configuration and reads it back four times (a mismatch fails it), clears the done bit, loads a page (`0x03`), polls
//! busy clear, writes `0xF0`, polls busy clear and reads the identity word. Every command waits for busy clear, clears
//! done, writes the address words and the command, and polls done. The NAND-id self-test reads the NAND's id with
//! command `0x0C` into a buffer and wants its first two bytes non-zero.
//!
//! The model answers that much over a blank array \[S\]. A command completes at once (busy never reads set; done is set
//! as it is written):
//! - a load (`0x00`, `0x03`) copies a page of the array into a buffer;
//! - a program (`0x85`; `0x8A` its spare bytes alone) ANDs a buffer into a page, as a NAND's cells only fall: a data
//!   program carries the buffer's spare bytes as they stand \[S\];
//! - an erase (`0x94`) sets the block;
//! - `0x0C` writes the NAND's maker and device codes ([`NandAdapterConfig::nand_id`]) into the buffer's first two
//!   bytes;
//! - `0xF0` and `0xF3` complete.
//!
//! Bit 8 of a load or a program is a mode the model ignores \[D: the driver's copy loads with it and programs the
//! whole page with it, so it moves the data; only its error rule tells it apart, and no error is modelled\]. An address
//! past the array sets the status's error bit, which the driver reads after every command \[S\]. Any other command
//! never completes: it is counted and announced once, and the driver's wait runs out into its own error. The done bit
//! drives the adapter's interrupt output ([`NandAdapterConfig::irq`]) as a level \[S\].
//!
//! The array is a medium of the node's (`ngfxe-desc`'s slot `nand`): a store in the node's arena
//! ([`NandAdapter::add_array`]), laid from the session's media or erased, and kept across a reset. The node saves it in
//! its own `medium` section (`ngfxe-emu-bus`'s `MediumState`), not in the adapter's. The adapter reaches it through the
//! node's dispatch ([`NandDev`]). A phone's first start on an erased array formats it \[C:run\].
//!
//! The buffers' bytes are assembled into halfwords and words in the view's order ([`CellOrder`]): byte `n` of a
//! buffer is the NAND's byte `n`.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec;

use ngfxe_emu_bus::{Device, Fidelity, Rung, Stores, regs};
use ngfxe_emu_core::{Access, Ctx, Effects, NetId, ResetKind, StoreId, Stream, Width};

use crate::nor::CellOrder;

/// The page buffers.
pub const BUFFERS: usize = 8;
/// A data buffer's bytes: one page.
pub const PAGE_BYTES: usize = 512;
/// A spare buffer's bytes.
pub const SPARE_BYTES: usize = 16;
/// Where the spare buffers start.
pub const SPARE_BASE: u32 = 0x1000;
/// Where the register file starts; [`REGS`]' offsets are from here.
pub const REG_BASE: u32 = 0x1400;
/// The window the model answers: everything to the last register.
pub const SPAN: u32 = 0x1450;

/// The register file's offsets, from [`REG_BASE`].
pub mod reg {
    /// The adapter's identity word.
    pub const IDENTITY: u32 = 0x00;
    /// The block a command addresses.
    pub const BLOCK: u32 = 0x02;
    /// The page (`(page & 0x1F) << 8`) and the count of pages (`+1`).
    pub const PAGE: u32 = 0x04;
    /// The buffer a command uses (0–7).
    pub const BUFFER: u32 = 0x06;
    /// The command: a write starts it.
    pub const COMMAND: u32 = 0x20;
    /// The configuration word.
    pub const CONFIG: u32 = 0x22;
    /// The status.
    pub const STATUS: u32 = 0x40;
    /// The interrupt word.
    pub const INTERRUPT: u32 = 0x42;
    /// The first of the three words a driver sets.
    pub const MODE_A: u32 = 0x4A;
    /// The second.
    pub const MODE_B: u32 = 0x4C;
    /// The third.
    pub const MODE_C: u32 = 0x4E;
}

/// The status word's busy bit: polled clear before a command \[C:fw\].
pub const STATUS_BUSY: u16 = 0x8000;
/// The interrupt word's done bit: polled set after a command \[C:fw\].
pub const DONE: u16 = 0x8000;

/// The array's blocks \[C:run: a first boot's format reaches block 1,023\].
pub const BLOCKS: usize = 1024;
/// A block's pages \[C:run: a first boot's format touches 1,001 blocks up to the last, and no page past 15; the parts
/// list's 64 Mbit is 1,024 blocks of 16 pages\]. The address word carries five bits of page.
pub const PAGES: usize = 16;
/// A page in the array: its data and its spare bytes.
const CELL: usize = PAGE_BYTES + SPARE_BYTES;
/// The array's bytes, the medium's length: [`BLOCKS`] of [`PAGES`] pages, each its data then its spare bytes.
pub const ARRAY_BYTES: usize = BLOCKS * PAGES * CELL;
/// An erased cell's byte: what an array no one laid holds.
pub const ERASED: u8 = 0xFF;
/// The status's error bit \[C:fw: the driver's test after a program or an erase\].
pub const STATUS_ERROR: u16 = 0x0080;

/// The commands this model carries \[C:fw\]: the driver's.
pub mod cmd {
    /// Load a page into a buffer: the load the driver reads a page's spare bytes with, and (with [`MODE`]) its
    /// bad-block test's.
    pub const LOAD: u16 = 0x03;
    /// Load a page into a buffer: the load the driver reads a whole page with, and its copy's.
    pub const LOAD_FOR_COPY: u16 = 0x00;
    /// Bit 8: a mode of a load or a program, which the model ignores.
    pub const MODE: u16 = 0x100;
    /// Program a buffer into a page.
    pub const PROGRAM: u16 = 0x85;
    /// Program a buffer's spare bytes alone \[D: the driver's only use of it passes no data\].
    pub const PROGRAM_SPARE: u16 = 0x8A;
    /// Erase a block.
    pub const ERASE: u16 = 0x94;
    /// Read the NAND's id into a buffer.
    pub const READ_ID: u16 = 0x0C;
    /// The reset the driver issues after its first load.
    pub const RESET: u16 = 0xF0;
    /// The reset the initialisation issues first.
    pub const RESET_INIT: u16 = 0xF3;
}

/// The registers, as halfword slots from [`REG_BASE`].
const NREGS: usize = (reg::MODE_C as usize >> 1) + 1;

/// What one adapter answers with, and how it is wired.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct NandAdapterConfig {
    /// The name in every diagnostic.
    pub name: &'static str,
    /// The identity word at `+0x1400`.
    pub identity: u16,
    /// The NAND's maker and device codes, the first two bytes command `0x0C` writes.
    pub nand_id: [u8; 2],
    /// The order the buffers' bytes are assembled in: the view's.
    pub order: CellOrder,
    /// The net the done bit drives, where the board wires one.
    pub irq: Option<NetId>,
}

impl Default for NandAdapterConfig {
    /// The TIKU EDGE boards' adapter: the identity word `0x0000` \[S: the firmware traces it and compares it nowhere\];
    /// the NAND's id `0xEC`, `0x39` \[S: Samsung's 64 Mbit 1.8 V NAND's maker and device codes; the self-test asks only
    /// that both be non-zero\].
    fn default() -> Self {
        NandAdapterConfig {
            name: "nand-adapter",
            identity: 0x0000,
            nand_id: [0xEC, 0x39],
            order: CellOrder::Le,
            irq: None,
        }
    }
}

/// The adapter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NandAdapter {
    /// Its configuration.
    pub cfg: NandAdapterConfig,
    /// The registers, indexed by offset from [`REG_BASE`] / 2.
    reg: [u16; NREGS],
    /// The data buffers.
    data: Box<[u8]>,
    /// The spare buffers.
    spare: [u8; BUFFERS * SPARE_BYTES],
    /// The array's store in the node's arena: the medium, which the node saves.
    array: StoreId,
    /// The command just written, which [`NandDev`] carries out before the access returns. Never set between accesses,
    /// so not state.
    pending: Option<u16>,
    /// Commands written.
    pub n_commands: u64,
    /// Commands written that the model does not carry (they never complete).
    pub n_unmodelled: u64,
    /// The command values already announced, one bit each (a command is 9 bits).
    announced: [u64; 8],
}

/// The `nand` section's version.
pub const STATE_VERSION: u32 = 2;
/// The section's leaf; the node composes the name.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("nand", STATE_VERSION);

impl ngfxe_emu_state::Visit for NandAdapter {
    fn visit(&mut self, v: &mut dyn ngfxe_emu_state::Visitor) {
        v.name_field("reg");
        v.u16s(&mut self.reg);
        v.name_field("data");
        v.bytes(&mut self.data);
        v.name_field("spare");
        v.bytes(&mut self.spare);
        v.name_field("n_commands");
        v.u64(&mut self.n_commands);
        v.name_field("n_unmodelled");
        v.u64(&mut self.n_unmodelled);
        v.name_field("announced");
        v.u64s(&mut self.announced);
    }
}

impl NandAdapter {
    /// A new adapter at its power-on reset over the array in `array` ([`NandAdapter::add_array`]): registers zero,
    /// buffers erased.
    #[must_use]
    pub fn new(cfg: NandAdapterConfig, array: StoreId) -> NandAdapter {
        NandAdapter {
            cfg,
            reg: [0; NREGS],
            data: vec![ERASED; BUFFERS * PAGE_BYTES].into_boxed_slice(),
            spare: [ERASED; BUFFERS * SPARE_BYTES],
            array,
            pending: None,
            n_commands: 0,
            n_unmodelled: 0,
            announced: [0; 8],
        }
    }

    /// Adds the array's store to the node's arena: the medium `laid`, or erased where nothing was laid.
    ///
    /// # Errors
    ///
    /// A message for a medium whose length is not [`ARRAY_BYTES`].
    pub fn add_array(stores: &mut Stores, laid: Option<Box<[u8]>>) -> Result<StoreId, String> {
        let bytes = match laid {
            Some(b) if b.len() == ARRAY_BYTES => b,
            Some(b) => {
                return Err(format!(
                    "the NAND laid is {} bytes; its array is {ARRAY_BYTES} ({BLOCKS} blocks of {PAGES} pages of \
                     {PAGE_BYTES} + {SPARE_BYTES} bytes)",
                    b.len()
                ));
            }
            None => vec![ERASED; ARRAY_BYTES].into_boxed_slice(),
        };
        Ok(stores.add("nand", bytes))
    }

    /// The array's store in the node's arena.
    #[must_use]
    pub const fn array_store(&self) -> StoreId {
        self.array
    }

    /// The array as `stores` hold it ([`ARRAY_BYTES`]).
    #[must_use]
    pub fn array<'s>(&self, stores: &'s Stores) -> &'s [u8] {
        stores.bytes(self.array)
    }

    /// A register's value.
    #[must_use]
    pub const fn reg(&self, off: u32) -> u16 {
        self.reg[(off >> 1) as usize]
    }

    /// The data buffer `n`.
    #[must_use]
    pub fn buffer(&self, n: usize) -> &[u8] {
        &self.data[n * PAGE_BYTES..(n + 1) * PAGE_BYTES]
    }

    /// Whether the done bit is set: the interrupt output's level.
    #[must_use]
    pub const fn irq_level(&self) -> bool {
        self.reg(reg::INTERRUPT) & DONE != 0
    }

    /// The array's bytes of the block and page the address words name; `None` past the array.
    fn page_at(&self) -> Option<usize> {
        let block = usize::from(self.reg(reg::BLOCK));
        let page = usize::from((self.reg(reg::PAGE) >> 8) & 0x1F);
        (block < BLOCKS && page < PAGES).then_some((block * PAGES + page) * CELL)
    }

    /// The array's page `at` into buffer `n`.
    fn load(&mut self, stores: &Stores, n: usize, at: usize) {
        let array = stores.bytes(self.array);
        self.data[n * PAGE_BYTES..(n + 1) * PAGE_BYTES].copy_from_slice(&array[at..at + PAGE_BYTES]);
        self.spare[n * SPARE_BYTES..(n + 1) * SPARE_BYTES].copy_from_slice(&array[at + PAGE_BYTES..at + CELL]);
    }

    /// Buffer `n` into the array's page `at`: a cell falls, never rises.
    fn program(&self, stores: &mut Stores, n: usize, at: usize) {
        let data = &self.data[n * PAGE_BYTES..(n + 1) * PAGE_BYTES];
        let spare = &self.spare[n * SPARE_BYTES..(n + 1) * SPARE_BYTES];
        for (c, b) in stores.bytes_mut(self.array)[at..at + CELL]
            .iter_mut()
            .zip(data.iter().chain(spare))
        {
            *c &= *b;
        }
        stores.mark_dirty(self.array, at as u32, CELL as u32);
    }

    /// Buffer `n`'s spare bytes into the array's page `at`.
    fn program_spare(&self, stores: &mut Stores, n: usize, at: usize) {
        let spare = &self.spare[n * SPARE_BYTES..(n + 1) * SPARE_BYTES];
        for (c, b) in stores.bytes_mut(self.array)[at + PAGE_BYTES..at + CELL]
            .iter_mut()
            .zip(spare)
        {
            *c &= *b;
        }
        stores.mark_dirty(self.array, (at + PAGE_BYTES) as u32, SPARE_BYTES as u32);
    }

    /// The block `at` falls in, erased.
    fn erase(&self, stores: &mut Stores, at: usize) {
        let block = at - at % (PAGES * CELL);
        stores.bytes_mut(self.array)[block..block + PAGES * CELL].fill(ERASED);
        stores.mark_dirty(self.array, block as u32, (PAGES * CELL) as u32);
    }

    /// The buffer a command uses: the low three bits of the buffer word.
    fn buffer_index(&self) -> usize {
        usize::from(self.reg(reg::BUFFER) & 7)
    }

    /// The done bit set, and its net raised.
    fn complete(&mut self, fx: &mut Effects) {
        let i = (reg::INTERRUPT >> 1) as usize;
        self.reg[i] |= DONE;
        if let Some(net) = self.cfg.irq {
            fx.raise(net);
        }
    }

    fn rd_latch(&mut self, a: &Access, _: &mut Effects) -> u32 {
        u32::from(self.reg(a.off & !1))
    }

    fn wr_latch(&mut self, a: &Access, _: &mut Effects, v: u32) {
        self.reg[(a.off >> 1) as usize] = v as u16;
    }

    fn rd_identity(&mut self, _: &Access, _: &mut Effects) -> u32 {
        u32::from(self.cfg.identity)
    }

    fn rd_status(&mut self, _: &Access, _: &mut Effects) -> u32 {
        u32::from(self.reg(reg::STATUS))
    }

    /// The interrupt word takes what is written; with bit 15 written clear, the done bit and its net fall.
    fn wr_interrupt(&mut self, _: &Access, fx: &mut Effects, v: u32) {
        let was = self.irq_level();
        self.reg[(reg::INTERRUPT >> 1) as usize] = v as u16;
        if let Some(net) = self.cfg.irq {
            match (was, self.irq_level()) {
                (true, false) => fx.lower(net),
                (false, true) => fx.raise(net),
                _ => {}
            }
        }
    }

    /// A write to the command register: latched, and carried out by [`NandDev`] before the access returns
    /// ([`NandAdapter::command`]).
    fn wr_command(&mut self, _: &Access, _: &mut Effects, v: u32) {
        self.reg[(reg::COMMAND >> 1) as usize] = v as u16;
        self.pending = Some(v as u16);
    }

    /// Carries out a command: one the model carries completes at once, any other never completes.
    fn command(&mut self, a: &Access, stores: &mut Stores, fx: &mut Effects, v: u16) {
        let c = v & 0x01FF;
        self.n_commands = self.n_commands.wrapping_add(1);
        let n = self.buffer_index();
        let base = c & !cmd::MODE;
        self.reg[(reg::STATUS >> 1) as usize] = 0;
        match base {
            cmd::LOAD | cmd::LOAD_FOR_COPY | cmd::PROGRAM | cmd::PROGRAM_SPARE | cmd::ERASE => match self.page_at() {
                Some(at) if base == cmd::PROGRAM => self.program(stores, n, at),
                Some(at) if base == cmd::PROGRAM_SPARE => self.program_spare(stores, n, at),
                Some(at) if base == cmd::ERASE => self.erase(stores, at),
                Some(at) => self.load(stores, n, at),
                None => self.reg[(reg::STATUS >> 1) as usize] = STATUS_ERROR,
            },
            cmd::READ_ID => self.data[n * PAGE_BYTES..n * PAGE_BYTES + 2].copy_from_slice(&self.cfg.nand_id),
            cmd::RESET | cmd::RESET_INIT => {}
            _ => {
                self.n_unmodelled = self.n_unmodelled.wrapping_add(1);
                let (w, b) = (usize::from(c >> 6), c & 63);
                if self.announced[w] & (1 << b) == 0 {
                    self.announced[w] |= 1 << b;
                    fx.print(
                        Stream::Stderr,
                        format_args!(
                            "{}: command 0x{c:03X} at pc=0x{:08X} is not modelled; it never completes",
                            self.cfg.name, a.origin.pc
                        ),
                    );
                }
                return;
            }
        }
        self.complete(fx);
    }

    /// A buffer's bytes as one access of `w` at `off`, in the configured order.
    fn buf_read(&self, off: u32, w: Width) -> u32 {
        let off = off as usize;
        let bytes: &[u8] = if off < SPARE_BASE as usize {
            &self.data
        } else {
            &self.spare
        };
        let at = if off < SPARE_BASE as usize {
            off
        } else {
            off - SPARE_BASE as usize
        };
        let n = w.bytes() as usize;
        let mut v = 0u32;
        for i in 0..n {
            let b = u32::from(bytes.get(at + i).copied().unwrap_or(0xFF));
            v |= match self.cfg.order {
                CellOrder::Le => b << (8 * i),
                CellOrder::Be => b << (8 * (n - 1 - i)),
            };
        }
        v
    }

    fn buf_write(&mut self, off: u32, w: Width, v: u32) {
        let off = off as usize;
        let n = w.bytes() as usize;
        let order = self.cfg.order;
        let (bytes, at): (&mut [u8], usize) = if off < SPARE_BASE as usize {
            (&mut self.data, off)
        } else {
            (&mut self.spare, off - SPARE_BASE as usize)
        };
        for i in 0..n {
            let shift = match order {
                CellOrder::Le => 8 * i,
                CellOrder::Be => 8 * (n - 1 - i),
            };
            if let Some(b) = bytes.get_mut(at + i) {
                *b = (v >> shift) as u8;
            }
        }
    }

    /// Whether `off` is a byte of a data buffer (`+0x0000`–`+0x0FFF`, up to the spare buffers) or a spare buffer.
    const fn in_buffers(off: u32) -> bool {
        off < SPARE_BASE + (BUFFERS * SPARE_BYTES) as u32
    }
}

regs! {
    /// The register file, offsets from [`REG_BASE`]; any other offset above the buffers reaches the discovery hook.
    pub const REGS: RegTable<NandAdapter> = "nand-adapter.regs" {
        0x00 IDENTITY  L1 off r(NandAdapter::rd_identity);
        0x02 BLOCK     L1 off rw(NandAdapter::rd_latch, NandAdapter::wr_latch);
        0x04 PAGE      L1 off rw(NandAdapter::rd_latch, NandAdapter::wr_latch);
        0x06 BUFFER    L1 off rw(NandAdapter::rd_latch, NandAdapter::wr_latch);
        0x20 COMMAND   L1 off rw(NandAdapter::rd_latch, NandAdapter::wr_command);
        0x22 CONFIG    L1 off rw(NandAdapter::rd_latch, NandAdapter::wr_latch);
        0x40 STATUS    L1 off r(NandAdapter::rd_status);
        0x42 INTERRUPT L1 off rw(NandAdapter::rd_latch, NandAdapter::wr_interrupt);
        0x4A MODE_A    L1 off rw(NandAdapter::rd_latch, NandAdapter::wr_latch);
        0x4C MODE_B    L1 off rw(NandAdapter::rd_latch, NandAdapter::wr_latch);
        0x4E MODE_C    L1 off rw(NandAdapter::rd_latch, NandAdapter::wr_latch);
    }
}

/// The adapter as a [`Device`] of its node: a split borrow of the adapter and the node's stores, made by the node's
/// dispatch for each access, so a command reaches the array (as [`NorDev`](crate::nor::NorDev) does for the NOR).
#[derive(Debug)]
pub struct NandDev<'a> {
    /// The adapter.
    pub nand: &'a mut NandAdapter,
    /// The node's stores (the array is one of them).
    pub stores: &'a mut Stores,
}

impl NandAdapter {
    /// The buffers' bytes and the registers as they read (no read of this model has a side effect).
    #[must_use]
    pub fn peek(&self, off: u32, width: Width) -> Option<u32> {
        if Self::in_buffers(off) {
            return Some(self.buf_read(off, width));
        }
        let r = off.wrapping_sub(REG_BASE);
        match r {
            reg::IDENTITY => Some(u32::from(self.cfg.identity)),
            _ if (r as usize >> 1) < NREGS => Some(u32::from(self.reg(r & !1))),
            _ => None,
        }
    }

    /// The registers to zero and the buffers erased; the array and the counters are kept.
    pub fn reset(&mut self) {
        self.reg = [0; NREGS];
        self.data.fill(ERASED);
        self.spare.fill(ERASED);
        self.pending = None;
    }
}

impl Device for NandDev<'_> {
    // Its known-limitations row is `ngfxe-part-mem::nand-adapter`.
    const FIDELITY: Fidelity = Fidelity {
        device: "nand-adapter",
        rung: Rung::L1,
        target: Rung::L2,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        if NandAdapter::in_buffers(a.off) {
            return self.nand.buf_read(a.off, a.width);
        }
        let r = Access {
            off: a.off.wrapping_sub(REG_BASE),
            ..*a
        };
        REGS.read(self.nand, &r, fx)
    }

    fn write(&mut self, a: &Access, value: u32, fx: &mut Effects) {
        if NandAdapter::in_buffers(a.off) {
            self.nand.buf_write(a.off, a.width, value);
            return;
        }
        let r = Access {
            off: a.off.wrapping_sub(REG_BASE),
            ..*a
        };
        REGS.write(self.nand, &r, value, fx);
        if let Some(c) = self.nand.pending.take() {
            self.nand.command(a, self.stores, fx, c);
        }
    }

    /// As [`NandAdapter::peek`].
    fn peek(&self, off: u32, width: Width) -> Option<u32> {
        self.nand.peek(off, width)
    }

    /// As [`NandAdapter::reset`].
    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        self.nand.reset();
    }
}
