// SPDX-License-Identifier: MPL-2.0

//! **The C55x's fields** (the guest's table, [`FIELDS`]): every register the translator reaches, architectural
//! ([`Regs`]) and the hidden state the P unit keeps between bundles ([`FlowState`]), and the slots of the block's
//! [`Frame`]. A [`Field`] (the engine's) is an index into this table, which gives each its name, width, place and
//! offset, so every executor reads the same thing: the safe-Rust executor through [`get`] and [`set`], a native one at
//! its offset from its base (this build's `core::mem::offset_of!`: the translator and the code it makes always run in
//! one binary). The names are [`C55xFields`]' constants (`Field::AC0`, with the trait in scope).
//!
//! A field's value is zero-extended from its width on a load and truncated to it on a store; a flag (`W::B1`) is 0 or 1
//! and the builder only ever stores 0 or 1 there. The stack configuration is read, never written, by a block.

use core::mem::offset_of;

use ngfxe_cpu_c55x::regs::{FlowState, Regs, StackMode};

use ngfxe_xlat::field::W;
pub(crate) use ngfxe_xlat::field::{Field, FieldInfo};

use crate::frame::{Frame, HITS, READS, WRITES};
use ngfxe_xlat::frame::{CYCLES, Head, INSTR, STEPS};

/// The frame's head in the frame (its first part).
const HEAD: usize = offset_of!(Frame, head);

/// **The C55x's fields by name** (the engine's [`Field`] is a bare index): `Field::AC0` and the rest with this trait in
/// scope, and each field's entry.
pub trait C55xFields: Sized {
    /// The accumulators.
    const AC: [Field; 4] = [Self::AC0, Self::AC1, Self::AC2, Self::AC3];
    /// The temporary registers.
    const T: [Field; 4] = [Self::T0, Self::T1, Self::T2, Self::T3];
    /// The auxiliary registers.
    const AR: [Field; 8] = [
        Self::AR0,
        Self::AR1,
        Self::AR2,
        Self::AR3,
        Self::AR4,
        Self::AR5,
        Self::AR6,
        Self::AR7,
    ];
    /// The auxiliary registers' high parts, their pages under revision 2's page model.
    const ARH: [Field; 8] = [
        Self::ARH0,
        Self::ARH1,
        Self::ARH2,
        Self::ARH3,
        Self::ARH4,
        Self::ARH5,
        Self::ARH6,
        Self::ARH7,
    ];
    /// The circular buffers' sizes (BK03, BK47, BKC).
    const BK: [Field; 3] = [Self::BK0, Self::BK1, Self::BK2];
    /// The circular buffers' starts (BSA01, BSA23, BSA45, BSA67, BSAC).
    const BSA: [Field; 5] = [Self::BSA0, Self::BSA1, Self::BSA2, Self::BSA3, Self::BSA4];
    /// TRN0, TRN1.
    const TRN: [Field; 2] = [Self::TRN0, Self::TRN1];
    /// BRC0, BRC1.
    const BRC: [Field; 2] = [Self::BRC0, Self::BRC1];
    /// RSA0, RSA1.
    const RSA: [Field; 2] = [Self::RSA0, Self::RSA1];
    /// REA0, REA1.
    const REA: [Field; 2] = [Self::REA0, Self::REA1];
    /// IER0, IER1.
    const IER: [Field; 2] = [Self::IER0, Self::IER1];
    /// IFR0, IFR1.
    const IFR: [Field; 2] = [Self::IFR0, Self::IFR1];
    /// The status registers (`ST0_55`'s bits 15–9: its DP field is DP's).
    const ST: [Field; 4] = [Self::ST0, Self::ST1, Self::ST2, Self::ST3];
    /// BRC0 and BRC1 as the last bundle left them (the tripwires' memory).
    const BRC_SEEN: [Field; 2] = [Self::BRC_SEEN0, Self::BRC_SEEN1];
    /// The instructions since BRC0 and BRC1 last changed (saturating).
    const BRC_AGE: [Field; 2] = [Self::BRC_AGE0, Self::BRC_AGE1];
    /// The tripwires' ages' bases in the frame ([`ngfxe_xlat::frame::Head::ages`]): BRC0's, BRC1's, MPNMC's.
    const AGE_BASE: [Field; 3] = [Self::AGE_BASE0, Self::AGE_BASE1, Self::AGE_BASE_MPNMC];
    /// The program bytes a running local loop keeps in the instruction buffer queue.
    const IBQ: [Field; 2] = [Self::IBQ0, Self::IBQ1];
    /// The frame's counters: bundles run, instructions retired, cycles, the internal RAM's data reads and writes, the
    /// instruction cache's lines hit ([`ngfxe_xlat::build`]'s `STEPS`, `INSTR`, `CYCLES`, `READS`, `WRITES`, `HITS`).
    const COUNTERS: [Field; 6] = [
        Self::STEPS,
        Self::INSTR,
        Self::CYCLES,
        Self::READS,
        Self::WRITES,
        Self::HITS,
    ];

