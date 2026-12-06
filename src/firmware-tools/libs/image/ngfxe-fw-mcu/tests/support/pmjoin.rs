// SPDX-License-Identifier: MPL-2.0

//! The reference tools' check of a Phoenix `.pm` restore template against a PM record-type directory
//! (`ngfxe_fw_mcu::pmdir`): the identity map `.pm [area]/index == PM record id/sub-index`, violated when the image has
//! no such id, its capacity (count A, else count B) is below the highest index + 1, or its quota is below the area's
//! bytes. It measures the reference's join; the PMM writer's own rule is `ngfxe_fw_write::pmm`'s, with its own
//! outcomes. Reading the `.pm` text is `ngfxe-fmt-pm`'s business; [`join`] takes the areas as plain numbers. Used by
//! `pmdir.rs` and `pmdir_corpus.rs`.

use std::collections::BTreeMap;

use ngfxe_fw_mcu::pmdir::PmDirectory;

/// A `.pm` file's area sizes as [`join`] reads them: per area (`[n]`), per record index, the payload's length in bytes
/// (the PMM writer's `PmAreas` holds the payloads themselves).
pub(crate) type PmAreaSizes = BTreeMap<u32, BTreeMap<u32, usize>>;

/// A violation of the identity map.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Violation {
    /// The image has no PM record id `area`.
    NoSuchId {
        /// The `.pm` area.
        area: u32,
    },
    /// The record's capacity is below the area's highest index + 1.
    Capacity {
        /// The `.pm` area.
        area: u32,
        /// Count A, else count B.
        capacity: u16,
        /// The highest index + 1.
        need: u64,
    },
    /// The record's quota is below the area's bytes.
    Quota {
        /// The `.pm` area.
        area: u32,
        /// The descriptor's quota.
        quota: u32,
        /// The area's payload bytes.
        bytes: u64,
    },
}

/// What [`join`] finds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Join {
    /// The violations, in area order.
    pub(crate) violations: Vec<Violation>,
    /// The areas whose capacity equals both their highest index + 1 and their record count: `(area, capacity)`.
    pub(crate) exact: Vec<(u32, u16)>,
}

/// Tests the identity map `.pm [area]/index == PM record id/sub-index` of `areas` against `dir`, rule for rule as the
/// reference tools' join. An area with no records demands nothing (the reference tool raises on it: `max()` of an empty
/// sequence).
pub(crate) fn join(dir: &PmDirectory, areas: &PmAreaSizes) -> Join {
    let mut out = Join::default();
    for (&area, recs) in areas {
        let Some(d) = u16::try_from(area).ok().and_then(|id| dir.get(id)) else {
            out.violations.push(Violation::NoSuchId { area });
            continue;
        };
        let capacity = d.capacity();
        let need = recs.keys().next_back().map_or(0, |&m| u64::from(m).saturating_add(1));
        let bytes = recs
            .values()
            .fold(0u64, |a, &n| a.saturating_add(u64::try_from(n).unwrap_or(u64::MAX)));
        if u64::from(capacity) < need {
            out.violations.push(Violation::Capacity { area, capacity, need });
        } else if u64::from(d.quota) < bytes {
            out.violations.push(Violation::Quota {
                area,
                quota: d.quota,
                bytes,
            });
        } else if u64::from(capacity) == need && Ok(need) == u64::try_from(recs.len()) {
            out.exact.push((area, capacity));
        }
    }
    out
}
