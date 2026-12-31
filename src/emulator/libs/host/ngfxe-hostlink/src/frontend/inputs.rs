// SPDX-License-Identifier: MPL-2.0

//! The session's inputs as a host supplies them, shared by `ngfxe run`, the desktop app's core and the web core. A
//! file that does not read is not refused here: its [`InputError`] is the input, and the session refuses it, in its
//! own order.
//!
//! [`scene`], [`pcm`], [`rtc_state`] and [`backup_cell`] turn bytes into inputs on every target; the web core calls
//! them with bytes from its storage. The rest are native and read this computer's files. `host_side` reads what both
//! native frontends read alike; `ngfxe run` adds the image and the other files its flags name, the app the image's
//! bytes it holds.

use ngfxe_emu_proto::api::BlobKind;
use ngfxe_emu_proto::common::RtcState;
#[cfg(not(target_arch = "wasm32"))]
use ngfxe_emu_proto::options::{MicOptions, SessionOptions};
use ngfxe_emu_proto::payload::{Pcm, Scene};
#[cfg(all(feature = "sounds", not(target_arch = "wasm32")))]
use ngfxe_emu_proto::payload::{SoundAnswer, SoundData};
use ngfxe_emu_session::inputs::{Input, InputError};
#[cfg(not(target_arch = "wasm32"))]
use ngfxe_emu_session::{SessionInputs, Spawner};
#[cfg(not(target_arch = "wasm32"))]
use ngfxe_host::files::{self, Native, ReadError};
use ngfxe_host::image::{Image, ImageError};
#[cfg(not(target_arch = "wasm32"))]
use ngfxe_host::placement::{Placement, Policy, Spare};
use ngfxe_host::rtc::BackupCell;

/// A refusal of an input, with the reason the run prints.
#[must_use]
pub fn refused(kind: BlobKind, path: &str, why: &str) -> InputError {
    InputError::refused(kind, path, why)
}

/// A decoded picture (`ngfxe_host::image`) as the camera's scene named `spec` (`--camera FILE`), or why not.
pub fn scene(spec: &str, picture: Result<Image, ImageError>) -> Input<Scene> {
    match picture {
        Ok(im) => match (u16::try_from(im.w), u16::try_from(im.h)) {
            (Ok(width), Ok(height)) => Ok(Scene {
                name: String::from(spec),
                width,
                height,
                rgb: im.rgb,
            }),
            _ => Err(refused(BlobKind::Camera, spec, "unsupported size")),
        },
        Err(e) => Err(refused(BlobKind::Camera, spec, &e.why)),
    }
}

/// A file's bytes as the microphone's sound (`--mic`): a mono 16-bit PCM WAV (`ngfxe_host::wav`). `wav` is `None`
/// when the file at `path` did not read.
pub fn pcm(path: &str, wav: Option<&[u8]>) -> Input<Pcm> {
    wav.and_then(|b| ngfxe_host::wav::read(b).ok())
        .map(|w| Pcm {
            rate: w.rate,
            samples: w.samples,
        })
        .ok_or_else(|| refused(BlobKind::Mic, path, "not a mono 16-bit PCM WAV"))
}

/// A backup cell, advanced to the host's time, as the session takes it.
#[must_use]
pub const fn rtc_state(c: &BackupCell) -> RtcState {
    RtcState {
        seconds: c.seconds,
        mar: c.mar,
        har: c.har,
        cal: c.cal,
    }
}

/// The session's RTC as a backup cell ([`ngfxe_host::rtc`]), the reverse of [`rtc_state`]: for `--rtc`'s file at a
/// run's end and the app's phone instance.
#[must_use]
pub const fn backup_cell(r: &RtcState) -> BackupCell {
    BackupCell {
        seconds: r.seconds,
        mar: r.mar,
        har: r.har,
        cal: r.cal,
    }
}