    /// The field with index `i`, if there is one.
    fn from_index(i: usize) -> Option<Field>;

    /// Its name.
    fn name(self) -> &'static str;

    /// Its width.
    fn width(self) -> W;

    /// Whether it is a slot of the frame (else of the register file).
    fn in_frame(self) -> bool;

    /// Whether a block may write it (the stack configuration is only ever read).
    fn writable(self) -> bool;

    // ---- the fields by name, each at its index in `FIELDS` ----

    /// AC0.
    const AC0: Field = Field::new(0);
    /// AC1.
    const AC1: Field = Field::new(1);
    /// AC2.
    const AC2: Field = Field::new(2);
    /// AC3.
    const AC3: Field = Field::new(3);
    /// T0.
    const T0: Field = Field::new(4);
    /// T1.
    const T1: Field = Field::new(5);
    /// T2.
    const T2: Field = Field::new(6);
    /// T3.
    const T3: Field = Field::new(7);
    /// AR0.
    const AR0: Field = Field::new(8);
    /// AR1.
    const AR1: Field = Field::new(9);
    /// AR2.
    const AR2: Field = Field::new(10);
    /// AR3.
    const AR3: Field = Field::new(11);
    /// AR4.
    const AR4: Field = Field::new(12);
    /// AR5.
    const AR5: Field = Field::new(13);
    /// AR6.
    const AR6: Field = Field::new(14);
    /// AR7.
    const AR7: Field = Field::new(15);
    /// CDP.
    const CDP: Field = Field::new(16);
    /// DP.
    const DP: Field = Field::new(17);
    /// DPH.
    const DPH: Field = Field::new(18);
    /// MDP05.
    const MDP05: Field = Field::new(19);
    /// MDP67.
    const MDP67: Field = Field::new(20);
    /// PDP.
    const PDP: Field = Field::new(21);
    /// SP.
    const SP: Field = Field::new(22);
    /// SSP.
    const SSP: Field = Field::new(23);
    /// SPH.
    const SPH: Field = Field::new(24);
    /// BK03.
    const BK0: Field = Field::new(25);
    /// BK47.
    const BK1: Field = Field::new(26);
    /// BKC.
    const BK2: Field = Field::new(27);
    /// BSA01.
    const BSA0: Field = Field::new(28);
    /// BSA23.
    const BSA1: Field = Field::new(29);
    /// BSA45.
    const BSA2: Field = Field::new(30);
    /// BSA67.
    const BSA3: Field = Field::new(31);
    /// BSAC.
    const BSA4: Field = Field::new(32);
    /// TRN0.
    const TRN0: Field = Field::new(33);
    /// TRN1.
    const TRN1: Field = Field::new(34);
    /// BRC0.
    const BRC0: Field = Field::new(35);
    /// BRC1.
    const BRC1: Field = Field::new(36);
    /// BRS1.
    const BRS1: Field = Field::new(37);
    /// RSA0.
    const RSA0: Field = Field::new(38);
    /// RSA1.
    const RSA1: Field = Field::new(39);
    /// REA0.
    const REA0: Field = Field::new(40);
    /// REA1.
    const REA1: Field = Field::new(41);
    /// CSR.
    const CSR: Field = Field::new(42);
    /// RPTC.
    const RPTC: Field = Field::new(43);
    /// IER0.
    const IER0: Field = Field::new(44);
    /// IER1.
    const IER1: Field = Field::new(45);
    /// IFR0.
    const IFR0: Field = Field::new(46);
    /// IFR1.
    const IFR1: Field = Field::new(47);
    /// ST0_55.
    const ST0: Field = Field::new(48);
    /// ST1_55.
    const ST1: Field = Field::new(49);
    /// ST2_55.
    const ST2: Field = Field::new(50);
    /// ST3_55.
    const ST3: Field = Field::new(51);
    /// PC.
    const PC: Field = Field::new(52);
    /// loop context.
    const LOOP_CTX: Field = Field::new(53);
    /// SP written.
    const SP_INIT: Field = Field::new(54);
    /// SSP written.
    const SSP_INIT: Field = Field::new(55);
    /// idle.
    const IDLE: Field = Field::new(56);
    /// INTM window.
    const INTM_WINDOW: Field = Field::new(57);
    /// NMI pending.
    const NMI_PENDING: Field = Field::new(58);
    /// XCC verdict.
    const XCC: Field = Field::new(59);
    /// repeat set up.
    const RPT_NEW: Field = Field::new(60);
    /// BRC0 seen.
    const BRC_SEEN0: Field = Field::new(61);
    /// BRC1 seen.
    const BRC_SEEN1: Field = Field::new(62);
    /// BRC0 age.
    const BRC_AGE0: Field = Field::new(63);
    /// BRC1 age.
    const BRC_AGE1: Field = Field::new(64);
    /// MPNMC seen.
    const MPNMC_SEEN: Field = Field::new(65);
    /// MPNMC age.
    const MPNMC_AGE: Field = Field::new(66);
    /// queue start.
    const IBQ0: Field = Field::new(67);
    /// queue end.
    const IBQ1: Field = Field::new(68);
    /// stack configuration.
    const STACK: Field = Field::new(69);
    /// CDPH.
    const CDPH: Field = Field::new(70);
    /// DBIER0.
    const DBIER0: Field = Field::new(71);
    /// DBIER1.
    const DBIER1: Field = Field::new(72);
    /// IVPD.
    const IVPD: Field = Field::new(73);
    /// IVPH.
    const IVPH: Field = Field::new(74);
    /// XPC.
    const XPC: Field = Field::new(75);
    /// MMR 0x5C.
    const MMR5C: Field = Field::new(76);
    /// frame budget.
    const BUDGET: Field = Field::new(77);
    /// frame steps.
    const STEPS: Field = Field::new(78);
    /// frame instr.
    const INSTR: Field = Field::new(79);
    /// frame cycles.
    const CYCLES: Field = Field::new(80);
    /// frame reads (the internal RAM's data reads a block made: the bus's count, state).
    const READS: Field = Field::new(81);
    /// frame writes (the internal RAM's data writes a block made: the bus's count, state).
    const WRITES: Field = Field::new(82);
    /// frame hits (the 32-bit lines a block fetched through the instruction cache: its hit count, state).
    const HITS: Field = Field::new(83);
    /// frame BRC0 age base ([`ngfxe_xlat::frame::Head::ages`]).
    const AGE_BASE0: Field = Field::new(84);
    /// frame BRC1 age base.
    const AGE_BASE1: Field = Field::new(85);
    /// frame MPNMC age base.
    const AGE_BASE_MPNMC: Field = Field::new(86);
    /// DBSTAT, the debug status `RETI` restores.
    const DBSTAT: Field = Field::new(87);
    /// RETA, the fast return's address.
    const RETA: Field = Field::new(88);
    /// CFCT, the fast return's loop context.
    const CFCT: Field = Field::new(89);
    /// frame write guard's extra bits ([`crate::frame::Part::wextra`]): [`crate::frame::SAVE`] in a run apart.
    const WEXTRA: Field = Field::new(90);
    /// Frame slot: the cycles an uncached fetch of one to four words waits ([`crate::frame::Part::fetch_cycles`]).
    const FETCH_CYCLES: Field = Field::new(91);
    /// AR0H, the high part of XAR0 (revision 2).
    const ARH0: Field = Field::new(92);
    /// AR1H, the high part of XAR1 (revision 2).
    const ARH1: Field = Field::new(93);
    /// AR2H, the high part of XAR2 (revision 2).
    const ARH2: Field = Field::new(94);
    /// AR3H, the high part of XAR3 (revision 2).
    const ARH3: Field = Field::new(95);
    /// AR4H, the high part of XAR4 (revision 2).
    const ARH4: Field = Field::new(96);
    /// AR5H, the high part of XAR5 (revision 2).
    const ARH5: Field = Field::new(97);
    /// AR6H, the high part of XAR6 (revision 2).
    const ARH6: Field = Field::new(98);
    /// AR7H, the high part of XAR7 (revision 2).
    const ARH7: Field = Field::new(99);
}

