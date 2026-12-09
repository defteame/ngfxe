// SPDX-License-Identifier: MPL-2.0

//! What a running phone keeps: its state (the die's changed blocks, its SIM card, its clock and its other media, as one:
//! every 10 s, and at pause, power-off and close), the DSP translator's profile, LLE mode's whole sounds, and its close.
//!
//! A write the folder refuses, of the state or of any other file of the phone's (its log, a sound), starts an episode:
//! one notice in plain words saying how to keep the moment anyway (a snapshot, written whole as its own file). While it
//! is the state that is refused, the periodic writes retry quietly, each wait twice the last ([`RETRY_FIRST_US`] to
//! [`RETRY_MOST_US`]; a pause, a close, the page hiding its tab or a power-off retry at once). The first that succeeds,
//! with nothing else refused, ends the episode with one more notice. Meanwhile the folder holds the last state kept,
//! whole, and the phone would start from that (`Host::persist`).

use ngfxe_app_model::command::{Notice, PhoneState};
use ngfxe_emu_session::Session;
use ngfxe_hostlink::Opens;

use super::files;
use super::host::{Given, Host, Job, Persist};
use super::takes::{self, Takes};
use super::{BLOCK, Phone};
use crate::{dsp, xlat};

/// How often the kept state is written, microseconds of wall time.
const PERSIST_EVERY_US: u64 = 10_000_000;

/// How long the flash has been quiet when a phone that is stopped is let go, microseconds of the phone's own time
/// ([`Phone::settle`]).
#[cfg(feature = "native")]
const QUIET_US: u64 = 2_000_000;
/// How often it is looked at meanwhile, microseconds of the phone's own time.
#[cfg(feature = "native")]
const LOOK_US: u64 = 100_000;

/// The periodic write's reason (the loop's, every `PERSIST_EVERY_US`): the one an episode's wait holds back.
pub(super) const PERIODIC: &str = "periodic";

/// The first wait after a write that was not kept, and the longest, microseconds of the wall.
pub(super) const RETRY_FIRST_US: u64 = 10_000_000;
pub(super) const RETRY_MOST_US: u64 = 160_000_000;

/// An episode of writes the folder refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Unkept {
    /// When the state the folder holds was kept (seconds since 1970), while it is the state that is refused; `None`
    /// while the state is kept and another of the phone's files is refused.
    since_unix: Option<i64>,
    /// The wait before the next periodic write, and when it is due (wall microseconds).
    wait_us: u64,
    due_us: u64,
}

/// The notice that begins an episode (`why`: the host's words; none said, its own); of a phone that is `closing`, whose
/// moment nothing can keep any more.
fn not_kept(why: &str, closing: bool) -> Notice {
    let why = if why.trim().is_empty() {
        "the storage refused it"
    } else {
        why
    };
    Notice::error(if closing {
        format!("The phone's last changes could not be kept ({why}). It starts again as it was kept before them.")
    } else {
        format!("The phone's state could not be kept ({why}). Save a snapshot to keep this moment.")
    })
}

/// The notice of a phone that is closed, whose last changes were refused for `why`.
#[cfg(target_arch = "wasm32")]
#[must_use]
pub fn last_changes_not_kept(why: &str) -> Notice {
    not_kept(why, true)
}

/// The notice that ends one.
fn kept_again() -> Notice {
    Notice::info("The phone's state is kept again.")
}

/// Whether a write for `why` is made now: always, but a periodic one before its wait is out while the state is refused.
fn due(unkept: Option<&Unkept>, why: &str, now_us: u64) -> bool {
    why != PERIODIC || unkept.is_none_or(|u| u.since_unix.is_none() || now_us >= u.due_us)
}

