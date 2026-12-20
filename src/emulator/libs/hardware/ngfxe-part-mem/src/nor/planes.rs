// SPDX-License-Identifier: MPL-2.0

//! The register-like planes of the die: AMD autoselect, Intel read-identifier and the CFI query, each a register table
//! ([`RegTable`]). Only the addresses the model can justify are present. Any other ID or CFI address reaches the
//! discovery hook instead of a plausible number: an unknown read, or under the ABORT policy an unmodelled data abort
//! naming the plane. Both planes repeat every 256 bytes ([`PLANE_MASK`](super::cmd::PLANE_MASK)).

use ngfxe_emu_bus::{RegTable, regs};
use ngfxe_emu_core::{Access, Effects};

use super::cmd::{CFI_PRI_AMD, CFI_PRI_INTEL, CFI_PRI_WORD, CFI_WORDS};
use super::die::{Cmdset, Nor, NorConfig};

fn id_rd_mfr(n: &mut Nor, _: &Access, _: &mut Effects) -> u32 {
    u32::from(n.cfg.jedec.mfr)
}

fn id_rd_dev(n: &mut Nor, _: &Access, _: &mut Effects) -> u32 {
    u32::from(n.cfg.jedec.dev)
}

fn id_rd_ext(n: &mut Nor, _: &Access, _: &mut Effects) -> u32 {
    u32::from(n.cfg.jedec.ext)
}

/// Sector-protect verify: 0, unprotected \[D\] (JEDEC's word 2; RH-20 never reads it).
fn id_rd_protect(_: &mut Nor, _: &Access, _: &mut Effects) -> u32 {
    0x0000
}

fn id_rd_rcr(n: &mut Nor, _: &Access, _: &mut Effects) -> u32 {
    u32::from(n.rcr)
}

/// The device id's word 2 (a die built without it never has this plane: [`id_plane_of`]).
fn id_rd_dev_word2(n: &mut Nor, _: &Access, _: &mut Effects) -> u32 {
    n.cfg.device_words.map_or(0, |w| u32::from(w[0]))
}

/// The device id's word 3.
fn id_rd_dev_word3(n: &mut Nor, _: &Access, _: &mut Effects) -> u32 {
    n.cfg.device_words.map_or(0, |w| u32::from(w[1]))
}

regs! {
    /// The AMD/JEDEC autoselect plane: word 3 is where RH-20 takes the extended id (`ldrh r1,[r1,#6]` at RAM 0x06E2,
    /// and identically in 06.34 at RAM 0x02B4) \[C\] ×2.
    pub const AMD_AUTOSELECT: RegTable<Nor> = "nor.autoselect" {
        0x00 MANUFACTURER_ID       L1 off r(id_rd_mfr);
        0x02 DEVICE_ID             L1 off r(id_rd_dev);
        0x04 SECTOR_PROTECT_VERIFY L1 off r(id_rd_protect);
        0x06 EXTENDED_DEVICE_ID    L1 off r(id_rd_ext);
    }
}

regs! {
    /// The autoselect plane of a part whose device id runs to three words, word 1 reading `xx7E`: [`AMD_AUTOSELECT`]'s
    /// words, then the device id's words 2 and 3 at words `0x0E` and `0x0F`, as Spansion's 1.8 V burst parts give them
    /// (the S29NS-J and S29WS-J datasheets' autoselect tables) \[C\]. Only a die whose configuration gives the two words
    /// ([`NorConfig::device_words`]) has it.
    pub const AMD_AUTOSELECT_WIDE: RegTable<Nor> = "nor.autoselect" {
        0x00 MANUFACTURER_ID       L1 off r(id_rd_mfr);
        0x02 DEVICE_ID             L1 off r(id_rd_dev);
        0x04 SECTOR_PROTECT_VERIFY L1 off r(id_rd_protect);
        0x06 EXTENDED_DEVICE_ID    L1 off r(id_rd_ext);
        0x1C DEVICE_ID_WORD_2      L1 off r(id_rd_dev_word2);
        0x1E DEVICE_ID_WORD_3      L1 off r(id_rd_dev_word3);
    }
}

