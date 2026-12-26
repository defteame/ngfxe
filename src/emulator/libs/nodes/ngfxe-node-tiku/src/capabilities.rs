// SPDX-License-Identifier: MPL-2.0

//! What this node crate models, as tables. `ngfxe-assembly`'s `tests/capabilities.rs` holds them equal to the `tiku`
//! family's `Capabilities` (`ngfxe-products-tiku`).

use ngfxe_desc::{CompanionLineage, CoreKind, DspKind, Endian, MegacellKind, SocKind};
use ngfxe_part_display::panel::PARALLEL_PANELS;

/// The SoC line this crate builds.
pub const LINE: SocKind = SocKind::Tiku;

/// The dies this crate has a revision row for, by `SiliconRev` id.
pub const REVISIONS: &[&str] = &["tikuedge-v1.11"];

/// The MCU's core (`ngfxe-cpu-arm`).
pub const CORES: &[(CoreKind, Endian)] = &[(CoreKind::Ti925t, Endian::Le)];

/// The DSP megacell it composes: `ngfxe-ip-lead3`'s, twice.
pub const MEGACELLS: &[MegacellKind] = &[MegacellKind::Lead3];

/// The DSP cores the row declares: none (nor a stand-in), though LLE mode (`dsp-lle`) runs both.
pub const DSPS: &[DspKind] = &[];

/// The companion lineage of its PMIC model, `ngfxe-pmic-uem`.
pub const COMPANIONS: &[CompanionLineage] = &[CompanionLineage::Uem];

/// The line whose battery pack it runs as a cell that starts at a given charge (`crate::battery`, by
/// [`TikuOptions::battery_permille`](crate::TikuOptions::battery_permille)).
pub const BATTERY_CHARGE: &[SocKind] = &[LINE];

/// The UEME's register model.
pub const COMPANION_MODEL: &str = ngfxe_pmic_uem::Backend::Uemek.model_key();

/// The current gauge's register model.
pub const GAUGE_MODEL: &str = ngfxe_part_power::zocus::MODEL_KEY;

/// The RF die's register model (`ngfxe-part-rf`'s HELGO), on SCU's RF bus (`crate::radio`).
pub const RF_MODEL: &str = ngfxe_part_rf::helgo::MODEL_KEY;

/// The Bluetooth module's model (`ngfxe-part-wireless`'s BlueCore2 as the 6230's module has it), on the accessory
/// block's third port (`crate::bluetooth`).
pub const BLUETOOTH_MODEL: &str = ngfxe_part_wireless::bc213143a::MODEL_KEY;

/// Whether this crate has a revision row for the die `id`.
#[must_use]
pub fn has_revision(id: &str) -> bool {
    REVISIONS.contains(&id)
}

/// The part models the family's boards name.
pub fn model_keys() -> impl Iterator<Item = &'static str> {
    [COMPANION_MODEL, GAUGE_MODEL, RF_MODEL, BLUETOOTH_MODEL]
        .into_iter()
        .chain(PARALLEL_PANELS.iter().map(|p| p.name))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The companion's key names a backend of its model; six models in all; only the TIKUEDGE die has a revision row.
    #[test]
    fn the_companion_s_key_is_its_model_s() {
        assert!(ngfxe_pmic_uem::Backend::from_model_key(COMPANION_MODEL).is_some());
        assert_eq!(model_keys().count(), 6);
        assert!(has_revision("tikuedge-v1.11") && !has_revision("upp8m-v3.5"));
    }
}
