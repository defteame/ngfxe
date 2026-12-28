// SPDX-License-Identifier: MPL-2.0

//! The memory-mapped registers: data words `0x00`–`0x5F` of main data page 0 are CPU registers, not memory (SPRU371F
//! §2.2, §3.1) \[C:doc\]; under [`PageModel::Lead3Mdp`], of every main data page ([`crate::exec::Ea::data_in`]). US
//! 6,658,578 §1.5.12 has the MMRs "mapped in each of the 128 Main Data Pages" \[R\]; the reset handler's fills skip
//! words `0x00`–`0x7F` of pages `0x02`, `0x20` and `0x21` and fill the rest (`L3-MEM-INTERNAL`) \[C\], so no build
//! keeps data there \[D\]; the N-version reference maps every page too. The core serves them; the bus never sees
//! them.
//!
//! The map, per page model, is SPRU371F Table 2-2 \[C:doc\] with the Lead3's rows ("stop": the access stops the core):
//!
//! | Address | [`PageModel::Rev2`] | [`PageModel::Lead3Mdp`] |
//! |---|---|---|
//! | `0x2C`, `0x2D` | reserved: reads 0, a write stops (`R2-MMR-RSVD`) | MDP05, MDP67, the page registers \[C: SPRS076 Table 3-9; D: the firmware's use\] |
//! | `0x37` | the BIOS start-up register (a plain 16-bit register) \[C:doc\] | the acknowledgement word: bits 0–1 read `ST3_55`'s idle requests and bit 13 its cache clear, the UPP acting on them at once \[S\] (`L3-MMR-37`, `L3-CACLR-ACK`); the others read 0. A write changes nothing; the handlers' context restores write it (`POP dbl(*AR0+)` over `0x20`–`0x43`) \[C\] |
//! | `0x4E`, `0x4F` | SPH, CDPH | reads 0, a write stops (`L3-MMR-RSVD`): the Lead3's page model has no SPH (its stacks are in page 0, US 6,658,578 Tables 26-28 \[R\]) and no CDPH (CDP pages through MDP, US 6,363,470 Table 1 \[R\]) |
//! | `0x05` | reserved: reads 0, a write stops (`R2-MMR-RSVD`): SPRU371F Table 2-2 reserves it \[C:doc\]; the rate converter of an OMAP phone's sound moves CDP by T0 with a multiply whose product it never uses, its other operand a pointer that holds a small number \[C\]; the value 0 \[S\] | reads 0, a write stops (`L3-MMR-05`): US 6,658,578's Table 13 reserves `0x02`–`0x05` "for test" \[R\]; the firmware's speech codec reads data words 0–9 through a table pointer its open sets only after the codec's reset, and the phone's recorder works all the same \[C\]; the value 0 \[S\] |
//! | `0x1F` | as `0x05` (`R2-MMR-RSVD`) | reads 0, a write stops (`L3-MMR-1F`): SPRU371F Table 2-2 reserves it \[C:doc\]; the enhanced full rate's speech code moves a pointer a row down with a multiply whose product it never uses, its reads walking MMRs `0x25`–`0x00` \[C\]; the value 0 \[S\] |
//! | `0x50`–`0x5F` | as `0x05` (`R2-MMR-RSVD`) | reads 0, a write stops (`L3-MMR-RSVD`, `L3-MMR-5C`): the adaptive multi-rate's channel activation walks data words `0x00`–`0x70`, `0x4E` and `0x50`–`0x5E` among them, through a table pointer not yet set, and the call works all the same \[C\]; the value 0 \[S\] |
//!
//! Every other address is revision 2's register in both models (the Lead3's use of `0x02`–`0x04`, which its firmware
//! never touches, is \[U\]). `0x1E` (XPC, kept for C54x code's program counter extension, bits 7–0) is a declared
//! latch in both \[C:doc\].
//!
//! Access rules \[C:doc\]: a register narrower than 16 bits reads zero-extended and keeps a write's low bits (a guard
//! register `ACxG` reads bits 39–32 in bits 7–0, zero-extended \[S\]); `IFR0`/`IFR1` clear the bits a write sets
//! (write-1-to-clear, §2.8.2); a write to BRC1 loads BRS1 too (Table 2-2 note 3); the 24-bit repeat addresses are two
//! words, bits 23–16 at the lower address (§2.9.2 note). The status registers' write rules are [`crate::status`]'s.