/// A built-in sound the sounds folder decoded (`ngfxe_host::sounds`), as the session's answer to its request for
/// `sha256`.
#[cfg(all(feature = "sounds", not(target_arch = "wasm32")))]
#[must_use]
pub fn sound_answer(sha256: [u8; 32], d: ngfxe_host::sounds::Data) -> SoundAnswer {
    SoundAnswer {
        sha256,
        data: match d {
            ngfxe_host::sounds::Data::Pcm(p) => SoundData::Pcm(p),
            ngfxe_host::sounds::Data::Frames(f) => SoundData::Frames(f),
        },
    }
}

/// A file the options name, as the session takes it: the file itself, else its copy kept packed beside its name (a
/// phone folder's replay keeps its start die so, and its log names the plain name: [`files::read_or_packed`]). One
/// longer than `limit` bytes is not read, and the refusal gives its length.
#[cfg(not(target_arch = "wasm32"))]
pub fn file(kind: BlobKind, path: &str, limit: Option<u64>) -> Input<Vec<u8>> {
    files::read_or_packed(path, limit).map_err(|e| match e {
        ReadError::Missing | ReadError::CannotOpen => InputError::cannot_open(kind, path),
        ReadError::Unread(n) => InputError::unread(kind, path, n),
    })
}

/// A file that lies beside a die and may be missing (`ngfxe_emu_session::open::media`), or its copy kept packed beside
/// its name ([`files::read_again_or_packed`], as a replay keeps the media its session started with): not there is
/// [`InputWhy::Missing`] and starts with a new card, or is refused where the die needs it; there and not to be read,
/// after a moment's patience, is a refusal.
///
/// [`InputWhy::Missing`]: ngfxe_emu_session::inputs::InputWhy::Missing
#[cfg(not(target_arch = "wasm32"))]
pub fn file_beside(path: &str, limit: Option<u64>) -> Input<Vec<u8>> {
    files::read_again_or_packed(path, limit).map_err(|e| match e {
        ReadError::Missing => InputError::missing(BlobKind::Image, path),
        ReadError::CannotOpen => InputError::cannot_open(BlobKind::Image, path),
        ReadError::Unread(n) => InputError::unread(BlobKind::Image, path, n),
    })
}

/// A text file the options name.
#[cfg(not(target_arch = "wasm32"))]
pub fn text(kind: BlobKind, path: &str) -> Input<String> {
    files::read_text(path).map_err(|_| InputError::cannot_open(kind, path))
}

/// `--camera FILE`'s picture, read and decoded ([`ngfxe_host::image`]).
#[cfg(not(target_arch = "wasm32"))]
pub fn camera(spec: &str) -> Input<Scene> {
    scene(spec, ngfxe_host::image::load(&Native, spec))
}

/// `--mic`'s sound, a mono 16-bit PCM WAV, read ([`ngfxe_host::wav`]).
#[cfg(not(target_arch = "wasm32"))]
pub fn mic(path: &str) -> Input<Pcm> {
    pcm(path, files::read(path, None).ok().as_deref())
}

/// `--rtc`'s backup cell, read and advanced to the host's `now_unix` ([`ngfxe_host::rtc`]); `Ok(None)` when there is
/// no file yet (a new cell).
#[cfg(not(target_arch = "wasm32"))]
pub fn rtc(path: &str, now_unix: i64) -> Input<Option<RtcState>> {
    match ngfxe_host::rtc::load(&Native, path, now_unix) {
        Ok(c) => Ok(c.as_ref().map(rtc_state)),
        Err(e) => Err(refused(BlobKind::Rtc, path, e.code_name())),
    }
}

/// The threads LLE mode's translator compiles on (`SessionInputs::spawn`): one per job, each running to the session's
/// end, placed by `policy`. The thread that asks for one runs the machine and is held to its own core; each compiler
/// thread is kept off it.
#[cfg(not(target_arch = "wasm32"))]
#[must_use]
pub fn compile_threads(policy: Policy) -> Spawner {
    compile_threads_of(Placement::new(policy))
}

