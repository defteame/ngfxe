// SPDX-License-Identifier: MPL-2.0

//! What the BB5 and DCT-3 records add to a product's row: the cells of the two generations the census was extended to
//! (a BB5 product's ASIC ids, engines, flash devices, partitions, OS images, loaders and chip names; a DCT-3 product's
//! flash extents, language packs and markets), gathered over the product's images and packages and rendered as the
//! export's extra columns.
//!
//! Every cell is a union over the product's records, each value once, in the order met; a cell is empty for a
//! product of another generation. The evidence is the records': `[C:fw]` for what a container or an image states
//! (an id, a partition's name and size, a driver's name), `[D]` for what is read out of code by a rule (a loader's
//! core class).
//!
//! Security partitions are listed by name in their own cell, and appear in no other.

use crate::probe::{arch, cp15};
use crate::push_unique;
use crate::record::{ImageKind, ImageRecord, PackageRecord};

/// The extra columns' names, in the order of [`GenerationCells::cells`]: the tests hold the cells and the export's
/// header to them.
#[cfg(test)]
pub(crate) const COLUMNS: &[&str] = &[
    "bb5_asic_ids",
    "bb5_ape",
    "bb5_ape_hw",
    "bb5_devices",
    "bb5_partitions",
    "bb5_security_partitions",
    "bb5_os_images",
    "bb5_loaders",
    "bb5_load_map",
    "soc_names",
    "bb5_flash_algorithms",
    "care_versions",
    "care_groups",
    "dct3_flash_extents",
    "dct3_version_block",
    "dct3_ppm_bases",
    "dct3_ppm_letters",
    "dct3_markets",
    "dct3_erase_limits",
];

/// The cells of one product.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GenerationCells {
    /// The ASIC ids its BB5 files accept.
    pub bb5_asic_ids: Vec<String>,
    /// The application engine's algorithm tokens (they name the processor).
    pub bb5_ape: Vec<String>,
    /// The application engine's hardware ids.
    pub bb5_ape_hw: Vec<String>,
    /// The devices its core files write: `CMT:NOR`, `APE:NAND`.
    pub bb5_devices: Vec<String>,
    /// The partitions of its core files, security partitions left out: `CMT:MCUSW`, `APE:SOS*CORE`, with the
    /// largest size the table of contents states (or the most bytes written).
    pub bb5_partitions: Vec<(String, u64)>,
    /// The security partitions its files name.
    pub bb5_security: Vec<String>,
    /// The OS images and file systems its files hold: `rom.eka2`, `rofs`, `rofx`, `fat`.
    pub bb5_os: Vec<String>,
    /// The plain code partitions probed as loaders, each with the core class (`cp15::core_class_bb5`) and level its
    /// code implies: `APE:X-LOADER=arm9/v5t`.
    pub bb5_loaders: Vec<String>,
    /// The rows of the loaders' memory layout tables: `SOS+CORE@100FFC00`; a security partition's row by name.
    pub bb5_load_map: Vec<String>,
    /// The SoC and companion-chip names its files spell.
    pub soc_names: Vec<String>,
    /// The flash algorithms its files name (`C3`): `BB5 ALGORITHM`, `XSR 1.5`.
    pub bb5_algorithms: Vec<String>,
    /// The software versions its Care packages' packing lists state.
    pub care_versions: Vec<String>,
    /// The variant groups they name.
    pub care_groups: Vec<String>,
    /// The address runs its DCT-3 MCU images write: `00200000-00330000`.
    pub dct3_extents: Vec<String>,
    /// Where its DCT-3 MCU images carry their version block: `fixed`, `searched`.
    pub dct3_version_block: Vec<String>,
    /// The bases of its DCT-3 language packs.
    pub dct3_ppm_bases: Vec<u32>,
    /// Their letters.
    pub dct3_ppm_letters: Vec<String>,
    /// The most markets and the most language-pack files one of its packages' market files lists.
    pub dct3_markets: (u32, u32),
    /// The erase limits its packages' market files set: `001D0000-001FFFFF`.
    pub dct3_erase_limits: Vec<String>,
}

