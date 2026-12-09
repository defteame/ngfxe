// SPDX-License-Identifier: MPL-2.0

//! **One heavy-gate slot on this machine**: one default or long tier, one A/B, one end-to-end suite at a time, the rest
//! queued — so that several heavy runs at once do not slow each other down past their timeouts.
//!
//! **Who takes it**: `validate --tier default|long` from its first row past the fast tier's to the run's end (its fast
//! rows run before it waits, and it holds its tree to its run key when it takes the slot: a tree that changed in the
//! meantime stops it), `parity ab`, and `cargo xtask slot -- <command>` for anything else heavy (a `cargo test --test
//! web_app`, a long scenario run). `validate --tier fast` and every other command never wait.
//!
//! **What it guards**: the timed and heavy runs from each other — two A/Bs, a browser suite and a long scenario run at
//! once push each other past their time limits. The fast rows of every tier run beside them, as every fast tier does.
//!
//! **Where it is**: the machine's, not a repository's: `slot/` in the user's cache folder (`%LOCALAPPDATA%\ngfxe\slot`,
//! the XDG and macOS equivalents), never `NGFXE_CACHE`'s, which each checkout may set; `NGFXE_SLOT` names another
//! folder. In it: `slot.lock`, held under the system's exclusive file lock for the run's length (released when the
//! holder ends, however it ends); `holder.json`, who holds it (process, what it runs, where, since when), cleared before
//! it lets go; and `line/`, a ticket per waiter under its own file lock, named by the time it joined.
//!
//! **Waiting**: a second taker joins the line and says once who holds the slot, then its place whenever it changes;
//! the first in line takes the slot when it is free. **Never killing**: a holder whose process is gone has let go of
//! its lock; the next taker finds its record, says the slot is taken over, and takes it. A waiter whose process is gone
//! has let go of its ticket's lock, and the next look at the line removes its ticket.
//!
//! **Within the slot**: the holder hands `NGFXE_SLOT_HELD=<its process>` to every program it starts while it holds it
//! ([`crate::util::process::hand`], applied by [`crate::util::process::clean`]), and a taker that finds the slot held
//! by that process goes on without waiting (the default tier's own A/B).

use std::fs::{File, OpenOptions, TryLockError};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use ngfxe_host::clock;
use serde::{Deserialize, Serialize};

use crate::util::time::{span, utc};

/// The variable naming the slot's directory in place of the user's cache directory's `slot/`.
pub(crate) const DIR_VAR: &str = crate::util::env::SLOT;
/// The variable the holder hands to the programs it starts: its process; they run within its slot.
pub(crate) const HELD_VAR: &str = crate::util::env::SLOT_HELD;
/// How often a waiter looks again.
const POLL: Duration = Duration::from_secs(2);
/// A ticket in the making older than this, its lock let go, is a waiter's that ended before it joined the line.
const UNMADE: Duration = Duration::from_secs(60);

/// Who holds the slot: `holder.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Holder {
    /// Its process.
    pub(crate) pid: u32,
    /// What it runs (`validate --tier default`, `parity ab --base main`, `slot -- cargo test …`).
    pub(crate) what: String,
    /// Where: the checkout it runs in.
    pub(crate) at: String,
    /// Since when, in seconds since the Unix epoch.
    pub(crate) since: u64,
}

impl Holder {
    /// This process, running `what` in `at`, from now.
    pub(crate) fn here(what: &str, at: &Path) -> Holder {
        Holder {
            pid: std::process::id(),
            what: what.to_owned(),
            at: at.display().to_string(),
            since: now_secs(),
        }
    }

    /// `PID 1234 since 2026-10-12 19:03:05 UTC (12 min): validate --tier default in D:\…`.
    pub(crate) fn said(&self, now: u64) -> String {
        format!(
            "PID {} since {} ({}): `{}` in {}",
            self.pid,
            utc(self.since),
            span(now.saturating_sub(self.since)),
            self.what,
            self.at
        )
    }
}

/// The slot: its directory, how often a waiter looks again, and whether its holder hands [`HELD_VAR`] to what it
/// starts (the machine's slot: module docs).
#[derive(Clone, Debug)]
pub(crate) struct Slot {
    dir: PathBuf,
    poll: Duration,
    hands: bool,
}

