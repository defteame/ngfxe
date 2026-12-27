// SPDX-License-Identifier: MPL-2.0

//! The die: both command sets, the planes, timed program / erase / suspend against machine time, read-while-write
//! banks, and the dirty map over its array.
//!
//! The array is a store of the node's ([`ngfxe_emu_bus::Stores`]), the same bytes that back the attachment's region,
//! so what the die holds and what the CPU fetches cannot diverge. Every method that touches the array takes the
//! stores. Programming ANDs (a 1 comes back only with an erase). The cells change when an operation starts, and the
//! operation retires at the next access after its end (`settle`): completion depends on machine time, never on how
//! often the firmware polls.
//!
//! The dirty map is the die store's [`DirtyMap`](ngfxe_emu_bus::DirtyMap) at 4 KiB chunks, kept for a die of at most
//! 64 MiB (`dirty_ok`). Every write to the array marks its chunks (a program, an erase, a host load through
//! [`Nor::mark_written`]), and a restore marks exactly the chunks it restored. The map so covers every chunk that
//! differs from the die as laid, and a save compares only those.
//!
//! The state is raw integers: the modes, the pending sequence, the operation, the fault and the enums are kept as
//! integers, each decoded with a default arm, so any value a section carries (an out-of-range one too) is decoded the
//! same way on every load.

use ngfxe_emu_bus::Stores;
use ngfxe_emu_core::{Access, AccessKind, Effects, ResultCode, StoreId, Time, Width};

use super::cmd::{
    AMD_AUTOSELECT, AMD_CMD_MASK, AMD_ERASE_CHIP, AMD_ERASE_SECTOR, AMD_ERASE_SETUP, AMD_PROGRAM, AMD_RESET,
    AMD_SET_CFGREG, AMD_SUSPEND, AMD_UNLOCK_ADDR1, AMD_UNLOCK_ADDR2, AMD_UNLOCK1, AMD_UNLOCK2, DQ2, DQ3, DQ5, DQ6, DQ7,
    INTEL_CFI_QUERY, INTEL_CLEAR_STATUS, INTEL_CONFIRM, INTEL_ERASE_SETUP, INTEL_LOCK_SETUP, INTEL_PROGRAM1,
    INTEL_PROGRAM2, INTEL_READ_ARRAY, INTEL_READ_ID, INTEL_READ_STATUS, INTEL_SET_RCR, INTEL_SUSPEND,
    INTEL_WRITE_BUFFER, PLANE_MASK, SR_ERASE_ERR, SR_ERASE_SUSP, SR_ERROR_MASK, SR_LOCKED, SR_PROGRAM_ERR, SR_READY,
    SR_VPP_LOW,
};
use super::geometry::{NorGeometry, sector_of};
use super::planes;

/// The array's unit in a snapshot and in the dirty map.
pub const CHUNK: usize = 4096;
/// The dirty map's chunk shift.
pub const CHUNK_SHIFT: u8 = 12;
/// The largest die the dirty map covers (64 MiB); a larger die is compared whole.
pub const DIRTY_MAX: usize = 64 << 20;
/// The most banks whose read modes a die keeps ([`Nor::bank_modes`]).
pub const BANK_MODES_MAX: u32 = 32;

/// The command set (a build fact saved as a `u32`).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
#[repr(u32)]
pub enum Cmdset {
    /// AMD/JEDEC, with unlock cycles and DQ status: RH-20 06.34's primary part and both Samsung parts.
    #[default]
    Amd = 0,
    /// Intel/Sharp Extended Command Set, with a status register.
    Intel = 1,
}

/// The order the die's 16-bit cells are laid in its store. It must be the order in which the attached view assembles a
/// halfword, so that the die and the processor read the same bytes alike. A wiring fact of the node, not state:
/// big-endian on the UPP's view, little-endian on TIKU's.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub enum CellOrder {
    /// The cell's high byte first (the UPP's big-endian view).
    #[default]
    Be,
    /// The cell's low byte first (a little-endian view).
    Le,
}

impl CellOrder {
    /// The cell at `m[0..2]`.
    #[must_use]
    pub const fn load(self, m0: u8, m1: u8) -> u16 {
        match self {
            CellOrder::Be => ((m0 as u16) << 8) | m1 as u16,
            CellOrder::Le => ((m1 as u16) << 8) | m0 as u16,
        }
    }

    /// The two bytes `v` is laid as, lowest address first.
    #[must_use]
    pub const fn lay(self, v: u16) -> [u8; 2] {
        match self {
            CellOrder::Be => v.to_be_bytes(),
            CellOrder::Le => v.to_le_bytes(),
        }
    }

    /// The byte at an address's lane of the cell `hw` (`odd`: the cell's second byte).
    #[must_use]
    pub const fn lane(self, hw: u16, odd: bool) -> u16 {
        match (self, odd) {
            (CellOrder::Be, false) | (CellOrder::Le, true) => hw >> 8,
            (CellOrder::Be, true) | (CellOrder::Le, false) => hw & 0xFF,
        }
    }

    /// A word from the cells at its lower and its upper address.
    #[must_use]
    pub const fn word(self, lower: u16, upper: u16) -> u32 {
        match self {
            CellOrder::Be => ((lower as u32) << 16) | upper as u32,
            CellOrder::Le => ((upper as u32) << 16) | lower as u32,
        }
    }
}

/// The triple the firmware compares against its accept table. `ext` 0xFFFF is the table's wildcard, never a value a
/// device reports.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct NorJedec {
    /// Manufacturer.
    pub mfr: u16,
    /// Device.
    pub dev: u16,
    /// Extended id: one of a candidate set; no behaviour depends on it.
    pub ext: u16,
}

