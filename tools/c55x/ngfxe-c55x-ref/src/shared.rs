// SPDX-License-Identifier: MPL-2.0

//! **The shared surface**: the only types the core's side and this reference share: machine state only, at most a row
//! id and raw field bits (`docs/architecture/processors-and-dsp.md#how-processors-are-checked`). The core
//! (`ngfxe-cpu-c55x`) never sees them; its adapter (`ngfxe-c55x-kit`) maps the core's results onto them.
//!
//! Rules this module keeps, so it can move without taking anything along:
//!
//! - it depends on nothing else in this crate (only `alloc` collections);
//! - it holds **data and vocabulary only** — no decoding, no semantics, no table;
//! - the field vocabulary ([`Sym`]) is the manual's own (SPRU375G Table 6-2's symbols), so each side maps its own
//!   decoder onto it independently, and a field one side transcribed wrongly shows up as a differing value;
//! - the row identity ([`RowId`]) is a Table 6-1 ordinal (SPRU374G and SPRU375G print the same 393 rows in the same
//!   sequential order \[C\]), or a delta number from the delta register.
//!
//! The memory model is a sparse store over a deterministic background ([`background_word`]), so a random state needs
//! no allocation and both sides read the same never-written words.

use alloc::collections::BTreeMap;

/// Which page model and early-core deltas a machine runs.
///
/// `Rev2` is the revision-2 core the manuals describe (`XARn`, `XDP`, `XSP`, `XCDP`, the rev-2 status layouts and
/// MMR map). `Lead3Mdp` is the early core the delta sources describe: three main data page registers (MDP, MDP05,
/// MDP67), the stacks in page 0, the early status-register layouts and MMR map (the TI patent family \[R\], SPRS076
/// Table 3-9 \[C\]); the extended-register rows are delta rows there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PageModel {
    /// The revision-2 core of SPRU371F/SPRU375G.
    Rev2,
    /// The Lead3's page model and early-core deltas.
    Lead3Mdp,
}

/// An instruction row: a SPRU375G Table 6-1 ordinal (1..=393, [`RowId::table`]), or a delta row number: 1000 + 16 x
/// the delta register row's index in `ngfxe_c55x_deltas::ENTRIES` + the form's index in that row's `pattern`
/// ([`RowId::delta`]; the shared surface's own numbering, which both sides take from here: the register names its rows,
/// it does not number them).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RowId(pub u16);

impl RowId {
    /// The first delta row number; the Table 6-1 ordinals lie below it.
    const DELTAS: u16 = 1000;

    /// The Table 6-1 row at `index` from 0, in the manuals' order: its ordinal, `index + 1`.
    #[must_use]
    pub const fn table(index: usize) -> RowId {
        RowId(index as u16 + 1)
    }

    /// Form `form` of the delta register row at `entry` (its index in `ngfxe_c55x_deltas::ENTRIES`): `1000 + 16 x
    /// entry + form`.
    #[must_use]
    pub const fn delta(entry: usize, form: u8) -> RowId {
        RowId(Self::DELTAS + 16 * entry as u16 + form as u16)
    }

    /// Whether it is a delta row number, not a Table 6-1 ordinal.
    #[must_use]
    pub const fn is_delta(self) -> bool {
        self.0 >= Self::DELTAS
    }
}