/// What a taker has.
#[derive(Debug)]
pub(crate) enum Taken {
    /// This taker holds the slot.
    Held {
        /// The slot, until dropped.
        _hold: Hold,
    },
    /// The slot its caller holds (module docs: within the slot); nothing to let go.
    Within(Holder),
}

/// The slot, held: its lock let go when dropped, `holder.json` cleared first; the machine's slot's hand of
/// [`HELD_VAR`] withdrawn with it.
#[derive(Debug)]
pub(crate) struct Hold {
    lock: File,
    holder: PathBuf,
    _handed: Option<crate::util::process::Handed>,
}

impl Drop for Hold {
    fn drop(&mut self) {
        let _ = write_file(&self.holder, b"");
        let _ = self.lock.unlock();
    }
}

impl Slot {
    /// The machine's slot: `NGFXE_SLOT`, else the user's cache directory's `slot/`.
    pub(crate) fn machine() -> Result<Slot> {
        let dir = match std::env::var_os(DIR_VAR).filter(|v| !v.is_empty()) {
            Some(d) => PathBuf::from(d),
            None => ngfxe_host::roots::user_cache()
                .map_err(|var| anyhow::anyhow!("{var} is not set: set {DIR_VAR} to the heavy-gate slot's directory"))?
                .join("slot"),
        };
        Ok(Slot {
            hands: true,
            ..Slot::at(dir, POLL)
        })
    }

    /// The slot in `dir`, a waiter looking again every `poll`; its holder hands nothing to what it starts.
    pub(crate) fn at(dir: PathBuf, poll: Duration) -> Slot {
        Slot {
            dir,
            poll,
            hands: false,
        }
    }

    /// Its directory.
    pub(crate) fn dir(&self) -> &Path {
        &self.dir
    }

    fn lock_path(&self) -> PathBuf {
        self.dir.join("slot.lock")
    }

    fn holder_path(&self) -> PathBuf {
        self.dir.join("holder.json")
    }

    fn line_dir(&self) -> PathBuf {
        self.dir.join("line")
    }

