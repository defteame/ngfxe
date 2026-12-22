// SPDX-License-Identifier: MPL-2.0

//! The moment a running phone would be left in, kept as it runs (`ngfxe_app_shell::resume`), so that it goes on from
//! there where the system ends the program without asking. Only on a host that asks for it ([`Launch::moment`]).
//!
//! A moment is written over what the folder holds of the phone's memory, so three things have to be true of it, and the
//! writer waits until they are:
//! - the folder holds the state kept last: the host has said so ([`Host::persist`]'s answer), and no other is under
//!   way;
//! - the snapshot was taken after that state, so it holds everything the state does. The rewind ring takes one about
//!   every four seconds of the phone's time; the one from before a save is never written, however new it is;
//! - the record names that state by its bytes.
//!
//! So a save makes the last moment useless at once (the folder holds other bytes than its record names), and the next
//! one follows with the ring's next capture. A phone the system ends between the two starts from power-on, with what it
//! saved. Every [`MomentPlace::every_us`] a newer one replaces it; after a save sooner ([`AFTER_SAVE_US`]). A phone
//! that went on from its moment writes the next as soon as the mark of that start is gone ([`resume::TRIED_US`]).
//!
//! It is gone as soon as the phone is stopped, switched off, loads a snapshot, resets itself or fails.
//!
//! [`Launch::moment`]: super::Launch::moment

use ngfxe_app_model::command::PhoneState;
use ngfxe_app_shell::resume::{self, Held, Record};
use ngfxe_emu_session::{GuestDuration, Session};
use ngfxe_hostlink::Opens;

use super::Phone;
use super::host::{Host, Job, MomentFile};

/// The least time between two moments written, where the phone saved something between them, microseconds of the wall.
pub(super) const AFTER_SAVE_US: u64 = 10_000_000;

/// How long the machine runs on once its keys are let go as the phone is left, microseconds of its own time: they are
/// applied at the start of a slice.
const RELEASE_US: u64 = 1_000;

/// Where a running phone's moment is kept, and how often.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MomentPlace {
    /// The file ([`resume::FILE`] in the phone's folder).
    pub path: String,
    /// The mark beside it ([`resume::TRIED`]).
    pub tried: String,
    /// The phone's folder's name.
    pub phone: String,
    /// The options the phone is started with ([`resume::options_of`]).
    pub options: [u8; 32],
    /// What the folder holds of the phone's memory, where the session starts with exactly that or with a moment taken
    /// over it. None: it is known once the phone has kept its state.
    pub held: Option<Held>,
    /// How often a newer moment is written while the phone saves nothing, microseconds of the wall.
    pub every_us: u64,
    /// The phone goes on from the moment kept: the mark is there until it has run for a while.
    pub went_on: bool,
    /// What the phone's log says of its start, if anything.
    pub said: Option<String>,
}

/// What the folder holds of the running phone's memory, as far as it is known, and the moment written last.
pub(super) struct Moment {
    place: MomentPlace,
    /// The state given last, by its bytes; none before the first.
    held: Option<(Held, [u8; 32])>,
    /// The folder holds it: said by the host, and nothing given since.
    known: bool,
    /// The states given and not answered yet, and whether one was refused since the last was given.
    waiting: u32,
    refused: bool,
    /// The ring's newest capture when that state was given: only a later one holds all of it.
    after: u64,
    /// The moment written last: the state it was written over, its capture, when.
    written: Option<([u8; 32], u64, u64)>,
    /// When the phone opened, while the mark is there.
    tried_since: Option<u64>,
}

/// The moment of a phone opening with `s`, where the host asked for one and the phone keeps its state (`keeps`). A
/// phone with a medium beside its flash keeps none: what its folder holds of that is not looked at.
pub(super) fn kept<H: Host>(
    place: Option<Box<MomentPlace>>,
    keeps: bool,
    s: &Session,
    h: &mut H,
) -> Option<Box<Moment>> {
    let place = place.filter(|_| keeps && s.media().len() == 1)?;
    Some(Box::new(Moment::new(*place, h.wall_us())))
}

impl Moment {
    fn new(mut place: MomentPlace, now: u64) -> Moment {
        let held = place.held.take().map(|h| {
            let digest = h.digest();
            (h, digest)
        });
        Moment {
            tried_since: place.went_on.then_some(now),
            place,
            known: held.is_some(),
            held,
            waiting: 0,
            refused: false,
            after: 0,
            written: None,
        }
    }