impl C55xFields for Field {
    fn from_index(i: usize) -> Option<Field> {
        if i < COUNT { Some(Field::new(i as u8)) } else { None }
    }

    fn name(self) -> &'static str {
        FIELDS[self.index()].name
    }

    fn width(self) -> W {
        FIELDS[self.index()].w
    }

    fn in_frame(self) -> bool {
        FIELDS[self.index()].frame
    }

    fn writable(self) -> bool {
        FIELDS[self.index()].writable
    }
}

/// The stack configuration a stored value names (a block never stores one: [`Field::writable`]).
const fn stack_mode(v: i64) -> StackMode {
    match v {
        0 => StackMode::DualFast,
        1 => StackMode::DualSlow,
        _ => StackMode::Single32,
    }
}

/// How many fields.
pub const COUNT: usize = 100;

/// The P unit's hidden state in the register file.
const FLOW: usize = offset_of!(Regs, flow);

/// **The table** ([`ngfxe_xlat::guest::Guest::FIELDS`]), by index (in [`C55xFields`]' order, which must not change: a
/// field's index crosses the maker's wire and lies in a profile): each field's name, width, place and byte offset in
/// its base, the register file [`Regs`] or the [`Frame`], as this build lays them out.
pub const FIELDS: [FieldInfo; COUNT] = [
    FieldInfo::reg("AC0", offset_of!(Regs, ac), W::B64),
    FieldInfo::reg("AC1", offset_of!(Regs, ac) + 8, W::B64),
    FieldInfo::reg("AC2", offset_of!(Regs, ac) + 16, W::B64),
    FieldInfo::reg("AC3", offset_of!(Regs, ac) + 24, W::B64),
    FieldInfo::reg("T0", offset_of!(Regs, t), W::B16),
    FieldInfo::reg("T1", offset_of!(Regs, t) + 2, W::B16),
    FieldInfo::reg("T2", offset_of!(Regs, t) + 4, W::B16),
    FieldInfo::reg("T3", offset_of!(Regs, t) + 6, W::B16),
    FieldInfo::reg("AR0", offset_of!(Regs, ar), W::B16),
    FieldInfo::reg("AR1", offset_of!(Regs, ar) + 2, W::B16),
    FieldInfo::reg("AR2", offset_of!(Regs, ar) + 4, W::B16),
    FieldInfo::reg("AR3", offset_of!(Regs, ar) + 6, W::B16),
    FieldInfo::reg("AR4", offset_of!(Regs, ar) + 8, W::B16),
    FieldInfo::reg("AR5", offset_of!(Regs, ar) + 10, W::B16),
    FieldInfo::reg("AR6", offset_of!(Regs, ar) + 12, W::B16),
    FieldInfo::reg("AR7", offset_of!(Regs, ar) + 14, W::B16),
    FieldInfo::reg("CDP", offset_of!(Regs, cdp), W::B16),
    FieldInfo::reg("DP", offset_of!(Regs, dp), W::B16),
    FieldInfo::reg("DPH", offset_of!(Regs, dph), W::B8),
    FieldInfo::reg("MDP05", offset_of!(Regs, mdp05), W::B8),
    FieldInfo::reg("MDP67", offset_of!(Regs, mdp67), W::B8),
    FieldInfo::reg("PDP", offset_of!(Regs, pdp), W::B16),
    FieldInfo::reg("SP", offset_of!(Regs, sp), W::B16),
    FieldInfo::reg("SSP", offset_of!(Regs, ssp), W::B16),
    FieldInfo::reg("SPH", offset_of!(Regs, sph), W::B8),
    FieldInfo::reg("BK03", offset_of!(Regs, bk), W::B16),
    FieldInfo::reg("BK47", offset_of!(Regs, bk) + 2, W::B16),
    FieldInfo::reg("BKC", offset_of!(Regs, bk) + 4, W::B16),
    FieldInfo::reg("BSA01", offset_of!(Regs, bsa), W::B16),
    FieldInfo::reg("BSA23", offset_of!(Regs, bsa) + 2, W::B16),
    FieldInfo::reg("BSA45", offset_of!(Regs, bsa) + 4, W::B16),
    FieldInfo::reg("BSA67", offset_of!(Regs, bsa) + 6, W::B16),
    FieldInfo::reg("BSAC", offset_of!(Regs, bsa) + 8, W::B16),
    FieldInfo::reg("TRN0", offset_of!(Regs, trn), W::B16),
    FieldInfo::reg("TRN1", offset_of!(Regs, trn) + 2, W::B16),
    FieldInfo::reg("BRC0", offset_of!(Regs, brc), W::B16),
    FieldInfo::reg("BRC1", offset_of!(Regs, brc) + 2, W::B16),
    FieldInfo::reg("BRS1", offset_of!(Regs, brs1), W::B16),
    FieldInfo::reg("RSA0", offset_of!(Regs, rsa), W::B32),
    FieldInfo::reg("RSA1", offset_of!(Regs, rsa) + 4, W::B32),
    FieldInfo::reg("REA0", offset_of!(Regs, rea), W::B32),
    FieldInfo::reg("REA1", offset_of!(Regs, rea) + 4, W::B32),
    FieldInfo::reg("CSR", offset_of!(Regs, csr), W::B16),
    FieldInfo::reg("RPTC", offset_of!(Regs, rptc), W::B16),
    FieldInfo::reg("IER0", offset_of!(Regs, ier), W::B16),
    FieldInfo::reg("IER1", offset_of!(Regs, ier) + 2, W::B16),
    FieldInfo::reg("IFR0", offset_of!(Regs, ifr), W::B16),
    FieldInfo::reg("IFR1", offset_of!(Regs, ifr) + 2, W::B16),
    FieldInfo::reg("ST0_55", offset_of!(Regs, st), W::B16),
    FieldInfo::reg("ST1_55", offset_of!(Regs, st) + 2, W::B16),
    FieldInfo::reg("ST2_55", offset_of!(Regs, st) + 4, W::B16),
    FieldInfo::reg("ST3_55", offset_of!(Regs, st) + 6, W::B16),
    FieldInfo::reg("PC", offset_of!(Regs, pc), W::B32),
    FieldInfo::reg("loop context", offset_of!(Regs, loop_ctx), W::B8),
    FieldInfo::reg("SP written", offset_of!(Regs, sp_init), W::B1),
    FieldInfo::reg("SSP written", offset_of!(Regs, ssp_init), W::B1),
    FieldInfo::reg("idle", offset_of!(Regs, idle), W::B1),
    FieldInfo::reg("INTM window", offset_of!(Regs, intm_window), W::B8),
    FieldInfo::reg("NMI pending", offset_of!(Regs, nmi_pending), W::B1),
    FieldInfo::reg("XCC verdict", FLOW + offset_of!(FlowState, xcc), W::B8),
    FieldInfo::reg("repeat set up", FLOW + offset_of!(FlowState, rpt_new), W::B1),
    FieldInfo::reg("BRC0 seen", FLOW + offset_of!(FlowState, brc_seen), W::B16),
    FieldInfo::reg("BRC1 seen", FLOW + offset_of!(FlowState, brc_seen) + 2, W::B16),
    FieldInfo::reg("BRC0 age", FLOW + offset_of!(FlowState, brc_age), W::B8),
    FieldInfo::reg("BRC1 age", FLOW + offset_of!(FlowState, brc_age) + 1, W::B8),
    FieldInfo::reg("MPNMC seen", FLOW + offset_of!(FlowState, mpnmc_seen), W::B1),
    FieldInfo::reg("MPNMC age", FLOW + offset_of!(FlowState, mpnmc_age), W::B8),
    FieldInfo::reg("queue start", FLOW + offset_of!(FlowState, ibq), W::B32),
    FieldInfo::reg("queue end", FLOW + offset_of!(FlowState, ibq) + 4, W::B32),
    FieldInfo::reg("stack configuration", offset_of!(Regs, stack), W::B8).read_only(),
    FieldInfo::reg("CDPH", offset_of!(Regs, cdph), W::B8),
    FieldInfo::reg("DBIER0", offset_of!(Regs, dbier), W::B16),
    FieldInfo::reg("DBIER1", offset_of!(Regs, dbier) + 2, W::B16),
    FieldInfo::reg("IVPD", offset_of!(Regs, ivpd), W::B16),
    FieldInfo::reg("IVPH", offset_of!(Regs, ivph), W::B16),
    FieldInfo::reg("XPC", offset_of!(Regs, xpc), W::B16),
    FieldInfo::reg("MMR 0x5C", offset_of!(Regs, mmr5c), W::B16),
    FieldInfo::slot("frame budget", offset_of!(Frame, head.budget)),
    FieldInfo::slot("frame steps", HEAD + Head::counter_offset(STEPS)),
    FieldInfo::slot("frame instr", HEAD + Head::counter_offset(INSTR)),
    FieldInfo::slot("frame cycles", HEAD + Head::counter_offset(CYCLES)),
    FieldInfo::slot("frame reads", HEAD + Head::counter_offset(READS)),
    FieldInfo::slot("frame writes", HEAD + Head::counter_offset(WRITES)),
    FieldInfo::slot("frame hits", HEAD + Head::counter_offset(HITS)),
    FieldInfo::slot("frame BRC0 age base", offset_of!(Frame, head.ages)),
    FieldInfo::slot("frame BRC1 age base", offset_of!(Frame, head.ages) + 8),
    FieldInfo::slot("frame MPNMC age base", offset_of!(Frame, head.ages) + 16),
    FieldInfo::reg("DBSTAT", offset_of!(Regs, dbstat), W::B16),
    FieldInfo::reg("RETA", offset_of!(Regs, reta), W::B32),
    FieldInfo::reg("CFCT", offset_of!(Regs, cfct), W::B8),
    FieldInfo::slot("frame write extra", offset_of!(Frame, guest.wextra)).read_only(),
    FieldInfo::slot("frame fetch cycles", offset_of!(Frame, guest.fetch_cycles)).read_only(),
    FieldInfo::reg("AR0H", offset_of!(Regs, arh), W::B8),
    FieldInfo::reg("AR1H", offset_of!(Regs, arh) + 1, W::B8),
    FieldInfo::reg("AR2H", offset_of!(Regs, arh) + 2, W::B8),
    FieldInfo::reg("AR3H", offset_of!(Regs, arh) + 3, W::B8),
    FieldInfo::reg("AR4H", offset_of!(Regs, arh) + 4, W::B8),
    FieldInfo::reg("AR5H", offset_of!(Regs, arh) + 5, W::B8),
    FieldInfo::reg("AR6H", offset_of!(Regs, arh) + 6, W::B8),
    FieldInfo::reg("AR7H", offset_of!(Regs, arh) + 7, W::B8),
];