/// The die's configuration, and the ratio that converts its accesses' master time.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct NorConfig {
    /// The name in every diagnostic.
    pub name: &'static str,
    /// The sector map.
    pub geom: NorGeometry,
    /// The command set.
    pub cmdset: Cmdset,
    /// What the identify sequence answers.
    pub jedec: NorJedec,
    /// The device id's words 2 and 3, which an AMD-set part whose word 1 reads `xx7E` answers at autoselect words
    /// `0x0E` and `0x0F` ([`planes::AMD_AUTOSELECT_WIDE`]). `None`, the default: the die answers words 0 to 3 alone and
    /// those two reach the discovery hook. A part fact the section does not save: its facts are words 0 to 3.
    pub device_words: Option<[u16; 2]>,
    /// The Intel read configuration register's reset value \[S\]; that it resets to asynchronous read is \[C\]. The
    /// default 0 matches the reference implementation's recorded runs (a section fact).
    pub rcr_reset: u16,
    /// One word program, in machine ticks; 0 is ready on the first poll.
    pub t_program: u64,
    /// One erase of a sector of the largest size.
    pub t_erase: u64,
    /// One erase of a smaller (parameter) sector; 0: `t_erase`.
    pub t_erase_small: u64,
    /// Erase-suspend latency: from the command until the die answers as suspended.
    pub t_suspend: u64,
    /// The AMD set: whether a word may be programmed into another sector while an erase is suspended, after which the
    /// die is back in the suspended erase, as the parts' sheets have it (`doc:Samsung K8S6415ET(B)B, Rev 1.1, January
    /// 2006`, p.10 note 10, p.16 and p.17 table 10). `false`, the default: the program takes the erase's place, whose
    /// rest is dropped (its cells are erased already). A part fact the section does not save.
    pub suspended_program: bool,
    /// Master ticks per machine tick: an access's [`Time`] divided by this is the die's tick (90 on UPP boards: 2.34
    /// GHz over the 26 MHz system clock). Wiring, not state; 0 is taken as 1.
    pub master_per_tick: u64,
    /// The cells' order in its store ([`CellOrder`]): wiring, not state.
    pub order: CellOrder,
}

impl Default for NorConfig {
    fn default() -> Self {
        NorConfig {
            name: "nor",
            geom: NorGeometry::default(),
            cmdset: Cmdset::Amd,
            jedec: NorJedec::default(),
            device_words: None,
            rcr_reset: 0,
            t_program: 0,
            t_erase: 0,
            t_erase_small: 0,
            t_suspend: 0,
            suspended_program: false,
            master_per_tick: 1,
            order: CellOrder::Be,
        }
    }
}

impl NorConfig {
    /// Sets the four busy windows.
    pub fn set_ticks(&mut self, t: super::geometry::NorTicks) {
        self.t_program = t.program;
        self.t_erase = t.erase;
        self.t_erase_small = t.erase_small;
        self.t_suspend = t.suspend;
    }
}

/// Why the die or its attachment was refused.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum NorError {
    /// A bad argument (`ERR_INVAL`).
    Inval,
    /// A manufacturer with no known command set (`ERR_UNSUPPORTED`).
    Unsupported,
    /// The region table did not take the window (its result).
    Space(ResultCode),
}

impl NorError {
    /// The result code.
    #[must_use]
    pub const fn code(self) -> ResultCode {
        match self {
            NorError::Inval => ResultCode::ErrInval,
            NorError::Unsupported => ResultCode::ErrUnsupported,
            NorError::Space(c) => c,
        }
    }
}

/// What a read of the array window answers.
pub mod mode {
    /// The array.
    pub const ARRAY: u32 = 0;
    /// AMD autoselect / Intel read-identifier.
    pub const ID: u32 = 1;
    /// After 0x98.
    pub const CFI: u32 = 2;
    /// Intel only: after 0x70, or automatically on a program or erase start.
    pub const STATUS: u32 = 3;
}

/// The embedded operation.
pub mod op {
    /// None.
    pub const NONE: u32 = 0;
    /// A program.
    pub const PROGRAM: u32 = 1;
    /// An erase.
    pub const ERASE: u32 = 2;
}

/// A fault a test may inject, consumed when the operation completes.
pub mod fault {
    /// None.
    pub const NONE: u32 = 0;
    /// Intel SR.4 / AMD DQ5 on a program.
    pub const PROGRAM: u32 = 1;
    /// Intel SR.5 / AMD DQ5 on an erase.
    pub const ERASE: u32 = 2;
    /// Intel SR.3: the firmware maps it to 3.
    pub const VPP: u32 = 3;
    /// Intel SR.1: the firmware maps it to 5.
    pub const LOCKED: u32 = 4;
}

/// The command-cycle sequence in progress (a `u8` of state).
pub mod pend {
    /// Nothing pending.
    pub const NONE: u8 = 0;
    /// 0xA0 seen; the next write is the data.
    pub const AMD_PROGRAM: u8 = 1;
    /// 0x80 seen; awaiting the unlock and 0x30 / 0x10.
    pub const AMD_ERASE: u8 = 2;
    /// 0x40 / 0x10 seen.
    pub const INTEL_PROGRAM: u8 = 3;
    /// 0x20 seen; awaiting the 0xD0 confirm.
    pub const INTEL_ERASE: u8 = 4;
    /// 0x60 seen; awaiting 0x01 / 0xD0 / 0x03.
    pub const INTEL_LOCK: u8 = 5;
    /// 0xE8 seen; the next write is (words − 1).
    pub const INTEL_BUF_COUNT: u8 = 6;
    /// The buffered words.
    pub const INTEL_BUF_DATA: u8 = 7;
    /// Awaiting the buffered program's confirm.
    pub const INTEL_BUF_CONFIRM: u8 = 8;
}

/// The complement of `bits` in 16 bits.
const fn clr(bits: u16) -> u16 {
    !bits
}

/// What a read of the die from another master answers from ([`Nor::reads_key`]).
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub struct ReadsKey {
    mode: u32,
    op: u32,
    op_off: u32,
    op_sector: (u32, u32),
    busy_until: u64,
    suspend: (bool, u64),
    op_failed: bool,
    changes: (u64, u64),
}

/// What the reads of a loop that polls the die answer from ([`Nor::poll_key`]).
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub struct PollKey {
    reads: ReadsKey,
    bank_modes: u64,
    toggles: (u8, u8),
    sr: u16,
    fault: u32,
}

/// The die.
///
/// Each field keeps the width its section saves. Tests set the public ones (an injected fault, a timing window), and
/// reports read them.
#[derive(Clone, Debug)]
pub struct Nor {
    /// The configuration: the part (a build fact) and the busy windows.
    pub cfg: NorConfig,
    /// The array's store (wiring).
    store: StoreId,
    /// The array's size (a build fact).
    mem_bytes: usize,
    /// Whether the store keeps a dirty map (at most 64 MiB; derived from the size).
    dirty_ok: bool,

