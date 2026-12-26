// SPDX-License-Identifier: MPL-2.0

//! The replay log on disk: `--log LOG` writes a session's (its header when the session opens, each record as the
//! session emits it), and `--replay LOG` reads one back and gives its commands again ([`play`]), each at the top of the
//! step that lands it in the record's slot ([`ngfxe_emu_session::replay::player`]'s table), in the log's order.
//!
//! The files a session loaded are found by their SHA-256 in the folders `--snapshots` names, else in the log's
//! `snapshots/` and its own folder. Live inputs are given by their keys `(epoch, step)` (a frame's record can follow
//! later steps'), and all are found before anything runs: a log whose `live/` lacks one is refused by name (live media
//! are personal data: an app's session never keeps them, `--log` does).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ngfxe_emu_proto::api::{Command, Event, ReplayEntry, ReplayHeader, ReplayRecord};
use ngfxe_emu_proto::common::Stream;
use ngfxe_emu_proto::options::{ImageSource, SessionOptions};
use ngfxe_emu_proto::payload::{InputKind, InputSupply};
use ngfxe_emu_proto::{decode_replay, encode_replay_header, encode_replay_record};
use ngfxe_emu_session::Session;
use ngfxe_emu_session::replay::{
    LIVE_DIR, LIVE_NOTE, LIVE_NOTE_TEXT, live_bytes, live_file_name, live_input, player, sha256,
};
use ngfxe_host::console::Console;
use ngfxe_host::files::{self, Appender};

use super::out::drain;
use super::{Halt, Out, run_to};
use crate::exit;

/// A log, read.
pub(crate) struct Log {
    /// Its header.
    pub(crate) header: ReplayHeader,
    /// Its records, in order.
    pub(crate) records: Vec<ReplayRecord>,
    /// The directory it lies in.
    pub(crate) dir: PathBuf,
}

/// Reads the log at `path`.
pub(crate) fn read(path: &str) -> Result<Log, String> {
    let bytes = files::read(path, None).map_err(|_| format!("cannot read the replay log {path}"))?;
    let (header, records) = decode_replay(&bytes).map_err(|e| format!("cannot replay {path}: {e}"))?;
    let dir = Path::new(path)
        .parent()
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf);
    Ok(Log { header, records, dir })
}

/// A live input to give back: at the top of `step` of `epoch`.
pub(crate) struct LiveInput {
    /// Its epoch.
    pub(crate) epoch: u32,
    /// The step at whose top it is supplied.
    pub(crate) step: u64,
    /// The input.
    pub(crate) input: Given,
}

/// What a supply record gives back: a live input from the log's store, or a built-in sound from the sounds' folder (by
/// its SHA-256, the set's).
pub(crate) enum Given {
    /// A live input.
    Live(InputSupply),
    /// A built-in sound's answer.
    Sound(Box<ngfxe_emu_proto::payload::SoundAnswer>),
}

/// Every live input the log's records name, found in the log's store (`live/` beside it; a built-in sound in the
/// sounds' folder, by its SHA-256) and ordered by key; `Err` names the first one missing.
pub(crate) fn live_inputs(
    log: &Log,
    mut sounds: Option<&mut ngfxe_host::sounds::Sounds>,
) -> Result<Vec<LiveInput>, String> {
    let dir = log.dir.join(LIVE_DIR);
    let mut out = Vec::new();
    for r in &log.records {
        let ReplayEntry::Supply { kind, sha256 } = &r.entry else {
            continue;
        };
        if *kind == InputKind::Sound {
            let answer = match sounds.as_deref_mut() {
                None => Err(String::from("no sounds folder (--sounds)")),
                Some(f) => f.answer(sha256),
            };
            match answer {
                Ok(d) => out.push(LiveInput {
                    epoch: r.epoch,
                    step: r.step,
                    input: Given::Sound(Box::new(ngfxe_hostlink::frontend::inputs::sound_answer(*sha256, d))),
                }),
                Err(why) => {
                    return Err(format!(
                        "the built-in sound the logged session took in at step {} (epoch {}, SHA-256 {}) cannot be \
                         had: {why} -- a replay needs the same sounds, by their digests",
                        r.step,
                        r.epoch,
                        ngfxe_digest::Hex(sha256)
                    ));
                }
            }
            continue;
        }
        let path = dir.join(live_file_name(sha256));
        let Some(input) = std::fs::read(&path).ok().and_then(|b| live_input(&b, sha256)) else {
            let what = match kind {
                InputKind::CameraScene => "the live camera frame",
                InputKind::Mic => "the live microphone sound",
                InputKind::Sound => "the built-in sound",
            };
            return Err(format!(
                "{what} the logged session took in at step {} (epoch {}, SHA-256 {}) is not in {}: an app's session \
                 never keeps its live camera or microphone, as they are personal data, so this log does not replay; \
                 `ngfxe run --log` keeps them",
                r.step,
                r.epoch,
                ngfxe_digest::Hex(sha256),
                dir.display()
            ));
        };
        out.push(LiveInput {
            epoch: r.epoch,
            step: r.step,
            input: Given::Live(input),
        });
    }
    out.sort_by_key(|m| (m.epoch, m.step));
    Ok(out)
}