    /// A state was given to the host: the flash `die`, whose `blocks` changed, and the SIM card's contents; `newest`
    /// the ring's newest capture then; `kept`: the folder holds it already.
    pub(super) fn given(&mut self, die: &[u8], blocks: &[usize], card: Option<&[u8]>, newest: u64, kept: bool) {
        let was = self.held.as_ref().map(|(_, d)| *d);
        let mut held = match self.held.take() {
            Some((h, _)) => h,
            None => Held::of(die, card),
        };
        held.lay(die, blocks, card);
        let digest = held.digest();
        self.held = Some((held, digest));
        // the clock alone is no other state: the moments written over it stay good
        if was != Some(digest) {
            self.known = false;
            self.after = newest;
        }
        self.refused = false;
        if kept {
            self.known = self.waiting == 0;
        } else {
            self.waiting += 1;
        }
    }

    /// The host said what became of a state given before.
    pub(super) fn answered(&mut self, kept: bool) {
        self.waiting = self.waiting.saturating_sub(1);
        self.refused |= !kept;
        self.known = (self.known && kept) || (self.waiting == 0 && !self.refused && self.held.is_some());
    }

    /// What the folder holds is not known any more, and no capture up to `newest` is of the phone as it is now.
    pub(super) fn unknown(&mut self, newest: u64) {
        self.held = None;
        self.known = false;
        self.after = newest;
        self.written = None;
    }

    /// The state to name in a moment taken now: the folder holds it.
    fn over(&self) -> Option<[u8; 32]> {
        self.held.as_ref().filter(|_| self.known).map(|(_, d)| *d)
    }

    /// The state to write the ring's capture `newest` over at the wall time `now`, where one is due. None while the
    /// mark of the last start is there: no start would go on from it, and the one kept is as good.
    fn due(&self, newest: u64, now: u64) -> Option<[u8; 32]> {
        if self.tried_since.is_some() {
            return None;
        }
        let over = self.over().filter(|_| newest > self.after)?;
        let Some((last, capture, at)) = self.written else {
            return Some(over);
        };
        let wait = if last == over {
            self.place.every_us
        } else {
            AFTER_SAVE_US.min(self.place.every_us)
        };
        (capture != newest && now.saturating_sub(at) >= wait).then_some(over)
    }
}

impl<E: Opens> Phone<E> {
    /// The ring's newest capture's number (0: none).
    fn newest_capture(&self) -> u64 {
        self.s.newest_capture().map_or(0, |(n, _)| n)
    }

    /// What the log says of the phone's start.
    pub(super) fn moment_said<H: Host>(&mut self, h: &mut H) {
        if let Some(said) = self.moment.as_mut().and_then(|m| m.place.said.take()) {
            self.log(h, vec![said]);
        }
    }

    /// The state given to the host just now, for the moments written over it.
    pub(super) fn moment_given(&mut self, blocks: &[usize], die_path: &str, kept: bool) {
        let newest = self.newest_capture();
        if let Some(m) = self.moment.as_mut() {
            let card = crate::kept::card(&self.s, die_path);
            let die = crate::kept::medium(&self.s);
            m.given(&die, blocks, card.as_ref().map(|(_, b)| b.as_slice()), newest, kept);
        }
    }

    /// What the folder holds is another state than the last given, or is not known.
    pub(super) fn moment_unknown(&mut self) {
        let newest = self.newest_capture();
        if let Some(m) = self.moment.as_mut() {
            m.unknown(newest);
        }
    }

    /// Once a step: a moment written where one is due, and the mark of the last start taken away once the phone has
    /// run.
    pub(super) fn keep_moment<H: Host>(&mut self, h: &mut H, now: u64) {
        let newest = self.newest_capture();
        let Some(m) = self.moment.as_mut() else {
            return;
        };
        if m.tried_since.is_some_and(|t| now.saturating_sub(t) >= resume::TRIED_US) {
            m.tried_since = None;
            h.job(Job::Remove {
                path: m.place.tried.clone(),
            });
        }
        let due = m.due(newest, now);
        if m.written.is_some()
            && let Some(why) = h.moment_refused()
        {
            self.log(h, vec![format!("RESUME    the moment was not written: {why}")]);
        }
        let Some(over) = due else {
            return;
        };
        // a phone that is off has no moment to go back to
        if self.s.status().power != ngfxe_emu_proto::payload::PowerState::On {
            return;
        }
        if let Some(snapshot) = self.s.capture_file(newest) {
            self.write_moment(h, over, snapshot, newest, now);
        }
    }

