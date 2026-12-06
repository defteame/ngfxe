// SPDX-License-Identifier: MPL-2.0

//! A file a day, kept seven days: the log's lines under Kubernetes (`NGFXE_GW_LOG_DIR`, [`crate::log`]) and the abuse
//! store's in its folder (`NGFXE_GW_ABUSE_DIR`, [`crate::blocks`]); and [`DayLines`], a day's lines for the admin port.

use std::sync::{Mutex, PoisonError};

use crate::log::Sink;

/// The days a file of [`Days`] is kept: the day's and the six before it.
pub(crate) const DAYS_KEPT: i64 = 7;

/// The folder's octets at most by default, MiB (`NGFXE_GW_LOG_MAX_MIB`) \[S\]: under the `emptyDir`'s 256 MiB, past which
/// the kubelet evicts the pod.
pub(crate) const DAYS_MAX_MIB: u64 = 200;

/// A day's lines as a store has them (the log's folder, the abuse store), for the admin port ([`crate::admin`]).
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum DayLines {
    /// Its file, to stream whole (it may be far larger than the container's memory); missing when the day had no line.
    File(std::path::PathBuf),
    /// The lines themselves, from memory.
    Text(String),
    /// What was asked is no day (`YYYY-MM-DD`).
    NotADay,
}

impl DayLines {
    /// The lines of `day` in the folder `dir`.
    #[must_use]
    pub(crate) fn in_folder(dir: &std::path::Path, day: &str) -> DayLines {
        if is_day(day) {
            DayLines::File(dir.join(format!("{day}.log")))
        } else {
            DayLines::NotADay
        }
    }
}

/// The lines in a file a day, `<dir>/<YYYY-MM-DD>.log`, appended to the day of the line's own time (its first ten
/// characters; a line with none goes to the last line's day, else today's). A new day's first line removes every file
/// older than `DAYS_KEPT` days. A line the folder will not take (a write fails, or the folder is at its bound,
/// [`Days::with_max`]) is dropped and reported once on standard error: the log never stops the gateway, nor fills its
/// volume.
#[derive(Debug)]
pub struct Days {
    dir: std::path::PathBuf,
    /// The folder's name in its errors.
    what: &'static str,
    /// The folder's octets at most.
    max: u64,
    state: Mutex<DaysState>,
}

/// What [`Days`] keeps between lines.
#[derive(Debug, Default)]
struct DaysState {
    /// The day of the last line.
    day: String,
    /// The folder's octets, counted from its files at the day's turn and by every line since.
    octets: u64,
    /// A failure reported; the bound reported.
    failed: bool,
    full: bool,
}

impl Days {
    /// The files of `dir` (made when missing), at most `DAYS_MAX_MIB`.
    #[must_use]
    pub fn new(dir: impl Into<std::path::PathBuf>) -> Days {
        let dir = dir.into();
        let _ = std::fs::create_dir_all(&dir);
        Days {
            dir,
            what: "the log's folder",
            max: DAYS_MAX_MIB * 1024 * 1024,
            state: Mutex::new(DaysState::default()),
        }
    }

    /// The same, the folder called `what` in its errors.
    #[must_use]
    pub(crate) fn named(mut self, what: &'static str) -> Days {
        self.what = what;
        self
    }

    /// The same, the folder at most `octets`.
    #[must_use]
    pub fn with_max(mut self, octets: u64) -> Days {
        self.max = octets;
        self
    }

    /// The folder's files' octets.
    fn octets(&self) -> u64 {
        std::fs::read_dir(&self.dir).map_or(0, |rd| {
            rd.flatten().filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum()
        })
    }

    /// The lines of `day`.
    #[must_use]
    pub(crate) fn day(&self, day: &str) -> DayLines {
        DayLines::in_folder(&self.dir, day)
    }