impl GenerationCells {
    /// Adds what the image `r` says.
    pub fn add_image(&mut self, r: &ImageRecord) {
        if let Some(b) = &r.bb5 {
            for a in &b.asic_ids {
                push_unique(&mut self.bb5_asic_ids, a.clone());
            }
            if let Some(a) = &b.ape_algorithm {
                push_unique(&mut self.bb5_ape, a.split_whitespace().collect::<Vec<_>>().join(" "));
            }
            for h in &b.ape_hw {
                push_unique(&mut self.bb5_ape_hw, h.clone());
            }
            for n in &b.soc_names {
                push_unique(&mut self.soc_names, n.clone());
            }
            if let Some(c) = r.container.as_ref() {
                for a in &c.c3 {
                    push_unique(&mut self.bb5_algorithms, a.clone());
                }
            }
            for p in &b.partitions {
                if p.security {
                    push_unique(&mut self.bb5_security, p.name.clone());
                } else if !p.holds.is_empty() {
                    push_unique(&mut self.bb5_os, p.holds.clone());
                }
            }
            for l in &b.loose {
                if !l.holds.is_empty() {
                    push_unique(&mut self.bb5_os, l.holds.clone());
                }
            }
            // the layout is a core's: a variant or a file system writes one partition of it
            if r.kind == ImageKind::Core {
                for d in &b.devices {
                    push_unique(&mut self.bb5_devices, format!("{}:{}", d.asic, d.device));
                }
                for p in b.partitions.iter().filter(|p| !p.security) {
                    let name = format!("{}:{}", p.asic, p.name);
                    let size = p.size.or(p.written).unwrap_or(0);
                    match self.bb5_partitions.iter_mut().find(|(n, _)| *n == name) {
                        Some((_, have)) => *have = (*have).max(size),
                        None => self.bb5_partitions.push((name, size)),
                    }
                }
                for c in &b.code {
                    let class = c.cp15.as_ref().map_or("", cp15::core_class_bb5);
                    let level = c.arch.as_ref().map_or("", |a| arch::level(a).name());
                    push_unique(&mut self.bb5_loaders, format!("{}:{}={class}/{level}", c.asic, c.name));
                    for row in &c.load_map {
                        push_unique(
                            &mut self.bb5_load_map,
                            match row.at {
                                Some(at) => format!("{}@{at:08X}", row.name),
                                None => row.name.clone(),
                            },
                        );
                    }
                }
            }
        }
        if let Some(d) = &r.dct3 {
            if r.kind == ImageKind::Mcu {
                for [a, z] in &d.runs {
                    push_unique(&mut self.dct3_extents, format!("{a:08X}-{z:08X}"));
                }
                if let Some((_, how)) = &d.version_at {
                    push_unique(&mut self.dct3_version_block, how.clone());
                }
            }
            if let Some(p) = &d.ppm {
                push_unique(&mut self.dct3_ppm_bases, p.base);
                if !p.letter.is_empty() {
                    push_unique(&mut self.dct3_ppm_letters, p.letter.clone());
                }
            }
        }
    }

    /// Adds what the package `p` says.
    pub fn add_package(&mut self, p: &PackageRecord) {
        if let Some(c) = &p.care {
            for v in &c.sw_versions {
                push_unique(&mut self.care_versions, v.clone());
            }
            for g in &c.groups {
                push_unique(&mut self.care_groups, g.clone());
            }
        }
        if let Some(m) = &p.manifest {
            self.dct3_markets = (
                self.dct3_markets.0.max(m.markets),
                self.dct3_markets.1.max(m.market_packs),
            );
            if let Some([lo, hi]) = m.erase_limits {
                push_unique(&mut self.dct3_erase_limits, format!("{lo:08X}-{hi:08X}"));
            }
        }
    }

    /// Sorts the cells that are sets (what a product's records name in any order).
    pub fn finish(&mut self) {
        self.bb5_asic_ids.sort();
        self.bb5_ape_hw.sort();
        self.soc_names.sort();
        self.bb5_security.sort();
        self.bb5_os.sort();
        self.bb5_loaders.sort();
        self.care_versions.sort();
        self.care_groups.sort();
        self.dct3_ppm_bases.sort_unstable();
        self.dct3_ppm_letters.sort();
        self.dct3_extents.sort();
    }

