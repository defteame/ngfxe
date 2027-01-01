// SPDX-License-Identifier: MPL-2.0

//! How many threads a phone runs on. Its machine has one, the main one. A phone's family may offer parts that can each
//! run on a thread of their own beside it (a DSP, ahead of the rest), and the host lends them one where it has a
//! processor core for it. The phone does the same with one thread as with three; only its speed differs.
//!
//! - [`parts_of`]: which parts a phone has, by the speed switches its nodes ask the apps to turn on. No phone is named
//!   here.
//! - [`Computer`]: what a native host lends, by its count of processors, or as many as a person fixed. A page lends its
//!   workers itself (`@ngfxe/core`'s `second.ts`) and says how many ([`Lent`]).
//! - [`Threads`]: how many run and, where the phone could use more, why not: one line of its log, the same words in the
//!   page and the desktop app ([`Told`] says when).

use core::fmt;

/// The speed switches that put a part of a phone on a thread of its own, in the order the parts get one where there are
/// fewer threads than parts: the modem's DSP or a phone's only one, then the application engine's. The engine's stays on
/// the main thread for now, whatever a person fixes (`ngfxe-emu-session`'s `open/start.rs` says why).
pub const PARTS: [&str; 2] = ["two-cores", "app-two-cores"];

/// The most threads a phone can use: the main one and one for each of [`PARTS`].
pub const MOST: u8 = 1 + PARTS.len() as u8;

/// The parts a phone offers, of the speed switches its nodes ask the apps to turn on, in the order of [`PARTS`].
#[must_use]
pub fn parts_of(offered: &[&str]) -> Vec<&'static str> {
    PARTS.into_iter().filter(|p| offered.contains(p)).collect()
}

/// What of a phone can run beside its main thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Parts {
    /// How many such parts it has.
    pub count: u8,
    /// Whether its machine is one of several nodes, as an application engine beside its modem.
    pub joined: bool,
}

/// Why fewer threads run than a phone can use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// The computer has too few processor cores by its count.
    Few,
    /// The computer has no more processor cores free, by a page's trial.
    Cores,
    /// The page's trial found the next processor core slower than the main thread's.
    Slower,
    /// No such phone has been measured in this browser.
    Browser,
    /// No such phone has been measured on this system (a native host's).
    System,
    /// A thread ended while the phone ran.
    Lost,
    /// The page can't share memory between its workers.
    Memory,
    /// Switched off, or fixed at fewer.
    Off,
    /// One is still starting, or the phone hasn't asked for it yet.
    Waits,
}

impl Why {
    /// The reason a page names by `word` (`ngfxeThreads`, `@ngfxe/core`). With no word, or one unknown here, the page
    /// lends no more because it was told not to.
    #[must_use]
    pub fn of_word(word: &str) -> Why {
        match word {
            "few" => Why::Few,
            "cores" => Why::Cores,
            "slower" => Why::Slower,
            "browser" => Why::Browser,
            "lost" => Why::Lost,
            "memory" => Why::Memory,
            "waits" => Why::Waits,
            _ => Why::Off,
        }
    }
}

/// The threads a host lends a phone's parts beside the main one, and why no more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lent {
    /// How many: lent, whether or not each part has work at every moment.
    pub beside: u8,
    /// Why no more. Without a meaning where every part has one.
    pub why: Why,
}

impl Lent {
    /// A host that lends none.
    pub const NONE: Lent = Lent {
        beside: 0,
        why: Why::Off,
    };

    /// What stays of it once `lost` of the threads have ended.
    #[must_use]
    pub fn less(self, lost: u8) -> Lent {
        match lost.min(self.beside) {
            0 => self,
            n => Lent {
                beside: self.beside - n,
                why: Why::Lost,
            },
        }
    }
}

/// A computer as a native host sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Computer {
    /// Its logical processors.
    pub cores: usize,
    /// The number of threads a person fixed (1 to [`MOST`]): as many run then, whatever the computer's count; 3 is as 2.
    pub fixed: Option<u8>,
    /// Whether phones of several nodes have been measured on this kind of system.
    pub several: bool,
}

/// The logical processors a computer has for a phone of one node to get its second thread: the machine's, the part's, a
/// compiler's and the app's.
const CORES_FOR_ONE: usize = 4;

/// The logical processors a computer has for a phone of several nodes to get a thread for the first of its parts. Its
/// others stay on the main one unless a person fixes the number. By the count alone: a part that doesn't pay for its
/// thread at a moment comes back to the main one by itself.
const CORES_FOR_SEVERAL: usize = 6;