/// The options a replay runs with: the log's, the image at the path the command line gives (its SHA-256 checked against
/// the log's once the session opens), and the outputs the command line adds: `--steps` (the step to end at),
/// `--snapshot-out`, `--snapshot-at`, `--trace`, `--lstrace*`, `--dsp-log`, `--quiet`, `--nor-out`, `--speed-every`,
/// `--coverage`, `--coverage-out`. Any other session option is refused: it would make another session. The log's
/// `--rtc` file is left out: the RTC starts from the state the log's header pins, the one the logged machine started
/// with, so the file, which the phone kept on after the session, is neither read nor written; `--rtc` beside `--replay`
/// is refused.
pub(crate) fn options(logged: &SessionOptions, cli: &SessionOptions) -> Result<SessionOptions, String> {
    let mut rest = cli.clone();
    let image = rest.media.image.take();
    let end = core::mem::take(&mut rest.run.steps);
    let out = rest.snapshots.out.take();
    let at = core::mem::take(&mut rest.snapshots.at);
    let trace = rest.instruments.trace.take();
    let lstrace = rest.instruments.lstrace.take();
    let lstrace_from = core::mem::take(&mut rest.instruments.lstrace_from);
    let lstrace_steps = core::mem::take(&mut rest.instruments.lstrace_steps);
    let dsp_log = core::mem::take(&mut rest.instruments.dsp_log);
    let quiet = core::mem::take(&mut rest.outputs.quiet);
    let nor_out = rest.media.nor_out.take();
    let speed_every = core::mem::take(&mut rest.instruments.speed_every);
    let coverage = core::mem::take(&mut rest.instruments.probes.coverage);
    let coverage_out = rest.instruments.probes.coverage_out.take();
    if rest.rtc.file.is_some() {
        return Err(String::from(
            "--replay takes the RTC from its log (the state the logged session started with), so --rtc may not be \
             given with it: a replay on another clock would be another session",
        ));
    }
    if rest != SessionOptions::default() {
        return Err(String::from(
            "--replay takes the session's options from its log; only --steps (the step to end at), --snapshot-out, \
             --snapshot-at, --trace, --lstrace, --lstrace-from, --lstrace-steps, --dsp-log, --quiet, --nor-out, \
             --speed-every, --coverage and --coverage-out may be added",
        ));
    }
    // a machine that takes snapshots hashes its flash image at the start (the snapshot's identity), so an output
    // that turns that on would make the log's snapshots another machine's
    let snap_want = |o: &SessionOptions| {
        o.snapshots.restore.is_some() || o.snapshots.out.is_some() || o.snapshots.rewind.is_some() || o.run.interactive
    };
    if (out.is_some() || !at.is_empty()) && !snap_want(logged) {
        return Err(String::from(
            "the logged session took no snapshots and was not interactive, so --snapshot-out would change the \
             machine's die identity: run its options with `ngfxe run` instead",
        ));
    }
    let mut o = logged.clone();
    // the RTC is the state the log's header pins (`ReplayHeader::rtc`); the file the log names, which its phone kept on
    // after the session, is neither read nor written
    o.rtc.file = None;
    if let Some(given) = image {
        let path = given.path().clone();
        o.media.image = Some(match &logged.media.image {
            Some(ImageSource::Flash(_)) => ImageSource::Flash(path),
            _ => ImageSource::Firmware(path),
        });
    }
    o.run.steps = end;
    o.snapshots.out = out.or(o.snapshots.out.take());
    o.snapshots.at.extend(at);
    o.instruments.trace = trace.or(o.instruments.trace.take());
    if lstrace.is_some() {
        o.instruments.lstrace = lstrace;
        o.instruments.lstrace_from = lstrace_from;
        o.instruments.lstrace_steps = lstrace_steps;
    }
    o.instruments.dsp_log |= dsp_log;
    o.outputs.quiet |= quiet;
    o.media.nor_out = nor_out.or(o.media.nor_out.take());
    if speed_every != 0 {
        o.instruments.speed_every = speed_every;
    }
    o.instruments.probes.coverage = coverage;
    o.instruments.probes.coverage_out = coverage_out;
    Ok(o)
}

