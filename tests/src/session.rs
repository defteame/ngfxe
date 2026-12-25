// SPDX-License-Identifier: MPL-2.0

//! Support for trials that drive a session in process.
//!
//! A [`Frontend`] holds the session as an app does; [`Driven`] runs it in plain slices, [`Linked`] beside its host
//! links and the virtual PC.

use std::ops::{Deref, DerefMut};
use std::path::Path;
use std::time::Duration;

use ngfxe_emu_proto::api::{Command, Event, ReplayRecord};
use ngfxe_emu_proto::common::{HostPath, KeyId, LinkId};
use ngfxe_emu_proto::options::{ImageSource, SessionOptions};
use ngfxe_emu_proto::payload::SnapshotCause;
use ngfxe_emu_proto::{decode_replay, encode_replay_header, encode_replay_record};
use ngfxe_emu_session::open::media;
use ngfxe_emu_session::replay::player;
use ngfxe_emu_session::{GuestDuration, RunStop, Session, SessionInputs};
use ngfxe_emu_state::d4sn;
use ngfxe_emu_state::diff::{self, DiffOptions};
use ngfxe_hostlink::frontend::guest_of;
use ngfxe_hostlink::links::pump_steps;
use ngfxe_hostlink::virtual_pc::{Job, JobError, JobId, Outcome, Update, link_of};
use ngfxe_hostlink::{FarEnd, Links, TcpEndpoint};
use ngfxe_testkit::trial::{Failed, say};

/// A console buffer the trial reads while a program runs, shared by clones.
pub use ngfxe_testkit::console::Buf;

/// A [`Linked`] session's host links, each opened when a virtual PC job needs it; the virtual PC is their far end.
pub type HostLinks = Links<FarEnd<TcpEndpoint>>;

/// A session on the die at `die` (`--flash DIE`), as an app opens one; `configure` sets the rest.
///
/// # Errors
///
/// The die cannot be read, or the session does not open (its lines).
pub fn open(die: &Path, configure: impl FnOnce(&mut SessionOptions, &mut SessionInputs)) -> Result<Session, Failed> {
    opened(die, configure).map_err(crate::fail)
}

/// [`open`], failing with a message.
fn opened(die: &Path, configure: impl FnOnce(&mut SessionOptions, &mut SessionInputs)) -> Result<Session, String> {
    let mut o = SessionOptions::default();
    o.media.image = Some(ImageSource::Flash(HostPath(die.display().to_string())));
    let image = std::fs::read(die).map_err(|e| format!("the die {}: {e}", die.display()))?;
    let mut inputs = SessionInputs {
        image: Some(Ok(image)),
        ..SessionInputs::default()
    };
    configure(&mut o, &mut inputs);
    lay_beside(&o, &mut inputs);
    Session::open(o, inputs).map_err(|e| format!("the session does not open: {:?}", e.lines))
}

/// Holds that the phone of `s` has not switched itself off nor reset itself: the session goes on after either, so a trial
/// that asks for neither asks this beside its run's stop.
///
/// # Errors
///
/// It has, and how often.
pub fn steady(s: &Session) -> Result<(), Failed> {
    let st = s.assembled().machine.stats();
    if (st.power_offs, st.resets) == (0, 0) {
        return Ok(());
    }
    Err(crate::fail(format!(
        "step {}: the phone has reset itself {} time(s) and switched itself off {} time(s)",
        s.steps(),
        st.resets,
        st.power_offs
    )))
}

/// Gives `inputs` the media that lie beside the image `o` names (the 6230's NAND), read from their files, where the trial
/// gave none. The SIM card is the trial's own to give.
pub fn lay_beside(o: &SessionOptions, inputs: &mut SessionInputs) {
    for (slot, path) in media::media_beside(o, inputs) {
        if slot.0 != media::SIM && !inputs.media.iter().any(|(s, _)| *s == slot) && Path::new(&path).is_file() {
            let bytes = ngfxe_hostlink::frontend::inputs::file_beside(&path, None);
            inputs.media.push((slot, bytes));
        }
    }
}

/// A session as a frontend holds it, with its replay log and the snapshots `Command::SaveSnapshot` gave. A driver runs
/// it ([`Driven`], [`Linked`] or the trial's own).
pub struct Frontend {
    /// The trial, named in its failures.
    pub test: String,
    /// The session.
    pub s: Session,
    /// The replay log's bytes so far.
    pub log: Vec<u8>,
    /// The log's records so far.
    pub records: Vec<ReplayRecord>,
    /// Each save's step and snapshot, in order.
    pub saves: Vec<(u64, Vec<u8>)>,
}