    /// Removes the files older than [`DAYS_KEPT`] days before `today`, and anything else the folder holds that is no
    /// day's file.
    fn prune(&self, today: &str) {
        let Some(t) = day_number(today) else { return };
        let Ok(rd) = std::fs::read_dir(&self.dir) else { return };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let keep = name
                .strip_suffix(".log")
                .and_then(day_number)
                .is_some_and(|d| t - d < DAYS_KEPT && d <= t);
            if !keep {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

/// Whether `s` is a day as the lines write it (`YYYY-MM-DD`).
#[must_use]
pub(crate) fn is_day(s: &str) -> bool {
    s.len() == 10
        && s.bytes().enumerate().all(|(i, c)| {
            if i == 4 || i == 7 {
                c == b'-'
            } else {
                c.is_ascii_digit()
            }
        })
}

/// A day's number (days since 1970-01-01), `None` for a date that is no day.
pub(crate) fn day_number(s: &str) -> Option<i64> {
    ngfxe_host::clock::day_of_text(s)
}

impl Sink for Days {
    #[allow(clippy::print_stderr)]
    fn line(&self, line: &str) {
        use std::io::Write as _;
        let mut st = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        // a line without a day goes to the last line's day, else today's: never a day of its own, whose turn would
        // remove every day's file as older
        let day = match line.get(..10).filter(|d| is_day(d)) {
            Some(d) => d.to_owned(),
            None if !st.day.is_empty() => st.day.clone(),
            None => {
                let today = ngfxe_host::clock::unix_now().unwrap_or(0) / 86_400;
                ngfxe_host::clock::date_text(i64::try_from(today).unwrap_or(0))
            }
        };
        if st.day != day {
            self.prune(&day);
            st.day.clone_from(&day);
            st.octets = self.octets();
            st.full = false;
        }
        let n = line.len() as u64 + 1;
        if st.octets.saturating_add(n) > self.max {
            if !st.full {
                st.full = true;
                eprintln!(
                    "ngfxe-gateway: {} {} holds its {} MiB: lines are dropped until a day's file goes",
                    self.what,
                    self.dir.display(),
                    self.max / (1024 * 1024)
                );
            }
            return;
        }
        let wrote = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.dir.join(format!("{day}.log")))
            .and_then(|mut f| writeln!(f, "{line}"));
        if let Err(e) = wrote {
            if !st.failed {
                st.failed = true;
                eprintln!(
                    "ngfxe-gateway: {} {} refused a line: {e}",
                    self.what,
                    self.dir.display()
                );
            }
        } else {
            st.failed = false;
            st.octets += n;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_testkit::scratch::TempDir;

    /// A file a day, seven kept, nothing else in the folder.
    #[test]
    fn the_days_files_are_kept_seven_days() {
        let scratch = TempDir::new("gw-days").expect("a scratch directory");
        let dir = scratch.path();
        let days = Days::new(dir);
        std::fs::write(dir.join("stray.txt"), b"x").unwrap();
        for d in 1..=9 {
            days.line(&format!(
                "2026-10-{d:02}T12:00:00Z env=prod client=00 method=GET host=a outcome=200 bytes=1 ms=1"
            ));
            days.line(&format!(
                "2026-10-{d:02}T13:00:00Z env=prod client=00 method=GET host=b outcome=200 bytes=1 ms=1"
            ));
        }
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(
            names,
            (3..=9).map(|d| format!("2026-10-{d:02}.log")).collect::<Vec<_>>(),
            "the 9th's and the six days before it"
        );
        let DayLines::File(today) = days.day("2026-10-09") else {
            panic!("a day's lines are its file")
        };
        assert_eq!(std::fs::read_to_string(today).unwrap().lines().count(), 2);
        assert_eq!(days.day("../etc"), DayLines::NotADay);
        assert_eq!(days.day("2026-1-009"), DayLines::NotADay);
        // a month's and a year's turns
        assert_eq!(day_number("2026-03-01").unwrap() - day_number("2026-02-28").unwrap(), 1);
        assert_eq!(day_number("2027-01-01").unwrap() - day_number("2026-12-31").unwrap(), 1);
        assert_eq!(day_number("1970-01-01"), Some(0));
        assert_eq!(day_number("2026-02-30"), None, "no such day");
    }

    /// JSON event lines go to their own day's file, and the other days are kept.
    #[test]
    fn the_logs_json_lines_go_to_their_day_and_keep_the_others() {
        let scratch = TempDir::new("gw-days-json").expect("a scratch directory");
        let dir = scratch.path();
        let days = std::sync::Arc::new(Days::new(dir));
        let log = crate::log::Log::new("prod", Box::new(std::sync::Arc::clone(&days)));
        let noon = |d: u32| (day_number(&format!("2026-10-{d:02}")).unwrap() as u64 * 86_400 + 43_200) * 1000;
        for d in 3..=9 {
            days.line(&format!(
                "2026-10-{d:02}T12:00:00Z env=prod client=00 method=GET host=a outcome=200 bytes=1 ms=1"
            ));
        }
        log.event(noon(9), "abuse", &[("client", "3f2a9c1b0d4e5f67"), ("limit", "rate")]);
        let mut fields = serde_json::Map::new();
        fields.insert(String::from("kind"), "beat".into());
        log.object(noon(9) + 1000, "diag", fields);
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(
            names,
            (3..=9).map(|d| format!("2026-10-{d:02}.log")).collect::<Vec<_>>(),
            "the seven days kept, no other file"
        );
        let today = std::fs::read_to_string(dir.join("2026-10-09.log")).unwrap();
        let lines: Vec<&str> = today.lines().collect();
        assert_eq!(lines.len(), 3, "{today}");
        assert!(lines[1].starts_with("2026-10-09T12:00:00Z {"), "{}", lines[1]);
        let event: serde_json::Value = serde_json::from_str(&lines[1][lines[1].find('{').unwrap()..]).unwrap();
        assert_eq!(
            (event["event"].as_str(), event["limit"].as_str(), event["time"].as_str()),
            (Some("abuse"), Some("rate"), Some("2026-10-09T12:00:00Z"))
        );
        assert!(lines[2].starts_with("2026-10-09T12:00:01Z {"), "{}", lines[2]);
        // a line with no day of its own: the last line's day's file, the others kept
        days.line("no day");
        assert_eq!(std::fs::read_dir(dir).unwrap().count(), 7);
        let today = std::fs::read_to_string(dir.join("2026-10-09.log")).unwrap();
        assert_eq!(today.lines().last(), Some("no day"));
    }

    /// Past its bound the folder takes no line until a day's file goes; the bound is reported once.
    #[test]
    fn the_days_folder_holds_its_bound() {
        let scratch = TempDir::new("gw-days-max").expect("a scratch directory");
        let dir = scratch.path();
        let line = |d: u32, k: u32| {
            format!("2026-10-{d:02}T12:00:{k:02}Z env=prod client=00 method=GET host=a outcome=200 bytes=1 ms=1")
        };
        let n = line(1, 0).len() as u64 + 1;
        let days = Days::new(dir).with_max(3 * n);
        for k in 0..5 {
            days.line(&line(1, k));
        }
        let read = |d: u32| std::fs::read_to_string(dir.join(format!("2026-10-{d:02}.log"))).unwrap_or_default();
        assert_eq!(read(1).lines().count(), 3, "three lines fit, two dropped");
        // eight days on, the first day's file goes, and lines are taken again
        days.line(&line(9, 0));
        assert_eq!((read(1).lines().count(), read(9).lines().count()), (0, 1));
    }
}