regs! {
    /// The Intel/Sharp read-identifier plane: words 0, 1 and 5, the read configuration register (the byte offsets 0, 2
    /// and 10 TriX's model decodes; the RCR's reset value is \[S\]). Words 2..4, the block-lock and protection words,
    /// are absent: RH-20 never reads them, and the discovery hook reports them.
    pub const INTEL_ID: RegTable<Nor> = "nor.read_id" {
        0x00 MANUFACTURER_ID             L1 off r(id_rd_mfr);
        0x02 DEVICE_ID                   L1 off r(id_rd_dev);
        0x0A READ_CONFIGURATION_REGISTER L1 off r(id_rd_rcr);
    }
}

/// The identifier plane of a command set: the Intel table for Intel, the autoselect table otherwise.
#[must_use]
pub const fn id_plane(set: Cmdset) -> RegTable<Nor> {
    match set {
        Cmdset::Intel => INTEL_ID,
        Cmdset::Amd => AMD_AUTOSELECT,
    }
}

/// The identifier plane of a die: its command set's ([`id_plane`]), but the wide autoselect plane
/// ([`AMD_AUTOSELECT_WIDE`]) for an AMD-set die whose configuration gives the device id's words 2 and 3.
#[must_use]
pub const fn id_plane_of(cfg: &NorConfig) -> RegTable<Nor> {
    match (cfg.cmdset, cfg.device_words) {
        (Cmdset::Amd, Some(_)) => AMD_AUTOSELECT_WIDE,
        (set, _) => id_plane(set),
    }
}

fn cfi_rd_q(_: &mut Nor, _: &Access, _: &mut Effects) -> u32 {
    0x0051 // 'Q'
}
fn cfi_rd_r(_: &mut Nor, _: &Access, _: &mut Effects) -> u32 {
    0x0052 // 'R'
}
fn cfi_rd_y(_: &mut Nor, _: &Access, _: &mut Effects) -> u32 {
    0x0059 // 'Y'
}
/// 'P', checked at RAM 0x0698 \[C\].
fn cfi_rd_pri_p(_: &mut Nor, _: &Access, _: &mut Effects) -> u32 {
    0x0050
}
/// 'R', RAM 0x069E \[C\].
fn cfi_rd_pri_r(_: &mut Nor, _: &Access, _: &mut Effects) -> u32 {
    0x0052
}
/// 'I', RAM 0x06A4 \[C\].
fn cfi_rd_pri_i(_: &mut Nor, _: &Access, _: &mut Effects) -> u32 {
    0x0049
}
/// No alternate command set.
fn cfi_rd_alt_lo(_: &mut Nor, _: &Access, _: &mut Effects) -> u32 {
    0x0000
}
fn cfi_rd_alt_hi(_: &mut Nor, _: &Access, _: &mut Effects) -> u32 {
    0x0000
}
fn cfi_rd_p_lo(_: &mut Nor, _: &Access, _: &mut Effects) -> u32 {
    CFI_PRI_WORD & 0xFF
}
fn cfi_rd_p_hi(_: &mut Nor, _: &Access, _: &mut Effects) -> u32 {
    (CFI_PRI_WORD >> 8) & 0xFF
}
fn cfi_rd_cmdset_lo(n: &mut Nor, _: &Access, _: &mut Effects) -> u32 {
    let set = if n.cfg.cmdset == Cmdset::Intel {
        CFI_PRI_INTEL
    } else {
        CFI_PRI_AMD
    };
    u32::from(set & 0xFF)
}
fn cfi_rd_cmdset_hi(_: &mut Nor, _: &Access, _: &mut Effects) -> u32 {
    0x0000
}

/// CFI 0x27: the device size as a power of two.
fn cfi_rd_dev_size(n: &mut Nor, _: &Access, _: &mut Effects) -> u32 {
    let (mut bits, mut sz) = (0u32, n.cfg.geom.total_bytes);
    while sz > 1 {
        sz >>= 1;
        bits += 1;
    }
    bits
}

