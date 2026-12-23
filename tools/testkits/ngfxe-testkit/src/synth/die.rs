// SPDX-License-Identifier: MPL-2.0

//! The parts of the synthetic DCT-4 die the tools' tests share: a 128 KiB MCU image with a banner, its PMM tables of
//! one device and its checksum closed ([`mcu`]), a language pack ([`ppm`]), the `.pm` text of two records ([`PM`]),
//! the image's flash runs with the per-unit hole left out ([`RUNS`]), the erase areas of the image and of the window
//! ([`MCU_AREAS`], [`PPM_AREAS`]) and the window's base ([`WINDOW_BASE`]) — and the family-B installer whose
//! InstallShield set carries the image and the pack ([`installer`]). [`enciphered`] makes the two flash files of a
//! build that keeps its pack enciphered under its image's key; [`enciphered_main`] and [`data_file`] make those of a
//! build that states any version of any phone.
//!
//! The kit builds the parts and stops there: the 16 MiB die is the static die the code under test assembles of them
//! (`ngfxe-fw-write`'s `die`, through the facade where a test stands above it), which the kit never links (the
//! tools-track rule). A test hands the parts to it in a dozen lines of its own and holds the die to [`DIE_SHA256`].
//!
//! Validated by: the parts' builders ([`super::mcu`], [`super::pmm`], [`super::ppm`], [`super::isc`],
//! [`super::launcher`]) name their measurements; this module adds no layout of its own. Its test holds the parts'
//! digests, so a builder's change that moves a fixture is seen here first.

use core::ops::Range;

use super::crypt::encrypt;
use super::isc::{IsFile, IsSetSpec, build as build_set};
use super::launcher::installer_b;
use super::mcu::{BASE, McuSpec, image};
use super::phoenix::{container, records_from_image, typical_mcu_tokens};
use super::pmm::{TablesSpec, lay_tables};
use super::ppm::{ChunkSpec, SubSpec, WindowSpec, window};
use crate::reference::mcu_checksum;

/// The image's length.
const MCU_LEN: usize = 0x2_0000;

/// The CPU address the window is laid at (the image's header names it at `+0x8C`).
pub const WINDOW_BASE: u32 = 0x0180_0000;

/// The image's flash runs: all of it but the per-unit hole (`+0x2C..+0x64`), which a flash file never carries.
pub const RUNS: [Range<u32>; 2] = [BASE..BASE + 0x2C, BASE + 0x64..BASE + MCU_LEN as u32];

/// The erase areas an MCU container of this image would name, inclusive.
pub const MCU_AREAS: [(u32, u32); 2] = [(0x0100_0000, 0x0100_FFFF), (0x0101_0000, 0x017F_FFFF)];

/// The erase area a window's container would name, inclusive.
pub const PPM_AREAS: [(u32, u32); 1] = [(WINDOW_BASE, 0x019F_FFFF)];

/// A `.pm` of two records: area 3's record 0 (`abc`) and area 1's record 0 (`q`).
pub const PM: &[u8] = b"[3]\r\n0=616263\r\n[1]\r\n0=71\r\n";

/// The SHA-256 of the 16 MiB die these parts assemble to, the window at [`WINDOW_BASE`] and a PMM of [`PM`]'s two
/// records: every test that assembles it holds its copy to this.
pub const DIE_SHA256: &str = "edfeffaf6e5991fb77b33015972383d41107d6290ab2136b77764eef3347bce3";

/// The synthetic MCU image: 128 KiB, a banner, the PMM tables of one device, its checksum closed.
#[must_use]
pub fn mcu() -> Vec<u8> {
    let mut img = image(&McuSpec {
        len: MCU_LEN,
        banner: Some((0x3000, "V z9.99\n01-01-01\nZZ-0\n(c) Test".into())),
        ..McuSpec::typical(21)
    });
    let _ = lay_tables(&mut img, 0x8000, &TablesSpec::one_device(80));
    let sum = mcu_checksum(&img);
    img[0x26..0x28].copy_from_slice(&sum.to_be_bytes());
    img
}

/// The synthetic language pack: one `TEXT` chunk with one sub-block.
#[must_use]
pub fn ppm() -> Vec<u8> {
    window(&ppm_spec())
}

/// [`ppm`]'s pack of the letters `letter` (two at most), its banner stating `version` (`9.98`) of the type designator
/// `product`.
#[must_use]
pub fn ppm_of(version: &str, product: &str, letter: &str) -> Vec<u8> {
    let mut letters = [0u8; 4];
    for (to, from) in letters.iter_mut().zip(letter.bytes().take(2)) {
        *to = from;
    }
    window(&WindowSpec {
        banner: format!("V {version}\n01-01-01\n{product}\n(c) Test").into_bytes(),
        letter: letters,
        ..ppm_spec()
    })
}

/// A Series 30 package's NAI file in plaintext, for the language pack of letters `letters`: its `LIST` of one `NIFF`
/// chunk of no meaning and the `VERS` chunk that states `version` (`9.98`) of the type designator `product` and the
/// letters.
#[must_use]
pub fn nai_of(version: &str, product: &str, letters: &str) -> Vec<u8> {
    let chunk = |name: &[u8; 4], body: &[u8]| [&name[..], &(body.len() as u32).to_be_bytes(), body].concat();
    let code: Vec<u8> = letters.bytes().cycle().take(0x400).collect();
    let states = format!("V {version}\\n01-01-01\\n{product}\\n(c) Test\\nN0000\\n{letters}\0");
    chunk(
        b"LIST",
        &[
            &b"NAI\0"[..],
            &chunk(b"NIFF", &code),
            &chunk(b"VERS", states.as_bytes()),
        ]
        .concat(),
    )
}