impl Frontend {
    /// Wraps `s`, a session the trial opened its own way; the opening's events come with the first drain.
    ///
    /// # Panics
    ///
    /// When the header does not encode.
    #[must_use]
    pub fn new(test: &str, s: Session) -> Frontend {
        let log = encode_replay_header(&s.replay_header()).expect("the header encodes");
        Frontend {
            test: String::from(test),
            s,
            log,
            records: Vec::new(),
            saves: Vec::new(),
        }
    }

    /// [`open`] with `run.interactive`; the opening's events are left for the first drain.
    ///
    /// # Panics
    ///
    /// When the die cannot be read or the session does not open.
    #[must_use]
    pub fn open(test: &str, die: &Path, configure: impl FnOnce(&mut SessionOptions, &mut SessionInputs)) -> Frontend {
        let s = opened(die, |o, i| {
            o.run.interactive = true;
            configure(o, i);
        })
        .unwrap_or_else(|why| panic!("{test}: {why}"));
        Frontend::new(test, s)
    }

    /// Takes the session's events in order: each record onto the log, each save kept, and every event handed to
    /// `also`.
    ///
    /// # Panics
    ///
    /// When a record does not encode.
    pub fn drain_with(&mut self, mut also: impl FnMut(&Event)) {
        let mut ev = Vec::new();
        self.s.drain_events(&mut ev);
        for e in ev {
            match &e {
                Event::Replay(r) => {
                    self.log
                        .extend_from_slice(&encode_replay_record(r).expect("a record encodes"));
                    self.records.push(r.clone());
                }
                Event::Snapshot(t) if t.cause == SnapshotCause::Command => self.saves.push((t.step, t.bytes.clone())),
                _ => {}
            }
            also(&e);
        }
    }

    /// [`Frontend::drain_with`] with nothing for the trial.
    pub fn drain(&mut self) {
        self.drain_with(|_| {});
    }

    /// The phone's memory as the files' reader takes it: its NOR, and after it the NAND where it has one.
    ///
    /// # Panics
    ///
    /// When a medium does not read whole.
    #[must_use]
    pub fn flash(&self) -> Vec<u8> {
        let media = self.s.media();
        media
            .iter()
            .flat_map(|(_, m)| m.whole().expect("read whole").into_owned())
            .collect()
    }

    /// The main display's picture, hashed.
    #[must_use]
    pub fn screen(&self) -> [u8; 32] {
        self.s.frames().first().map_or([0; 32], |f| ngfxe_digest::sha256(f.rgb))
    }

    /// The board's key called `name` (`ngfxe_emu_script::keys`' names).
    ///
    /// # Panics
    ///
    /// When the board has no keypad, or its keypad no such key.
    #[must_use]
    pub fn key(&self, name: &str) -> KeyId {
        let pad = self.s.keypad().expect("the board's keypad");
        ngfxe_emu_script::keys::id_of(pad, name).unwrap_or_else(|| panic!("{}: the keypad has no {name}", self.test))
    }
}

/// A [`Frontend`] run in plain slices of at most 4 M steps, its events taken after each, for a session with no host
/// link or live source.
pub struct Driven {
    f: Frontend,
}

impl Driven {
    /// [`Frontend::open`], the opening's events taken.
    #[must_use]
    pub fn open(test: &str, die: &Path, configure: impl FnOnce(&mut SessionOptions, &mut SessionInputs)) -> Driven {
        let mut f = Frontend::open(test, die, configure);
        f.drain();
        Driven { f }
    }

    /// Gives the session `c`, and takes its events.
    pub fn command(&mut self, c: Command) {
        self.f.s.command(c);
        self.f.drain();
    }

    /// Runs to the step count `to`.
    ///
    /// # Panics
    ///
    /// When the session stops for anything but its budget or the phone's power.
    pub fn run_to(&mut self, to: u64) {
        while self.f.s.steps() < to {
            let n = (to - self.f.s.steps()).min(1 << 22);
            let stop = self.f.s.run(GuestDuration::Steps(n));
            self.f.drain();
            match stop {
                RunStop::Budget | RunStop::Off => {}
                other => panic!(
                    "{}: the session stopped at step {}: {other:?}",
                    self.f.test,
                    self.f.s.steps()
                ),
            }
        }
    }