    /// AMD: how many unlock cycles have landed.
    pub unlock: u8,
    /// The pending sequence ([`pend`]).
    pub pending: u8,
    /// What a read answers ([`mode`], a `u32`). Where each bank has a mode of its own (`bank_modes`), that of the bank
    /// the last command addressed.
    pub mode: u32,
    /// The Intel set on a part with banks: each bank's read mode, two bits a bank from bit 0; 0 on every other part. A
    /// read command moves the bank it addresses and no other, and a bank that programmed or erased answers its status
    /// until it is told otherwise, while the others read the array \[C\] (the data sheet of ST's 1.8 V parts, sections
    /// 5.1 to 5.7).
    pub bank_modes: u64,
    /// The operation ([`op`]).
    pub op: u32,
    /// Program: the word; erase: the sector base.
    pub op_off: u32,
    /// The operation's sector.
    pub op_sector_base: u32,
    /// Its size; 0 for none.
    pub op_sector_bytes: u32,
    /// The value DQ7 polling compares against.
    pub op_expect: u16,
    /// Intel 0xE8 buffered program: words to come.
    pub buf_left: u16,
    /// A running (not suspended) operation completes here.
    pub busy_until: u64,
    /// An erase suspend was commanded; it takes effect at `suspend_at`. With a program as the operation, the erase of
    /// `op_sector_base` waits behind it ([`NorConfig::suspended_program`]).
    pub suspended: bool,
    /// When the suspend takes effect (the part's latency after the command).
    pub suspend_at: u64,
    /// The erase time still owed: a resume continues, never restarts.
    pub erase_left: u64,
    /// AMD only: a failed embedded algorithm latches until a reset command.
    pub op_failed: bool,
    /// AMD toggle bit: flips on every status read.
    pub dq6: u8,
    /// AMD DQ2: flips on every read of the sector being erased (or erase-suspended).
    pub dq2: u8,
    /// The Intel status register.
    pub sr: u16,
    /// An injected fault ([`fault`]), consumed when the operation completes.
    pub fault: u32,
    /// Intel RCR / AMD configuration register.
    pub rcr: u16,
    /// The word address the last configuration cycle carried.
    pub cfgreg_word: u32,
    /// Configuration-register writes.
    pub n_cfgreg_writes: u32,
    /// Burst enabled: the enable precedes any burst-timed access.
    pub burst_configured: bool,

    /// Programs (a buffered program counts its words).
    pub n_program: u64,
    /// Erases (sector, chip, host).
    pub n_erase: u64,
    /// Suspend commands.
    pub n_suspend: u64,
    /// Resumes.
    pub n_resume: u64,
    /// Reset commands (AMD 0xF0/0xFF, Intel 0xFF).
    pub n_reset: u64,
    /// Suspends that came too late: the erase finished within the latency.
    pub n_suspend_late: u64,
    /// Busy time spent programming, in ticks.
    pub t_busy_program: u64,
    /// Busy time spent erasing, not suspended, in ticks.
    pub t_busy_erase: u64,
    /// Accesses at a width the EBUS cannot carry (only 16-bit writes reach the die).
    pub n_bad_width: u64,
    /// Command cycles the die did not recognise: counted, never printed, as silicon ignores them (the probe sends an
    /// Intel 0x90 to an AMD part).
    pub n_ignored_cmd: u64,
}

impl Nor {
    /// Initialises the die over its array: fills the array with 0xFF, starts a clean dirty map and resets the die. An
    /// erased NOR cell is one, never zero; the FAID probe and the PM-208 blank detection branch on it.
    ///
    /// # Errors
    ///
    /// [`NorError::Inval`] for a geometry with no region, an array smaller than the part, or more banks than have a
    /// read mode.
    pub fn new(cfg: NorConfig, stores: &mut Stores, store: StoreId) -> Result<Nor, NorError> {
        let mem_bytes = stores.bytes(store).len();
        let banks = cfg.geom.total_bytes.checked_div(cfg.geom.bank_bytes).unwrap_or(1);
        if cfg.geom.nregions == 0 || mem_bytes < cfg.geom.total_bytes as usize || banks > BANK_MODES_MAX {
            return Err(NorError::Inval);
        }
        stores.bytes_mut(store).fill(0xFF);
        let dirty_ok = mem_bytes <= DIRTY_MAX;
        if dirty_ok {
            stores.track_dirty(store, CHUNK_SHIFT);
        }
        let mut n = Nor {
            cfg,
            store,
            mem_bytes,
            dirty_ok,
            unlock: 0,
            pending: 0,
            mode: 0,
            bank_modes: 0,
            op: 0,
            op_off: 0,
            op_sector_base: 0,
            op_sector_bytes: 0,
            op_expect: 0,
            buf_left: 0,
            busy_until: 0,
            suspended: false,
            suspend_at: 0,
            erase_left: 0,
            op_failed: false,
            dq6: 0,
            dq2: 0,
            sr: 0,
            fault: 0,
            rcr: 0,
            cfgreg_word: 0,
            n_cfgreg_writes: 0,
            burst_configured: false,
            n_program: 0,
            n_erase: 0,
            n_suspend: 0,
            n_resume: 0,
            n_reset: 0,
            n_suspend_late: 0,
            t_busy_program: 0,
            t_busy_erase: 0,
            n_bad_width: 0,
            n_ignored_cmd: 0,
        };
        n.reset();
        Ok(n)
    }

    /// The array's store.
    #[must_use]
    pub const fn store(&self) -> StoreId {
        self.store
    }

    /// The array's size.
    #[must_use]
    pub const fn mem_bytes(&self) -> usize {
        self.mem_bytes
    }

    /// Whether the array keeps a dirty map.
    #[must_use]
    pub const fn dirty_ok(&self) -> bool {
        self.dirty_ok
    }

    /// The access's master time in machine ticks.
    #[must_use]
    pub fn now_of(&self, t: Time) -> u64 {
        t.0 / self.cfg.master_per_tick.max(1)
    }