impl Computer {
    /// How many of a phone's `parts` get a thread beside the main one.
    #[must_use]
    pub fn most(self, Parts { count, joined }: Parts) -> u8 {
        if let Some(n) = self.fixed {
            return u8::from(n > 1).min(count);
        }
        let has = |wanted| u8::from(self.cores >= wanted).min(count);
        match (joined, self.several) {
            (true, true) => has(CORES_FOR_SEVERAL),
            (true, false) => 0,
            (false, _) => has(CORES_FOR_ONE),
        }
    }

    /// Whether any phone may get one, so that the host has to have a way to start it.
    #[must_use]
    pub fn any(self) -> bool {
        let all = [(1, false), (MOST - 1, true)].map(|(count, joined)| Parts { count, joined });
        all.into_iter().any(|parts| self.most(parts) != 0)
    }

    /// What it lends a phone with `parts`, by the count alone.
    #[must_use]
    pub fn lent(self, parts: Parts) -> Lent {
        let beside = self.most(parts);
        Lent {
            beside,
            why: if self.fixed.is_some() || beside != 0 {
                Why::Off
            } else if parts.joined && !self.several {
                Why::System
            } else {
                Why::Few
            },
        }
    }
}

/// The number of threads a text fixes (the page's `?secondcore=`, the desktop app's `NGFXE_THREADS`): 1 to [`MOST`].
#[must_use]
pub fn fixed(text: &str) -> Option<u8> {
    text.trim().parse().ok().filter(|n| (1..=MOST).contains(n))
}

/// How many threads a phone runs on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Threads {
    /// How many it can use, the main one among them.
    can: u8,
    /// How many run.
    run: u8,
    /// Why no more, where it can use more.
    why: Option<Why>,
}

impl Threads {
    /// Those of a phone with `parts` whose host lends them `lent`.
    #[must_use]
    pub fn new(parts: u8, lent: Lent) -> Threads {
        let run = lent.beside.min(parts);
        Threads {
            can: parts.saturating_add(1),
            run: run.saturating_add(1),
            why: (run < parts).then_some(lent.why),
        }
    }

    /// The line for the phone's log and report: `threads   2 of 3: two processor cores are free`.
    #[must_use]
    pub fn line(self) -> String {
        format!("threads   {self}")
    }
}

/// `none` for a phone with nothing to run beside its main thread, `3 of 3`, or `1 of 3: switched off`.
impl fmt::Display for Threads {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.can == 1 {
            return f.write_str("none");
        }
        write!(f, "{} of {}", self.run, self.can)?;
        f.write_str(match self.why {
            None => "",
            Some(Why::Few) => ": the computer has too few processor cores",
            Some(Why::Cores) if self.run == 1 => ": one processor core is free",
            Some(Why::Cores) if self.run == 2 => ": two processor cores are free",
            Some(Why::Cores) => ": no other processor core is free",
            Some(Why::Slower) => ": another processor core is slower",
            Some(Why::Browser) => ": not measured in this browser",
            Some(Why::System) => ": not measured on this system",
            Some(Why::Lost) => ": a thread ended",
            Some(Why::Memory) => ": the page can't share memory",
            Some(Why::Off) if self.run == 2 => ": the engine's DSP runs on the main thread",
            Some(Why::Off) => ": switched off",
            Some(Why::Waits) => ": not started yet",
        })
    }
}

/// How long the line waits for a thread that may still come, microseconds. A page's phone asks for one when its part
/// first has work, which one left alone may not have for a long time.
const PATIENCE_US: u64 = 10_000_000;

/// When a phone's line is said: once the number is known, and again when it is another.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Told(Option<Threads>);