use crate::config::PageModel;

/// A memory-mapped register.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MmrReg {
    /// IER0 (`0x00`).
    Ier0,
    /// IFR0 (`0x01`).
    Ifr0,
    /// A status register, 0–3, at its C55x address (`0x02`, `0x03`, `0x4B`, `0x04`).
    St(u8),
    /// A status register at its C54x alias (`ST0` `0x06`, `ST1` `0x07`, `PMST` `0x1D`).
    StAlias(u8),
    /// ACx bits 15–0.
    AcL(u8),
    /// ACx bits 31–16.
    AcH(u8),
    /// ACx bits 39–32.
    AcG(u8),
    /// T0–T3 (T3 at `0x0E` and `0x23`).
    T(u8),
    /// TRN0, TRN1.
    Trn(u8),
    /// AR0–AR7.
    Ar(u8),
    /// SP (`0x18` and `0x4D`).
    Sp,
    /// SSP.
    Ssp,
    /// SPH.
    Sph,
    /// BK03, BK47, BKC.
    Bk(u8),
    /// BSA01, BSA23, BSA45, BSA67, BSAC.
    Bsa(u8),
    /// BRC0, BRC1.
    Brc(u8),
    /// BRS1.
    Brs1,
    /// RSAx bits 23–16.
    RsaH(u8),
    /// RSAx bits 15–0 (RSA0L at `0x1B` and `0x3D`).
    RsaL(u8),
    /// REAx bits 23–16.
    ReaH(u8),
    /// REAx bits 15–0 (REA0L at `0x1C` and `0x3F`).
    ReaL(u8),
    /// CSR.
    Csr,
    /// RPTC.
    Rptc,
    /// CDP.
    Cdp,
    /// CDPH.
    Cdph,
    /// DP.
    Dp,
    /// DPH (the Lead3's MDP).
    Dph,
    /// MDP05 (Lead3 only).
    Mdp05,
    /// MDP67 (Lead3 only).
    Mdp67,
    /// PDP.
    Pdp,
    /// IER1.
    Ier1,
    /// IFR1.
    Ifr1,
    /// DBIER0, DBIER1.
    Dbier(u8),
    /// IVPD.
    Ivpd,
    /// IVPH.
    Ivph,
    /// XPC (`0x1E`): a declared latch.
    Xpc,
    /// `0x37`: revision 2's BIOS register; the Lead3's handshake latch.
    Mmr37,
    /// `0x5C`'s latch, kept in the register file; no map decodes the address to it (`L3-MMR-5C`, `L3-MMR-RSVD`).
    Mmr5c,
    /// The Lead3's `0x05` (`L3-MMR-05`): reads 0, a write stops.
    Test05,
    /// A reserved word: the Lead3's `0x1F` and `0x4E`–`0x5F` (`L3-MMR-1F`, `L3-MMR-RSVD`), revision 2's `0x05`, `0x1F`,
    /// `0x2C`, `0x2D` and `0x50`–`0x5F` (`R2-MMR-RSVD`): reads 0, a write stops.
    Reserved,
}

