// SPDX-License-Identifier: MPL-2.0

//! The executor: [`Exec`], the context a row's semantics run in, and the rules that bind every row whatever its unit.
//!
//! The semantics are sequential. The C55x pipeline is protected: interlocks make a sequence behave as if its
//! instructions ran one at a time (SPRU371F §1.7.2) \[C:doc\], so an instruction runs to completion before the next
//! begins, except:
//!
//! - A parallel pair goes through the pipeline's phases together. The protection does not reach between the two
//!   halves of a pair (§1.7.2 note) \[C:doc\]: they pass each phase in one cycle, where a register is read at the
//!   phase's start and written at its end (`ADD #k, ARx`: "ARx is read at the beginning of the X phase and is modified
//!   at the end of the X phase", SPRU371F Table 1-4) \[C:doc\]. The address phase (AD) reads and modifies the registers
//!   of data-address generation (an operand's pointer: "`MOV *ARx+, AC0`: ARx is read and updated in the AD phase";
//!   SP and SSP of a push or a pop) and runs the address-phase rows (the P unit's `AD_PHASE` rows, SPRU374G chapter
//!   5's Pipeline column). The execute phase (X) reads and modifies the others ("`MOV ARx, ACx`: ARx … is read in the
//!   X phase") (Figure 1-7, Table 1-4). The write phase, after it, writes memory and the memory-mapped registers
//!   (§1.4) \[C:doc\]. So each half's execute phase sees both halves' address-phase writes, neither sees the other's
//!   execute-phase writes, and a write through an MMR lands after both execute phases.
//!
//!   The pair runs by those phases (`run_pair`) \[S: the phases' reading; the N-version reference's too\]. The second
//!   reads the registers as the pair's address phase leaves them (`View`). An address-phase second runs first, on the
//!   registers before the pair; the first forms its addresses from those and its execute phase reads what the second
//!   wrote. The second has no other address stage: no row with a parallel-enable bit has a memory operand
//!   (`ngfxe-isa-c55x`'s table) \[D\]. The pair's data, I/O and memory-mapped writes are held until both halves ran,
//!   then made in order. Every register write inside a pair is logged with its value before the member's first write
//!   (`Log`); the views and the one-write rule come from the logs, never from comparing copies.
//!
//!   One write a phase: "A particular register or memory location can only be written once per pipeline phase", and
//!   "when both instructions in a parallel pair modify a status bit, the value of that status bit becomes undefined"
//!   (SPRU374G §2.2) \[C:doc\]. A register, accumulator bit or status bit both halves write in one phase, whatever the
//!   value, stops the core, as do held writes reaching one location twice, as in the N-version reference (the Lead3's
//!   exceptions: `run_pair`, `Exec::end_pair`). A register one half writes in the address phase and the other in the
//!   execute phase ends with the execute phase's value, and [`Trip::PairSameDestination`] counts it. A write of
//!   `ST0_55`'s DP field (`DP(15–7)`) is status bits, not a load of DP; a pair that loads DP and writes the field
//!   stops (`Exec::end_pair`).
//! - The documented unprotected cases are tripwires ([`crate::tripwire`]), not semantics.
//!
//! Modes, not bit numbers: a row reads and writes status through [`Mode`]s and the configured layout places them
//! ([`crate::status::place`]), so the Lead3's INTM at `ST1_55` bit 10 and revision 2's at bit 11 are one semantics.
//!
//! Memory: an effective address ([`Ea`]) is a data word, an MMR or a port. The core serves the MMRs as registers
//! ([`crate::mmr`]); data and I/O go to the bus, where a fault follows [`crate::config::Unmapped`]. A data write drops
//! the pre-decoded code it covers after the bundle. A stall ([`crate::BusFault::Stall`]) ends the bundle for the core
//! to undo, unless the bundle already wrote or reached a port; then the core stops.
//!
//! Parts: this file holds the vocabulary (the write log's types, [`Core`], [`Ea`], `Page`, `Scratch`, [`Exec`]), the
//! core's and an address's impls, and the executor's port qualifiers, read-back, state, flow and tripwires. The rest:
//!
//! | Part | What |
//! |---|---|
//! | `log` | the write log's mechanics and the registers' accessors (a reader on `Seen`, a writer on `Exec` each) |
//! | `pair` | a parallel pair: its scratch files and logs, its run by the phases (`run_pair`), a member's writes |
//! | `regs` | the registers with rules; the register file kept and put back whole, the software reset |
//! | `mem` | memory and the stacks |

mod log;
mod mem;
mod pair;
mod regs;

pub(crate) use pair::run_pair;

use log::{as_fields, get, put, put_address_register};

use ngfxe_emu_core::{AddrSpace, Origin};
use ngfxe_isa_c55x::decode::RowId;

use crate::bus::{BusFault, C55xBus};
use crate::config::{Config, PageModel, StatusLayout, Unmapped};
use crate::cost::CostClass;
use crate::fault::Fault;
use crate::mmr::{self, MmrReg};
use crate::regs::{
    DP_FIELD, FlowState, INTM_FLIP, IR0_MASK, IR1_MASK, PAGE_MASK, PDP_MASK, PROG_MASK, Reg, Regs, StackMode,
};
use crate::status::{self, Mode, Place};
use crate::stop::{BusError, LaterForm, Stop};
use crate::tripwire::{FETCHED_WINDOW, Trip, Tripwires};
use crate::unit::ea::Ptr;

/// What a pair's member wrote, unchanged values included. `ad`: its address-phase writes (AR0–AR7 as bits 0–7, CDP 8,
/// SP 9, SSP 10), `values` their values, `merged` those [`Exec::one_mod_across`] merged with its partner's. `regs`
/// (bits of [`field`]), `ac` and `status` (by the bit): every register its writers noted ([`Exec::wrote`]).
#[derive(Clone, Copy, Debug, Default)]
struct MemberWrites {
    ad: u16,
    merged: u16,
    values: [u16; 11],
    regs: u128,
    ac: [u64; 4],
    status: [u16; 4],
}