/// The snapshot files a replay may load, found by their SHA-256.
pub(crate) struct Snapshots {
    dirs: Vec<PathBuf>,
    found: Option<BTreeMap<[u8; 32], PathBuf>>,
}

impl Snapshots {
    /// The directories to look in, in order.
    pub(crate) fn new(given: &[String], log_dir: &Path) -> Snapshots {
        let dirs = if given.is_empty() {
            vec![log_dir.join("snapshots"), log_dir.to_path_buf()]
        } else {
            given.iter().map(PathBuf::from).collect()
        };
        Snapshots { dirs, found: None }
    }

    /// Every D4SN file of the directories, by SHA-256 (read once, on the first load).
    fn scan(&mut self) -> &BTreeMap<[u8; 32], PathBuf> {
        self.found.get_or_insert_with(|| {
            let mut m = BTreeMap::new();
            for d in &self.dirs {
                let Ok(rd) = std::fs::read_dir(d) else { continue };
                let mut paths: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
                paths.sort();
                for p in paths {
                    if let Ok(b) = std::fs::read(&p)
                        && b.starts_with(b"D4SN")
                    {
                        m.entry(sha256(&b)).or_insert(p);
                    }
                }
            }
            m
        })
    }

    /// The bytes of the snapshot whose SHA-256 is `sha`.
    pub(crate) fn find(&mut self, sha: &[u8; 32]) -> Option<Vec<u8>> {
        let p = self.scan().get(sha)?.clone();
        std::fs::read(p).ok().filter(|b| sha256(b) == *sha)
    }

