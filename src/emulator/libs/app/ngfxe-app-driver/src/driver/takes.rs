// SPDX-License-Identifier: MPL-2.0

//! LLE mode's whole sounds (in the browser and on the desktop): the phone's own DSP code runs below real time while
//! busy (RM-37 04.40's start-up tune at 20–42 % of real time natively, slower in a browser), so its sound reaches the
//! speakers in fragments. The core therefore also keeps each sound whole in machine time: a take opens at the first
//! sample above [`FLOOR`] (with the [`PRE_MS`] before it, so no attack is cut), runs while the sound goes on, and
//! closes as a playable WAV once [`QUIET_MS`] of machine time pass without a sample above the floor (the quiet kept to
//! [`TAIL_MS`]), at a pause, a restore, the session's end, or at [`TAKE_MAX_S`] of machine time. A take whose sound
//! spans less than [`SHORTEST_MS`] (a key click, a lone short beep) is not kept.
//!
//! A closed take goes into the phone folder's `sounds/` (`sound-lle-YYYYMMDD-HHMMSS.wav`, the newest kept per the
//! options' `sounds_kept`) and to the page, which offers it to save; that is the driver's part, and here the takes are
//! made in memory, portable and tested natively. Nothing reaches the session: its options and replay log are untouched,
//! so a replay writes no take.

use std::collections::VecDeque;

