// SPDX-License-Identifier: MPL-2.0

//! What an image tells of its hardware, read from its record ([`SiliconSet::of`]): the ASIC ids, the
//! core class and architecture level, the control values, the block table, the RAM, the flash parts,
//! the PLL, a BB5 file's engines and devices; and the block table's digest.

use super::*;

impl SiliconSet {
    /// The set of an image record; `None` for a record without silicon evidence.
    #[must_use]
    pub fn of(r: &ImageRecord) -> Option<SiliconSet> {
        // a BB5 file states its ASIC ids, its engines and its devices in its container: a set, whether or not its
        // cellular software was probed
        let none = Silicon::default();
        let s = match (&r.silicon, &r.bb5) {
            (Some(s), _) => s,
            (None, Some(_)) => &none,
            (None, None) => return None,
        };
        let mut asic_ids = r.container.as_ref().map(|c| c.asic_ids.clone()).unwrap_or_default();
        // a BB5 file's ids are its own token's entries
        if let Some(b) = &r.bb5 {
            asic_ids.clone_from(&b.asic_ids);
        }
        asic_ids.sort();
        asic_ids.dedup();
        let mut ape: Vec<String> = Vec::new();
        let mut devices: Vec<String> = Vec::new();
        if let Some(b) = &r.bb5 {
            if let Some(a) = &b.ape_algorithm {
                ape.push(a.split_whitespace().collect::<Vec<_>>().join(" "));
            }
            ape.extend(b.ape_hw.iter().cloned());
            devices = b.devices.iter().map(|d| format!("{}:{}", d.asic, d.device)).collect();
        }
        let mut ram: Vec<u64> = match r.platform {
            // SDRAM is at 0x0A000000 on TIKU: the megabytes its table maps from there to the on-chip memory at
            // 0x0C000000
            Platform::Tiku => {
                let mb: u64 = s
                    .mmu
                    .iter()
                    .filter(|m| (0xA0..0xC0).contains(&m.start_mb))
                    .map(|m| u64::from(m.end_mb.saturating_sub(m.start_mb)))
                    .sum();
                if mb == 0 { Vec::new() } else { vec![mb << 20] }
            }
            // a boot map's RAM row carries the attribute byte 0x22 (the flash rows 0x21, the device rows 0x23 and 0x43)
            Platform::Wd2 => s
                .boot_maps
                .iter()
                .filter_map(|m| {
                    m.rows
                        .iter()
                        .find(|row| row[2] & 0xFF == 0x22)
                        .map(|row| u64::from(row[1]))
                })
                .collect(),
            _ => Vec::new(),
        };
        ram.sort_unstable();
        ram.dedup();
        // the instruction forms are ARM's: an image that holds next to none of them (a DCT-3 folder's image of an
        // earlier generation, another processor's code) is given no core class and no level
        let arm = r.platform != Platform::Dct3 || s.arch.as_ref().is_some_and(|a| a.thumb_bl >= NOT_ARM_BELOW);
        Some(SiliconSet {
            platform: r.platform,
            asic_ids,
            core: if !arm {
                "not-arm".to_owned()
            } else if r.platform == Platform::Bb5 {
                // the RAP families' ARM11 class uses `c15` at the encodings the DCT-4 rule reads as TI's
                s.cp15.as_ref().map_or("", cp15::core_class_bb5).to_owned()
            } else {
                s.cp15.as_ref().map_or("", |c| cp15::core_class(c).name()).to_owned()
            },
            arch: if arm {
                s.arch.as_ref().map_or("", |a| arch::level(a).name()).to_owned()
            } else {
                String::new()
            },
            control_values: s.cp15.as_ref().map(|c| c.control_values.clone()).unwrap_or_default(),
            midr_parts: s.cp15.as_ref().map(|c| c.midr_parts.clone()).unwrap_or_default(),
            // the device space starts at 0x04000000 on a UPP die, at 0x08000000 on TIKU; where it starts on the other
            // platforms is not known here, and no rows are claimed for them
            blocks: s
                .regions
                .as_ref()
                .filter(|_| matches!(r.platform, Platform::Dct4 | Platform::Tiku | Platform::Wd2))
                .map(|t| {
                    let floor = if r.platform == Platform::Tiku {
                        0x0800_0000
                    } else {
                        0x0400_0000
                    };
                    regions::device_rows(t, floor)
                })
                .unwrap_or_default(),
            ram_marks: match (&s.regions, r.platform) {
                (Some(t), Platform::Dct4) => regions::ram_marks(t),
                _ => Vec::new(),
            },
            ram,
            flash: s.flash.as_ref().map(|f| f.ids.clone()).unwrap_or_default(),
            pll: s.flash.as_ref().and_then(|f| f.pll),
            ape,
            devices,
            soc_names: r.bb5.as_ref().map(|b| b.soc_names.clone()).unwrap_or_default(),
        })
    }

    /// The digest of the block table: SHA-256 over its addresses, each as four little-endian bytes; `None` when the
    /// image carries no table.
    #[must_use]
    pub fn blocks_digest(&self) -> Option<String> {
        if self.blocks.is_empty() {
            return None;
        }
        let bytes: Vec<u8> = self.blocks.iter().flat_map(|b| b.to_le_bytes()).collect();
        Some(sha256_hex(&bytes).to_string())
    }
}