    /// Who holds it, as its record says (none: nobody, or not yet written).
    pub(crate) fn holder(&self) -> Option<Holder> {
        let bytes = std::fs::read(self.holder_path()).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    /// The live tickets in the line, in order (the stale removed).
    pub(crate) fn waiting(&self) -> usize {
        live_tickets(&self.line_dir()).len()
    }

    /// Takes the slot for `me`, waiting in line; `within`: the process whose slot this one runs within
    /// ([`HELD_VAR`]). `say` hears the waiting, a line each.
    pub(crate) fn take(&self, me: &Holder, within: Option<u32>, say: &mut dyn FnMut(&str)) -> Result<Taken> {
        let line = self.line_dir();
        std::fs::create_dir_all(&line).with_context(|| format!("cannot make {}", line.display()))?;
        let lock = open_rw(&self.lock_path())?;
        if let Some(pid) = within {
            match lock.try_lock() {
                Ok(()) => {
                    return Ok(Taken::Held {
                        _hold: self.acquired(lock, me, None, say)?,
                    });
                }
                Err(TryLockError::WouldBlock) => {
                    if let Some(h) = self.holder().filter(|h| h.pid == pid) {
                        return Ok(Taken::Within(h));
                    }
                }
                Err(TryLockError::Error(e)) => {
                    return Err(e).with_context(|| format!("cannot lock {}", self.lock_path().display()));
                }
            }
        }
        let ticket = Ticket::join(&line, me.pid)?;
        let t0 = Instant::now();
        let (mut said_holder, mut said_place): (Option<Option<(u32, u64)>>, Option<usize>) = (None, None);
        loop {
            let ahead = ticket.ahead(&line);
            if ahead == 0 {
                match lock.try_lock() {
                    Ok(()) => {
                        let waited = said_holder.is_some().then(|| t0.elapsed());
                        let held = self.acquired(lock, me, waited, say)?;
                        drop(ticket);
                        return Ok(Taken::Held { _hold: held });
                    }
                    Err(TryLockError::WouldBlock) => {}
                    Err(TryLockError::Error(e)) => {
                        return Err(e).with_context(|| format!("cannot lock {}", self.lock_path().display()));
                    }
                }
            }
            let h = self.holder();
            let id = h.as_ref().map(|h| (h.pid, h.since));
            if said_holder != Some(id) {
                say(&match &h {
                    Some(h) => format!(
                        "the heavy-gate slot ({}) is held by {}; waiting",
                        self.dir.display(),
                        h.said(now_secs())
                    ),
                    None if ahead == 0 => format!(
                        "the heavy-gate slot ({}) is held by a process that has not said what it runs yet; waiting",
                        self.dir.display()
                    ),
                    None => format!(
                        "the heavy-gate slot ({}) has {ahead} waiting before this one; waiting",
                        self.dir.display()
                    ),
                });
                said_holder = Some(id);
            }
            if said_place != Some(ahead) {
                say(&format!(
                    "number {} in line{}",
                    ahead + 1,
                    if ahead == 0 { " (next)" } else { "" }
                ));
                said_place = Some(ahead);
            }
            std::thread::sleep(self.poll);
        }
    }

    /// The lock is this taker's: a record still there is a holder's that is gone (a holder clears it before letting
    /// go) — said, and taken over; this taker's record written.
    fn acquired(&self, lock: File, me: &Holder, waited: Option<Duration>, say: &mut dyn FnMut(&str)) -> Result<Hold> {
        if let Some(prev) = self.holder() {
            say(&format!(
                "the heavy-gate slot's last holder, {}, is gone: the slot is taken over",
                prev.said(now_secs())
            ));
        }
        let path = self.holder_path();
        // held since now, not since it joined the line
        let me = Holder {
            since: now_secs(),
            ..me.clone()
        };
        let text = serde_json::to_vec_pretty(&me).context("cannot write the slot's holder")?;
        write_file(&path, &text).with_context(|| format!("cannot write {}", path.display()))?;
        if let Some(w) = waited {
            say(&format!("taken after {} in line", span(w.as_secs())));
        }
        // what this process starts from now on runs within its slot, set once here
        let handed = self
            .hands
            .then(|| crate::util::process::hand(HELD_VAR, std::process::id().to_string()));
        Ok(Hold {
            lock,
            holder: path,
            _handed: handed,
        })
    }
}

/// A ticket in the line: a file under its own lock, named by when it joined (`t-<nanoseconds>-<pid>-<n>`); removed
/// when dropped.
#[derive(Debug)]
struct Ticket {
    file: File,
    path: PathBuf,
}

impl Ticket {
    /// Joins the line: the ticket is made under another name (`n-…`), locked, then renamed into the line, so the line
    /// never shows a ticket before its lock.
    fn join(line: &Path, pid: u32) -> Result<Ticket> {
        for n in 0..1000u32 {
            let nanos = now_nanos();
            let unmade = line.join(format!("n-{nanos:020}-{pid:010}-{n:03}"));
            let file = match OpenOptions::new().read(true).write(true).create_new(true).open(&unmade) {
                Ok(f) => f,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e).with_context(|| format!("cannot make {}", unmade.display())),
            };
            file.lock()
                .with_context(|| format!("cannot lock {}", unmade.display()))?;
            let path = line.join(format!("t-{nanos:020}-{pid:010}-{n:03}"));
            std::fs::rename(&unmade, &path).with_context(|| format!("cannot join the line at {}", path.display()))?;
            return Ok(Ticket { file, path });
        }
        bail!("no free ticket name in {}", line.display())
    }

    /// The live tickets before this one.
    fn ahead(&self, line: &Path) -> usize {
        let mine = self.path.file_name().map(|n| n.to_string_lossy().into_owned());
        live_tickets(line)
            .iter()
            .take_while(|t| Some(*t) != mine.as_ref())
            .count()
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
        let _ = self.file.unlock();
    }
}

/// The names of the line's live tickets, in order; a ticket whose lock is let go (its process gone) is removed, and so
/// is a ticket in the making older than [`UNMADE`].
fn live_tickets(line: &Path) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(line) else {
        return Vec::new();
    };
    let mut names: Vec<String> = rd
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    let now = now_nanos();
    let mut live = Vec::new();
    for name in names {
        let p = line.join(&name);
        if name.starts_with("t-") {
            if held(&p) {
                live.push(name);
            }
        } else if let Some(made) = name
            .strip_prefix("n-")
            .and_then(|r| r.split('-').next())
            .and_then(|n| n.parse::<u128>().ok())
            && now.saturating_sub(made) > UNMADE.as_nanos()
        {
            let _ = held(&p);
        }
    }
    live
}