/// A write refused at `now_us`, the state's (`state`: when the one the folder holds was kept) or another file's: whether
/// an episode begins with it. One already under way has its wait doubled for the state's.
fn refused(unkept: &mut Option<Unkept>, now_us: u64, state: Option<i64>) -> bool {
    let begins = unkept.is_none();
    let u = unkept.get_or_insert(Unkept {
        since_unix: None,
        wait_us: 0,
        due_us: 0,
    });
    u.wait_us = match state {
        Some(_) if u.since_unix.is_some() => (u.wait_us * 2).min(RETRY_MOST_US),
        _ => RETRY_FIRST_US,
    };
    u.due_us = now_us + u.wait_us;
    u.since_unix = state.map(|s| u.since_unix.unwrap_or(s));
    begins
}

/// A write kept: the episode, if any, ended — its notice.
fn kept(unkept: &mut Option<Unkept>) -> Option<Notice> {
    unkept.take().map(|_| kept_again())
}

/// The log's line of a sound kept whole: where it is, and how long it lasts in machine time.
pub(super) fn take_line(path: &str, seconds: f64) -> String {
    format!("SOUND     {path} ({seconds:.2} s of machine time, whole)")
}

/// What the running phone keeps and where.
pub(super) struct Kept {
    /// The kept die's and backup domain's paths, when the state is kept.
    paths: Option<(String, String)>,
    /// The kept state's paths while its keep is not open ([`Phone::keep_off`]), kept from when the host opens it
    /// ([`Phone::keep_on`]).
    wanted: Option<(String, String)>,
    /// Why the state is not kept now ([`Phone::keep_off`]): the status's `not_kept`, the bar's mark.
    not_kept: String,
    /// The die as last written: its changed blocks are found against it.
    shadow: Option<Vec<u8>>,
    /// The folder's die is another (the phone started from a snapshot), or a write of it was refused after it was given:
    /// the next is of the whole.
    whole: bool,
    /// The blocks the writes since the phone opened found changed, each with the phone's own time then.
    changes: files::Changes,
    /// The wall time the kept state was last written at.
    at: u64,
    /// When the kept state was last written (seconds since 1970): the phone's opening, then each write kept.
    unix: i64,
    /// The folder refusing the kept state, since a write that was not kept.
    unkept: Option<Unkept>,
    /// The states still to be kept before a refusal of another file is news: after a keep opened late, whose person was
    /// told that nothing is kept, the first brings what was refused meanwhile up to date.
    catching_up: u8,
    /// Where the DSP translator's profile is kept, and the entries each place holds.
    xlat_profiles: Vec<(String, u32)>,
}

impl Kept {
    /// The kept state at `paths` (none: kept nowhere) and the translator's profile at `xlat_profiles`, last written at
    /// wall time `now` (`unix`: the same moment, seconds since 1970); `as_kept`: the folder's die is the one the phone
    /// starts from.
    pub(super) fn new(
        paths: Option<(String, String)>,
        xlat_profiles: Vec<(String, u32)>,
        (now, unix): (u64, i64),
        as_kept: bool,
    ) -> Kept {
        Kept {
            whole: !as_kept,
            paths,
            wanted: None,
            not_kept: String::new(),
            shadow: None,
            changes: files::Changes::default(),
            at: now,
            unix,
            unkept: None,
            catching_up: 0,
            xlat_profiles,
        }
    }

    /// Why the state is not kept now ([`Phone::keep_off`]), empty while it is: the status's `not_kept`.
    pub(super) fn why_not_kept(&self) -> &str {
        &self.not_kept
    }

    /// Takes the copy the die's changed blocks are found against, where the state is kept: the die as the session `s`
    /// holds it now.
    pub(super) fn copy_die(&mut self, s: &Session) {
        if self.paths.is_some() {
            self.shadow = Some(crate::kept::medium(s).to_vec());
        }
    }

    /// Whether the kept state is due to be written again at the wall time `wall`.
    pub(super) fn due(&self, wall: u64) -> bool {
        wall.saturating_sub(self.at) >= PERSIST_EVERY_US
    }

