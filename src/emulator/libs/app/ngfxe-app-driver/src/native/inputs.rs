// SPDX-License-Identifier: MPL-2.0

//! A launch's inputs, read from the host's files with `ngfxe run`'s reader (`ngfxe_hostlink::frontend::inputs`; the
//! plan they follow is the shell's, `ngfxe_app_shell::native::launch`): the image's bytes, the built-in landmark set,
//! the camera's picture, the microphone's WAV, the backup cell, and the placed threads LLE mode's translator compiles
//! on.

use std::path::{Path, PathBuf};

use ngfxe_app_shell::native::folders::{PhoneDir, Roots, unix_now};
use ngfxe_emu_proto::options::SessionOptions;
use ngfxe_emu_session::SessionInputs;
use ngfxe_host::placement::Policy;

/// The placement policy the desktop's machine runs under (`ngfxe_host::placement`): `NGFXE_PLACEMENT` when set, else
/// `apart` (the core's thread, the machine's, on its own cores, the translator's compiler threads on the others); the
/// sound's callback thread raised.
#[must_use]
pub(crate) fn placement() -> Policy {
    Policy::from_env().ok().flatten().unwrap_or_default()
}

/// The session's inputs for `options` as `ngfxe run` reads them: the host's side by every frontend's reader
/// (`--signatures`' file, `--camera FILE`'s picture, `--mic`'s WAV, `--rtc`'s backup cell advanced by the host time
/// since it was written, the threads LLE mode's translator compiles on; the asking thread is the core's, where the
/// session opens), then the app's own: the image's bytes (read by the caller), what lies beside its die as `ngfxe run`
/// reads it (the files beside the image named by their slots: the SIM card's contents, a 6230's NAND beside its NOR;
/// without one, the session starts with a new SIM card, and lays a medium erased and says so) and the built-in landmark
/// set when no file names one.
#[must_use]
pub(crate) fn host_inputs(options: &SessionOptions, image: Vec<u8>) -> SessionInputs {
    let now = i64::try_from(unix_now()).unwrap_or(i64::MAX);
    let mut i = ngfxe_hostlink::frontend::inputs::host_side(options, now, placement());
    i.image = Some(Ok(image));
    for (slot, path) in ngfxe_emu_session::open::media::media_beside(options, &i) {
        let m = ngfxe_hostlink::frontend::inputs::file_beside(&path, Some(ngfxe_app_shell::image::STAGE_MAX));
        i.media.push((slot, m));
    }
    i.builtin_signatures = options.instruments.signatures.is_none();
    i
}

/// What lies beside the die for a session that opens from a copy of the die it starts from (the replay folder's
/// `start.nor`, `copy` in `options`; `from` the die copied): each read from beside `from` and written beside the copy,
/// in place of what [`host_inputs`] found beside the copy, so the session's log names files that stay. One not beside
/// `from` stays missing.
pub(crate) fn media_from(inputs: &mut SessionInputs, options: &SessionOptions, from: &Path) {
    let from = from.display().to_string();
    for (slot, at) in ngfxe_emu_session::open::media::media_beside(options, inputs) {
        let own = slot.0.rsplit_once('.').map_or(slot.0.as_str(), |(_, s)| s);
        let src = ngfxe_emu_session::open::media::beside(&from, own);
        if src == at {
            continue;
        }
        let m = ngfxe_hostlink::frontend::inputs::file_beside(&src, Some(ngfxe_app_shell::image::STAGE_MAX));
        if let Ok(b) = &m {
            let _ = ngfxe_app_shell::native::folders::write_atomic(Path::new(&at), b);
        }
        if let Some(given) = inputs.media.iter_mut().find(|(s, _)| *s == slot) {
            given.1 = m;
        }
    }
}

/// LLE mode's DSP translator profiles for a session (the same for the web and native cores, for every phone:
/// `ngfxe_app_shell::dsp`).
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct XlatProfiles {
    /// Where the translator's profile is kept, with the entries each place holds now: the phone's folder
    /// ([`ngfxe_app_shell::dsp::XLAT_PROFILE`]) and its DSP program's ([`Roots::program_profile`]). The driver writes
    /// the profile there again as it grows, at the kept state's pace and at the end (`driver::Launch::xlat_profiles`);
    /// *Export phone instance*'s zip and a duplicate take the folder's along.
    pub(crate) kept: Vec<(PathBuf, u32)>,
    /// The session's warm start: those two and the one the factory left beside the image, back to back
    /// ([`ngfxe_app_shell::dsp::warm_start`]); none the first time or where none can be read: a cold start, never a
    /// refusal.
    pub(crate) warm: Option<Vec<u8>>,
}

