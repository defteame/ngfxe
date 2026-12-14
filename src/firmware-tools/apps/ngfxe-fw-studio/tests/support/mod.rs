// SPDX-License-Identifier: MPL-2.0

//! The studio's fixtures (`ngfxe-testkit`'s builders, never cut from firmware), for its checks and the
//! example that writes them for a hand-run of the page: a 16 MiB DCT-4 die — the kit's MCU image with its PMM tables
//! and banner, its language pack at `+0x8C`, a PMM of two records (`synth::die`'s parts), assembled by the facade as
//! `ngfxe-fw-write`'s own tests assemble one — and the kit's family-B installer whose InstallShield set carries the
//! MCU image, the window and a text file. And a made phone's flash image, as its factory left it and with a person's files
//! on it, whose names all hold one word ([`NAME`]), and one read off the chip, its MCU stored scrambled. An opener
//! serves them by name.

#![allow(dead_code)]

use std::sync::Arc;

use ngfxe_bytes::Memory;
use ngfxe_fw_core::Error;
use ngfxe_fw_facade::die::{DieSize, DieSpec, McuInput, UnitData, WindowInput, WindowMode};
use ngfxe_fw_facade::rpc::{Opened, Opener};
use ngfxe_fw_proto::RootSpec;
pub(crate) use ngfxe_testkit::synth::album::GIF;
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

/// What every name of the made phone's person holds, and nothing else.
pub(crate) const NAME: &str = "Zanzibar";

/// A phone's flash image: one picture it came with, and where `person` a person's picture and message.
#[must_use]
pub(crate) fn phone(person: bool) -> Vec<u8> {
    use ngfxe_testkit::synth::phone::{FileSpec, PhoneSpec, phone};
    use ngfxe_testkit::synth::pmm::{RecSpec, object};
    let mut files = vec![FileSpec::new("Gallery/Graphics/Sun.gif", 0x2_0005, GIF)];
    if person {
        files.push(FileSpec::new(
            "Gallery/Images/Zanzibar.gif",
            0x2_0005,
            &[GIF, b"Zanzibar"].concat(),
        ));
        files.push(FileSpec {
            record: 19,
            ..FileSpec::new("Messages/INBOX/19+15550100Zanzibar", 1, b"\x8C\x84Zanzibar")
        });
    }
    // what a person deleted, and an older copy of the picture
    let records = if person {
        let dead = |status, id, sub, payload: &[u8]| RecSpec {
            status,
            ..RecSpec::live(id, sub, payload)
        };
        let gone = object("Zanzibar gone.gif", 0x2_0005, 0x1_0001, GIF.len() as u32, 90, &[]);
        vec![
            dead(0xCF30, 157, 200, &gone),
            dead(0xCF30, 158, 90, GIF),
            dead(0xCC30, 158, 2, &GIF[..20]),
        ]
    } else {
        Vec::new()
    };
    phone(&PhoneSpec {
        files,
        records,
        ..PhoneSpec::default()
    })
    .die
}

/// A phone's flash image with its language pack and a person's picture, as the chip stores it and read off the chip:
/// its MCU's span enciphered from `+0x84` by the kit's reference cipher.
#[must_use]
pub(crate) fn read_off_the_chip() -> Vec<u8> {
    use ngfxe_testkit::synth::phone::{FileSpec, PhoneSpec, phone};
    let mut nor = phone(&PhoneSpec {
        files: vec![FileSpec::new("Gallery/Images/Zanzibar.gif", 0x2_0005, GIF)],
        window: ppm(),
        ..PhoneSpec::default()
    })
    .die;
    let end = u32::from_be_bytes([nor[0xFC], nor[0xFD], nor[0xFE], nor[0xFF]]);
    let span = (end - BASE + 1) as usize;
    ngfxe_testkit::synth::crypt::encrypt(&mut nor[..span], BASE, 0x51C3, 0x84, &[]);
    nor
}

/// Serves named in-memory files as roots (a host path names them).
pub(crate) struct Files(pub(crate) Vec<(String, Arc<Vec<u8>>)>);

impl Files {
    /// The die as `synthetic.nor`, the installer as `synthetic.exe`, a person's phone as `phone.nor`, a phone as its
    /// factory left it as `factory.nor` and a phone read off the chip as `read.bin`.
    #[must_use]
    pub(crate) fn standard() -> Files {
        Files(vec![
            ("synthetic.nor".to_owned(), Arc::new(die())),
            ("synthetic.exe".to_owned(), Arc::new(installer())),
            ("phone.nor".to_owned(), Arc::new(phone(true))),
            ("factory.nor".to_owned(), Arc::new(phone(false))),
            ("read.bin".to_owned(), Arc::new(read_off_the_chip())),
        ])
    }
}

impl Opener for Files {
    fn open(&self, root: &RootSpec) -> Result<Opened, Error> {
        let RootSpec::HostPath { path } = root else {
            return Err(Error::NotFound);
        };
        let (name, b) = self.0.iter().find(|(n, _)| n == path).ok_or(Error::NotFound)?;
        Ok(Opened {
            source: Memory::source(b.to_vec()),
            name: name.clone(),
        })
    }
}