/// What a pair's member wrote in each phase (index 0 address, 1 execute): registers as bits of [`field`] (the
/// accumulators apart), and the accumulators' and status registers' bits.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Phases {
    regs: [u128; 2],
    ac: [[u64; 4]; 2],
    status: [[u16; 4]; 2],
}

/// The registers' numbering, for the writers' bits ([`Exec::wrote`], [`Phases`]) and the write log's ids ([`Log`]).
/// AC0–AC3 0–3, T0–T3 4–7, AR0–AR7 8–15, their high parts 16–23, CDP 24, CDPH 25, DP 26, DPH 27, MDP05 28, MDP67 29,
/// PDP 30, SP 31, SSP 32, SPH 33, BK03/BK47/BKC 34–36, BSA01…BSAC 37–41, TRN0/1 42–43, BRC0/1 44–45, BRS1 46, CSR 47,
/// RPTC 48, RSA0/1 49–50, REA0/1 51–52, IER0/1 53–54, IFR0/1 55–56, DBIER0/1 57–58, IVPD 59, IVPH 60, RETA 61, CFCT 62,
/// XPC 63, MMR 37h 64, MMR 5Ch 65 are the 66 registers a member's changes are counted in (the status registers apart,
/// bit by bit, [`MemberWrites::status`]). Then come the status registers' storage and the hidden state, which only the
/// log keys.
pub(crate) mod field {
    /// ACn.
    pub(crate) const fn ac(n: u8) -> u32 {
        (n & 3) as u32
    }
    /// Tn.
    pub(crate) const fn t(n: u8) -> u32 {
        4 + (n & 3) as u32
    }
    /// ARn.
    pub(crate) const fn ar(n: u8) -> u32 {
        8 + (n & 7) as u32
    }
    /// ARnH.
    pub(crate) const fn arh(n: u8) -> u32 {
        16 + (n & 7) as u32
    }
    pub(crate) const CDP: u32 = 24;
    pub(crate) const CDPH: u32 = 25;
    pub(crate) const DP: u32 = 26;
    pub(crate) const DPH: u32 = 27;
    pub(crate) const MDP05: u32 = 28;
    pub(crate) const MDP67: u32 = 29;
    pub(crate) const PDP: u32 = 30;
    pub(crate) const SP: u32 = 31;
    pub(crate) const SSP: u32 = 32;
    pub(crate) const SPH: u32 = 33;
    /// BK03, BK47, BKC as 0, 1, 2.
    pub(crate) const fn bk(n: u8) -> u32 {
        34 + n as u32
    }
    /// BSA01, BSA23, BSA45, BSA67, BSAC as 0–4.
    pub(crate) const fn bsa(n: u8) -> u32 {
        37 + n as u32
    }
    /// TRNn.
    pub(crate) const fn trn(n: u8) -> u32 {
        42 + (n & 1) as u32
    }
    /// BRCn.
    pub(crate) const fn brc(n: u8) -> u32 {
        44 + (n & 1) as u32
    }
    pub(crate) const BRS1: u32 = 46;
    pub(crate) const CSR: u32 = 47;
    pub(crate) const RPTC: u32 = 48;
    /// RSAn.
    pub(crate) const fn rsa(n: u8) -> u32 {
        49 + (n & 1) as u32
    }
    /// REAn.
    pub(crate) const fn rea(n: u8) -> u32 {
        51 + (n & 1) as u32
    }
    /// IERn.
    pub(crate) const fn ier(n: u8) -> u32 {
        53 + (n & 1) as u32
    }
    /// IFRn.
    pub(crate) const fn ifr(n: u8) -> u32 {
        55 + (n & 1) as u32
    }
    /// DBIERn.
    pub(crate) const fn dbier(n: u8) -> u32 {
        57 + (n & 1) as u32
    }
    pub(crate) const IVPD: u32 = 59;
    pub(crate) const IVPH: u32 = 60;
    pub(crate) const RETA: u32 = 61;
    pub(crate) const CFCT: u32 = 62;
    pub(crate) const XPC: u32 = 63;
    pub(crate) const MMR37: u32 = 64;
    pub(crate) const MMR5C: u32 = 65;
    /// The 66 registers a member's changes are counted in: 0–65.
    pub(crate) const FIELDS: u128 = (1 << 66) - 1;
    // The ids past the 66, for the write log alone: the rest of the register file a pair's member may write.
    /// `ST0_55`'s to `ST3_55`'s storage (`ST0_55`'s DP field is DP's).
    pub(crate) const fn st(n: u8) -> u32 {
        66 + (n & 3) as u32
    }
    pub(crate) const PC: u32 = 70;
    pub(crate) const DBSTAT: u32 = 71;
    pub(crate) const LOOP_CTX: u32 = 72;
    pub(crate) const STACK: u32 = 73;
    pub(crate) const SP_INIT: u32 = 74;
    pub(crate) const SSP_INIT: u32 = 75;
    pub(crate) const IDLE: u32 = 76;
    pub(crate) const INTM_WINDOW: u32 = 77;
    pub(crate) const NMI_PENDING: u32 = 78;
    pub(crate) const LINES: u32 = 79;
    pub(crate) const RPT_NEW: u32 = 80;
    pub(crate) const XCC: u32 = 81;
    pub(crate) const LOOP_BACK: u32 = 82;
    pub(crate) const BRANCH_CAT: u32 = 83;
    pub(crate) const ST3_BIT: u32 = 84;
    /// The BRC tripwire's memory of BRCn ([`crate::regs::FlowState::brc_seen`]).
    pub(crate) const fn brc_seen(n: u8) -> u32 {
        85 + (n & 1) as u32
    }
    /// The instruction buffer queue's bounds ([`crate::regs::FlowState::ibq`]).
    pub(crate) const fn ibq(n: u8) -> u32 {
        87 + (n & 1) as u32
    }
    /// How many ids.
    pub(crate) const IDS: usize = 89;
    /// The accumulators' bits: their writes are compared by the bits written ([`super::Phases`]).
    pub(crate) const ACCUMULATORS: u128 = 0xF;
}

