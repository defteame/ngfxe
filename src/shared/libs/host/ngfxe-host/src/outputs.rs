// SPDX-License-Identifier: MPL-2.0

//! The runner's output files and the lines the run prints about them: the LCD screenshots (`--screenshot`,
//! `--shot-every`, `--scenario-shots`), the sound (`--audio-out`), the rewind ring's captures (a rewind failure's).
//! The session hands over data (a frame, samples, a capture's bytes); this module writes the files and the lines that
//! depend on whether it could, the same for every frontend.

use std::collections::BTreeSet;

use crate::files::Store;
use crate::wav::{self, WavError, WavWriter};

/// A periodic screenshot's file (`--shot-every`): `<--screenshot>-<step>.png`.
#[must_use]
pub fn every_path(base: &str, step: u64) -> String {
    format!("{base}-{step}.png")
}

/// A screenshot's line: `screen    wrote -> PATH`, or `FAILED` when the file could not be made.
#[must_use]
pub fn screen_line(ok: bool, path: &str) -> String {
    format!("screen    {} -> {path}", if ok { "wrote" } else { "FAILED" })
}

/// Writes an LCD frame (RGB888, `w × h`) as a PNG at `scale` ([`crate::png`]): false when the encoder refuses (a
/// scale of 0 or past 16) or the file cannot be written.
pub fn write_shot<S: Store + ?Sized>(store: &S, path: &str, rgb: &[u8], w: u32, h: u32, scale: u32) -> bool {
    crate::png::encode_rgb(rgb, w, h, scale).is_some_and(|png| store.write(path, &png).is_ok())
}

/// Which screenshot is written (the session's `ShotCause`, as plain data).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ShotKind<'a> {
    /// `--shot-every`'s, at this step.
    Every(u64),
    /// `--screenshot`'s at the end of the run.
    End,
    /// A scenario checkpoint's, to this path (said only when it fails).
    Scenario(&'a str),
}

/// The screenshots' settings (`--screenshot`, `--shot-scale`, `--quiet`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shots {
    /// `--screenshot`'s path (the periodic files are named after it).
    pub base: Option<String>,
    /// `--shot-scale`.
    pub scale: u32,
    /// `--quiet`.
    pub quiet: bool,
}

impl Shots {
    /// Writes a frame for `kind`; the line printed about it, if any: always when it failed; otherwise unless `--quiet`,
    /// and never for a scenario's that worked.
    pub fn write<S: Store + ?Sized>(
        &self,
        store: &S,
        kind: ShotKind<'_>,
        rgb: &[u8],
        w: u32,
        h: u32,
    ) -> Option<String> {
        let (path, say_ok) = match kind {
            ShotKind::Every(step) => (every_path(self.base.as_deref()?, step), !self.quiet),
            ShotKind::End => (String::from(self.base.as_deref()?), !self.quiet),
            ShotKind::Scenario(p) => (String::from(p), false),
        };
        let ok = write_shot(store, &path, rgb, w, h, self.scale);
        (!ok || say_ok).then(|| screen_line(ok, &path))
    }
}

/// `--audio-out`: the WAV being written as the sound is drained, and its lines.
#[derive(Debug)]
pub struct AudioOut<F: std::io::Write + std::io::Seek> {
    path: String,
    /// The sound's rate, Hz: the file's header and the line's seconds.
    rate: u32,
    w: Option<WavWriter<F>>,
}

/// Where a line goes (the console's streams, as plain data).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Stream {
    /// stdout.
    Out,
    /// stderr.
    Err,
}

impl<F: std::io::Write + std::io::Seek> AudioOut<F> {
    /// Creates `path` for the sound at `rate` Hz, the phone's (the session's `AUDIO_RATE`): the header with no samples.
    ///
    /// # Errors
    ///
    /// The WAV's: the file could not be created or its header written.
    pub fn create<S: Store<File = F> + ?Sized>(store: &S, path: &str, rate: u32) -> Result<AudioOut<F>, WavError> {
        Ok(AudioOut {
            path: String::from(path),
            rate,
            w: Some(wav::create(store, path, rate)?),
        })
    }

