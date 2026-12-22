// SPDX-License-Identifier: MPL-2.0

//! The sound's output kept playing: a stream on the present default device, opened again when it ends or takes no more
//! sound.
//!
//! A `cpal` stream ends on any error its loop meets, whatever its kind, and a device that vanishes can leave a stream
//! that reports nothing and calls back no more. So every error but an overrun asks for a new stream, and so does
//! [`STALL`] without a callback. An output that has not started yet is not one that stopped: a virtual one can take
//! its first sound 1.0 to 1.7 s after it opens \[D\], a headset that must wake longer, and another stream would only
//! begin that wait again. After [`START`] the app says that there is no sound ([`AudioShared::silent`]), until a stream
//! has started; the stream itself is waited for longer, and each one after it longer still ([`patience`]), until one
//! has played on for [`SETTLED`]. A key once the app has said so does not wait: another stream is opened at once.
//!
//! What comes while no stream takes sound is late by the time one does. The ring is emptied for each new stream, and
//! what an open one finds past the target is trimmed ([`super::audio`]), so the sound starts at its usual delay. While
//! no device opens there is a new try every [`RETRY`].
//!
//! The device is the computer's default one at the time of the try; the app has no setting for another.
//!
//! Each stream lives on a thread of its own, which opens it, holds it and drops it: a device can take a second to open
//! and a broken one may never return, and the core's thread waits for neither. A stream given up while it hangs is
//! told apart by its number ([`AudioShared::stream`]): its callback, should it come back, plays silence.

use std::any::Any;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};

use super::audio::AudioShared;

/// A stream that plays, without a callback for so long, is given up.
const STALL: Duration = Duration::from_secs(1);
/// How long a stream may take to start before the app says there is no sound \[S\]: three times the slowest start
/// measured (1.7 s, a virtual output).
const START: Duration = Duration::from_secs(5);
/// The longest a stream without sound is waited for.
const LONGEST: Duration = Duration::from_secs(60);
/// The callbacks after which a stream has started, about a tenth of a second \[S\]: a device can take its first buffer
/// before it runs.
const STARTED: u64 = 10;
/// A stream that has played for so long plays: what came before it no longer counts.
const SETTLED: Duration = Duration::from_secs(10);
/// From one try to the next where no device opens, or a stream ended before it settled.
const RETRY: Duration = Duration::from_secs(2);
/// How long a new stream's thread waits for the one before to be gone: some hosts open a device once only.
const CLOSING: Duration = Duration::from_millis(500);

/// How long a stream without sound is waited for after `n` given up in a row: 5, 10, 20, 40 s, then [`LONGEST`].
fn patience(n: u32) -> Duration {
    (START * (1 << n.min(4))).min(LONGEST)
}

/// What opens a stream: the host's audio ([`super::audio`]), or a test's.
pub(crate) trait Outputs: Send + Sync + 'static {
    /// Stream `number` on the present default device, playing until it is dropped; or why there is none.
    fn open(&self, number: u32) -> Result<Box<dyn Any>, String>;
}

/// A stream's thread as the core's thread sees it.
struct Stream {
    /// What its opening came to.
    opened: Receiver<Result<(), String>>,
    /// Dropped: the thread drops its stream and ends.
    _hold: Sender<()>,
    /// Closed once the thread has dropped its stream.
    gone: Receiver<()>,
}

/// Where the output is.
enum State {
    /// Being opened since then.
    Opening(Stream, Instant),
    /// Open: the callbacks counted when it opened and at the last look, when they last moved (before the first, when it
    /// was asked for), and since when it has started.
    Playing {
        stream: Stream,
        first: u64,
        seen: u64,
        moved: Instant,
        began: Option<Instant>,
    },
    /// None, since a try at that time.
    None(Instant),
}

/// The output's end, looked after by the core's thread ([`Output::maintain`]).
pub(crate) struct Output {
    outputs: Arc<dyn Outputs>,
    shared: Arc<AudioShared>,
    state: State,
    /// The streams given up in a row, none of them [`SETTLED`].
    given_up: u32,
    /// A key since the last look.
    key: bool,
}