/// A register's value as a pair's write log holds it: a word.
pub(crate) trait Word: Copy {
    /// The value as a word.
    fn word(self) -> u64;
    /// The value a word holds.
    fn of_word(w: u64) -> Self;
}

/// A pair member's write log: the registers it wrote, by [`field`]'s ids, and each one's value before its first write
/// (the values written are in the live registers).
#[derive(Clone, Copy, Debug)]
struct Log {
    /// The registers written (bit `id`).
    mask: u128,
    /// Their values before the member's first write of them, where `mask` says.
    start: [u64; field::IDS],
}

/// Which registers a read sees: outside a pair the live ones; inside one, the member's view, built as it begins from
/// the live registers and the write logs ([`Scratch::build`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum View {
    /// The registers as they stand.
    Live,
    /// The registers before the pair, the reader's own address-phase writes applied (and the first member's
    /// overrides: what its partner's address phase moves before its execute phase reads it).
    Start,
    /// The registers before the pair, no writes applied (where a member forms its addresses from them).
    PairStart,
    /// The registers as the first member left them, the reader's own address-phase writes applied.
    Mid,
    /// The registers before the pair with both members' address-phase writes applied, the reader's own over its
    /// partner's.
    AfterAddress,
}

/// A register file kept by [`Exec::save`] for [`Exec::restore`].
#[derive(Clone, Copy)]
pub(crate) struct Saved(Regs);

/// The registers as the running instruction reads them ([`Exec::r`], [`Exec::ad`], [`Exec::live`]): one accessor per
/// register, the only way a row reads the register file (the write side is [`Exec`]'s `put_*`). One pointer, to the
/// live registers or a pair member's view ([`Scratch::files`]), so a read stays one load.
#[derive(Clone, Copy)]
pub(crate) struct Seen<'a> {
    r: &'a Regs,
}

/// The register a bit of [`MemberWrites::ad`] names, as a bit of [`field`].
const AD_FIELDS: [u32; 11] = [8, 9, 10, 11, 12, 13, 14, 15, 24, 31, 32];

/// The core's architectural and bookkeeping state, which [`Exec`] works on.
#[derive(Clone, Debug)]
pub struct Core {
    /// The registers and the hidden pipeline state.
    pub regs: Regs,
    /// The knobs.
    pub cfg: Config,
    /// The tripwires' counters.
    pub trips: Tripwires,
    /// Instructions retired (a parallel pair counts two).
    pub instret: u64,
    /// Cycles by the cost model.
    pub cycles: u64,
    /// A cache clear (CACLR set) the instruction cache takes after the bundle ([`crate::icache`]). Not state: `false`
    /// at every instruction boundary.
    pub cache_clear: bool,
    /// A bundle's bookkeeping ([`Scratch`]; not state), boxed so it adds only a pointer to the core.
    pub(crate) scratch: alloc::boxed::Box<Scratch>,
    /// The mutation tests' planted defects (tests only).
    #[cfg(any(test, feature = "faults"))]
    pub faults: crate::fault::Faults,
}

impl Core {
    /// A core in its hardware-reset register state (IVPD = IVPH = `0xFFFF`, the status registers' reset values).
    #[must_use]
    pub fn new(cfg: Config) -> Core {
        Core {
            regs: Regs::hardware_reset(cfg.status),
            cfg,
            trips: Tripwires::default(),
            instret: 0,
            cycles: 0,
            cache_clear: false,
            scratch: alloc::boxed::Box::default(),
            #[cfg(any(test, feature = "faults"))]
            faults: crate::fault::Faults::NONE,
        }
    }

    /// Whether planted defect `f` is on (always `false` outside the tests and the `faults` feature).
    #[must_use]
    #[inline(always)]
    pub fn fault(&self, f: Fault) -> bool {
        #[cfg(any(test, feature = "faults"))]
        {
            self.faults.has(f)
        }
        #[cfg(not(any(test, feature = "faults")))]
        {
            let _ = f;
            false
        }
    }

    /// Where mode `m` lives in the configured layout, the mutation tests' INTM fault applied.
    #[must_use]
    #[inline]
    pub fn place(&self, m: Mode) -> Place {
        let p = status::place(self.cfg.status, m);
        match p {
            Place::At { reg, bit } if m == Mode::Intm && self.fault(Fault::IntmBit) => Place::At { reg, bit: bit ^ 1 },
            _ => p,
        }
    }

    /// Mode `m` in `regs`.
    #[must_use]
    #[inline]
    pub fn mode_in(&self, regs: &Regs, m: Mode) -> bool {
        self.mode_of(Seen::of(regs), m)
    }

    /// Mode `m` as the registers `s` sees hold it.
    #[must_use]
    #[inline(always)]
    pub(crate) fn mode_of(&self, s: Seen<'_>, m: Mode) -> bool {
        match self.place(m) {
            Place::At { reg, bit } => s.status(reg) & (1 << bit) != 0,
            Place::Fixed(v) => v,
        }
    }

