// SPDX-License-Identifier: MPL-2.0

//! The synthetic 16 MiB DCT-4 die the tools' trials use, with no firmware byte: the test kit's parts assembled by the
//! facade.
//!
//! The studio's tests (`src/firmware-tools/apps/ngfxe-fw-studio/tests/support/mod.rs`) and the facade's RPC test
//! (`src/firmware-tools/libs/facade/ngfxe-fw-facade/tests/rpc.rs`) assemble the same die from copies of this code: the
//! kit never links the code under test, and no test crate reaches all three. A test beside each copy holds it to the
//! kit's `DIE_SHA256`.

use ngfxe_fw_facade::die::{DieSize, DieSpec, McuInput, UnitData, WindowInput, WindowMode};
use ngfxe_testkit::synth::die::{MCU_AREAS, PM, PPM_AREAS, RUNS, WINDOW_BASE, mcu, ppm};
use ngfxe_testkit::synth::mcu::BASE;

/// The die: the static die of the kit's MCU image, its window at `0x01800000`, a PMM of two records.
///
/// # Panics
/// When the facade refuses the kit's parts: a broken fixture or a broken writer.
#[must_use]
pub fn die() -> Vec<u8> {
    let (m, w) = (mcu(), ppm());
    let p =
        ngfxe_fw_facade::pm::import(&m, &ngfxe_fw_facade::pm::read(PM), &Default::default()).expect("the PMM imports");
    let spec = DieSpec {
        base: BASE,
        size: DieSize::Auto,
        mcu: McuInput {
            plain: &m,
            runs: Some(&RUNS),
            erase_areas: Some(&MCU_AREAS),
        },
        window: Some(WindowInput {
            bytes: &w,
            base: WINDOW_BASE,
            erase_areas: Some(&PPM_AREAS),
            mode: WindowMode::Ppm,
        }),
        pmm: Some(&p),
        unit: UnitData::default(),
        blobs: &[],
    };
    ngfxe_fw_facade::die::assemble(&spec).expect("the die assembles").image
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_die_is_the_one_the_kit_pins() {
        let digest = ngfxe_digest::sha256_hex(&super::die()).to_string();
        assert_eq!(digest, ngfxe_testkit::synth::die::DIE_SHA256);
    }
}
