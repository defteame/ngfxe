// SPDX-License-Identifier: MPL-2.0

//! The register file: the 32 wire registers as a `regs!` table, the declared CBUS widths, and the pure readers.
//!
//! `off = reg << 1`, so the table's `off >> 1` index is the CBUS register number (Nokia's `index × 2` convention). Five
//! registers are two: the read and write ports of 0x11, 0x12, 0x13, 0x1A and 0x1B are different registers (the
//! firmware's descriptor table gives each port its own row \[C\]), modelled by the table's separate reader and writer.
//! 0x07 `SUCDR` is absent on purpose: the register map names it but none of 30 images accesses it \[C\], so its slot
//! stays the discovery hook. The names are Nokia's (`cmnregmem.ini`, checked index for index against the firmware's
//! table). Every entry carries the WARN contract with the register's declared field as its legal mask.

use ngfxe_emu_bus::regs;

use crate::Uem;
use crate::uem::PureRead;

regs! {
    /// UEMK_EDGE's register file, named `"UEMK_EDGE"` in every diagnostic.
    pub const UEMK_EDGE_REGS: RegTable<Uem> = "UEMK_EDGE" {
        0x00 VersionR          L1 warn                r(Uem::rd);
        0x02 RTCDR             L1 warn(0x00FF)        rw(Uem::rd, Uem::wr_01);
        0x04 RTCMAR            L1 warn(0x00FF)        rw(Uem::rd, Uem::wr_plain::<0x02, 0x00FF>);
        0x06 RTCHAR            L1 warn(0x00FF)        rw(Uem::rd, Uem::wr_03);
        0x08 RTCCALR           L1 warn(0x00FF)        rw(Uem::rd, Uem::wr_plain::<0x04, 0x00FF>);
        0x0A UEMID2R           L1 warn(0x00FF)        rw(Uem::rd, Uem::wr_05);
        0x0C UEMIM2R           L1 warn(0x00FF)        rw(Uem::rd, Uem::wr_06);
        0x10 SUGR              L1 warn(0x00FF)        rw(Uem::rd, Uem::wr_08);
        0x12 ADCSDR            L1 warn(0x00FF)        rw(Uem::rd, Uem::wr_09);
        0x14 AudioBiasR        L1 warn(0x00FF)        rw(Uem::rd, Uem::wr_plain::<0x0A, 0x00FF>);
        0x16 CBCRegR           L1 warn(0x00FF)        rw(Uem::rd, Uem::wr_0b);
        0x18 CBCtrl2R          L1 warn(0x00FF)        rw(Uem::rd, Uem::wr_plain::<0x0C, 0x00FF>);
        0x1A CharCtrlR         L1 warn(0x001F)        rw(Uem::rd, Uem::wr_0d);
        0x1C CharPWMR          L1 warn(0x00FF)        rw(Uem::rd, Uem::wr_0e);
        0x1E DriverPWMR        L1 warn(0x00FF)        rw(Uem::rd, Uem::wr_plain::<0x0F, 0x00FF>);
        0x20 DriverR           L1 warn(0x00FF)        rw(Uem::rd, Uem::wr_plain::<0x10, 0x00FF>);
        // the write side, VCLKR: the vibra's PWM
        0x22 "VCLKR/RTCSR"     L1 warn(0x00FF)        rw(Uem::rd, Uem::wr_plain::<0x11, 0x00FF>);
        0x24 "WDR/RTCMR"       L2 warn(0x003F)        rw(Uem::rd, Uem::wr_12);
        // the write side, BPWMR: the buzzer's PWM
        0x26 "BPWMR/RTCHR"     L1 warn(0x00FF)        rw(Uem::rd, Uem::wr_plain::<0x13, 0x00FF>);
        0x28 SUCR              L1 warn(0xFFFF)        rw(Uem::rd, Uem::wr_plain::<0x14, 0xFFFF>);
        0x2A UEMID1R           L1 warn(0xFFFF)        rw(Uem::rd, Uem::wr_15);
        0x2C UEMIM1R           L1 warn(0xFFFF)        rw(Uem::rd, Uem::wr_16);
        0x2E AudioCtrlR        L1 warn(0xFFFF)        rw(Uem::rd, Uem::wr_plain::<0x17, 0xFFFF>);
        0x30 BuzzFreqR         L1 warn(0x3FFF)        rw(Uem::rd, Uem::wr_plain::<0x18, 0x3FFF>);
        0x32 CBCtrlR           L2 warn(0xFFFF)        rw(Uem::rd, Uem::wr_19);
        // the write side, SecWR: the security challenge
        0x34 "SecWR/CBusADCR"  L2 warn(0xFFFF)        rw(Uem::rd, Uem::wr_plain::<0x1A, 0xFFFF>);
        // the write side, CBCtrl3R: it does not disturb SecR1R
        0x36 "CBCtrl3R/SecR1R" L1 warn(0xFFFF)        rw(Uem::rd, Uem::wr_plain::<0x1B, 0xFFFF>);
        0x38 SecR2R            L1 warn                r(Uem::rd);
        0x3A SecR3R            L1 warn                r(Uem::rd);
        0x3C SecR4R            L1 warn                r(Uem::rd);
        0x3E UEMStatusR        L1 warn                r(Uem::rd);
    }
}