#[cfg(not(target_arch = "wasm32"))]
fn compile_threads_of(place: Placement) -> Spawner {
    Spawner::new(move |job| {
        place.machine();
        let place = place.clone();
        let _ = std::thread::Builder::new()
            .name(String::from("ngfxe-xlat"))
            .spawn(move || {
                place.compiler();
                job();
            });
    })
}

/// The logical processors a computer must have before a part of the phone gets a thread of its own: the machine's, that
/// part's, a compiler's and the app's.
#[cfg(not(target_arch = "wasm32"))]
const CORES: usize = 4;

/// How many processors' time must be idle for a part of the phone that works without a pause to have a thread of its own
/// at that moment: its own, one more, as two processors that are one core do less than twice the work, and half of one
/// for what comes and goes beside it.
#[cfg(not(target_arch = "wasm32"))]
const IDLE: f64 = 2.5;

/// Whether a part of the phone gets a thread of its own beside the machine's: not on a computer with fewer than
/// [`CORES`] logical processors.
#[cfg(not(target_arch = "wasm32"))]
fn enough_cores() -> bool {
    std::thread::available_parallelism().is_ok_and(|n| n.get() >= CORES)
}

/// The threads that run a part of the phone beside the machine's (`SessionInputs::core`), placed with it by `place`.
#[cfg(not(target_arch = "wasm32"))]
fn core_thread(place: Placement) -> Spawner {
    let spare = Spare::new();
    let start = move |job: ngfxe_emu_session::Job| {
        place.machine();
        let place = place.clone();
        let _ = std::thread::Builder::new()
            .name(String::from("ngfxe-core"))
            .spawn(move || {
                place.beside();
                job();
            });
    };
    Spawner::with_room(start, move || spare.room(IDLE))
}

/// The host's side of `o`'s inputs: the `--signatures` landmark-set file when one is named, `--camera FILE`'s picture
/// and `--mic`'s WAV (`live` names no file: the host's camera and microphone push while the phone runs), `--rtc`'s
/// backup cell advanced to `now_unix`, and the compiler threads' spawner under `placement`. The frontend adds the
/// image, and whether the built-in landmark set serves where no file is named.
#[cfg(not(target_arch = "wasm32"))]
#[must_use]
pub fn host_side(o: &SessionOptions, now_unix: i64, placement: Policy) -> SessionInputs {
    host_side_with(o, now_unix, placement, enough_cores())
}