    /// The master time of machine tick `now` (for an access this die makes on its own behalf, as the probe does).
    #[must_use]
    pub fn time_of(&self, now: u64) -> Time {
        Time(now.wrapping_mul(self.cfg.master_per_tick.max(1)))
    }

    // --- the array -----------------------------------------------------------------------------------------------

    /// Marks the chunks a write to the array touched (when the die keeps a map).
    fn mark(&self, stores: &mut Stores, off: usize, len: usize) {
        if !self.dirty_ok || len == 0 || off >= self.mem_bytes {
            return;
        }
        let len = len.min(self.mem_bytes - off);
        stores.mark_dirty(self.store, off as u32, len as u32);
    }

    /// Whether chunk `chunk` may differ from the die as laid.
    pub(crate) fn chunk_dirty(&self, stores: &Stores, chunk: usize) -> bool {
        if !self.dirty_ok {
            return true;
        }
        stores.dirty(self.store).is_none_or(|d| d.is_dirty(chunk))
    }

    /// Marks `len` bytes at `off` laid from outside the model (a host load into a running die), so the dirty map covers
    /// them.
    pub fn mark_written(&self, stores: &mut Stores, off: usize, len: usize) {
        self.mark(stores, off, len);
    }

    /// A halfword of the array, in the die's cell order; an address past the die reads as an erased cell.
    fn arr_rd16(&self, stores: &Stores, off: u32) -> u16 {
        let at = off as usize;
        if at + 1 >= self.mem_bytes {
            return 0xFFFF;
        }
        let m = stores.bytes(self.store);
        self.cfg.order.load(m[at], m[at + 1])
    }

    /// Programs a halfword: bits only clear.
    fn arr_program16(&self, stores: &mut Stores, off: u32, v: u16) {
        let at = off as usize;
        if at + 1 >= self.mem_bytes {
            return;
        }
        let nv = self.arr_rd16(stores, off) & v;
        let m = stores.bytes_mut(self.store);
        let [b0, b1] = self.cfg.order.lay(nv);
        m[at] = b0;
        m[at + 1] = b1;
        self.mark(stores, at, 2);
    }

    // --- operations ----------------------------------------------------------------------------------------------

    /// Starts an operation: its sector (the last one's when `off` is outside the map), its time, and on Intel the
    /// status register on the bus at once.
    fn start_op(&mut self, op: u32, off: u32, expect: u16, now: u64) {
        // A program into another sector leaves a suspended erase waiting, its sector and the time it is owed kept.
        let waits = self.cfg.suspended_program
            && self.cfg.cmdset == Cmdset::Amd
            && op == op::PROGRAM
            && self.op == op::ERASE
            && self.suspended
            && !self.in_op_sector(off);
        self.op = op;
        self.op_off = off;
        self.op_expect = expect;
        self.op_failed = false;
        if !waits {
            self.suspended = false;
            self.suspend_at = 0;
            self.erase_left = 0;
            if let Some((base, bytes)) = sector_of(&self.cfg.geom, off) {
                self.op_sector_base = base;
                self.op_sector_bytes = bytes;
            }
        }
        let mut t = self.cfg.t_program;
        if op == op::ERASE {
            t = self.cfg.t_erase;
            if self.cfg.t_erase_small != 0 && self.op_sector_bytes < self.cfg.geom.largest_sector() {
                t = self.cfg.t_erase_small;
            }
            self.t_busy_erase = self.t_busy_erase.wrapping_add(t);
        } else {
            self.t_busy_program = self.t_busy_program.wrapping_add(t);
        }
        self.busy_until = now.wrapping_add(t);
        // Intel drives the status register as soon as a program or erase starts: RH-20 writes 0x20/0xD0 and polls
        // the same address with no 0x70 (RAM 0x0DFC) [C].
        if self.cfg.cmdset == Cmdset::Intel {
            self.set_mode(off, mode::STATUS);
            self.sr &= clr(SR_READY);
        }
    }

    /// Whether the operation is a program with a suspended erase waiting behind it.
    const fn erase_waits(&self) -> bool {
        self.op == op::PROGRAM && self.suspended
    }

    /// Ends the operation: the die is idle, or back in the suspended erase that waited behind a program.
    fn end_op(&mut self) {
        if self.erase_waits() {
            self.op = op::ERASE;
            self.op_off = self.op_sector_base;
            self.op_expect = 0xFFFF;
        } else {
            self.op = op::NONE;
        }
    }

    /// Retires a finished operation, at the top of every access.
    fn settle(&mut self, now: u64) {
        if self.op == op::NONE || self.op_failed {
            return;
        }
        if self.suspended && self.op == op::ERASE {
            // Intel reports a suspend that has taken effect in the status register: SR.7 ready with SR.6
            // erase-suspended, the pair RH-20 tests at RAM 0x0E1E / 0x0E22 [C].
            if self.cfg.cmdset == Cmdset::Intel && now >= self.suspend_at {
                self.sr |= SR_READY | SR_ERASE_SUSP;
            }
            return;
        }
        if now < self.busy_until {
            return;
        }
        if self.cfg.cmdset == Cmdset::Intel {
            self.sr |= SR_READY;
            self.sr &= clr(SR_ERASE_SUSP);
            match self.fault {
                fault::PROGRAM => self.sr |= SR_PROGRAM_ERR,
                fault::ERASE => self.sr |= SR_ERASE_ERR,
                fault::VPP => self.sr |= SR_VPP_LOW,
                fault::LOCKED => self.sr |= SR_LOCKED,
                _ => {}
            }
            self.op = op::NONE;
            return;
        }
        // AMD: a failed embedded algorithm does not retire. The die asserts DQ5 with DQ7 complemented until a reset
        // command (RAM 0x0854..0x085E) [C].
        if self.fault != fault::NONE {
            self.op_failed = true;
            return;
        }
        // On success an AMD part returns to read mode by itself, or to the suspended erase.
        self.mode = mode::ARRAY;
        self.end_op();
    }

    /// A suspend has taken effect.
    fn is_suspended(&self, now: u64) -> bool {
        self.suspended && now >= self.suspend_at
    }