/// [`FIELDS`] for a frame whose write extra ([`C55xFields::WEXTRA`], [`crate::frame::Part::wextra`]) lies at `wextra`:
/// past the attribute table, which each geometry sizes, so the 64 K preset's place is not the 80 K one's; the fetch's
/// waits ([`C55xFields::FETCH_CYCLES`]) lie as far past it in every geometry. Every other field lies where it does in
/// every geometry. The guest's table ([`crate::C55x`]).
#[must_use]
pub const fn fields(wextra: usize) -> [FieldInfo; COUNT] {
    let mut t = FIELDS;
    t[<Field as C55xFields>::WEXTRA.index()] = FieldInfo::slot("frame write extra", wextra).read_only();
    let cycles = wextra + (offset_of!(Frame, guest.fetch_cycles) - offset_of!(Frame, guest.wextra));
    t[<Field as C55xFields>::FETCH_CYCLES.index()] = FieldInfo::slot("frame fetch cycles", cycles).read_only();
    t
}

/// Field `f` of the register file `r` and the frame `fr`, zero-extended; 0 for the frame's write extra, whose place is
/// the geometry's (the guest's getter reads it, `crate::C55x`).
#[must_use]
#[inline]
pub fn get<X>(r: &Regs, fr: &ngfxe_xlat::frame::Frame<X>, f: Field) -> i64 {
    match f.index() {
        0 => r.ac[0] as i64,
        1 => r.ac[1] as i64,
        2 => r.ac[2] as i64,
        3 => r.ac[3] as i64,
        4 => i64::from(r.t[0]),
        5 => i64::from(r.t[1]),
        6 => i64::from(r.t[2]),
        7 => i64::from(r.t[3]),
        8 => i64::from(r.ar[0]),
        9 => i64::from(r.ar[1]),
        10 => i64::from(r.ar[2]),
        11 => i64::from(r.ar[3]),
        12 => i64::from(r.ar[4]),
        13 => i64::from(r.ar[5]),
        14 => i64::from(r.ar[6]),
        15 => i64::from(r.ar[7]),
        16 => i64::from(r.cdp),
        17 => i64::from(r.dp),
        18 => i64::from(r.dph),
        19 => i64::from(r.mdp05),
        20 => i64::from(r.mdp67),
        21 => i64::from(r.pdp),
        22 => i64::from(r.sp),
        23 => i64::from(r.ssp),
        24 => i64::from(r.sph),
        25 => i64::from(r.bk[0]),
        26 => i64::from(r.bk[1]),
        27 => i64::from(r.bk[2]),
        28 => i64::from(r.bsa[0]),
        29 => i64::from(r.bsa[1]),
        30 => i64::from(r.bsa[2]),
        31 => i64::from(r.bsa[3]),
        32 => i64::from(r.bsa[4]),
        33 => i64::from(r.trn[0]),
        34 => i64::from(r.trn[1]),
        35 => i64::from(r.brc[0]),
        36 => i64::from(r.brc[1]),
        37 => i64::from(r.brs1),
        38 => i64::from(r.rsa[0]),
        39 => i64::from(r.rsa[1]),
        40 => i64::from(r.rea[0]),
        41 => i64::from(r.rea[1]),
        42 => i64::from(r.csr),
        43 => i64::from(r.rptc),
        44 => i64::from(r.ier[0]),
        45 => i64::from(r.ier[1]),
        46 => i64::from(r.ifr[0]),
        47 => i64::from(r.ifr[1]),
        48 => i64::from(r.st[0]),
        49 => i64::from(r.st[1]),
        50 => i64::from(r.st[2]),
        51 => i64::from(r.st[3]),
        52 => i64::from(r.pc),
        53 => i64::from(r.loop_ctx),
        54 => i64::from(r.sp_init),
        55 => i64::from(r.ssp_init),
        56 => i64::from(r.idle),
        57 => i64::from(r.intm_window),
        58 => i64::from(r.nmi_pending),
        59 => i64::from(r.flow.xcc),
        60 => i64::from(r.flow.rpt_new),
        61 => i64::from(r.flow.brc_seen[0]),
        62 => i64::from(r.flow.brc_seen[1]),
        63 => i64::from(r.flow.brc_age[0]),
        64 => i64::from(r.flow.brc_age[1]),
        65 => i64::from(r.flow.mpnmc_seen),
        66 => i64::from(r.flow.mpnmc_age),
        67 => i64::from(r.flow.ibq[0]),
        68 => i64::from(r.flow.ibq[1]),
        69 => r.stack as i64,
        70 => i64::from(r.cdph),
        71 => i64::from(r.dbier[0]),
        72 => i64::from(r.dbier[1]),
        73 => i64::from(r.ivpd),
        74 => i64::from(r.ivph),
        75 => i64::from(r.xpc),
        76 => i64::from(r.mmr5c),
        i @ 77..=83 => fr.head.slot(i - 77) as i64,
        84 => fr.head.ages[0],
        85 => fr.head.ages[1],
        86 => fr.head.ages[2],
        87 => i64::from(r.dbstat),
        88 => i64::from(r.reta),
        89 => i64::from(r.cfct),
        i @ 92..=99 => i64::from(r.arh[i - 92]),
        _ => 0,
    }
}