    /// Presses `name`: down, `hold` steps, up.
    pub fn press(&mut self, name: &str, hold: u64) {
        let key = self.f.key(name);
        self.command(Command::Key { key, down: true });
        let to = self.f.s.steps() + hold;
        self.run_to(to);
        self.command(Command::Key { key, down: false });
    }

    /// What the session leaves, ended (`Session::finish`).
    #[must_use]
    pub fn finish(self) -> ngfxe_emu_session::Finish {
        self.f.s.finish()
    }
}

impl Deref for Driven {
    type Target = Frontend;

    fn deref(&self) -> &Frontend {
        &self.f
    }
}

impl DerefMut for Driven {
    fn deref_mut(&mut self) -> &mut Frontend {
        &mut self.f
    }
}

/// What runs after each of a [`Linked`] session's slices, beside its host links (the install flow takes the virtual
/// PC's updates and queues its next jobs); `()` for nothing.
pub trait Pump {
    /// Runs after a slice's events and the far ends' bytes, with the slice's virtual PC updates (`ups`). The events it
    /// causes are taken after it.
    fn after(&mut self, s: &mut Session, links: &mut HostLinks, ups: &[(LinkId, Update)]);

    /// Whether it has work for the virtual PC beyond a cable's; the slices are then link pump slices.
    fn busy(&self, links: &HostLinks) -> bool {
        let _ = links;
        false
    }
}

impl Pump for () {
    fn after(&mut self, _: &mut Session, _: &mut HostLinks, _: &[(LinkId, Update)]) {}
}

/// A [`Frontend`] with a frontend's host links and the virtual PC in process as one more far end, each link opened on
/// demand (`docs/architecture/apps.md#content-install`). Each slice follows the product's order
/// (`ngfxe_hostlink::links`): `Links::before_events`, the slice's events, `Links::after_events`, its events, then the
/// virtual PC's updates and the [`Pump`].
pub struct Linked<P: Pump = ()> {
    f: Frontend,
    /// The host links.
    pub links: HostLinks,
    /// Steps a link pump's slice takes (1 ms of guest time: `ngfxe_hostlink::links::PUMP`).
    pub link_step: u64,
    /// The virtual PC's updates so far, each with its link.
    pub ups: Vec<(LinkId, Update)>,
    /// The links' lines.
    pub lines: Vec<String>,
    /// The pump.
    pub pump: P,
}

impl Linked {
    /// [`Linked::open_with`] with no pump.
    #[must_use]
    pub fn open(test: &str, die: &Path, configure: impl FnOnce(&mut SessionOptions, &mut SessionInputs)) -> Linked {
        Linked::open_with(test, die, configure, |_| ())
    }
}

impl<P: Pump> Linked<P> {
    /// [`Frontend::open`] with no host link open and the pump made from the session; the opening's events taken.
    #[must_use]
    pub fn open_with(
        test: &str,
        die: &Path,
        configure: impl FnOnce(&mut SessionOptions, &mut SessionInputs),
        pump: impl FnOnce(&Session) -> P,
    ) -> Linked<P> {
        let f = Frontend::open(test, die, configure);
        let hz = f.s.machine_hz();
        let pump = pump(&f.s);
        let mut d = Linked {
            links: Links::with([None, None], false, true, hz),
            link_step: pump_steps(hz),
            ups: Vec::new(),
            lines: Vec::new(),
            pump,
            f,
        };
        d.drain();
        d
    }

    /// Takes the session's events ([`Frontend::drain_with`]) and hands the links theirs (link bytes, a restore).
    pub fn drain(&mut self) {
        let (links, lines) = (&mut self.links, &mut self.lines);
        self.f.drain_with(|e| {
            if matches!(e, Event::LinkBytes { .. } | Event::Restored { .. }) {
                let _ = links.event(e, lines);
            }
        });
    }

    /// Gives the session `c`, and takes its events.
    pub fn command(&mut self, c: Command) {
        self.f.s.command(c);
        self.drain();
    }

    /// One slice of at most `n` steps and what a frontend does after it ([`Linked`]).
    ///
    /// # Panics
    ///
    /// When the session stops for anything but its budget or the phone's power.
    pub fn slice(&mut self, n: u64) {
        let stop = self.f.s.run(GuestDuration::Steps(n));
        self.links.before_events(&self.f.s, &mut self.lines);
        self.drain();
        self.links.after_events(&mut self.f.s, 0, &mut self.lines);
        self.drain();
        let new = self.ups.len();
        self.links.updates(&mut self.ups);
        self.pump.after(&mut self.f.s, &mut self.links, &self.ups[new..]);
        self.drain();
        match stop {
            RunStop::Budget | RunStop::Off => {}
            other => panic!(
                "{}: the session stopped at step {}: {other:?}",
                self.f.test,
                self.f.s.steps()
            ),
        }
    }

