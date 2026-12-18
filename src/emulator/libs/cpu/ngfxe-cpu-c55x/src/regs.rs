// SPDX-License-Identifier: MPL-2.0

//! The register file: every architectural register of SPRU371F chapter 2 (Table 2-1) \[C:doc\], the page registers of
//! both page models, the Lead3's declared MMR latches, and the hidden state the pipeline keeps between instructions.
//! Plain data, `Copy`, no `usize`, no float; the `lead3` section ([`crate::state`]) saves it.
//!
//! Widths are SPRU371F Table 2-1's \[C:doc\]: the accumulators 40 bits (the low 40 bits of a `u64`), the page
//! registers 7 bits, PDP 9, the block-repeat addresses, PC and RETA 24, CFCT 8. Unused bits stay 0: the write paths
//! and [`Regs::mask`] mask.
//!
//! `ST0_55`'s DP field (bits 8–0) is a view of `DP(15–7)`, not storage (SPRU371F §2.10.1.3) \[C:doc\]: [`Regs::st`]
//! holds bits 15–9; [`Regs::st0`] and [`Regs::set_st0`] compose and split. Whether the Lead3 keeps the view is \[U\]
//! (revision 2's position).

use crate::config::StatusLayout;

pub mod loop_ctx;

/// The accumulators' 40 bits.
pub const AC_MASK: u64 = 0xFF_FFFF_FFFF;
/// A page register's 7 bits (DPH/MDP, MDP05, MDP67, SPH, CDPH, ARnH).
pub const PAGE_MASK: u8 = 0x7F;
/// PDP's 9 bits.
pub const PDP_MASK: u16 = 0x01FF;
/// `ST0_55`'s DP field: bits 8–0, `DP(15–7)` (SPRU371F §2.10.1.3) \[C:doc\].
pub const DP_FIELD: u16 = 0x01FF;
/// A program address's 24 bits (PC, RETA, RSAx, REAx).
pub const PROG_MASK: u32 = 0x00FF_FFFF;
/// A data address's 23 bits.
pub const DATA_MASK: u32 = 0x007F_FFFF;
/// `IER0`/`IFR0`/`DBIER0`: bits 15–2 (vectors 2–15; bits 1–0 reserved, read 0) \[C:doc, SPRU371F Figures 2-12 to
/// 2-14\].
pub const IR0_MASK: u16 = 0xFFFC;
/// `IER1`/`IFR1`/`DBIER1`: bits 10–0 (vectors 16–23, BERRINT, DLOGINT, RTOSINT) \[C:doc\].
pub const IR1_MASK: u16 = 0x07FF;

/// What a change of INTM does to [`Regs::intm_window`]: every value in flight flipped, six boundaries' worth (the
/// changing bundle's own shifted out by its `after`).
pub const INTM_FLIP: u8 = 0x3F;

/// INTM as a pre-2.2 core's acceptance reads it at the next boundary: as the bundle five packets back left it
/// (SPRU371F §2.10.2.8 \[C:doc\]; [`Regs::intm_window`]).
#[must_use]
pub const fn intm_seen(intm: bool, line: u8) -> bool {
    intm ^ (line & 1 != 0)
}

/// Whether revision 2.2's acceptance masks at the next boundary: INTM set, or any value in flight set. A set is
/// protected ("no interrupt is taken after the INTM set instruction", SPRU371F §2.10.2.8 \[C:doc\]); a clear is not yet
/// done, as before revision 2.2 \[D: the text names the set alone; the clear's cause, the execute phase, stands\].
#[must_use]
pub const fn intm_protected(intm: bool, line: u8) -> bool {
    intm || line != 0
}

