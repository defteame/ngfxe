// SPDX-License-Identifier: MPL-2.0

//! The DSP a phone runs with, as a launcher keeps and offers it: the page's choice
//! ([`DspMode`](ngfxe_app_proto::protocol::DspMode), kept per browser or in the desktop's `dsp.toml`, never in a
//! phone's options; the phone's own DSP code where none is kept), the DSPs offered, and the DSP translator profiles (a
//! phone folder's, its DSP program's and its factory's: [the warm start for every
//! phone](#the-warm-start-for-every-phone)). What a running phone's DSP is (whether this build has LLE mode, its words,
//! its artefacts' marks) is the session driver's (`ngfxe-app-driver`'s `dsp`).
//!
//! ## The warm start for every phone
//!
//! A session in LLE mode is handed every profile kept for its phone, back to back ([`warm_start`]: the translator reads
//! them as their union, each entry once), and its translator's profile is kept again in the first two places:
//!
//! | Profile | Where | Kept by |
//! |---|---|---|
//! | the phone's own | its folder's [`XLAT_PROFILE`] | its sessions |
//! | its DSP program's | [`PROGRAMS`]`/<the program's identity>.xlp` under the host's root ([`program_profile_of`]) | every session of every phone that runs that program — so a new phone of a firmware this host has run starts warm |
//! | its factory's | [`XLAT_PROFILE`] beside a die the factory made ([`factory_profile_of`]) | the factory, where a stage booted the DSP's own code translated |
//!
//! The program's identity is the census's and the catalogue's `CodeId` ([`program_of`]: the SHA-256 of the image's DSP
//! region), or, for a phone whose DSPs have a program each, its firmware's, read from the image the session starts from.
//! A profile names code addresses and the translator's keys: no
//! firmware byte, the process's work, never state; a stale one costs time, never exactness.

use ngfxe_emu_proto::factory;
use ngfxe_emu_proto::options::DspChoice;

/// What a launcher runs where nothing is kept, or what is kept is not offered: the phone's own DSP code
/// (`docs/architecture/processors-and-dsp.md#which-runs-by-default`'s launchers' row).
pub const DEFAULT: DspChoice = DspChoice::Lle;

/// The DSPs the launchers offer, in order: [`DEFAULT`], then the stand-in (the launcher's file, `native::dspfile`, the
/// desktop's `dsp.toml`), on every target.
#[must_use]
pub fn offered() -> [DspChoice; 2] {
    [DEFAULT, DspChoice::Hle]
}

/// The DSP translator profile a phone's folder keeps, also the file the factory leaves beside a die (the folder's
/// shape, `ngfxe_app_model::folder`).
pub use ngfxe_app_model::folder::XLAT_PROFILE;

/// Where a phone's folder `dir` keeps its DSP translator's profile ([`XLAT_PROFILE`]).
#[must_use]
pub fn xlat_profile_of(dir: &str) -> String {
    format!("{dir}/{XLAT_PROFILE}")
}

/// The folder of the profiles kept by DSP program, under a host's root: the browser's storage's root, the desktop's
/// data root.
pub const PROGRAMS: &str = "dsp-xlat";

/// The identity of the DSP program `image` holds (`ngfxe_fw_mcu::dsp::code::kept_id`: the SHA-256 of a DCT-4 image's DSP
/// region, or of the firmware's start where a phone's DSPs have a program each) as 64 lower-case hex digits; `None` for
/// an image that tells neither.
#[must_use]
pub fn program_of(image: &[u8]) -> Option<String> {
    ngfxe_fw_mcu::dsp::code::kept_id(image).map(|id| id.to_string())
}

/// Where the profile kept for the DSP program of identity `id` ([`program_of`]) lies under a host's root:
/// `dsp-xlat/<id>.xlp`.
#[must_use]
pub fn program_profile_of(id: &str) -> String {
    format!("{PROGRAMS}/{id}.xlp")
}

/// Where the factory left its profile beside the die `image` (a die cache's `<build>/r<N>/final.nor`), when it is one:
/// `<build>/r<N>/dsp-xlat.xlp`.
#[must_use]
pub fn factory_profile_of(image: &str) -> Option<String> {
    let (dir, name) = image.rsplit_once('/')?;
    let rev = factory::rev_number(dir.rsplit('/').next()?);
    (name == factory::DIE && rev.is_some()).then(|| format!("{dir}/{}", factory::PROFILE))
}

