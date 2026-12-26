// SPDX-License-Identifier: MPL-2.0

//! What the host-link trials share: the tested builds, the emulator run as a child process or in this one ([`air`]),
//! and the work directories.
//!
//! The emulator is `ngfxe run --no-landmarks …`, a child process whose stdout and stderr go to one log file the trial
//! polls. By default it is this test binary run as `ngfxe`, held so that it ends with the trial's process
//! (`crate::cli_runs`). A build without a die is skipped loudly.
//!
//! Knobs:
//! - `NGFXE_LINK_EXE`: another `ngfxe` binary to run (a release build, say); unset, this test binary.
//! - `NGFXE_LINK_BUILDS`: a comma list that narrows the builds; unset, every tested build.
//! - `NGFXE_LINK_KEEP=DIR`: keeps each run's files there, outside any git tree; unset, they are removed.

pub mod air;
pub mod phone_time;

use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::time::{Duration, Instant};

use ngfxe_desc::SwVersion;
use ngfxe_testkit::scratch::TempDir;

use crate::cli_runs::{CLI_VAR, HELD};

use phone_time::PhoneTime;

/// The file a run's stdout and stderr go to, in its work directory.
pub const LOG: &str = "ngfxe.txt";
/// The builds whose phone has no serial port on its cable: the 8310, which speaks FBUS alone there and leaves the
/// request for one without even an acknowledgement \[C:run\].
pub const FBUS_ALONE: &[&str] = &["nhm7-v0620"];
/// The builds whose router acknowledges the request for a serial port that nothing serves, so their cable stays FBUS:
/// the 2300 08.11, the 1600 07.02 and the 1100 08.11. Their images hold no modem command (none of `CGMM`, `+CSQ` or
/// `NOKIAFBUS` among their strings), and after the acknowledgement they never route the ring buffer to the cable, where
/// the 6610i does 0.1 s after its own; the 1600 answers FBUS again after it \[C:run\].
pub const NO_SERIAL_PORT: &[&str] = &["rm4-v0811", "rh64-v0702", "rh18-v0811"];

/// A target build as the trials need it.
#[derive(Clone, Debug)]
pub struct Build {
    /// `rh20-0408` …
    pub name: String,
    /// Its type designator (`RH-20`).
    pub product: String,
    /// The version its MCU image carries (the catalogue's).
    pub mcu: SwVersion,
    /// Which menus a script walks (`rh20`, `rm37`).
    pub menus: String,
}

/// A version as the phone prints it in an identify, the major number without a leading zero: `4.08`, `6.34`, `3.10`;
/// a dotted version as its `sw.txt` spells it (`4.0421.4`).
#[must_use]
pub fn shown(v: SwVersion) -> String {
    match v {
        SwVersion::MajorMinor { major, minor } => format!("{major}.{minor:02}"),
        SwVersion::Dotted { .. } | SwVersion::ShortDotted { .. } => v.id_fragment().to_string(),
    }
}

/// The first `MAJOR.MINOR` in `s` that `SwVersion::parse_major_minor` reads, as in the phone's answers (`a4.08`,
/// `V 6.34`, `3.10 C`). A span that does not read (a number of more than four digits) is skipped.
pub fn version_of(s: &str) -> Option<SwVersion> {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_digit() {
            let start = i;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
            if i + 1 < b.len() && b[i] == b'.' && b[i + 1].is_ascii_digit() {
                let mut j = i + 1;
                while j < b.len() && b[j].is_ascii_digit() {
                    j += 1;
                }
                if let Some(v) = SwVersion::parse_major_minor(&s[start..j]) {
                    return Some(v);
                }
                i = j;
            }
        } else {
            i += 1;
        }
    }
    None
}

/// Every tested build with a die of its own (its package pinned), in the catalogue's order, narrowed by
/// `NGFXE_LINK_BUILDS`.
///
/// # Panics
///
/// A tested build whose MCU image carries no version.
pub fn builds() -> Vec<Build> {
    crate::builds()
        .trialled()
        .named_by("NGFXE_LINK_BUILDS")
        .into_iter()
        .filter(|b| b.build.pins.is_some())
        .map(|b| Build {
            name: String::from(b.id),
            product: String::from(b.product.designator),
            mcu: b
                .build
                .mcu_version()
                .unwrap_or_else(|| panic!("{}: its MCU image carries no version", b.id)),
            menus: String::from(b.menus),
        })
        .collect()
}

/// The emulator the trials drive: `NGFXE_LINK_EXE`, or this binary as `ngfxe`.
#[derive(Clone, Debug)]
pub enum Exe {
    /// This test binary as `ngfxe`, a held child.
    SelfAsNgfxe(PathBuf),
    /// Another `ngfxe` binary.
    Path(PathBuf),
}

impl Exe {
    /// `NGFXE_LINK_EXE`, or this binary.
    pub fn choose() -> Result<Exe, String> {
        match ngfxe_host::roots::process_env("NGFXE_LINK_EXE").map(PathBuf::from) {
            Some(p) if p.is_file() => Ok(Exe::Path(p)),
            Some(p) => Err(format!("NGFXE_LINK_EXE={} is not a file", p.display())),
            None => std::env::current_exe()
                .map(Exe::SelfAsNgfxe)
                .map_err(|e| format!("this test binary's path: {e}")),
        }
    }

