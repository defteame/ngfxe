// SPDX-License-Identifier: MPL-2.0

//! What every frontend (`ngfxe run`'s loop, the apps' driver) does around a session's slices, apart from the links
//! ([`crate::Links`]).
//!
//! Each frontend keeps its own: how a line is shown (the CLI's output streams and JSON; the app's log and notices),
//! where a file is written (the CLI's file system at once; the app's keeper, as jobs), the pacing, and everything a
//! person sees.

use core::time::Duration;

use ngfxe_emu_proto::options::SessionOptions;
use ngfxe_emu_proto::payload::{RewindFailure, SnapshotCause};
use ngfxe_emu_session::{Session, snap_path};
use ngfxe_host::files::Store;
use ngfxe_host::outputs::{Capture, RewindFiles};

pub mod inputs;

/// The session's guest time (its tick over its rate): the clock a far end in process runs on ([`crate::Links::tick`],
/// and the PC module's once a slice), never the wall's.
#[must_use]
pub fn guest_of(s: &Session) -> Duration {
    let hz = u128::from(s.machine_hz().max(1));
    let ns = u128::from(s.tick()) * 1_000_000_000 / hz;
    Duration::from_nanos(u64::try_from(ns).unwrap_or(u64::MAX))
}

/// Where a snapshot the session took at step `step` goes: `--snapshot-out`'s file at the end of the run; beside it, a
/// file named for the step (`snap_path`), at a `--snapshot-at` point or for a snapshot a command asked for (a replayed
/// `SaveSnapshot` in `ngfxe run`; the app names its own). `None` when the options name no file, or for the rewind
/// ring's ([`rewind_failure`] writes those).
#[must_use]
pub fn snapshot_file(o: &SessionOptions, cause: &SnapshotCause, step: u64) -> Option<String> {
    let base = o.snapshots.out.as_ref()?.as_str();
    match cause {
        SnapshotCause::End => Some(base.to_owned()),
        SnapshotCause::Point(_) | SnapshotCause::Command if !base.is_empty() => Some(snap_path(base, step)),
        SnapshotCause::Point(_) | SnapshotCause::Command | SnapshotCause::Rewind => None,
    }
}

/// What [`rewind_failure`] made of a failure.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RewindSaid {
    /// The lines about it (`rewind    …`, then how to replay the capture).
    pub lines: Vec<String>,
    /// The capture's file, when this failure wrote it. Only the first failure to name a capture writes it; a later
    /// one says where it is.
    pub written: Option<String>,
}

/// The file `--rewind-out` gives a capture taken at step `step`: its own, named for the step.
#[must_use]
pub fn rewind_file(o: &SessionOptions, step: u64) -> String {
    snap_path(o.snapshots.rewind_out.as_str(), step)
}

/// A failure the session reports with the rewind ring's oldest capture (`Event::Rewind`): writes the capture through
/// `store` to `--rewind-out`'s file named for its step ([`rewind_file`]), once (`files` remembers what was written),
/// and returns the lines about it.
pub fn rewind_failure<S: Store + ?Sized>(
    files: &mut RewindFiles,
    store: &S,
    o: &SessionOptions,
    r: &RewindFailure,
) -> RewindSaid {
    rewind_failure_to(files, store, r.capture.as_ref().map(|c| rewind_file(o, c.step)), r)
}

/// [`rewind_failure`], the capture written to `path`: a frontend that names its files itself.
pub fn rewind_failure_to<S: Store + ?Sized>(
    files: &mut RewindFiles,
    store: &S,
    path: Option<String>,
    r: &RewindFailure,
) -> RewindSaid {
    let capture = r.capture.as_ref().zip(path.as_deref()).map(|(c, path)| Capture {
        step: c.step,
        seq: c.seq,
        path,
        bytes: &c.bytes,
    });
    let before = files.n_written;
    let lines = files.failure(store, &r.what, r.step, capture);
    RewindSaid {
        lines,
        written: path.filter(|_| files.n_written > before),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::io;

    use ngfxe_emu_proto::common::HostPath;
    use ngfxe_emu_proto::payload::RewindCapture;
    use ngfxe_host::files::ReadError;

    use super::*;

    fn options(out: Option<&str>) -> SessionOptions {
        let mut o = SessionOptions::default();
        o.snapshots.out = out.map(|p| HostPath(p.to_owned()));
        o
    }

    #[test]
    fn a_snapshots_file_is_the_options_at_the_end_and_named_for_its_step_before() {
        let o = options(Some("run/end.snap"));
        assert_eq!(
            snapshot_file(&o, &SnapshotCause::End, 900).as_deref(),
            Some("run/end.snap")
        );
        assert_eq!(
            snapshot_file(&o, &SnapshotCause::Command, 42).as_deref(),
            Some("run/end-42.snap")
        );
        assert_eq!(snapshot_file(&o, &SnapshotCause::Rewind, 42), None);
        // no file named: none
        for cause in [SnapshotCause::End, SnapshotCause::Command, SnapshotCause::Rewind] {
            assert_eq!(snapshot_file(&options(None), &cause, 1), None);
        }
        // an empty name is the end's alone (the run refuses to create it)
        assert_eq!(snapshot_file(&options(Some("")), &SnapshotCause::Command, 1), None);
        assert_eq!(
            snapshot_file(&options(Some("")), &SnapshotCause::End, 1).as_deref(),
            Some("")
        );
    }

    /// A store that keeps what is written.
    #[derive(Default)]
    struct Kept(RefCell<Vec<(String, usize)>>);

    impl Store for Kept {
        type File = io::Cursor<Vec<u8>>;
        fn read(&self, _: &str, _: Option<u64>) -> Result<Vec<u8>, ReadError> {
            Err(ReadError::Missing)
        }
        fn write(&self, path: &str, bytes: &[u8]) -> io::Result<()> {
            self.0.borrow_mut().push((path.to_owned(), bytes.len()));
            Ok(())
        }
        fn create(&self, _: &str) -> io::Result<Self::File> {
            Err(io::Error::other("no files in place"))
        }
    }

    #[test]
    fn a_rewind_capture_is_written_once_to_the_file_named_for_its_step() {
        let mut o = SessionOptions::default();
        o.snapshots.rewind_out = HostPath("phone/snapshots/rewind.snap".to_owned());
        let r = RewindFailure {
            what: "data abort".to_owned(),
            step: 1_000,
            reset: false,
            restarts: false,
            capture: Some(RewindCapture {
                step: 400,
                seq: 7,
                bytes: vec![1, 2, 3],
            }),
        };
        let (mut files, store) = (RewindFiles::default(), Kept::default());
        let said = rewind_failure(&mut files, &store, &o, &r);
        assert_eq!(said.written.as_deref(), Some("phone/snapshots/rewind-400.snap"));
        assert_eq!(said.lines.len(), 2, "{:?}", said.lines);
        assert!(said.lines[0].starts_with("rewind    data abort at step 1000: the ring's oldest capture, step 400"));
        // the same capture named by a later failure: reported, not written again
        let again = rewind_failure(&mut files, &store, &o, &r);
        assert_eq!(again.written, None);
        assert_eq!(again.lines, said.lines);
        assert_eq!(*store.0.borrow(), [("phone/snapshots/rewind-400.snap".to_owned(), 3)]);
        // a ring with no capture: its line, nothing written
        let none = RewindFailure { capture: None, ..r };
        let said = rewind_failure(&mut files, &store, &o, &none);
        assert_eq!(said.written, None);
        assert_eq!(
            said.lines,
            ["rewind    data abort at step 1000: the ring holds no capture"]
        );
    }
}