fn ppm_spec() -> WindowSpec {
    WindowSpec::ppm(vec![ChunkSpec::new(
        b"TEXT",
        b"ABC0101",
        vec![SubSpec {
            id: 1,
            name: *b"ENGL",
            flags: [0x80, 0, 0, 0],
            body: b"\0h\0i".to_vec(),
        }],
    )])
}

/// The range the header of [`enciphered`]'s image has the phone read in the clear: not its pack's.
pub const CLEAR: (u32, u32) = (0x0167_0000, 0x0180_0000);

/// Where [`enciphered`] lays a pack apart from its image: below [`CLEAR`].
pub const ENCIPHERED_BASE: u32 = 0x0158_0000;

/// The first address after [`enciphered`]'s image: inside an erase block.
pub const ENCIPHERED_IMAGE_END: u32 = BASE + MCU_LEN as u32 + 0x5000;

/// The flash files of a build that keeps its pack enciphered, its main image's and the pack's: the pack `window` under
/// the image's own `key`, at [`ENCIPHERED_BASE`] (the 8310's form), or `shared`: from the erase block the image ends
/// in, the image's bytes of that block once more and then the window (the 2300's form).
#[must_use]
pub fn enciphered(window: &[u8], key: u16, shared: bool) -> (Vec<u8>, Vec<u8>) {
    let plain = enciphered_image("z9.99", "ZZ-0");
    let (at, pack) = if shared {
        let at = ENCIPHERED_IMAGE_END & !0xFFFF;
        (at, [&plain[(at - BASE) as usize..], window].concat())
    } else {
        (ENCIPHERED_BASE, window.to_vec())
    };
    (main_file(plain, key), data_file(&pack, key, at))
}

/// The main image's flash file of a build that states `version` (`9.98`) of the type designator `product` and keeps its
/// data files enciphered under `key` ([`data_file`]).
#[must_use]
pub fn enciphered_main(version: &str, product: &str, key: u16) -> Vec<u8> {
    main_file(enciphered_image(version, product), key)
}

/// The flash file of `plain`, a data file of a build that keeps them enciphered under `key`: laid at `at`, which its
/// main image does not have the phone read in the clear ([`CLEAR`]).
#[must_use]
pub fn data_file(plain: &[u8], key: u16, at: u32) -> Vec<u8> {
    flash_file(at, plain.to_vec(), key, 0, at | 0xF_FFFF, None)
}

/// [`enciphered`]'s image in plaintext, its banner stating `version` of `product`.
fn enciphered_image(version: &str, product: &str) -> Vec<u8> {
    image(&McuSpec {
        len: (ENCIPHERED_IMAGE_END - BASE) as usize,
        ppm_window: CLEAR,
        banner: Some((0x3000, format!("V {version}\n01-01-01\n{product}\n(c) Test"))),
        ..McuSpec::typical(22)
    })
}

/// The main image `plain`'s flash file under `key`, the per-unit hole left out.
fn main_file(plain: Vec<u8>, key: u16) -> Vec<u8> {
    let per_unit = BASE + 0x2C..BASE + 0x64;
    flash_file(BASE, plain, key, 0x84, ENCIPHERED_BASE - 1, Some(per_unit))
}

/// `bytes` at `base`, enciphered under `key` from offset `from`, in a flash file whose erase area ends at `end`.
fn flash_file(base: u32, mut bytes: Vec<u8>, key: u16, from: usize, end: u32, hole: Option<Range<u32>>) -> Vec<u8> {
    encrypt(&mut bytes, base, key, from, &[]);
    container(
        0xA2,
        &typical_mcu_tokens(&[(base, end)]),
        &records_from_image(base, &bytes, 0x4000, hole.as_slice()),
    )
}

/// A family-B installer whose set holds `mcu.bin` ([`mcu`]), `lang.ppm` ([`ppm`]) and `readme.txt` under its root.
#[must_use]
pub fn installer() -> Vec<u8> {
    let set = build_set(&IsSetSpec::new(
        &[""],
        vec![
            IsFile::new("readme.txt", 0, b"a synthetic package\r\n".to_vec(), false),
            IsFile::new("mcu.bin", 0, mcu(), true),
            IsFile::new("lang.ppm", 0, ppm(), true),
        ],
    ));
    installer_b(&set).bytes
}

#[cfg(test)]
mod tests {
    use ngfxe_digest::sha256_hex;

    use super::{MCU_AREAS, MCU_LEN, PPM_AREAS, RUNS, WINDOW_BASE, installer, mcu, ppm};

    /// The fixtures' bytes are pinned: a change to them moves every test that lays the die.
    #[test]
    fn the_parts_are_what_they_were() {
        let m = mcu();
        assert_eq!(m.len(), MCU_LEN);
        assert_eq!(
            sha256_hex(&m).to_string(),
            "4aa52136c85a8c6154ffcd9d107092a9f1865f622ef6a9f93c7c8a8643c70fab"
        );
        assert_eq!(
            sha256_hex(&ppm()).to_string(),
            "296c746b2bc207883300cd3b0ae03724752813599f34615317ec69d9517386cf"
        );
        assert_eq!(
            sha256_hex(&installer()).to_string(),
            "5f46e502162727fb59937beaa920d431ab0833b565f3dced3e84ca634a277d70"
        );
        // the header's window base is the base the window's areas start at; the runs leave the hole out
        assert_eq!(m[0x8C..0x90], WINDOW_BASE.to_be_bytes());
        assert_eq!(PPM_AREAS[0].0, WINDOW_BASE);
        assert_eq!(
            (RUNS[0].end, RUNS[1].start),
            (MCU_AREAS[0].0 + 0x2C, MCU_AREAS[0].0 + 0x64)
        );
    }
}