/// The stack configuration, chosen by bits 29–28 of the reset vector (SPRU371F §4.2, Table 4-2) \[C:doc\].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
#[repr(u8)]
pub enum StackMode {
    /// `00`: the data and system stacks independent; calls and interrupts keep the return address and the loop
    /// context in RETA and CFCT (the fast return).
    DualFast = 0,
    /// `01`: independent stacks; the return address and loop context on the stacks (the slow return).
    DualSlow = 1,
    /// `10`: one 32-bit stack (every operation that moves SP moves SSP by the same amount), with the slow return. Every
    /// Lead3 vector record (`0x6A`) carries `10` \[C\]; the Lead3 reads it as dual stacks ([`StackMode::of_vector`]).
    #[default]
    Single32 = 2,
}

impl StackMode {
    /// The mode that bits 29–28 of a reset vector select, or `None` for the illegal `11`.
    #[must_use]
    pub const fn from_vector_bits(bits: u8) -> Option<StackMode> {
        match bits & 3 {
            0 => Some(StackMode::DualFast),
            1 => Some(StackMode::DualSlow),
            2 => Some(StackMode::Single32),
            _ => None,
        }
    }

    /// The mode bits 29–28 of a reset vector select on a core of page model `page`: revision 2's reading, except `10`
    /// on the Lead3 (the MDP page model), the patent's stack (`L3-STACK`). There SP and SSP are independent; context
    /// switches (calls, returns, an interrupt's context, `RETI`) move both, every other write of SP (pushes, pops)
    /// moves SP alone: revision 2's dual 16-bit stack, [`StackMode::DualSlow`] \[D; R: US 6,658,578 §4.15\]. Read as
    /// the 32-bit stack, the firmware's 75-word system stack above its data stack overflows into the data stack under
    /// an interrupt's pushes, and family A's L1 returns into the middle of code. The slow return is the UPP8M's reading
    /// \[S\]: the patent describes both kinds and no code that die's builds reach tells them apart. `00` and `01` keep
    /// revision 2's reading \[S\]: no build sets them.
    #[must_use]
    pub const fn of_vector(bits: u8, page: crate::config::PageModel) -> Option<StackMode> {
        match (StackMode::from_vector_bits(bits), page) {
            (Some(StackMode::Single32), crate::config::PageModel::Lead3Mdp) => Some(StackMode::DualSlow),
            (m, _) => m,
        }
    }

    /// [`StackMode::of_vector`] on a die whose return for the Lead3's `10` is `ret`, as the bus's host states it
    /// ([`crate::C55xBus::vector_return`]). [`crate::VectorReturn::Fast`] reads that `10` as [`StackMode::DualFast`],
    /// TIKU's \[C:fw, C:run: 05.50's C-DSP calls its RAM test, which ends by zeroing its page 0 from word `0x60` (its
    /// own stacks among them) and returns: through RETA it goes on, while a return popped from the zeroed stacks lands
    /// at 0; its A-DSP's task switch saves RETA among a task's context, loads it from the next task's, and returns\],
    /// and the UPP2M's \[C:fw, C:run: its reset handler copies 16 K words over both stacks from inside a call\].
    #[must_use]
    #[inline(always)]
    pub const fn of_vector_on(
        bits: u8,
        page: crate::config::PageModel,
        ret: crate::facts::VectorReturn,
    ) -> Option<StackMode> {
        match ret {
            crate::facts::VectorReturn::Slow => StackMode::of_vector(bits, page),
            crate::facts::VectorReturn::Fast => match (StackMode::from_vector_bits(bits), page) {
                (Some(StackMode::Single32), crate::config::PageModel::Lead3Mdp) => Some(StackMode::DualFast),
                _ => StackMode::of_vector(bits, page),
            },
        }
    }

    /// Whether calls and interrupts keep the return address in RETA/CFCT.
    #[must_use]
    pub const fn fast_return(self) -> bool {
        matches!(self, StackMode::DualFast)
    }
}