impl Output {
    /// The first stream asked for.
    pub(crate) fn start(outputs: Arc<dyn Outputs>, shared: Arc<AudioShared>, now: Instant) -> Output {
        let stream = open(&outputs, &shared, None);
        Output {
            outputs,
            shared,
            state: State::Opening(stream, now),
            given_up: 0,
            key: false,
        }
    }

    /// The person pressed a key: an output the app has said is not there is tried again at the next look.
    pub(crate) fn key(&mut self) {
        self.key = true;
    }

    /// Looks at the output and opens another where it ended, stands still or is not there yet. Never waits.
    pub(crate) fn maintain(&mut self, now: Instant) {
        let state = std::mem::replace(&mut self.state, State::None(now));
        self.state = match state {
            State::Opening(s, since) => match s.opened.try_recv() {
                Ok(Ok(())) => {
                    let callbacks = self.shared.callbacks.load(Relaxed);
                    State::Playing {
                        stream: s,
                        first: callbacks,
                        seen: callbacks,
                        moved: since,
                        began: None,
                    }
                }
                Ok(Err(why)) => self.failed(why, since),
                Err(TryRecvError::Disconnected) => self.failed("the output's thread ended".to_owned(), since),
                Err(TryRecvError::Empty) => {
                    let still = now.duration_since(since);
                    if self.waits(still, patience(self.given_up + 1), "the output did not open within 5 s") {
                        State::Opening(s, since)
                    } else {
                        self.again(s, now)
                    }
                }
            },
            State::Playing {
                stream,
                first,
                seen,
                moved,
                began,
            } => {
                let callbacks = self.shared.callbacks.load(Relaxed);
                let moves = callbacks != seen;
                let moved = if moves { now } else { moved };
                let began = began.or_else(|| (callbacks.wrapping_sub(first) >= STARTED).then_some(now));
                if let Some(began) = began
                    && moves
                {
                    self.shared.silent.store(false, Relaxed);
                    if now.duration_since(began) >= SETTLED {
                        self.given_up = 0;
                    }
                }
                let limit = match (began, self.given_up) {
                    (None, n) => patience(n + 1),
                    (Some(_), 0) => STALL,
                    (Some(_), n) => patience(n - 1),
                };
                if self.shared.invalid.load(Relaxed) {
                    if began.is_some() && self.given_up == 0 {
                        self.again(stream, now)
                    } else {
                        // not another at once: it could end as soon
                        self.given_up = self.given_up.saturating_add(1);
                        self.none(now)
                    }
                } else if self.waits(now.duration_since(moved), limit, "the output took no sound for 5 s") {
                    State::Playing {
                        stream,
                        first,
                        seen: callbacks,
                        moved,
                        began,
                    }
                } else {
                    self.again(stream, now)
                }
            }
            State::None(tried) if now.duration_since(tried) >= RETRY => {
                State::Opening(open(&self.outputs, &self.shared, None), now)
            }
            none @ State::None(_) => none,
        };
        self.key = false;
    }

    /// Whether a stream without sound for `still` is waited for: until `limit`, and from [`START`] on, when the app says
    /// for this reason that there is no sound, only until a key.
    fn waits(&self, still: Duration, limit: Duration, why: &str) -> bool {
        if still >= START {
            self.shared.error(why.to_owned());
            self.shared.silent.store(true, Relaxed);
            return still < limit && !self.key;
        }
        if still >= limit {
            self.shared.error("the output took no sound for a second".to_owned());
        }
        still < limit
    }

    /// Another stream in this one's place.
    fn again(&mut self, stream: Stream, now: Instant) -> State {
        self.given_up = self.given_up.saturating_add(1);
        self.shared.rebuilds.fetch_add(1, Relaxed);
        State::Opening(open(&self.outputs, &self.shared, Some(stream)), now)
    }

    /// No output for this reason ([`Output::none`]).
    fn failed(&self, why: String, since: Instant) -> State {
        self.shared.error(why);
        self.none(since)
    }

    /// No output for now, the last error saying why; the next try counts from `since`.
    fn none(&self, since: Instant) -> State {
        self.shared.silent.store(true, Relaxed);
        State::None(since)
    }
}

