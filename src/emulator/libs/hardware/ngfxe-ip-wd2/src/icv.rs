// SPDX-License-Identifier: MPL-2.0

//! The PDA generation's interrupt controllers: the IRQ controller at `0x0C3A1000` (Nokia's `ICV`) and the FIQ
//! controller at `0x0C3A2000` (`FICV`), `0x180` bytes each on TIKU's die \[C:fw\]. One model serves both.
//!
//! Which is which \[C:fw: the 6230's 05.50\]: the IRQ vector enters code that reads and writes the controller at
//! `0x0C3A1000` (its handler's literal pool), the FIQ vector code in on-chip RAM; the register tool names them so.
//!
//! The registers (the tool's, "TikuEdge v1.1") \[C:fw\] are [`MAX_BANKS`] banks of eleven ([`reg`]), `0x40` apart.
//!
//! The model follows what the software does with them \[C:fw\]:
//!
//! - The image's bank table names each bank by (`ATTN`, `DISABLE`, `ENABLE`): pending, mask, unmask. Its routines
//!   enable a source by writing its bit to `ENABLE` and disable it by writing it to `DISABLE`, so `MASK` is the enable
//!   mask (1 = enabled), all clear at reset \[S\].
//! - Its dispatchers read a bank's `ATTN` as the bank's pending sources without masking it, so `ATTN` = `REQUEST` &
//!   `MASK`. They loop while bank 0's `ATTN` is non-zero.
//! - The acknowledge: the routine every handler calls writes the source's bit to `ATTN` (as it writes CTSI's `IIDR`
//!   for a CTSI source), and a write of 1 clears that bit of `REQUEST`. The tool marks `ATTN` read-only; the software
//!   writes it.
//! - The handlers that were read for the lines the node models acknowledge their source, so those lines latch edges:
//!   `REQUEST`'s bit is set when the input rises and stays until acknowledged; a still-high input does not set it again
//!   \[D\]. The SDMA's completions disable and acknowledge first and service after, the card port's disable first and
//!   acknowledge last, and the panel's tearing line is disabled at entry, then acknowledged and enabled again when its
//!   next frame is wanted \[C:fw: 05.50's `0x3354`, `0x11ACD2`, `0x11AD0E`, `0x11AD74`, `0x95E32`, `0x95E56`\].
//!   Timer4's handler acknowledges nothing, and the other timers' not where its routine stops the counter: their lines
//!   are levels, high from the counter's zero until the count is set again ([`crate::timer`]).
//! - The handlers of the other sources, the cascades among them (CTSI's lines into bank 0 bits 26 and 27), were not
//!   read \[U\]. Each line's sense is the node's wiring ([`IcvConfig::edge`]: 1 = edge, 0 = level). A level line's
//!   `REQUEST` bit follows its input: set while high, cleared when it falls; an acknowledge while it is high leaves it
//!   set.
//! - The critical sections: the software writes `FORBID` ← 1 and `PERMIT` ← 1 around every handler registration and in
//!   the IRQ handler, and `NESTCOUNT` ← 0 at start and as the handler leaves; the IRQ entry returns at once while bank
//!   0's `NESTCOUNT` is non-zero. So `FORBID` adds one to the bank's count, `PERMIT` takes one off (held at 0, a stray
//!   one counted), and a write of `NESTCOUNT` sets it. The controller's line is asserted while bank 0's count is 0 and
//!   a bank's `ATTN` is non-zero \[D\]. The other banks' counts are kept and read back; nothing reads them \[U\].
//! - `ID` and `TEST` are kept and read back; no reached code reads them \[U\].
//!
//! The node's wiring says which source raises which (bank, bit) and where each cascade enters; the 6230's are the
//! image's table, 72 IRQ ids and 28 FIQ handlers.

use ngfxe_emu_bus::{Device, Fidelity, Rung, regs};
use ngfxe_emu_core::{Access, Ctx, Effects, ResetKind, Width};
use ngfxe_emu_state::Visit;

/// The IRQ controller's base on TIKU's die \[C:fw\].
pub const IRQ_BASE: u32 = 0x0C3A_1000;
/// The FIQ controller's base \[C:fw\].
pub const FIQ_BASE: u32 = 0x0C3A_2000;
/// The window of each \[C:fw\].
pub const SIZE: u32 = 0x180;
/// The banks a controller has: TIKU's six \[C:fw\] (the only die modelled), also the section's array length.
pub const MAX_BANKS: usize = 6;
/// A bank's stride.
pub const BANK: u32 = 0x40;