/// The [`XlatProfiles`] of a session of `options` whose phone folder is `dir`, over the host's `roots`, from the image
/// at `image_path` with bytes `image` (its DSP program's identity, `ngfxe_app_shell::dsp::program_of`), when the
/// session runs the phone's own DSP code translated; stand-in and interpreter-only sessions keep none.
#[must_use]
pub(crate) fn xlat_profiles(
    options: &SessionOptions,
    dir: &PhoneDir,
    roots: &Roots,
    image_path: &Path,
    image: &[u8],
) -> XlatProfiles {
    if !crate::dsp::lle(&options.machine.dsp) {
        return XlatProfiles::default();
    }
    let program = ngfxe_app_shell::dsp::program_of(image).map(|id| roots.program_profile(&id));
    let mut kept = Vec::new();
    let mut read = Vec::new();
    for p in core::iter::once(dir.path.join(ngfxe_app_shell::dsp::XLAT_PROFILE)).chain(program) {
        let b = std::fs::read(&p).unwrap_or_default();
        kept.push((p, ngfxe_app_shell::dsp::profile_entries(&b).unwrap_or(0)));
        read.push(b);
    }
    let image_at = image_path.display().to_string().replace('\\', "/");
    if let Some(f) = ngfxe_app_shell::dsp::factory_profile_of(&image_at)
        && let Ok(b) = std::fs::read(f)
    {
        read.push(b);
    }
    XlatProfiles {
        kept,
        warm: ngfxe_app_shell::dsp::warm_start(read),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_emu_proto::options::DspChoice;
    use ngfxe_testkit::scratch::TempDir;

    fn with(dsp: DspChoice) -> SessionOptions {
        let mut o = SessionOptions::default();
        o.machine.dsp = dsp;
        o
    }

    /// A synthetic DCT-4 image whose DSP region (`0x104` to the MCU's entry at `+0x400`) is filled from `seed`: its
    /// program's identity follows the seed.
    fn image(seed: u8) -> Vec<u8> {
        let mut b = vec![0u8; 0x800];
        b[0x100..0x104].copy_from_slice(&(0xEA00_0000u32 | ((0x400 - 0x108) / 4)).to_be_bytes());
        for (i, x) in b.iter_mut().enumerate().take(0x400).skip(0x104) {
            *x = seed.wrapping_add(i as u8);
        }
        b
    }

    /// A profile of `n` entries as its header counts them (`ngfxe_app_shell::dsp::profile_entries`), its body `body`.
    fn profile(n: u8, body: &[u8]) -> Vec<u8> {
        [b"XLP3".as_slice(), &[n, 0, 0, 0], body].concat()
    }

    /// The desktop's LLE sessions keep the DSP translator's profile in the phone's folder and start warm from it, as
    /// the web core's do, and in the place kept for its DSP program, so a new phone of that program starts warm from
    /// what another left, plus the factory's profile beside its image; the stand-in's keep none.
    #[test]
    fn an_lle_session_keeps_its_translator_profile_by_phone_and_by_program() {
        let scratch = TempDir::new("native-launch-xlat").unwrap();
        let d = scratch.path();
        let roots = Roots::under(d);
        let (img, other) = (image(1), image(2));
        let id = ngfxe_app_shell::dsp::program_of(&img).expect("a DCT-4 image's program");
        assert_ne!(ngfxe_app_shell::dsp::program_of(&other), Some(id.clone()));
        let at = roots.caches[0].join("ab12-0100").join("r3").join("final.nor");
        let dir = PhoneDir::new(d.join("my-phone"));
        let own = dir.path.join(ngfxe_app_shell::dsp::XLAT_PROFILE);
        let program = roots.program_profile(&id);
        assert_eq!(program, d.join("data").join("dsp-xlat").join(format!("{id}.xlp")));
        // the first session: where, nothing yet (a cold start)
        let first = xlat_profiles(&with(DspChoice::Lle), &dir, &roots, &at, &img);
        assert_eq!(first.kept, vec![(own.clone(), 0), (program.clone(), 0)]);
        assert_eq!(first.warm, None);
        assert_eq!(
            xlat_profiles(&with(DspChoice::Shadow), &dir, &roots, &at, &img)
                .kept
                .len(),
            2
        );
        assert_eq!(
            xlat_profiles(&with(DspChoice::Hle), &dir, &roots, &at, &img),
            XlatProfiles::default()
        );
        // another phone of the program left its profile: this one starts warm from it
        let theirs = profile(2, b"theirs");
        std::fs::create_dir_all(program.parent().unwrap()).unwrap();
        std::fs::write(&program, &theirs).unwrap();
        let second = xlat_profiles(&with(DspChoice::Lle), &dir, &roots, &at, &img);
        assert_eq!(second.kept, vec![(own.clone(), 0), (program.clone(), 2)]);
        assert_eq!(second.warm.as_deref(), Some(theirs.as_slice()));
        // its own beside, and the factory's beside its image: all three, back to back
        let mine = profile(1, b"mine");
        let factory = profile(3, b"factory");
        std::fs::create_dir_all(&dir.path).unwrap();
        std::fs::write(&own, &mine).unwrap();
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at.with_file_name(ngfxe_app_shell::dsp::XLAT_PROFILE), &factory).unwrap();
        let third = xlat_profiles(&with(DspChoice::Lle), &dir, &roots, &at, &img);
        assert_eq!(third.kept, vec![(own.clone(), 1), (program, 2)]);
        assert_eq!(third.warm, Some([mine.as_slice(), &theirs, &factory].concat()));
        // another program's phone: its own and the factory's, not this program's
        let elsewhere = xlat_profiles(&with(DspChoice::Lle), &dir, &roots, &at, &other);
        assert_eq!(elsewhere.warm, Some([mine.as_slice(), &factory].concat()));
    }
}