/// A field of an opcode pattern, named by SPRU375G Table 6-2's symbol (pp. 6-16..6-24).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Sym {
    /// `E`: the parallel enable bit.
    E,
    /// `%`: the rounding bit.
    Rnd,
    /// `AAAA AAAI`: the Smem/Lmem/Baddr addressing byte.
    Smem,
    /// `CCC CCCC`: a condition field.
    Cond,
    /// `cc`: a relational operator.
    Relop,
    /// `DD`: a destination accumulator.
    AccDst,
    /// `SS`: a source accumulator.
    AccSrc,
    /// `dd`: a destination temporary register.
    TDst,
    /// `ss`: a source temporary register.
    TSrc,
    /// `FSSS`: a source accumulator, auxiliary or temporary register.
    Fsss,
    /// `FDDD`: a destination accumulator, auxiliary or temporary register.
    Fddd,
    /// `XSSS`: a source accumulator or extended register.
    Xsss,
    /// `XDDD`: a destination accumulator or extended register.
    Xddd,
    /// `XXX`: the Xmem auxiliary register.
    XAr,
    /// `MMM` after `XXX`: the Xmem modifier.
    XMod,
    /// `YYY`: the Ymem auxiliary register.
    YAr,
    /// `MMM` after `YYY`: the Ymem modifier.
    YMod,
    /// `mm`: the Cmem modifier.
    Cmem,
    /// `k...k`: an unsigned constant.
    KUns,
    /// `K...K`: a signed constant.
    KSig,
    /// `l...l`: an unsigned program-relative label.
    LUns,
    /// `L...L`: a signed program-relative label.
    LSig,
    /// `P...P`: an absolute program (or data) address.
    PAbs,
    /// `D...D`: an absolute data address.
    DAbs,
    /// `SHFT`: a 4-bit shift, 0..15.
    Shift4,
    /// `SHIFTW`: a 6-bit signed shift, -32..31.
    ShiftW,
    /// `g`: the M40 keyword.
    M40,
    /// `u` (or `uu`): the uns keyword(s).
    Uns,
    /// `U`: the T3 update.
    T3,
    /// `r`: TRN0 or TRN1.
    Trn,
    /// `t` (or `tt`): the TCx selection(s).
    Tc,
    /// `vv`: the rotate BitIn/BitOut selections.
    Vv,
    /// The 2-byte addressing-mode extension (k16, K16).
    Ext16,
    /// The 3-byte addressing-mode extension (k23; its top bit discarded).
    Ext24,
}

/// The most fields a row carries (the dual-MAC rows carry ten, plus an extension).
pub const MAX_FIELDS: usize = 12;

/// The raw fields of one decoded instruction, in pattern order (most significant first).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Fields {
    n: u8,
    items: [(Sym, u32); MAX_FIELDS],
}

impl Default for Fields {
    fn default() -> Self {
        Self::new()
    }
}

impl Fields {
    /// No fields.
    #[must_use]
    pub const fn new() -> Self {
        Fields {
            n: 0,
            items: [(Sym::E, 0); MAX_FIELDS],
        }
    }

    /// Appends a field; a row with more than [`MAX_FIELDS`] fields is a table error and panics.
    pub fn push(&mut self, sym: Sym, value: u32) {
        let i = usize::from(self.n);
        assert!(i < MAX_FIELDS, "more than {MAX_FIELDS} fields in one row");
        self.items[i] = (sym, value);
        self.n += 1;
    }

    /// The fields in pattern order.
    #[must_use]
    pub fn as_slice(&self) -> &[(Sym, u32)] {
        &self.items[..usize::from(self.n)]
    }
}

/// One decoded instruction as both decoders report it: the row, the length (addressing extension included), the
/// bytes it spans and its raw fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RawInsn {
    /// The row.
    pub row: RowId,
    /// The length in bytes, the addressing-mode extension included (1..=7).
    pub len: u8,
    /// The raw fields in pattern order; the extension last.
    pub fields: Fields,
}

/// What a decoder says about the bytes at one address.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RawDecode {
    /// A row decoded.
    Insn(RawInsn),
    /// A soft-dual packet (the delta register's `L3-SD-FAMILY`; `Lead3Mdp` only): its two instructions and the
    /// packet's length. Each member is its row (a Table 6-1 ordinal, or a delta number for an adopted Lead3 row) with the
    /// raw fields revision 2's encoding of that row would carry, its `len` that row's length (no extension); with a
    /// memory second (`L3-SD-MEM`) the first's Smem field is replaced in place by XAr, XMod and the second's by YAr,
    /// YMod; with a MAR second (`L3-SD-MAR`) the first keeps its Smem (the packet's byte 1) and the second is the MAR
    /// row read from `0001 0100`, its byte 1, `FDDD cccc` (E clear, so its E field is 0).
    SoftDual {
        /// The first instruction.
        first: RawInsn,
        /// The second instruction.
        second: RawInsn,
        /// The packet's length in bytes (4 to 6).
        len: u8,
    },
    /// No row matches: the head byte and, when the head is assigned, the first 16 bits (the sub-code).
    Unknown {
        /// The first byte.
        head: u8,
        /// The first two bytes, big-endian (the second is 0 when there is none).
        first16: u16,
    },
    /// Two rows match (SPRU375G p. 6-13's two overlapping pairs) and the page model does not settle it.
    Ambiguous {
        /// The two rows.
        rows: [RowId; 2],
    },
    /// A row the page model treats as a delta that is still \[U\]: stop and report.
    Delta {
        /// The row.
        row: RowId,
    },
    /// Fewer bytes than the row needs.
    Truncated,
}