fn cfi_rd_nregions(n: &mut Nor, _: &Access, _: &mut Effects) -> u32 {
    n.cfg.geom.nregions
}

/// CFI 0x2D..: four bytes per erase-block region, lowest address first: (count − 1) little-endian, then
/// (sector bytes / 256) little-endian.
fn cfi_region_field(n: &Nor, region: u32, field: u32) -> u32 {
    let g = &n.cfg.geom;
    if region >= g.nregions {
        return 0;
    }
    let Some(r) = g.regions.get(region as usize) else {
        return 0;
    };
    let cm1 = r.count.wrapping_sub(1);
    let s = r.sector_bytes >> 8;
    match field {
        0 => cm1 & 0xFF,
        1 => (cm1 >> 8) & 0xFF,
        2 => s & 0xFF,
        _ => (s >> 8) & 0xFF,
    }
}

fn cfi_rd_r0_cnt_lo(n: &mut Nor, _: &Access, _: &mut Effects) -> u32 {
    cfi_region_field(n, 0, 0)
}
fn cfi_rd_r0_cnt_hi(n: &mut Nor, _: &Access, _: &mut Effects) -> u32 {
    cfi_region_field(n, 0, 1)
}
fn cfi_rd_r0_size_lo(n: &mut Nor, _: &Access, _: &mut Effects) -> u32 {
    cfi_region_field(n, 0, 2)
}
fn cfi_rd_r0_size_hi(n: &mut Nor, _: &Access, _: &mut Effects) -> u32 {
    cfi_region_field(n, 0, 3)
}
fn cfi_rd_r1_cnt_lo(n: &mut Nor, _: &Access, _: &mut Effects) -> u32 {
    cfi_region_field(n, 1, 0)
}
fn cfi_rd_r1_cnt_hi(n: &mut Nor, _: &Access, _: &mut Effects) -> u32 {
    cfi_region_field(n, 1, 1)
}
fn cfi_rd_r1_size_lo(n: &mut Nor, _: &Access, _: &mut Effects) -> u32 {
    cfi_region_field(n, 1, 2)
}
fn cfi_rd_r1_size_hi(n: &mut Nor, _: &Access, _: &mut Effects) -> u32 {
    cfi_region_field(n, 1, 3)
}
fn cfi_rd_pri_ext(n: &mut Nor, _: &Access, _: &mut Effects) -> u32 {
    u32::from(n.cfg.jedec.ext)
}

regs! {
    /// The CFI query plane, at byte offset = 2 × the CFI word address ([`CFI_WORDS`] words). Every query word not
    /// listed reaches the discovery hook, never a plausible zero.
    pub const CFI: RegTable<Nor> = "nor.cfi" {
        0x20 CFI_QRY_Q                  L1 off r(cfi_rd_q);
        0x22 CFI_QRY_R                  L1 off r(cfi_rd_r);
        0x24 CFI_QRY_Y                  L1 off r(cfi_rd_y);
        0x26 CFI_PRIMARY_CMDSET_LO      L1 off r(cfi_rd_cmdset_lo);
        0x28 CFI_PRIMARY_CMDSET_HI      L1 off r(cfi_rd_cmdset_hi);
        0x2A CFI_PRIMARY_TABLE_LO       L1 off r(cfi_rd_p_lo);
        0x2C CFI_PRIMARY_TABLE_HI       L1 off r(cfi_rd_p_hi);
        0x2E CFI_ALTERNATE_CMDSET_LO    L1 off r(cfi_rd_alt_lo);
        0x30 CFI_ALTERNATE_CMDSET_HI    L1 off r(cfi_rd_alt_hi);
        0x4E CFI_DEVICE_SIZE            L1 off r(cfi_rd_dev_size);
        0x58 CFI_ERASE_REGION_COUNT     L1 off r(cfi_rd_nregions);
        0x5A CFI_REGION0_COUNT_LO       L1 off r(cfi_rd_r0_cnt_lo);
        0x5C CFI_REGION0_COUNT_HI       L1 off r(cfi_rd_r0_cnt_hi);
        0x5E CFI_REGION0_SIZE_LO        L1 off r(cfi_rd_r0_size_lo);
        0x60 CFI_REGION0_SIZE_HI        L1 off r(cfi_rd_r0_size_hi);
        0x62 CFI_REGION1_COUNT_LO       L1 off r(cfi_rd_r1_cnt_lo);
        0x64 CFI_REGION1_COUNT_HI       L1 off r(cfi_rd_r1_cnt_hi);
        0x66 CFI_REGION1_SIZE_LO        L1 off r(cfi_rd_r1_size_lo);
        0x68 CFI_REGION1_SIZE_HI        L1 off r(cfi_rd_r1_size_hi);
        0x80 CFI_PRI_P                  L1 off r(cfi_rd_pri_p);
        0x82 CFI_PRI_R                  L1 off r(cfi_rd_pri_r);
        0x84 CFI_PRI_I                  L1 off r(cfi_rd_pri_i);
        0xFA CFI_PRI_EXTENDED_DEVICE_ID L1 off r(cfi_rd_pri_ext);
    }
}