    /// The value MMR `r` reads in the registers `regs` sees.
    #[must_use]
    pub(crate) fn mmr_of(&self, regs: Seen<'_>, r: MmrReg) -> u16 {
        let lay = self.cfg.status;
        match r {
            MmrReg::Ier0 => regs.ier(0),
            MmrReg::Ifr0 => regs.ifr(0),
            MmrReg::St(i) => regs.status(i),
            MmrReg::StAlias(i) => regs.status(i) & !status::protected(lay, i),
            MmrReg::AcL(n) => regs.ac(n) as u16,
            MmrReg::AcH(n) => (regs.ac(n) >> 16) as u16,
            MmrReg::AcG(n) => ((regs.ac(n) >> 32) & 0xFF) as u16,
            MmrReg::T(n) => regs.t(n),
            MmrReg::Trn(n) => regs.trn(n),
            MmrReg::Ar(n) => regs.ar(n),
            MmrReg::Sp => regs.sp(),
            MmrReg::Ssp => regs.ssp(),
            MmrReg::Sph => u16::from(regs.sph()),
            MmrReg::Bk(n) => regs.bk(n),
            MmrReg::Bsa(n) => regs.bsa(n),
            MmrReg::Brc(n) => regs.brc(n),
            MmrReg::Brs1 => regs.brs1(),
            MmrReg::RsaH(n) => (regs.rsa(n) >> 16) as u16,
            MmrReg::RsaL(n) => regs.rsa(n) as u16,
            MmrReg::ReaH(n) => (regs.rea(n) >> 16) as u16,
            MmrReg::ReaL(n) => regs.rea(n) as u16,
            MmrReg::Csr => regs.csr(),
            MmrReg::Rptc => regs.rptc(),
            MmrReg::Cdp => regs.cdp(),
            MmrReg::Cdph => u16::from(regs.cdph()),
            MmrReg::Dp => regs.dp(),
            MmrReg::Dph => u16::from(regs.dph()),
            MmrReg::Mdp05 => u16::from(regs.mdp05()),
            MmrReg::Mdp67 => u16::from(regs.mdp67()),
            MmrReg::Pdp => regs.pdp(),
            MmrReg::Ier1 => regs.ier(1),
            MmrReg::Ifr1 => regs.ifr(1),
            MmrReg::Dbier(n) => regs.dbier(n),
            MmrReg::Ivpd => regs.ivpd(),
            MmrReg::Ivph => regs.ivph(),
            MmrReg::Xpc => regs.xpc(),
            // the Lead3's acknowledgement: bits 0-1 follow ST3_55's idle requests and bit 13 its cache clear, at once
            // [S] (`L3-MMR-37`, `L3-CACLR-ACK`); the other bits read 0
            MmrReg::Mmr37 if lay == StatusLayout::Lead3 => regs.st(3) & (status::IDLE_REQUESTS | ACK_CACLR),
            MmrReg::Mmr37 => regs.mmr37(),
            MmrReg::Mmr5c => regs.mmr5c(),
            // the reserved words read 0 [S] (`L3-MMR-05`, `L3-MMR-1F`, `L3-MMR-RSVD`, `R2-MMR-RSVD`)
            MmrReg::Test05 | MmrReg::Reserved => 0,
        }
    }
}

/// `ST3_55`'s cache-clear bit (13), which MMR `0x37` acknowledges on the Lead3 (`L3-CACLR-ACK`).
const ACK_CACLR: u16 = 1 << 13;

/// An effective address.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Ea {
    /// A data word (23 bits, never an MMR).
    Data(u32),
    /// An MMR.
    Mmr(u8),
    /// A port.
    Io(u16),
}

impl Ea {
    /// The 23-bit data address `word`: an MMR in page 0's first 96 words (SPRU371F §3.1), else memory.
    #[must_use]
    pub const fn data(word: u32) -> Ea {
        let w = word & crate::regs::DATA_MASK;
        if mmr::is_mmr(w) { Ea::Mmr(w as u8) } else { Ea::Data(w) }
    }

    /// The 23-bit data address `word` under page model `page`: [`Ea::data`]'s rule under revision 2; under the Lead3's
    /// the MMRs appear in the first 96 words of every main data page ([`crate::mmr`], [`PageModel::Lead3Mdp`]).
    #[must_use]
    pub const fn data_in(word: u32, page: PageModel) -> Ea {
        let w = word & crate::regs::DATA_MASK;
        match page {
            PageModel::Rev2 => Ea::data(w),
            PageModel::Lead3Mdp => {
                if mmr::is_mmr(w & 0xFFFF) {
                    Ea::Mmr(w as u8)
                } else {
                    Ea::Data(w)
                }
            }
        }
    }

    /// The 23-bit data address `word` under page model `page` with a core's MMR pages `mmr`
    /// ([`crate::facts::MmrPages`]): [`Ea::data_in`], but under the Lead3's page model a main data page at or past
    /// [`crate::facts::MmrPages::Below`]'s bound holds memory in its first 96 words.
    #[inline(always)]
    #[must_use]
    pub const fn data_on(word: u32, page: PageModel, mmr: crate::facts::MmrPages) -> Ea {
        match mmr {
            crate::facts::MmrPages::Every => Ea::data_in(word, page),
            crate::facts::MmrPages::Below(p) => {
                let w = word & crate::regs::DATA_MASK;
                if matches!(page, PageModel::Lead3Mdp) && w >> 16 >= p as u32 {
                    Ea::Data(w)
                } else {
                    Ea::data_in(w, page)
                }
            }
        }
    }

    /// The address of a long word's second (least significant) half: the first's least significant bit complemented
    /// (SPRU371F §3.3.2) \[C:doc\].
    #[must_use]
    pub const fn lsw(self) -> Ea {
        match self {
            Ea::Data(w) => Ea::data(w ^ 1),
            Ea::Mmr(a) => Ea::Mmr(a ^ 1),
            Ea::Io(p) => Ea::Io(p ^ 1),
        }
    }
}

/// A page register.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Page {
    /// DPH (the Lead3's MDP).
    Dph,
    /// MDP05.
    Mdp05,
    /// MDP67.
    Mdp67,
    /// SPH.
    Sph,
    /// CDPH.
    Cdph,
}

