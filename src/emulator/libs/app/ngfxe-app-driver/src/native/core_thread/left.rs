// SPDX-License-Identifier: MPL-2.0

//! The moment a phone was left in, as the desktop's folders hold it (`ngfxe_app_shell::resume`): told the page at
//! `hello`, gone on from at a start that asks for it (`RestartFrom::Resume`), taken out at any other. Only for a core
//! that keeps moments ([`crate::native::Options::resume`]); without, none of it is looked at.

use std::io::Read as _;
use std::path::{Path, PathBuf};

use ngfxe_app_model::command::Notice;
use ngfxe_app_proto::library::LeftPhone;
use ngfxe_app_shell::image::PhoneImage;
use ngfxe_app_shell::native::folders::{PhoneDir, write_atomic};
use ngfxe_app_shell::native::launch;
use ngfxe_app_shell::resume::{self, Asked, Held, Unusable};
use ngfxe_app_shell::startdie::Start;
use ngfxe_emu_session::open::media::{MMC, SIM, beside};
use ngfxe_host::files::{ReadError, read_again};

use super::Core;
use crate::driver::{MomentFile, MomentPlace};

/// A moment a start goes on from: read, held to the folder's memory, and marked as tried.
pub(super) struct Left {
    /// The machine's snapshot.
    pub(super) snapshot: Vec<u8>,
    /// The flash image its session started from, by its path, and its bytes where they are read already.
    pub(super) from: PathBuf,
    pub(super) die: Option<Vec<u8>>,
    /// That start, for the replays to keep.
    pub(super) start: Start,
    /// What the folder holds of the phone's memory.
    held: Held,
    left_unix: i64,
}

/// What the folder `dir` holds of its phone's memory now, the SIM card's contents among it where the phone has one in;
/// `None` where it holds no flash, or a file of it does not read.
pub(super) fn held_in(dir: &PhoneDir, sim: bool) -> Option<Held> {
    let die = std::fs::read(dir.die()).ok().filter(|d| !d.is_empty())?;
    held_with(dir, &die, sim)
}

/// The same, its flash read already.
pub(super) fn held_with(dir: &PhoneDir, die: &[u8], sim: bool) -> Option<Held> {
    let card = match sim.then(|| read_again(&slot(dir, SIM), None)) {
        None | Some(Err(ReadError::Missing)) => None,
        Some(Ok(b)) => Some(b),
        Some(Err(_)) => return None,
    };
    Some(Held::of(die, card.as_deref()))
}

/// The file of the slot `own` beside the phone's kept flash.
fn slot(dir: &PhoneDir, own: &str) -> String {
    beside(&dir.die().display().to_string(), own)
}

/// The start a phone goes on with, as it asks for it.
pub(super) struct Wanted<'a> {
    pub(super) dir: &'a PhoneDir,
    pub(super) img: &'a PhoneImage,
    /// The options its session is opened with ([`resume::options_of`]).
    pub(super) options: [u8; 32],
    pub(super) keeps: bool,
    pub(super) sim: bool,
}

