// SPDX-License-Identifier: MPL-2.0

//! What this node crate models, as tables. The `upp` family declares the same as its `Capabilities`
//! (`ngfxe-products-upp`), which the catalogue judges every board against; `ngfxe-assembly`'s `tests/capabilities.rs`
//! holds the two equal. [`board::board_facts`](crate::board::board_facts) refuses a die of the line without a revision
//! row (a UPP4M, a UPP8M v6, a UPPCosto).

use alloc::vec::Vec;

use ngfxe_desc::{Band, CompanionLineage, CoreKind, DspInterface, DspKind, Endian, MegacellKind, SocKind};
use ngfxe_part_rf::Band as RfBand;
use ngfxe_pmic_uem::Backend;

/// The SoC line this crate builds.
pub const LINE: SocKind = SocKind::Upp;

/// The dies the node's blocks were built and checked against, by `SiliconRev` id. `upp8m-v3.5-pbga173` (the 3220's) is
/// v3.5's die in its 173-ball package, `upp8m-v3.5-lf` (the 7710's) the same without lead in its 144-ball one;
/// `upp8m-v4.3-pbga173` (the 6020's) runs on v3.5's blocks, as one image serves both. The UPP2M has the UPP8M's blocks
/// at the UPP8M's addresses, by its firmware's own table of them (`docs/architecture/families/upp.md#the-upp2m`).
pub const REVISIONS: &[&str] = &[
    "upp8m-v3.01b2",
    "upp8m-v3.5",
    "upp8m-v2.2",
    "upp8m-v3.5-pbga173",
    "upp8m-v3.5-lf",
    "upp8m-v1.1",
    "upp8m-v4.3-pbga173",
    "upp2m-v1.0",
    "upp2m-v2",
];

/// The MCU core: `ngfxe-cpu-arm`'s ARM7TDMI, big-endian.
pub const CORES: &[(CoreKind, Endian)] = &[(CoreKind::Arm7tdmi, Endian::Be32)];

/// The DSP megacell (`ngfxe-ip-lead3`).
pub const MEGACELLS: &[MegacellKind] = &[MegacellKind::Lead3];

/// The DSP core LLE mode runs: `ngfxe-cpu-c55x`'s Lead3 phase 2+.
pub const DSPS: &[DspKind] = &[DspKind::Lead3];

/// The stand-in in its DSP slot: `ngfxe-dsp-hle-mdi`, at the MDI ([`crate::slot`]).
pub const STAND_INS: &[(SocKind, DspInterface)] = &[(SocKind::Upp, DspInterface::Mdi)];

/// The companion lineage (`ngfxe-pmic-uem`).
pub const COMPANIONS: &[CompanionLineage] = &[CompanionLineage::Uem];

/// The line whose battery pack it runs as a cell that starts at a given charge (`ngfxe-part-power`'s `Battery`, by
/// [`UppOptions::battery_permille`](crate::config::UppOptions::battery_permille)).
pub const BATTERY_CHARGE: &[SocKind] = &[LINE];

/// Whether this crate has a revision row for the die `id`.
#[must_use]
pub fn has_revision(id: &str) -> bool {
    REVISIONS.contains(&id)
}

/// The key a loudspeaker amplifier's part names: the board's amplifier point takes any amplifier part
/// (`board::parts::speaker_amp`).
const AMPLIFIER: &str = "amplifier";

/// The part models its builder resolves, by key: the companion's register models, panels, camera accelerators, the RF
/// dies (`ngfxe_part_rf::MODEL_KEYS`, LLE mode only), the compass (MagIC), the current gauge (ZOCUS), a loudspeaker
/// amplifier on a GenIO line (any amplifier part at a board's amplifier point: the mix plays at its level while the
/// line is high) and the amplifier of a stereo headset (the LM4855).
#[must_use]
pub fn model_keys() -> Vec<&'static str> {
    let mut keys: Vec<&'static str> = Backend::ALL.iter().map(|b| b.model_key()).collect();
    keys.extend(ngfxe_part_display::panel::PANELS.iter().map(|p| p.name));
    keys.extend(ngfxe_part_camera::CAM_PARTS.iter().map(|p| p.id));
    keys.extend(ngfxe_part_rf::MODEL_KEYS);
    keys.push(ngfxe_part_sensor::MODEL_KEY);
    keys.push(ngfxe_part_power::zocus::MODEL_KEY);
    keys.push(AMPLIFIER);
    keys.push(ngfxe_part_audio::lm4855::MODEL_KEY);
    keys
}

/// The bands an RF die's band covers: its 900 band covers both GSM 900s.
const fn covers(band: RfBand) -> &'static [Band] {
    match band {
        RfBand::Gsm900 => &[Band::Pgsm900, Band::Egsm900],
        RfBand::Dcs1800 => &[Band::Dcs1800],
        RfBand::Pcs1900 => &[Band::Pcs1900],
    }
}

/// The bands the RF dies' models tune.
const RF_BANDS: [RfBand; 3] = [RfBand::Gsm900, RfBand::Dcs1800, RfBand::Pcs1900];

/// The bands its radio models tune.
#[must_use]
pub fn bands() -> Vec<Band> {
    RF_BANDS.iter().flat_map(|b| covers(*b)).copied().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each listed key resolves, and every registered die of the line has its row.
    #[test]
    fn every_listed_key_resolves_and_every_registered_die_has_its_row() {
        let keys = model_keys();
        assert!(keys.contains(&"uemk-edge") && keys.contains(&"helgo"), "{keys:?}");
        for k in &keys {
            let answered = Backend::from_model_key(k).is_some()
                || ngfxe_part_display::panel::panel_by_name(k).is_some()
                || ngfxe_part_camera::cam_part(k).is_some()
                || ngfxe_part_rf::MODEL_KEYS.contains(k)
                || *k == ngfxe_part_sensor::MODEL_KEY
                || *k == ngfxe_part_power::zocus::MODEL_KEY
                || *k == AMPLIFIER
                || *k == ngfxe_part_audio::lm4855::MODEL_KEY;
            assert!(answered, "{k}");
        }
        for s in ngfxe_catalogue::CATALOGUE.silicon_revs() {
            assert!(s.soc != LINE || has_revision(s.id), "{}", s.id);
        }
        assert_eq!(bands().len(), 4);
    }
}