    /// Whether `off` lies in the operation's sector.
    fn in_op_sector(&self, off: u32) -> bool {
        self.op_sector_bytes != 0
            && off >= self.op_sector_base
            && off.wrapping_sub(self.op_sector_base) < self.op_sector_bytes
    }

    /// The read-while-write bank of `off`; bank 0 throughout on a one-bank part.
    fn bank_of(&self, off: u32) -> u32 {
        let bb = self.cfg.geom.bank_bytes;
        off.checked_div(bb).unwrap_or(0)
    }

    /// Read-while-write: an operation (running, suspended, or failed and latched) occupies only its own bank. \[C\]
    /// that the part does it, \[D\] that the firmware needs it, \[S\] the bank size.
    fn other_bank(&self, off: u32) -> bool {
        self.op != op::NONE && self.bank_of(off) != self.bank_of(self.op_off)
    }

    /// Whether each bank has a read mode of its own ([`Nor::bank_modes`]).
    pub(crate) const fn has_bank_modes(&self) -> bool {
        matches!(self.cfg.cmdset, Cmdset::Intel) && self.cfg.geom.bank_bytes != 0
    }

    /// Where `bank_modes` holds the mode of the bank at `off`.
    fn bank_mode_at(&self, off: u32) -> u32 {
        2 * (self.bank_of(off) % BANK_MODES_MAX)
    }

    /// What a read at `off` answers with no operation in the way ([`mode`]): its bank's, or the die's.
    fn mode_at(&self, off: u32) -> u32 {
        if self.has_bank_modes() {
            (self.bank_modes >> self.bank_mode_at(off)) as u32 & 3
        } else {
            self.mode
        }
    }

    /// A command at `off` sets the read mode of its bank, or the die's.
    fn set_mode(&mut self, off: u32, m: u32) {
        self.mode = m;
        if self.has_bank_modes() {
            let at = self.bank_mode_at(off);
            self.bank_modes = (self.bank_modes & !(3 << at)) | (u64::from(m & 3) << at);
        }
    }

    /// The AMD embedded-algorithm status word: DQ7 the complement of the expected data's bit 7 while running, DQ6
    /// toggling on every status read, DQ3 and in-sector DQ2 during an erase, DQ5 on a fault; an erase-suspend read of
    /// the suspended sector answers DQ7 = 1 with DQ6 held and DQ2 toggling; RH-20 depends on that DQ7 (RAM
    /// 0x09E0..0x09F0) \[C\].
    fn amd_status(&mut self, off: u32, now: u64) -> u16 {
        let mut st = 0u16;
        let erase = self.op == op::ERASE;
        // the suspended sector in another bank than the one a program works in answers as suspended, too
        if (erase && self.is_suspended(now)) || (self.erase_waits() && self.other_bank(off)) {
            st |= DQ7;
            if self.dq6 != 0 {
                st |= DQ6; // held, not toggled
            }
            if self.dq2 != 0 {
                st |= DQ2;
            }
            self.dq2 ^= 1;
            return st;
        }
        st |= !self.op_expect & DQ7;
        if self.dq6 != 0 {
            st |= DQ6;
        }
        self.dq6 ^= 1;
        if erase {
            st |= DQ3;
            if self.in_op_sector(off) {
                if self.dq2 != 0 {
                    st |= DQ2;
                }
                self.dq2 ^= 1;
            }
        }
        if self.fault != fault::NONE {
            st |= DQ5;
        }
        st
    }

    /// The next tick, from `now`, at which the die's answers change by time alone: a running operation's end
    /// (`busy_until`) or a commanded suspend's taking effect (`suspend_at`). `None` when only a command can move the
    /// die: no operation, a latched failure or a suspend in effect. Until then a read depends on the die's state alone,
    /// however often the firmware polls. Pure.
    #[must_use]
    pub const fn next_edge(&self, now: u64) -> Option<u64> {
        if self.op == op::NONE || self.op_failed {
            return None;
        }
        if self.suspended && self.op == op::ERASE {
            return if now < self.suspend_at {
                Some(self.suspend_at)
            } else {
                None
            };
        }
        Some(self.busy_until)
    }

    /// What another master's read of the die answers from, for any offset and time: what [`Nor::reads_array`] looks
    /// at (the mode, the operation and its place, its windows and its fault) and the array's programs and erases, every
    /// change of its bytes counted. An access that leaves it as it was (an unlock cycle, a command's first word, a read
    /// of the array) changes nothing such a read sees.
    #[must_use]
    pub fn reads_key(&self) -> ReadsKey {
        ReadsKey {
            mode: self.mode,
            op: self.op,
            op_off: self.op_off,
            op_sector: (self.op_sector_base, self.op_sector_bytes),
            busy_until: self.busy_until,
            suspend: (self.suspended, self.suspend_at),
            op_failed: self.op_failed,
            changes: (self.n_program, self.n_erase),
        }
    }

    /// What a loop that polls the die reads its answers from; `None` where a bank answers its identifier or its CFI
    /// table, whose reads are reported. Until [`Nor::next_edge`], with no command between, a read moves the toggle bits
    /// alone: where the key is after a pass's reads what it was before them, every later pass reads the same answers.
    #[must_use]
    pub fn poll_key(&self) -> Option<PollKey> {
        let table = |m: u32| m == mode::ID || m == mode::CFI;
        let banks = (0..BANK_MODES_MAX).any(|b| table((self.bank_modes >> (2 * b)) as u32 & 3));
        (!table(self.mode) && !banks).then(|| PollKey {
            reads: self.reads_key(),
            bank_modes: self.bank_modes,
            toggles: (self.dq6, self.dq2),
            sr: self.sr,
            fault: self.fault,
        })
    }

    /// Whether a read of `off` at `now` would answer array data: what an instruction fetch would see on the part. Pure:
    /// it retires and toggles nothing. The runner asks it to catch firmware executing from a die that is not answering
    /// the array.
    #[must_use]
    pub fn reads_array(&self, off: u32, now: u64) -> bool {
        if self.other_bank(off) {
            if self.erase_waits() && self.in_op_sector(off) {
                return false; // the sector whose erase is suspended
            }
            return !self.has_bank_modes() || self.mode_at(off) == mode::ARRAY;
        }
        if self.op_failed {
            return false;
        }
        if self.op != op::NONE {
            if self.suspended && self.op == op::ERASE {
                // Erase-suspend read: the other sectors are the array (AMD by itself, Intel once read-array is written).
                if !self.is_suspended(now) || self.in_op_sector(off) {
                    return false;
                }
            } else if now < self.busy_until {
                return false; // an embedded algorithm is running
            }
        }
        self.mode_at(off) == mode::ARRAY
    }