    /// Where it looked.
    pub(crate) fn dirs(&self) -> String {
        self.dirs
            .iter()
            .map(|d| d.display().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// The log a run writes (`--log`).
pub(crate) struct LogWriter {
    file: Appender,
    path: String,
    /// The live inputs' store beside it, once one was written.
    live: Option<PathBuf>,
}

impl LogWriter {
    /// Creates `path` with the session's header.
    pub(crate) fn create(path: &str, header: &ReplayHeader) -> Result<LogWriter, String> {
        let bytes = encode_replay_header(header).map_err(|e| format!("cannot encode the replay header: {e}"))?;
        let mut file = Appender::create(path).map_err(|_| format!("cannot create the replay log {path}"))?;
        file.append(&bytes)
            .map_err(|_| format!("cannot write the replay log {path}"))?;
        Ok(LogWriter {
            file,
            path: path.to_owned(),
            live: None,
        })
    }

    /// Keeps a live input the log's records name as `live/<sha256>.live` beside the log; the first one also writes the
    /// folder's note that it holds personal data.
    pub(crate) fn live(&mut self, sha: &[u8; 32], input: &InputSupply) -> Result<(), String> {
        let dir = match &self.live {
            Some(d) => d.clone(),
            None => {
                let d = Path::new(&self.path)
                    .parent()
                    .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
                    .join(LIVE_DIR);
                std::fs::create_dir_all(&d)
                    .and_then(|()| files::write(&d.join(LIVE_NOTE).display().to_string(), LIVE_NOTE_TEXT.as_bytes()))
                    .map_err(|_| format!("cannot write the replay log's live media into {}", d.display()))?;
                self.live = Some(d.clone());
                d
            }
        };
        let path = dir.join(live_file_name(sha)).display().to_string();
        files::write(&path, &live_bytes(input)).map_err(|_| format!("cannot write the replay log's {path}"))
    }

    /// Appends a record.
    pub(crate) fn record(&mut self, r: &ReplayRecord) -> Result<(), String> {
        let bytes = encode_replay_record(r).map_err(|e| format!("cannot encode a replay record: {e}"))?;
        self.file
            .append(&bytes)
            .map_err(|_| format!("cannot write the replay log {}", self.path))
    }

    /// Flushes it.
    pub(crate) fn flush(&mut self) {
        let _ = self.file.flush();
    }
}

/// A replay: each record's command at its step, then on to the end.
pub(super) fn play(
    con: &mut Console,
    s: &mut Session,
    out: &mut Out,
    buf: &mut Vec<Event>,
    log: &Log,
    dirs: &[String],
) -> Result<(), u8> {
    let mut snaps = Snapshots::new(dirs, &log.dir);
    let end = s.options().run.steps;
    let fail = |con: &mut Console, out: &Out, why: String| {
        out.print
            .say(con, Stream::Stderr, &format!("ngfxe run: --replay: {why}"));
        exit::FAILURE
    };
    // the logged session's live inputs, all found first (a log without its media is refused by name before anything
    // runs), then given back by key (epoch, step), not by place in the log
    let mut live = match live_inputs(log, out.ports.sounds.folder.as_mut()) {
        Ok(v) => v.into_iter().peekable(),
        Err(why) => {
            out.print
                .say(con, Stream::Stderr, &format!("ngfxe run: --replay: {why}"));
            return Err(exit::REJECTED);
        }
    };
    for r in log.records.iter().filter(|r| !player::is_live(r)) {
        let epoch = s.status().epoch;
        // the live inputs of this epoch due at or before the step this record is given at
        let due = player::issue_step(r, s.steps()).unwrap_or(0);
        while let Some(m) = live.next_if(|m| m.epoch == epoch && m.step <= due) {
            give_live(con, s, out, buf, m)?;
        }
        if r.epoch != epoch {
            return Err(fail(
                con,
                out,
                format!(
                    "a record of epoch {} at step {} where the session is in epoch {epoch}",
                    r.epoch, r.step
                ),
            ));
        }
        let Some(at) = player::issue_step(r, s.steps()) else {
            return Err(fail(
                con,
                out,
                format!(
                    "the record at step {} cannot land where the replay stands (step {}): the log is out of order",
                    r.step,
                    s.steps()
                ),
            ));
        };
        match run_to(con, s, out, buf, at, true) {
            Ok(()) => {}
            Err(Halt::Failed(c)) => return Err(c),
            Err(Halt::Ended) => {
                return Err(fail(
                    con,
                    out,
                    format!(
                        "the run ended at step {} before the log's record at step {}: it diverged",
                        s.steps(),
                        r.step
                    ),
                ));
            }
        }
        give(con, s, out, r, &mut snaps)?;
        drain(con, s, out, buf);
    }
    // the live inputs after the last command (the log's last epoch)
    while let Some(m) = live.next_if(|m| m.epoch == s.status().epoch) {
        give_live(con, s, out, buf, m)?;
    }
    if let Some(m) = live.next() {
        return Err(fail(
            con,
            out,
            format!(
                "the live input of epoch {} at step {} was never reached (the session is in epoch {}): the log is out of \
                 order",
                m.epoch,
                m.step,
                s.status().epoch
            ),
        ));
    }
    if end > s.steps() {
        match run_to(con, s, out, buf, end, true) {
            Ok(()) | Err(Halt::Ended) => {}
            Err(Halt::Failed(c)) => return Err(c),
        }
    }
    Ok(())
}

/// Gives a live input back at the top of its step: the run to it, the input supplied as the logged session took it in.
fn give_live(con: &mut Console, s: &mut Session, out: &mut Out, buf: &mut Vec<Event>, m: LiveInput) -> Result<(), u8> {
    if m.step < s.steps() {
        out.print.say(
            con,
            Stream::Stderr,
            &format!(
                "ngfxe run: --replay: the live input at step {} cannot land where the replay stands (step {}): the log \
                 is out of order",
                m.step,
                s.steps()
            ),
        );
        return Err(exit::FAILURE);
    }
    match run_to(con, s, out, buf, m.step, true) {
        Ok(()) => {}
        Err(Halt::Failed(c)) => return Err(c),
        Err(Halt::Ended) => {
            out.print.say(
                con,
                Stream::Stderr,
                &format!(
                    "ngfxe run: --replay: the run ended at step {} before the live input at step {}: it diverged",
                    s.steps(),
                    m.step
                ),
            );
            return Err(exit::FAILURE);
        }
    }
    s.command(match m.input {
        Given::Live(i) => Command::Supply(i),
        Given::Sound(a) => Command::SoundAnswer(a),
    });
    drain(con, s, out, buf);
    Ok(())
}

/// Gives a record's command again.
fn give(con: &mut Console, s: &mut Session, out: &Out, r: &ReplayRecord, snaps: &mut Snapshots) -> Result<(), u8> {
    match (&r.entry, player::command(r)) {
        (_, Some(c)) => s.command(c),
        (ReplayEntry::Load { sha256 }, None) => {
            let Some(bytes) = snaps.find(sha256) else {
                out.print.say(
                    con,
                    Stream::Stderr,
                    &format!(
                        "ngfxe run: --replay: the snapshot loaded at step {} (SHA-256 {}) is not in {}",
                        r.step,
                        ngfxe_digest::Hex(sha256),
                        snaps.dirs()
                    ),
                );
                return Err(exit::REJECTED);
            };
            let epoch = s.status().epoch;
            s.command(Command::LoadSnapshot(bytes));
            if s.status().epoch == epoch {
                out.print.say(
                    con,
                    Stream::Stderr,
                    &format!(
                        "ngfxe run: --replay: the snapshot loaded at step {} was refused",
                        r.step
                    ),
                );
                return Err(exit::FAILURE);
            }
        }
        (_, None) => {
            out.print.say(
                con,
                Stream::Stderr,
                &format!(
                    "ngfxe run: --replay: the record at step {} supplies an input no model of this build asks for",
                    r.step
                ),
            );
            return Err(exit::REJECTED);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The coverage table is a report, so a replay may ask for it, and no other option comes with it.
    #[test]
    fn a_replay_may_ask_for_the_coverage_table() {
        let mut cli = SessionOptions::default();
        cli.instruments.probes.coverage = true;
        cli.instruments.probes.coverage_out = Some(ngfxe_emu_proto::common::HostPath(String::from("c.tsv")));
        let o = options(&SessionOptions::default(), &cli).unwrap();
        assert!(o.instruments.probes.coverage);
        assert_eq!(o.instruments.probes.coverage_out, cli.instruments.probes.coverage_out);
        cli.instruments.probes.mmio_hist = true;
        assert!(
            options(&SessionOptions::default(), &cli).is_err(),
            "--mmio-hist is another session"
        );
    }

    /// The messages between the processors are only printed, so a replay may ask for them, and a log whose session had
    /// them printed keeps them.
    #[test]
    fn a_replay_may_ask_for_the_processors_messages() {
        let (plain, mut asked) = (SessionOptions::default(), SessionOptions::default());
        asked.instruments.dsp_log = true;
        assert!(options(&plain, &asked).unwrap().instruments.dsp_log);
        assert!(options(&asked, &plain).unwrap().instruments.dsp_log);
        assert!(!options(&plain, &plain).unwrap().instruments.dsp_log);
    }

    /// A replay's RTC is the one its log pins: the log's `--rtc` file is left out of its options, so it is neither read
    /// nor written, and `--rtc` beside `--replay` is refused in words.
    #[test]
    fn a_replay_takes_its_rtc_from_its_log() {
        let file = |p: &str| Some(ngfxe_emu_proto::common::HostPath(String::from(p)));
        let mut logged = SessionOptions::default();
        logged.rtc.file = file("phones/a/rtc.txt");
        let o = options(&logged, &SessionOptions::default()).unwrap();
        assert_eq!(o.rtc.file, None);
        let mut cli = SessionOptions::default();
        cli.rtc.file = file("rtc.txt");
        let why = options(&logged, &cli).unwrap_err();
        assert!(why.contains("--rtc may not be given with it"), "{why}");
    }
}