/// A bundle's bookkeeping: a pair's member writes and held writes, the data words the bundle wrote. Kept with the core
/// (not state) and reset in parts, by [`Exec::new`] and [`Exec::begin_pair`], since clearing it whole at every bundle
/// cost 3–9 % of LLE mode's busy time; nothing reads past what the bundle wrote.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Scratch {
    /// What each member of the pair wrote ([`MemberWrites`]), from [`Exec::begin_pair`].
    writes: [MemberWrites; 2],
    /// The pair's held writes: the first `nstaged`.
    staged: [Staged; MAX_STAGED],
    nstaged: u8,
    /// The data words the bundle wrote, whose pre-decoded code goes: the first `nwritten`, or too many to list.
    written: [u32; MAX_WRITTEN],
    nwritten: u8,
    written_overflow: bool,
    /// Each member's write log ([`Log`]), from [`Exec::begin_pair`].
    logs: [Log; 2],
    /// The pair's second member ran first (an address-phase row): its log's starts are the pair's.
    b_first: bool,
    /// The first member's overrides (register id, value) in its [`View::Start`]: the first `nover`.
    over: [(u8, u64); 2],
    nover: u8,
    /// The running member's view files: its read view's, then its address view's ([`Exec::member`]).
    files: [Regs; 2],
    /// Whether file `k` is a view the member's own address-phase writes show in.
    own_ad: [bool; 2],
}

/// The stop of a pair with two program-flow effects ([`Exec::jump`], [`Exec::set_up_repeat`]).
const TWO_FLOW_EFFECTS: &str =
    "two program-flow effects in one pair: both halves change the flow or set up a repeat [U]";

/// A write held until a parallel pair's end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Staged {
    ea: Ea,
    value: u16,
    /// The pair's member that wrote it (0 the first, 1 the second).
    member: u8,
}

/// How many writes a pair may hold.
const MAX_STAGED: usize = 8;
/// How many data words a bundle may write before the core flushes its whole pre-decode cache instead.
const MAX_WRITTEN: usize = 16;

/// The context a row's semantics run in.
pub struct Exec<'a, B: C55xBus, const P: bool = false> {
    core: &'a mut Core,
    bus: &'a mut B,
    /// The executing instruction's address.
    pc: u32,
    /// The bundle's first address and its end (the relative-label base and the return address).
    bundle_pc: u32,
    next: u32,
    /// The register file the running instruction reads ([`Exec::r`]): 0 the live registers, 1 or 2 a view
    /// ([`Scratch::files`]).
    rfile: u8,
    /// The register file it forms its addresses from ([`Exec::ad`]).
    afile: u8,
    in_pair: bool,
    /// The pair's member running: 0 the first, 1 the second.
    member: usize,
    flow: Option<u32>,
    /// A repeat was set up in this bundle ([`Exec::set_up_repeat`]).
    repeat_set: bool,
    cost: CostClass,
    /// The executing instruction's port qualifier: `Some(true)` the write qualifier (9Ah), `Some(false)` the read one
    /// (99h), `None` none (`port(#k16)` names no direction).
    port: Option<bool>,
    /// The I/O accesses through a port qualifier this bundle: bits 0 and 1 a read and a write through the read
    /// qualifier, bits 2 and 3 through the write qualifier ([`Exec::port_direction`]).
    port_io: u8,
    /// RSA0 and RSA1 as the bundle began ([`Exec::loop_start`]).
    loop_start: [u32; 2],
    /// The bundle made a data write or a port access, so a later stall cannot be undone unless the bus put it back
    /// ([`Exec::stalled`]).
    committed: bool,
    /// A soft-dual packet's first member reached an MMR through its Xmem, which only a word read may take
    /// ([`Exec::soft_dual_mmr`]).
    xmem_mmr: bool,
    /// The MMR its second member reached through its Ymem: a word read raises the bus error, a write stops.
    pub(crate) ymem_mmr: Option<u8>,
    /// A pair's context: the semantics monomorphised for a pair ([`RunOp`]); `None` in a lone bundle's.
    pairs: Option<&'a crate::unit::Table<B, true>>,
}

/// Runs an instruction's semantics in a context: a lone bundle's through its op's handler, a parallel pair's through
/// the pair table's (the same row's semantics, monomorphised for the pair).
pub trait RunOp<B: C55xBus> {
    /// Runs `o`'s semantics here; [`Stop::Unimplemented`] for a row no unit implements.
    fn run_op(&mut self, o: &crate::predecode::Op<B>) -> Result<(), Stop>;
}

impl<B: C55xBus> RunOp<B> for Exec<'_, B, false> {
    #[inline(always)]
    fn run_op(&mut self, o: &crate::predecode::Op<B>) -> Result<(), Stop> {
        match o.handler {
            Some(h) => h(self, o),
            None => Err(Stop::Unimplemented(o.row)),
        }
    }
}

impl<B: C55xBus> RunOp<B> for Exec<'_, B, true> {
    #[inline(always)]
    fn run_op(&mut self, o: &crate::predecode::Op<B>) -> Result<(), Stop> {
        match self.pairs.and_then(|t| t.get(o.row)) {
            Some(h) => h(self, o),
            None => Err(Stop::Unimplemented(o.row)),
        }
    }
}

impl<'a, B: C55xBus> Exec<'a, B, true> {
    /// A parallel pair's context for the bundle `[pc, next)`, its rows' semantics from `pairs`.
    pub(crate) fn new_pair(
        core: &'a mut Core,
        bus: &'a mut B,
        pc: u32,
        next: u32,
        pairs: &'a crate::unit::Table<B, true>,
    ) -> Exec<'a, B, true> {
        Exec::make(core, bus, pc, next, Some(pairs))
    }
}

impl<'a, B: C55xBus> Exec<'a, B> {
    /// A lone bundle's context for the bundle `[pc, next)` (a pair's: `Exec::new_pair`).
    pub fn new(core: &'a mut Core, bus: &'a mut B, pc: u32, next: u32) -> Exec<'a, B> {
        Exec::make(core, bus, pc, next, None)
    }
}