/// A 24-bit program byte address, a 23-bit data word address, or a 16-bit I/O address.
pub type Addr = u32;

/// The architectural state of one C55x/Lead3 core, as the differential compares it.
///
/// Registers are held raw; the status registers in the page model's own layout (the reference's `status` module
/// gives both per-bit tables). Hidden sequencer state that the manuals define an encoding for (the loop context in
/// CFCT's form) is part of the state; pipeline internals are not. Two invariants both sides keep: `st[0]` bits 8-0
/// equal `dp` bits 15-7 (SPRU371F §2.10.1.3: one storage seen twice), and the unused fields of a page model stay 0.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[allow(missing_docs)] // the register names are the manual's own
pub struct MachineState {
    /// AC0..AC3, 40 bits each.
    pub ac: [u64; 4],
    pub t: [u16; 4],
    pub ar: [u16; 8],
    /// Rev2: the high parts of XAR0..XAR7 (7 bits). Unused under `Lead3Mdp`.
    pub arh: [u8; 8],
    pub cdp: u16,
    /// Rev2: CDPH. Unused under `Lead3Mdp` (CDP pages through MDP there).
    pub cdph: u8,
    pub dp: u16,
    /// Rev2: DPH. `Lead3Mdp`: MDP (the same MMR, 0x2B).
    pub dph: u8,
    /// `Lead3Mdp`: MDP05 (MMR 0x2C). Unused under `Rev2`.
    pub mdp05: u8,
    /// `Lead3Mdp`: MDP67 (MMR 0x2D). Unused under `Rev2`.
    pub mdp67: u8,
    pub sp: u16,
    pub ssp: u16,
    /// Rev2: SPH. Unused under `Lead3Mdp` (the stacks live in page 0 there).
    pub sph: u8,
    /// 9 bits.
    pub pdp: u16,
    /// BK03, BK47, BKC.
    pub bk: [u16; 3],
    /// BSA01, BSA23, BSA45, BSA67, BSAC (the patents' BOF01..BOFC).
    pub bsa: [u16; 5],
    pub trn: [u16; 2],
    pub brc0: u16,
    pub brc1: u16,
    pub brs1: u16,
    /// RSA0, RSA1 (24 bits).
    pub rsa: [u32; 2],
    /// REA0, REA1 (24 bits).
    pub rea: [u32; 2],
    /// RPTC; during a `while (cond && (RPTC < k8)) repeat` its bits 15-8 hold the condition (SPRU375G p. 5-357).
    pub rptc: u16,
    pub csr: u16,
    /// ST0..ST3 in the page model's layout.
    pub st: [u16; 4],
    pub ier: [u16; 2],
    pub ifr: [u16; 2],
    pub dbier: [u16; 2],
    pub ivpd: u16,
    pub ivph: u16,
    /// The program counter (24-bit byte address) of the next execution packet.
    pub pc: u32,
    /// RETA (24 bits).
    pub reta: u32,
    pub cfct: u8,
    /// DBSTAT: saved and restored with the interrupt context (SPRU371F §4.4).
    pub dbstat: u16,
    /// The live loop context in CFCT's form (SPRU371F Table 2-11): bit 7 a single repeat is active, bit 6 it is the
    /// conditional one, bits 3-0 the block-repeat code (0, 2, 3, 7, 8, 9).
    pub loop_ctx: u8,
    /// The stack configuration read from the reset vector (SPRU371F Table 4-2): 0 dual 16-bit with fast return,
    /// 1 dual 16-bit with slow return, 2 32-bit with slow return.
    pub stack_mode: u8,
    /// Hardware reset holds interrupts off until software writes SP and SSP (SPRU371F §5.5.1 note 2): bit 0 SP
    /// written, bit 1 SSP written; 3 = open.
    pub stack_init: u8,
    /// INTM in the pipeline (SPRU371F §2.10.2.8): bit `i` (0-4) the INTM the packet `i + 1` back found as it started,
    /// kept as its difference from INTM — 0 when nothing is in flight. Bit 4's value is the one acceptance reads before
    /// revision 2.2 ([`crate::model::config::Knobs::intm_window`]).
    pub intm_lag: u8,
    /// A pending execute-conditionally for the next packet: 0 none; else bit 7 set, bit 0 its address phase runs,
    /// bit 1 its execute phase runs.
    pub xcc: u8,
    /// The CPU is halted in IDLE.
    pub idle: bool,
    /// `Lead3Mdp`: the idle handshake's acknowledgement, ST3 bits 0-1 as the UPP has acted on them, which MMR 0x37
    /// returns (`L3-IDLE-HANDSHAKE`, `L3-MMR-37`; the register's default `Lead3Acks::Immediate` \[S\]).
    pub idle_ack: u8,
    /// `Rev2`: MMR 0x37, a storage word ("BIOS", SPRS076O Table 3-9).
    pub mmr_latch: u16,
    /// MMR 0x1E, bits 7-0: "set aside for compatibility with TMS320C54x code that uses the program counter extension
    /// register (XPC)" (SPRU371F Table 2-2) \[C\] -- stored and read back, no effect on the flow.
    pub xpc: u8,
    /// An NMI detected and not yet taken: the pin is sampled and a detected request "is always performed" (SPRS076O
    /// §3.5.2 and its pin table) \[C\], so it waits out a boundary that takes nothing (after a standalone
    /// execute-conditionally, before the stacks are written) as a maskable request waits in IFR. No register shows it.
    pub nmi_pending: bool,
}