/// The registers' offsets within a bank.
pub mod reg {
    /// `ID`.
    pub const ID: u32 = 0x00;
    /// `MASK`: the enable mask.
    pub const MASK: u32 = 0x04;
    /// `ENABLE`: a write sets its bits in `MASK`.
    pub const ENABLE: u32 = 0x08;
    /// `DISABLE`: a write clears its bits in `MASK`.
    pub const DISABLE: u32 = 0x0C;
    /// `ATTN`: `REQUEST` & `MASK`; a write of 1 acknowledges.
    pub const ATTN: u32 = 0x10;
    /// `REQUEST`: the latched requests.
    pub const REQUEST: u32 = 0x14;
    /// `TEST`.
    pub const TEST: u32 = 0x18;
    /// `INPUT`: the lines' levels.
    pub const INPUT: u32 = 0x1C;
    /// `FORBID`: one deeper.
    pub const FORBID: u32 = 0x20;
    /// `PERMIT`: one shallower.
    pub const PERMIT: u32 = 0x24;
    /// `NESTCOUNT`: the depth.
    pub const NESTCOUNT: u32 = 0x28;
}

/// How a node configures a controller.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct IcvConfig {
    /// Each bank's lines' sense: 1 = the line latches its rising edge, 0 = it is a level.
    pub edge: [u32; MAX_BANKS],
}

impl IcvConfig {
    /// TIKU's controller, every line latching edges until the node makes one a level.
    #[must_use]
    pub const fn tiku() -> IcvConfig {
        IcvConfig {
            edge: [0xFFFF_FFFF; MAX_BANKS],
        }
    }
}

/// A raise or lower of a line the controller lacks: a bank past its last, or a bit past 31.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct NoSuchLine {
    /// The bank asked.
    pub bank: u32,
    /// The bit asked.
    pub bit: u32,
}

impl core::fmt::Display for NoSuchLine {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "the interrupt controller has no line {} of bank {}",
            self.bit, self.bank
        )
    }
}

impl core::error::Error for NoSuchLine {}

/// One controller. Its fields are its section's, in order.
#[derive(Clone, PartialEq, Eq, Debug, Visit)]
#[schema(prefix = "i->")]
pub struct Icv {
    /// Each line's sense (wiring: [`IcvConfig::edge`]).
    #[skip(wiring)]
    pub edge: [u32; MAX_BANKS],
    /// `MASK`: 1 = enabled.
    #[state]
    pub mask: [u32; MAX_BANKS],
    /// `INPUT`: the lines' levels.
    #[state]
    pub input: [u32; MAX_BANKS],
    /// `REQUEST`: the latched requests.
    #[state]
    pub request: [u32; MAX_BANKS],
    /// `NESTCOUNT`: each bank's depth (bank 0's gates the line).
    #[state]
    pub nest: [u32; MAX_BANKS],
    /// `ID`: kept.
    #[state]
    pub id: [u32; MAX_BANKS],
    /// `TEST`: kept.
    #[state]
    pub test: [u32; MAX_BANKS],
    /// Acknowledges (`ATTN` writes).
    #[state]
    pub n_acks: u64,
    /// `PERMIT` writes at depth 0.
    #[state]
    pub n_stray_permits: u64,
    /// Rises of a line's input: a line held high and raised again (a level line at each look at the node's lines)
    /// counts once.
    #[state]
    pub n_raises: u64,
}

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The section's leaf, one copy per instance (`tiku.icv.icv`, `tiku.icv.ficv` on TIKU's node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("icv", STATE_VERSION);

impl Icv {
    /// A controller as `cfg` says, at its reset.
    #[must_use]
    pub const fn new(cfg: &IcvConfig) -> Icv {
        Icv {
            edge: cfg.edge,
            mask: [0; MAX_BANKS],
            input: [0; MAX_BANKS],
            request: [0; MAX_BANKS],
            nest: [0; MAX_BANKS],
            id: [0; MAX_BANKS],
            test: [0; MAX_BANKS],
            n_acks: 0,
            n_stray_permits: 0,
            n_raises: 0,
        }
    }