/// The program-flow unit's bookkeeping between bundles ([`crate::unit::p`]) for repeats, conditional execution and the
/// tripwires. Hidden; saved with the registers. A *transient* field is set and cleared within one step.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct FlowState {
    /// The running bundle set up a single repeat: the next bundle is its first iteration. Transient.
    pub rpt_new: bool,
    /// What a standalone `XCC`/`XCCPART` decided for the next bundle: 0 nothing pending, 1 it runs, 2 it is skipped,
    /// 3 only its address phase runs.
    pub xcc: u8,
    /// The block-repeat levels whose last bundle is running (bit 0 level 0, bit 1 level 1); a level still active after
    /// it goes back to its start. With C54CM = 1, bit 0 the loop's last bundle, bit 1 its decision to go back.
    /// Transient.
    pub loop_back: u8,
    /// The category of the branch the running bundle took (SPRU371F Table 2-14: 1–3; 0 none). Transient.
    pub branch_cat: u8,
    /// A `BSET`/`BCLR k4, ST3_55` ran in the running bundle. Transient.
    pub st3_bit: bool,
    /// BRC0 and BRC1 as the last bundle left them.
    pub brc_seen: [u16; 2],
    /// Instructions since BRC0 and BRC1 last changed (saturating).
    pub brc_age: [u8; 2],
    /// MPNMC as the last bundle left it.
    pub mpnmc_seen: bool,
    /// Instructions since MPNMC last changed (saturating).
    pub mpnmc_age: u8,
    /// That change was a write to `ST3_55`'s MMR (else a bit instruction).
    pub mpnmc_mmr: bool,
    /// The program bytes `[lo, hi)` a running local loop holds in the instruction buffer queue (a data write there
    /// trips [`crate::Trip::FetchedWindowWrite`]); empty when none runs.
    pub ibq: [u32; 2],
}

impl FlowState {
    /// Nothing pending, nothing seen.
    pub const ZERO: FlowState = FlowState {
        rpt_new: false,
        xcc: 0,
        loop_back: 0,
        branch_cat: 0,
        st3_bit: false,
        brc_seen: [0; 2],
        brc_age: [u8::MAX; 2],
        mpnmc_seen: false,
        mpnmc_age: u8::MAX,
        mpnmc_mmr: false,
        ibq: [0; 2],
    };

    /// Whether a loaded value is one the unit can produce.
    #[must_use]
    pub const fn valid(&self) -> bool {
        self.xcc <= 3 && self.loop_back <= 3 && self.branch_cat <= 3 && self.ibq[0] <= self.ibq[1]
    }

    /// Ages [`FlowState::brc_age`] and [`FlowState::mpnmc_age`] by `n` instructions that leave BRC0, BRC1 and MPNMC as
    /// they were, saturating.
    #[inline(always)]
    pub(crate) const fn age(&mut self, n: u8) {
        self.brc_age = [self.brc_age[0].saturating_add(n), self.brc_age[1].saturating_add(n)];
        self.mpnmc_age = self.mpnmc_age.saturating_add(n);
    }
}

/// A generic register of the `FSSS`/`FDDD` fields (SPRU374G Table 6-2, p. 6-18) \[C:doc\]: codes 0–3 are AC0–AC3,
/// 4–7 T0–T3, 8–15 AR0–AR7.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Reg {
    /// An accumulator, 0–3.
    Ac(u8),
    /// A temporary register, 0–3.
    T(u8),
    /// An auxiliary register, 0–7.
    Ar(u8),
}

impl Reg {
    /// The register a four-bit field names.
    #[must_use]
    pub const fn of(code: u32) -> Reg {
        let c = (code & 0xF) as u8;
        match c {
            0..=3 => Reg::Ac(c),
            4..=7 => Reg::T(c - 4),
            _ => Reg::Ar(c - 8),
        }
    }

    /// Whether it is an accumulator.
    #[must_use]
    pub const fn is_acc(self) -> bool {
        matches!(self, Reg::Ac(_))
    }
}