    fn write_moment<H: Host>(&mut self, h: &mut H, over: [u8; 32], snapshot: Vec<u8>, capture: u64, now: u64) {
        let behaviour = self.s.behaviour();
        let left_unix = h.unix();
        let Some(m) = self.moment.as_mut() else {
            return;
        };
        let record = Record {
            phone: m.place.phone.clone(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            behaviour,
            options: m.place.options,
            held: over,
            left_unix,
        };
        m.written = Some((over, capture, now));
        h.moment(MomentFile::Keep {
            path: m.place.path.clone(),
            head: resume::head(&record, &snapshot),
            snapshot,
        });
    }

    /// The program goes out of sight and may be ended from now on without a word: the keys held let go, guest time
    /// stopped (quietly: the person paused nothing), the state given to be kept. Whether the phone ran: [`Phone::back`]
    /// lets it run again. Once the host has the state in the folder, [`Phone::leave_moment`].
    pub fn leave<H: Host>(&mut self, h: &mut H) -> bool {
        if self.ended || self.closed || self.paused {
            self.persist(h, "left");
            return false;
        }
        // a slice, so that the machine sees its keys up: a phone that goes on from here must not hold one
        self.input.focus_lost();
        self.give_edges();
        self.slice(GuestDuration::Micros(RELEASE_US), h);
        self.pause_quietly(true, h);
        self.persist(h, "left");
        self.drain(h);
        self.publish_status(h, true);
        true
    }

    /// The moment as the phone is now, over the state [`Phone::leave`] gave, once the folder holds it. Whether one is
    /// given to be written.
    pub fn leave_moment<H: Host>(&mut self, h: &mut H) -> bool {
        self.look_kept(h);
        let Some((over, after)) = self.moment.as_ref().and_then(|m| Some((m.over()?, m.after))) else {
            return false;
        };
        if self.s.status().power != ngfxe_emu_proto::payload::PowerState::On {
            return false;
        }
        let newest = self.newest_capture();
        // where the machine stands inside something no snapshot holds, the ring's newest, if it has the state too
        let snapshot = match self.s.capture_now() {
            Ok(b) => Some(b),
            Err(_) => self.s.capture_file(newest).filter(|_| newest > after),
        };
        let Some(snapshot) = snapshot else {
            return false;
        };
        let now = h.wall_us();
        self.write_moment(h, over, snapshot, newest, now);
        // left in good order: the next start may go on from here, however short this run was
        if let Some(m) = self.moment.as_mut()
            && m.tried_since.take().is_some()
        {
            h.job(Job::Remove {
                path: m.place.tried.clone(),
            });
        }
        true
    }

    /// The program is in sight again: guest time goes on from here.
    pub fn back<H: Host>(&mut self, h: &mut H) {
        if !self.ended && !self.closed {
            self.pause_quietly(false, h);
            self.publish_status(h, true);
        }
    }

    /// The moment the phone was in is over: it is stopped, off, or another. `on`: later ones are kept still.
    pub(super) fn moment_over<H: Host>(&mut self, h: &mut H, on: bool) {
        self.moment_unknown();
        let Some(m) = self.moment.as_mut() else {
            return;
        };
        let mut paths = vec![m.place.path.clone()];
        // left in good order: the mark goes with it
        if m.tried_since.take().is_some() {
            paths.push(m.place.tried.clone());
        }
        h.moment(MomentFile::Gone { paths });
        if !on {
            self.moment = None;
        }
    }

    /// The phone's state `st` as it is told: a phone that does not run has no moment.
    pub(super) fn moment_at<H: Host>(&mut self, h: &mut H, st: &PhoneState) {
        if !matches!(st, PhoneState::Running) {
            self.moment_over(h, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EVERY: u64 = 30_000_000;

    fn moment(held: Option<Held>) -> Moment {
        Moment::new(
            MomentPlace {
                path: "p/resume/resume.d4r".into(),
                tried: "p/resume/resume.try".into(),
                phone: "p".into(),
                options: [0; 32],
                held,
                every_us: EVERY,
                went_on: false,
                said: None,
            },
            0,
        )
    }

    fn die(b: u8) -> Vec<u8> {
        vec![b; 3 * 65_536]
    }

    /// A save makes every capture from before it useless, however new, and the next is written only once the host has
    /// the save in the folder.
    #[test]
    fn no_capture_from_before_a_save_is_written_after_it() {
        let mut m = moment(None);
        // nothing was kept yet: what the folder holds is not known
        assert_eq!(m.due(5, 0), None);
        m.given(&die(1), &[0, 1, 2], Some(b"card"), 5, false);
        assert_eq!(m.due(6, 0), None, "the host has not answered");
        m.answered(true);
        assert_eq!(m.due(5, 0), None, "from before the save");
        let first = m.due(6, 0).expect("the next one");
        m.written = Some((first, 6, 0));
        assert_eq!(m.due(6, EVERY), None, "the same one is not written twice");
        assert_eq!(m.due(7, EVERY - 1), None);
        assert_eq!(m.due(8, EVERY), Some(first));

        // the clock alone: the moment written stays good, and so do the captures from before
        m.given(&die(1), &[], Some(b"card"), 8, false);
        assert_eq!(m.due(8, EVERY), Some(first));
        m.answered(true);
        assert_eq!(m.due(8, EVERY), Some(first));

        // a contact on the SIM card alone is a save
        m.given(&die(1), &[], Some(b"card, a contact more"), 8, false);
        assert_eq!(m.due(9, 2 * EVERY), None, "under way");
        m.answered(true);
        assert_eq!(m.due(8, 2 * EVERY), None, "taken before the contact");
        let second = m.due(9, 2 * EVERY).expect("after it");
        assert_ne!(second, first);
        // and it is written sooner than the next would be
        m.written = Some((first, 8, 2 * EVERY));
        assert_eq!(m.due(9, 2 * EVERY + AFTER_SAVE_US - 1), None);
        assert_eq!(m.due(9, 2 * EVERY + AFTER_SAVE_US), Some(second));

        // one block of the flash
        let mut now = die(1);
        now[70_000] = 9;
        m.given(&now, &[1], Some(b"card, a contact more"), 9, true);
        assert_eq!(m.due(9, 9 * EVERY), None);
        assert!(m.due(10, 9 * EVERY).is_some_and(|d| d != second));
    }

    /// A phone that starts with what its folder holds has a moment at the ring's first capture, before it saved
    /// anything.
    #[test]
    fn a_phone_started_from_its_folder_needs_no_save_first() {
        let held = Held::of(&die(1), Some(b"card"));
        let mut m = moment(Some(held.clone()));
        assert_eq!(m.due(0, 0), None, "no capture yet");
        assert_eq!(m.due(1, 0), Some(held.digest()));
        // the clock kept again is no other state
        m.given(&die(1), &[], Some(b"card"), 1, false);
        assert_eq!(m.due(1, 0), Some(held.digest()));
        m.given(&die(1), &[], Some(b"a contact"), 1, false);
        assert_eq!(m.due(2, 0), None);
    }

    /// A phone that went on from its moment keeps that one until the mark is gone, and then its first newer one at
    /// once: a program ended a little later comes back to where the phone was, not to where it was the time before.
    #[test]
    fn a_phone_that_went_on_writes_its_next_moment_when_the_mark_goes() {
        let held = Held::of(&die(1), Some(b"card"));
        let mut m = moment(Some(held.clone()));
        m.tried_since = Some(0);
        assert_eq!(m.due(5, resume::TRIED_US - 1), None);
        m.tried_since = None;
        assert_eq!(m.due(5, resume::TRIED_US), Some(held.digest()));
    }

    /// A save while another is under way, and saves that are refused: nothing is written until the folder is known.
    #[test]
    fn what_the_folder_holds_is_known_only_once_the_last_save_is_in_it() {
        let mut m = moment(None);
        m.given(&die(1), &[], None, 1, false);
        m.given(&die(2), &[0, 1, 2], None, 2, false);
        m.answered(true);
        assert_eq!(m.due(3, 0), None, "the second is under way");
        m.answered(true);
        assert!(m.due(3, 0).is_some());
        assert_eq!(m.due(2, 0), None);

        // refused: the folder holds the one before, which no record here names
        m.given(&die(3), &[0, 1, 2], None, 3, false);
        m.answered(false);
        assert_eq!(m.due(9, 0), None);
        // the next is taken
        m.given(&die(3), &[0, 1, 2], None, 9, false);
        assert_eq!(m.due(10, 0), None);
        m.answered(true);
        assert!(m.due(10, 0).is_some());

        // two given, the first refused, the second taken: the one after them settles it
        m.given(&die(4), &[0, 1, 2], None, 10, false);
        m.given(&die(5), &[0, 1, 2], None, 11, false);
        m.answered(false);
        m.answered(true);
        assert_eq!(m.due(12, 0), None);
        m.given(&die(5), &[], None, 12, false);
        m.answered(true);
        assert!(m.due(13, 0).is_some());

        // the phone went back to a snapshot
        m.unknown(13);
        assert_eq!(m.due(14, 9 * EVERY), None);
        m.given(&die(1), &[], None, 14, false);
        m.answered(true);
        assert_eq!(m.due(14, 9 * EVERY), None);
        assert!(m.due(15, 9 * EVERY).is_some());
    }

    /// Numbers for the orders below (a xorshift).
    struct Numbers(u64);

    impl Numbers {
        fn below(&mut self, n: u64) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0 % n
        }
    }

    /// Every order of the phone's writes, its saves, their way to the disk (refused now and then), the ring's captures
    /// and the moment's own way, and the program ended after any of them: a moment whose record names what the folder
    /// holds was taken after all of it. The flash and the card are numbered by their versions, so later is higher.
    #[test]
    fn a_moment_that_names_what_the_folder_holds_has_all_of_it() {
        type State = (u8, u8);
        let bytes = |v: u8| vec![v; 100];
        let mut n = Numbers(0x9E37_79B9_7F4A_7C15);
        let (mut gone_on, mut saved_since) = (0, 0);
        for _ in 0..400 {
            let mut m = moment((n.below(2) == 0).then(|| Held::of(&bytes(0), Some(&bytes(0)))));
            // the phone's memory, the folder's, the ring's newest capture, and the states and the moment under way
            let (mut phone, mut folder): (State, State) = ((0, 0), (0, 0));
            let mut ring = (0, (0, 0));
            let mut keeper = std::collections::VecDeque::<(State, bool)>::new();
            let (mut before, mut whole) = (false, false);
            let mut answers = std::collections::VecDeque::new();
            let mut writer: Option<([u8; 32], State)> = None;
            let mut file: Option<([u8; 32], State)> = None;
            let mut now = 0;
            for _ in 0..120 {
                now += n.below(12_000_000);
                match n.below(10) {
                    0 => phone.0 += 1,
                    1 => phone.1 += 1,
                    2 | 3 => ring = (ring.0 + 1, phone),
                    4 => {
                        m.given(&bytes(phone.0), &[0], Some(&bytes(phone.1)), ring.0, false);
                        keeper.push_back((phone, std::mem::take(&mut whole)));
                    }
                    5 | 6 => {
                        if let Some((state, all)) = keeper.pop_front() {
                            // the changes since a state that was refused are refused with it
                            before = (before && !all) || n.below(8) == 0;
                            if !before {
                                folder = state;
                            }
                            answers.push_back(!before);
                        }
                    }
                    7 => {
                        while let Some(kept) = answers.pop_front() {
                            whole |= !kept;
                            m.answered(kept);
                        }
                    }
                    8 => {
                        if let Some(over) = m.due(ring.0, now) {
                            m.written = Some((over, ring.0, now));
                            writer = Some((over, ring.1));
                        }
                    }
                    _ => file = writer.take().or(file),
                }
                // ended here: what the next start finds
                if let Some((names, holds)) = file {
                    if names == Held::of(&bytes(folder.0), Some(&bytes(folder.1))).digest() {
                        gone_on += 1;
                        assert!(holds.0 >= folder.0 && holds.1 >= folder.1, "{holds:?} over {folder:?}");
                    } else {
                        saved_since += 1;
                    }
                }
            }
        }
        // both happen, and often
        assert!(gone_on > 4_000 && saved_since > 4_000, "{gone_on}, {saved_since}");
    }
}