/// Field `f` of `r` and `fr` takes the low bits of `v` (its width's; a flag's 0 or 1).
#[inline]
pub fn set<X>(r: &mut Regs, fr: &mut ngfxe_xlat::frame::Frame<X>, f: Field, v: i64) {
    match f.index() {
        0 => r.ac[0] = v as u64,
        1 => r.ac[1] = v as u64,
        2 => r.ac[2] = v as u64,
        3 => r.ac[3] = v as u64,
        4 => r.t[0] = v as u16,
        5 => r.t[1] = v as u16,
        6 => r.t[2] = v as u16,
        7 => r.t[3] = v as u16,
        8 => r.ar[0] = v as u16,
        9 => r.ar[1] = v as u16,
        10 => r.ar[2] = v as u16,
        11 => r.ar[3] = v as u16,
        12 => r.ar[4] = v as u16,
        13 => r.ar[5] = v as u16,
        14 => r.ar[6] = v as u16,
        15 => r.ar[7] = v as u16,
        16 => r.cdp = v as u16,
        17 => r.dp = v as u16,
        18 => r.dph = v as u8,
        19 => r.mdp05 = v as u8,
        20 => r.mdp67 = v as u8,
        21 => r.pdp = v as u16,
        22 => r.sp = v as u16,
        23 => r.ssp = v as u16,
        24 => r.sph = v as u8,
        25 => r.bk[0] = v as u16,
        26 => r.bk[1] = v as u16,
        27 => r.bk[2] = v as u16,
        28 => r.bsa[0] = v as u16,
        29 => r.bsa[1] = v as u16,
        30 => r.bsa[2] = v as u16,
        31 => r.bsa[3] = v as u16,
        32 => r.bsa[4] = v as u16,
        33 => r.trn[0] = v as u16,
        34 => r.trn[1] = v as u16,
        35 => r.brc[0] = v as u16,
        36 => r.brc[1] = v as u16,
        37 => r.brs1 = v as u16,
        38 => r.rsa[0] = v as u32,
        39 => r.rsa[1] = v as u32,
        40 => r.rea[0] = v as u32,
        41 => r.rea[1] = v as u32,
        42 => r.csr = v as u16,
        43 => r.rptc = v as u16,
        44 => r.ier[0] = v as u16,
        45 => r.ier[1] = v as u16,
        46 => r.ifr[0] = v as u16,
        47 => r.ifr[1] = v as u16,
        48 => r.st[0] = v as u16,
        49 => r.st[1] = v as u16,
        50 => r.st[2] = v as u16,
        51 => r.st[3] = v as u16,
        52 => r.pc = v as u32,
        53 => r.loop_ctx = v as u8,
        54 => r.sp_init = v != 0,
        55 => r.ssp_init = v != 0,
        56 => r.idle = v != 0,
        57 => r.intm_window = v as u8,
        58 => r.nmi_pending = v != 0,
        59 => r.flow.xcc = v as u8,
        60 => r.flow.rpt_new = v != 0,
        61 => r.flow.brc_seen[0] = v as u16,
        62 => r.flow.brc_seen[1] = v as u16,
        63 => r.flow.brc_age[0] = v as u8,
        64 => r.flow.brc_age[1] = v as u8,
        65 => r.flow.mpnmc_seen = v != 0,
        66 => r.flow.mpnmc_age = v as u8,
        67 => r.flow.ibq[0] = v as u32,
        68 => r.flow.ibq[1] = v as u32,
        69 => r.stack = stack_mode(v),
        70 => r.cdph = v as u8,
        71 => r.dbier[0] = v as u16,
        72 => r.dbier[1] = v as u16,
        73 => r.ivpd = v as u16,
        74 => r.ivph = v as u16,
        75 => r.xpc = v as u16,
        76 => r.mmr5c = v as u16,
        i @ 77..=83 => *fr.head.slot_mut(i - 77) = v as u64,
        84 => fr.head.ages[0] = v,
        85 => fr.head.ages[1] = v,
        86 => fr.head.ages[2] = v,
        87 => r.dbstat = v as u16,
        88 => r.reta = v as u32,
        89 => r.cfct = v as u8,
        i @ 92..=99 => r.arh[i - 92] = v as u8,
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use ngfxe_cpu_c55x::regs::Regs;

    use super::{C55xFields, COUNT, FIELDS, Field, get, set};
    use crate::frame::Frame;

    /// Each field's store and load round-trip through the register file and the frame, touch only its own bytes, and
    /// sit at their offset: a value stored is read back masked to the width, and no other field changed.
    #[test]
    fn every_field_round_trips_alone() {
        for i in 0..COUNT {
            let f = Field::from_index(i).unwrap();
            if !f.writable() {
                continue;
            }
            let mut r = Regs::zero();
            let mut fr = Frame::<crate::frame::Ram64K>::new();
            let v: i64 = if f.width().bits() == 1 {
                1
            } else {
                0x5A5A_5A5A_5A5A_5A5A
            };
            set(&mut r, &mut fr, f, v);
            let mask = if f.width().bits() >= 64 {
                -1
            } else {
                (1i64 << f.width().bits()) - 1
            };
            assert_eq!(get(&r, &fr, f), v & mask, "{}", f.name());
            for j in 0..COUNT {
                let g = Field::from_index(j).unwrap();
                if g != f && g.writable() {
                    assert_eq!(
                        get(&r, &fr, g),
                        get(&Regs::zero(), &Frame::<crate::frame::Ram64K>::new(), g),
                        "{} touched {}",
                        f.name(),
                        g.name()
                    );
                }
            }
        }
        // offsets: distinct within their base, and inside it
        for (i, a) in FIELDS.iter().enumerate() {
            let size = if a.frame { size_of::<Frame>() } else { size_of::<Regs>() };
            assert!(a.offset + a.w.bytes() as usize <= size, "{}", a.name);
            for b in &FIELDS[..i] {
                if a.frame == b.frame {
                    assert_ne!(a.offset, b.offset, "{} and {}", a.name, b.name);
                }
            }
        }
    }

    /// **The table's places are `get`'s and `set`'s**: a store of each field at its offset and width in the table (as
    /// the desktop executor makes it) leaves the register file and the frame as `set` does, and a load reads what `get`
    /// reads, so the table's rows and the two functions' arms cannot diverge.
    #[test]
    fn the_table_places_each_field_where_get_and_set_reach_it() {
        use alloc::vec;

        use ngfxe_xlat::exec::{Ctx, Executor};
        use ngfxe_xlat::guest::Guest as _;
        use ngfxe_xlat::ir::{Func, Inst, Val};
        use ngfxe_xlat_native::{Native, NativeOptions};

        use crate::{C55x, NoPorts};

        let mut exec = Native::<C55x>::new(NativeOptions::default()).expect("the desktop executor");
        let mut run = |body: vec::Vec<Inst>, r: &mut Regs, fr: &mut Frame| {
            let f = Func {
                nvars: 1,
                body,
                ..Func::default()
            };
            let code = exec.compile(&f);
            let mut mem = vec![0u8; <C55x>::MEM.bytes()];
            let mut ports = NoPorts;
            let mut ctx = Ctx::<C55x> {
                regs: r,
                mem: &mut mem,
                frame: fr,
                ports: &mut ports,
                writes: None,
                lookup: None,
            };
            assert_eq!(exec.run(&code, &mut ctx), 0, "the block's exit");
        };
        let v: i64 = 0x5A5A_5A5A_5A5A_5A5A;
        for i in 0..COUNT {
            let f = Field::from_index(i).unwrap();
            // the store: as `set`'s, every other byte of both bases as it was
            if f.writable() {
                let (mut ra, mut fa) = (Regs::zero(), Frame::<crate::frame::Ram64K>::new());
                set(&mut ra, &mut fa, f, v);
                let (mut rb, mut fb) = (Regs::zero(), Frame::<crate::frame::Ram64K>::new());
                run(vec![Inst::Store(f, Val::C(v)), Inst::Exit(0)], &mut rb, &mut fb);
                assert_eq!(ra, rb, "{}: the register file", f.name());
                assert_eq!(fa.head, fb.head, "{}: the frame's head", f.name());
            }
            // the load: what `get` reads, copied to a 64-bit field of the other base
            let carrier = if f.in_frame() { Field::AC0 } else { Field::BUDGET };
            let (mut r, mut fr) = (Regs::zero(), Frame::<crate::frame::Ram64K>::new());
            set(&mut r, &mut fr, f, v);
            let want = get(&r, &fr, f);
            run(
                vec![Inst::Load(0, f), Inst::Store(carrier, Val::V(0)), Inst::Exit(0)],
                &mut r,
                &mut fr,
            );
            assert_eq!(get(&r, &fr, carrier), want, "{}: its load", f.name());
        }
    }
}