impl<'a, B: C55xBus, const P: bool> Exec<'a, B, P> {
    /// A context for the bundle `[pc, next)`.
    fn make(
        core: &'a mut Core,
        bus: &'a mut B,
        pc: u32,
        next: u32,
        pairs: Option<&'a crate::unit::Table<B, true>>,
    ) -> Exec<'a, B, P> {
        let loop_start = core.regs.rsa;
        // this bundle's written words start over (the pair's writes start at `begin_pair`)
        core.scratch.nwritten = 0;
        core.scratch.written_overflow = false;
        Exec {
            core,
            bus,
            pc,
            bundle_pc: pc,
            next,
            rfile: 0,
            afile: 0,
            in_pair: false,
            member: 0,
            flow: None,
            repeat_set: false,
            cost: CostClass::Plain,
            port: None,
            port_io: 0,
            loop_start,
            committed: false,
            xmem_mmr: false,
            ymem_mmr: None,
            pairs,
        }
    }

    /// Where a block-repeat level goes back after its last bundle: RSAx as the bundle began. The loop decides in its
    /// last instruction's address phase ("BRC0 is decremented at the address phase of the last instruction of the
    /// loop", SPRU374G pp. 5-398, 5-405) and that instruction's own writes come in its execute and write phases
    /// (SPRU371F §1.4) \[C:doc\], so a write of RSAx there moves the next pass, not this one.
    #[must_use]
    pub(crate) const fn loop_start(&self) -> [u32; 2] {
        self.loop_start
    }

    /// Whether the bundle has made a data write or a port access, which no register undoes.
    pub(crate) const fn is_committed(&self) -> bool {
        self.committed
    }

    // ---- the port qualifiers ------------------------------------------------------------------------------------

    /// Names the executing instruction's port qualifier for its single operand's accesses.
    pub(crate) fn set_port(&mut self, write: Option<bool>) {
        self.port = write;
    }

    /// Checks the port qualifiers' directions after the bundle: the read qualifier (99h) may qualify an instruction
    /// whose single operand "is used in a read operation", the write qualifier (9Ah) one "used in a write operation"
    /// (SPRU374G p. 5-363, the two opcodes in the bullets' order; SPRU375G p. 5-328's readport and writeport)
    /// \[C:doc\]. A read-modify-write is both, so either qualifier moves both accesses to I/O space; the firmware's
    /// `OR #k16` read-modify-writes of I/O ports carry 9Ah on every build \[D\]. A pair is judged as one \[S\].
    ///
    /// # Errors
    /// [`Stop::Invalid`] for a load under the write qualifier or a store under the read one.
    pub(crate) fn port_direction(&self) -> Result<(), Stop> {
        let s = self.port_io;
        if s & 4 != 0 && s & 8 == 0 {
            return Err(Stop::Invalid(
                "a read through the write port qualifier (9Ah) by an instruction that writes nothing there \
                 (SPRU374G p. 5-363)",
            ));
        }
        if s & 2 != 0 && s & 1 == 0 {
            return Err(Stop::Invalid(
                "a write through the read port qualifier (99h) by an instruction that reads nothing there \
                 (SPRU374G p. 5-363)",
            ));
        }
        Ok(())
    }

    // ---- what the executor reads back ----------------------------------------------------------------------------

    /// The next pc the bundle chose, if it changed the flow.
    pub(crate) const fn flow(&self) -> Option<u32> {
        self.flow
    }

    /// The bundle's cost class.
    pub(crate) const fn cost(&self) -> CostClass {
        self.cost
    }

    // ---- state ---------------------------------------------------------------------------------------------------

    /// The registers the running instruction reads: in a pair its view, else the live registers.
    #[must_use]
    #[inline(always)]
    pub(crate) fn r(&self) -> Seen<'_> {
        Seen {
            r: self.file(self.rfile),
        }
    }

    /// The knobs.
    #[must_use]
    pub fn cfg(&self) -> &Config {
        &self.core.cfg
    }

    /// Whether planted defect `f` is on.
    #[must_use]
    pub fn fault(&self, f: Fault) -> bool {
        self.core.fault(f)
    }

    /// The executing instruction's address.
    #[must_use]
    pub const fn pc(&self) -> u32 {
        self.pc
    }

    /// The bundle's end: a relative label's base \[D\] and a call's return address.
    #[must_use]
    pub const fn next(&self) -> u32 {
        self.next
    }

    /// The bundle's first address (a pair's first instruction's; a repeat's target).
    #[must_use]
    pub const fn bundle_pc(&self) -> u32 {
        self.bundle_pc
    }

    /// The ASM field as a signed shift count −16…15 (SPRU371F §2.10.2.1) \[C:doc\]: revision 2's `ST1_55` bits 4–0
    /// ([`status::asm_field`]); 0 on the Lead3, which holds SXMD and arithmetic modes of unknown name there
    /// (`L3-ST1-LAYOUT`) \[S\].
    #[must_use]
    pub fn asm(&self) -> i8 {
        match status::asm_field(self.core.cfg.status) {
            Some((reg, lsb)) => ((((self.r().status(reg) >> lsb) & 0x1F) as i8) << 3) >> 3,
            None => 0,
        }
    }

    /// The return the die keeps for the Lead3's vector bits `10` ([`C55xBus::vector_return`]).
    #[must_use]
    pub fn vector_return(&self) -> crate::facts::VectorReturn {
        self.bus.vector_return()
    }

    /// `IDLE` at the chip ([`C55xBus::idle`]): whether the CPU's domain idles, where the chip says.
    pub(crate) fn chip_idles(&mut self) -> Option<bool> {
        self.bus.idle()
    }

    /// `MPNMC` changed ([`C55xBus::rom_mode`]).
    #[cold]
    pub(crate) fn rom_mode(&mut self) {
        self.bus.rom_mode();
    }

    /// Program bytes from `addr` into `buf` (a vector's record): how many some store backs, as [`C55xBus::fetch`].
    pub fn fetch_program(&mut self, addr: u32, buf: &mut [u8]) -> usize {
        self.bus.fetch(addr & PROG_MASK, buf)
    }

    /// Where mode `m` lives.
    #[must_use]
    pub fn place(&self, m: Mode) -> Place {
        self.core.place(m)
    }

    /// Mode `m`, as `Exec::r` holds it.
    #[must_use]
    #[inline(always)]
    pub fn mode(&self, m: Mode) -> bool {
        self.core.mode_of(self.r(), m)
    }

    /// Sets or clears mode `m` in the live registers (a flag an operation produces: TCx, CARRY, ACOVx); nothing where
    /// the layout has no place for it.
    pub fn set_mode(&mut self, m: Mode, v: bool) {
        if let Place::At { reg, bit } = self.core.place(m) {
            if P && self.in_pair {
                self.pair_status(reg, 1 << bit);
            }
            self.core.regs.put_status_bit(reg, bit, v);
        }
    }

    // ---- the flow and the cost -----------------------------------------------------------------------------------

    /// Continues at `target` after the bundle.
    ///
    /// # Errors
    /// [`Stop::Pair`] when the other half of a pair changed the flow too, or set up a repeat (`Exec::set_up_repeat`).
    pub fn jump(&mut self, target: u32) -> Result<(), Stop> {
        if self.flow.is_some() || self.repeat_set {
            return Err(Stop::Pair(TWO_FLOW_EFFECTS));
        }
        self.flow = Some(target & PROG_MASK);
        Ok(())
    }

    /// Notes a repeat's setup (`RPT`, `RPTADD`, `RPTSUB`, `RPTCC`, `RPTB`, `RPTBLOCAL`), a program-flow effect like a
    /// taken branch. Two in a pair (`RETCC || RPTB`, say) leave the next fetch and the loop context undocumented
    /// \[U\]: a stop, as in the N-version reference.
    ///
    /// # Errors
    /// [`Stop::Pair`] when the pair's other half changed the flow or set up a repeat.
    pub(crate) fn set_up_repeat(&mut self) -> Result<(), Stop> {
        if self.flow.is_some() || self.repeat_set {
            return Err(Stop::Pair(TWO_FLOW_EFFECTS));
        }
        self.repeat_set = true;
        Ok(())
    }

    /// Charges `class` (a pair charges its dearer half).
    pub fn charge(&mut self, class: CostClass) {
        if self.core.cfg.cost.of(class) > self.core.cfg.cost.of(self.cost) {
            self.cost = class;
        }
    }

    /// The program-flow unit's tripwire memory between bundles, for `crate::unit::p::after` at a bundle's end.
    pub(crate) fn flow_memory(&mut self) -> &mut FlowState {
        debug_assert!(
            !self.in_pair,
            "the flow's memory is the bundle's end's, outside any pair"
        );
        &mut self.core.regs.flow
    }

    // ---- the tripwires -------------------------------------------------------------------------------------------

    /// Counts a tripwire at the executing instruction.
    pub fn trip(&mut self, t: Trip) {
        let pc = self.pc;
        self.core.trips.hit(t, pc);
    }

    /// Notes a CDP-indirect data access. Under the Lead3 page model CDP is paged by MDP (`L3-CDP-PAGE`, US 6,363,470
    /// Table 1) \[R\]; where MDP05 (the frame's first reading \[U\]) holds another page, the access counts
    /// [`Trip::CdpPage`]: the first such access can decide the row.
    pub fn cdp_access(&mut self) {
        let differ = {
            let r = self.r();
            r.dph() != r.mdp05()
        };
        if differ && self.core.cfg.page == PageModel::Lead3Mdp {
            self.trip(Trip::CdpPage);
        }
    }
}