    /// Appends samples.
    pub fn write(&mut self, pcm: &[i16]) {
        if let Some(w) = self.w.as_mut() {
            w.write(pcm);
        }
    }

    /// The samples written so far.
    #[must_use]
    pub fn frames(&self) -> u64 {
        self.w.as_ref().map_or(0, WavWriter::frames)
    }

    /// Closes the file and returns the line printed: `audio-out PATH: N sample(s), S.SS s` unless `--quiet`, or
    /// `PREFIX: --audio-out PATH: write failed` on stderr (`prefix` names the program). Closing twice does nothing.
    pub fn close(&mut self, quiet: bool, prefix: &str) -> Option<(Stream, String)> {
        let w = self.w.take()?;
        let frames = w.frames();
        match w.close() {
            Err(_) => Some((
                Stream::Err,
                format!("{prefix}: --audio-out {}: write failed", self.path),
            )),
            Ok(_) if quiet => None,
            Ok(_) => Some((
                Stream::Out,
                format!(
                    "audio-out {}: {frames} sample(s), {:.2} s",
                    self.path,
                    frames as f64 / f64::from(self.rate)
                ),
            )),
        }
    }
}

/// The rewind ring's captures as files: each capture written once, and the lines printed, which depend on whether
/// the write worked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RewindFiles {
    written: BTreeSet<u64>,
    /// Captures written (the ring's report).
    pub n_written: u64,
}

/// A capture of the ring, as it is named and written.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Capture<'a> {
    /// The step it was taken at.
    pub step: u64,
    /// Its number in the ring (each is written once).
    pub seq: u64,
    /// Its file (the session's `snap_path(--rewind-out, step)`).
    pub path: &'a str,
    /// The snapshot file's bytes.
    pub bytes: &'a [u8],
}