/// The register file and the hidden pipeline state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Regs {
    /// AC0–AC3, 40 bits each (guard:high:low).
    pub ac: [u64; 4],
    /// T0–T3.
    pub t: [u16; 4],
    /// AR0–AR7.
    pub ar: [u16; 8],
    /// AR0H–AR7H: the 7-bit high parts of XAR0–XAR7 (the revision-2 page model only).
    pub arh: [u8; 8],
    /// CDP.
    pub cdp: u16,
    /// CDPH (the revision-2 page model; MMR `0x4F`).
    pub cdph: u8,
    /// DP.
    pub dp: u16,
    /// DPH, MMR `0x2B`: revision 2's high part of XDP, the Lead3's `MDP`.
    pub dph: u8,
    /// MDP05, MMR `0x2C` (the Lead3's page for AR0–AR5).
    pub mdp05: u8,
    /// MDP67, MMR `0x2D` (the Lead3's page for AR6–AR7).
    pub mdp67: u8,
    /// PDP, 9 bits.
    pub pdp: u16,
    /// SP.
    pub sp: u16,
    /// SSP.
    pub ssp: u16,
    /// SPH, the stacks' page (MMR `0x4E`).
    pub sph: u8,
    /// BK03, BK47, BKC.
    pub bk: [u16; 3],
    /// BSA01, BSA23, BSA45, BSA67, BSAC.
    pub bsa: [u16; 5],
    /// TRN0, TRN1.
    pub trn: [u16; 2],
    /// BRC0, BRC1.
    pub brc: [u16; 2],
    /// BRS1.
    pub brs1: u16,
    /// RSA0, RSA1 (24 bits).
    pub rsa: [u32; 2],
    /// REA0, REA1 (24 bits).
    pub rea: [u32; 2],
    /// CSR.
    pub csr: u16,
    /// RPTC.
    pub rptc: u16,
    /// IER0, IER1.
    pub ier: [u16; 2],
    /// IFR0, IFR1.
    pub ifr: [u16; 2],
    /// DBIER0, DBIER1.
    pub dbier: [u16; 2],
    /// IVPD.
    pub ivpd: u16,
    /// IVPH.
    pub ivph: u16,
    /// `ST0_55` (bits 15–9; bits 8–0 are DP's view, [`Regs::st0`]), `ST1_55`, `ST2_55`, `ST3_55`.
    pub st: [u16; 4],
    /// MMR `0x1E` (XPC, set aside for C54x code, bits 7–0) \[C:doc\]: a declared latch.
    pub xpc: u16,
    /// MMR `0x37`'s latch: revision 2's BIOS start-up register \[C:doc\], the Lead3's acknowledgement word
    /// ([`crate::mmr`]).
    pub mmr37: u16,
    /// MMR `0x5C`'s latch \[U\]; no map decodes the address ([`crate::mmr::MmrReg::Mmr5c`]).
    pub mmr5c: u16,
    /// PC, the address of the next instruction (24 bits).
    pub pc: u32,
    /// RETA (24 bits).
    pub reta: u32,
    /// CFCT.
    pub cfct: u8,
    /// DBSTAT, the debug status an interrupt saves (SPRU371F §4.4); not an MMR.
    pub dbstat: u16,
    /// The loop context of the running code, in CFCT's form ([`loop_ctx`](mod@loop_ctx)). Hidden.
    pub loop_ctx: u8,
    /// The stack configuration the last reset vector selected. Hidden.
    pub stack: StackMode,
    /// SP has been written since the hardware reset (SPRU371F §5.5.1: interrupts stay disabled until both stack
    /// pointers are written) \[C:doc\]. Hidden.
    pub sp_init: bool,
    /// SSP has been written since the hardware reset. Hidden.
    pub ssp_init: bool,
    /// The core executed `IDLE` and waits for an interrupt (the gate). Hidden.
    pub idle: bool,
    /// The INTM window: INTM's values still in the pipeline. INTM "is updated in the execute phase of the pipeline"
    /// (SPRU371F §2.10.2.8 \[C:doc\]), five packets behind the decode where an interrupt is taken \[D\]. Bit `i` (0–4)
    /// is set when the INTM the pre-2.2 acceptance reads `i + 1` boundaries ahead differs from INTM. A status write
    /// that changes INTM flips bits 0–5 ([`INTM_FLIP`]); every packet shifts the line right by one
    /// ([`crate::unit::p::after`]); an interrupt's entry, `RETI`, the software reset and a waiting `IDLE` clear it
    /// (the pipeline flushed or drained). So for five boundaries INTM reads 0 after a set (`0x1F`, `0x0F`, …) and 1
    /// after a clear; that latency keeps the light idle's `BCLR INTM; IDLE` free of the lost wakeup.
    /// [`crate::config::IntmWindow::Pre22`] takes interrupts by [`intm_seen`]; `Rev22` masks by [`intm_protected`] and
    /// reports what `Pre22` would have let in ([`crate::Trip::IntmWindow`]). Hidden.
    pub intm_window: u8,
    /// An NMI request not yet taken. Hidden.
    pub nmi_pending: bool,
    /// The interrupt inputs as the last boundary sampled them (the edge detector's memory). Hidden.
    pub lines: u64,
    /// The program-flow unit's bookkeeping between bundles. Hidden.
    pub flow: FlowState,
}

