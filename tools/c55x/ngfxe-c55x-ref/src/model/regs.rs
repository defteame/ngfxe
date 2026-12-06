// SPDX-License-Identifier: MPL-2.0

//! Registers as the executor names them: every storage cell of [`MachineState`] a write can target, with its width,
//! and the register fields of the opcodes (SPRU375G Table 6-2: `FSSS`/`FDDD` p. 6-19, `XSSS`/`XDDD` p. 6-23).

use crate::shared::MachineState;

/// A register (or a register part with its own storage).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[allow(missing_docs)] // the manuals' names
pub enum Reg {
    /// AC0..AC3 (40 bits).
    Ac(u8),
    /// T0..T3.
    T(u8),
    /// AR0..AR7.
    Ar(u8),
    /// AR0H..AR7H (`Rev2`, 7 bits).
    Arh(u8),
    Cdp,
    Cdph,
    Dp,
    /// DPH (`Rev2`) or MDP (`Lead3Mdp`), 7 bits.
    Dph,
    Mdp05,
    Mdp67,
    Sp,
    Ssp,
    Sph,
    /// 9 bits.
    Pdp,
    /// BK03, BK47, BKC.
    Bk(u8),
    /// BSA01, BSA23, BSA45, BSA67, BSAC.
    Bsa(u8),
    Trn(u8),
    Brc0,
    Brc1,
    Brs1,
    /// RSA0, RSA1 (24 bits).
    Rsa(u8),
    /// REA0, REA1 (24 bits).
    Rea(u8),
    Rptc,
    Csr,
    /// ST0..ST3.
    St(u8),
    Ier(u8),
    Ifr(u8),
    Dbier(u8),
    Ivpd,
    Ivph,
    /// 24 bits.
    Reta,
    /// 8 bits.
    Cfct,
    Dbstat,
    /// `Rev2`'s MMR 0x37, a storage word ("BIOS", SPRS076O Table 3-9).
    Latch,
    /// The `Lead3Mdp` idle handshake's acknowledgement (2 bits, `L3-IDLE-HANDSHAKE`).
    IdleAck,
    /// MMR 0x1E's XPC (8 bits, SPRU371F Table 2-2).
    Xpc,
}

impl Reg {
    /// The register's width in bits.
    #[must_use]
    pub fn width(self) -> u32 {
        match self {
            Reg::Ac(_) => 40,
            Reg::Arh(_) | Reg::Cdph | Reg::Dph | Reg::Mdp05 | Reg::Mdp67 | Reg::Sph => 7,
            Reg::Pdp => 9,
            Reg::Rsa(_) | Reg::Rea(_) | Reg::Reta => 24,
            Reg::Cfct | Reg::Xpc => 8,
            Reg::IdleAck => 2,
            Reg::Ier(1) | Reg::Ifr(1) | Reg::Dbier(1) => 11,
            _ => 16,
        }
    }

    /// All the bits of the register.
    #[must_use]
    pub fn full(self) -> u64 {
        (1u64 << self.width()) - 1
    }
}

/// The value of `r` in `st`.
#[must_use]
pub fn get(st: &MachineState, r: Reg) -> u64 {
    let i = |n: u8| usize::from(n);
    match r {
        Reg::Ac(n) => st.ac[i(n)],
        Reg::T(n) => u64::from(st.t[i(n)]),
        Reg::Ar(n) => u64::from(st.ar[i(n)]),
        Reg::Arh(n) => u64::from(st.arh[i(n)]),
        Reg::Cdp => u64::from(st.cdp),
        Reg::Cdph => u64::from(st.cdph),
        Reg::Dp => u64::from(st.dp),
        Reg::Dph => u64::from(st.dph),
        Reg::Mdp05 => u64::from(st.mdp05),
        Reg::Mdp67 => u64::from(st.mdp67),
        Reg::Sp => u64::from(st.sp),
        Reg::Ssp => u64::from(st.ssp),
        Reg::Sph => u64::from(st.sph),
        Reg::Pdp => u64::from(st.pdp),
        Reg::Bk(n) => u64::from(st.bk[i(n)]),
        Reg::Bsa(n) => u64::from(st.bsa[i(n)]),
        Reg::Trn(n) => u64::from(st.trn[i(n)]),
        Reg::Brc0 => u64::from(st.brc0),
        Reg::Brc1 => u64::from(st.brc1),
        Reg::Brs1 => u64::from(st.brs1),
        Reg::Rsa(n) => u64::from(st.rsa[i(n)]),
        Reg::Rea(n) => u64::from(st.rea[i(n)]),
        Reg::Rptc => u64::from(st.rptc),
        Reg::Csr => u64::from(st.csr),
        Reg::St(n) => u64::from(st.st[i(n)]),
        Reg::Ier(n) => u64::from(st.ier[i(n)]),
        Reg::Ifr(n) => u64::from(st.ifr[i(n)]),
        Reg::Dbier(n) => u64::from(st.dbier[i(n)]),
        Reg::Ivpd => u64::from(st.ivpd),
        Reg::Ivph => u64::from(st.ivph),
        Reg::Reta => u64::from(st.reta),
        Reg::Cfct => u64::from(st.cfct),
        Reg::Dbstat => u64::from(st.dbstat),
        Reg::Latch => u64::from(st.mmr_latch),
        Reg::IdleAck => u64::from(st.idle_ack),
        Reg::Xpc => u64::from(st.xpc),
    }
}