    /// Runs to step `to`: link pump slices while the virtual PC has a cable or the pump has work ([`Pump::busy`]),
    /// 4 M-step slices otherwise.
    pub fn run_to(&mut self, to: u64) {
        while self.f.s.steps() < to {
            let budget = if self.links.pc_active() || self.pump.busy(&self.links) {
                self.link_step
            } else {
                1 << 22
            };
            self.slice((to - self.f.s.steps()).min(budget));
        }
    }

    /// Presses `name` as a person does: held 3 M steps (the scenarios' default), then 1.5 s for the phone.
    pub fn press(&mut self, name: &str) {
        let key = self.f.key(name);
        self.command(Command::Key { key, down: true });
        let to = self.f.s.steps() + 3_000_000;
        self.run_to(to);
        self.command(Command::Key { key, down: false });
        let to = self.f.s.steps() + self.link_step * 1_500;
        self.run_to(to);
    }

    /// What the session leaves, ended (`Session::finish`).
    #[must_use]
    pub fn finish(self) -> ngfxe_emu_session::Finish {
        self.f.s.finish()
    }

    /// Queues `job` on the virtual PC (opening its link if needed) and runs link pump slices until it ends, within
    /// `limit` of guest time: its number and outcome.
    ///
    /// # Panics
    ///
    /// When no link can take the job, or it does not end in time.
    pub fn job(&mut self, job: Job, limit: Duration) -> (JobId, Result<Outcome, JobError>) {
        let what = job.what();
        let link = link_of(job.transport());
        let (id, open) = self
            .links
            .job(job, guest_of(&self.f.s))
            .unwrap_or_else(|j| panic!("{}: no link for {}", self.f.test, j.what()));
        if let Some(c) = open {
            self.command(c);
        }
        let end = guest_of(&self.f.s) + limit;
        loop {
            let done = self.ups.iter().find_map(|(l, u)| match u {
                Update::Finished { id: i, result } if *l == link && *i == id => Some(result.clone()),
                _ => None,
            });
            if let Some(r) = done {
                return (id, r);
            }
            assert!(
                guest_of(&self.f.s) < end,
                "{}: the job ({what}) did not end in {limit:?} of guest time: {:?}",
                self.f.test,
                self.ups
            );
            self.slice(self.link_step);
        }
    }
}

impl<P: Pump> Deref for Linked<P> {
    type Target = Frontend;

    fn deref(&self) -> &Frontend {
        &self.f
    }
}

impl<P: Pump> DerefMut for Linked<P> {
    fn deref_mut(&mut self) -> &mut Frontend {
        &mut self.f
    }
}

/// A driven session's end, for its replay.
pub struct Logged {
    /// The session's records.
    pub records: Vec<ReplayRecord>,
    /// Its last step.
    pub end_at: u64,
    /// Its machine there, saved.
    pub end: Vec<u8>,
}

/// Replays `dir/session.ngrl` on `die` in process (`ngfxe run --replay`) to the session's last step, and holds the
/// machine there (every D4SN section) and the replay's log to the session's. Writes `dir/replay.snap` and
/// `dir/replay.ngrl`.
///
/// # Panics
///
/// When the replay fails, or its machine or its log is not the session's.
pub fn replay_and_hold(test: &str, die: &Path, dir: &Path, l: &Logged) {
    let log_path = dir.join("session.ngrl");
    let out = dir.join("replay.snap");
    let relog = dir.join("replay.ngrl");
    let (code, so, se) = in_process(&[
        "run",
        "--flash",
        &die.display().to_string(),
        "--replay",
        &log_path.display().to_string(),
        "--steps",
        &l.end_at.to_string(),
        "--snapshot-out",
        &out.display().to_string(),
        "--log",
        &relog.display().to_string(),
        "--quiet",
    ]);
    assert_eq!(code, 0, "{test}: ngfxe run --replay exited {code}:\n{so}\n{se}");
    let got = std::fs::read(&out).expect("the replay's end snapshot");
    assert!(
        got == l.end,
        "{test}: the replay's machine at step {} is not the session's:\n  {}",
        l.end_at,
        sections_differing(&l.end, &got)
    );
    let (_, relogged) = decode_replay(&std::fs::read(&relog).expect("the replay's log")).expect("a log");
    assert_eq!(relogged, l.records, "{test}: the replay's log is not the session's");
    say(&format!(
        "{test}: replayed {} records to step {}: the machine there the session's, every section; its log the \
         session's",
        l.records.len(),
        l.end_at
    ));
}

