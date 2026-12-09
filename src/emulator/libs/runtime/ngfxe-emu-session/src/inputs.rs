// SPDX-License-Identifier: MPL-2.0

//! What a session is opened with besides its options: bytes, supplied as data. The session never reads a file; the
//! frontend reads what the options name and hands over the result, including a failure. An input that could not be
//! read is an [`InputError`] the session reports at the stage of the build that would have read it (`OpenStage`), so a
//! frontend that reads every file up front still refuses a run with the same line, in the same order
//! (`--lcd bogus --camera missing.png` names the panel, not the picture).

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use ngfxe_emu_proto::api::BlobKind;
use ngfxe_emu_proto::common::{MediaSlot, RtcState};
use ngfxe_emu_proto::payload::{Pcm, Scene};

/// An input as the frontend could read it.
pub type Input<T> = Result<T, InputError>;

/// Why the frontend could not supply an input; the session prints it at the input's stage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputError {
    /// Which input.
    pub kind: BlobKind,
    /// The path as the options name it.
    pub path: String,
    /// The reason; its `Display` is the line's text.
    pub why: InputWhy,
}

/// Why an input is missing: what the session branches on, and the line's text (`Display`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InputWhy {
    /// The file did not open: `cannot open`.
    CannotOpen,
    /// There is no such file: `no such file`. Said apart only of a file that may be missing (what lies beside a die); of
    /// one the options name it is [`InputWhy::CannotOpen`].
    Missing,
    /// The file opened and is this many bytes long, but its bytes are missing: `unread <length>`.
    Unread(u64),
    /// The frontend refused what it read, with its reason (`not a mono 16-bit PCM WAV`, …).
    Refused(String),
}

impl fmt::Display for InputWhy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            InputWhy::CannotOpen => f.write_str("cannot open"),
            InputWhy::Missing => f.write_str("no such file"),
            InputWhy::Unread(len) => write!(f, "unread {len}"),
            InputWhy::Refused(words) => f.write_str(words),
        }
    }
}

impl InputError {
    /// The file did not open ([`InputWhy::CannotOpen`]).
    #[must_use]
    pub fn cannot_open(kind: BlobKind, path: &str) -> InputError {
        InputError {
            kind,
            path: String::from(path),
            why: InputWhy::CannotOpen,
        }
    }

    /// There is no such file ([`InputWhy::Missing`]).
    #[must_use]
    pub fn missing(kind: BlobKind, path: &str) -> InputError {
        InputError {
            kind,
            path: String::from(path),
            why: InputWhy::Missing,
        }
    }

    /// The file opened and is `len` bytes long, but its bytes are missing ([`InputWhy::Unread`]): a read came back
    /// short, or the frontend skipped a file its size rules out (an image past the 64 MiB staging buffer). The laying
    /// then refuses it (`ngfxe_fw_write`'s `Content::Unread`).
    #[must_use]
    pub fn unread(kind: BlobKind, path: &str, len: u64) -> InputError {
        InputError {
            kind,
            path: String::from(path),
            why: InputWhy::Unread(len),
        }
    }

    /// The frontend refused what it read, for `why` ([`InputWhy::Refused`]).
    #[must_use]
    pub fn refused(kind: BlobKind, path: &str, why: &str) -> InputError {
        InputError {
            kind,
            path: String::from(path),
            why: InputWhy::Refused(String::from(why)),
        }
    }
}

/// The suite in the functional cover's memory (`--cover-suite`): its JAD and its JAR, as the frontend read them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CoverSuiteFiles {
    /// The JAD's bytes.
    pub jad: Vec<u8>,
    /// The JAR's bytes.
    pub jar: Vec<u8>,
}

