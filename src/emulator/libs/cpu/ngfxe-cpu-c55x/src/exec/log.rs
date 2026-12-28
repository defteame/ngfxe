// SPDX-License-Identifier: MPL-2.0

//! The write log's mechanics, and the registers' accessors: a reader on [`Seen`] and a writer on [`Exec`] each.

use super::*;

impl Phases {
    /// Whether two members wrote one register, accumulator bit or status bit in one phase: the one-write rule
    /// (SPRU374G §2.2) \[C:doc\].
    #[must_use]
    pub(crate) fn meet(&self, o: &Phases) -> bool {
        (0..2).any(|p| {
            self.regs[p] & o.regs[p] != 0
                || (0..4).any(|n| self.ac[p][n] & o.ac[p][n] != 0)
                || (0..4).any(|n| self.status[p][n] & o.status[p][n] != 0)
        })
    }

    /// Whether two members wrote one register or accumulator bit in one phase (the status bits:
    /// [`Phases::status_both`]).
    #[must_use]
    pub(crate) fn meet_registers(&self, o: &Phases) -> bool {
        (0..2).any(|p| self.regs[p] & o.regs[p] != 0 || (0..4).any(|n| self.ac[p][n] & o.ac[p][n] != 0))
    }

    /// The status bits both members wrote in one phase, per status register: "when both instructions in a parallel pair
    /// modify a status bit, the value of that status bit becomes undefined" (SPRU374G §2.2) \[C:doc\]; under the Lead3
    /// they take the second member's value (the delta register's `L3-PAIR-STATUS` \[S\]), on revision 2 CARRY does
    /// (`R2-PAIR-CARRY` \[S\]).
    #[must_use]
    pub(crate) fn status_both(&self, o: &Phases) -> [u16; 4] {
        core::array::from_fn(|n| (0..2).fold(0, |m, p| m | (self.status[p][n] & o.status[p][n])))
    }

    /// Whether one member wrote a register in the address phase that the other wrote in the execute phase.
    #[must_use]
    pub(crate) fn cross(&self, o: &Phases) -> bool {
        let at = |p: &Phases, i: usize| {
            (0..4u32)
                .filter(|&n| p.ac[i][n as usize] != 0)
                .fold(p.regs[i], |m, n| m | 1 << n)
        };
        at(self, 0) & at(o, 1) != 0 || at(self, 1) & at(o, 0) != 0
    }

    /// Adds the status bits `mask` of status register `reg` to the execute phase's writes.
    pub(crate) fn status_in_execute(&mut self, reg: u8, mask: u16) {
        self.status[1][usize::from(reg & 3)] |= mask;
    }

    /// The registers written in the execute phase, the accumulators apart (bits of [`field`]).
    #[must_use]
    pub(crate) const fn execute_regs(&self) -> u128 {
        self.regs[1]
    }
}

/// Register `id` ([`field`]'s numbering) of `r`, as a word.
#[must_use]
pub(super) fn get(r: &Regs, id: u32) -> u64 {
    let w = |v: u16| u64::from(v);
    let i = |base: u32| (id - base) as usize;
    match id {
        0..=3 => r.ac[i(0)],
        4..=7 => w(r.t[i(4)]),
        8..=15 => w(r.ar[i(8)]),
        16..=23 => u64::from(r.arh[i(16)]),
        24 => w(r.cdp),
        25 => u64::from(r.cdph),
        26 => w(r.dp),
        27 => u64::from(r.dph),
        28 => u64::from(r.mdp05),
        29 => u64::from(r.mdp67),
        30 => w(r.pdp),
        31 => w(r.sp),
        32 => w(r.ssp),
        33 => u64::from(r.sph),
        34..=36 => w(r.bk[i(34)]),
        37..=41 => w(r.bsa[i(37)]),
        42..=43 => w(r.trn[i(42)]),
        44..=45 => w(r.brc[i(44)]),
        46 => w(r.brs1),
        47 => w(r.csr),
        48 => w(r.rptc),
        49..=50 => u64::from(r.rsa[i(49)]),
        51..=52 => u64::from(r.rea[i(51)]),
        53..=54 => w(r.ier[i(53)]),
        55..=56 => w(r.ifr[i(55)]),
        57..=58 => w(r.dbier[i(57)]),
        59 => w(r.ivpd),
        60 => w(r.ivph),
        61 => u64::from(r.reta),
        62 => u64::from(r.cfct),
        63 => w(r.xpc),
        64 => w(r.mmr37),
        65 => w(r.mmr5c),
        66..=69 => w(r.st[i(66)]),
        70 => u64::from(r.pc),
        71 => w(r.dbstat),
        72 => u64::from(r.loop_ctx),
        73 => r.stack.word(),
        74 => u64::from(r.sp_init),
        75 => u64::from(r.ssp_init),
        76 => u64::from(r.idle),
        77 => u64::from(r.intm_window),
        78 => u64::from(r.nmi_pending),
        79 => r.lines,
        80 => u64::from(r.flow.rpt_new),
        81 => u64::from(r.flow.xcc),
        82 => u64::from(r.flow.loop_back),
        83 => u64::from(r.flow.branch_cat),
        84 => u64::from(r.flow.st3_bit),
        85..=86 => w(r.flow.brc_seen[i(85)]),
        _ => u64::from(r.flow.ibq[i(87) & 1]),
    }
}

