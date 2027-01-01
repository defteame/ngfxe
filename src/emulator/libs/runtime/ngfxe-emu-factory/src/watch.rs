// SPDX-License-Identifier: MPL-2.0

//! How far a build has gone inside its long stages, told while they run: the first boot of the `tiku`, `wd2` and
//! `upp-omap1` families runs minutes of a live phone, so a person's build is told by the phone's own steps, not only at
//! its stages' ends ([`Progress`]). The procedure names the parts of the stage about to run, each with its words and its
//! span of the build in thousandths ([`Part`], `parts`); the stage runner tells the steps after each slice
//! (`crate::stages`, `slice`), and a stage that is no phone's run counts what it does itself (`reached`);
//! the host's teller ([`crate::Host::teller`]) hears the part's words and the build's thousandths each time they move,
//! and may ask the build to stop (a person's *Cancel*): the stage's run is then paused, it ends short, and the build
//! fails at its checks. A host without a teller watches nothing. A build runs on one thread, its stages in process, so
//! what is watched is the thread's (`watch`: while its guard lives).
//!
//! [`Progress`]: crate::Progress

use std::cell::Cell;

use ngfxe_emu_proto::api::Command;
use ngfxe_emu_session::Session;

use crate::Host;

/// A host's teller: the part's words, the thousandths of the build done, and [`MILLE`]; `false` asks the build to stop.
pub type Teller = Box<dyn FnMut(&str, u32, u32) -> bool + Send>;

/// What a build is told in: thousandths.
pub const MILLE: u32 = 1000;

/// A part of a build: its words for a person, the thousandths of the build at its start and its end, and within the
/// stage's run the steps at its start and its end (both 0 for a part with no run, told as it begins).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Part {
    /// Its words.
    pub words: &'static str,
    /// The build's thousandths at its start.
    pub from: u32,
    /// The build's thousandths at its end.
    pub to: u32,
    /// The steps of the stage's run at its start.
    pub start: u64,
    /// The steps of the stage's run at its end.
    pub end: u64,
}

impl Part {
    /// The build's thousandths at `steps` of the stage's run: in proportion to the part's steps, short of its end
    /// until the next part begins (a run that goes past what the part expects is held there).
    #[must_use]
    pub fn at(&self, steps: u64) -> u32 {
        let span = self.end.saturating_sub(self.start);
        if span == 0 || self.to <= self.from {
            return self.from;
        }
        let done = u128::from(steps.saturating_sub(self.start).min(span));
        let width = u128::from(self.to - self.from - 1);
        self.from + u32::try_from(done * width / u128::from(span)).unwrap_or(0)
    }
}

/// The build this thread runs, as watched.
struct Watching {
    tell: Teller,
    /// The parts of the stage running now.
    parts: Vec<Part>,
    /// What was told last: the part and the thousandths.
    told: Option<(&'static str, u32)>,
}

thread_local! {
    /// The build this thread runs, watched while its guard lives ([`watch`]).
    static WATCHING: Cell<Option<Watching>> = const { Cell::new(None) };
}

/// `f` over the build this thread runs, as watched (taken out for the call and put back).
fn with<R>(f: impl FnOnce(&mut Option<Watching>) -> R) -> R {
    WATCHING.with(|c| {
        let mut w = c.take();
        let r = f(&mut w);
        c.set(w);
        r
    })
}

/// While it lives, this thread's build is watched.
#[must_use = "the build is watched only while the guard lives"]
pub struct Guard(());

impl Drop for Guard {
    fn drop(&mut self) {
        WATCHING.with(Cell::take);
    }
}

/// Watches this thread's build with `host`'s teller, where it has one, from its first part `first` (told now).
pub(crate) fn watch(host: &dyn Host, first: Part) -> Option<Guard> {
    let tell = host.teller()?;
    WATCHING.with(|w| {
        w.set(Some(Watching {
            tell,
            parts: Vec::new(),
            told: None,
        }));
    });
    parts(&[first]);
    Some(Guard(()))
}

/// The parts of the stage about to run, in order; the first is told now.
pub(crate) fn parts(parts: &[Part]) {
    with(|w| {
        if let Some(w) = w.as_mut() {
            w.parts = parts.to_vec();
            w.tell_at(0);
        }
    });
}

/// After a slice of a stage's run (`crate::stages`): the part at `s`'s steps, told where it moved; a build its host
/// asked to stop has its run paused, so the stage ends short.
pub(crate) fn slice(s: &mut Session) {
    if !reached(s.steps()) {
        s.command(Command::Pause);
    }
}

/// The stage under way has come to `steps` of its own count (a phone's steps, or the bytes a chip was written with):
/// its part is told where it moved. Whether the build goes on.
pub(crate) fn reached(steps: u64) -> bool {
    with(|w| w.as_mut().is_none_or(|w| w.tell_at(steps)))
}

/// Whether this thread's build is watched: its host then tells the parts' words and thousandths in place of the stage
/// counts ([`crate::Progress`]).
#[must_use]
pub fn watching() -> bool {
    with(|w| w.is_some())
}

impl Watching {
    /// Tells the part at `steps` of the stage's run where it moved; whether the build goes on.
    fn tell_at(&mut self, steps: u64) -> bool {
        let Some(p) = self
            .parts
            .iter()
            .rev()
            .find(|p| p.start <= steps)
            .or(self.parts.first())
        else {
            return true;
        };
        let now = (p.words, p.at(steps));
        if self.told == Some(now) {
            return true;
        }
        self.told = Some(now);
        (self.tell)(now.0, now.1, MILLE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Part = Part {
        words: "a",
        from: 100,
        to: 300,
        start: 0,
        end: 1_000,
    };

    /// A part's thousandths climb with its steps, short of its end, and hold there past what it expects.
    #[test]
    fn a_part_climbs_with_its_steps_and_holds_short_of_its_end() {
        assert_eq!([0, 500, 999, 1_000, 5_000].map(|s| A.at(s)), [100, 199, 298, 299, 299]);
        let told_once = Part { start: 7, end: 7, ..A };
        assert_eq!(told_once.at(1_000), 100);
    }

    /// The part told is the last begun; each is told once it moves, and a stop asked is the teller's `false`.
    #[test]
    fn the_part_begun_is_told_as_it_moves() {
        let heard = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let h = std::sync::Arc::clone(&heard);
        let mut w = Watching {
            tell: Box::new(move |words, done, of| {
                h.lock().unwrap().push((words.to_owned(), done, of));
                done < 500
            }),
            parts: vec![
                A,
                Part {
                    words: "b",
                    from: 300,
                    to: 900,
                    start: 1_000,
                    end: 2_000,
                },
            ],
            told: None,
        };
        assert!(w.tell_at(0) && w.tell_at(0) && w.tell_at(500));
        assert!(w.tell_at(1_000));
        assert!(!w.tell_at(1_500), "the teller asked the build to stop");
        let heard = heard.lock().unwrap().clone();
        let words: Vec<(&str, u32)> = heard.iter().map(|(w, d, _)| (w.as_str(), *d)).collect();
        assert_eq!(words, [("a", 100), ("a", 199), ("b", 300), ("b", 599)]);
        assert!(heard.iter().all(|(_, _, of)| *of == MILLE));
    }
}