    /// One halfword read: settle, then the other bank's array (the other bank's own mode where each has one), the AMD
    /// status, the Intel status, the planes (their register tables) or the array. `a` is the access as the bus gave it
    /// (its pc and lr go into the planes' reports).
    fn rd16(&mut self, stores: &Stores, a: &Access, off: u32, fx: &mut Effects) -> u16 {
        let now = self.now_of(a.time);
        self.settle(now);
        let other = self.other_bank(off);
        let in_op_sector = self.in_op_sector(off);
        if other && !self.has_bank_modes() && !(self.erase_waits() && in_op_sector) {
            return self.arr_rd16(stores, off);
        }
        let read_mode = self.mode_at(off);
        if self.cfg.cmdset == Cmdset::Amd {
            if self.op != op::NONE {
                // Erase-suspend read: sectors other than the suspended one read as the array with no further
                // command; RH-20 relies on it when it suspends to service an interrupt (RAM 0x09DC..0x09FC).
                if self.op == op::ERASE && self.is_suspended(now) && !in_op_sector {
                    return self.arr_rd16(stores, off);
                }
                return self.amd_status(off, now);
            }
        } else {
            if read_mode == mode::STATUS {
                return self.sr;
            }
            // Suspended, with this bank back in read array: the suspended block holds no valid data, nor does
            // anything before the suspend takes effect.
            if !other && self.suspended && (in_op_sector || !self.is_suspended(now)) {
                return self.sr;
            }
        }
        let plane = Access {
            off: off & PLANE_MASK,
            width: Width::W16,
            kind: AccessKind::Read,
            ..*a
        };
        match read_mode {
            mode::ID => planes::id_plane_of(&self.cfg).read(self, &plane, fx) as u16,
            mode::CFI => planes::CFI.read(self, &plane, fx) as u16,
            mode::STATUS => self.sr,
            _ => self.arr_rd16(stores, off),
        }
    }

    /// The configuration register: both sets carry its value in the command cycle's address. Its bits' encoding is
    /// unknown for every candidate part, so the address is recorded as is.
    fn cfgreg(&mut self, word_addr: u32) {
        self.cfgreg_word = word_addr;
        self.n_cfgreg_writes = self.n_cfgreg_writes.wrapping_add(1);
        self.burst_configured = true;
        self.rcr = word_addr as u16;
        self.mode = mode::ARRAY;
        self.bank_modes = 0;
    }

    /// Suspends the running erase after the part's latency, keeping the time owed. An erase that finishes within the
    /// latency just finishes (a late suspend).
    fn suspend(&mut self, now: u64) -> bool {
        let at = now.wrapping_add(self.cfg.t_suspend);
        self.n_suspend = self.n_suspend.wrapping_add(1);
        if self.busy_until <= at {
            self.n_suspend_late = self.n_suspend_late.wrapping_add(1);
            return false;
        }
        self.suspended = true;
        self.suspend_at = at;
        self.erase_left = self.busy_until.wrapping_sub(at);
        true
    }

    /// Resumes the erase where it stopped.
    fn resume(&mut self, now: u64) {
        let from = if now > self.suspend_at { now } else { self.suspend_at };
        self.busy_until = from.wrapping_add(self.erase_left);
        self.erase_left = 0;
        self.suspended = false;
        self.n_resume = self.n_resume.wrapping_add(1);
    }

    /// Erases the sector containing `off` and starts the erase's time.
    fn do_erase(&mut self, stores: &mut Stores, off: u32, now: u64) {
        let Some((base, bytes)) = sector_of(&self.cfg.geom, off) else {
            return;
        };
        let (b, n) = (base as usize, bytes as usize);
        if b + n <= self.mem_bytes {
            stores.bytes_mut(self.store)[b..b + n].fill(0xFF);
            self.mark(stores, b, n);
        }
        self.n_erase = self.n_erase.wrapping_add(1);
        self.start_op(op::ERASE, base, 0xFFFF, now);
    }

