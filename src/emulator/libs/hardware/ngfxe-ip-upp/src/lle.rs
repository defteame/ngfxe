// SPDX-License-Identifier: MPL-2.0

//! LLE mode's DSP sides: what the UPP blocks the Lead3 reaches share.
//!
//! The RHEA dual view \[D, strong\]: the DSP's I/O port `p` is the MCU's byte `0x06000000 + 2p`. One device instance
//! answers both masters. The node's DSP I/O view places each block at `2 × p_base` (`ngfxe_emu_bus::words`), so a block
//! sees the same offset `o = 2p` from either side, and [`Access::master`] names the side ([`Side::of`]).
//!
//! A block built for HLE mode keeps its HLE behaviour byte for byte (its constant table and behaviour, which
//! `tests/hle_pins.rs` pins). LLE mode (`--dsp lle`) builds the same block with a DSP side. The DSP's accesses dispatch
//! through a second table (the DSP's rows, two-sided registers with their write rules, the DSP's own registers, latches
//! where no source names a register), the MCU's through HLE mode's table. Where HLE mode has a back door, LLE mode has
//! its own effect: DSPMIF's start drives the DSP's nets, not the DSPMIF hook. The DSP side's state is its own section,
//! `upp.<block>.lle`, registered in LLE mode only. A block holds its DSP side as an LLE-mode part
//! (`Option<ngfxe_emu_core::lle::LlePart<_>>`): in a build without LLE mode (the web's machine module; its LLE module
//! has it) the part has no value and its code is not compiled.
//!
//! Named latches ([`Latches`]) model the blocks only the DSP drives (CODER, SCU, RxM, MFI and the `0x06011000` block,
//! each a scratch block in HLE mode) as one latch per halfword of the window. Registers named in Nokia's ESIM list (the
//! ASIC simulator in the emulators of Nokia's device SDKs) carry those names; names and offsets are what the clean-room
//! rule (CONTRIBUTING.md) admits from it. Its access classes are commentary, used only to refuse what the list refuses.
//! A halfword no source names logs and latches, its first access announced with its master (the policy for a port no
//! model declares). Reset values are 0 \[S\], the rule for a block whose reset nothing observes (the list's are
//! commentary), except the bits a register always reads set ([`LatchReg::ones`]: a unit's idle flag the firmware
//! polls).

use alloc::boxed::Box;
use alloc::vec;
use core::fmt;

use ngfxe_emu_bus::{RegRow, Rung, Side, WordWindow};
use ngfxe_emu_core::{Access, Diag, Effects, MasterId, Stream};

use crate::uif::cbus::width_mask;

/// The RHEA bus's first MCU byte: DSP port `p` is MCU byte `RHEA_BASE + 2p` \[D, strong\] (`ngfxe_desc::RheaMap`,
/// `mcu_base`). The bridge's crate has its own constant (`ngfxe_ip_lead3::rhea::MCU_BASE`, a sibling this crate may not
/// depend on); `ngfxe-node-upp`, which composes both, holds the two equal.
pub const RHEA_BASE: u32 = 0x0600_0000;

/// The RHEA bus as the MCU's bytes see it: its 64 K ports from [`RHEA_BASE`], port `p` at MCU byte `RHEA_BASE + 2p`
/// (`o = 2p`, `ngfxe_emu_bus::words`).
pub const RHEA: WordWindow = WordWindow {
    word: 0,
    mcu: RHEA_BASE,
    words: 0x1_0000,
};

/// The version of every `upp.<block>.lle` section.
pub const LLE_STATE_VERSION: u32 = 1;

/// The DSP's port of an MCU byte on the RHEA bus ([`RHEA`]); `None` below the bus or past its 64 K ports.
#[must_use]
pub const fn port_of(mcu: u32) -> Option<u16> {
    match RHEA.word_at(mcu) {
        Some(p) => Some(p as u16),
        None => None,
    }
}

/// The MCU byte of a DSP port ([`RHEA`]).
#[must_use]
pub const fn mcu_of(port: u16) -> u32 {
    match RHEA.mcu_of(port as u32) {
        Some(mcu) => mcu,
        // every 16-bit port is one of the bus's
        None => RHEA_BASE,
    }
}