/// [`host_side`] for a frontend that decides by itself whether the phone's parts may have threads of their own
/// (`beside`).
#[cfg(not(target_arch = "wasm32"))]
#[must_use]
pub fn host_side_with(o: &SessionOptions, now_unix: i64, placement: Policy, beside: bool) -> SessionInputs {
    let place = Placement::new(placement);
    let mut i = SessionInputs {
        spawn: Some(compile_threads_of(place.clone())),
        core: beside.then(|| core_thread(place)),
        ..SessionInputs::default()
    };
    if let Some(p) = &o.instruments.signatures {
        i.signatures = Some(text(BlobKind::Signatures, p.as_str()));
    }
    if let Some(spec) = o.camera.file() {
        i.camera = Some(camera(spec));
    }
    if let Some(path) = o.mic.as_ref().and_then(MicOptions::file) {
        i.mic = Some(mic(path));
    }
    if let Some(p) = &o.rtc.file {
        i.rtc = Some(rtc(p.as_str(), now_unix));
    }
    i
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use ngfxe_emu_proto::common::HostPath;

    use super::*;

    /// A refusal of an input keeps the reason the run prints.
    #[test]
    fn a_refusal_says_its_own_words() {
        let e = refused(BlobKind::Mic, "a.wav", "not a mono 16-bit PCM WAV");
        assert_eq!(
            (e.path.as_str(), e.why.to_string()),
            ("a.wav", String::from("not a mono 16-bit PCM WAV"))
        );
    }

    /// What a file's bytes are to the session, as the web core calls it with bytes from its storage.
    #[test]
    fn bytes_become_the_sessions_inputs_or_their_reason() {
        let picture = Image {
            w: 2,
            h: 1,
            rgb: vec![1, 2, 3, 4, 5, 6],
        };
        let s = scene("cat.png", Ok(picture)).expect("a scene");
        assert_eq!((s.name.as_str(), s.width, s.height, s.rgb.len()), ("cat.png", 2, 1, 6));
        let too_wide = Image {
            w: 70_000,
            h: 1,
            rgb: Vec::new(),
        };
        assert_eq!(
            scene("wide.png", Ok(too_wide)),
            Err(refused(BlobKind::Camera, "wide.png", "unsupported size"))
        );
        assert_eq!(
            pcm("a.wav", Some(b"not a wav")),
            Err(refused(BlobKind::Mic, "a.wav", "not a mono 16-bit PCM WAV"))
        );
        assert_eq!(
            pcm("a.wav", None),
            Err(refused(BlobKind::Mic, "a.wav", "not a mono 16-bit PCM WAV"))
        );
    }

    /// A file that does not read becomes an input with its reason; nothing is refused here.
    #[test]
    fn a_file_that_does_not_read_is_an_input_with_its_reason() {
        let missing = "no/such/folder/of/ngfxe-hostlink/input";
        assert_eq!(
            file(BlobKind::Image, missing, None),
            Err(InputError::cannot_open(BlobKind::Image, missing))
        );
        assert_eq!(
            text(BlobKind::Scenario, missing),
            Err(InputError::cannot_open(BlobKind::Scenario, missing))
        );
        assert_eq!(camera(missing), Err(refused(BlobKind::Camera, missing, "cannot open")));
        assert_eq!(
            mic(missing),
            Err(refused(BlobKind::Mic, missing, "not a mono 16-bit PCM WAV"))
        );
        // a backup cell's file that is not there yet is a new cell, never a refusal
        assert_eq!(rtc(missing, 0), Ok(None));
    }

    /// The backup cell to the session's and back, field for field.
    #[test]
    fn the_cell_is_the_sessions_and_back() {
        let c = BackupCell {
            seconds: 86_400 * 3 + 61,
            mar: 0x05,
            har: 0x17,
            cal: 0xC1,
        };
        assert_eq!(backup_cell(&rtc_state(&c)), c);
    }

    /// A sound the folder decoded as the session's answer.
    #[cfg(feature = "sounds")]
    #[test]
    fn a_sound_is_the_sessions_answer() {
        let a = sound_answer([7; 32], ngfxe_host::sounds::Data::Pcm(vec![1, -2]));
        assert_eq!((a.sha256, a.data), ([7; 32], SoundData::Pcm(vec![1, -2])));
        let a = sound_answer([8; 32], ngfxe_host::sounds::Data::Frames(vec![3]));
        assert_eq!((a.sha256, a.data), ([8; 32], SoundData::Frames(vec![3])));
    }

    #[test]
    fn the_host_side_reads_what_the_options_name_and_no_more() {
        let o = SessionOptions::default();
        let i = host_side(&o, 0, Policy::default());
        assert!(i.spawn.is_some(), "the compiler threads' spawner, always");
        assert!(i.signatures.is_none() && i.camera.is_none() && i.mic.is_none() && i.rtc.is_none());
        assert!(i.image.is_none() && !i.builtin_signatures, "the frontend's to add");
        let mut o = SessionOptions::default();
        o.instruments.signatures = Some(HostPath("no/such/set.json".to_owned()));
        o.rtc.file = Some(HostPath("no/such/rtc.txt".to_owned()));
        let i = host_side(&o, 0, Policy::default());
        assert_eq!(
            i.signatures,
            Some(Err(InputError::cannot_open(BlobKind::Signatures, "no/such/set.json")))
        );
        assert_eq!(i.rtc, Some(Ok(None)));
    }
}