/// Plays `log` on a phone of its own opened as `configure` sets it, each record at the top of its own step. An
/// interactive run sleeps on past the end of a slice, and how far depends on the speed switches: with others than the
/// logged session's it may stand past a record's step already. So this session is no interactive one, and its runs end
/// where they are asked to; [`same_machine`] compares what it saves with the logged one's.
///
/// # Errors
///
/// The log does not read, is not this phone's, or has a record that cannot be given again.
pub fn replay_exactly(
    test: &str,
    die: &Path,
    log: &[u8],
    configure: impl FnOnce(&mut SessionOptions, &mut SessionInputs),
) -> Result<Driven, Failed> {
    let (header, records) = decode_replay(log).map_err(|e| crate::fail(format!("the log: {e:?}")))?;
    let mut d = Driven::open(test, die, |o, i| {
        configure(o, i);
        o.run.interactive = false;
        // a machine that takes snapshots, as an interactive session's is
        o.snapshots.out = Some(HostPath(String::from("replay.snap")));
    });
    if let Some(why) = player::header_difference(&header, &d.s.replay_header()) {
        return Err(crate::fail(why));
    }
    for r in &records {
        let out_of_order = || crate::fail(format!("the record at step {} cannot be given again", r.step));
        let at = player::issue_step(r, d.s.steps()).ok_or_else(out_of_order)?;
        d.run_to(at);
        d.command(player::command(r).ok_or_else(out_of_order)?);
    }
    Ok(d)
}

/// Whether two snapshots, `a` of an interactive session and `b` of one that is none, are of the same machine: every
/// section, but for the interactive frame's countdown (`win_left`, bytes 16 to 24 of `runner`), which interactive
/// sessions alone count.
///
/// # Errors
///
/// The sections that differ, or why a snapshot does not parse.
pub fn same_machine(a: &[u8], b: &[u8]) -> Result<(), String> {
    let (x, y) = (
        d4sn::File::parse(a, "the interactive session's").map_err(|e| e.why)?,
        d4sn::File::parse(b, "the other's").map_err(|e| e.why)?,
    );
    let names = |f: &d4sn::File<'_>| f.sections.iter().map(|s| s.name.clone()).collect::<Vec<_>>();
    if names(&x) != names(&y) {
        return Err(format!("other sections: {:?} and {:?}", names(&x), names(&y)));
    }
    let differing: Vec<&str> = x
        .sections
        .iter()
        .zip(&y.sections)
        .filter(|&(sx, sy)| {
            let (px, py) = (x.payload(sx), y.payload(sy));
            if sx.name == "runner" && px.len() == py.len() && px.len() >= 24 {
                px[..16] != py[..16] || px[24..] != py[24..]
            } else {
                px != py
            }
        })
        .map(|(sx, _)| sx.name.as_str())
        .collect();
    if differing.is_empty() {
        return Ok(());
    }
    Err(format!(
        "{} differ(s); where (A the interactive session's):\n  {}",
        differing.join(", "),
        sections_differing(a, b)
    ))
}

/// `ngfxe ARGS…` in this process: its exit code, stdout and stderr. A trial whose claims are about processes runs a new
/// one (`crate::cli_runs::ngfxe`).
#[must_use]
pub fn in_process<S: AsRef<std::ffi::OsStr>>(args: &[S]) -> (u8, String, String) {
    let (so, se) = (Buf::default(), Buf::default());
    let code = program(argv(args), &so, &se);
    (code, so.text(), se.text())
}

/// `ngfxe ARGS…` in a thread of this process, read while it runs (a phone on a link): the thread, which returns the
/// exit code, and its stdout and stderr [`Buf`]s.
#[must_use]
pub fn in_thread<S: AsRef<std::ffi::OsStr>>(args: &[S]) -> (std::thread::JoinHandle<u8>, Buf, Buf) {
    let argv = argv(args);
    let (so, se) = (Buf::default(), Buf::default());
    let (o, e) = (so.clone(), se.clone());
    (std::thread::spawn(move || program(argv, &o, &e)), so, se)
}