/// A register's access class, as Nokia's ESIM list gives it \[R\]: used only to refuse what the list refuses.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Class {
    /// Written and read back (ESIM's `STORAGE`, and a register no source classes).
    Rw,
    /// Read only (ESIM's `READONLY`): a write is refused and counted.
    Ro,
    /// Write only (ESIM's `WRITEONLY`): a read is refused and counted.
    Wo,
}

/// A serial unit of a latch block, by its registers' offsets: SCU's to the RF bus, or the MFI's SIO-A to DBUS
/// ([`Latches::send_frame`]).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct SerialPort {
    /// The address register: its `start` bit sends a frame, its `addr` field is the frame's address (bit 0 set for a
    /// read).
    pub ar: u32,
    /// The length register: bits 4–0 are the data's bits less one.
    pub dlr: u32,
    /// The data's high half.
    pub hdr: u32,
    /// The data's low half.
    pub ldr: u32,
    /// The address register's start bit; 0 for a unit whose every write of it starts a frame.
    pub start: u16,
    /// The address register's address field.
    pub addr: u16,
}

/// A block's DSP side that only counts (LLE mode): the DSP's reads and writes per halfword slot, while the block's
/// latches are shared with the MCU's side. TESTIF and LEAD3MMI use it, each in its block's section.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq, Hash)]
pub struct DspCounts<const N: usize> {
    /// The DSP agent's bus master (wiring: the node's master table).
    #[skip(wiring)]
    pub dsp: MasterId,
    /// The DSP's reads, per slot.
    #[state]
    pub n_rd: [u64; N],
    /// The DSP's writes, per slot.
    #[state]
    pub n_wr: [u64; N],
}

impl<const N: usize> DspCounts<N> {
    /// The DSP side with every count 0.
    #[must_use]
    pub const fn new(dsp: MasterId) -> Self {
        DspCounts {
            dsp,
            n_rd: [0; N],
            n_wr: [0; N],
        }
    }

    /// A DSP read of slot `i`, counted.
    pub const fn count_read(&mut self, i: usize) {
        self.n_rd[i] += 1;
    }

    /// A DSP write of slot `i`, counted.
    pub const fn count_write(&mut self, i: usize) {
        self.n_wr[i] += 1;
    }
}

/// One named register of a latch block; the evidence for its name is a comment on its row.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct LatchReg {
    /// Its byte offset from the block's MCU base (its port is the block's first port plus `off / 2`).
    pub off: u16,
    /// Its name: Nokia's where the ESIM list gives one, else the block and offset.
    pub name: &'static str,
    /// Its access class.
    pub class: Class,
    /// Bits a read returns set whatever the latch holds: a unit's idle or done flag the firmware polls.
    pub ones: u16,
}

/// A latch-block register with no forced bits: the offset, the name and the class.
#[must_use]
pub const fn reg(off: u16, name: &'static str, class: Class) -> LatchReg {
    LatchReg {
        off,
        name,
        class,
        ones: 0,
    }
}

/// A block of named latches: its device name, its window on the MCU's bus and its registers. The evidence for its
/// identity and names is its constant's doc.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct LatchBlock {
    /// The device's name; its known-limitations row is `ngfxe-ip-upp::<device>`.
    pub device: &'static str,
    /// Its first MCU byte.
    pub base: u32,
    /// Its window in bytes (the firmware's access-control table).
    pub size: u32,
    /// Its registers, in offset order.
    pub regs: &'static [LatchReg],
}

impl LatchBlock {
    /// The DSP's first port of the block (`o = 2p`).
    #[must_use]
    pub const fn port(&self) -> u16 {
        match port_of(self.base) {
            Some(p) => p,
            None => 0,
        }
    }

    /// The named register at byte offset `off` (any byte of its halfword) and its index, if there is one.
    #[must_use]
    pub fn reg(&self, off: u32) -> Option<(usize, &'static LatchReg)> {
        let o = off & !1;
        self.regs.iter().enumerate().find(|(_, r)| u32::from(r.off) == o)
    }

    /// The named register called `name`.
    #[must_use]
    pub fn named(&self, name: &str) -> Option<&'static LatchReg> {
        self.regs.iter().find(|r| r.name == name)
    }

    /// Its registers as plain rows for a coverage table (as `RegTable::rows` for a register table): in offset order,
    /// each at `rung` (the model's), read unless write-only and written unless read-only.
    pub fn rows(&self, rung: Rung) -> impl Iterator<Item = RegRow> + '_ {
        self.regs.iter().map(move |r| RegRow {
            off: u32::from(r.off),
            name: r.name,
            rung,
            read: r.class != Class::Wo,
            write: r.class != Class::Ro,
        })
    }
}