/// Writes register `id` ([`field`]'s numbering) of `r` as the word `v`.
pub(super) fn put(r: &mut Regs, id: u32, v: u64) {
    let (w, b) = (v as u16, v as u8);
    let i = |base: u32| (id - base) as usize;
    match id {
        0..=3 => r.ac[i(0)] = v,
        4..=7 => r.t[i(4)] = w,
        8..=15 => r.ar[i(8)] = w,
        16..=23 => r.arh[i(16)] = b,
        24 => r.cdp = w,
        25 => r.cdph = b,
        26 => r.dp = w,
        27 => r.dph = b,
        28 => r.mdp05 = b,
        29 => r.mdp67 = b,
        30 => r.pdp = w,
        31 => r.sp = w,
        32 => r.ssp = w,
        33 => r.sph = b,
        34..=36 => r.bk[i(34)] = w,
        37..=41 => r.bsa[i(37)] = w,
        42..=43 => r.trn[i(42)] = w,
        44..=45 => r.brc[i(44)] = w,
        46 => r.brs1 = w,
        47 => r.csr = w,
        48 => r.rptc = w,
        49..=50 => r.rsa[i(49)] = v as u32,
        51..=52 => r.rea[i(51)] = v as u32,
        53..=54 => r.ier[i(53)] = w,
        55..=56 => r.ifr[i(55)] = w,
        57..=58 => r.dbier[i(57)] = w,
        59 => r.ivpd = w,
        60 => r.ivph = w,
        61 => r.reta = v as u32,
        62 => r.cfct = b,
        63 => r.xpc = w,
        64 => r.mmr37 = w,
        65 => r.mmr5c = w,
        66..=69 => r.st[i(66)] = w,
        70 => r.pc = v as u32,
        71 => r.dbstat = w,
        72 => r.loop_ctx = b,
        73 => r.stack = StackMode::of_word(v),
        74 => r.sp_init = v != 0,
        75 => r.ssp_init = v != 0,
        76 => r.idle = v != 0,
        77 => r.intm_window = b,
        78 => r.nmi_pending = v != 0,
        79 => r.lines = v,
        80 => r.flow.rpt_new = v != 0,
        81 => r.flow.xcc = b,
        82 => r.flow.loop_back = b,
        83 => r.flow.branch_cat = b,
        84 => r.flow.st3_bit = v != 0,
        85..=86 => r.flow.brc_seen[i(85)] = w,
        _ => r.flow.ibq[i(87) & 1] = v as u32,
    }
}

impl Word for u8 {
    fn word(self) -> u64 {
        u64::from(self)
    }
    fn of_word(w: u64) -> u8 {
        w as u8
    }
}

impl Word for u16 {
    fn word(self) -> u64 {
        u64::from(self)
    }
    fn of_word(w: u64) -> u16 {
        w as u16
    }
}

impl Word for u32 {
    fn word(self) -> u64 {
        u64::from(self)
    }
    fn of_word(w: u64) -> u32 {
        w as u32
    }
}

impl Word for u64 {
    fn word(self) -> u64 {
        self
    }
    fn of_word(w: u64) -> u64 {
        w
    }
}

impl Word for bool {
    fn word(self) -> u64 {
        u64::from(self)
    }
    fn of_word(w: u64) -> bool {
        w != 0
    }
}

impl Word for StackMode {
    fn word(self) -> u64 {
        self as u64
    }
    fn of_word(w: u64) -> StackMode {
        match w {
            0 => StackMode::DualFast,
            1 => StackMode::DualSlow,
            _ => StackMode::Single32,
        }
    }
}