impl Default for MachineState {
    fn default() -> Self {
        MachineState {
            ac: [0; 4],
            t: [0; 4],
            ar: [0; 8],
            arh: [0; 8],
            cdp: 0,
            cdph: 0,
            dp: 0,
            dph: 0,
            mdp05: 0,
            mdp67: 0,
            sp: 0,
            ssp: 0,
            sph: 0,
            pdp: 0,
            bk: [0; 3],
            bsa: [0; 5],
            trn: [0; 2],
            brc0: 0,
            brc1: 0,
            brs1: 0,
            rsa: [0; 2],
            rea: [0; 2],
            rptc: 0,
            csr: 0,
            st: [0; 4],
            ier: [0; 2],
            ifr: [0; 2],
            dbier: [0; 2],
            ivpd: 0xFFFF,
            ivph: 0xFFFF,
            pc: 0,
            reta: 0,
            cfct: 0,
            dbstat: 0,
            loop_ctx: 0,
            stack_mode: 0,
            stack_init: 3,
            intm_lag: 0,
            xcc: 0,
            idle: false,
            idle_ack: 0,
            mmr_latch: 0,
            xpc: 0,
            nmi_pending: false,
        }
    }
}

/// The address spaces. Program space is data space seen as bytes (SPRU371F §3.1: "all 16M bytes of memory are
/// addressable as program space or data space"; data word `w` is program bytes `2w` (bits 15-8) and `2w + 1`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Space {
    /// Data words (23-bit word addresses), and through them program bytes.
    Data,
    /// I/O words (16-bit addresses).
    Io,
}

/// The never-written content of an address: SplitMix64 of the seed, the space and the address. Both sides must read
/// exactly this, so it is part of the shared surface.
#[must_use]
pub fn background_word(seed: u64, space: Space, addr: Addr) -> u16 {
    let tag: u64 = match space {
        Space::Data => 0x4441_5441,
        Space::Io => 0x494F_494F,
    };
    let z = seed ^ (tag << 32) ^ u64::from(addr);
    (mix(z.wrapping_add(0x9E37_79B9_7F4A_7C15)) >> 16) as u16
}

/// SplitMix64's output mix: the background's ([`background_word`]) and the drivers' random source's
/// (`diff::rng`), one copy in the crate.
#[must_use]
pub fn mix(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// The memory of a differential run: the words written, over the seeded background. The memory-mapped registers
/// are registers, not memory: a side never stores their addresses here.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Memory {
    /// The background seed.
    pub seed: u64,
    /// Data words written (23-bit word addresses).
    pub data: BTreeMap<Addr, u16>,
    /// I/O words written.
    pub io: BTreeMap<Addr, u16>,
}