/// Reads and writes by side, for one register: `[mcu reads, dsp reads, mcu writes, dsp writes]`.
pub type SideCounts = [u64; 4];

/// A named-latch block's state: its section `upp.<block>.lle`.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
pub struct Latches {
    /// The block (wiring: the node's composition names it).
    #[skip(wiring)]
    pub block: &'static LatchBlock,
    /// The DSP agent's bus master (wiring: the node's master table).
    #[skip(wiring)]
    pub dsp: MasterId,
    /// The window in bytes.
    #[fact("a latch block's window")]
    pub size: u32,
    /// The latches, one per halfword of the window.
    #[whole]
    pub word: Box<[u16]>,
    /// Each named register's reads and writes by side.
    #[whole]
    pub named: Box<[SideCounts]>,
    /// The unnamed halfwords' reads and writes by side.
    #[state]
    pub unnamed: SideCounts,
    /// Writes to a read-only register and reads of a write-only one: refused, counted.
    #[state]
    pub refused: u64,
    /// An unnamed halfword has been reached (the announcement made).
    #[state]
    pub announced: bool,
    /// The first unnamed access: its offset, ...
    #[state]
    pub first_off: u32,
    /// ... its pc, ...
    #[state]
    pub first_pc: u32,
    /// ... whether the DSP made it, ...
    #[state]
    pub first_dsp: bool,
    /// ... and whether it wrote.
    #[state]
    pub first_write: bool,
}

impl Latches {
    /// The block's latches at reset (0 \[S\]), every count 0.
    #[must_use]
    pub fn new(block: &'static LatchBlock, dsp: MasterId) -> Latches {
        Latches {
            block,
            dsp,
            size: block.size,
            word: vec![0u16; (block.size / 2) as usize].into_boxed_slice(),
            named: vec![[0u64; 4]; block.regs.len()].into_boxed_slice(),
            unnamed: [0; 4],
            refused: 0,
            announced: false,
            first_off: 0,
            first_pc: 0,
            first_dsp: false,
            first_write: false,
        }
    }

    fn slot(&self, off: u32) -> Option<usize> {
        let i = (off / 2) as usize;
        (i < self.word.len()).then_some(i)
    }

    fn announce(&mut self, a: &Access, side: Side, write: bool, fx: &mut Effects) {
        if self.announced {
            return;
        }
        self.announced = true;
        self.first_off = a.off;
        self.first_pc = a.origin.pc;
        self.first_dsp = side == Side::Dsp;
        self.first_write = write;
        fx.print(
            Stream::Stderr,
            format_args!(
                "LATCH  {}+0x{:03X} {} by the {} at pc=0x{:08X}: a register no source names, logged and latched",
                self.block.device,
                a.off,
                if write { "write" } else { "read" },
                if side == Side::Dsp { "dsp" } else { "mcu" },
                a.origin.pc
            ),
        );
    }

    /// The latch at `off` as a read returns it (the register's forced bits set), without counting.
    #[must_use]
    pub fn value(&self, off: u32) -> Option<u16> {
        let i = self.slot(off)?;
        let ones = self.block.reg(off).map_or(0, |(_, r)| r.ones);
        Some(self.word[i] | ones)
    }

    /// The latch of the register called `name`, as written (no forced bits).
    #[must_use]
    pub fn latch(&self, name: &str) -> Option<u16> {
        let r = self.block.named(name)?;
        self.slot(u32::from(r.off)).map(|i| self.word[i])
    }

    /// The latch at byte offset `off` (any byte of its halfword), as written (no forced bits); `None` past the window.
    #[must_use]
    pub fn latch_at(&self, off: u32) -> Option<u16> {
        self.slot(off).map(|i| self.word[i])
    }

    /// The block's own update of the latch at byte offset `off` (a transfer's answer landing in a data register),
    /// uncounted; ignored past the window.
    pub fn set_latch(&mut self, off: u32, value: u16) {
        if let Some(i) = self.slot(off) {
            self.word[i] = value;
        }
    }