/// The UEMEK's register file at CBUS device 1, named `"UEMEK"` in every diagnostic: UEMK_EDGE's slots. The firmware
/// addresses both parts' first device through one descriptor table, rows 1–40 the UEM's file index for index (one
/// digest in the 6220's late build and the 3220's, 6020's, 7260's, 5140's, 6101's and 6021's \[C:fw\]). The 29
/// registers it uses behave as on the UEMK. `DriverPWMR` is one 8-bit level only in the outputs' reading of it
/// (`crate::out`); `AudioBiasR` and `AudioCtrlR`, which its builds never write, stay stores \[D\]. The second device's
/// file is in [`crate::uemek`].
pub const UEMEK_REGS: ngfxe_emu_bus::RegTable<Uem> = ngfxe_emu_bus::RegTable::new("UEMEK", UEMK_EDGE_REGS.slots);

regs! {
    /// UEMCLite's register file, named `"UEMCLite"` in every diagnostic: the UEMK's slots, as the Nokia 1600's 7.02
    /// addresses them \[C:fw: the field words its power chip's routines take, read `0x011067D0`, write `0x01106820`\].
    /// What differs: `DriverR` (0x10) is absent, because no build read uses it, so its slot is a discovery hook;
    /// `BuzzFreqR` keeps bit 14, the buzzer's switch; the read side of 0x19 is `ADCSmpR`, a burst's sample; the write
    /// side of 0x1C is `CBCtrl4R`, a store (bit 6 belongs to the core voltage, bit 7 to the sound path).
    pub const UEMCLITE_REGS: RegTable<Uem> = "UEMCLite" {
        0x00 VersionR          L1 warn                r(Uem::rd);
        0x02 RTCDR             L1 warn(0x00FF)        rw(Uem::rd, Uem::wr_01);
        0x04 RTCMAR            L1 warn(0x00FF)        rw(Uem::rd, Uem::wr_plain::<0x02, 0x00FF>);
        0x06 RTCHAR            L1 warn(0x00FF)        rw(Uem::rd, Uem::wr_03);
        0x08 RTCCALR           L1 warn(0x00FF)        rw(Uem::rd, Uem::wr_plain::<0x04, 0x00FF>);
        0x0A UEMID2R           L1 warn(0x00FF)        rw(Uem::rd, Uem::wr_05);
        0x0C UEMIM2R           L1 warn(0x00FF)        rw(Uem::rd, Uem::wr_06);
        0x10 SUGR              L1 warn(0x00FF)        rw(Uem::rd, Uem::wr_08);
        0x12 ADCSDR            L1 warn(0x00FF)        rw(Uem::rd, Uem::wr_09);
        0x14 AudioBiasR        L1 warn(0x00FF)        rw(Uem::rd, Uem::wr_plain::<0x0A, 0x00FF>);
        0x16 CBCRegR           L1 warn(0x00FF)        rw(Uem::rd, Uem::wr_0b);
        0x18 CBCtrl2R          L1 warn(0x00FF)        rw(Uem::rd, Uem::wr_plain::<0x0C, 0x00FF>);
        0x1A CharCtrlR         L1 warn(0x001F)        rw(Uem::rd, Uem::wr_0d);
        0x1C CharPWMR          L1 warn(0x00FF)        rw(Uem::rd, Uem::wr_0e);
        // bits 3:0 the screen light's level; its upper half has no use here
        0x1E DriverPWMR        L1 warn(0x00FF)        rw(Uem::rd, Uem::wr_plain::<0x0F, 0x00FF>);
        // the write side, VCLKR: the vibra's PWM
        0x22 "VCLKR/RTCSR"     L1 warn(0x00FF)        rw(Uem::rd, Uem::wr_plain::<0x11, 0x00FF>);
        0x24 "WDR/RTCMR"       L2 warn(0x003F)        rw(Uem::rd, Uem::wr_12);
        // the write side, BPWMR: the buzzer's PWM
        0x26 "BPWMR/RTCHR"     L1 warn(0x00FF)        rw(Uem::rd, Uem::wr_plain::<0x13, 0x00FF>);
        0x28 SUCR              L1 warn(0xFFFF)        rw(Uem::rd, Uem::wr_plain::<0x14, 0xFFFF>);
        0x2A UEMID1R           L1 warn(0xFFFF)        rw(Uem::rd, Uem::wr_15);
        0x2C UEMIM1R           L1 warn(0xFFFF)        rw(Uem::rd, Uem::wr_16);
        0x2E AudioCtrlR        L1 warn(0xFFFF)        rw(Uem::rd, Uem::wr_plain::<0x17, 0xFFFF>);
        // bits 13:0 the tone's word, bit 14 the buzzer's switch
        0x30 BuzzFreqR         L1 warn(0x7FFF)        rw(Uem::rd, Uem::wr_plain::<0x18, 0x7FFF>);
        // the read side, ADCSmpR: the battery's sample in a transmitted burst
        0x32 "CBCtrlR/ADCSmpR" L2 warn(0xFFFF)        rw(Uem::rd, Uem::wr_19);
        // the write side, SecWR
        0x34 "SecWR/CBusADCR"  L2 warn(0xFFFF)        rw(Uem::rd, Uem::wr_plain::<0x1A, 0xFFFF>);
        // the write side, CBCtrl3R: it does not disturb SecR1R
        0x36 "CBCtrl3R/SecR1R" L1 warn(0xFFFF)        rw(Uem::rd, Uem::wr_plain::<0x1B, 0xFFFF>);
        // the write side, CBCtrl4R
        0x38 "CBCtrl4R/SecR2R" L1 warn(0xFFFF)        rw(Uem::rd, Uem::wr_plain::<0x1C, 0xFFFF>);
        0x3A SecR3R            L1 warn                r(Uem::rd);
        0x3C SecR4R            L1 warn                r(Uem::rd);
        0x3E UEMStatusR        L1 warn                r(Uem::rd);
    }
}