    /// The cells as text, in the order the export's header names them ([`super::TSV_COLUMNS`]), each with the evidence
    /// tag it carries when it is not empty: `(value, tag)`.
    #[must_use]
    pub fn cells(&self) -> Vec<(String, &'static str)> {
        let parts = self
            .bb5_partitions
            .iter()
            .map(|(n, size)| format!("{n}={size}"))
            .collect::<Vec<_>>();
        let markets = if self.dct3_markets == (0, 0) {
            String::new()
        } else {
            format!("markets:{} packs:{}", self.dct3_markets.0, self.dct3_markets.1)
        };
        vec![
            (self.bb5_asic_ids.join(" "), "C:fw"),
            (self.bb5_ape.join(" | "), "C:fw"),
            (self.bb5_ape_hw.join(" "), "C:fw"),
            (self.bb5_devices.join(" "), "C:fw"),
            (parts.join(" "), "C:fw"),
            (self.bb5_security.join(" "), "C:fw"),
            (self.bb5_os.join(" "), "C:fw"),
            (self.bb5_loaders.join(" "), "D"),
            (self.bb5_load_map.join(" "), "C:fw"),
            (self.soc_names.join(" "), "C:fw"),
            (self.bb5_algorithms.join(" | "), "C:fw"),
            (self.care_versions.join(" "), "C:fw"),
            (self.care_groups.join(" "), "C:fw"),
            (self.dct3_extents.join(" "), "C:fw"),
            (self.dct3_version_block.join(" "), "C:fw"),
            (
                self.dct3_ppm_bases
                    .iter()
                    .map(|b| format!("{b:08X}"))
                    .collect::<Vec<_>>()
                    .join(" "),
                "C:fw",
            ),
            (self.dct3_ppm_letters.join(" "), "C:fw"),
            (markets, "C:fw"),
            (self.dct3_erase_limits.join(" "), "C:fw"),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::{COLUMNS, GenerationCells};
    use crate::record::{
        Bb5Code, Bb5Device, Bb5Facts, Bb5Partition, Dct3Facts, Dct3Ppm, ImageKind, ImageRecord, LoadRow, Platform,
    };

    fn core() -> ImageRecord {
        let mut r = ImageRecord::new("a".repeat(64), 1, "core".to_owned(), ImageKind::Core, Platform::Bb5);
        r.bb5 = Some(Box::new(Bb5Facts {
            asic_ids: vec!["0103192101003000".to_owned()],
            ape_algorithm: Some("ABC1710 LAYER-1.2  ALG".to_owned()),
            ape_hw: vec!["17100708".to_owned()],
            devices: vec![Bb5Device {
                asic: "CMT".to_owned(),
                device: "NOR".to_owned(),
                ..Bb5Device::default()
            }],
            partitions: vec![
                Bb5Partition {
                    name: "MCUSW".to_owned(),
                    asic: "CMT".to_owned(),
                    size: Some(0x30_0000),
                    ..Bb5Partition::default()
                },
                Bb5Partition {
                    name: "KEYS".to_owned(),
                    asic: "CMT".to_owned(),
                    security: true,
                    ..Bb5Partition::default()
                },
                Bb5Partition {
                    name: "ABC*CORE".to_owned(),
                    asic: "APE".to_owned(),
                    written: Some(77),
                    holds: "rom.eka2".to_owned(),
                    ..Bb5Partition::default()
                },
            ],
            code: vec![Bb5Code {
                name: "X-LOADER".to_owned(),
                asic: "APE".to_owned(),
                sha256: "b".repeat(64),
                load_map: vec![
                    LoadRow {
                        name: "ABC*CORE".to_owned(),
                        at: Some(0x100F_FC00),
                        word: Some(1),
                    },
                    LoadRow {
                        name: "KEYS".to_owned(),
                        at: None,
                        word: None,
                    },
                ],
                ..Bb5Code::default()
            }],
            soc_names: vec!["RAP3G".to_owned()],
            ..Bb5Facts::default()
        }));
        r
    }

    #[test]
    fn a_core_gives_its_layout_and_a_security_partition_only_its_name() {
        let mut c = GenerationCells::default();
        c.add_image(&core());
        c.finish();
        assert_eq!(c.bb5_devices, ["CMT:NOR"]);
        assert_eq!(
            c.bb5_partitions,
            [("CMT:MCUSW".to_owned(), 0x30_0000), ("APE:ABC*CORE".to_owned(), 77)]
        );
        assert_eq!(c.bb5_security, ["KEYS"]);
        assert_eq!(c.bb5_os, ["rom.eka2"]);
        assert_eq!(c.bb5_load_map, ["ABC*CORE@100FFC00", "KEYS"]);
        assert_eq!(c.bb5_ape, ["ABC1710 LAYER-1.2 ALG"], "the token's spaces are single");
        let cells = c.cells();
        assert_eq!(cells.len(), COLUMNS.len());
        assert!(
            !cells[4].0.contains("KEYS"),
            "a security partition is in its own cell only"
        );
        // a variant of the same product adds no layout
        let mut v = core();
        v.kind = ImageKind::Variant;
        let mut only = GenerationCells::default();
        only.add_image(&v);
        assert!(only.bb5_devices.is_empty() && only.bb5_partitions.is_empty() && only.bb5_loaders.is_empty());
        assert_eq!(only.bb5_asic_ids, ["0103192101003000"]);
    }

    #[test]
    fn dct3_images_give_extents_and_packs() {
        let mut mcu = ImageRecord::new("a".repeat(64), 1, "m".to_owned(), ImageKind::Mcu, Platform::Dct3);
        mcu.dct3 = Some(Box::new(Dct3Facts {
            form: "fiasco".to_owned(),
            base: 0x0020_0000,
            runs: vec![[0x0020_0000, 0x0033_0000]],
            version_at: Some((0x1FC, "fixed".to_owned())),
            ..Dct3Facts::default()
        }));
        let mut pack = ImageRecord::new("b".repeat(64), 1, "p".to_owned(), ImageKind::Ppm, Platform::Dct3);
        pack.dct3 = Some(Box::new(Dct3Facts {
            runs: vec![[0x0034_0000, 0x003D_0000]],
            ppm: Some(Dct3Ppm {
                letter: "B".to_owned(),
                base: 0x0034_0000,
            }),
            ..Dct3Facts::default()
        }));
        let mut c = GenerationCells::default();
        c.add_image(&mcu);
        c.add_image(&pack);
        c.finish();
        assert_eq!(
            c.dct3_extents,
            ["00200000-00330000"],
            "a pack's runs are not the MCU image's extent"
        );
        assert_eq!(
            (c.dct3_ppm_bases.as_slice(), c.dct3_ppm_letters.as_slice()),
            (&[0x0034_0000][..], &["B".to_owned()][..])
        );
        assert_eq!(c.dct3_version_block, ["fixed"]);
        assert_eq!(c.cells()[15].0, "00340000");
    }
}