impl Told {
    /// The line due now, `run_us` after the phone was opened, if one is. While a thread may still come nothing is said
    /// for `PATIENCE_US`, or until the phone's run `ends`; after that only what is more than was said, for a part that
    /// has nothing to do gives its thread back.
    pub fn next(&mut self, now: Threads, run_us: u64, ends: bool) -> Option<String> {
        let waits = now.why == Some(Why::Waits);
        let more = self.0.is_none_or(|said| said.why == now.why && said.run < now.run);
        if self.0 == Some(now) || waits && !(more && (ends || run_us >= PATIENCE_US)) {
            return None;
        }
        self.0 = Some(now);
        Some(now.line())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A desktop computer of `cores` logical processors.
    const fn desktop(cores: usize) -> Computer {
        Computer {
            cores,
            fixed: None,
            several: true,
        }
    }

    /// A phone of several nodes with `count` parts.
    const fn joined(count: u8) -> Parts {
        Parts { count, joined: true }
    }

    /// A phone of one node with one part, or none.
    const fn alone(count: u8) -> Parts {
        Parts { count, joined: false }
    }

    /// The line's words for a phone with `parts` on `c`, `lost` of whose threads have ended.
    fn words(c: Computer, parts: Parts, lost: u8) -> String {
        Threads::new(parts.count, c.lent(parts).less(lost)).to_string()
    }

    /// The words where a page says `beside` and `why`, for a phone with two parts.
    fn page(beside: u8, why: &str) -> String {
        let why = Why::of_word(why);
        Threads::new(2, Lent { beside, why }).to_string()
    }

    #[test]
    fn a_phone_s_parts_are_what_its_nodes_offer_in_one_order() {
        assert_eq!(parts_of(&["mpu-xlat", "app-two-cores", "two-cores"]), PARTS);
        assert_eq!(parts_of(&["two-cores"]), ["two-cores"]);
        // a name that only begins so is a test's
        assert!(parts_of(&["mcu-xlat", "two-cores.turns"]).is_empty());
        assert_eq!(usize::from(MOST), PARTS.len() + 1);
    }

    /// The numbers and the words by the count of processors: 1, 2, 3, 4, 6, 7 and 8.
    #[test]
    fn a_computer_lends_as_many_as_it_has_cores_for() {
        let by_cores = |parts| [1, 2, 3, 4, 6, 7, 8].map(|n| words(desktop(n), parts, 0));
        assert_eq!(
            by_cores(joined(2)),
            [
                "1 of 3: the computer has too few processor cores",
                "1 of 3: the computer has too few processor cores",
                "1 of 3: the computer has too few processor cores",
                "1 of 3: the computer has too few processor cores",
                "2 of 3: the engine's DSP runs on the main thread",
                "2 of 3: the engine's DSP runs on the main thread",
                "2 of 3: the engine's DSP runs on the main thread",
            ]
        );
        assert_eq!(
            by_cores(alone(1)),
            [
                "1 of 2: the computer has too few processor cores",
                "1 of 2: the computer has too few processor cores",
                "1 of 2: the computer has too few processor cores",
                "2 of 2",
                "2 of 2",
                "2 of 2",
                "2 of 2",
            ]
        );
        assert_eq!(
            by_cores(joined(1)),
            [
                "1 of 2: the computer has too few processor cores",
                "1 of 2: the computer has too few processor cores",
                "1 of 2: the computer has too few processor cores",
                "1 of 2: the computer has too few processor cores",
                "2 of 2",
                "2 of 2",
                "2 of 2",
            ]
        );
        assert_eq!([by_cores(alone(0)), by_cores(joined(0))], [["none"; 7]; 2]);
        assert_eq!(
            [1, 2, 3, 4, 8].map(|n| desktop(n).any()),
            [false, false, false, true, true]
        );
    }

    /// A fixed number holds on every computer, up to what the phone can use.
    #[test]
    fn a_fixed_number_is_kept_whatever_the_computer_has() {
        for cores in [1, 2, 3, 4, 8] {
            let at = |n| Computer {
                fixed: Some(n),
                ..desktop(cores)
            };
            assert_eq!(
                [1, 2, 3].map(|n| words(at(n), joined(2), 0)),
                [
                    "1 of 3: switched off",
                    "2 of 3: the engine's DSP runs on the main thread",
                    "2 of 3: the engine's DSP runs on the main thread"
                ],
                "{cores}"
            );
            for one in [alone(1), joined(1)] {
                assert_eq!(
                    [1, 2, 3].map(|n| words(at(n), one, 0)),
                    ["1 of 2: switched off", "2 of 2", "2 of 2"],
                    "{cores}"
                );
            }
            assert_eq!([1, 2, 3].map(|n| words(at(n), alone(0), 0)), ["none"; 3], "{cores}");
            assert_eq!([1, 2, 3].map(|n| at(n).any()), [false, true, true], "{cores}");
        }
        assert_eq!(["1", " 2 ", "3"].map(fixed), [Some(1), Some(2), Some(3)]);
        assert_eq!(["", "0", "4", "on", "-1", "2.5"].map(fixed), [None; 6]);
    }

    #[test]
    fn a_thread_that_ended_is_said_before_all_else() {
        assert_eq!(
            [1, 4, 7, 8, 16].map(|n| words(desktop(n), joined(2), 1)),
            [
                "1 of 3: the computer has too few processor cores",
                "1 of 3: the computer has too few processor cores",
                "1 of 3: a thread ended",
                "1 of 3: a thread ended",
                "1 of 3: a thread ended",
            ]
        );
        assert_eq!(words(desktop(8), joined(2), 9), "1 of 3: a thread ended");
        let three = Computer {
            fixed: Some(3),
            ..desktop(2)
        };
        assert_eq!(words(three, joined(2), 1), "1 of 3: a thread ended");
    }

    #[test]
    fn a_system_no_such_phone_was_measured_on_lends_none_until_it_is_fixed() {
        let system = Computer {
            several: false,
            ..desktop(8)
        };
        assert_eq!(words(system, joined(2), 0), "1 of 3: not measured on this system");
        assert_eq!(words(system, joined(1), 0), "1 of 2: not measured on this system");
        assert_eq!(words(system, alone(1), 0), "2 of 2", "a phone of one node has been");
        let three = Computer {
            fixed: Some(3),
            ..system
        };
        assert_eq!(
            words(three, joined(2), 0),
            "2 of 3: the engine's DSP runs on the main thread"
        );
        assert_eq!(words(three, joined(1), 0), "2 of 2");
    }

    #[test]
    fn a_page_s_reasons_have_the_same_words() {
        assert_eq!(page(2, ""), "3 of 3");
        assert_eq!(page(2, "cores"), "3 of 3", "no reason where all run");
        assert_eq!(page(0, "few"), "1 of 3: the computer has too few processor cores");
        assert_eq!(page(0, "cores"), "1 of 3: one processor core is free");
        assert_eq!(page(1, "cores"), "2 of 3: two processor cores are free");
        assert_eq!(page(1, "slower"), "2 of 3: another processor core is slower");
        assert_eq!(page(0, "browser"), "1 of 3: not measured in this browser");
        assert_eq!(page(1, "lost"), "2 of 3: a thread ended");
        assert_eq!(page(0, "memory"), "1 of 3: the page can't share memory");
        assert_eq!(page(0, "off"), "1 of 3: switched off");
        assert_eq!(
            page(1, ""),
            "2 of 3: the engine's DSP runs on the main thread",
            "one part of the two alone"
        );
        assert_eq!(page(1, "waits"), "2 of 3: not started yet");
        assert_eq!(page(9, "cores"), "3 of 3", "never more than the phone can use");
    }

    #[test]
    fn the_line_is_said_once_known_and_again_when_it_changes() {
        let at = |beside, why| Threads::new(2, Lent { beside, why });
        let mut told = Told::default();
        assert_eq!(told.next(at(0, Why::Waits), 0, false), None, "it may still come");
        assert_eq!(
            told.next(at(2, Why::Cores), 1, false).as_deref(),
            Some("threads   3 of 3")
        );
        assert_eq!(told.next(at(2, Why::Cores), 2, false), None);
        assert_eq!(
            told.next(at(1, Why::Waits), PATIENCE_US, true),
            None,
            "the last word stands"
        );
        assert_eq!(
            told.next(at(1, Why::Lost), PATIENCE_US, false).as_deref(),
            Some("threads   2 of 3: a thread ended")
        );
        assert_eq!(told.next(at(1, Why::Lost), PATIENCE_US, true), None);

        let mut never = Told::default();
        assert_eq!(
            never.next(at(0, Why::Waits), 1, true).as_deref(),
            Some("threads   1 of 3: not started yet"),
            "closed at once"
        );
        let mut alone = Told::default();
        let none = Threads::new(0, Lent::NONE);
        assert_eq!(alone.next(none, 0, false).as_deref(), Some("threads   none"));
        assert_eq!(alone.next(none, PATIENCE_US, true), None);
    }

    /// A phone left alone has a line too, and one more as each of its parts first has work.
    #[test]
    fn a_thread_that_does_not_come_is_said_after_a_while() {
        let at = |beside| {
            let why = Why::Waits;
            Threads::new(2, Lent { beside, why })
        };
        let mut told = Told::default();
        let mut say = |beside, run_us| told.next(at(beside), run_us, false);
        assert_eq!(say(0, PATIENCE_US - 1), None);
        assert_eq!(
            say(0, PATIENCE_US).as_deref(),
            Some("threads   1 of 3: not started yet")
        );
        assert_eq!(say(0, 2 * PATIENCE_US), None, "once");
        assert_eq!(
            say(1, 3 * PATIENCE_US).as_deref(),
            Some("threads   2 of 3: not started yet")
        );
        assert_eq!(say(0, 4 * PATIENCE_US), None, "given back");
        assert_eq!(say(1, 5 * PATIENCE_US), None, "and taken again");
        assert_eq!(say(2, 6 * PATIENCE_US).as_deref(), Some("threads   3 of 3"));
        assert_eq!(say(0, 7 * PATIENCE_US), None);
    }
}