/// Stores `v` (masked to the register's width) into `r`.
pub fn put(st: &mut MachineState, r: Reg, v: u64) {
    let v = v & r.full();
    let i = |n: u8| usize::from(n);
    match r {
        Reg::Ac(n) => st.ac[i(n)] = v,
        Reg::T(n) => st.t[i(n)] = v as u16,
        Reg::Ar(n) => st.ar[i(n)] = v as u16,
        Reg::Arh(n) => st.arh[i(n)] = v as u8,
        Reg::Cdp => st.cdp = v as u16,
        Reg::Cdph => st.cdph = v as u8,
        Reg::Dp => st.dp = v as u16,
        Reg::Dph => st.dph = v as u8,
        Reg::Mdp05 => st.mdp05 = v as u8,
        Reg::Mdp67 => st.mdp67 = v as u8,
        Reg::Sp => st.sp = v as u16,
        Reg::Ssp => st.ssp = v as u16,
        Reg::Sph => st.sph = v as u8,
        Reg::Pdp => st.pdp = v as u16,
        Reg::Bk(n) => st.bk[i(n)] = v as u16,
        Reg::Bsa(n) => st.bsa[i(n)] = v as u16,
        Reg::Trn(n) => st.trn[i(n)] = v as u16,
        Reg::Brc0 => st.brc0 = v as u16,
        Reg::Brc1 => st.brc1 = v as u16,
        Reg::Brs1 => st.brs1 = v as u16,
        Reg::Rsa(n) => st.rsa[i(n)] = v as u32,
        Reg::Rea(n) => st.rea[i(n)] = v as u32,
        Reg::Rptc => st.rptc = v as u16,
        Reg::Csr => st.csr = v as u16,
        Reg::St(n) => st.st[i(n)] = v as u16,
        Reg::Ier(n) => st.ier[i(n)] = v as u16,
        Reg::Ifr(n) => st.ifr[i(n)] = v as u16,
        Reg::Dbier(n) => st.dbier[i(n)] = v as u16,
        Reg::Ivpd => st.ivpd = v as u16,
        Reg::Ivph => st.ivph = v as u16,
        Reg::Reta => st.reta = v as u32,
        Reg::Cfct => st.cfct = v as u8,
        Reg::Dbstat => st.dbstat = v as u16,
        Reg::Latch => st.mmr_latch = v as u16,
        Reg::IdleAck => st.idle_ack = v as u8,
        Reg::Xpc => st.xpc = v as u8,
    }
}

/// An `FSSS`/`FDDD` code (Table 6-2 p. 6-19): 0-3 AC0-AC3, 4-7 T0-T3, 8-15 AR0-AR7.
#[must_use]
pub fn fcode(code: u32) -> Reg {
    let n = (code & 7) as u8;
    match code & 0xF {
        0..=3 => Reg::Ac(n),
        4..=7 => Reg::T(n - 4),
        _ => Reg::Ar(n),
    }
}

/// An `XSSS`/`XDDD` code (Table 6-2 p. 6-23): an accumulator or a 23-bit extended register.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum XReg {
    /// AC0..AC3.
    Ac(u8),
    /// XSP = SPH:SP.
    Xsp,
    /// XSSP = SPH:SSP.
    Xssp,
    /// XDP = DPH:DP.
    Xdp,
    /// XCDP = CDPH:CDP.
    Xcdp,
    /// XAR0..XAR7 = ARnH:ARn.
    Xar(u8),
}

/// Decodes an `XSSS`/`XDDD` code.
#[must_use]
pub fn xcode(code: u32) -> XReg {
    match code & 0xF {
        c @ 0..=3 => XReg::Ac(c as u8),
        4 => XReg::Xsp,
        5 => XReg::Xssp,
        6 => XReg::Xdp,
        7 => XReg::Xcdp,
        c => XReg::Xar((c & 7) as u8),
    }
}