impl Regs {
    /// Every register zero (not a reset state: [`Regs::hardware_reset`]).
    #[must_use]
    pub const fn zero() -> Regs {
        Regs {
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
            pdp: 0,
            sp: 0,
            ssp: 0,
            sph: 0,
            bk: [0; 3],
            bsa: [0; 5],
            trn: [0; 2],
            brc: [0; 2],
            brs1: 0,
            rsa: [0; 2],
            rea: [0; 2],
            csr: 0,
            rptc: 0,
            ier: [0; 2],
            ifr: [0; 2],
            dbier: [0; 2],
            ivpd: 0,
            ivph: 0,
            st: [0; 4],
            xpc: 0,
            mmr37: 0,
            mmr5c: 0,
            pc: 0,
            reta: 0,
            cfct: 0,
            dbstat: 0,
            loop_ctx: 0,
            stack: StackMode::Single32,
            sp_init: false,
            ssp_init: false,
            idle: false,
            intm_window: 0,
            nmi_pending: false,
            lines: 0,
            flow: FlowState::ZERO,
        }
    }

    /// The state a DSP hardware reset leaves (SPRU371F Table 5-6) \[C:doc\]: every register 0 but IVPD = IVPH =
    /// `0xFFFF` and `layout`'s status reset values; the reset vector then sets the stack mode and PC.
    #[must_use]
    pub fn hardware_reset(layout: StatusLayout) -> Regs {
        let mut r = Regs::zero();
        r.ivpd = 0xFFFF;
        r.ivph = 0xFFFF;
        for (i, st) in r.st.iter_mut().enumerate() {
            *st = crate::status::reset_value(layout, i as u8);
        }
        r.st[0] &= 0xFE00;
        r
    }

    /// A software reset (the `RESET` instruction, [`ngfxe_emu_core::ResetKind::Software`]): IFR0, IFR1 and ST0_55 to
    /// ST2_55 take the hardware reset's values (SPRU371F §5.5.2) \[C:doc\]. `ST0_55`'s DP field is among them: its
    /// software-reset value is 0 (Table 5-6: "0–8: DP … Data page 0 is selected") and it is DP(15–7) itself
    /// (§2.10.1.3), so DP's bits 15–7 clear and its bits 6–0 stay. T2 is cleared with ASM, the only register tied to
    /// it (SPRU374G p. 5-373 and Table 5-6 of both manuals: "T2 is cleared because the ASM field of ST1_55 is
    /// cleared"; §5.5.2's prose omits it) \[C:doc\], on a layout with the field: the Lead3 has no ASM
    /// (`L3-ST1-LAYOUT`), so its T2 stays \[D\]. No other register changes. The hidden pipeline state restarts with
    /// the reset vector: no repeat, no conditional execution pending \[S\]; the tripwires' memory of BRC0/BRC1 and
    /// MPNMC stays, as those registers do.
    pub fn software_reset(&mut self, layout: StatusLayout) {
        self.ifr = [0; 2];
        for i in 0..3u8 {
            self.st[usize::from(i)] = crate::status::reset_value(layout, i);
        }
        // ST0_55's DP field is DP(15-7): its reset value 0 clears them
        self.dp &= 0x007F;
        self.st[0] &= 0xFE00;
        if crate::status::asm_field(layout).is_some() {
            self.t[2] = 0;
        }
        self.intm_window = 0;
        self.idle = false;
        self.loop_ctx = 0;
        let f = self.flow;
        self.flow = FlowState {
            brc_seen: f.brc_seen,
            brc_age: f.brc_age,
            mpnmc_seen: f.mpnmc_seen,
            mpnmc_age: f.mpnmc_age,
            mpnmc_mmr: f.mpnmc_mmr,
            ..FlowState::ZERO
        };
    }