/// The inputs of a session. A field marked "Not state" changes how the machine runs, never what it does.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionInputs {
    /// The image `media.image` names: the file's bytes.
    pub image: Option<Input<Vec<u8>>>,
    /// `--ppm`'s window image.
    pub ppm: Option<Input<Vec<u8>>>,
    /// `--pmm`'s flat PMM image.
    pub pmm: Option<Input<Vec<u8>>>,
    /// What lies beside the image, by slot ([`media_beside`](crate::open::media::media_beside)): a die's other media and
    /// the kept SIM card's contents.
    pub media: Vec<(MediaSlot, Input<Vec<u8>>)>,
    /// `--rtc`: the backup cell the file held, advanced by the host time that passed; an inner `None`: no file, a new
    /// cell.
    pub rtc: Option<Input<Option<RtcState>>>,
    /// `--camera FILE`, decoded.
    pub camera: Option<Input<Scene>>,
    /// `--mic`, decoded.
    pub mic: Option<Input<Pcm>>,
    /// `--cover-suite`: the suite in the fitted cover's memory. The frontend refuses a file it cannot read before the
    /// session opens.
    pub cover_suite: Option<CoverSuiteFiles>,
    /// `--signatures FILE`: the text of a `ngfxe.signatures/1` file
    /// (`docs/formats/signatures.md#the-ngfxesignatures1-file`); the run goes on without one it cannot load, saying so.
    pub signatures: Option<Input<String>>,
    /// Without `signatures`, resolve the firmware's built-in landmark set
    /// ([`crate::open::dct4::builtin_signatures`]); a firmware with none gets the `landmarks none` line. Off, only a
    /// given file is resolved. The replay log's header records the set's identity
    /// (`ngfxe_fw_mcu::sig::SetDef::identity`) as the `Signatures` blob.
    pub builtin_signatures: bool,
    /// `--scenario`: the script's text.
    pub scenario: Option<Input<String>>,
    /// `--snapshot-in`: the snapshot's bytes.
    pub restore: Option<Input<Vec<u8>>>,
    /// The frontend could not create `--trace`'s file: the session refuses at its point (after the `landmarks` line),
    /// `cannot write trace FILE`.
    pub trace_refused: bool,
    /// `--fbus-tcp` and `--ir-tcp`, in that order: the address the frontend's endpoint listens on (`127.0.0.1:5555`),
    /// or why it could not bind. The session prints the `listening` line and its flush, or refuses, at its point.
    /// `None`: this frontend has no endpoint; the link pumps run all the same.
    pub listening: [Option<Result<String, String>>; 2],
    /// The frontend could not create `--audio-out`'s file at its point in the open: the session refuses there,
    /// `--audio-out FILE: cannot create it`.
    pub audio_out_refused: bool,
    /// `--dsp replay:FILE`: the MDI transcript's bytes (`ngfxe-dsp`'s `mdit`), decoded at `--dsp`'s stage, before
    /// anything else is read. Boxed so that frames holding the inputs by value stay under
    /// `clippy::large_stack_frames`.
    pub dsp_script: Option<Box<Input<Vec<u8>>>>,
    /// The frontend's way to start a thread for LLE mode's translator to compile on; without it, the session's thread
    /// compiles. Not state.
    pub spawn: Option<ngfxe_emu_core::build::Spawner>,
    /// Interpret LLE mode's DSP code with its translator off (for diagnosis). Not state.
    pub dsp_interpret: bool,
    /// An earlier session's DSP translator profile (the node's `dsp_xlat_profile`, kept beside the phone): LLE mode's
    /// warm start, each of its blocks made at its first meeting. Not state.
    pub dsp_xlat_profile: Option<Vec<u8>>,
    /// The node's speed switches (`PhoneIo::set_speed`; names from the node's `speed_switches`, such as `mcu-xlat`),
    /// set in order after the build and the `--snapshot-in` restore, and again after every load. A name the node
    /// refuses is the session's refusal. Not state.
    pub speed: Vec<(String, bool)>,
    /// The host answers [`Event::SoundRequest`](ngfxe_emu_proto::api::Event::SoundRequest) with the built-in sounds
    /// (natively from the set's files, in the browser by fetching them), and the replay log's header names the set
    /// (`BlobKind::Sounds`, `ngfxe_sounds::SET_SHA256`; replay format 13). False: the machine still asks and hears
    /// silence. Not state.
    pub sounds: bool,
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString;

    use super::*;

    /// Each reason's `Display` is the text its line prints: in a medium's `{slot}: {path}: {why}`, in
    /// `--dsp replay:F: {why} {path}`, and in a late option's and the header's lines.
    #[test]
    fn each_reason_says_itself_as_its_line_does() {
        assert_eq!(
            InputError::cannot_open(BlobKind::Image, "a.bin").why.to_string(),
            "cannot open"
        );
        assert_eq!(
            InputError::unread(BlobKind::Image, "a.bin", 67_108_865).why.to_string(),
            "unread 67108865"
        );
        assert_eq!(
            InputError::unread(BlobKind::DspScript, "t.mdit", 0).why.to_string(),
            "unread 0"
        );
    }
}
