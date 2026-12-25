// SPDX-License-Identifier: MPL-2.0

//! What this node crate models, as tables. `ngfxe-assembly`'s `tests/capabilities.rs` holds them equal to the `wd2`
//! family's `Capabilities` (`ngfxe-products-wd2`). The tables say what the machine is built around; the machine runs
//! the boot code and the kernel's start, and in LLE mode the DSP's own code (`crate::node`, `crate::dsp`).

use ngfxe_desc::{CompanionLineage, CoreKind, DspKind, Endian, MegacellKind, SocKind};
use ngfxe_part_display::dcs16::DCS16_PANELS;

/// The SoC line this crate builds.
pub const LINE: SocKind = SocKind::Wd2;

/// The dies this crate has a revision row for, by `SiliconRev` id: UPP_WD2 v3.2E, the die whose SoC table
/// [`crate::map`] holds.
pub const REVISIONS: &[&str] = &["upp-wd2-v3.2e"];

/// The MCU's core: TI's TI915T, little-endian (`ngfxe-cpu-arm`'s `Ti915tLe`).
pub const CORES: &[(CoreKind, Endian)] = &[(CoreKind::Ti915t, Endian::Le)];

/// The DSP megacell it composes: `ngfxe-ip-lead3`'s, once.
pub const MEGACELLS: &[MegacellKind] = &[MegacellKind::Lead3];

/// The DSP cores the row declares: none (nor a stand-in); its DSP runs its own code.
pub const DSPS: &[DspKind] = &[];

/// The companion lineage of its PMIC model, `ngfxe-pmic-uem`.
pub const COMPANIONS: &[CompanionLineage] = &[CompanionLineage::Uem];

/// The line whose battery pack it runs as a cell that starts at a given charge ([`crate::battery`], by
/// [`Wd2Options::battery_permille`](crate::Wd2Options::battery_permille)).
pub const BATTERY_CHARGE: &[SocKind] = &[LINE];

/// The UEME v2.0 uses the UEMEK register model. The UEMK v4.4 has no second register bank.
pub const COMPANION_MODELS: &[&str] = &[
    ngfxe_pmic_uem::Backend::Uemek.model_key(),
    ngfxe_pmic_uem::Backend::UemkEdge.model_key(),
];

/// The current gauge's register model (`ngfxe-part-power`'s ZOCUS), beside the power chip on the CBUS.
pub const GAUGE_MODEL: &str = ngfxe_part_power::zocus::MODEL_KEY;

/// The Bluetooth module on the CBUS (`ngfxe-part-wireless`'s LRB-5).
pub const BLUETOOTH_MODEL: &str = ngfxe_part_wireless::lrb5::MODEL_KEY;

/// A loudspeaker's amplifier behind the power chip's HF output, on while its GenIO line is high.
pub const AMPLIFIER_MODEL: &str = "amplifier";

/// The Bluetooth chip on the accessory interface's third port (`ngfxe-part-wireless`'s BlueCore2).
pub const BLUETOOTH_UART_MODEL: &str = ngfxe_part_wireless::bluecore2::MODEL_KEY;

/// The USB device controller on the flash bus (`ngfxe-part-usb`'s ISP1182).
pub const USB_MODEL: &str = ngfxe_part_usb::isp1182::MODEL_KEY;

/// The RF dies on the serial bus driven by the DSP.
pub const RF_MODELS: &[&str] = &[ngfxe_part_rf::helgo::MODEL_KEY, ngfxe_part_rf::mjoelner::MODEL_KEY];

/// Whether this crate has a revision row for the die `id`.
#[must_use]
pub fn has_revision(id: &str) -> bool {
    REVISIONS.contains(&id)
}

/// The part models the family's boards name: the power chip's, the gauge's, the Bluetooth modules', the USB
/// controller's, the loudspeaker amplifier's, the RF die's and the display port's panels ([`crate::panel`]).
pub fn model_keys() -> impl Iterator<Item = &'static str> {
    COMPANION_MODELS
        .iter()
        .copied()
        .chain([
            GAUGE_MODEL,
            BLUETOOTH_MODEL,
            BLUETOOTH_UART_MODEL,
            USB_MODEL,
            AMPLIFIER_MODEL,
        ])
        .chain(RF_MODELS.iter().copied())
        .chain(DCS16_PANELS.iter().map(|p| p.name))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every power chip and radio has a model for its key. Only the v3.2E die has a revision row.
    #[test]
    fn each_fitted_part_has_its_model() {
        for key in COMPANION_MODELS {
            assert_eq!(ngfxe_pmic_uem::Backend::from_model_key(key).unwrap().model_key(), *key);
        }
        for key in RF_MODELS {
            assert_eq!(ngfxe_part_rf::RfDie::of(key, 0).unwrap().model_key(), *key);
        }
        assert_eq!(model_keys().count(), 11);
        assert!(has_revision("upp-wd2-v3.2e") && !has_revision("upp-wd2-v3.2"));
    }

    /// The die's core is the one [`CORES`] names, and its identity as measured on a unit (the main id and the cache
    /// type, read whole) is the core variant's (`ngfxe-cpu-arm`'s `Ti915tIds`, which `Ti915tLe`'s CP15 answers): the
    /// die's facts and the variant cannot drift apart.
    #[test]
    fn the_die_s_identity_is_its_core_variant_s() {
        use ngfxe_cpu_arm::{Ti915tIds, TiIds};
        use ngfxe_desc::{CoreIds, MaskedU32};
        let die = &ngfxe_parts::wd2::UPP_WD2_V3_2E;
        assert!(has_revision(die.id));
        let [core] = die.cores else { panic!("one core") };
        assert_eq!(
            (core.kind.value(), core.endian.value()),
            (Some(CORES[0].0), Some(CORES[0].1))
        );
        let CoreIds::Cp15 { midr, ctr } = core.ids else {
            panic!("a TI915T carries CP15's identification registers")
        };
        assert_eq!(midr.value(), Some(MaskedU32::whole(Ti915tIds::MIDR)));
        assert_eq!(ctr.value(), Some(Some(Ti915tIds::CTR)));
    }
}
