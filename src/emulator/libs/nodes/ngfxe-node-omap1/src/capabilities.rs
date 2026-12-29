// SPDX-License-Identifier: MPL-2.0

//! What this node crate models, as tables. `ngfxe-assembly`'s `tests/capabilities.rs` holds the `upp-omap1` family's
//! `Capabilities` to them, beside `ngfxe-node-upp`'s for the family's modem.

use ngfxe_desc::{CoreKind, DspKind, Endian, MegacellKind, SocKind};

/// The SoC line this crate builds.
pub const LINE: SocKind = SocKind::Omap1;

/// The dies whose blocks this crate's map holds, by `SiliconRev` id: the 9500's OMAP1510.
pub const REVISIONS: &[&str] = &["omap1510-helen1-v1"];

/// The MPU's core: TI's TI925T, little-endian (`ngfxe-cpu-arm`'s `Ti925tPagesLe`).
pub const CORES: &[(CoreKind, Endian)] = &[(CoreKind::Ti925t, Endian::Le)];

/// The DSP's megacell ([`crate::dsp`]).
pub const MEGACELLS: &[MegacellKind] = &[MegacellKind::OmapSubsystem];

/// The DSP's core, run by `ngfxe-cpu-c55x` ([`crate::dsp_run`]).
pub const DSPS: &[DspKind] = &[DspKind::Lead3Ph3];

/// The part models a board's part names and the builder answers: the DiskOnChip, the codec, the amplifier behind it,
/// the keyboard's controller, the touch screen's, the Bluetooth chip, the wireless network's controller, and
/// the displays of the 9500 and the 7710, whose builder ([`crate::screens`]) takes any of its three kinds.
pub const MODELS: &[&str] = &[
    ngfxe_part_mem::docg3::MODEL_KEY,
    ngfxe_part_audio::aic23b::MODEL_KEY,
    ngfxe_part_audio::lm4855::MODEL_KEY,
    ngfxe_part_input::cop8::MODEL_KEY,
    ngfxe_part_input::tsc2046::MODEL_KEY,
    ngfxe_part_wireless::bc213143a::UART_MODEL_KEY,
    ngfxe_part_wireless::bc213143a::BC3_MODEL_KEY,
    ngfxe_part_wireless::tnetw::MODEL_KEY,
    "4850839",
    "4850371",
    "amazon",
];

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::*;

    /// The tables name the die the family's part literals describe, and its cores.
    #[test]
    fn the_tables_name_the_die_and_its_cores() {
        let die = &ngfxe_parts::omap1::HELEN1_OMAP1510;
        assert_eq!((die.soc, REVISIONS), (LINE, &[die.id][..]));
        let cores: Vec<_> = die
            .cores
            .iter()
            .map(|c| (c.kind.value().unwrap(), c.endian.value().unwrap()))
            .collect();
        assert_eq!(cores, CORES);
        let dsps: Vec<_> = die.dsps.iter().map(|d| d.kind.value().unwrap()).collect();
        assert_eq!(dsps, DSPS);
    }
}