/// The takes' folder in a phone folder (the desktop's).
pub const DIR: &str = ngfxe_app_model::folder::SOUNDS_DIR;
/// A take's file name's prefix: `sound-lle-YYYYMMDD-HHMMSS.wav`.
pub const PREFIX: &str = "sound-lle";
/// The phone's sound rate (the mixer's), samples a second.
pub const RATE: u32 = 16_000;
/// A sample louder than this opens a take or keeps it open: a sound's faint beginning and end are in it.
pub const FLOOR: u16 = ngfxe_app_proto::protocol::sound_ring::FAINT;
/// The machine time kept before a take's first loud sample, milliseconds.
pub const PRE_MS: u32 = 50;
/// The quiet after which a take closes, milliseconds of machine time.
pub const QUIET_MS: u32 = 2_000;
/// The quiet a closed take keeps after its last loud sample, milliseconds.
pub const TAIL_MS: u32 = 250;
/// The shortest sound kept, from its first loud sample to its last, milliseconds: shorter is a click, not a take.
pub const SHORTEST_MS: u32 = 400;
/// The longest take, seconds of machine time: a longer sound goes on in the next one.
pub const TAKE_MAX_S: u32 = 600;
/// Whether a file's name is a take's (`sound-lle-…wav`, nothing but letters, digits, `-` and `_` between): a name alone,
/// never a path.
#[must_use]
pub fn is_take(name: &str) -> bool {
    name.strip_prefix(PREFIX)
        .and_then(|n| n.strip_suffix(".wav"))
        .is_some_and(|stamp| {
            stamp
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
}

/// The takes among the names of the files in a phone folder's `sounds/`, oldest first (their names are time-stamped, so
/// name order is time order).
#[must_use]
pub fn takes_of(names: Vec<String>) -> Vec<String> {
    let mut takes: Vec<String> = names.into_iter().filter(|n| is_take(n)).collect();
    takes.sort();
    takes
}

/// The takes a folder lets go of so that it keeps `kept` (`takes`, oldest first): the oldest, taken out of `takes`.
pub fn let_go<T>(takes: &mut Vec<T>, kept: usize) -> Vec<T> {
    let extra = takes.len().saturating_sub(kept);
    takes.drain(..extra).collect()
}

/// The takes a running phone's folder holds, by path (oldest first), and how many it keeps: each new take joins them,
/// and the oldest beyond the count are deleted, as on a change of the count.
#[derive(Debug, Default)]
pub struct Folder {
    paths: Vec<String>,
    kept: usize,
}

impl Folder {
    /// The folder's takes as the phone opens (the host kept `kept` of them: [`let_go`]).
    #[must_use]
    pub fn new(paths: Vec<String>, kept: usize) -> Folder {
        Folder { paths, kept }
    }

    /// The take at `path` written: the paths let go.
    pub fn written(&mut self, path: String) -> Vec<String> {
        self.paths.push(path);
        let_go(&mut self.paths, self.kept)
    }

    /// `kept` of them kept from now on: the paths let go.
    pub fn keep(&mut self, kept: usize) -> Vec<String> {
        self.kept = kept;
        let_go(&mut self.paths, kept)
    }
}

const fn samples(ms: u32) -> usize {
    (RATE / 1_000 * ms) as usize
}

/// A take closed and kept: its WAV, whole.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Closed {
    /// The WAV file's bytes (16-bit mono PCM at [`RATE`]).
    pub wav: Vec<u8>,
    /// Its samples.
    pub samples: u64,
}

impl Closed {
    /// Its length, seconds of machine time.
    #[must_use]
    pub fn seconds(&self) -> f64 {
        self.samples as f64 / f64::from(RATE)
    }
}

/// An open take.
struct Take {
    /// Its sound so far.
    pcm: Vec<i16>,
    /// Its first loud sample's place in it, and its last's.
    loud: (usize, usize),
    /// The quiet since its last loud sample.
    quiet: Vec<i16>,
}

/// A phone's takes.
#[derive(Default)]
pub struct Takes {
    open: Option<Take>,
    /// While no take is open: the last [`PRE_MS`] of sound.
    pre: VecDeque<i16>,
}

impl Takes {
    /// No take yet.
    #[must_use]
    pub fn new() -> Takes {
        Takes::default()
    }

    /// Whether a take is open.
    #[must_use]
    pub fn recording(&self) -> bool {
        self.open.is_some()
    }

    /// A slice's samples, in machine time: every take this closed and kept (a sound's end, or its length's cap).
    pub fn push(&mut self, pcm: &[i16]) -> Vec<Closed> {
        let mut closed = Vec::new();
        for &x in pcm {
            let loud = x.unsigned_abs() > FLOOR;
            if self.open.is_none() && loud {
                let pcm: Vec<i16> = self.pre.drain(..).collect();
                let first = pcm.len();
                self.open = Some(Take {
                    pcm,
                    loud: (first, first),
                    quiet: Vec::new(),
                });
            }
            let Some(t) = self.open.as_mut() else {
                if self.pre.len() == samples(PRE_MS) {
                    self.pre.pop_front();
                }
                self.pre.push_back(x);
                continue;
            };
            if loud {
                t.pcm.append(&mut t.quiet);
                t.loud.1 = t.pcm.len();
                t.pcm.push(x);
                if t.pcm.len() >= samples(1_000) * TAKE_MAX_S as usize {
                    closed.extend(self.close());
                }
            } else {
                t.quiet.push(x);
                if t.quiet.len() >= samples(QUIET_MS) {
                    closed.extend(self.close());
                }
            }
        }
        closed
    }

    /// Closes the open take, its quiet kept to [`TAIL_MS`] (a pause, a restore, the session's end, or its own quiet):
    /// the take, or `None` when none was open or its sound was too short to keep.
    pub fn close(&mut self) -> Option<Closed> {
        let mut t = self.open.take()?;
        let tail = t.quiet.len().min(samples(TAIL_MS));
        t.pcm.extend_from_slice(&t.quiet[..tail]);
        if t.loud.1 - t.loud.0 < samples(SHORTEST_MS) {
            return None;
        }
        let n = t.pcm.len() as u64;
        let mut wav = Vec::with_capacity(ngfxe_host::wav::HEADER_LEN + t.pcm.len() * 2);
        wav.extend_from_slice(&ngfxe_host::wav::header(RATE, n));
        for s in &t.pcm {
            wav.extend_from_slice(&s.to_le_bytes());
        }
        Some(Closed { wav, samples: n })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(n: usize, amp: i16) -> Vec<i16> {
        (0..n).map(|i| if i % 2 == 0 { amp } else { -amp }).collect()
    }

    #[test]
    fn a_sound_is_one_take_from_just_before_it_to_just_after_it() {
        let mut t = Takes::new();
        // silence opens nothing, and a floor's worth of noise neither
        assert!(t.push(&vec![0; 16_000]).is_empty());
        assert!(t.push(&tone(1_000, FLOOR as i16)).is_empty());
        assert!(!t.recording());
        // a sound with a short rest inside it: one take
        assert!(t.push(&tone(8_000, 1_000)).is_empty());
        assert!(
            t.push(&vec![0; samples(QUIET_MS) - 1]).is_empty(),
            "a rest is not the end"
        );
        assert!(t.push(&tone(4_000, 1_000)).is_empty());
        assert!(t.recording());
        // then quiet: closed, its quiet cut to the tail
        let closed = t.push(&vec![0; samples(QUIET_MS) + 100]);
        assert_eq!(closed.len(), 1);
        let c = &closed[0];
        let want = samples(PRE_MS) + 8_000 + samples(QUIET_MS) - 1 + 4_000 + samples(TAIL_MS);
        assert_eq!(c.samples, want as u64);
        let w = ngfxe_host::wav::read(&c.wav).unwrap();
        assert_eq!((w.rate, w.samples.len()), (RATE, want), "a whole WAV, playable");
        assert_eq!(
            &w.samples[samples(PRE_MS)..samples(PRE_MS) + 4],
            &[1_000, -1_000, 1_000, -1_000]
        );
        assert!((c.seconds() - want as f64 / 16_000.0).abs() < 1e-9);
        // a second sound, closed by a pause: its own take, its pre-roll the quiet after the first one closed
        assert!(t.push(&tone(8_000, 500)).is_empty());
        let c2 = t.close().expect("open");
        assert_eq!(c2.samples, 100 + 8_000);
        assert!(t.close().is_none(), "closed once");
        // a click is no take
        assert!(t.push(&tone(480, 2_000)).is_empty());
        assert!(t.push(&vec![0; samples(QUIET_MS)]).is_empty());
        assert!(!t.recording());
    }

    #[test]
    fn a_folder_keeps_its_newest_takes() {
        let take = |i: usize| format!("{PREFIX}-20260101-{i:06}.wav");
        let mut names: Vec<String> = (0..8).rev().map(take).collect();
        names.push("notes.txt".to_owned());
        names.push(format!("{PREFIX}-draft.txt"));
        let mut takes = takes_of(names);
        assert_eq!(
            takes,
            (0..8).map(take).collect::<Vec<_>>(),
            "the takes alone, oldest first"
        );
        assert_eq!(let_go(&mut takes, 5), [take(0), take(1), take(2)], "the oldest three");
        assert_eq!(takes, (3..8).map(take).collect::<Vec<_>>(), "the newest five");
        assert!(let_go(&mut takes, 5).is_empty(), "as many as it keeps");
        assert!(let_go(&mut takes, 20).is_empty(), "fewer than it keeps");
    }

    #[test]
    fn a_take_is_known_by_its_name_alone_never_a_path() {
        assert!(is_take("sound-lle-20261209-092732.wav"));
        assert!(is_take("sound-lle-20261209-092732-2.wav"));
        for not in [
            "sound-lle-20261209-092732.txt",
            "snap-lle-20261209-092732.wav",
            "sound-lle-/../../x.wav",
            r"sound-lle-..\x.wav",
            "sound-lle-a b.wav",
        ] {
            assert!(!is_take(not), "{not}");
        }
    }

    #[test]
    fn a_running_phone_s_folder_lets_its_oldest_takes_go() {
        let mut f = Folder::new(vec!["s/a.wav".into(), "s/b.wav".into()], 3);
        assert!(f.written("s/c.wav".into()).is_empty(), "three, as many as it keeps");
        assert_eq!(f.written("s/d.wav".into()), ["s/a.wav"], "the oldest let go");
        assert_eq!(
            f.keep(1),
            ["s/b.wav", "s/c.wav"],
            "fewer kept: the oldest let go at once"
        );
        assert!(f.keep(5).is_empty(), "more kept: nothing let go");
        assert!(f.written("s/e.wav".into()).is_empty());
        assert_eq!(f.paths, ["s/d.wav", "s/e.wav"]);
    }

    /// *Keep captured sounds* off: the folder keeps none, every take let go at once and each written after as well.
    #[test]
    fn a_folder_that_keeps_none_lets_every_take_go() {
        let mut f = Folder::new(vec!["s/a.wav".into(), "s/b.wav".into()], 3);
        assert_eq!(f.keep(0), ["s/a.wav", "s/b.wav"]);
        assert_eq!(f.written("s/c.wav".into()), ["s/c.wav"]);
        assert!(f.paths.is_empty());
        let mut v = vec![1, 2];
        assert_eq!(let_go(&mut v, 0), [1, 2]);
        assert!(v.is_empty());
    }

    #[test]
    fn a_long_sound_goes_on_in_the_next_take() {
        let mut t = Takes::new();
        let cap = samples(1_000) * TAKE_MAX_S as usize;
        let mut closed = Vec::new();
        let chunk = tone(160_000, 3_000);
        let mut fed = 0;
        while fed < cap + 16_000 {
            closed.extend(t.push(&chunk));
            fed += chunk.len();
        }
        assert_eq!(closed.len(), 1, "cut at the cap");
        assert_eq!(closed[0].samples, cap as u64);
        assert!(t.recording(), "and the sound goes on in the next");
    }
}