/// The register at MMR address `addr` in `page`'s map; `None` past the block's 96 words (the core stops).
#[must_use]
pub const fn decode(page: PageModel, addr: u8) -> Option<MmrReg> {
    use MmrReg as M;
    let lead3 = matches!(page, PageModel::Lead3Mdp);
    Some(match addr {
        0x00 => M::Ier0,
        0x01 => M::Ifr0,
        0x02 => M::St(0),
        0x03 => M::St(1),
        0x04 => M::St(3),
        0x05 if lead3 => M::Test05,
        0x05 => M::Reserved,
        0x06 => M::StAlias(0),
        0x07 => M::StAlias(1),
        0x08 => M::AcL(0),
        0x09 => M::AcH(0),
        0x0A => M::AcG(0),
        0x0B => M::AcL(1),
        0x0C => M::AcH(1),
        0x0D => M::AcG(1),
        0x0E | 0x23 => M::T(3),
        0x0F => M::Trn(0),
        0x10..=0x17 => M::Ar(addr - 0x10),
        0x18 | 0x4D => M::Sp,
        0x19 => M::Bk(0),
        0x1A => M::Brc(0),
        0x1B | 0x3D => M::RsaL(0),
        0x1C | 0x3F => M::ReaL(0),
        0x1D => M::StAlias(3),
        0x1E => M::Xpc,
        0x1F | 0x50..=0x5F => M::Reserved,
        0x20 => M::T(0),
        0x21 => M::T(1),
        0x22 => M::T(2),
        0x24 => M::AcL(2),
        0x25 => M::AcH(2),
        0x26 => M::AcG(2),
        0x27 => M::Cdp,
        0x28 => M::AcL(3),
        0x29 => M::AcH(3),
        0x2A => M::AcG(3),
        0x2B => M::Dph,
        0x2C if lead3 => M::Mdp05,
        0x2D if lead3 => M::Mdp67,
        0x2C | 0x2D => M::Reserved,
        0x2E => M::Dp,
        0x2F => M::Pdp,
        0x30 => M::Bk(1),
        0x31 => M::Bk(2),
        0x32..=0x36 => M::Bsa(addr - 0x32),
        0x37 => M::Mmr37,
        0x38 => M::Trn(1),
        0x39 => M::Brc(1),
        0x3A => M::Brs1,
        0x3B => M::Csr,
        0x3C => M::RsaH(0),
        0x3E => M::ReaH(0),
        0x40 => M::RsaH(1),
        0x41 => M::RsaL(1),
        0x42 => M::ReaH(1),
        0x43 => M::ReaL(1),
        0x44 => M::Rptc,
        0x45 => M::Ier1,
        0x46 => M::Ifr1,
        0x47 => M::Dbier(0),
        0x48 => M::Dbier(1),
        0x49 => M::Ivpd,
        0x4A => M::Ivph,
        0x4B => M::St(2),
        0x4C => M::Ssp,
        0x4E if !lead3 => M::Sph,
        0x4F if !lead3 => M::Cdph,
        0x4E | 0x4F => M::Reserved,
        _ => return None,
    })
}

/// The register a write to MMR address `addr` reaches: [`decode`]'s, but none for the reserved words, which no firmware
/// writes (`L3-MMR-05`, `L3-MMR-1F`, `L3-MMR-RSVD`, `R2-MMR-RSVD`).
#[must_use]
pub const fn decode_write(page: PageModel, addr: u8) -> Option<MmrReg> {
    match decode(page, addr) {
        Some(MmrReg::Test05 | MmrReg::Reserved) => None,
        r => r,
    }
}

/// Whether a 23-bit data address is an MMR: page 0's first 96 words (SPRU371F §3.1) \[C:doc\]. The decoder defines
/// the range; this re-exports it.
pub use ngfxe_isa_c55x::mmr::is_mmr;

#[cfg(test)]
mod tests {
    use ngfxe_isa_c55x::mmr::{ST_ALIAS_MMRS, ST_MMRS, name};

    use super::{MmrReg, decode};
    use crate::config::PageModel;

    /// The map and the disassembler's names (`ngfxe_isa_c55x::mmr`) agree on which words are registers, except `0x37`
    /// (printed by its address) in both maps, `0x2C`/`0x2D` in revision 2's (reserved there) and `0x4E`/`0x4F` in the
    /// Lead3's (reserved words there); the status registers decode at their addresses and aliases.
    #[test]
    fn the_map_and_the_names_agree() {
        for a in 0..0x60u8 {
            let named = name(a).is_some();
            let [rev2, lead3] = [PageModel::Rev2, PageModel::Lead3Mdp]
                .map(|page| !matches!(decode(page, a).unwrap(), MmrReg::Test05 | MmrReg::Reserved));
            assert_eq!(
                rev2,
                named != matches!(a, 0x2C | 0x2D | 0x37),
                "{a:#04x} in revision 2's map"
            );
            assert_eq!(
                lead3,
                named != matches!(a, 0x37 | 0x4E | 0x4F),
                "{a:#04x} in the Lead3's map"
            );
        }
        for page in [PageModel::Rev2, PageModel::Lead3Mdp] {
            for (i, m) in ST_MMRS.into_iter().enumerate() {
                assert_eq!(decode(page, m), Some(MmrReg::St(i as u8)));
            }
            for (reg, m) in [0, 1, 3].into_iter().zip(ST_ALIAS_MMRS) {
                assert_eq!(decode(page, m), Some(MmrReg::StAlias(reg)));
            }
        }
    }
}