/// The next stream's thread, the one `before` told to go.
fn open(outputs: &Arc<dyn Outputs>, shared: &Arc<AudioShared>, before: Option<Stream>) -> Stream {
    let number = shared.stream.fetch_add(1, Relaxed).wrapping_add(1);
    shared.invalid.store(false, Relaxed);
    // what was queued for the stream before is late by now
    shared.flush.store(true, Relaxed);
    let (say, opened) = channel();
    let (hold, held) = channel::<()>();
    let (done, gone) = channel::<()>();
    let before = before.map(|b| b.gone);
    let outputs = Arc::clone(outputs);
    let run = move || {
        let _done = done;
        if let Some(b) = before {
            let _ = b.recv_timeout(CLOSING);
        }
        match outputs.open(number) {
            Ok(stream) => {
                let _ = say.send(Ok(()));
                let _ = held.recv();
                drop(stream);
            }
            Err(why) => {
                let _ = say.send(Err(why));
            }
        }
    };
    // a thread that cannot start drops `say`: the output says so at the next look
    let _ = std::thread::Builder::new().name("ngfxe-sound".to_owned()).spawn(run);
    Stream {
        opened,
        _hold: hold,
        gone,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use std::sync::atomic::AtomicU32;

    /// What a test's device does when it is opened.
    enum Does {
        Plays,
        Fails(&'static str),
        /// Opens once the sender is used or dropped.
        Hangs(Receiver<()>),
        /// Opens, and takes until the sender is used or dropped to close.
        ClosesLate(Receiver<()>),
    }

    /// A stream whose closing waits.
    struct Late(Receiver<()>);
    impl Drop for Late {
        fn drop(&mut self) {
            let _ = self.0.recv();
        }
    }

    /// A device by a script, one entry a try; past its end it plays.
    struct Script {
        does: Mutex<std::collections::VecDeque<Does>>,
        tries: AtomicU32,
        /// The streams open now, by number.
        open: Arc<Mutex<Vec<u32>>>,
    }
    struct Held(u32, Arc<Mutex<Vec<u32>>>, Option<Late>);
    impl Drop for Held {
        fn drop(&mut self) {
            drop(self.2.take());
            self.1.lock().unwrap().retain(|n| *n != self.0);
        }
    }
    impl Outputs for Script {
        fn open(&self, number: u32) -> Result<Box<dyn Any>, String> {
            self.tries.fetch_add(1, Relaxed);
            let does = self.does.lock().unwrap().pop_front().unwrap_or(Does::Plays);
            let late = match does {
                Does::Plays => None,
                Does::Fails(why) => return Err(why.to_owned()),
                Does::Hangs(until) => {
                    let _ = until.recv();
                    None
                }
                Does::ClosesLate(until) => Some(Late(until)),
            };
            self.open.lock().unwrap().push(number);
            Ok(Box::new(Held(number, Arc::clone(&self.open), late)))
        }
    }

    /// An output over a script, on a clock of the test's own.
    struct Bench {
        out: Output,
        device: Arc<Script>,
        shared: Arc<AudioShared>,
        now: Instant,
    }
    impl Bench {
        fn new(does: Vec<Does>) -> Bench {
            let device = Arc::new(Script {
                does: Mutex::new(does.into()),
                tries: AtomicU32::new(0),
                open: Arc::default(),
            });
            let shared = Arc::new(AudioShared::default());
            let now = Instant::now();
            let outputs: Arc<dyn Outputs> = Arc::clone(&device) as Arc<dyn Outputs>;
            let mut b = Bench {
                out: Output::start(outputs, Arc::clone(&shared), now),
                device,
                shared,
                now,
            };
            b.settle();
            b
        }
        /// Looks until the try under way has come to something (a second of real time at most).
        fn settle(&mut self) {
            for _ in 0..1_000 {
                self.out.maintain(self.now);
                if !matches!(self.out.state, State::Opening(..)) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        /// `ms` of the test's clock, a look every 100 ms, the device taking sound at each where it `plays`.
        fn pass(&mut self, ms: u64, plays: bool) {
            for _ in 0..ms / 100 {
                self.now += Duration::from_millis(100);
                if plays {
                    self.shared.callbacks.fetch_add(10, Relaxed);
                }
                self.out.maintain(self.now);
                if !matches!(self.out.state, State::Opening(..)) {
                    continue;
                }
                self.settle();
            }
        }
        fn playing(&self) -> bool {
            matches!(self.out.state, State::Playing { .. })
        }
        fn silent(&self) -> bool {
            self.shared.silent.load(Relaxed)
        }
        fn tries(&self) -> u32 {
            self.device.tries.load(Relaxed)
        }
        fn last_error(&self) -> String {
            self.shared.last_error.lock().unwrap().clone()
        }
    }

    /// A stream that plays is left alone.
    #[test]
    fn a_playing_output_is_opened_once() {
        let mut b = Bench::new(vec![]);
        b.pass(60_000, true);
        assert!(b.playing() && !b.silent());
        assert_eq!(b.tries(), 1);
    }

    /// An error of whatever kind, and the next stream plays; the app never says there is no output.
    #[test]
    fn an_output_that_ended_is_opened_again() {
        let mut b = Bench::new(vec![]);
        b.pass(1_000, true);
        b.shared.invalid.store(true, Relaxed);
        b.pass(100, false);
        assert!(b.playing() && !b.silent());
        assert_eq!(b.tries(), 2);
        assert!(!b.shared.invalid.load(Relaxed));
        assert!(b.shared.flush.load(Relaxed), "what was queued is dropped");
    }

    /// A device gone without a word: no callback for a second.
    #[test]
    fn an_output_that_takes_no_sound_is_opened_again() {
        let mut b = Bench::new(vec![]);
        b.pass(1_000, true);
        b.pass(900, false);
        assert_eq!(b.tries(), 1, "a short stall is a loaded machine's");
        b.pass(200, false);
        assert!(b.playing());
        assert_eq!(b.tries(), 2);
        assert_eq!(b.last_error(), "the output took no sound for a second");
    }

    /// An output that starts late is waited for: opened once, and the app says nothing.
    #[test]
    fn an_output_slow_to_start_is_not_opened_again() {
        for (first_buffer, late) in [(0, 1_000), (0, 1_700), (1, 1_700), (0, 4_800)] {
            let mut b = Bench::new(vec![]);
            b.shared.callbacks.fetch_add(first_buffer, Relaxed);
            b.pass(late, false);
            assert!(b.playing() && !b.silent(), "{late} ms");
            b.pass(10_000, true);
            assert!(b.playing() && !b.silent(), "{late} ms");
            assert_eq!(b.tries(), 1, "{late} ms");
            assert_eq!(b.last_error(), "", "{late} ms");
        }
    }

    /// An output that needs longer than the app waits with its words: said, and it starts by itself, opened once.
    #[test]
    fn an_output_slower_than_five_seconds_still_starts() {
        let mut b = Bench::new(vec![]);
        b.pass(4_900, false);
        assert!(!b.silent());
        b.pass(100, false);
        assert!(b.silent());
        assert_eq!(b.last_error(), "the output took no sound for 5 s");
        b.pass(3_000, false);
        assert!(b.playing() && b.silent());
        b.pass(200, true);
        assert!(b.playing() && !b.silent());
        assert_eq!(b.tries(), 1);
    }

    /// An output that never starts is opened again after 10, 20, 40, then every 60 seconds, not every five; the app
    /// says all the while that there is no sound. One that plays on starts the count anew.
    #[test]
    fn an_output_that_never_starts_is_waited_for_longer_each_time() {
        let mut b = Bench::new(vec![]);
        let mut at = Vec::new();
        for tenths in 1..=2_500 {
            let before = b.tries();
            b.pass(100, false);
            if b.tries() != before {
                at.push(tenths / 10);
            }
            assert_eq!(b.silent(), tenths >= 50, "at {tenths} tenths");
        }
        assert_eq!(at, [10, 30, 70, 130, 190, 250]);
        b.pass(200, true);
        assert!(!b.silent());
        b.pass(11_000, true);
        let before = b.tries();
        b.pass(1_100, false);
        assert_eq!(b.tries(), before + 1, "a stall of a second once more");
        b.pass(9_800, false);
        assert_eq!(b.tries(), before + 1);
    }

    /// A key once the app has said there is no sound: another stream at once, with its own five seconds, which further
    /// keys leave alone. A key before is not kept.
    #[test]
    fn a_key_after_five_seconds_does_not_wait() {
        let mut b = Bench::new(vec![]);
        b.pass(3_000, false);
        b.out.key();
        b.pass(3_000, false);
        assert_eq!(b.tries(), 1);
        assert!(b.silent());
        b.out.key();
        b.pass(100, false);
        assert_eq!(b.tries(), 2);
        for _ in 0..45 {
            b.out.key();
            b.pass(100, false);
        }
        assert_eq!(b.tries(), 2);
        b.pass(200, true);
        assert!(b.playing() && !b.silent());
        b.out.key();
        b.pass(100, true);
        assert_eq!(b.tries(), 2, "a key while it plays changes nothing");
    }

    /// An output that takes sound for a moment and stops, each time it is opened (a headset not awake yet takes what
    /// its driver buffers): waited for longer each time too.
    #[test]
    fn an_output_that_only_begins_is_waited_for_longer_each_time() {
        let mut b = Bench::new(vec![]);
        let mut at = Vec::new();
        for tenths in 1..=400 {
            let before = b.tries();
            let plays = at.last().is_none_or(|last| tenths - last <= 2) && (tenths <= 2 || !at.is_empty());
            b.pass(100, plays);
            if b.tries() != before {
                at.push(tenths);
            }
        }
        assert_eq!(at, [12, 64, 166, 368], "tenths of a second");
    }

    /// An output that ends as soon as it opens is tried every two seconds, not over and over.
    #[test]
    fn an_output_that_ends_at_once_is_not_opened_over_and_over() {
        let mut b = Bench::new(vec![]);
        b.pass(1_000, true);
        for _ in 0..40 {
            if b.playing() {
                b.shared.error("DeviceNotAvailable: gone".to_owned());
                b.shared.invalid.store(true, Relaxed);
            }
            b.pass(100, false);
        }
        assert!(b.silent());
        assert_eq!(b.last_error(), "DeviceNotAvailable: gone");
        assert!((3..=4).contains(&b.tries()), "{} tries in 4 s", b.tries());
        b.pass(3_000, true);
        assert!(b.playing() && !b.silent());
    }

    /// No device: the app says so, a try every two seconds, and it plays once a device is back.
    #[test]
    fn an_output_comes_back_with_its_device() {
        let mut b = Bench::new(vec![
            Does::Plays,
            Does::Fails("no default output device"),
            Does::Fails("no default output device"),
            Does::Fails("no default output device"),
        ]);
        b.pass(500, true);
        assert!(!b.silent());
        b.shared.invalid.store(true, Relaxed);
        b.pass(100, false);
        assert!(b.silent());
        assert_eq!((b.tries(), b.last_error().as_str()), (2, "no default output device"));
        b.pass(4_100, false);
        assert!(b.silent());
        assert_eq!(b.tries(), 4, "a try every 2 s");
        b.pass(2_000, false);
        assert!(b.playing() && b.silent(), "open, and no sound taken yet");
        b.pass(100, true);
        assert!(b.playing() && !b.silent());
        assert_eq!(b.last_error(), "no default output device", "kept for a report");
    }

    /// A device that hangs as it opens: said after five seconds, given up after ten; should it open after all, it is
    /// closed again.
    #[test]
    fn an_output_that_hangs_while_opening_is_given_up() {
        let (release, until) = channel();
        let mut b = Bench::new(vec![Does::Hangs(until)]);
        assert!(!b.playing() && !b.silent());
        b.now += START;
        b.out.maintain(b.now);
        assert!(!b.playing() && b.silent());
        assert_eq!(b.last_error(), "the output did not open within 5 s");
        assert_eq!(b.shared.stream.load(Relaxed), 1);
        b.now += START;
        b.settle();
        b.pass(100, true);
        assert!(b.playing() && !b.silent());
        assert_eq!(b.shared.stream.load(Relaxed), 2);
        drop(release);
        for _ in 0..1_000 {
            if b.tries() == 2 && *b.device.open.lock().unwrap() == [2] {
                return;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        panic!("the late stream stays open: {:?}", b.device.open.lock().unwrap());
    }

    /// A stream that never closes does not keep the next one from opening.
    #[test]
    fn an_output_that_hangs_while_closing_is_left_behind() {
        let (_never, until) = channel();
        let mut b = Bench::new(vec![Does::ClosesLate(until)]);
        b.pass(500, true);
        b.shared.invalid.store(true, Relaxed);
        b.pass(100, false);
        assert!(b.playing());
        assert_eq!(b.tries(), 2);
    }
}
