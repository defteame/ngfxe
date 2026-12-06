// SPDX-License-Identifier: MPL-2.0

//! The studio's fixtures (`ngfxe-testkit`'s builders, never cut from firmware), for its checks and the
//! example that writes them for a hand-run of the page: a 16 MiB DCT-4 die — the kit's MCU image with its PMM tables
//! and banner, its language pack at `+0x8C`, a PMM of two records (`synth::die`'s parts), assembled by the facade as
//! `ngfxe-fw-write`'s own tests assemble one — and the kit's family-B installer whose InstallShield set carries the
//! MCU image, the window and a text file. An opener serves them by name.

#![allow(dead_code)]

use std::sync::Arc;

use ngfxe_bytes::{Memory, Source};
use ngfxe_fw_core::Error;
use ngfxe_fw_facade::die::{DieSize, DieSpec, McuInput, UnitData, WindowInput, WindowMode};
use ngfxe_fw_facade::rpc::Opener;
use ngfxe_fw_proto::RootSpec;
pub(crate) use ngfxe_testkit::synth::die::installer;
use ngfxe_testkit::synth::die::{MCU_AREAS, PM, PPM_AREAS, RUNS, WINDOW_BASE, mcu, ppm};
use ngfxe_testkit::synth::mcu::BASE;

/// The synthetic 16 MiB die (the static die of the kit's MCU image, its window at `0x01800000`, a PMM of two records).
/// The trials' `tests/src/synth_die.rs` and the facade's `tests/rpc.rs` assemble the same die, each a copy: the kit
/// never links the code under test, and no test crate reaches all three. Each is held to the kit's `DIE_SHA256`.
#[must_use]
pub(crate) fn die() -> Vec<u8> {
    let (m, w) = (mcu(), ppm());
    let p = ngfxe_fw_facade::pm::import(&m, &ngfxe_fw_facade::pm::read(PM), &Default::default()).unwrap();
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
    ngfxe_fw_facade::die::assemble(&spec).unwrap().image
}

#[test]
fn the_die_is_the_one_the_kit_pins() {
    let digest = ngfxe_digest::sha256_hex(&die()).to_string();
    assert_eq!(digest, ngfxe_testkit::synth::die::DIE_SHA256);
}

/// Serves named in-memory files as roots (a host path names them).
pub(crate) struct Files(pub(crate) Vec<(String, Arc<Vec<u8>>)>);

impl Files {
    /// The die as `synthetic.nor` and the installer as `synthetic.exe`.
    #[must_use]
    pub(crate) fn standard() -> Files {
        Files(vec![
            ("synthetic.nor".to_owned(), Arc::new(die())),
            ("synthetic.exe".to_owned(), Arc::new(installer())),
        ])
    }
}

impl Opener for Files {
    fn open(&self, root: &RootSpec) -> Result<(Source, String), Error> {
        let RootSpec::HostPath { path } = root else {
            return Err(Error::NotFound);
        };
        let (name, b) = self.0.iter().find(|(n, _)| n == path).ok_or(Error::NotFound)?;
        Ok((Memory::source(b.to_vec()), name.clone()))
    }
}