impl Memory {
    /// An empty memory over `seed`'s background.
    #[must_use]
    pub fn new(seed: u64) -> Self {
        Memory {
            seed,
            ..Memory::default()
        }
    }

    /// A data word.
    #[must_use]
    pub fn data_word(&self, addr: Addr) -> u16 {
        let a = addr & 0x7F_FFFF;
        match self.data.get(&a) {
            Some(w) => *w,
            None => background_word(self.seed, Space::Data, a),
        }
    }

    /// Writes a data word.
    pub fn set_data(&mut self, addr: Addr, value: u16) {
        self.data.insert(addr & 0x7F_FFFF, value);
    }

    /// An I/O word.
    #[must_use]
    pub fn io_word(&self, addr: Addr) -> u16 {
        let a = addr & 0xFFFF;
        match self.io.get(&a) {
            Some(w) => *w,
            None => background_word(self.seed, Space::Io, a),
        }
    }

    /// Writes an I/O word.
    pub fn set_io(&mut self, addr: Addr, value: u16) {
        self.io.insert(addr & 0xFFFF, value);
    }

    /// A program byte: the high byte of data word `addr / 2` at an even address, its low byte at an odd one.
    #[must_use]
    pub fn prog_byte(&self, addr: Addr) -> u8 {
        let a = addr & 0xFF_FFFF;
        let w = self.data_word(a >> 1);
        if a & 1 == 0 { (w >> 8) as u8 } else { w as u8 }
    }

    /// Writes program bytes from `addr` on (into the data words that hold them).
    pub fn put_prog(&mut self, addr: Addr, bytes: &[u8]) {
        for (i, b) in bytes.iter().enumerate() {
            let a = (addr + i as u32) & 0xFF_FFFF;
            let w = self.data_word(a >> 1);
            let w = if a & 1 == 0 {
                (w & 0x00FF) | (u16::from(*b) << 8)
            } else {
                (w & 0xFF00) | u16::from(*b)
            };
            self.set_data(a >> 1, w);
        }
    }
}

/// What the environment asserts at an instruction boundary.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Lines {
    /// Maskable hardware requests to latch into IFR0/IFR1 before the boundary's acceptance check.
    pub request: [u16; 2],
    /// The NMI input: a request detected at this boundary (held in [`MachineState::nmi_pending`] until taken).
    pub nmi: bool,
    /// The hardware reset input.
    pub reset: bool,
}

/// Why a step stopped instead of retiring (stop and report, never guess).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Stop {
    /// No row matches the bytes at `pc`.
    Unknown {
        /// The address.
        pc: Addr,
        /// The head byte.
        head: u8,
        /// The first 16 bits.
        first16: u16,
    },
    /// Two rows match and the page model does not settle it.
    Ambiguous {
        /// The address.
        pc: Addr,
        /// The rows.
        rows: [RowId; 2],
    },
    /// A delta row still \[U\] under this page model.
    Delta {
        /// The address.
        pc: Addr,
        /// The row.
        row: RowId,
    },
    /// A row this implementation does not execute.
    Unimplemented {
        /// The address.
        pc: Addr,
        /// The row.
        row: RowId,
    },
    /// Behaviour the sources leave undefined here (an out-of-range circular step, a reserved code, a same-register
    /// pair, ...).
    Unspecified {
        /// The address.
        pc: Addr,
        /// What.
        what: &'static str,
    },
    /// Bytes that decode, but not to a packet the rules allow (SPRU375G §2.2, §2.5).
    Illegal {
        /// The address.
        pc: Addr,
        /// Why.
        what: &'static str,
    },
    /// An MMR that no source defines and the firmware does not use.
    UnknownMmr {
        /// The address.
        pc: Addr,
        /// The data address.
        addr: Addr,
    },
}

/// The outcome of one step.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Outcome {
    /// One execution packet retired (one iteration, inside a repeat).
    Retired,
    /// An interrupt was taken at the boundary: context saved, PC at the ISR.
    Interrupt {
        /// The vector number.
        vector: u8,
    },
    /// The CPU is halted in IDLE, waiting for an interrupt.
    Idle,
    /// Stopped: nothing changed.
    Stop(Stop),
}