    /// One AMD command cycle.
    fn wr_amd(&mut self, stores: &mut Stores, off: u32, v: u16, now: u64) {
        let word = (off >> 1) & AMD_CMD_MASK;
        let cmd = v & 0x00FF;

        if self.pending == pend::AMD_PROGRAM {
            self.arr_program16(stores, off, v);
            self.pending = pend::NONE;
            self.unlock = 0;
            self.n_program = self.n_program.wrapping_add(1);
            self.start_op(op::PROGRAM, off, v, now);
            return;
        }

        // Reset is unconditional. 0xFF counts too: the probe sends an Intel read-array before it knows the set, and
        // JEDEC parts take it as a reset [D]. It leaves a running embedded algorithm alone and clears a latched
        // failure.
        if cmd == AMD_RESET || cmd == INTEL_READ_ARRAY {
            self.mode = mode::ARRAY;
            self.unlock = 0;
            self.pending = pend::NONE;
            self.n_reset = self.n_reset.wrapping_add(1);
            if self.op_failed || (self.op != op::NONE && now >= self.busy_until && !self.suspended) {
                self.end_op();
                self.op_failed = false;
                if self.op == op::NONE {
                    self.op_sector_bytes = 0;
                }
            }
            return;
        }

        // Suspend and resume act on a running erase and are not unlock-protected: a bare 0xB0 and a bare 0x30
        // (RAM 0x09DC, 0x09FC) [C].
        if self.op == op::ERASE {
            if cmd == AMD_SUSPEND && !self.suspended {
                let _ = self.suspend(now);
                return;
            }
            if cmd == AMD_ERASE_SECTOR && self.suspended {
                self.resume(now);
                return;
            }
        }

        if self.pending == pend::AMD_ERASE {
            if self.unlock == 0 && word == AMD_UNLOCK_ADDR1 && cmd == AMD_UNLOCK1 {
                self.unlock = 1;
                return;
            }
            if self.unlock == 1 && word == AMD_UNLOCK_ADDR2 && cmd == AMD_UNLOCK2 {
                self.unlock = 2;
                return;
            }
            if self.unlock == 2 && cmd == AMD_ERASE_SECTOR {
                self.pending = pend::NONE;
                self.unlock = 0;
                self.do_erase(stores, off, now);
                return;
            }
            if self.unlock == 2 && word == AMD_UNLOCK_ADDR1 && cmd == AMD_ERASE_CHIP {
                self.pending = pend::NONE;
                self.unlock = 0;
                let total = self.cfg.geom.total_bytes as usize;
                if self.mem_bytes >= total {
                    stores.bytes_mut(self.store)[..total].fill(0xFF);
                    self.mark(stores, 0, total);
                }
                self.n_erase = self.n_erase.wrapping_add(1);
                self.start_op(op::ERASE, 0, 0xFFFF, now);
                return;
            }
            self.pending = pend::NONE;
            self.unlock = 0;
            self.n_ignored_cmd = self.n_ignored_cmd.wrapping_add(1);
            return;
        }

        if self.unlock == 0 {
            if word == AMD_UNLOCK_ADDR1 && cmd == AMD_UNLOCK1 {
                self.unlock = 1;
            } else {
                self.n_ignored_cmd = self.n_ignored_cmd.wrapping_add(1); // silicon ignores it; so do we
            }
            return;
        }
        if self.unlock == 1 {
            if word == AMD_UNLOCK_ADDR2 && cmd == AMD_UNLOCK2 {
                self.unlock = 2;
            } else {
                self.unlock = 0;
                self.n_ignored_cmd = self.n_ignored_cmd.wrapping_add(1);
            }
            return;
        }

        self.unlock = 0; // the third cycle is the command
        match cmd {
            AMD_AUTOSELECT => self.mode = mode::ID,
            AMD_PROGRAM => self.pending = pend::AMD_PROGRAM,
            AMD_ERASE_SETUP => self.pending = pend::AMD_ERASE,
            AMD_SET_CFGREG => self.cfgreg(off >> 1),
            _ => self.n_ignored_cmd = self.n_ignored_cmd.wrapping_add(1),
        }
    }

    /// One Intel command cycle.
    fn wr_intel(&mut self, stores: &mut Stores, off: u32, v: u16, now: u64) {
        let cmd = v & 0x00FF;
        match self.pending {
            pend::INTEL_PROGRAM => {
                self.pending = pend::NONE;
                self.arr_program16(stores, off, v);
                self.n_program = self.n_program.wrapping_add(1);
                self.start_op(op::PROGRAM, off, v, now);
                return;
            }
            pend::INTEL_ERASE => {
                self.pending = pend::NONE;
                if cmd == INTEL_CONFIRM {
                    self.do_erase(stores, off, now);
                } else {
                    // A setup not followed by its confirm is a command-sequence error: SR.5 AND SR.4 [D].
                    self.sr |= SR_ERASE_ERR | SR_PROGRAM_ERR | SR_READY;
                    self.set_mode(off, mode::STATUS);
                }
                return;
            }
            pend::INTEL_LOCK => {
                self.pending = pend::NONE;
                if cmd == INTEL_SET_RCR {
                    self.cfgreg(self.op_off >> 1);
                }
                // 0x01 set-lock and 0xD0 clear-locks are accepted with no modelled effect: RH-20's script issues them
                // on one block and never reads a lock bit back [C].
                self.sr |= SR_READY;
                return;
            }
            pend::INTEL_BUF_COUNT => {
                self.buf_left = (v & 0x01FF) + 1; // the cycle carries N - 1
                self.pending = pend::INTEL_BUF_DATA;
                return;
            }
            pend::INTEL_BUF_DATA => {
                self.arr_program16(stores, off, v);
                self.n_program = self.n_program.wrapping_add(1);
                self.buf_left = self.buf_left.wrapping_sub(1);
                if self.buf_left == 0 {
                    self.pending = pend::INTEL_BUF_CONFIRM;
                }
                return;
            }
            pend::INTEL_BUF_CONFIRM => {
                self.pending = pend::NONE;
                if cmd == INTEL_CONFIRM {
                    self.start_op(op::PROGRAM, off, 0xFFFF, now);
                } else {
                    self.sr |= SR_PROGRAM_ERR | SR_READY;
                }
                return;
            }
            _ => {}
        }
        match cmd {
            INTEL_READ_ARRAY => {
                self.set_mode(off, mode::ARRAY);
                self.n_reset = self.n_reset.wrapping_add(1);
            }
            INTEL_READ_ID => self.set_mode(off, mode::ID),
            INTEL_CFI_QUERY => self.set_mode(off, mode::CFI),
            INTEL_READ_STATUS => self.set_mode(off, mode::STATUS),
            INTEL_CLEAR_STATUS => {
                // RH-20 issues it from its poll's error branch after seeing SR.7 set; it clears only when the device
                // is ready (RAM 0x0BBE).
                if self.op == op::NONE {
                    self.sr &= clr(SR_ERROR_MASK);
                }
            }
            INTEL_ERASE_SETUP => {
                self.pending = pend::INTEL_ERASE;
                self.op_off = off;
            }
            INTEL_PROGRAM1 | INTEL_PROGRAM2 => self.pending = pend::INTEL_PROGRAM,
            INTEL_WRITE_BUFFER => {
                self.pending = pend::INTEL_BUF_COUNT;
                self.op_off = off;
            }
            INTEL_SUSPEND => {
                if self.op == op::ERASE && !self.suspended {
                    // SR.7 and SR.6 follow once the suspend takes effect (`settle`).
                    let _ = self.suspend(now);
                    self.set_mode(self.op_off, mode::STATUS);
                }
            }
            INTEL_CONFIRM => {
                // 0xD0 with nothing pending: resume.
                if self.op == op::ERASE && self.suspended {
                    self.resume(now);
                    self.sr &= clr(SR_READY | SR_ERASE_SUSP);
                    self.set_mode(self.op_off, mode::STATUS);
                } else {
                    self.n_ignored_cmd = self.n_ignored_cmd.wrapping_add(1);
                }
            }
            INTEL_LOCK_SETUP => {
                self.pending = pend::INTEL_LOCK;
                self.op_off = off;
            }
            _ => self.n_ignored_cmd = self.n_ignored_cmd.wrapping_add(1),
        }
    }