    /// Its name in a trial's name and report.
    pub fn label(&self) -> String {
        match self {
            Exe::SelfAsNgfxe(_) => String::from("ngfxe"),
            Exe::Path(p) => p
                .file_stem()
                .map_or_else(|| p.display().to_string(), |s| s.to_string_lossy().into_owned()),
        }
    }

    /// `ngfxe run --no-landmarks`: the start of every run's command line.
    fn command(&self) -> Command {
        let mut c = match self {
            Exe::SelfAsNgfxe(p) => {
                let mut c = Command::new(p);
                c.env(CLI_VAR, HELD);
                c
            }
            Exe::Path(p) => Command::new(p),
        };
        c.args(["run", "--no-landmarks"]);
        c
    }
}

/// The emulator running as a child process, its stdout and stderr in `log`; killed when dropped.
#[derive(Debug)]
pub struct Emulator {
    child: Child,
    /// The log file.
    pub log: PathBuf,
    /// The pipe a held child watches; never written.
    _lifeline: Option<ChildStdin>,
}

impl Emulator {
    /// Starts `exe` as `ngfxe run --no-landmarks ARGS…` in `work`, its output to [`LOG`] there.
    pub fn start(exe: &Exe, work: &Path, args: &[String]) -> Result<Emulator, String> {
        let log = work.join(LOG);
        let f = File::create(&log).map_err(|e| format!("{}: {e}", log.display()))?;
        let g = f.try_clone().map_err(|e| e.to_string())?;
        let stdin = match exe {
            Exe::SelfAsNgfxe(_) => Stdio::piped(),
            Exe::Path(_) => Stdio::null(),
        };
        let mut child = exe
            .command()
            .args(args)
            .current_dir(work)
            .stdin(stdin)
            .stdout(f)
            .stderr(g)
            .spawn()
            .map_err(|e| format!("cannot start {}: {e}", exe.label()))?;
        let lifeline = child.stdin.take();
        Ok(Emulator {
            child,
            log,
            _lifeline: lifeline,
        })
    }

    /// What it has printed so far.
    pub fn text(&self) -> String {
        std::fs::read(&self.log)
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default()
    }

    /// Still running.
    pub fn running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// Polls its output every `poll` for up to `secs` while it runs, until `f` finds something.
    pub fn wait_for<T>(&mut self, secs: f64, poll: Duration, f: impl Fn(&str) -> Option<T>) -> Option<T> {
        let t0 = Instant::now();
        loop {
            if let Some(x) = f(&self.text()) {
                return Some(x);
            }
            if t0.elapsed().as_secs_f64() >= secs || !self.running() {
                return f(&self.text());
            }
            std::thread::sleep(poll);
        }
    }

    /// [`Emulator::wait_for`] by the phone's own time: until `f` finds something, for up to `d` of `time`, or until the
    /// phone's time has stood still for its limit.
    pub fn wait_in<T>(&mut self, time: &PhoneTime, d: Duration, f: impl Fn(&str) -> Option<T>) -> Option<T> {
        let to = time.now() + d;
        loop {
            if let Some(x) = f(&self.text()) {
                return Some(x);
            }
            if time.now() >= to || time.in_time().is_err() || !self.running() {
                return f(&self.text());
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    }

    /// Waits up to `secs` for it to exit by itself; whether it did.
    pub fn wait_exit(&mut self, secs: f64) -> bool {
        let t0 = Instant::now();
        while self.running() {
            if t0.elapsed().as_secs_f64() >= secs {
                return false;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        true
    }

    /// Kills it (if it still runs) and reaps it.
    pub fn kill(&mut self) {
        if self.running() {
            let _ = self.child.kill();
        }
        let _ = self.child.wait();
    }
}

impl Drop for Emulator {
    fn drop(&mut self) {
        self.kill();
    }
}

/// The address on a `<what>  listening on ADDR` line (`fbus-tcp`, `ir-tcp`).
pub fn listening(text: &str, what: &str) -> Option<String> {
    text.lines().find_map(|l| {
        let rest = l.strip_prefix(what)?.trim_start();
        let rest = rest.strip_prefix("listening on ")?;
        rest.split_whitespace().next().map(String::from)
    })
}

/// A run's directory: `NGFXE_LINK_KEEP/<exe>/<rel>`, emptied and kept, else a temporary one removed on drop.
///
/// # Errors
/// `NGFXE_LINK_KEEP` lies in a git tree, or the directory cannot be made.
pub fn work_dir(exe: &Exe, rel: &str) -> Result<TempDir, String> {
    TempDir::in_or_fresh(
        "NGFXE_LINK_KEEP",
        &format!("{}/{rel}", exe.label()),
        &format!("hostlink-{}", rel.replace('/', "-")),
    )
}

/// Python's `repr` of a string, for the reports.
pub fn repr(s: &str) -> String {
    if s.contains('\'') && !s.contains('"') {
        format!("\"{s}\"")
    } else {
        format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"))
    }
}