    /// These registers with `b`'s flow ages, to compare a waiting loop's state with an earlier one but for the ages.
    #[must_use]
    pub(crate) const fn with_ages_of(mut self, b: &Regs) -> Regs {
        self.flow.brc_age = b.flow.brc_age;
        self.flow.mpnmc_age = b.flow.mpnmc_age;
        self
    }

    /// `ST0_55` with its DP field (bits 8–0 = DP(15–7)).
    #[must_use]
    pub const fn st0(&self) -> u16 {
        (self.st[0] & !DP_FIELD) | (self.dp >> 7)
    }

    /// Writes `ST0_55`: bits 15–9 to the register, bits 8–0 to DP(15–7) (SPRU371F §2.10.1.3) \[C:doc\].
    pub fn set_st0(&mut self, v: u16) {
        self.st[0] = v & !DP_FIELD;
        self.dp = (self.dp & 0x007F) | ((v & DP_FIELD) << 7);
    }

    /// Sets or clears bit `bit` of status register `reg` (0–3), `ST0_55` through its DP view (a mode's bit is never in
    /// the DP field). No layout, no pipeline rule: those are [`crate::status::set`]'s and [`crate::Exec::set_mode`]'s.
    #[inline(always)]
    pub fn put_status_bit(&mut self, reg: u8, bit: u8, v: bool) {
        if reg == 0 {
            let st0 = self.st0();
            self.set_st0(if v { st0 | 1 << bit } else { st0 & !(1 << bit) });
        } else {
            let s = &mut self.st[usize::from(reg & 3)];
            *s = if v { *s | 1 << bit } else { *s & !(1 << bit) };
        }
    }

    /// Status register `i` (0–3), `ST0_55`'s DP field included.
    #[must_use]
    pub const fn status(&self, i: u8) -> u16 {
        match i {
            0 => self.st0(),
            1 => self.st[1],
            2 => self.st[2],
            _ => self.st[3],
        }
    }

    /// Masks every narrow register to its width (after a load of the whole file).
    pub fn mask(&mut self) {
        for a in &mut self.ac {
            *a &= AC_MASK;
        }
        for h in &mut self.arh {
            *h &= PAGE_MASK;
        }
        self.cdph &= PAGE_MASK;
        self.dph &= PAGE_MASK;
        self.mdp05 &= PAGE_MASK;
        self.mdp67 &= PAGE_MASK;
        self.sph &= PAGE_MASK;
        self.pdp &= PDP_MASK;
        for x in self.rsa.iter_mut().chain(self.rea.iter_mut()) {
            *x &= PROG_MASK;
        }
        self.pc &= PROG_MASK;
        self.reta &= PROG_MASK;
        self.ier[0] &= IR0_MASK;
        self.ifr[0] &= IR0_MASK;
        self.dbier[0] &= IR0_MASK;
        self.ier[1] &= IR1_MASK;
        self.ifr[1] &= IR1_MASK;
        self.dbier[1] &= IR1_MASK;
        self.st[0] &= 0xFE00;
        self.xpc &= 0x00FF;
    }