// Every CFI word the plane names lies inside the modelled query window.
const _: () = assert!(CFI.slots.len() <= CFI_WORDS as usize);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nor::cmd::CFI_EXT_WORD;
    use ngfxe_emu_bus::Slot;

    #[test]
    fn the_planes_sit_where_c_puts_them() {
        assert_eq!(CFI_EXT_WORD, 0x7D);
        let named = |t: &RegTable<Nor>| t.slots.iter().filter(|s| matches!(s, Slot::Reg(_))).count();
        assert_eq!(named(&CFI), 23, "23 named CFI words");
        assert_eq!(named(&AMD_AUTOSELECT), 4);
        assert_eq!(named(&INTEL_ID), 3);
        assert!(
            INTEL_ID.slot(0x04).is_none() && INTEL_ID.slot(0x08).is_none(),
            "words 2..4 absent"
        );
        assert!(CFI.slot(u32::from(CFI_EXT_WORD as u16) * 2).is_some());
        assert_eq!(
            (AMD_AUTOSELECT.name, INTEL_ID.name, CFI.name),
            ("nor.autoselect", "nor.read_id", "nor.cfi")
        );
        // the wide plane: the four words, then words 0x0E and 0x0F; the plain one answers neither
        assert_eq!(named(&AMD_AUTOSELECT_WIDE), 6);
        assert_eq!(AMD_AUTOSELECT_WIDE.name, AMD_AUTOSELECT.name);
        for off in [0x00, 0x02, 0x04, 0x06] {
            assert!(AMD_AUTOSELECT.slot(off).is_some() && AMD_AUTOSELECT_WIDE.slot(off).is_some());
        }
        for off in [0x1C, 0x1E] {
            assert!(
                AMD_AUTOSELECT.slot(off).is_none(),
                "{off:#x} absent from the plain plane"
            );
            assert!(AMD_AUTOSELECT_WIDE.slot(off).is_some(), "{off:#x} on the wide plane");
        }
    }

    /// A die's plane: the wide one only for an AMD-set die given the device id's words 2 and 3; the default
    /// configuration, and an Intel-set die given them, keep their command set's.
    #[test]
    fn the_wide_plane_is_a_configured_die_s_alone() {
        let named = |t: &RegTable<Nor>| t.slots.iter().filter(|s| matches!(s, Slot::Reg(_))).count();
        let plain = NorConfig::default();
        assert_eq!(plain.device_words, None);
        assert_eq!(named(&id_plane_of(&plain)), named(&AMD_AUTOSELECT));
        let wide = NorConfig {
            device_words: Some([0x2702, 0x2700]),
            ..NorConfig::default()
        };
        assert_eq!(named(&id_plane_of(&wide)), named(&AMD_AUTOSELECT_WIDE));
        let intel = NorConfig {
            cmdset: Cmdset::Intel,
            device_words: Some([0x2702, 0x2700]),
            ..NorConfig::default()
        };
        assert_eq!(named(&id_plane_of(&intel)), named(&INTEL_ID));
    }
}
