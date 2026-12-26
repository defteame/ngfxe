// SPDX-License-Identifier: MPL-2.0

//! The running phone's record of its folder's snapshots: those the folder holds (*Load the last snapshot*), the names
//! the person gave the next ones and whether one was written, and the stamped names of the files the phone writes into
//! its folder, none used twice in a session: the captures from before its failures too.

use std::collections::{BTreeSet, VecDeque};

use ngfxe_emu_proto::payload::RewindCapture;
use ngfxe_hostlink::{Opens, frontend};

use super::Phone;
use super::host::Host;
use crate::dsp;

/// The folder's snapshots and the names used in it.
pub(super) struct SnapshotBook {
    /// The snapshots the folder holds, oldest first.
    snapshots: Vec<String>,
    /// The names in the folder this session knows: its snapshots', then every file it stamped.
    names: BTreeSet<String>,
    /// The names the snapshots asked for next are given, in the order they were asked for.
    asked: VecDeque<Option<String>>,
    /// A snapshot of the person's was written since [`Phone::take_snapshot_saved`].
    saved: bool,
    /// The options name a rewind ring of their own, whose captures go where they say.
    own_ring: bool,
    /// The rewind ring's last capture given a file: its number and the file.
    capture: Option<(u64, String)>,
    /// A capture was given to the keeper since [`Phone::take_captured`].
    pub(super) captured: bool,
}

impl SnapshotBook {
    /// The book of a folder holding `snapshots`, oldest first; `own_ring`: the options name a rewind ring.
    pub(super) fn new(snapshots: Vec<String>, own_ring: bool) -> SnapshotBook {
        let names = snapshots
            .iter()
            .map(|p| ngfxe_app_model::store::layout::name_of(p).to_owned())
            .collect();
        SnapshotBook {
            snapshots,
            names,
            asked: VecDeque::new(),
            saved: false,
            own_ring,
            capture: None,
            captured: false,
        }
    }

    /// A snapshot of the person's written to `path`: recorded, returning the name it was asked for, if any, to keep
    /// beside it.
    pub(super) fn saved(&mut self, path: String) -> Option<String> {
        let name = self.asked.pop_front().flatten();
        self.saved = true;
        self.snapshots.push(path);
        name
    }
}

impl<E: Opens> Phone<E> {
    /// The folder's newest snapshot, if any (*Load the last snapshot*): of the phone's own mode where there is one (an
    /// LLE phone's `snap-lle-…`, the stand-in's `snap-…`; [`dsp::snapshot_of`]), else the folder's newest.
    #[must_use]
    pub fn newest_snapshot(&self) -> Option<&str> {
        self.book
            .snapshots
            .iter()
            .rev()
            .find(|p| dsp::snapshot_of(&self.dsp, ngfxe_app_model::store::layout::name_of(p)))
            .or_else(|| self.book.snapshots.last())
            .map(String::as_str)
    }

    /// Gives the name the next snapshot asked for
    /// ([`PhoneCmd::SaveSnapshot`](ngfxe_app_model::command::PhoneCmd::SaveSnapshot)), kept beside its file
    /// (`<file>.name`) and written after it. A host calls this before each save, with the name or none.
    pub fn name_next_snapshot(&mut self, name: Option<String>) {
        let name = name
            .map(|n| ngfxe_app_model::folder::clean_name(&n))
            .filter(|n| !n.is_empty());
        self.book.asked.push_back(name);
    }

    /// Whether a snapshot of the person's was written since the last call (the host lists the phone's snapshots again
    /// once its keeper wrote it).
    pub fn take_snapshot_saved(&mut self) -> bool {
        core::mem::take(&mut self.book.saved)
    }

    /// Whether a capture from before a failure was given to the keeper since the last call (the host lets the folder's
    /// oldest go once it is written, `Job::Capture`, and lists the phone's snapshots again).
    pub fn take_captured(&mut self) -> bool {
        core::mem::take(&mut self.book.captured)
    }

    /// The file of the rewind ring's capture `c`: named for the time of the first failure that names it, as a snapshot
    /// is for its own, and the same for a later one; where the options' own ring puts it, if they name one.
    pub(super) fn capture_file<H: Host>(&mut self, h: &H, c: &RewindCapture) -> String {
        if self.book.own_ring {
            return frontend::rewind_file(self.s.options(), c.step);
        }
        if let Some((_, file)) = self.book.capture.as_ref().filter(|(seq, _)| *seq == c.seq) {
            return file.clone();
        }
        let prefix = format!("rewind{}", dsp::mark(&self.dsp));
        let file = self.stamped(h, ngfxe_app_model::folder::SNAPSHOTS_DIR, &prefix, ".snap");
        self.book.capture = Some((c.seq, file.clone()));
        file
    }

    /// The file of the last capture from before a failure this session kept, if any.
    #[must_use]
    pub fn last_capture(&self) -> Option<&str> {
        self.book.capture.as_ref().map(|(_, file)| file.as_str())
    }

    /// A snapshot of the folder deleted: *Load the last snapshot* no longer finds it.
    pub fn forget_snapshot(&mut self, path: &str) {
        self.book.snapshots.retain(|p| p != path);
    }

    /// A stamped name in `sub` of the folder, not used in this session.
    pub(super) fn stamped<H: Host>(&mut self, h: &H, sub: &str, prefix: &str, ext: &str) -> String {
        let unix = u64::try_from(h.unix()).unwrap_or(0);
        let name = ngfxe_app_model::folder::stamped(prefix, ext, ngfxe_app_model::folder::civil(unix), |n| {
            self.book.names.contains(n)
        });
        self.book.names.insert(name.clone());
        format!("{}/{sub}/{name}", self.dir)
    }
}