    /// The reset: no request, every source disabled, the depths 0; the lines' levels and the counts kept.
    pub fn reset_state(&mut self) {
        self.mask = [0; MAX_BANKS];
        self.request = [0; MAX_BANKS];
        self.nest = [0; MAX_BANKS];
        self.id = [0; MAX_BANKS];
        self.test = [0; MAX_BANKS];
        self.relatch();
    }

    /// A bank's `ATTN`: its requests that are enabled.
    #[must_use]
    pub const fn attn(&self, bank: usize) -> u32 {
        if bank < MAX_BANKS {
            self.request[bank] & self.mask[bank]
        } else {
            0
        }
    }

    /// The controller's line towards the core: bank 0's depth 0 and a bank's `ATTN` non-zero.
    #[must_use]
    pub fn line(&self) -> bool {
        self.nest[0] == 0 && (0..MAX_BANKS).any(|b| self.attn(b) != 0)
    }

    fn check(&self, bank: u32, bit: u32) -> Result<usize, NoSuchLine> {
        if (bank as usize) < MAX_BANKS && bit < 32 {
            Ok(bank as usize)
        } else {
            Err(NoSuchLine { bank, bit })
        }
    }

    /// A source's line goes high: its `INPUT` bit set; an edge line latches its request on the rise, a level line's
    /// request follows it.
    ///
    /// # Errors
    ///
    /// [`NoSuchLine`] for a line the controller lacks: nothing changes.
    pub fn raise(&mut self, bank: u32, bit: u32) -> Result<(), NoSuchLine> {
        let b = self.check(bank, bit)?;
        let m = 1u32 << bit;
        let rising = self.input[b] & m == 0;
        self.input[b] |= m;
        if rising {
            self.n_raises = self.n_raises.wrapping_add(1);
        }
        if rising || self.edge[b] & m == 0 {
            self.request[b] |= m;
        }
        Ok(())
    }

    /// A source's line goes low: its `INPUT` bit cleared; a level line's request with it, an edge line's kept until
    /// acknowledged. A line the controller lacks is ignored.
    pub fn lower(&mut self, bank: u32, bit: u32) {
        if let Ok(b) = self.check(bank, bit) {
            let m = 1u32 << bit;
            self.input[b] &= !m;
            if self.edge[b] & m == 0 {
                self.request[b] &= !m;
            }
        }
    }

    /// Every level line still high requests again (after an acknowledge or a reset).
    fn relatch(&mut self) {
        for b in 0..MAX_BANKS {
            self.request[b] |= self.input[b] & !self.edge[b];
        }
    }

    fn bank_of(off: u32) -> usize {
        (off / BANK) as usize % MAX_BANKS
    }

    fn id_rd(&mut self, a: &Access, _: &mut Effects) -> u32 {
        self.id[Self::bank_of(a.off)]
    }

    fn id_wr(&mut self, a: &Access, _: &mut Effects, v: u32) {
        self.id[Self::bank_of(a.off)] = v;
    }

    fn mask_rd(&mut self, a: &Access, _: &mut Effects) -> u32 {
        self.mask[Self::bank_of(a.off)]
    }

    fn mask_wr(&mut self, a: &Access, _: &mut Effects, v: u32) {
        self.mask[Self::bank_of(a.off)] = v;
    }

    fn enable_wr(&mut self, a: &Access, _: &mut Effects, v: u32) {
        self.mask[Self::bank_of(a.off)] |= v;
    }

    fn disable_wr(&mut self, a: &Access, _: &mut Effects, v: u32) {
        self.mask[Self::bank_of(a.off)] &= !v;
    }

    fn attn_rd(&mut self, a: &Access, _: &mut Effects) -> u32 {
        self.attn(Self::bank_of(a.off))
    }

    /// The acknowledge: the bits written leave `REQUEST`; a level line still high requests again.
    fn attn_wr(&mut self, a: &Access, _: &mut Effects, v: u32) {
        let b = Self::bank_of(a.off);
        self.request[b] &= !v;
        self.request[b] |= self.input[b] & !self.edge[b] & v;
        self.n_acks = self.n_acks.wrapping_add(1);
    }

    fn request_rd(&mut self, a: &Access, _: &mut Effects) -> u32 {
        self.request[Self::bank_of(a.off)]
    }

    fn test_rd(&mut self, a: &Access, _: &mut Effects) -> u32 {
        self.test[Self::bank_of(a.off)]
    }