    /// Writes LLE mode's DSP translator profile into each place it is kept (the phone's folder, its DSP program's) that
    /// holds other entries, one job per place, at the kept state's pace and at the end.
    fn keep_xlat_profile<H: Host>(&mut self, h: &mut H, s: &Session) {
        if self.xlat_profiles.is_empty() {
            return;
        }
        let Some(bytes) = xlat::xlat_profile(s) else {
            return;
        };
        let n = ngfxe_app_shell::dsp::profile_entries(&bytes).unwrap_or(0);
        if n == 0 {
            return;
        }
        for (path, kept) in &mut self.xlat_profiles {
            if *kept != n {
                *kept = n;
                h.job(Job::Write {
                    path: path.clone(),
                    bytes: bytes.clone(),
                });
            }
        }
    }

    /// The die's blocks that differ from the copy (all of them without one of its size, or to be written whole).
    fn dirty(&self, die: &[u8]) -> Vec<usize> {
        match self.shadow.as_ref().filter(|_| !self.whole) {
            Some(sh) => files::differing(die, sh),
            None => (0..die.len().div_ceil(BLOCK)).collect(),
        }
    }

    /// The blocks found changed since the phone opened, each with the phone's own time then.
    pub(super) fn changes(&self) -> &[(usize, u64)] {
        self.changes.all()
    }

    /// The phone went back to a snapshot, its time with it: no change of a block is known any more.
    pub(super) fn forget_changes(&mut self) {
        self.changes.forget();
    }

    /// The die's `blocks` written: the copy holds them as `die` has them (the whole die, without a copy of its size).
    fn written(&mut self, die: &[u8], blocks: &[usize]) {
        self.whole = false;
        if let Some(sh) = self.shadow.as_mut().filter(|sh| sh.len() == die.len()) {
            files::lay(sh, die, blocks);
        } else {
            self.shadow = Some(die.to_vec());
        }
    }
}

impl<E: Opens> Phone<E> {
    /// The machine-behaviour number of the machine this phone runs (its node kind's): what its kept state is written
    /// under (`ngfxe_app_shell::kept::FILE`).
    #[must_use]
    pub fn behaviour(&self) -> u32 {
        self.s.behaviour()
    }