/// Whether the file's lock is held by a live process; a file whose lock this process could take is removed (its
/// process is gone). A file that cannot be told about counts as held: what may be alive is never removed.
fn held(p: &Path) -> bool {
    let Ok(f) = OpenOptions::new().read(true).write(true).open(p) else {
        return false;
    };
    match f.try_lock() {
        Ok(()) => {
            let _ = std::fs::remove_file(p);
            let _ = f.unlock();
            false
        }
        Err(TryLockError::WouldBlock | TryLockError::Error(_)) => true,
    }
}

fn open_rw(p: &Path) -> Result<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(p)
        .with_context(|| format!("cannot open {}", p.display()))
}

/// Writes `bytes` to `p` in place (never a rename: a reader may hold it open).
fn write_file(p: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut f = OpenOptions::new().write(true).create(true).truncate(true).open(p)?;
    f.write_all(bytes)
}

/// Seconds since 1970 now (0 while the clock reads before 1970).
fn now_secs() -> u64 {
    clock::unix_now().unwrap_or(0)
}

fn now_nanos() -> u128 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos())
}

/// The process whose slot this one runs within: [`HELD_VAR`].
fn within() -> Option<u32> {
    std::env::var(HELD_VAR).ok().and_then(|v| v.trim().parse().ok())
}

/// Takes the machine's slot for `what`, run in `root`, within the slot of the process [`HELD_VAR`] names;
/// `say` hears the waiting. What takes it decides when it does (`validate`: its default and long tiers).
pub(crate) fn take_machine(root: &Path, what: &str, say: &mut dyn FnMut(&str)) -> Result<Taken> {
    Slot::machine()?.take(&Holder::here(what, root), within(), say)
}

/// Takes the machine's slot for `what`, run in `root`, saying the waiting on stdout.
pub(crate) fn take_here(root: &Path, what: &str) -> Result<Taken> {
    let t = take_machine(root, what, &mut |l| println!("xtask: slot: {l}"))?;
    if let Taken::Within(h) = &t {
        println!(
            "xtask: slot: within the heavy-gate slot its caller holds ({})",
            h.said(now_secs())
        );
    }
    Ok(t)
}

/// What a command run in the slot is checked by before the line is joined, given the checkout and the command: what
/// it would refuse at its first step it refuses now, not after the wait (`Err` the refusal).
pub(crate) type Before<'a> = &'a dyn Fn(&Path, &[String]) -> Result<()>;

/// `cargo xtask slot [-- <command> [args…]]` (its command, `crate::gate::slot`, gives `before`): with a command, runs
/// it in the slot (waiting in line, `before` asked first) and exits with its exit code; without, says who holds the
/// slot and how many wait.
pub(crate) fn serve(root: &Path, rest: &[String], before: Before<'_>) -> ExitCode {
    let r = match rest.split_first() {
        None => status().map(|()| 0),
        Some((dd, cmd)) if dd == "--" && !cmd.is_empty() => run(root, cmd, before),
        _ => Err(anyhow::anyhow!(
            "usage: cargo xtask slot [-- <command> [args...]] (with a command: runs it in the heavy-gate slot)"
        )),
    };
    match r {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            eprintln!("xtask: slot: {e:#}");
            ExitCode::from(2)
        }
    }
}

fn status() -> Result<()> {
    let slot = Slot::machine()?;
    let free = std::fs::create_dir_all(slot.dir())
        .ok()
        .and_then(|()| open_rw(&slot.lock_path()).ok())
        .is_some_and(|f| f.try_lock().is_ok());
    match (free, slot.holder()) {
        (true, _) => println!("xtask: slot: the heavy-gate slot ({}) is free", slot.dir().display()),
        (false, Some(h)) => println!(
            "xtask: slot: the heavy-gate slot ({}) is held by {}",
            slot.dir().display(),
            h.said(now_secs())
        ),
        (false, None) => println!(
            "xtask: slot: the heavy-gate slot ({}) is held by a process that has not said what it runs",
            slot.dir().display()
        ),
    }
    println!("xtask: slot: {} waiting", slot.waiting());
    Ok(())
}