/// A checkpoint's screen hash in `ngfxe run`'s output `out`, from its `SCN ok` line (`SCN ok     NAME … hash=H …`).
#[must_use]
pub fn checkpoint_hash<'a>(out: &'a str, name: &str) -> Option<&'a str> {
    let head = format!("SCN ok     {name} ");
    out.lines()
        .find(|l| l.starts_with(&head))
        .and_then(|l| l.split(" hash=").nth(1))
        .and_then(|h| h.split_whitespace().next())
}

/// The step a scenario passed at in `ngfxe run`'s output `out`, from its `SCN result PASS step=N …` line; `None` when
/// it did not pass.
#[must_use]
pub fn passed_at(out: &str) -> Option<u64> {
    out.lines()
        .find_map(|l| l.strip_prefix("SCN result PASS step="))
        .and_then(|r| r.split_whitespace().next())
        .and_then(|n| n.parse().ok())
}

/// `ngfxe` and `args`: the program's command line.
fn argv<S: AsRef<std::ffi::OsStr>>(args: &[S]) -> Vec<std::ffi::OsString> {
    std::iter::once(std::ffi::OsString::from("ngfxe"))
        .chain(args.iter().map(|a| a.as_ref().to_owned()))
        .collect()
}

/// Runs the CLI on `argv` with the streams `so` and `se`; returns its exit code.
fn program(argv: Vec<std::ffi::OsString>, so: &Buf, se: &Buf) -> u8 {
    let mut con = ngfxe_host::console::Console::with(Box::new(so.clone()), Box::new(se.clone()));
    ngfxe_cli::main_with(argv, &mut con)
}

/// The sections two snapshots (a session's and its replay's) differ in, one per line, or why one does not parse.
#[must_use]
pub fn sections_differing(a: &[u8], b: &[u8]) -> String {
    match (d4sn::File::parse(a, "session"), d4sn::File::parse(b, "replay")) {
        (Ok(x), Ok(y)) => diff::files(&x, &y, None, &DiffOptions::default())
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n  "),
        (x, y) => format!("unframed: {:?} {:?}", x.err(), y.err()),
    }
}

/// The keys that turn infrared on from the idle screen on `build`: the `key` lines of the `infrared-on` macro in its
/// menu set (`tests/scenarios/menus/<set>.toml`).
///
/// # Panics
///
/// When the build's menu set has no such macro (no set falls back on another's), or the scenarios' definitions do not
/// read.
#[must_use]
pub fn infrared_on(build: &str) -> Vec<String> {
    if build == crate::tiku::BUILD {
        return crate::tiku::INFRARED_ON.split(' ').map(String::from).collect();
    }
    let lines = crate::scn::expanded("use infrared-on", build)
        .unwrap_or_else(|why| panic!("{build}: no keys that turn infrared on: {why}"));
    lines
        .iter()
        .filter_map(|l| match l.split_whitespace().collect::<Vec<_>>()[..] {
            ["key", name, ..] => Some(String::from(name)),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{checkpoint_hash, passed_at};

    #[test]
    fn a_checkpoint_s_hash_is_read_from_its_ok_line_alone() {
        let out = "SCN ok     idle step=338 hash=5E0FDF4BCF8F7741 region=0,112,128,16 waited=300\n\
                   SCN FAIL   menu step=971 hash=94C388DD971C6659 region=0,0,128,128 timeout\n\
                   SCN ok     idle-2 step=400 hash=0123456789ABCDEF region=0,0,128,128 waited=0\n\
                   SCN ok     off step=1148";
        assert_eq!(checkpoint_hash(out, "idle"), Some("5E0FDF4BCF8F7741"));
        assert_eq!(checkpoint_hash(out, "idle-2"), Some("0123456789ABCDEF"));
        assert_eq!(checkpoint_hash(out, "menu"), None, "a failed checkpoint has no hash");
        assert_eq!(checkpoint_hash(out, "off"), None, "the power-off has no screen");
        assert_eq!(checkpoint_hash(out, "absent"), None);
    }

    #[test]
    fn a_scenario_s_pass_is_read_from_its_result_line() {
        let ok = "SCN ok     idle step=338 hash=5E0FDF4BCF8F7741 region=0,112,128,16 waited=300\n\
                  SCN result PASS step=786432 checkpoints=1";
        assert_eq!(passed_at(ok), Some(786_432));
        let failed = "SCN result FAIL step=971 checkpoints=1  menu";
        assert_eq!(passed_at(failed), None, "a failed scenario did not pass");
        assert_eq!(passed_at(""), None);
    }
}
