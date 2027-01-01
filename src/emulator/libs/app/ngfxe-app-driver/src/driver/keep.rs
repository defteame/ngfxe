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

use super::again::Written;
use super::files;
use super::host::{Given, Host, Job, Persist};
use super::takes::{self, Takes};
use super::{BLOCK, PageEvent, Phone, start};
use crate::{dsp, xlat};

/// How often the kept state is written, microseconds of wall time.
const PERSIST_EVERY_US: u64 = 10_000_000;

/// How long the flash has been quiet when a phone that is stopped is let go, microseconds of the phone's own time
/// ([`Phone::settle_begin`]).
const QUIET_US: u64 = 2_000_000;

/// How long a phone that is stopped may finish what it writes, microseconds of the wall ([`Phone::settle_begin`]): for
/// a computer that runs it well below real time. Any other is through long before.
const SETTLE_US: u64 = 15_000_000;
/// The same for one stopped in the first [`STARTING_US`] after it was switched on. It writes all the time then, longest at
/// its first start, and none of it is its person's.
const START_SETTLE_US: u64 = 5_000_000;
/// How long a phone counts as starting there, microseconds of its own time: before it takes a key or a file.
const STARTING_US: u64 = 5_000_000;
/// How often it is looked at meanwhile, microseconds of the phone's own time.
const LOOK_US: u64 = 100_000;
/// How long after the press that takes a photo the phone may still have to take it, and writes only what is not of the
/// photo, microseconds of its own time: the 6600, the 7610 and the 9500 set their camera to a photo's size within 0.9 s
/// and first write the photo 1.3 to 4.2 s after the press \[C:run: stopped 0.5 s after it, a look every 0.1 s\].
const TAKING_US: u64 = 1_000_000;

/// How long the phone's memory has been still when it has finished writing ([`Phone::finish_writing`]), microseconds of its
/// own time: as for the files read from it (`ngfxe_app_files::reader::QUIET_US`) and for its card
/// ([`Phone::card_busy`]).
const STILL_US: u64 = 7_000_000;
/// How often it is looked at meanwhile, microseconds of the wall and of the phone's own time, whichever is over first: a
/// change counts from the look that sees it, and at full speed a phone that does nothing lives through most of a minute in
/// one second of the wall.
const FINISH_LOOK_US: u64 = 1_000_000;
/// How long it is waited for at most: microseconds of the phone's own time, so that a slow host waits as long for it, and
/// of the wall.
const FINISH_MOST_US: u64 = 60_000_000;
const FINISH_WALL_US: u64 = 300_000_000;

/// A wait for the phone to finish what it writes ([`Phone::finish_writing`]).
#[derive(Copy, Clone, Debug)]
pub(super) struct Finishing {
    /// When its memory is looked at next: wall microseconds, and microseconds of the phone's own time.
    look_us: u64,
    look_guest_us: u64,
    /// When the wait is given up, wall microseconds.
    until_us: u64,
    /// When the wait is given up, microseconds of the phone's own time.
    until_guest_us: u64,
}

impl Finishing {
    /// Asked for at `now`, the wall's time, and at `guest`, the phone's own: its first look is due.
    fn asked(now: u64, guest: u64) -> Finishing {
        Finishing {
            look_us: now,
            look_guest_us: guest,
            until_us: now + FINISH_WALL_US,
            until_guest_us: guest.saturating_add(FINISH_MOST_US),
        }
    }

    /// Whether a look is due. The next one is counted from it.
    fn looks(&mut self, now: u64, guest: u64) -> bool {
        let due = now >= self.look_us || guest >= self.look_guest_us;
        if due {
            self.look_us = now + FINISH_LOOK_US;
            self.look_guest_us = guest.saturating_add(FINISH_LOOK_US);
        }
        due
    }

    /// Whether it has been waited for long enough.
    fn late(&self, now: u64, guest: u64) -> bool {
        now >= self.until_us || guest >= self.until_guest_us
    }
}

/// The periodic write's reason (the loop's, every `PERSIST_EVERY_US`): the one an episode's wait holds back.
pub(super) const PERIODIC: &str = "periodic";

/// The first wait after a write that was not kept, and the longest, microseconds of the wall.
pub(super) const RETRY_FIRST_US: u64 = 10_000_000;
pub(super) const RETRY_MOST_US: u64 = 160_000_000;

/// Why a file is refused that is no longer there: a browser deletes a site's files all at once, under a running phone too.
pub(crate) const GONE: &str = "its file is gone";

/// An episode of writes the folder refused.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Unkept {
    /// When the state the folder holds was kept (seconds since 1970), while it is the state that is refused; `None`
    /// while the state is kept and another of the phone's files is refused.
    since_unix: Option<i64>,
    /// Why the last write was refused, and how many in a row left the state unkept: the state's own, and another file's
    /// that is gone.
    why: String,
    lost: u32,
    /// Another of the phone's files is gone ([`GONE`]), one that is made where it isn't there: so its folder is, and
    /// all in it. The state's own files are open, and take what is written after their browser deleted them.
    gone: bool,
    /// The person was told of it.
    told: bool,
    /// The wait before the next periodic write, and when it is due (wall microseconds).
    wait_us: u64,
    due_us: u64,
}

/// A refusal's reason as it is said (`why`: the host's words; none said, its own).
fn said(why: &str) -> &str {
    if why.trim().is_empty() {
        "the storage refused it"
    } else {
        why
    }
}

/// The notice that begins an episode; of a phone that is `closing`, whose moment nothing can keep any more.
fn not_kept(why: &str, closing: bool) -> Notice {
    let why = said(why);
    Notice::error(if closing {
        format!("The phone's last changes could not be kept ({why}). It starts again as it was kept before them.")
    } else if why == ngfxe_host::files::NO_ROOM {
        // a snapshot finds no room either; the state is tried again by itself
        format!("The phone's state could not be kept ({why}). Free some space, and it is kept again.")
    } else {
        format!("The phone's state could not be kept ({why}). Save a snapshot to keep this moment.")
    })
}