    /// Register `id` ([`REG_NAMES`]), zero-extended; `None` past the last. The debug port and an LSD1 trace read
    /// through it.
    #[must_use]
    pub(crate) fn by_id(&self, id: usize) -> Option<u64> {
        let w = u64::from;
        Some(match id {
            0..=3 => self.ac[id],
            4..=7 => w(self.t[id - 4]),
            8..=15 => w(self.ar[id - 8]),
            16..=23 => u64::from(self.arh[id - 16]),
            24 => w(self.cdp),
            25 => u64::from(self.cdph),
            26 => w(self.dp),
            27 => u64::from(self.dph),
            28 => u64::from(self.mdp05),
            29 => u64::from(self.mdp67),
            30 => w(self.pdp),
            31 => w(self.sp),
            32 => w(self.ssp),
            33 => u64::from(self.sph),
            34..=36 => w(self.bk[id - 34]),
            37..=41 => w(self.bsa[id - 37]),
            42..=43 => w(self.trn[id - 42]),
            44..=45 => w(self.brc[id - 44]),
            46 => w(self.brs1),
            47..=48 => u64::from(self.rsa[id - 47]),
            49..=50 => u64::from(self.rea[id - 49]),
            51 => w(self.csr),
            52 => w(self.rptc),
            53..=54 => w(self.ier[id - 53]),
            55..=56 => w(self.ifr[id - 55]),
            57 => w(self.ivpd),
            58 => w(self.ivph),
            59..=62 => w(self.status((id - 59) as u8)),
            63 => u64::from(self.pc),
            64 => u64::from(self.reta),
            65 => u64::from(self.cfct),
            66..=67 => w(self.dbier[id - 66]),
            68 => w(self.dbstat),
            69 => w(self.xpc),
            70 => w(self.mmr37),
            71 => w(self.mmr5c),
            72 => u64::from(self.loop_ctx),
            73 => self.stack as u64,
            74 => u64::from(self.sp_init) | u64::from(self.ssp_init) << 1,
            75 => u64::from(self.idle),
            76 => u64::from(self.intm_window),
            77 => u64::from(self.nmi_pending),
            78 => self.lines,
            79 => u64::from(self.flow.xcc),
            _ => return None,
        })
    }
}

/// Registers in the register file by number ([`REG_NAMES`]).
pub(crate) const NREGS: usize = 80;

/// Each register's name at its id: 0–63 the debug port's registers in its order (up to PC), 64–71 the other
/// architectural ones, 72–79 the hidden state a replay compares. Frozen: the debug port's indices
/// ([`crate::processor`]) and an LSD1 trace's ids (`docs/formats/lsd1.md#the-register-file`). A test maps the pair
/// log's keys ([`crate::exec`]'s `field`) to it.
pub(crate) const REG_NAMES: [&str; NREGS] = [
    "AC0",
    "AC1",
    "AC2",
    "AC3",
    "T0",
    "T1",
    "T2",
    "T3",
    "AR0",
    "AR1",
    "AR2",
    "AR3",
    "AR4",
    "AR5",
    "AR6",
    "AR7",
    "AR0H",
    "AR1H",
    "AR2H",
    "AR3H",
    "AR4H",
    "AR5H",
    "AR6H",
    "AR7H",
    "CDP",
    "CDPH",
    "DP",
    "DPH",
    "MDP05",
    "MDP67",
    "PDP",
    "SP",
    "SSP",
    "SPH",
    "BK03",
    "BK47",
    "BKC",
    "BSA01",
    "BSA23",
    "BSA45",
    "BSA67",
    "BSAC",
    "TRN0",
    "TRN1",
    "BRC0",
    "BRC1",
    "BRS1",
    "RSA0",
    "RSA1",
    "REA0",
    "REA1",
    "CSR",
    "RPTC",
    "IER0",
    "IER1",
    "IFR0",
    "IFR1",
    "IVPD",
    "IVPH",
    "ST0_55",
    "ST1_55",
    "ST2_55",
    "ST3_55",
    "PC",
    "RETA",
    "CFCT",
    "DBIER0",
    "DBIER1",
    "DBSTAT",
    "XPC",
    "MMR37",
    "MMR5C",
    "LOOPCTX",
    "STACK",
    "STACKINIT",
    "IDLE",
    "INTMWIN",
    "NMIPEND",
    "LINES",
    "XCC",
];