/// The pure reader of each wire register, `None` where the slot has none (0x07): what [`Uem::rd`] dispatches to and
/// what `peek` reads through, on every backend but UEMCLite ([`UEMCLITE_READERS`]).
pub(crate) const READERS: [Option<PureRead>; crate::NREGS] = [
    Some(Uem::r_00),
    Some(Uem::r_01),
    Some(Uem::r_plain::<0x02, 0x00FF>),
    Some(Uem::r_plain::<0x03, 0x00FF>),
    Some(Uem::r_plain::<0x04, 0x00FF>),
    Some(Uem::r_05),
    Some(Uem::r_plain::<0x06, 0x00FF>),
    None,
    Some(Uem::r_plain::<0x08, 0x00FF>),
    Some(Uem::r_plain::<0x09, 0x00FF>),
    Some(Uem::r_plain::<0x0A, 0x00FF>),
    Some(Uem::r_plain::<0x0B, 0x00FF>),
    Some(Uem::r_plain::<0x0C, 0x00FF>),
    Some(Uem::r_plain::<0x0D, 0x001F>),
    Some(Uem::r_plain::<0x0E, 0x00FF>),
    Some(Uem::r_plain::<0x0F, 0x00FF>),
    Some(Uem::r_plain::<0x10, 0x00FF>),
    Some(Uem::r_11),
    Some(Uem::r_12),
    Some(Uem::r_13),
    Some(Uem::r_plain::<0x14, 0xFFFF>),
    Some(Uem::r_15),
    // UEMIM1R: a plain 16-bit register (the CBUS self-test writes 0xAAA0 and reads it back)
    Some(Uem::r_plain::<0x16, 0xFFFF>),
    Some(Uem::r_plain::<0x17, 0xFFFF>),
    Some(Uem::r_plain::<0x18, 0x3FFF>),
    // CBCtrlR: what its writer kept, the start bit and bit 6 cleared
    Some(Uem::r_plain::<0x19, 0xFFFF>),
    Some(Uem::r_1a),
    Some(Uem::r_1b),
    Some(Uem::r_1c),
    Some(Uem::r_1d),
    Some(Uem::r_1e),
    Some(Uem::r_1f),
];

/// UEMCLite's readers: the UEMK's, with its wider `BuzzFreqR` and the read side of 0x19 its own register.
pub(crate) const UEMCLITE_READERS: [Option<PureRead>; crate::NREGS] = {
    let mut t = READERS;
    t[0x10] = None;
    t[0x18] = Some(Uem::r_plain::<0x18, 0x7FFF>);
    t[crate::consts::REG_ADCSMP as usize] = Some(Uem::r_19_sample);
    t
};

/// The declared CBUS transfer width of each wire register, in bits: 8 for 0x01-0x13 and 16 for 0x14-0x1F in all 30
/// images \[C\], UEMCLite's included. 0x00, `VersionR`, is 16: variant B's row for it is a 16-bit read-only transfer
/// and `hw_asic_version_read` passes 0x0F bits [C ×2]; the corpus summary "0x00-0x13 are 8-bit" counts the variant-A
/// table's null dummy.
pub(crate) const REG_BITS: [u8; crate::NREGS] = [
    16, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 16, 16, 16, 16, 16, 16, 16, 16, 16, 16, 16, 16,
];

/// A wire register's official name, `None` past `MAX_CBUS_REGS` (descriptor index 0x24 is not a wire register) or
/// for the undeclared 0x07.
#[must_use]
pub fn reg_name(reg: u8) -> Option<&'static str> {
    UEMK_EDGE_REGS.name_at(u32::from(reg) << 1)
}

/// A wire register's declared width in bits, 0 past `MAX_CBUS_REGS`.
#[must_use]
pub fn reg_bits(reg: u8) -> u8 {
    REG_BITS.get(usize::from(reg)).copied().unwrap_or(0)
}