impl RewindFiles {
    /// A failure `what` at `step`: the ring's oldest capture written (once) and the lines about it.
    pub fn failure<S: Store + ?Sized>(
        &mut self,
        store: &S,
        what: &str,
        step: u64,
        capture: Option<Capture<'_>>,
    ) -> Vec<String> {
        let Some(c) = capture else {
            return vec![format!("rewind    {what} at step {step}: the ring holds no capture")];
        };
        if !self.written.contains(&c.seq) {
            if store.write(c.path, c.bytes).is_err() {
                return vec![format!(
                    "rewind    {what} at step {step}: cannot write the ring's oldest capture: cannot create {}",
                    c.path
                )];
            }
            self.written.insert(c.seq);
            self.n_written += 1;
        }
        let before = step.wrapping_sub(c.step);
        vec![
            format!(
                "rewind    {what} at step {step}: the ring's oldest capture, step {} ({before} steps before), -> {}",
                c.step, c.path
            ),
            format!(
                "          replay it: --snapshot-in {} --steps {}, with this run's options and any probes",
                c.path,
                before.wrapping_add(1)
            ),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io;

    /// A store in memory, refusing the paths it is told to.
    #[derive(Default)]
    struct Mem {
        files: std::cell::RefCell<std::collections::BTreeMap<String, Vec<u8>>>,
        refuse: Vec<&'static str>,
    }

    impl Store for Mem {
        type File = io::Cursor<Vec<u8>>;
        fn read(&self, path: &str, _: Option<u64>) -> Result<Vec<u8>, crate::files::ReadError> {
            self.files
                .borrow()
                .get(path)
                .cloned()
                .ok_or(crate::files::ReadError::Missing)
        }
        fn write(&self, path: &str, bytes: &[u8]) -> io::Result<()> {
            if self.refuse.contains(&path) {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            self.files.borrow_mut().insert(String::from(path), bytes.to_vec());
            Ok(())
        }
        fn create(&self, path: &str) -> io::Result<io::Cursor<Vec<u8>>> {
            if self.refuse.contains(&path) {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            Ok(io::Cursor::new(Vec::new()))
        }
    }

    #[test]
    fn the_shot_paths_and_lines() {
        assert_eq!(every_path("out/s", 12_345), "out/s-12345.png");
        assert_eq!(screen_line(true, "a.png"), "screen    wrote -> a.png");
        assert_eq!(screen_line(false, "a.png"), "screen    FAILED -> a.png");
    }

    #[test]
    fn shots_say_their_lines() {
        let store = Mem {
            refuse: vec!["bad-7.png"],
            ..Mem::default()
        };
        let rgb = [0u8; 12];
        let shots = Shots {
            base: Some(String::from("s")),
            scale: 3,
            quiet: false,
        };
        assert_eq!(
            shots.write(&store, ShotKind::Every(5), &rgb, 2, 2),
            Some(String::from("screen    wrote -> s-5.png"))
        );
        assert_eq!(
            shots.write(&store, ShotKind::End, &rgb, 2, 2).as_deref(),
            Some("screen    wrote -> s")
        );
        assert_eq!(shots.write(&store, ShotKind::Scenario("d/cp.png"), &rgb, 2, 2), None);
        assert!(store.files.borrow().contains_key("d/cp.png"));
        let quiet = Shots {
            base: Some(String::from("bad")),
            quiet: true,
            ..shots.clone()
        };
        assert_eq!(
            quiet.write(&store, ShotKind::Every(8), &rgb, 2, 2),
            None,
            "--quiet: no line"
        );
        assert_eq!(
            quiet.write(&store, ShotKind::Every(7), &rgb, 2, 2).as_deref(),
            Some("screen    FAILED -> bad-7.png"),
            "a failure is said under --quiet too"
        );
        let scale0 = Shots { scale: 0, ..shots };
        assert_eq!(
            scale0.write(&store, ShotKind::End, &rgb, 2, 2).as_deref(),
            Some("screen    FAILED -> s"),
            "the encoder refuses a scale of 0"
        );
    }

    #[test]
    fn the_wav_line_after_its_close() {
        let store = Mem::default();
        let mut a = AudioOut::create(&store, "x.wav", 16_000).unwrap();
        a.write(&[0; 4800]);
        assert_eq!(a.frames(), 4800);
        assert_eq!(
            a.close(false, "ngfxe"),
            Some((Stream::Out, String::from("audio-out x.wav: 4800 sample(s), 0.30 s")))
        );
        assert_eq!(a.close(false, "ngfxe"), None, "closed once");
        let mut q = AudioOut::create(&store, "y.wav", 16_000).unwrap();
        q.write(&vec![1; 676_923]);
        assert_eq!(q.close(true, "ngfxe"), None, "--quiet");
    }

    #[test]
    fn a_capture_is_written_once_and_named_again() {
        let store = Mem {
            refuse: vec!["rw-100.snap"],
            ..Mem::default()
        };
        let mut rf = RewindFiles::default();
        assert_eq!(
            rf.failure(&store, "data abort", 5, None),
            ["rewind    data abort at step 5: the ring holds no capture"]
        );
        let c = Capture {
            step: 1_000,
            seq: 3,
            path: "rw-1000.snap",
            bytes: b"D4SN",
        };
        let lines = rf.failure(&store, "reset 0x0E UNDEF_ABORT", 1_234, Some(c));
        assert_eq!(
            lines,
            [
                "rewind    reset 0x0E UNDEF_ABORT at step 1234: the ring's oldest capture, step 1000 (234 steps before), \
                 -> rw-1000.snap",
                "          replay it: --snapshot-in rw-1000.snap --steps 235, with this run's options and any probes",
            ]
        );
        assert_eq!(rf.n_written, 1);
        store.files.borrow_mut().clear();
        let _ = rf.failure(&store, "model stop", 1_300, Some(c));
        assert!(store.files.borrow().is_empty(), "written once, named again");
        assert_eq!(rf.n_written, 1);
        let bad = Capture {
            step: 100,
            seq: 1,
            path: "rw-100.snap",
            bytes: b"D4SN",
        };
        assert_eq!(
            rf.failure(&store, "watchdog starved", 200, Some(bad)),
            [
                "rewind    watchdog starved at step 200: cannot write the ring's oldest capture: cannot create rw-100.snap"
            ]
        );
        assert_eq!(rf.n_written, 1);
    }
}
