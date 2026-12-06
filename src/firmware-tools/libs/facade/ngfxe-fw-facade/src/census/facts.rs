// SPDX-License-Identifier: MPL-2.0

//! A flash container's own facts: the platform its `C2` token names, its kind by its role, its header's facts as
//! recorded.
//!
//! A WD2 core and a WD2 variant are both `WD2 BT2` containers from flash 0 with a ROM header. A container is a core
//! when its data covers nine tenths of the window its header names; a variant (its first block, the core's rewritten,
//! and its own extension ROM) is recorded by its container facts alone.

use super::*;

/// The platform a container's `C2` token names.
pub(super) fn platform_of(c2: Option<&str>, role: FlashContent) -> Platform {
    match c2 {
        Some("DCT4") => Platform::Dct4,
        Some(t) if t.starts_with("TIKU") => Platform::Tiku,
        Some(t) if t.starts_with("WD2") => Platform::Wd2,
        _ => match role {
            FlashContent::McuDct4 => Platform::Dct4,
            FlashContent::McuTiku => Platform::Tiku,
            FlashContent::McuWd2 => Platform::Wd2,
            FlashContent::Bb5 => Platform::Bb5,
            _ => Platform::Unknown,
        },
    }
}

/// Whether the WD2 container `c` is a core: its data covers nine tenths of the window its header names.
fn wd2_core(c: &FlashFile) -> bool {
    let Ok((_, src)) = c.flash_cpu() else {
        return false;
    };
    let mut head = [0u8; 0x200];
    if src.read_exact_at(0, &mut head).is_err() {
        return false;
    }
    let Some(w) = ngfxe_fw_crypt::tiku::Window::parse(&head) else {
        return false;
    };
    let covered: u64 = c
        .cpu_runs()
        .iter()
        .map(|r| u64::from(r.end.min(w.end).saturating_sub(r.start.max(w.start))))
        .sum();
    covered.saturating_mul(10) >= u64::from(w.end.saturating_sub(w.start)).saturating_mul(9)
}

pub(super) fn kind_of(c: &FlashFile) -> ImageKind {
    match c.model.role {
        FlashContent::McuDct4 | FlashContent::McuTiku => ImageKind::Mcu,
        FlashContent::McuWd2 => {
            if wd2_core(c) {
                ImageKind::Core
            } else {
                ImageKind::Variant
            }
        }
        FlashContent::Ppm | FlashContent::PpmLe | FlashContent::UcpLe => ImageKind::Ppm,
        FlashContent::ContentImage => ImageKind::Content,
        FlashContent::PmmImage => ImageKind::Pmm,
        FlashContent::MassMemory => ImageKind::MassMemory,
        FlashContent::ApeDisk => ImageKind::ApeDisk,
        FlashContent::Bluetooth => ImageKind::Bluetooth,
        FlashContent::Bb5 => ImageKind::Bb5,
        FlashContent::EraseOnly => ImageKind::EraseOnly,
        FlashContent::DataFile => ImageKind::DataFile,
        FlashContent::Loader | FlashContent::EraseAlgorithm => ImageKind::Loader,
    }
}

pub(super) fn container_facts(c: &FlashFile, format: &str) -> ContainerFacts {
    let m = &c.model;
    let mut records: BTreeMap<String, u32> = BTreeMap::new();
    for r in m.records() {
        let n = records.entry(format!("{:02X}", r.ty)).or_insert(0);
        *n = n.saturating_add(1);
    }
    ContainerFacts {
        format: format.to_owned(),
        role: String::from(m.role.name()),
        c2: m.token_value(0xC2).map(text),
        c3: m.token_values(0xC3).map(text).collect(),
        asic_ids: m.asic_ids().into_iter().map(id4).collect(),
        records,
        spaces: m
            .spaces
            .views
            .iter()
            .map(|v| SpaceFacts {
                id: v.id.to_string(),
                base: v.base,
                len: v.len,
                data: v.data_len(),
                runs: u32::try_from(v.runs.len()).unwrap_or(u32::MAX),
            })
            .collect(),
        erase: m
            .erase_areas()
            .into_iter()
            .map(|(a, z)| [u64::from(a), u64::from(z)])
            .collect(),
    }
}