/// Every implemented row, with drawn fields, registers and memory, gives the same result in a lone bundle's context
/// and as a pair-of-one in a pair's (the pair table's semantics, no pair begun).
#[cfg(test)]
mod pair_of_one {
    use ngfxe_isa_c55x::encode::encode;
    use ngfxe_isa_c55x::field::letters;
    use ngfxe_isa_c55x::table::ROWS;

    use crate::harness::BareBus;
    use crate::{Config, Exec, Lead3};

    #[test]
    fn a_lone_bundle_runs_alike_in_a_pairs_context() {
        let mut x: u64 = 0x2545_F491_4F6C_DD1D;
        let mut next = || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        };
        let c: Lead3<BareBus> = Lead3::new(Config::lead3());
        let (mut ran, mut stopped, mut rows) = (0u32, 0u32, 0u32);
        for (r, row) in ROWS.iter().enumerate() {
            let Ok(id) = ngfxe_isa_c55x::decode::RowId::try_from(r) else {
                continue;
            };
            if c.table.get(id).is_none() {
                continue;
            }
            rows += 1;
            let (ls, n) = letters(row);
            for _ in 0..24 {
                let fields: alloc::vec::Vec<(u8, u32)> = ls[..n]
                    .iter()
                    .map(|&l| {
                        (
                            l,
                            (next() as u32) & [0x1, 0x7, 0xF, 0xFF, 0xFFFF][(next() % 5) as usize],
                        )
                    })
                    .collect();
                let Ok(e) = encode(r, &fields, false, None, &[]) else {
                    continue;
                };
                let mut bus = BareBus::new();
                bus.map_ram("ram", 0, 0x4_0000);
                let words: alloc::vec::Vec<u16> = (0..0x1000).map(|_| next() as u16).collect();
                bus.put_words(0x2000, &words);
                bus.load(0x1000, e.bytes());
                let mut core = c.core.clone();
                for k in 0..8 {
                    core.regs.ar[k] = 0x2000 + (next() % 0x800) as u16;
                }
                for k in 0..4 {
                    core.regs.ac[k] = next() & 0xFF_FFFF_FFFF;
                    core.regs.t[k] = next() as u16;
                }
                let b = crate::predecode::decode_bundle(&mut bus, &c.table, core.cfg.page, 0x1000);
                if b.stop().is_some() || b.b().is_some() {
                    continue;
                }
                let (mut ca, mut ba) = (core.clone(), bus.clone());
                let (mut cb, mut bb) = (core, bus);
                let (ra, fa, ka) = {
                    let mut e = Exec::new(&mut ca, &mut ba, 0x1000, b.next);
                    let r = crate::cpu::op(&mut e, &b.a);
                    (r, e.flow(), e.cost())
                };
                let (rb, fb, kb) = {
                    let mut e = Exec::new_pair(&mut cb, &mut bb, 0x1000, b.next, &c.pairs);
                    let r = crate::cpu::op(&mut e, &b.a);
                    (r, e.flow(), e.cost())
                };
                let what = row.syntax;
                assert_eq!(ra, rb, "{what} {fields:?}: the stop");
                assert_eq!((fa, ka), (fb, kb), "{what} {fields:?}: the flow and the cost");
                assert_eq!(ca.regs, cb.regs, "{what} {fields:?}: the registers");
                assert_eq!(ca.trips, cb.trips, "{what} {fields:?}: the tripwires");
                assert_eq!(ba.stores(), bb.stores(), "{what} {fields:?}: the memory");
                assert_eq!(ba.io_log(), bb.io_log(), "{what} {fields:?}: the I/O");
                if ra.is_ok() {
                    ran += 1;
                } else {
                    stopped += 1;
                }
            }
        }
        assert!(rows > 300 && ran > 3_000, "{rows} rows, {ran} ran, {stopped} stopped");
    }
}