impl Core {
    /// The phone whose moment was kept last and is there still (at `hello`): the page starts it from there. Whether it can
    /// be gone on from is looked at then.
    pub(super) fn left_phone(&self) -> Option<LeftPhone> {
        self.moments_every?;
        std::fs::read_dir(self.roots.phones())
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let dir = PhoneDir::new(e.path());
                let mut head = Vec::new();
                let f = std::fs::File::open(dir.left()).ok()?;
                f.take(resume::WHOSE as u64).read_to_end(&mut head).ok()?;
                let r = resume::whose(&head).filter(|r| r.phone == dir.slug())?;
                Some(LeftPhone {
                    key: ngfxe_app_shell::cards::phone_key(&r.phone),
                    left_unix: r.left_unix,
                })
            })
            .max_by_key(|l| l.left_unix)
    }

    /// The moment the phone goes on from, marked as tried; or why it starts from its kept memory.
    pub(super) fn left(&self, w: &Wanted<'_>) -> Result<Left, Unusable> {
        let dir = w.dir;
        // the flash and the SIM card are all of a phone's memory that a moment is held to
        let more = ngfxe_app_model::store::layout::MEDIA_BESIDE_IMAGE.iter().chain([&MMC]);
        if self.moments_every.is_none() || !w.keeps || more.into_iter().any(|s| Path::new(&slot(dir, s)).exists()) {
            return Err(Unusable::NotKept);
        }
        let file = match read_again(&dir.left().display().to_string(), None) {
            Ok(b) => b,
            Err(ReadError::Missing) => return Err(Unusable::None),
            Err(_) => return Err(Unusable::Damaged),
        };
        let (r, snapshot) = resume::read(&file)?;
        let phone = dir.slug();
        let asked = Asked {
            phone: &phone,
            version: env!("CARGO_PKG_VERSION"),
            behaviour: crate::kept::behaviour_of(Some(w.img)),
            options: w.options,
            tried: dir.left_tried().exists(),
        };
        let mut held = None;
        resume::usable(&r, &asked, || {
            held = held_in(dir, w.sim);
            held.as_ref().map(Held::digest)
        })?;
        let held = held.ok_or(Unusable::SavedSince)?;
        let die = ngfxe_emu_session::snapshot::die_of(snapshot).ok_or(Unusable::Damaged)?;
        // among the replays' flashes, then the image the phone runs from, then the one it was made from
        let made_from = || {
            let folder = self.folders.iter().find(|f| f.slug == phone)?;
            Some(folder.image(&self.facts)?.img.path.clone())
        };
        let start = launch::start_die(&dir.replays(), &w.img.path, die, |_| true)
            .or_else(|| launch::start_die(&dir.replays(), &made_from()?, die, |_| true));
        let (from, bytes) = match start {
            Some((p, b)) => (p, Some(b)),
            // an image that is no whole flash is laid by the session, which holds the moment to what it laid
            None if !w.img.whole_die => (w.img.path.clone(), None),
            None => return Err(Unusable::NoStart),
        };
        // from here on it counts as tried until the phone has run for a while
        write_atomic(
            &dir.left_tried(),
            b"ngfxe went on from this moment and has not run for long yet\n",
        )
        .map_err(Unusable::Refused)?;
        Ok(Left {
            snapshot: snapshot.to_vec(),
            from,
            die: bytes,
            start: Start { die, card: None },
            held,
            left_unix: r.left_unix,
        })
    }

    /// The phone in `dir` does not go on from a moment: what is kept of one goes, before the phone starts.
    pub(super) fn left_gone(&self, dir: &PhoneDir) {
        if let Some(m) = &self.services.moments {
            m.take(MomentFile::Gone {
                paths: [dir.left(), dir.left_tried()].map(|p| super::slash(&p)).to_vec(),
            });
            let _ = m.wait(super::KEEPER_WAIT);
        }
    }

    /// Where the phone that starts keeps its moments. `held`: what its folder holds of its memory, where it starts with
    /// that; `left`: the moment it goes on from; `why`: why it goes on from none, where one was asked for.
    pub(super) fn moments(
        &self,
        w: &Wanted<'_>,
        held: Option<Held>,
        left: Option<&Left>,
        why: Option<&Unusable>,
    ) -> Option<Box<MomentPlace>> {
        let every_us = self.moments_every.filter(|_| w.keeps)?;
        let said = match (left, why) {
            (Some(l), _) => Some(format!(
                "RESUME    goes on from the moment kept at {} (seconds since 1970)",
                l.left_unix
            )),
            (None, Some(why)) => Some(format!("RESUME    from power-on: {}", why.reason())),
            (None, None) => None,
        };
        Some(Box::new(MomentPlace {
            path: super::slash(&w.dir.left()),
            tried: super::slash(&w.dir.left_tried()),
            phone: w.dir.slug(),
            options: w.options,
            held: left.map(|l| l.held.clone()).or(held),
            every_us,
            went_on: left.is_some(),
            said,
        }))
    }

    /// The person is told why the phone starts again, where there was a moment to go back to.
    pub(super) fn starts_again(&self, why: &Unusable) {
        if let Some(words) = why.words() {
            self.notice(Notice::info(words));
        }
    }
}