    /// The medium the phone's folder keeps, as the session holds it now (its whole die: [`crate::kept::medium`]): what
    /// a host writes as the kept die when the phone opens, before any block is written in place.
    #[must_use]
    pub fn kept_medium(&self) -> std::borrow::Cow<'_, [u8]> {
        crate::kept::medium(&self.s)
    }

    /// A whole sound (LLE mode): into the folder's `sounds/` (deleting the oldest beyond the phone's count), to the
    /// page (which lists it to play and save) and the log (`take_line`); no notice, since it is no news to interrupt
    /// the person for.
    pub(super) fn kept_take<H: Host>(&mut self, h: &mut H, c: &takes::Closed) {
        let path = self.stamped(h, takes::DIR, takes::PREFIX, ".wav");
        h.job(Job::Write {
            path: path.clone(),
            bytes: c.wav.clone(),
        });
        for old in self.folder_takes.written(path.clone()) {
            h.job(Job::Remove { path: old });
        }
        h.download(ngfxe_app_model::store::layout::name_of(&path), c.wav.clone());
        self.log(h, vec![take_line(&path, c.seconds())]);
    }

    /// Closes the open take, if any (a pause, a restore, the session's end).
    pub(super) fn close_take<H: Host>(&mut self, h: &mut H) {
        if dsp::AVAILABLE
            && let Some(c) = self.takes.as_mut().and_then(Takes::close)
        {
            self.kept_take(h, &c);
        }
    }

    /// When the state in the phone's folder was kept (seconds since 1970), where a later write failed: *Export phone
    /// instance* then holds an older state than the running phone.
    #[must_use]
    pub fn unkept_since(&self) -> Option<i64> {
        self.kept.unkept.as_ref().and_then(|u| u.since_unix)
    }

    /// What is small and kept with the die, as the session holds it now: the SIM card's contents and the clock at the time
    /// `unix`, each by its path in storage. Nothing where the state is kept nowhere.
    #[must_use]
    pub fn kept_with(&self, unix: i64) -> Vec<(String, Vec<u8>)> {
        let Some((die_path, rtc_path)) = self.kept.paths.as_ref().or(self.kept.wanted.as_ref()) else {
            return Vec::new();
        };
        let cell = ngfxe_hostlink::frontend::inputs::backup_cell(&self.s.rtc());
        let rtc = ngfxe_host::rtc::to_native_text(&ngfxe_host::rtc::format(&cell, unix));
        let mut with = vec![(rtc_path.clone(), rtc)];
        with.extend(crate::kept::card(&self.s, die_path));
        with
    }

    /// Keeps nothing from now on (`why`: the bar's mark and the status's `not_kept` show it): the host could not open
    /// the phone's kept state and said so (the phone runs unkept, with no write tried and so no repeated notices), or
    /// another tab took the phone over. [`Phone::keep_on`] resumes keeping.
    pub fn keep_off(&mut self, why: &str) {
        if let Some(k) = self.kept.paths.take() {
            self.kept.wanted = Some(k);
        }
        self.kept.shadow = None;
        self.kept.unkept = None;
        why.clone_into(&mut self.kept.not_kept);
    }

    /// Whether the phone's state is wanted kept but its keep is not open ([`Phone::keep_off`]).
    #[must_use]
    pub fn keep_wanted(&self) -> bool {
        self.kept.wanted.is_some()
    }

    /// Keeps the state from now on: the host opened its keep after all, writing its die whole as `medium` (the base
    /// each commit is diffed against). Reported once; `false` where nothing waited to be kept.
    pub fn keep_on<H: Host>(&mut self, h: &mut H, medium: Vec<u8>) -> bool {
        let Some(k) = self.kept.wanted.take() else {
            return false;
        };
        self.kept.paths = Some(k);
        self.kept.shadow = Some(medium);
        self.kept.whole = false;
        self.kept.catching_up = 2;
        // what lies beside the die written whole at the next write
        self.beside.forget();
        self.kept.not_kept.clear();
        self.kept.unix = h.unix();
        self.kept.at = h.wall_us();
        Self::notice(h, Notice::info("This phone's state is kept from now on."));
        self.publish_status(h, true);
        true
    }

    /// Writes the kept state now: the die's changed blocks, the SIM card, the clock and the other media, as one.
    pub(super) fn persist<H: Host>(&mut self, h: &mut H, why: &str) {
        self.look_kept(h);
        self.kept.at = h.wall_us();
        if !due(self.kept.unkept.as_ref(), why, self.kept.at) {
            return;
        }
        self.kept.keep_xlat_profile(h, &self.s);
        let Some((die_path, _)) = self.kept.paths.clone() else {
            self.feed_unkept(h);
            return;
        };
        if self.s.status().broken.is_some() {
            return;
        }
        let t = h.wall_us();
        let die = crate::kept::medium(&self.s);
        let blocks = self.kept.dirty(&die);
        let unix = h.unix();
        let given = h.persist(&Persist {
            dir: &self.dir,
            die_path: &die_path,
            die: &die,
            whole: self.kept.whole,
            blocks: &blocks,
            with: &self.kept_with(unix),
            media: &self.beside.changed(&self.s, &die_path),
            unix,
        });
        match given {
            Ok(given) => {
                self.kept.written(&die, &blocks);
                self.kept.changes.seen(&blocks, self.s.status().guest_us);
                self.stats.persists += 1;
                self.stats.blocks += blocks.len() as u64;
                if given == Given::Kept {
                    self.was_kept(h, unix);
                }
                self.feed_kept(h, &blocks);
            }
            Err(e) => {
                self.beside.forget();
                self.was_refused(h, &e, true);
                self.feed_unkept(h);
            }
        }
        let held = h.wall_us().saturating_sub(t);
        self.stats.persist_max_us = self.stats.persist_max_us.max(held);
        // the page's counters say it at once (a paused phone posts nothing else)
        self.publish_stats(h);
    }

    /// The state of the time `unix` is kept: an episode ends, unless another of the phone's files is refused.
    fn was_kept<H: Host>(&mut self, h: &mut H, unix: i64) {
        self.kept.unix = unix;
        let late = self.kept.catching_up > 0;
        self.kept.catching_up = self.kept.catching_up.saturating_sub(1);
        match h.refusal().filter(|_| !late) {
            Some(why) => self.was_refused(h, &why, false),
            None => {
                if let Some(n) = kept(&mut self.kept.unkept) {
                    Self::notice(h, n);
                }
            }
        }
    }

    /// The state (`state`), or another of the phone's files, was refused: said where an episode begins with it.
    fn was_refused<H: Host>(&mut self, h: &mut H, why: &str, state: bool) {
        if !state {
            // another medium of the die may be what was refused: written again with the next state
            self.beside.forget();
        }
        let since = state.then_some(self.kept.unix);
        if refused(&mut self.kept.unkept, h.wall_us(), since) {
            Self::notice(h, not_kept(why, self.closed));
        }
    }

    /// What became of the states given and not answered at once, and of the phone's other files: said as [`persist`] says
    /// it. A host that answers later calls this once it has.
    ///
    /// [`persist`]: Host::persist
    pub fn look_kept<H: Host>(&mut self, h: &mut H) {
        while let Some(r) = h.kept_late() {
            match r {
                Ok(unix) => self.was_kept(h, unix),
                Err(why) => {
                    // nothing of it is in the folder
                    self.kept.whole = true;
                    self.beside.forget();
                    self.was_refused(h, &why, true);
                }
            }
        }
        if self.kept.paths.is_some()
            && !self.closed
            && self.kept.unkept.is_none()
            && self.kept.catching_up == 0
            && let Some(why) = h.refusal()
        {
            self.was_refused(h, &why, false);
        }
    }

    /// Lets a phone that is about to be closed finish what it writes: it runs on at full speed, without sound, until its
    /// flash has been quiet for `QUIET_US`, for `most_us` of the wall at most. The phone answers (a photo saved, a file
    /// received) before its flash holds it, so a phone stopped at once could cut its newest file short. Nothing for one
    /// that is off, that has ended, or that has written nothing lately.
    #[cfg(feature = "native")]
    pub fn settle<H: Host>(&mut self, h: &mut H, most_us: u64) {
        use ngfxe_emu_proto::payload::PowerState;
        use ngfxe_emu_session::GuestDuration;

        let at_rest = |p: &Self| {
            let st = p.s.status();
            p.closed || p.ended || st.power == PowerState::Off || st.broken.is_some()
        };
        if at_rest(self) || self.kept.paths.is_none() {
            return;
        }
        let begun = h.wall_us();
        let now = self.s.status().guest_us;
        // changed since the last write of the kept state, or at one before it
        let mut seen = crate::kept::medium(&self.s).into_owned();
        let mut changed = if self.kept.dirty(&seen).is_empty() {
            self.kept.changes().iter().map(|(_, at)| *at).max().unwrap_or(0)
        } else {
            now
        };
        let quiet = |now: u64, changed: u64| changed == 0 || now.saturating_sub(changed) >= QUIET_US;
        if quiet(now, changed) {
            return;
        }
        self.fast = true;
        self.vibra_none(h);
        self.pause_quietly(false, h);
        self.anchor(h);
        while !at_rest(self) && h.wall_us().saturating_sub(begun) < most_us {
            self.slice(GuestDuration::Micros(LOOK_US), h);
            let now = self.s.status().guest_us;
            let die = crate::kept::medium(&self.s);
            let blocks = files::differing(&die, &seen);
            if !blocks.is_empty() {
                changed = now;
                files::lay(&mut seen, &die, &blocks);
            } else if quiet(now, changed) {
                break;
            }
        }
    }

    /// Ends the session as closing its window does: the run's end (its lines to the log, the links reported), then what
    /// a close leaves (the die and the backup domain) and the state [`PhoneState::Closed`].
    pub fn close<H: Host>(&mut self, h: &mut H) {
        if self.closed {
            return;
        }
        self.closed = true;
        self.s.end();
        self.drain(h);
        // the motor's state no longer on the sound's way (`vibra`)
        self.vibra_none(h);
        self.close_take(h);
        self.persist(h, "close");
        // LLE mode's DSP translator counts, to the log (blocks entered, instructions run translated, blocks made, the
        // warm start): the process's work, never state
        if let Some(rep) = xlat::xlat_report(&self.s) {
            self.log(h, rep.lines().map(str::to_owned).collect());
        }
        if let Some(l) = self.s.rewind_report(self.rewind_written.n_written) {
            self.log(h, vec![l]);
        }
        self.publish_stats(h);
        self.set_state(h, PhoneState::Closed);
    }
}