/// The notice of a phone whose files its browser deleted; of one that is `closing`.
fn files_deleted(closing: bool) -> Notice {
    Notice::error(if closing {
        "The browser deleted this phone's files. It is gone."
    } else {
        "The browser deleted this phone's files. Export the phone now to keep it, without its snapshots, screenshots \
         and captured sounds."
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

/// Whether the DSP translator's profile is written with the `n`th periodic write since the phone opened (from 1): with
/// the first, the second and the fourth, while a new phone makes most of its blocks, then with every sixth, once a
/// minute. It only makes a later start faster, it is new nearly every time while the phone is busy, and in a browser
/// each place it is kept in takes two flushes of the disk on the thread that runs the phone.
fn profile_due(n: u32) -> bool {
    matches!(n, 1 | 2 | 4) || n.is_multiple_of(6)
}

/// Whether a flash that last changed at `changed` (0: not since the phone opened) is quiet at `now`, in the phone's own
/// time.
fn quiet(now: u64, changed: u64) -> bool {
    changed == 0 || now.saturating_sub(changed) >= QUIET_US
}

/// A press that may have been for a photo: the phone's camera ran then.
#[derive(Copy, Clone, Debug)]
struct Shot {
    /// When it was, in the phone's own time.
    at: u64,
    /// Whether the camera was set to a photo's size since.
    taken: bool,
    /// When the phone was last seen to write.
    wrote: Option<u64>,
}

/// Whether a phone at `now`, its own time, may still have to begin to write the photo of `shot`: its software begins
/// `within` this long after the press (`None`: at once). It may in the first [`TAKING_US`]; after them where the photo
/// was taken, nothing was written since, and the phone works: one at rest, its processor `asleep` for [`start::REST`]
/// of the last second, has nothing more to write.
fn owes(now: u64, shot: Option<Shot>, within: Option<u64>, asleep: Option<u32>) -> bool {
    let (Some(shot), Some(within)) = (shot, within) else {
        return false;
    };
    let Some(since) = now.checked_sub(shot.at) else {
        return false;
    };
    let writes = shot.wrote.is_some_and(|at| at >= shot.at.saturating_add(TAKING_US));
    since < TAKING_US || since < within && shot.taken && !writes && asleep.is_none_or(|m| m < start::REST)
}

/// How long a phone stopped at `now`, its own time, may finish what it writes, microseconds of the wall.
fn settle_most(now: u64) -> u64 {
    if now < STARTING_US { START_SETTLE_US } else { SETTLE_US }
}

/// Whether none of the `changes` (a block, and when it was seen to change) is younger than [`STILL_US`] at `now`, the
/// phone's own time.
fn still_at(now: u64, changes: &[(usize, u64)]) -> bool {
    changes.iter().all(|(_, at)| now.saturating_sub(*at) >= STILL_US)
}

impl Unkept {
    /// Whether the state is not kept: once two writes in a row left it so. One that the next makes good marks nothing.
    fn lasts(&self) -> bool {
        self.lost > 1
    }
}

/// A write refused at `now_us` for `why`, the state's (`state`: when the one the folder holds was kept) or another
/// file's, of a phone that is `closing` or runs: whether the person is told now, as an episode begins, or once its files
/// are found gone a second time (the closing one's at once). An episode under way has its wait doubled for the state's.
fn refused(unkept: &mut Option<Unkept>, now_us: u64, state: Option<i64>, why: &str, closing: bool) -> bool {
    let u = unkept.get_or_insert_with(Unkept::default);
    said(why).clone_into(&mut u.why);
    u.gone = state.is_none() && why == GONE;
    u.lost = if state.is_some() || u.gone { u.lost + 1 } else { 0 };
    u.wait_us = match state {
        Some(_) if u.since_unix.is_some() => (u.wait_us * 2).min(RETRY_MOST_US),
        _ => RETRY_FIRST_US,
    };
    u.due_us = now_us + u.wait_us;
    u.since_unix = state.map(|s| u.since_unix.unwrap_or(s));
    let tells = if u.gone {
        u.lost == if closing { 1 } else { 2 }
    } else {
        !u.told
    };
    u.told |= tells;
    tells
}

/// A write kept: the episode, if any, ended — its notice, where the person was told of it.
fn kept(unkept: &mut Option<Unkept>) -> Option<Notice> {
    unkept.take().filter(|u| u.told).map(|_| kept_again())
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
    /// The memory card of this start is not kept for the snapshots of the run ([`Phone::card_not_kept`]).
    card_not_kept: bool,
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
    /// Where the translators' store is kept, and what was last written there (boxed: the phone's opening keeps a small
    /// frame).
    store: Option<Box<StoreKeeping>>,
    /// The periodic writes since the phone opened ([`profile_due`]).
    periodic: u32,
    /// The phone was stopped, and finishes what it writes ([`Phone::settle_begin`]).
    settling: Option<Box<Settling>>,
}

/// A stopped phone finishing what it writes ([`Phone::settle_begin`]).
struct Settling {
    /// The wall time it is let go at, quiet or not.
    until: u64,
    /// The flash as last looked at.
    seen: Vec<u8>,
    /// When it was, and when it last changed, in the phone's own time.
    looked: u64,
    changed: u64,
    /// When it was last seen to write, as [`Settling::changed`] but for what it had not kept yet when it was stopped.
    wrote: Option<u64>,
    /// Whether it still writes anything new.
    written: Written,
}

/// Where a phone's translators' store is kept (`ngfxe_app_shell::xlat_store`), as the host opening the phone found it
/// ([`super::Launch::xlat_store`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StorePlace {
    /// The stores' folder as the host's jobs name paths (the browser's `xlat`, the desktop's `<data>/xlat`).
    pub dir: String,
    /// The phone folder's name (`phones/<phone>`).
    pub phone: String,
    /// The build's identity: its version and the SHA-256 of the file its code lies in.
    pub build: String,
    /// The phone's stores of this version the folder holds, by the host's paths: removed once a newer one is written.
    pub old: Vec<String>,
}

/// A store kept as the session runs ([`Kept::keep_xlat_store`]).
struct StoreKeeping {
    /// Where.
    place: StorePlace,
    /// The records the store last written held (those taken at the opening, until one is).
    records: usize,
    /// The wall time it was last written at.
    at: u64,
}

/// The MCU asleep at least this per mille of a guest second: the phone is quiet, waiting for its person, and its
/// store may be written ([`Kept::keep_xlat_store`]).
const STORE_QUIET: u32 = 900;
/// The least wall time between two stores written while the session runs, microseconds.
const STORE_EVERY_US: u64 = 60_000_000;
/// The records a store written while the session runs adds at least.
const STORE_GROWN: usize = 64;

/// The kept state's writes a translators' store follows at once where it grew: the phone closing, switched off or
/// paused, or the page asking as it goes away ([`Kept::keep_xlat_store`]). Any other (the periodic write, a reading of
/// the phone's files, which a page asks for every few seconds while its files are shown, a reset) writes it only while
/// the phone is quiet, a minute apart and with more blocks, never in the middle of a boot.
const STORE_AT_ONCE: [&str; 4] = ["close", "power-off", "pause", "asked"];

impl Kept {
    /// The kept state at `paths` (none: kept nowhere), the translator's profile at `xlat_profiles` and the translators'
    /// store at `store` (holding `records` as taken), last written at wall time `now` (`unix`: the same moment, seconds
    /// since 1970); `as_kept`: the folder's die is the one the phone starts from.
    pub(super) fn new(
        paths: Option<(String, String)>,
        (xlat_profiles, store, records): (Vec<(String, u32)>, Option<Box<StorePlace>>, usize),
        (now, unix): (u64, i64),
        as_kept: bool,
    ) -> Kept {
        Kept {
            whole: !as_kept,
            paths,
            wanted: None,
            not_kept: String::new(),
            card_not_kept: false,
            shadow: None,
            changes: files::Changes::default(),
            at: now,
            unix,
            unkept: None,
            catching_up: 0,
            xlat_profiles,
            store: store.map(|place| {
                Box::new(StoreKeeping {
                    place: *place,
                    records,
                    at: now,
                })
            }),
            periodic: 0,
            settling: None,
        }
    }

    /// Why the state is not kept now, its keep not open ([`Phone::keep_off`]) or its writes refused one after another;
    /// empty while it is: the status's `not_kept`.
    pub(super) fn why_not_kept(&self) -> &str {
        match &self.unkept {
            Some(u) if u.lasts() => &u.why,
            _ => &self.not_kept,
        }
    }

    /// Whether the browser deleted the phone's files under it: the status's `files_gone`.
    pub(super) fn files_gone(&self) -> bool {
        self.unkept.as_ref().is_some_and(|u| u.gone && u.lasts())
    }

    /// Whether this start's memory card is not kept: the status's `card_not_kept`.
    pub(super) const fn card_not_kept(&self) -> bool {
        self.card_not_kept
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
    /// holds other entries, one job per place: with some of the periodic writes ([`profile_due`]) and with every write
    /// for another reason (`why`: a pause, a power-off or reset, files changed, one asked for, the close).
    fn keep_xlat_profile<H: Host>(&mut self, h: &mut H, s: &Session, why: &str) {
        if why == PERIODIC {
            self.periodic += 1;
            if !profile_due(self.periodic) {
                return;
            }
        }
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
                h.job(Job::Cache {
                    path: path.clone(),
                    bytes: bytes.clone(),
                });
            }
        }
    }

    /// Writes the translators' store (`ngfxe_app_shell::xlat_store`) where it holds more records than the one last
    /// written, then removes the phone's older ones: at once as the phone closes, is switched off or paused, or the
    /// page asks ([`STORE_AT_ONCE`]); at every other write of the kept state (its pace, [`PERIODIC`], a reading of its
    /// files) only while the phone is quiet ([`STORE_QUIET`]), [`STORE_EVERY_US`] apart and for [`STORE_GROWN`] more
    /// records at least, so a session left running keeps a store though it never ends.
    fn keep_xlat_store<H: Host>(&mut self, h: &mut H, s: &Session, why: &str) {
        let Some(k) = self.store.as_mut() else {
            return;
        };
        let n = s.xlat_records();
        if n <= k.records {
            return;
        }
        if !STORE_AT_ONCE.contains(&why) {
            let quiet = s.mcu_asleep_share().is_some_and(|m| m >= STORE_QUIET);
            let now = h.wall_us();
            if !quiet || now.saturating_sub(k.at) < STORE_EVERY_US || n < k.records.saturating_add(STORE_GROWN) {
                return;
            }
        }
        let Some(bytes) = s.xlat_store(&k.place.build) else {
            return;
        };
        let name = ngfxe_app_shell::xlat_store::name_of(&k.place.phone, &k.place.build, h.unix());
        let path = format!("{}/{name}", k.place.dir);
        h.job(Job::Cache {
            path: path.clone(),
            bytes,
        });
        for old in core::mem::take(&mut k.place.old) {
            if old != path {
                h.job(Job::Remove { path: old });
            }
        }
        k.place.old.push(path);
        k.records = n;
        k.at = h.wall_us();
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

    /// The start-up cache was cleared under the phone (*Storage…*'s Clear): its store and its DSP translator
    /// profiles are gone, so each is written again as if none were kept, at its next chance and as the phone closes.
    /// The paths of its stores stay listed: one written while the host cleared (a browser's keeper writes as the phone
    /// runs) goes once the next is written, and one gone already is no matter.
    fn cache_cleared(&mut self) {
        for (_, kept) in &mut self.xlat_profiles {
            *kept = 0;
        }
        if let Some(k) = self.store.as_mut() {
            k.records = 0;
        }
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
    /// What the phone's folder says of its kept state (`ngfxe_app_shell::kept::FILE`): the machine-behaviour number of the
    /// machine this phone runs (its node kind's), and whether the phone has yet to get the operator's settings.
    #[must_use]
    pub fn kept_record(&self) -> String {
        ngfxe_app_shell::kept::text(self.s.behaviour(), self.s.settings_due())
    }

    /// The medium the phone's folder keeps, as the session holds it now (its whole die: [`crate::kept::medium`]): what
    /// a host writes as the kept die when the phone opens, before any block is written in place.
    #[must_use]
    pub fn kept_medium(&self) -> std::borrow::Cow<'_, [u8]> {
        crate::kept::medium(&self.s)
    }

    /// The NAND beside it, as the session holds it now, which the host writes with it ([`crate::kept::nand`]); empty
    /// for a phone that has none.
    #[must_use]
    pub fn kept_nand(&self) -> std::borrow::Cow<'_, [u8]> {
        crate::kept::nand(&self.s)
    }

    /// The folder has the NAND as the phone opened with it: the host wrote it with the die, or the phone opened from
    /// it.
    #[cfg(target_arch = "wasm32")]
    pub fn nand_kept(&mut self) {
        self.beside.nand_kept();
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

    /// Whether the last write was refused because the disk is full.
    #[must_use]
    pub fn finds_no_room(&self) -> bool {
        self.kept
            .unkept
            .as_ref()
            .is_some_and(|u| u.why == ngfxe_host::files::NO_ROOM)
    }

    /// What is small and kept with the die, as the session holds it now: the SIM card's contents, the clock at the time
    /// `unix` and what the folder says of the state ([`Phone::kept_record`]), each by its path in storage. Nothing where
    /// the state is kept nowhere.
    #[must_use]
    pub fn kept_with(&self, unix: i64) -> Vec<(String, Vec<u8>)> {
        let Some((die_path, rtc_path)) = self.kept.paths.as_ref().or(self.kept.wanted.as_ref()) else {
            return Vec::new();
        };
        let mut with = self.clock_and_record(rtc_path, unix).to_vec();
        with.extend(crate::kept::card(&self.s, die_path));
        with
    }

    /// The clock at the time `unix`, for its file `rtc_path`, and what the folder says of the state.
    fn clock_and_record(&self, rtc_path: &str, unix: i64) -> [(String, Vec<u8>); 2] {
        let cell = ngfxe_hostlink::frontend::inputs::backup_cell(&self.s.rtc());
        // a clock that a fast start ran ahead is written as of the time it has reached: the next start is on time, and
        // the phone never finds its clock before a time it noted itself
        let reached = unix.saturating_add_unsigned(self.start.ahead_s());
        let rtc = ngfxe_host::rtc::to_native_text(&ngfxe_host::rtc::format(&cell, reached));
        let record = format!("{}/{}", self.dir, ngfxe_app_shell::kept::FILE);
        [(rtc_path.to_owned(), rtc), (record, self.kept_record().into_bytes())]
    }

    /// The phone as the session holds it now, at the time `unix`, each file of its folder's that is made from it given to
    /// `give` by its path in storage: its memories, its cards ([`crate::kept::whole`]), its clock and what the folder says of
    /// the state. All of one moment, and the same whether the folder is there, or the state is kept in it, or not.
    ///
    /// # Errors
    /// What does not read, or `give`'s words.
    #[cfg(target_arch = "wasm32")]
    pub fn whole(&self, unix: i64, give: &mut crate::kept::Give<'_>) -> Result<(), String> {
        let dir = ngfxe_app_model::store::layout::PhoneDir { path: self.dir.clone() };
        crate::kept::whole(&self.s, &dir.die(), give)?;
        let small = self.clock_and_record(&dir.rtc(), unix);
        small.iter().try_for_each(|(path, b)| give(path, b))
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
        self.moment_unknown();
        why.clone_into(&mut self.kept.not_kept);
    }

    /// The host could not keep the memory card as it was at this start (`ngfxe_app_shell::startdie::SHARED_CARDS`): said
    /// once, and in the status for as long as the phone runs, since no snapshot of this run opens without that card.
    pub fn card_not_kept<H: Host>(&mut self, h: &mut H) {
        if core::mem::replace(&mut self.kept.card_not_kept, true) {
            return;
        }
        Self::notice(h, Notice::error(ngfxe_app_shell::startdie::CARD_NOT_KEPT));
        self.publish_status(h, true);
    }

    /// Whether the phone's state is wanted kept but its keep is not open ([`Phone::keep_off`]).
    #[must_use]
    pub fn keep_wanted(&self) -> bool {
        self.kept.wanted.is_some()
    }

    /// The host cleared the start-up cache (*Storage…*'s Clear) while the phone runs: it runs on, and its store and
    /// its DSP translator profiles are written again, the store at its next quiet minute with new blocks and as the
    /// phone closes. The host waits for the keeper's writes given before it clears; a store written meanwhile goes
    /// with the next one written.
    pub fn cache_cleared(&mut self) {
        self.kept.cache_cleared();
    }

    /// The phone's DiskOnChip as the session holds it now, with its count of changes; `None` for a phone that has none. The
    /// host that writes it with the die says so ([`Phone::disk_kept`]).
    #[cfg(target_arch = "wasm32")]
    #[must_use]
    pub fn kept_disk(&self) -> Option<(ngfxe_card::disk::Disk, u64)> {
        Some((self.s.disk()?, self.s.disk_changes()?))
    }

    /// The folder has the DiskOnChip that [`Phone::kept_disk`] gave with `count`, in the file `written`: what changed since
    /// goes to that file's end.
    #[cfg(target_arch = "wasm32")]
    pub fn disk_kept(&mut self, written: ngfxe_card::disk::Written, count: u64) {
        self.beside.disk_kept_as(written, Some(count));
    }

    /// Whether the file `path` in storage is one that what changed is added to: the phone's memory card's, or its
    /// DiskOnChip's.
    #[cfg(target_arch = "wasm32")]
    #[must_use]
    pub fn adds_to(&self, path: &str) -> bool {
        use ngfxe_emu_session::open::media::{MMC, beside};
        let dir = ngfxe_app_model::store::layout::PhoneDir { path: self.dir.clone() };
        path == beside(&dir.die(), MMC)
            || (self.s.disk_changes().is_some() && path == beside(&dir.die(), crate::kept::NAND))
    }

    /// Keeps the state from now on: the host opened its keep after all, writing its die whole as `medium` and its NAND
    /// as `nand` (the base each commit is diffed against). Reported once; `false` where nothing waited to be kept.
    pub fn keep_on<H: Host>(&mut self, h: &mut H, (medium, nand): (Vec<u8>, Vec<u8>)) -> bool {
        let Some(k) = self.kept.wanted.take() else {
            return false;
        };
        self.kept.paths = Some(k);
        self.kept.shadow = Some(medium);
        self.kept.whole = false;
        self.kept.catching_up = 2;
        // what else lies beside the die written whole at the next write
        self.beside.forget();
        self.beside.nand_kept_as(nand);
        self.kept.not_kept.clear();
        self.kept.unix = h.unix();
        self.kept.at = h.wall_us();
        Self::notice(h, Notice::info("This phone's state is kept from now on."));
        self.publish_status(h, true);
        true
    }

    /// Whether the phone may be in the middle of a write to its memory card: an image made now could hold half of a file.
    #[must_use]
    pub fn card_busy(&self) -> bool {
        self.beside.card_busy(self.s.status().guest_us)
    }

    /// The memory card as the session holds it now; `None` with none in.
    #[must_use]
    pub fn memory_card(&self) -> Option<ngfxe_card::Image> {
        self.s.memory_card()
    }

    /// The folder holds none of what lies beside the die as the session opened it (from a snapshot, or another die): each is
    /// written at the next write of the state.
    #[cfg(target_arch = "wasm32")]
    pub fn beside_anew(&mut self) {
        self.beside.forget();
    }

    /// Writes the kept state now: the die's changed blocks, the SIM card, the clock and the other media, as one.
    pub(super) fn persist<H: Host>(&mut self, h: &mut H, why: &str) {
        self.look_kept(h);
        self.kept.at = h.wall_us();
        if !due(self.kept.unkept.as_ref(), why, self.kept.at) {
            return;
        }
        self.kept.keep_xlat_profile(h, &self.s, why);
        self.kept.keep_xlat_store(h, &self.s, why);
        let Some((die_path, _)) = self.kept.paths.clone() else {
            self.feed_unkept(h);
            return;
        };
        if self.s.status().broken.is_some() {
            return;
        }
        let t = h.wall_us();
        // a file beside the die that was not written, or not added to: each whole again
        if h.beside_lost() {
            self.beside.forget();
        }
        let die = crate::kept::medium(&self.s);
        let blocks = self.kept.dirty(&die);
        // once a keep: the files a medium beside the die is written whole in, the NAND's blocks for the reader of the files,
        // and a memory card's pieces and a DiskOnChip's blocks for their files' ends
        let beside = self.beside.changed(&self.s, &die_path, (h.adds(), h.nand_by_blocks()));
        // the NAND's blocks go on from the die's, for the reader of the files
        let of_die = die.len().div_ceil(BLOCK);
        let all: Vec<usize> = blocks
            .iter()
            .copied()
            .chain(beside.nand.iter().map(|b| of_die + b))
            .collect();
        let unix = h.unix();
        let given = h.persist(&Persist {
            dir: &self.dir,
            die_path: &die_path,
            die: &die,
            whole: self.kept.whole,
            blocks: &blocks,
            with: &self.kept_with(unix),
            media: &beside.files,
            nand: self.beside.nand().filter(|_| h.nand_by_blocks()),
            added: &beside.added,
            unix,
        });
        match given {
            Ok(given) => {
                self.kept.written(&die, &blocks);
                if h.nand_by_blocks() {
                    self.beside.nand_kept();
                }
                drop(die);
                self.moment_given(&blocks, &die_path, given == Given::Kept);
                self.kept.changes.seen(&all, self.s.status().guest_us);
                self.stats.persists += 1;
                self.stats.blocks += blocks.len() as u64;
                if given == Given::Kept {
                    self.was_kept(h, unix);
                }
                self.feed_kept(h, &all);
            }
            Err(e) => {
                self.beside.forget();
                self.moment_unknown();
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
        if refused(&mut self.kept.unkept, h.wall_us(), since, why, self.closed) {
            let gone = self.kept.unkept.as_ref().is_some_and(|u| u.gone);
            Self::notice(
                h,
                if gone {
                    files_deleted(self.closed)
                } else {
                    not_kept(why, self.closed)
                },
            );
        }
    }

    /// What became of the states given and not answered at once, and of the phone's other files: said as [`persist`] says
    /// it. A host that answers later calls this once it has.
    ///
    /// [`persist`]: Host::persist
    pub fn look_kept<H: Host>(&mut self, h: &mut H) {
        while let Some(r) = h.kept_late() {
            if let Some(m) = self.moment.as_mut() {
                m.answered(r.is_ok());
            }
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

    /// Tells the page once the phone has finished what it writes ([`PageEvent::FinishedWriting`]): at once where nothing of
    /// its memory or its card changed for [`STILL_US`] of its own time, else as soon as that is so, for [`FINISH_MOST_US`]
    /// of it at most. A phone switched off in the middle of a write is left as by a battery pulled out: a file cut
    /// short, or a file system the phone does not start from. A paused phone runs on meanwhile.
    pub(super) fn finish_writing<H: Host>(&mut self, h: &mut H) {
        self.finishing = Some(Finishing::asked(h.wall_us(), self.s.status().guest_us));
        self.finish_due(h);
        if self.finishing.is_some() {
            self.pause_quietly(false, h);
        }
    }

    /// Whether nothing of the phone's was refused since it was last kept ([`Phone::look_kept`]).
    #[cfg(feature = "native")]
    #[must_use]
    pub fn all_kept(&self) -> bool {
        self.kept.unkept.is_none()
    }

    /// The look of [`Phone::finish_writing`] that is due.
    pub(super) fn finish_due<H: Host>(&mut self, h: &mut H) {
        let Some(f) = self.finishing.as_mut() else { return };
        let (now, guest) = (h.wall_us(), self.s.status().guest_us);
        let over = self.ended || self.closed;
        if !f.looks(now, guest) && !over {
            return;
        }
        let late = f.late(now, guest);
        if over || self.still(h) {
            self.finished(h, true);
        } else if late {
            self.finished(h, false);
        }
    }

    /// The page's wait answered, where it waits.
    pub(super) fn finished<H: Host>(&mut self, h: &mut H, still: bool) {
        if self.finishing.take().is_some() {
            h.post(PageEvent::FinishedWriting { still });
        }
    }

    /// Whether the phone writes nothing now: it is off, or its memory (kept now, to see what changed) and its card have been
    /// still for [`STILL_US`]. So for one that keeps nothing: there is nothing to cut short.
    fn still<H: Host>(&mut self, h: &mut H) -> bool {
        use ngfxe_emu_proto::payload::PowerState;

        let st = self.s.status();
        if st.power == PowerState::Off || st.broken.is_some() || self.kept.paths.is_none() {
            return true;
        }
        self.persist(h, "finish");
        let now = self.s.status().guest_us;
        let disk = self.beside.disk_moved().map(|at| (0, at));
        still_at(now, self.kept.changes()) && still_at(now, disk.as_slice()) && !self.card_busy()
    }

    /// Lets a phone that is about to be closed finish what it writes. The phone answers (a photo saved, a file received)
    /// before its flash holds it, so one closed at once could cut its newest file short. It runs on at full speed until
    /// its flash has been quiet for `QUIET_US` or gets nothing new any more (`Written`), for `SETTLE_US` of the wall at
    /// most (`settle_most`), a paused one too: the host gives it slices until [`Phone::settled`]. Nothing is heard of it,
    /// and what is shown of it stands as it was.
    /// A phone whose software writes a photo only a while after its press is not through before it began to
    /// (`Phone::owes`).
    /// False, and nothing begun, for a phone that is off, that has ended, or that has written nothing lately and owes
    /// nothing.
    pub fn settle_begin<H: Host>(&mut self, h: &mut H) -> bool {
        if self.settling() {
            return true;
        }
        if self.at_rest() || self.kept.paths.is_none() {
            return false;
        }
        let now = self.s.status().guest_us;
        let until = h.wall_us() + settle_most(now);
        let Some(memory) = files::Memory::of(&self.s) else {
            return false;
        };
        // changed since the last write of the kept state, or at one before it
        let same = self.kept.dirty(&crate::kept::medium(&self.s)).is_empty()
            && !self.beside.nand_changed(&crate::kept::nand(&self.s));
        let changed = if same {
            let blocks = self.kept.changes().iter().map(|(_, at)| *at);
            blocks.chain(self.beside.disk_moved()).max().unwrap_or(0)
        } else {
            now
        };
        let wrote = self.beside.disk_moved();
        if quiet(now, changed) && !self.owes(now, wrote) {
            return false;
        }
        self.kept.settling = Some(Box::new(Settling {
            until,
            seen: memory.copy(),
            looked: now,
            changed,
            wrote,
            written: Written::since(now, self.s.disk(), self.s.disk_changes()),
        }));
        self.start_over(h);
        self.fast = true;
        self.pause_at = None;
        self.vibra_none(h);
        h.audio_flush();
        self.pause_quietly(false, h);
        self.anchor(h);
        true
    }

    /// Whether the phone, last seen to write at `wrote`, may still have to begin to write the photo its last press was
    /// for (`Keypad::photo_within_ms`), at `now`.
    fn owes(&self, now: u64, wrote: Option<u64>) -> bool {
        let shot = self.pressed.filter(|at| self.pictures.ran_at(*at));
        let taken = |at| self.pictures.photo_since(at);
        let shot = shot.map(|at| Shot {
            at,
            taken: taken(at),
            wrote,
        });
        owes(now, shot, self.s.photo_within_us(), self.s.mcu_asleep_share())
    }

    /// A key of the phone, or its pen, goes down now. While the photo of the press before it is still to write, that one
    /// stands: it says how long the photo may take.
    pub(super) fn pressed_now(&mut self) {
        let now = self.s.status().guest_us;
        let taken = self.pressed.is_some_and(|at| self.pictures.photo_since(at));
        if !taken || !self.owes(now, self.beside.disk_moved()) {
            self.pressed = Some(now);
        }
    }

    /// Whether the phone finishes what it writes, to be closed then ([`Phone::settle_begin`]).
    #[must_use]
    pub fn settling(&self) -> bool {
        self.kept.settling.is_some()
    }

    /// Whether a phone that was let finish what it writes is through, asked after each of its slices: its flash is quiet or
    /// gets nothing new, it is off or has ended, or its time is up. True for any other.
    pub fn settled<H: Host>(&mut self, h: &H) -> bool {
        let Some(mut f) = self.kept.settling.take() else {
            return true;
        };
        let now = self.s.status().guest_us;
        let mut through = self.at_rest() || h.wall_us() >= f.until;
        if !through && now.saturating_sub(f.looked) >= LOOK_US {
            f.looked = now;
            let Some(memory) = files::Memory::of(&self.s) else {
                return true;
            };
            let blocks = memory.differing(&f.seen);
            if blocks.is_empty() {
                through = quiet(now, f.changed);
            } else {
                f.changed = now;
                f.wrote = Some(now);
                memory.lay(&mut f.seen, &blocks);
            }
            let changes = self.s.disk_changes();
            f.written.look(now, !blocks.is_empty(), changes, || self.s.disk());
            // its DiskOnChip was last seen to change then
            if let Some(at) = self.beside.disk_moved().filter(|at| !quiet(now, *at)) {
                f.changed = f.changed.max(at);
                f.wrote = f.wrote.max(Some(at));
                through = false;
            }
            through &= !self.owes(now, f.wrote);
            through |= f.written.only_again(now);
        }
        if !through {
            self.kept.settling = Some(f);
        }
        through
    }

    /// [`Phone::settle_begin`], to its end: for a host whose loop may wait for it.
    #[cfg(feature = "native")]
    pub fn settle<H: Host>(&mut self, h: &mut H) {
        if !self.settle_begin(h) {
            return;
        }
        while !self.settled(h) {
            self.slice(ngfxe_emu_session::GuestDuration::Micros(LOOK_US), h);
        }
    }

    /// Whether the phone writes nothing any more: it is off, or its run has ended.
    fn at_rest(&self) -> bool {
        let st = self.s.status();
        self.closed || self.ended || st.power == ngfxe_emu_proto::payload::PowerState::Off || st.broken.is_some()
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
        // its connections end with it
        self.net.flush(h);
        // the motor's state no longer on the sound's way (`vibra`), and no call (`talk`)
        self.vibra_none(h);
        self.say_talk(h);
        self.close_take(h);
        self.persist(h, "close");
        // LLE mode's DSP translator counts, to the log (blocks entered, instructions run translated, blocks made, the
        // warm start): the process's work, never state
        if let Some(rep) = xlat::xlat_report(&self.s) {
            self.log(h, rep.lines().map(str::to_owned).collect());
        }
        self.say_threads(h, true);
        if let Some(l) = self.s.rewind_report(self.rewind_written.n_written) {
            self.log(h, vec![l]);
        }
        self.publish_stats(h);
        self.finished(h, true);
        self.set_state(h, PhoneState::Closed);
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Finishing, GONE, PERIODIC, RETRY_FIRST_US, RETRY_MOST_US, STILL_US, Shot, Unkept, due, kept, not_kept, owes,
        profile_due, refused, still_at, take_line,
    };

    /// A photo the phone says it saves is waited for, from the press on, while the phone works; a phone at rest, one
    /// that nobody pressed and one that writes at once are not.
    #[test]
    fn a_phone_owes_what_its_last_press_was_for_while_it_works() {
        let shot = |taken, wrote| {
            Some(Shot {
                at: 60_000_000,
                taken,
                wrote,
            })
        };
        let (photo, within) = (shot(true, None), Some(5_000_000));
        assert!(owes(60_300_000, shot(false, None), within, Some(790)), "it takes it");
        assert!(owes(64_999_999, photo, within, Some(499)));
        assert!(owes(62_000_000, photo, within, None), "no whole second yet: it starts");
        assert!(
            owes(62_000_000, shot(true, Some(60_100_000)), within, Some(0)),
            "not the photo"
        );
        assert!(
            !owes(62_000_000, shot(true, Some(61_400_000)), within, Some(0)),
            "it writes it"
        );
        assert!(!owes(62_000_000, shot(false, None), within, Some(0)), "another key");
        assert!(!owes(65_000_000, photo, within, Some(0)), "its time is over");
        assert!(!owes(62_000_000, photo, within, Some(500)), "it rests");
        assert!(!owes(62_000_000, None, within, Some(0)), "nobody pressed");
        assert!(!owes(59_000_000, photo, within, Some(0)), "pressed later than now");
        assert!(!owes(60_000_000, photo, None, Some(0)), "it writes at once");
    }

    #[test]
    fn a_write_not_kept_is_said_once_tried_again_ever_later_and_its_end_said() {
        let mut u = None;
        // the first refusal: one notice, which says what helps: room, where there is none, as a snapshot needs it too
        let full = ngfxe_host::files::NO_ROOM;
        assert!(
            refused(&mut u, 1_000, Some(1_700_000_000), full, false),
            "the episode begins"
        );
        assert!(!u.as_ref().unwrap().lasts(), "the next may be kept");
        let n = not_kept(full, false);
        assert!(n.error);
        assert_eq!(
            n.text,
            "The phone's state could not be kept (the disk is full). Free some space, and it is kept again."
        );
        // a browser's snapshot goes to the person's downloads, out of its full storage
        assert_eq!(
            not_kept(crate::refusals::browser("QuotaExceededError"), false).text,
            "The phone's state could not be kept (this browser's storage is full). Save a snapshot to keep this moment."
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
            assert!(!refused(&mut u, now, Some(0), full, false), "no notice while it lasts");
            assert!(u.as_ref().is_some_and(|u| u.lasts() && u.why == full && !u.gone));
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

    /// A phone's memory has been still once no block of it changed for seven seconds of its own time.
    #[test]
    fn a_memory_is_still_once_nothing_changed_for_a_while() {
        assert!(still_at(5_000_000, &[]), "nothing ever changed");
        let changes = [(3, 2_000_000), (900, 10_000_000)];
        assert!(!still_at(10_000_000, &changes));
        assert!(!still_at(10_000_000 + STILL_US - 1, &changes), "the newest counts");
        assert!(still_at(10_000_000 + STILL_US, &changes));
    }

    /// A phone that has written what it was writing is said so at the same moment of its own time however fast it runs, and
    /// one that writes on is given up at the same.
    #[test]
    fn a_phone_has_finished_writing_at_the_same_moment_at_any_speed() {
        /// The phone's own time between two calls, microseconds.
        const SLICE_US: u64 = 40_000;
        // the answer, and the phone's own time then: asked at 20 s, with a slice taking `wall_us` of the wall
        let answer = |wall_us: u64, writes: &[u64]| {
            let (mut now, mut guest) = (0, 20_000_000);
            let mut f = Finishing::asked(now, guest);
            let (mut seen, mut changes) = (0, vec![(0, guest)]);
            loop {
                if f.looks(now, guest) {
                    let n = writes.iter().filter(|at| **at <= guest).count();
                    if n != seen {
                        (seen, changes) = (n, vec![(0, guest)]);
                    }
                    if still_at(guest, &changes) {
                        return (true, guest);
                    }
                    if f.late(now, guest) {
                        return (false, guest);
                    }
                }
                (now, guest) = (now + wall_us, guest + SLICE_US);
            }
        };
        // the end of a file at 26 s; at 62 s the phone writes something of its own
        let writes = [21_000_000, 26_000_000, 62_000_000];
        let writes_on: Vec<u64> = (10..60).map(|n| n * 2_000_000).collect();
        // its normal speed, and forty times that
        for wall_us in [SLICE_US, SLICE_US / 40] {
            assert_eq!(answer(wall_us, &writes), (true, 33_000_000), "{wall_us}");
            assert_eq!(answer(wall_us, &writes_on), (false, 80_000_000), "{wall_us}");
        }
        // a third of it: looked at more often in its own time
        let (still, at) = answer(SLICE_US * 3, &writes);
        assert!(still && (33_000_000..34_000_000).contains(&at), "{at}");
    }

    /// The log refused, then the state, then the log alone again: one episode, and while the state is kept its writes
    /// keep their pace.
    #[test]
    fn whatever_is_refused_is_one_episode() {
        let mut u = None;
        assert!(refused(&mut u, 0, None, "full", false));
        assert!(!refused(&mut u, 0, None, "full", false));
        assert!(!u.as_ref().unwrap().lasts(), "only the log is refused");
        assert!(due(u.as_ref(), PERIODIC, 1), "the state is kept as ever");
        assert!(u.as_ref().is_some_and(|u| u.since_unix.is_none()));
        assert!(!refused(&mut u, 10, Some(99), "", false));
        assert!(!u.as_ref().unwrap().lasts(), "once");
        assert_eq!(u.as_ref().and_then(|u| u.since_unix), Some(99));
        assert!(!due(u.as_ref(), PERIODIC, 11));
        assert!(!refused(&mut u, 15, Some(99), " ", false));
        assert!(u.as_ref().unwrap().lasts(), "the state, twice in a row");
        assert_eq!(u.as_ref().unwrap().why, "the storage refused it");
        assert!(!refused(&mut u, 20, None, "full", false));
        assert!(!u.as_ref().unwrap().lasts(), "the state is kept again");
        assert!(u.as_ref().is_some_and(|u| u.since_unix.is_none()) && due(u.as_ref(), PERIODIC, 21));
        assert!(kept(&mut u).is_some());
    }

    /// The browser deleted the phone's files: those that are open take what is written, the log is refused each time.
    #[test]
    fn a_phone_whose_files_the_browser_deleted_is_said_to_be_gone() {
        let gone = |u: &Option<Unkept>| u.as_ref().is_some_and(|u| u.gone && u.lasts());
        let mut u = None;
        assert!(!refused(&mut u, 0, None, GONE, false), "the next may be written");
        assert!(!gone(&u));
        assert!(kept(&mut u).is_none(), "nothing was said that ends");
        assert!(!refused(&mut u, 10, None, GONE, false));
        assert!(refused(&mut u, 20, None, GONE, false) && gone(&u));
        assert!(!refused(&mut u, 30, None, GONE, false), "said once");
        // a phone that is stopped has no next write
        assert!(refused(&mut None, 0, None, GONE, true));
        // told of a full storage first, then that the files are gone
        let mut u = None;
        assert!(refused(&mut u, 0, None, "full", false));
        assert!(!refused(&mut u, 10, None, GONE, false));
        assert!(refused(&mut u, 20, None, GONE, false) && gone(&u));
        // the state's own file that isn't open says nothing of the others
        assert!(refused(&mut None, 0, Some(1), GONE, false));
    }

    /// Of the periodic writes, one every ten seconds: at 10, 20, 40 and 60 s, then once a minute.
    #[test]
    fn the_profile_goes_with_a_new_phones_first_writes_then_once_a_minute() {
        let with: Vec<u32> = (1..=24).filter(|n| profile_due(*n)).collect();
        assert_eq!(with, [1, 2, 4, 6, 12, 18, 24]);
    }

    #[test]
    fn a_sound_kept_whole_is_the_logs_line_with_its_place_and_its_length() {
        assert_eq!(
            take_line("phones/p/sounds/sound-lle-20261107-120000.wav", 1.234),
            "SOUND     phones/p/sounds/sound-lle-20261107-120000.wav (1.23 s of machine time, whole)"
        );
    }
}