/// The warm start a session is given: the profiles kept for its phone, back to back, each whole (the translator reads
/// them as their union, `ngfxe-xlat-c55x`'s `parse_profiles`), only those with entries; `None` when none has any.
#[must_use]
pub fn warm_start<I: IntoIterator<Item = Vec<u8>>>(profiles: I) -> Option<Vec<u8>> {
    let mut out: Vec<u8> = Vec::new();
    for p in profiles {
        if profile_entries(&p).is_some_and(|n| n != 0) {
            out.extend_from_slice(&p);
        }
    }
    (!out.is_empty()).then_some(out)
}

/// A translator profile's entry count from its header (`XLP3`, or `XLPD` for a phone with several DSPs, then the count,
/// 32 bits little-endian); `None` for bytes that are not one. A copy of the translator's own headers
/// (`ngfxe_xlat_c55x::cache::profile_bytes`, `ngfxe_xlat_c55x::phone_profile`), which the shell may not link:
/// `tests/tests/copies.rs` holds them equal.
#[must_use]
pub fn profile_entries(bytes: &[u8]) -> Option<u32> {
    match bytes.get(..4)? {
        b"XLP3" | b"XLPD" => Some(u32::from_le_bytes(bytes.get(4..8)?.try_into().ok()?)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_translator_profile_is_kept_beside_the_phone_and_counted_by_its_header() {
        assert_eq!(xlat_profile_of("phones/my-phone"), "phones/my-phone/dsp-xlat.xlp");
        assert_eq!(profile_entries(b"XLP3\x05\0\0\0rest"), Some(5));
        assert_eq!(profile_entries(b"XLPD\x05\0\0\0rest"), Some(5));
        assert_eq!(profile_entries(b"XLP2\0\x01\0\0"), None);
        assert_eq!(profile_entries(b"XLP3\x05"), None);
        assert_eq!(profile_entries(b"D4SN\x05\0\0\0"), None);
    }

    /// The profiles kept for a phone — its own, its DSP program's, its factory's — and the warm start made of them.
    #[test]
    fn a_phones_profiles_are_kept_by_program_and_handed_back_to_back() {
        let id = "ab".repeat(32);
        assert_eq!(program_profile_of(&id), format!("dsp-xlat/{id}.xlp"));
        // the factory's, beside a die of the cache only
        assert_eq!(
            factory_profile_of("dies/ab12-0100/r3/final.nor").as_deref(),
            Some("dies/ab12-0100/r3/dsp-xlat.xlp")
        );
        assert_eq!(
            factory_profile_of("D:/cache/dies/ab12-0100/r3/final.nor").as_deref(),
            Some("D:/cache/dies/ab12-0100/r3/dsp-xlat.xlp")
        );
        assert_eq!(factory_profile_of("phones/my-phone/media/die.nor"), None);
        assert_eq!(factory_profile_of("images/final.nor"), None);
        assert_eq!(factory_profile_of("dies/x/rev/final.nor"), None);
        assert_eq!(factory_profile_of("dies/x/r/final.nor"), None);
        // the warm start: those with entries, back to back
        let a = b"XLP3\x01\0\0\0a".to_vec();
        let b = b"XLP3\x02\0\0\0bb".to_vec();
        let empty = b"XLP3\0\0\0\0".to_vec();
        assert_eq!(
            warm_start([a.clone(), empty.clone(), b"junk".to_vec(), b.clone()]),
            Some([a.as_slice(), b.as_slice()].concat())
        );
        assert_eq!(warm_start([empty]), None);
        assert_eq!(warm_start(Vec::<Vec<u8>>::new()), None);
        // a DCT-4 image's program: the SHA-256 of its DSP region, from 0x104 to the MCU's entry (a synthetic image
        // whose entry branch at +0x100 lands at +0x400); an image whose region cannot be delimited has none
        let mut img = vec![0u8; 0x800];
        img[0x100..0x104].copy_from_slice(&(0xEA00_0000u32 | ((0x400 - 0x108) / 4)).to_be_bytes());
        for (i, x) in img.iter_mut().enumerate().take(0x400).skip(0x104) {
            *x = i as u8;
        }
        assert_eq!(
            program_of(&img),
            Some(ngfxe_digest::sha256_hex(&img[0x104..0x400]).to_string())
        );
        assert_eq!(program_of(&[0u8; 64]), None);
    }
}