impl Log {
    /// Register `id`'s value before the member wrote it, or `v` when it did not.
    #[inline(always)]
    pub(super) fn start_or(&self, id: u32, v: u64) -> u64 {
        if self.mask & 1 << id != 0 {
            self.start[id as usize]
        } else {
            v
        }
    }
}

impl<'a> Seen<'a> {
    /// The register file `r` (the frame's own reads between bundles).
    #[must_use]
    pub(crate) const fn of(r: &'a Regs) -> Seen<'a> {
        Seen { r }
    }
}

/// The scalar registers' writers on [`Exec`] (`writer: type = field`): alone for a register no unit reads through
/// [`Seen`], else through `scalars!` with its reader.
macro_rules! writers {
    ($($(#[$doc:meta])* $put:ident: $t:ty = $f:ident $(. $g:ident)? @ $id:path;)*) => {
        impl<B: C55xBus, const P: bool> Exec<'_, B, P> {
            $(
                $(#[$doc])*
                #[inline(always)]
                pub(crate) fn $put(&mut self, v: $t) {
                    if P && self.in_pair {
                        let old = self.core.regs.$f $(. $g)?;
                        self.core.scratch.log_write(self.member, $id, old.word());
                    }
                    self.core.regs.$f $(. $g)? = v;
                }
            )*
        }
    };
}

/// The scalar registers' accessors: a reader on [`Seen`] and a writer on [`Exec`] each (`reader / writer: type =
/// field`).
macro_rules! scalars {
    ($($(#[$doc:meta])* $get:ident / $put:ident: $t:ty = $f:ident $(. $g:ident)? @ $id:path;)*) => {
        impl Seen<'_> {
            $(
                $(#[$doc])*
                #[must_use]
                #[inline(always)]
                pub(crate) fn $get(self) -> $t {
                    self.r.$f $(. $g)?
                }
            )*
        }
        writers! {
            $(
                #[doc = concat!("Writes the register [`Seen::", stringify!($get), "`] reads, as it is: no rule, no note.")]
                $put: $t = $f $(. $g)? @ $id;
            )*
        }
    };
}

/// The register arrays' accessors, as `scalars!`'s, indexed (`reader / writer: type = field[index mask]`).
macro_rules! arrays {
    ($($(#[$doc:meta])* $get:ident / $put:ident: $t:ty = $f:ident[$mask:literal] @ $id:path;)*) => {
        impl Seen<'_> {
            $(
                $(#[$doc])*
                #[must_use]
                #[inline(always)]
                pub(crate) fn $get(self, n: u8) -> $t {
                    self.r.$f[usize::from(n) & $mask]
                }
            )*
        }
        impl<B: C55xBus, const P: bool> Exec<'_, B, P> {
            $(
                #[doc = concat!("Writes the register [`Seen::", stringify!($get), "`] reads, as it is: no rule, no note.")]
                #[inline(always)]
                pub(crate) fn $put(&mut self, n: u8, v: $t) {
                    let i = usize::from(n) & $mask;
                    if P && self.in_pair {
                        let old = self.core.regs.$f[i];
                        self.core.scratch.log_write(self.member, $id(n), old.word());
                    }
                    self.core.regs.$f[i] = v;
                }
            )*
        }
    };
}

arrays! {
    /// ACn, 40 bits.
    ac / put_ac: u64 = ac[3] @ field::ac;
    /// Tn.
    t / put_t: u16 = t[3] @ field::t;
    /// ARn.
    ar / put_ar: u16 = ar[7] @ field::ar;
    /// ARnH (revision 2's page model).
    arh / put_arh: u8 = arh[7] @ field::arh;
    /// BK03, BK47, BKC as 0, 1, 2.
    bk / put_bk: u16 = bk[0xFF] @ field::bk;
    /// BSA01, BSA23, BSA45, BSA67, BSAC as 0–4.
    bsa / put_bsa: u16 = bsa[0xFF] @ field::bsa;
    /// TRNn.
    trn / put_trn: u16 = trn[1] @ field::trn;
    /// BRCn.
    brc / put_brc: u16 = brc[1] @ field::brc;
    /// RSAn (24 bits).
    rsa / put_rsa: u32 = rsa[1] @ field::rsa;
    /// REAn (24 bits).
    rea / put_rea: u32 = rea[1] @ field::rea;
    /// IERn.
    ier / put_ier: u16 = ier[1] @ field::ier;
    /// IFRn.
    ifr / put_ifr: u16 = ifr[1] @ field::ifr;
    /// DBIERn.
    dbier / put_dbier: u16 = dbier[1] @ field::dbier;
    /// The storage of status register `n` (`ST0_55`'s bits 15–9 alone: [`Seen::status`] has its DP field).
    st / put_st: u16 = st[3] @ field::st;
}

scalars! {
    /// CDP.
    cdp / put_cdp: u16 = cdp @ field::CDP;
    /// CDPH.
    cdph / put_cdph: u8 = cdph @ field::CDPH;
    /// DP.
    dp / put_dp: u16 = dp @ field::DP;
    /// DPH (the Lead3's MDP).
    dph / put_dph: u8 = dph @ field::DPH;
    /// MDP05.
    mdp05 / put_mdp05: u8 = mdp05 @ field::MDP05;
    /// MDP67.
    mdp67 / put_mdp67: u8 = mdp67 @ field::MDP67;
    /// PDP.
    pdp / put_pdp: u16 = pdp @ field::PDP;
    /// SP.
    sp / put_sp: u16 = sp @ field::SP;
    /// SSP.
    ssp / put_ssp: u16 = ssp @ field::SSP;
    /// SPH.
    sph / put_sph: u8 = sph @ field::SPH;
    /// BRS1.
    brs1 / put_brs1: u16 = brs1 @ field::BRS1;
    /// CSR.
    csr / put_csr: u16 = csr @ field::CSR;
    /// RPTC.
    rptc / put_rptc: u16 = rptc @ field::RPTC;
    /// IVPD.
    ivpd / put_ivpd: u16 = ivpd @ field::IVPD;
    /// IVPH.
    ivph / put_ivph: u16 = ivph @ field::IVPH;
    /// MMR `0x1E`, XPC.
    xpc / put_xpc: u16 = xpc @ field::XPC;
    /// MMR `0x37`.
    mmr37 / put_mmr37: u16 = mmr37 @ field::MMR37;
    /// MMR `0x5C`.
    mmr5c / put_mmr5c: u16 = mmr5c @ field::MMR5C;
    /// PC.
    pc / put_pc: u32 = pc @ field::PC;
    /// RETA.
    reta / put_reta: u32 = reta @ field::RETA;
    /// CFCT.
    cfct / put_cfct: u8 = cfct @ field::CFCT;
    /// DBSTAT.
    dbstat / put_dbstat: u16 = dbstat @ field::DBSTAT;
    /// The loop context (CFCT's form).
    loop_ctx / put_loop_ctx: u8 = loop_ctx @ field::LOOP_CTX;
    /// The stack configuration.
    stack / put_stack: StackMode = stack @ field::STACK;
    /// SP written since the hardware reset.
    sp_init / put_sp_init: bool = sp_init @ field::SP_INIT;
    /// SSP written since the hardware reset.
    ssp_init / put_ssp_init: bool = ssp_init @ field::SSP_INIT;
    /// The `IDLE` gate.
    idle / put_idle: bool = idle @ field::IDLE;
    /// The INTM window: INTM's values in flight.
    intm_window / put_intm_window: u8 = intm_window @ field::INTM_WINDOW;
    /// An NMI request not yet taken.
    nmi_pending / put_nmi_pending: bool = nmi_pending @ field::NMI_PENDING;
    /// The interrupt inputs the last boundary sampled.
    lines / put_lines: u64 = lines @ field::LINES;
    /// [`FlowState::rpt_new`].
    rpt_new / put_rpt_new: bool = flow.rpt_new @ field::RPT_NEW;
    /// [`FlowState::xcc`].
    xcc / put_xcc: u8 = flow.xcc @ field::XCC;
    /// [`FlowState::loop_back`].
    loop_back / put_loop_back: u8 = flow.loop_back @ field::LOOP_BACK;
}

writers! {
    /// Writes [`FlowState::branch_cat`], as it is: no rule, no note.
    put_branch_cat: u8 = flow.branch_cat @ field::BRANCH_CAT;
    /// Writes [`FlowState::st3_bit`], as it is: no rule, no note.
    put_st3_bit: bool = flow.st3_bit @ field::ST3_BIT;
}

impl Seen<'_> {
    /// The 16-bit value of a generic register: a T or AR register, or an accumulator's low 16 bits.
    #[must_use]
    #[inline(always)]
    pub(crate) fn reg16(self, r: Reg) -> u16 {
        match r {
            Reg::Ac(n) => self.ac(n) as u16,
            Reg::T(n) => self.t(n),
            Reg::Ar(n) => self.ar(n),
        }
    }

    /// Status register `i` (0–3) as a whole, `ST0_55`'s DP field included ([`Regs::status`]).
    #[must_use]
    #[inline(always)]
    pub(crate) fn status(self, i: u8) -> u16 {
        self.r.status(i)
    }
}

/// Writes address-phase register `id` ([`MemberWrites`]) into `r`.
pub(super) fn put_address_register(r: &mut Regs, id: u8, v: u16) {
    match id {
        0..=7 => r.ar[usize::from(id)] = v,
        8 => r.cdp = v,
        9 => r.sp = v,
        _ => r.ssp = v,
    }
}

/// Address-phase registers (bits as [`MemberWrites::ad`]) as bits of [`field`].
pub(super) fn as_fields(ad: u16) -> u128 {
    (0..11)
        .filter(|id| ad & 1 << id != 0)
        .fold(0, |m, id| m | 1 << AD_FIELDS[id])
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::{get, put};
    use crate::exec::field;
    use crate::regs::{NREGS, REG_NAMES, Regs, StackMode};

    /// A value the pair log puts under its id ([`field`]) reads back under the register file's id ([`Regs::by_id`]),
    /// and the log keys every register of the file but `ST0_55` (it keys the storage; the file adds DP's field).
    #[test]
    fn the_logs_ids_are_the_register_files_registers() {
        // (the log's id, the file's id, the value put, the value the file reads)
        let mut map: Vec<(u32, usize, u64, u64)> = (0..=46).map(|id| (id, id as usize, 0x55, 0x55)).collect();
        map.extend([
            (field::CSR, 51, 0x55, 0x55),
            (field::RPTC, 52, 0x55, 0x55),
            (field::rsa(0), 47, 0x55, 0x55),
            (field::rsa(1), 48, 0x55, 0x55),
            (field::rea(0), 49, 0x55, 0x55),
            (field::rea(1), 50, 0x55, 0x55),
            (field::ier(0), 53, 0x55, 0x55),
            (field::ier(1), 54, 0x55, 0x55),
            (field::ifr(0), 55, 0x55, 0x55),
            (field::ifr(1), 56, 0x55, 0x55),
            (field::dbier(0), 66, 0x55, 0x55),
            (field::dbier(1), 67, 0x55, 0x55),
            (field::IVPD, 57, 0x55, 0x55),
            (field::IVPH, 58, 0x55, 0x55),
            (field::RETA, 64, 0x55, 0x55),
            (field::CFCT, 65, 0x55, 0x55),
            (field::XPC, 69, 0x55, 0x55),
            (field::MMR37, 70, 0x55, 0x55),
            (field::MMR5C, 71, 0x55, 0x55),
            (field::st(1), 60, 0x55, 0x55),
            (field::st(2), 61, 0x55, 0x55),
            (field::st(3), 62, 0x55, 0x55),
            (field::PC, 63, 0x55, 0x55),
            (field::DBSTAT, 68, 0x55, 0x55),
            (field::LOOP_CTX, 72, 0x55, 0x55),
            (field::STACK, 73, StackMode::DualSlow as u64, StackMode::DualSlow as u64),
            (field::SP_INIT, 74, 1, 1),
            (field::SSP_INIT, 74, 1, 2),
            (field::IDLE, 75, 1, 1),
            (field::INTM_WINDOW, 76, 0x15, 0x15),
            (field::NMI_PENDING, 77, 1, 1),
            (field::LINES, 78, 0x55, 0x55),
            (field::XCC, 79, 2, 2),
        ]);
        let mut keyed = [false; NREGS];
        for &(log, file, put_v, read_v) in &map {
            let mut r = Regs::zero();
            // the stack configuration's zero is not zero: the file reads it whole
            r.stack = StackMode::DualFast;
            put(&mut r, log, put_v);
            assert_eq!(get(&r, log), put_v, "log id {log}");
            assert_eq!(
                r.by_id(file),
                Some(read_v),
                "log id {log}: {} (file id {file})",
                REG_NAMES[file]
            );
            keyed[file] = true;
        }
        let unkeyed: Vec<&str> = (0..NREGS).filter(|&id| !keyed[id]).map(|id| REG_NAMES[id]).collect();
        assert_eq!(unkeyed, ["ST0_55"]);
    }
}