    fn test_wr(&mut self, a: &Access, _: &mut Effects, v: u32) {
        self.test[Self::bank_of(a.off)] = v;
    }

    fn input_rd(&mut self, a: &Access, _: &mut Effects) -> u32 {
        self.input[Self::bank_of(a.off)]
    }

    fn forbid_wr(&mut self, a: &Access, _: &mut Effects, _: u32) {
        let b = Self::bank_of(a.off);
        self.nest[b] = self.nest[b].saturating_add(1);
    }

    fn permit_wr(&mut self, a: &Access, _: &mut Effects, _: u32) {
        let b = Self::bank_of(a.off);
        if self.nest[b] == 0 {
            self.n_stray_permits = self.n_stray_permits.wrapping_add(1);
        } else {
            self.nest[b] -= 1;
        }
    }

    fn nest_rd(&mut self, a: &Access, _: &mut Effects) -> u32 {
        self.nest[Self::bank_of(a.off)]
    }

    fn nest_wr(&mut self, a: &Access, _: &mut Effects, v: u32) {
        self.nest[Self::bank_of(a.off)] = v;
    }
}

regs! {
    /// The controller's table in the register tool's names; the instance supplies the controller's (`ICV`/`FICV`).
    pub const REGS: RegTable<Icv> = "ICV" {
        0x0000 "[0].ID"         L0 off rw(Icv::id_rd, Icv::id_wr);
        0x0004 "[0].MASK"       L2 off rw(Icv::mask_rd, Icv::mask_wr);
        0x0008 "[0].ENABLE"     L2 off w(Icv::enable_wr);
        0x000C "[0].DISABLE"    L2 off w(Icv::disable_wr);
        0x0010 "[0].ATTN"       L2 off rw(Icv::attn_rd, Icv::attn_wr);
        0x0014 "[0].REQUEST"    L2 off r(Icv::request_rd);
        0x0018 "[0].TEST"       L0 off rw(Icv::test_rd, Icv::test_wr);
        0x001C "[0].INPUT"      L2 off r(Icv::input_rd);
        0x0020 "[0].FORBID"     L2 off w(Icv::forbid_wr);
        0x0024 "[0].PERMIT"     L2 off w(Icv::permit_wr);
        0x0028 "[0].NESTCOUNT"  L2 off rw(Icv::nest_rd, Icv::nest_wr);
        0x0040 "[1].ID"         L0 off rw(Icv::id_rd, Icv::id_wr);
        0x0044 "[1].MASK"       L2 off rw(Icv::mask_rd, Icv::mask_wr);
        0x0048 "[1].ENABLE"     L2 off w(Icv::enable_wr);
        0x004C "[1].DISABLE"    L2 off w(Icv::disable_wr);
        0x0050 "[1].ATTN"       L2 off rw(Icv::attn_rd, Icv::attn_wr);
        0x0054 "[1].REQUEST"    L2 off r(Icv::request_rd);
        0x0058 "[1].TEST"       L0 off rw(Icv::test_rd, Icv::test_wr);
        0x005C "[1].INPUT"      L2 off r(Icv::input_rd);
        0x0060 "[1].FORBID"     L2 off w(Icv::forbid_wr);
        0x0064 "[1].PERMIT"     L2 off w(Icv::permit_wr);
        0x0068 "[1].NESTCOUNT"  L2 off rw(Icv::nest_rd, Icv::nest_wr);
        0x0080 "[2].ID"         L0 off rw(Icv::id_rd, Icv::id_wr);
        0x0084 "[2].MASK"       L2 off rw(Icv::mask_rd, Icv::mask_wr);
        0x0088 "[2].ENABLE"     L2 off w(Icv::enable_wr);
        0x008C "[2].DISABLE"    L2 off w(Icv::disable_wr);
        0x0090 "[2].ATTN"       L2 off rw(Icv::attn_rd, Icv::attn_wr);
        0x0094 "[2].REQUEST"    L2 off r(Icv::request_rd);
        0x0098 "[2].TEST"       L0 off rw(Icv::test_rd, Icv::test_wr);
        0x009C "[2].INPUT"      L2 off r(Icv::input_rd);
        0x00A0 "[2].FORBID"     L2 off w(Icv::forbid_wr);
        0x00A4 "[2].PERMIT"     L2 off w(Icv::permit_wr);
        0x00A8 "[2].NESTCOUNT"  L2 off rw(Icv::nest_rd, Icv::nest_wr);
        0x00C0 "[3].ID"         L0 off rw(Icv::id_rd, Icv::id_wr);
        0x00C4 "[3].MASK"       L2 off rw(Icv::mask_rd, Icv::mask_wr);
        0x00C8 "[3].ENABLE"     L2 off w(Icv::enable_wr);
        0x00CC "[3].DISABLE"    L2 off w(Icv::disable_wr);
        0x00D0 "[3].ATTN"       L2 off rw(Icv::attn_rd, Icv::attn_wr);
        0x00D4 "[3].REQUEST"    L2 off r(Icv::request_rd);
        0x00D8 "[3].TEST"       L0 off rw(Icv::test_rd, Icv::test_wr);
        0x00DC "[3].INPUT"      L2 off r(Icv::input_rd);
        0x00E0 "[3].FORBID"     L2 off w(Icv::forbid_wr);
        0x00E4 "[3].PERMIT"     L2 off w(Icv::permit_wr);
        0x00E8 "[3].NESTCOUNT"  L2 off rw(Icv::nest_rd, Icv::nest_wr);
        0x0100 "[4].ID"         L0 off rw(Icv::id_rd, Icv::id_wr);
        0x0104 "[4].MASK"       L2 off rw(Icv::mask_rd, Icv::mask_wr);
        0x0108 "[4].ENABLE"     L2 off w(Icv::enable_wr);
        0x010C "[4].DISABLE"    L2 off w(Icv::disable_wr);
        0x0110 "[4].ATTN"       L2 off rw(Icv::attn_rd, Icv::attn_wr);
        0x0114 "[4].REQUEST"    L2 off r(Icv::request_rd);
        0x0118 "[4].TEST"       L0 off rw(Icv::test_rd, Icv::test_wr);
        0x011C "[4].INPUT"      L2 off r(Icv::input_rd);
        0x0120 "[4].FORBID"     L2 off w(Icv::forbid_wr);
        0x0124 "[4].PERMIT"     L2 off w(Icv::permit_wr);
        0x0128 "[4].NESTCOUNT"  L2 off rw(Icv::nest_rd, Icv::nest_wr);
        0x0140 "[5].ID"         L0 off rw(Icv::id_rd, Icv::id_wr);
        0x0144 "[5].MASK"       L2 off rw(Icv::mask_rd, Icv::mask_wr);
        0x0148 "[5].ENABLE"     L2 off w(Icv::enable_wr);
        0x014C "[5].DISABLE"    L2 off w(Icv::disable_wr);
        0x0150 "[5].ATTN"       L2 off rw(Icv::attn_rd, Icv::attn_wr);
        0x0154 "[5].REQUEST"    L2 off r(Icv::request_rd);
        0x0158 "[5].TEST"       L0 off rw(Icv::test_rd, Icv::test_wr);
        0x015C "[5].INPUT"      L2 off r(Icv::input_rd);
        0x0160 "[5].FORBID"     L2 off w(Icv::forbid_wr);
        0x0164 "[5].PERMIT"     L2 off w(Icv::permit_wr);
        0x0168 "[5].NESTCOUNT"  L2 off rw(Icv::nest_rd, Icv::nest_wr);
    }
}

impl Device for Icv {
    const FIDELITY: Fidelity = Fidelity {
        device: "icv",
        rung: Rung::L1,
        target: Rung::L2,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        REGS.read(self, a, fx)
    }

    fn write(&mut self, a: &Access, v: u32, fx: &mut Effects) {
        REGS.write(self, a, v, fx);
    }

    /// Side-effect free: every register but the write-only ones; 0 for those and anything else.
    fn peek(&self, off: u32, _: Width) -> Option<u32> {
        if off >= SIZE {
            return Some(0);
        }
        let b = Self::bank_of(off);
        Some(match off % BANK {
            reg::ID => self.id[b],
            reg::MASK => self.mask[b],
            reg::ATTN => self.attn(b),
            reg::REQUEST => self.request[b],
            reg::TEST => self.test[b],
            reg::INPUT => self.input[b],
            reg::NESTCOUNT => self.nest[b],
            _ => 0,
        })
    }

    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        self.reset_state();
    }
}