fn run(root: &Path, cmd: &[String], before: Before<'_>) -> Result<u8> {
    before(root, cmd)?;
    let _slot = take_here(root, &format!("slot -- {}", cmd.join(" ")))?;
    let status = crate::util::process::clean(&cmd[0])
        .args(&cmd[1..])
        .status()
        .with_context(|| format!("cannot run `{}`", cmd[0]))?;
    Ok(crate::util::process::exit_code(status))
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::sync::{Arc, Mutex};

    use ngfxe_testkit::scratch::TempDir;

    fn quick(dir: &Path) -> Slot {
        Slot::at(dir.to_path_buf(), Duration::from_millis(20))
    }

    fn me(what: &str) -> Holder {
        Holder::here(what, Path::new("D:/w"))
    }

    /// Waits until a taker's lines include one containing `what`, for as long as a loaded host may take (60 s).
    fn until_said(said: &Mutex<Vec<String>>, what: &str) {
        let t0 = Instant::now();
        while !said.lock().unwrap().iter().any(|l| l.contains(what)) {
            assert!(
                t0.elapsed() < Duration::from_secs(60),
                "never said `{what}`: {:?}",
                said.lock().unwrap()
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Two takers behind a holder take the slot in the order they joined the line; each says the holder once and its
    /// place; the holder's record is cleared when it lets go.
    #[test]
    fn takers_wait_in_line_and_take_it_in_order() {
        let scratch = TempDir::new("slot-order").unwrap();
        let dir = scratch.path();
        let slot = quick(dir);
        let first = slot.take(&me("first"), None, &mut |_| {}).unwrap();
        assert!(matches!(first, Taken::Held { .. }));
        assert_eq!(slot.holder().map(|h| h.what), Some(String::from("first")));
        let order = Arc::new(Mutex::new(Vec::new()));
        let lines: Vec<_> = (0..2).map(|_| Arc::new(Mutex::new(Vec::<String>::new()))).collect();
        let mut joined = Vec::new();
        for (k, name) in ["second", "third"].into_iter().enumerate() {
            let (s, order) = (slot.clone(), Arc::clone(&order));
            let (mine, behind) = (Arc::clone(&lines[k]), lines.get(k + 1).map(Arc::clone));
            joined.push(std::thread::spawn(move || {
                let t = s
                    .take(&me(name), None, &mut |l| mine.lock().unwrap().push(l.to_owned()))
                    .unwrap();
                order.lock().unwrap().push(name);
                // the one behind has looked again and seen itself next before this one lets go: a fixed hold let a
                // loaded host's third go from number 2 to taken without a look between (the fast tier under load)
                if let Some(behind) = behind {
                    until_said(&behind, "number 1 in line (next)");
                }
                drop(t);
            }));
            // the second joins the line before the third
            while slot.waiting() < joined.len() {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        // each has said its place before the holder lets go: a loaded host may run a waiter's first look late, and a
        // fixed sleep let the second take and leave before the third had looked at all (the fast tier beside an A/B)
        until_said(&lines[0], "number 1 in line (next)");
        until_said(&lines[1], "number 2 in line");
        assert!(order.lock().unwrap().is_empty(), "nobody takes a held slot");
        drop(first);
        for h in joined {
            h.join().unwrap();
        }
        let said: Vec<_> = lines.iter().map(|l| l.lock().unwrap().clone()).collect();
        assert_eq!(*order.lock().unwrap(), ["second", "third"]);
        let held_by = |l: &String| l.contains("is held by PID");
        assert!(said[0].iter().filter(|l| held_by(l)).count() == 1, "{:?}", said[0]);
        assert!(said[0].iter().any(|l| l.contains("`first`")), "{:?}", said[0]);
        assert!(said[0].iter().any(|l| l == "number 1 in line (next)"), "{:?}", said[0]);
        assert!(said[1].iter().any(|l| l == "number 2 in line"), "{:?}", said[1]);
        assert!(said[1].iter().any(|l| l == "number 1 in line (next)"), "{:?}", said[1]);
        assert!(said[1].iter().any(|l| l.starts_with("taken after ")), "{:?}", said[1]);
        assert_eq!(slot.holder(), None, "the last holder cleared its record");
        assert_eq!(slot.waiting(), 0);
    }

    /// A holder whose process is gone left its record and let go of its lock: the next taker says so and takes the
    /// slot over at once. A waiter whose process is gone left a ticket nobody holds: it is removed, not waited for.
    #[test]
    fn a_stale_holder_and_a_stale_waiter_are_passed_over() {
        let scratch = TempDir::new("slot-stale").unwrap();
        let dir = scratch.path();
        let slot = quick(dir);
        std::fs::create_dir_all(dir.join("line")).unwrap();
        let gone = Holder {
            pid: 4_000_000_001,
            what: String::from("validate --tier long"),
            at: String::from("D:/elsewhere"),
            since: 1_791_830_585,
        };
        write_file(&dir.join("holder.json"), &serde_json::to_vec(&gone).unwrap()).unwrap();
        write_file(&dir.join("line").join("t-00000000000000000001-4000000002-000"), b"").unwrap();
        let mut said = Vec::new();
        let t0 = Instant::now();
        // a taker that joined long ago: its record says since it took the slot
        let next = Holder { since: 1, ..me("next") };
        let t = slot.take(&next, None, &mut |l| said.push(l.to_owned())).unwrap();
        assert!(t0.elapsed() < Duration::from_secs(5));
        assert!(
            slot.holder().is_some_and(|h| h.since + 60 > now_secs()),
            "held since now"
        );
        assert!(matches!(t, Taken::Held { .. }));
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(said[0].contains("last holder, PID 4000000001"), "{said:?}");
        assert!(said[0].contains("`validate --tier long`") && said[0].ends_with("is gone: the slot is taken over"));
        assert_eq!(slot.holder().map(|h| h.what), Some(String::from("next")));
        assert_eq!(
            std::fs::read_dir(dir.join("line")).unwrap().count(),
            0,
            "the stale ticket removed"
        );
        drop(t);
    }

    /// A program the holder started runs within its slot; one that names another process waits like any taker.
    #[test]
    fn the_holder_s_own_programs_run_within_its_slot() {
        let scratch = TempDir::new("slot-within").unwrap();
        let dir = scratch.path();
        let slot = quick(dir);
        let held = slot.take(&me("validate --tier default"), None, &mut |_| {}).unwrap();
        assert!(
            !crate::util::process::cargo().get_envs().any(|(k, _)| k == HELD_VAR),
            "a slot that is not the machine's hands nothing to what its holder starts"
        );
        let pid = std::process::id();
        match slot
            .take(&me("parity ab --base main"), Some(pid), &mut |l| panic!("waited: {l}"))
            .unwrap()
        {
            Taken::Within(h) => assert_eq!(h.what, "validate --tier default"),
            Taken::Held { .. } => panic!("took a held slot"),
        }
        let (s2, said) = (slot.clone(), Arc::new(Mutex::new(Vec::<String>::new())));
        let said2 = Arc::clone(&said);
        let h = std::thread::spawn(move || {
            let t = s2
                .take(&me("slot -- cargo test"), Some(pid + 1), &mut |l| {
                    said2.lock().unwrap().push(l.to_owned())
                })
                .unwrap();
            assert!(matches!(t, Taken::Held { .. }));
        });
        // the holder lets go only once the other process has said it waits: its ticket alone was not enough, a
        // loaded host letting the holder go before the waiter first looked (the fast tier under load)
        until_said(&said, "waiting");
        drop(held);
        h.join().unwrap();
        let said = said.lock().unwrap();
        assert!(said.iter().any(|l| l.contains("waiting")), "{said:?}");
    }

    /// A command its check refuses is refused before it waits, with the check's words, and never run (were the line
    /// joined first, this test would wait in it).
    #[test]
    fn a_command_its_check_refuses_never_joins_the_line() {
        let cmd: Vec<String> = ["no-such-program-ngfxe", "--run"]
            .into_iter()
            .map(String::from)
            .collect();
        let asked = std::cell::Cell::new(false);
        let e = run(&crate::util::tree::repo_root(), &cmd, &|_, c| {
            asked.set(true);
            assert_eq!(c, cmd.as_slice(), "the check is given the command");
            bail!("refused before the line")
        })
        .unwrap_err()
        .to_string();
        assert!(asked.get());
        assert_eq!(e, "refused before the line");
    }
}
