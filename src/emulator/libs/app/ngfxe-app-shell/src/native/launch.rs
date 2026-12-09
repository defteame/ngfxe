// SPDX-License-Identifier: MPL-2.0

//! A launch over the desktop's folders: the plan both hosts make ([`crate::launch`]: the session's options, what the
//! session starts from, what is kept) with this host's paths, and the phone folder's replay folders on disk.

use std::path::{Path, PathBuf};

use ngfxe_emu_proto::common::{PlugAction, PlugAt};
use ngfxe_emu_proto::options::SessionOptions;

use crate::launch::{Place, replay_numbers, replays};
use crate::native::folders::PhoneDir;
use crate::native::images::PhoneImage;
use crate::startdie;
use ngfxe_app_model::folder;
use ngfxe_app_model::options::PhoneOptions;

/// What a launch starts from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launch {
    /// The session's options.
    pub options: SessionOptions,
    /// The file the session starts from: the image, or the phone's kept die.
    pub from: PathBuf,
    /// Where the die is kept (written incrementally and at the end), if it is.
    pub keep_die: Option<PathBuf>,
    /// Where the backup domain is kept, if it is.
    pub keep_rtc: Option<PathBuf>,
    /// It starts from the kept die.
    pub from_kept_die: bool,
    /// What the options asked for that the board cannot honour (`PhoneOptions::fitted`), reported by the host as
    /// notices.
    pub notes: Vec<String>,
    /// The plugs the phone was left with, put back at its first step ([`crate::launch::Plan::plugs`]).
    pub plugs: Vec<(PlugAt, PlugAction)>,
    /// The settings of its world it was left with, given at its first step ([`crate::launch::Plan::sensors`]).
    pub sensors: Vec<(u16, i32)>,
}

impl Launch {
    /// Whether anything is kept.
    #[must_use]
    pub fn keeps(&self) -> bool {
        self.keep_die.is_some() || self.keep_rtc.is_some()
    }
}

/// The session options for `img` run with `o` as the phone in `dir` ([`crate::launch::plan`], with `dir`'s paths).
///
/// # Errors
/// In the launcher's words: the image cannot run, or the options do not check.
pub fn plan(img: &PhoneImage, o: &PhoneOptions, dir: &PhoneDir) -> Result<Launch, String> {
    let (die, rtc) = (dir.die(), dir.rtc());
    let p = crate::launch::plan(
        img,
        o,
        &Place {
            image: &img.path.display().to_string(),
            slug: &dir.slug(),
            die: &die.display().to_string(),
            rtc: &rtc.display().to_string(),
            has_die: dir.has_die(),
            empty_die: dir.die_is_empty(),
        },
        |p| Path::new(p).is_file(),
    )?;
    Ok(Launch {
        options: p.options,
        from: if p.from_kept_die { die.clone() } else { img.path.clone() },
        keep_die: p.keep.then_some(die),
        keep_rtc: p.keep.then_some(rtc),
        from_kept_die: p.from_kept_die,
        notes: p.notes,
        plugs: p.plugs,
        sensors: p.sensors,
    })
}

/// The replay folders' numbers of a phone folder: its `replays/` entries whose names are numbers
/// ([`crate::launch::replay_numbers`]).
#[must_use]
pub fn replay_numbers_in(root: &Path) -> Vec<u64> {
    replay_numbers(
        std::fs::read_dir(root)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned()),
    )
}

/// The start die whose hash is `die`, as a snapshot's head names it ([`startdie`]), and its bytes: among the replay
/// folders in `replays`, newest first, then `image`.
#[must_use]
pub fn start_die(replays: &Path, image: &Path, die: u64) -> Option<(PathBuf, Vec<u8>)> {
    let start = |n: u64| replays.join(n.to_string()).join(folder::START_DIE);
    let all = startdie::candidates(replay_numbers_in(replays), start, image.to_path_buf());
    startdie::find(all, die, |c| std::fs::read(c).ok())
}

/// The next free replay folder, pruning the oldest beyond [`ngfxe_app_model::folder::REPLAYS_KEPT`] (counting the new
/// one) ([`crate::launch::replays`]'s rule).
pub fn next_replay(dir: &PhoneDir) -> PathBuf {
    let root = dir.replays();
    let r = replays(replay_numbers_in(&root));
    for old in r.pruned {
        let _ = std::fs::remove_dir_all(root.join(old.to_string()));
    }
    root.join(r.next.to_string())
}

/// The start die the newest replay folder keeps (a session from the kept die copies it there), if any; the newest is
/// [`crate::launch::replays`]'s `last`.
#[must_use]
pub fn last_replay_start(dir: &PhoneDir) -> Option<PathBuf> {
    let root = dir.replays();
    let last = replays(replay_numbers_in(&root)).last?;
    let p = root.join(last.to_string()).join(folder::START_DIE);
    p.is_file().then_some(p)
}