#[cfg(test)]
mod tests {
    use super::{PERIODIC, RETRY_FIRST_US, RETRY_MOST_US, due, kept, not_kept, refused, take_line};

    #[test]
    fn a_write_not_kept_is_said_once_tried_again_ever_later_and_its_end_said() {
        let mut u = None;
        // the first refusal: one notice, which says how to keep the moment
        assert!(refused(&mut u, 1_000, Some(1_700_000_000)), "the episode begins");
        let n = not_kept("the disk is full", false);
        assert!(n.error);
        assert_eq!(
            n.text,
            "The phone's state could not be kept (the disk is full). Save a snapshot to keep this moment."
        );
        assert_eq!(u.as_ref().and_then(|u| u.since_unix), Some(1_700_000_000));
        // the periodic writes wait, each wait twice the last up to the longest; the others go at once
        let mut now = 1_000;
        let mut waits = Vec::new();
        for _ in 0..7 {
            let at = u.as_ref().unwrap().due_us;
            assert!(!due(u.as_ref(), PERIODIC, at - 1));
            assert!(due(u.as_ref(), "pause", now) && due(u.as_ref(), "close", now) && due(u.as_ref(), "asked", now));
            assert!(due(u.as_ref(), PERIODIC, at));
            waits.push(at - now);
            now = at;
            assert!(!refused(&mut u, now, Some(0)), "no notice while it lasts");
        }
        assert_eq!(
            waits,
            [10, 20, 40, 80, 160, 160, 160].map(|s| s * 1_000_000),
            "from {RETRY_FIRST_US} to {RETRY_MOST_US}"
        );
        assert_eq!(
            u.as_ref().and_then(|u| u.since_unix),
            Some(1_700_000_000),
            "the first's"
        );
        // the state kept again: the episode's end, said once
        let n = kept(&mut u).expect("its end");
        assert!(!n.error);
        assert_eq!(n.text, "The phone's state is kept again.");
        assert!(u.is_none() && kept(&mut u).is_none());
        assert!(due(None, PERIODIC, 0));
        assert_eq!(
            not_kept("", true).text,
            "The phone's last changes could not be kept (the storage refused it). It starts again as it was kept before \
             them."
        );
    }

    /// The log refused, then the state, then the log alone again: one episode, and while the state is kept its writes
    /// keep their pace.
    #[test]
    fn whatever_is_refused_is_one_episode() {
        let mut u = None;
        assert!(refused(&mut u, 0, None));
        assert!(due(u.as_ref(), PERIODIC, 1), "the state is kept as ever");
        assert!(u.as_ref().is_some_and(|u| u.since_unix.is_none()));
        assert!(!refused(&mut u, 10, Some(99)));
        assert_eq!(u.as_ref().and_then(|u| u.since_unix), Some(99));
        assert!(!due(u.as_ref(), PERIODIC, 11));
        assert!(!refused(&mut u, 20, None));
        assert!(u.as_ref().is_some_and(|u| u.since_unix.is_none()) && due(u.as_ref(), PERIODIC, 21));
        assert!(kept(&mut u).is_some());
    }

    #[test]
    fn a_sound_kept_whole_is_the_logs_line_with_its_place_and_its_length() {
        assert_eq!(
            take_line("phones/p/sounds/sound-lle-20261107-120000.wav", 1.234),
            "SOUND     phones/p/sounds/sound-lle-20261107-120000.wav (1.23 s of machine time, whole)"
        );
    }
}