/// Sign-extends a 40-bit value.
#[must_use]
pub const fn sext40(v: u64) -> i64 {
    ((v << 24) as i64) >> 24
}

#[cfg(test)]
mod tests {
    use super::{NREGS, REG_NAMES, Regs, StackMode};

    /// Every name and every register read at the id the LSD1 format page gives, each register set to a distinct value
    /// (the composite ones as they compose).
    #[test]
    fn the_register_file_is_numbered_as_lsd1_froze_it() {
        assert_eq!(
            REG_NAMES.join(" "),
            "AC0 AC1 AC2 AC3 T0 T1 T2 T3 AR0 AR1 AR2 AR3 AR4 AR5 AR6 AR7 AR0H AR1H AR2H AR3H AR4H AR5H AR6H AR7H CDP CDPH \
             DP DPH MDP05 MDP67 PDP SP SSP SPH BK03 BK47 BKC BSA01 BSA23 BSA45 BSA67 BSAC TRN0 TRN1 BRC0 BRC1 BRS1 RSA0 \
             RSA1 REA0 REA1 CSR RPTC IER0 IER1 IFR0 IFR1 IVPD IVPH ST0_55 ST1_55 ST2_55 ST3_55 PC RETA CFCT DBIER0 DBIER1 \
             DBSTAT XPC MMR37 MMR5C LOOPCTX STACK STACKINIT IDLE INTMWIN NMIPEND LINES XCC"
        );
        // each register its id + 1, but where it composes
        let v = |id: usize| id as u16 + 1;
        let mut r = Regs::zero();
        for i in 0..4 {
            r.ac[i] = u64::from(v(i));
            r.t[i] = v(4 + i);
        }
        for i in 0..8 {
            r.ar[i] = v(8 + i);
            r.arh[i] = v(16 + i) as u8;
        }
        (r.cdp, r.cdph, r.dp, r.dph) = (v(24), v(25) as u8, v(26), v(27) as u8);
        (r.mdp05, r.mdp67, r.pdp) = (v(28) as u8, v(29) as u8, v(30));
        (r.sp, r.ssp, r.sph) = (v(31), v(32), v(33) as u8);
        r.bk = [v(34), v(35), v(36)];
        r.bsa = [v(37), v(38), v(39), v(40), v(41)];
        (r.trn, r.brc, r.brs1) = ([v(42), v(43)], [v(44), v(45)], v(46));
        r.rsa = [v(47).into(), v(48).into()];
        r.rea = [v(49).into(), v(50).into()];
        (r.csr, r.rptc) = (v(51), v(52));
        (r.ier, r.ifr) = ([v(53), v(54)], [v(55), v(56)]);
        (r.ivpd, r.ivph) = (v(57), v(58));
        r.st = [0x3C00, v(60), v(61), v(62)];
        (r.pc, r.reta, r.cfct) = (v(63).into(), v(64).into(), v(65) as u8);
        (r.dbier, r.dbstat, r.xpc, r.mmr37, r.mmr5c) = ([v(66), v(67)], v(68), v(69), v(70), v(71));
        (r.loop_ctx, r.stack, r.sp_init, r.ssp_init, r.idle) = (v(72) as u8, StackMode::DualSlow, false, true, true);
        (r.intm_window, r.nmi_pending, r.lines) = (v(76) as u8, true, v(78).into());
        r.flow.xcc = v(79) as u8;
        for (id, name) in REG_NAMES.iter().enumerate() {
            let want = match id {
                // ST0_55: its bits 15-9 and DP(15-7), 27 >> 7 = 0
                59 => 0x3C00,
                73 => StackMode::DualSlow as u64,
                74 => 2,
                75 | 77 => 1,
                _ => u64::from(v(id)),
            };
            assert_eq!(r.by_id(id), Some(want), "{name} (id {id})");
        }
        assert_eq!(r.by_id(NREGS), None);
    }
}