    /// A DSP write of `port`'s address register with its start bit set sends a frame through `transfer` (the address
    /// field, the data's length in bits, the data), and a read's answer lands in the data register pair. Any other
    /// write sends nothing. The caller latches the write first ([`Latches::write`]), so the frame is built from the
    /// latches as they then stand.
    pub fn send_frame(
        &mut self,
        port: &SerialPort,
        a: &Access,
        value: u32,
        transfer: impl FnOnce(u8, u8, u32) -> Option<u32>,
    ) {
        let ar = value as u16;
        let started = port.start == 0 || ar & port.start != 0;
        if a.off & !1 != port.ar || !started || Side::of(a, self.dsp) != Side::Dsp {
            return;
        }
        let word = |off: u32| self.latch_at(off).unwrap_or(0);
        let bits = ((word(port.dlr) & 0x1F) + 1) as u8;
        let data = ((u32::from(word(port.hdr)) << 16) | u32::from(word(port.ldr))) & width_mask(bits);
        if let Some(v) = transfer((ar & port.addr) as u8, bits, data)
            && ar & 1 != 0
        {
            self.set_latch(port.ldr, v as u16);
            self.set_latch(port.hdr, (v >> 16) as u16);
        }
    }

    /// Reads and writes by side of the register called `name`.
    #[must_use]
    pub fn counts(&self, name: &str) -> Option<SideCounts> {
        let k = self.block.regs.iter().position(|r| r.name == name)?;
        Some(self.named[k])
    }

    /// A read by either side (the node's dispatch of both views).
    pub fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        let side = Side::of(a, self.dsp);
        let Some(i) = self.slot(a.off) else {
            return fx.fault_value(a.size());
        };
        match self.block.reg(a.off) {
            Some((k, r)) => {
                self.named[k][side.index()] += 1;
                if r.class == Class::Wo {
                    self.refused += 1;
                    fx.count_wo_read();
                    fx.diag(Diag::RegWriteOnlyRead {
                        dev: self.block.device,
                        reg: r.name,
                        off: a.off,
                        pc: a.origin.pc,
                    });
                    return fx.fault_value(a.size());
                }
                u32::from(self.word[i] | r.ones)
            }
            None => {
                self.unnamed[side.index()] += 1;
                self.announce(a, side, false, fx);
                u32::from(self.word[i])
            }
        }
    }

    /// A write by either side.
    pub fn write(&mut self, a: &Access, value: u32, fx: &mut Effects) {
        let side = Side::of(a, self.dsp);
        let Some(i) = self.slot(a.off) else {
            return;
        };
        match self.block.reg(a.off) {
            Some((k, r)) => {
                self.named[k][2 + side.index()] += 1;
                if r.class == Class::Ro {
                    self.refused += 1;
                    fx.count_ro_write();
                    fx.diag(Diag::RegReadOnlyWrite {
                        dev: self.block.device,
                        reg: r.name,
                        off: a.off,
                        value,
                        pc: a.origin.pc,
                    });
                    return;
                }
            }
            None => {
                self.unnamed[2 + side.index()] += 1;
                self.announce(a, side, true, fx);
            }
        }
        self.word[i] = value as u16;
    }

    /// Side-effect free: the latch as a read returns it; 0 past the window.
    #[must_use]
    pub fn peek(&self, off: u32) -> u32 {
        self.value(off).map_or(0, u32::from)
    }

    /// The UPP reset: every latch to 0 \[S\]; the counters and the announcement stay (the scratch store's rule).
    pub fn reset(&mut self) {
        self.word.fill(0);
    }

    /// One report line: the block, the named registers each side reached, the unnamed accesses.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut dyn fmt::Write) -> fmt::Result {
        let (mut dsp, mut mcu) = (0u32, 0u32);
        for c in self.named.iter() {
            dsp += u32::from(c[1] + c[3] != 0);
            mcu += u32::from(c[0] + c[2] != 0);
        }
        write!(
            f,
            "{:<9} 0x{:08X} (DSP port {:04X})  named registers reached: {} by the DSP, {} by the MCU",
            self.block.device,
            self.block.base,
            self.block.port(),
            dsp,
            mcu
        )?;
        let u = self.unnamed;
        if u.iter().any(|&n| n != 0) {
            write!(
                f,
                "; unnamed accesses: dsp r{} w{}, mcu r{} w{} (first +0x{:03X} by the {})",
                u[1],
                u[3],
                u[0],
                u[2],
                self.first_off,
                if self.first_dsp { "dsp" } else { "mcu" }
            )?;
        }
        if self.refused != 0 {
            write!(f, "; refused {}", self.refused)?;
        }
        writeln!(f)
    }
}