#[cfg(test)]
mod tests {
    use super::{field, get, put};
    use crate::regs::Regs;

    /// The registers that differ, as bits in [`field`]'s documented order (the one-write rule's bits), one comparison
    /// each.
    fn reference(a: &Regs, b: &Regs) -> u128 {
        let mut m = 0u128;
        let mut i = 0u32;
        let mut bit = |differ: bool| {
            if differ {
                m |= 1 << i;
            }
            i += 1;
        };
        for k in 0..4 {
            bit(a.ac[k] != b.ac[k]);
        }
        for k in 0..4 {
            bit(a.t[k] != b.t[k]);
        }
        for k in 0..8 {
            bit(a.ar[k] != b.ar[k]);
        }
        for k in 0..8 {
            bit(a.arh[k] != b.arh[k]);
        }
        bit(a.cdp != b.cdp);
        bit(a.cdph != b.cdph);
        bit(a.dp != b.dp);
        bit(a.dph != b.dph);
        bit(a.mdp05 != b.mdp05);
        bit(a.mdp67 != b.mdp67);
        bit(a.pdp != b.pdp);
        bit(a.sp != b.sp);
        bit(a.ssp != b.ssp);
        bit(a.sph != b.sph);
        for k in 0..3 {
            bit(a.bk[k] != b.bk[k]);
        }
        for k in 0..5 {
            bit(a.bsa[k] != b.bsa[k]);
        }
        for k in 0..2 {
            bit(a.trn[k] != b.trn[k]);
        }
        for k in 0..2 {
            bit(a.brc[k] != b.brc[k]);
        }
        bit(a.brs1 != b.brs1);
        bit(a.csr != b.csr);
        bit(a.rptc != b.rptc);
        for k in 0..2 {
            bit(a.rsa[k] != b.rsa[k]);
        }
        for k in 0..2 {
            bit(a.rea[k] != b.rea[k]);
        }
        for k in 0..2 {
            bit(a.ier[k] != b.ier[k]);
        }
        for k in 0..2 {
            bit(a.ifr[k] != b.ifr[k]);
        }
        for k in 0..2 {
            bit(a.dbier[k] != b.dbier[k]);
        }
        bit(a.ivpd != b.ivpd);
        bit(a.ivph != b.ivph);
        bit(a.reta != b.reta);
        bit(a.cfct != b.cfct);
        bit(a.xpc != b.xpc);
        bit(a.mmr37 != b.mmr37);
        bit(a.mmr5c != b.mmr5c);
        m
    }

    /// Each id reaches one register and only it, and each of the first 66 is the documented order's register.
    #[test]
    fn every_id_is_one_register_in_the_documented_order() {
        let zero = Regs::zero();
        for id in 0..field::IDS as u32 {
            let mut r = zero;
            // a value every register can hold: 1 (a bool, the stack mode `DualSlow`, a one-bit field)
            put(&mut r, id, 1);
            assert_eq!(get(&r, id), 1, "id {id} reads back");
            for other in (0..field::IDS as u32).filter(|&o| o != id) {
                assert_eq!(get(&r, other), get(&zero, other), "id {id} leaves id {other}");
            }
            if id < 66 {
                assert_eq!(reference(&zero, &r), 1 << id, "id {id} is the documented order's");
            } else {
                assert_eq!(reference(&zero, &r), 0, "id {id} is past the 66");
            }
        }
        assert_eq!(field::FIELDS.count_ones(), 66);
    }
}

/// The data address the core of bus `$b` forms for `$word` under page model `$page`: [`Ea::data_in`] where
/// [`crate::bus::C55xBus::MMR_EVERY_PAGE`], else [`Ea::data_on`]. The branch is on a constant, so a bus with the
/// reference facts compiles to the `data_in` call alone.
macro_rules! data_ea {
    ($b:ident, $word:expr, $page:expr $(,)?) => {
        if <$b as $crate::bus::C55xBus>::MMR_EVERY_PAGE {
            $crate::exec::Ea::data_in($word, $page)
        } else {
            $crate::exec::Ea::data_on($word, $page, <$b as $crate::bus::C55xBus>::CORE.mmr_pages)
        }
    };
}
pub(crate) use data_ea;