    /// One halfword command cycle.
    fn wr16(&mut self, stores: &mut Stores, a: &Access, off: u32, v: u16) {
        let now = self.now_of(a.time);
        self.settle(now);
        if self.cfg.cmdset == Cmdset::Amd {
            self.wr_amd(stores, off & !1, v, now);
        } else {
            self.wr_intel(stores, off & !1, v, now);
        }
    }

    // --- the device surface ----------------------------------------------------------------------------------------

    /// A die reset: back to asynchronous read array, every operation dropped. It never touches the array: flash
    /// survives power-off and every PURX.
    pub fn reset(&mut self) {
        self.mode = mode::ARRAY;
        self.bank_modes = 0;
        self.unlock = 0;
        self.pending = pend::NONE;
        self.op = op::NONE;
        self.suspended = false;
        self.suspend_at = 0;
        self.erase_left = 0;
        self.op_failed = false;
        self.busy_until = 0;
        self.dq6 = 0;
        self.dq2 = 0;
        self.sr = SR_READY;
        self.fault = fault::NONE;
        self.buf_left = 0;
        self.op_sector_base = 0;
        self.op_sector_bytes = 0;
        // The reset state is asynchronous read, switching to burst only on the configuration write.
        self.rcr = self.cfg.rcr_reset;
        self.burst_configured = false;
        self.cfgreg_word = 0;
    }

    /// A read of the die: a byte takes its lane of a halfword cycle, a word is two halfword cycles assembled in the
    /// die's cell order.
    pub fn read(&mut self, a: &Access, stores: &Stores, fx: &mut Effects) -> u32 {
        let off = a.off;
        let order = self.cfg.order;
        match a.width {
            Width::W8 => {
                let hw = self.rd16(stores, a, off & !1, fx);
                u32::from(order.lane(hw, off & 1 != 0))
            }
            Width::W16 => u32::from(self.rd16(stores, a, off & !1, fx)),
            Width::W32 => {
                let lower = self.rd16(stores, a, off & !3, fx);
                let upper = self.rd16(stores, a, (off & !3) + 2, fx);
                order.word(lower, upper)
            }
        }
    }

    /// A write to the die. "Access to the flash memory is performed as 16-bit access" (RH-20 sysmod p.36) \[C\], and
    /// EBUSC decodes CS0 as a 16-bit port, so a byte or word write cannot reach the die: it is counted and dropped,
    /// never half-executed as a command cycle.
    pub fn write(&mut self, a: &Access, value: u32, stores: &mut Stores, _fx: &mut Effects) {
        if a.width != Width::W16 {
            self.n_bad_width = self.n_bad_width.wrapping_add(1);
            return;
        }
        self.wr16(stores, a, a.off, value as u16);
    }

    /// The debugger's read, which is not a read: it never toggles DQ6, retires an operation or leaves a mode, and
    /// always answers the array.
    #[must_use]
    pub fn peek(&self, stores: &Stores, off: u32, width: Width) -> u32 {
        let order = self.cfg.order;
        match width {
            Width::W8 => u32::from(order.lane(self.arr_rd16(stores, off & !1), off & 1 != 0)),
            Width::W16 => u32::from(self.arr_rd16(stores, off & !1)),
            Width::W32 => order.word(self.arr_rd16(stores, off & !3), self.arr_rd16(stores, (off & !3) + 2)),
        }
    }

    /// Erases one sector to 0xFF outside any command script, for tests that set the array up. Counted as an erase; no
    /// operation starts.
    ///
    /// # Errors
    ///
    /// [`NorError::Inval`] outside the map or the array.
    pub fn erase_sector(&mut self, stores: &mut Stores, off: u32) -> Result<(), NorError> {
        let (base, bytes) = sector_of(&self.cfg.geom, off).ok_or(NorError::Inval)?;
        let (b, n) = (base as usize, bytes as usize);
        if b + n > self.mem_bytes {
            return Err(NorError::Inval);
        }
        stores.bytes_mut(self.store)[b..b + n].fill(0xFF);
        self.mark(stores, b, n);
        self.n_erase = self.n_erase.wrapping_add(1);
        Ok(())
    }

    // --- the array against the die as laid ---------------------------------------------------------------------

    /// Whether the `len` bytes at `off` differ from `base` (the part within it) or from an erased cell beyond it.
    pub(crate) fn chunk_differs(
        &self,
        stores: &Stores,
        base: Option<&[u8]>,
        base_bytes: usize,
        off: usize,
        len: usize,
    ) -> bool {
        let m = &stores.bytes(self.store)[off..off + len];
        let mut k = 0;
        if let Some(b) = base
            && off < base_bytes
        {
            let nb = (base_bytes - off).min(len);
            if m[..nb] != b[off..off + nb] {
                return true;
            }
            k = nb;
        }
        m[k..].iter().any(|&x| x != 0xFF)
    }

    /// The FNV-1a-64 the array visit checks the base against: of the first `min(base_bytes, the die's size)` bytes of
    /// `base`; 0 for none.
    #[must_use]
    pub fn base_fnv(&self, base: Option<&[u8]>, base_bytes: usize) -> u64 {
        let n = base_bytes.min(self.mem_bytes);
        base.map_or(0, |b| ngfxe_digest::fnv::fnv1a64_of(&b[..n.min(b.len())]))
    }

    /// How many chunks differ from `base` without the dirty map covering them, for tests: always 0, or a save would
    /// drop them.
    #[must_use]
    pub fn dirty_misses(&self, stores: &Stores, base: Option<&[u8]>, base_bytes: usize) -> usize {
        let base_bytes = base_bytes.min(self.mem_bytes);
        let mut missed = 0;
        let mut off = 0;
        while off < self.mem_bytes {
            let len = (self.mem_bytes - off).min(CHUNK);
            if !self.chunk_dirty(stores, off / CHUNK) && self.chunk_differs(stores, base, base_bytes, off, len) {
                missed += 1;
            }
            off += CHUNK;
        }
        missed
    }
}
