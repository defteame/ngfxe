// SPDX-License-Identifier: MPL-2.0

//! What a run puts out as it goes: its lines on their streams, or with `--json` one JSON object each ([`Printer`]); the
//! files it writes ([`Outputs`]: the traces, the MDI transcript, the replay log, the snapshots, the WAV, the
//! screenshots, the rewind ring's captures, the coverage table); and each event handed to what it is for before its
//! lines are printed ([`event`], [`drain`]).

use std::io::BufWriter;

use ngfxe_emu_proto::api::{Event, ReplayRecord, Report};
use ngfxe_emu_proto::common::Stream;
use ngfxe_emu_proto::options::SessionOptions;
use ngfxe_emu_proto::payload::{
    HostPoint, InputSupply, ReportValue, RewindFailure, Shot, ShotCause, SnapshotCause, SnapshotTaken,
};
use ngfxe_emu_session::Session;
use ngfxe_host::console::{Console, To};
use ngfxe_host::files::{self, Appender, Native};
use ngfxe_host::outputs::{AudioOut, RewindFiles, ShotKind, Shots};
use ngfxe_hostlink::frontend;
use serde_json::json;

use super::Out;
use super::replay::LogWriter;
use super::speed::SpeedMeter;
use crate::exit;

/// An output stream, as the console names it.
pub(super) fn to(s: Stream) -> To {
    match s {
        Stream::Stdout => To::Out,
        Stream::Stderr => To::Err,
    }
}

/// How a run prints: text lines, or with `--json` one JSON object each.
pub(super) struct Printer {
    /// `--json`.
    pub(super) json: bool,
    /// `--quiet`.
    pub(super) quiet: bool,
}

impl Printer {
    /// A line of the frontend's own (a file written, a refusal): a text line, or a JSON object.
    pub(super) fn say(&self, con: &mut Console, stream: Stream, text: &str) {
        if self.json {
            crate::json::line(con, &json!({"Line": {"stream": format!("{stream:?}"), "text": text}}));
        } else {
            con.line(to(stream), text);
        }
    }

    /// The frontend's own lines on stdout, each flushed once printed (a link's, the install's, the push-to-talk link's:
    /// what a person or a tool follows as the run goes).
    pub(super) fn say_lines(&self, con: &mut Console, lines: impl IntoIterator<Item = String>) {
        for l in lines {
            self.say(con, Stream::Stdout, &l);
            con.flush();
        }
    }

    /// A file written, in JSON mode.
    pub(super) fn wrote(&self, con: &mut Console, what: &str, path: &str, bytes: usize) {
        if self.json {
            crate::json::line(con, &json!({"Wrote": {"what": what, "path": path, "bytes": bytes}}));
        }
    }

    /// An event's own lines on their streams, or its JSON object.
    fn event(&self, con: &mut Console, e: &Event) {
        if self.json {
            if let Some(v) = crate::json::event(e) {
                crate::json::line(con, &v);
            }
        } else {
            for l in e.lines() {
                con.line(to(l.stream), &l.text);
            }
        }
    }
}

/// The files a run writes as it goes.
pub(super) struct Outputs {
    /// `--trace`'s DR4T.
    pub(super) trace: Option<Appender>,
    /// `--lstrace`'s LST1, created with its first bytes.
    pub(super) lst1: Option<Appender>,
    /// `--mdi-transcript`'s file.
    pub(super) mdit: Option<Appender>,
    /// `--log`'s replay log.
    pub(super) log: Option<LogWriter>,
    /// The snapshot at the end of the run: written, or why not.
    pub(super) end_snapshot: Option<Result<(), String>>,
    /// `--speed-every`'s meter.
    pub(super) meter: Option<SpeedMeter>,
    /// A file could not be written: the run's end and its exit.
    pub(super) failed: Option<u8>,
    /// `--audio-out`'s WAV.
    pub(super) audio: Option<AudioOut<BufWriter<std::fs::File>>>,
    /// The screenshots.
    pub(super) shots: Shots,
    /// The rewind ring's captures written.
    pub(super) rewind: RewindFiles,
}

impl Outputs {
    /// None open yet; the screenshots where the options put them.
    pub(super) fn new(o: &SessionOptions, quiet: bool) -> Outputs {
        Outputs {
            trace: None,
            lst1: None,
            mdit: None,
            log: None,
            end_snapshot: None,
            meter: None,
            failed: None,
            audio: None,
            shots: Shots {
                base: o.outputs.screenshot.as_ref().map(|p| String::from(p.as_str())),
                scale: o.outputs.shot_scale,
                quiet,
            },
            rewind: RewindFiles::default(),
        }
    }

    /// Writes a snapshot the session took: one a replayed command asked for goes beside `--snapshot-out`'s, named for
    /// its step; the run's final one is reported at the end.
    fn snapshot(&mut self, con: &mut Console, print: &Printer, o: &SessionOptions, s: &SnapshotTaken) {
        let Some(path) = frontend::snapshot_file(o, &s.cause, s.step) else {
            return;
        };
        match files::write(&path, &s.bytes) {
            Ok(()) => print.wrote(con, "snapshot", &path, s.bytes.len()),
            Err(_) if s.cause == SnapshotCause::End => {
                self.end_snapshot = Some(Err(format!("cannot create {path}")));
            }
            Err(_) => {
                print.say(
                    con,
                    Stream::Stderr,
                    &format!("ngfxe run: snapshot at step {}: cannot create {path}", s.step),
                );
                self.failed = Some(exit::REJECTED);
            }
        }
        if s.cause == SnapshotCause::End && self.end_snapshot.is_none() {
            self.end_snapshot = Some(Ok(()));
        }
    }

    /// A record of the replay log, appended (`--log`).
    fn record(&mut self, con: &mut Console, print: &Printer, r: &ReplayRecord) {
        if let Some(l) = self.log.as_mut()
            && let Err(why) = l.record(r)
        {
            print.say(con, Stream::Stderr, &format!("ngfxe run: {why}"));
            self.failed = Some(exit::REJECTED);
        }
    }

    /// A live input the log's records name, into its store (only with `--log`: the session keeps them then).
    fn live(&mut self, con: &mut Console, print: &Printer, sha256: &[u8; 32], input: &InputSupply) {
        if let Some(l) = self.log.as_mut()
            && let Err(why) = l.live(sha256, input)
        {
            print.say(con, Stream::Stderr, &format!("ngfxe run: {why}"));
            self.failed = Some(exit::REJECTED);
        }
    }

    /// `--speed-every`'s line, flushed.
    fn speed(&mut self, con: &mut Console, print: &Printer, steps: u64, whole: bool) {
        if let Some(m) = self.meter.as_mut() {
            let line = m.line(steps, whole);
            print.say(con, Stream::Stdout, &line);
            con.flush();
        }
    }

    /// `--coverage-out`: the table's rows, which the report's lines do not print.
    fn coverage(&mut self, con: &mut Console, print: &Printer, o: &SessionOptions, r: &Report) {
        if let Some(path) = &o.instruments.probes.coverage_out
            && let Some(rows) = coverage_rows(r)
        {
            match files::write(&path.0, rows.as_bytes()) {
                Ok(()) => print.wrote(con, "coverage", &path.0, rows.len()),
                Err(_) => {
                    print.say(con, Stream::Stderr, &format!("ngfxe run: cannot create {}", path.0));
                    self.failed = Some(exit::REJECTED);
                }
            }
        }
    }

    /// A screenshot, into its file (a command's has none: the frontend that gave the command shows it).
    fn screenshot(&mut self, con: &mut Console, print: &Printer, shot: &Shot) {
        let kind = match &shot.cause {
            ShotCause::Every => Some(ShotKind::Every(shot.step)),
            ShotCause::End => Some(ShotKind::End),
            ShotCause::Scenario(p) => Some(ShotKind::Scenario(p)),
            ShotCause::Command => None,
        };
        if let Some(kind) = kind {
            let (w, h) = (u32::from(shot.width), u32::from(shot.height));
            if let Some(l) = self.shots.write(&Native, kind, &shot.rgb, w, h) {
                print.say(con, Stream::Stdout, &l);
            }
        }
    }

    /// Writes the rewind ring's capture of a failure; its lines printed and flushed.
    fn rewind(&mut self, con: &mut Console, print: &Printer, o: &SessionOptions, r: &RewindFailure) {
        let said = frontend::rewind_failure(&mut self.rewind, &Native, o, r);
        for l in said.lines {
            print.say(con, Stream::Stdout, &l);
        }
        con.flush();
    }

    /// The end of the sound: the WAV closed, its line on its stream.
    fn audio_end(&mut self, con: &mut Console, print: &Printer) {
        if let Some((st, l)) = self.audio.as_mut().and_then(|a| a.close(print.quiet, "ngfxe run")) {
            let stream = if st == ngfxe_host::outputs::Stream::Out {
                Stream::Stdout
            } else {
                Stream::Stderr
            };
            print.say(con, stream, &l);
        }
    }

    /// The session's trace bytes so far into their files: the DR4T, the MDI transcript, the LST1 (its file created with
    /// its first bytes, or the run failed).
    fn traces(&mut self, con: &mut Console, print: &Printer, s: &mut Session) {
        let mut bytes = Vec::new();
        s.drain_trace(&mut bytes);
        if let (Some(t), false) = (self.trace.as_mut(), bytes.is_empty()) {
            let _ = t.append(&bytes);
        }
        bytes.clear();
        let _ = s.drain_mdi_transcript(&mut bytes);
        if let (Some(t), false) = (self.mdit.as_mut(), bytes.is_empty()) {
            let _ = t.append(&bytes);
        }
        bytes.clear();
        s.drain_lst1(&mut bytes);
        if !bytes.is_empty() {
            if self.lst1.is_none() && self.failed.is_none() {
                let path = s.options().instruments.lstrace.as_ref().map_or("", |p| p.as_str());
                match Appender::create(path) {
                    Ok(a) => self.lst1 = Some(a),
                    Err(_) => {
                        print.say(
                            con,
                            Stream::Stderr,
                            &format!("ngfxe run: cannot write --lstrace {path}"),
                        );
                        self.failed = Some(exit::REJECTED);
                    }
                }
            }
            if let Some(l) = self.lst1.as_mut() {
                let _ = l.append(&bytes);
            }
        }
    }

    /// The traces and the replay log flushed, at the run's end.
    pub(super) fn flush(&mut self) {
        if let Some(t) = self.trace.as_mut() {
            let _ = t.flush();
        }
        if let Some(l) = self.lst1.as_mut() {
            let _ = l.flush();
        }
        if let Some(l) = self.log.as_mut() {
            l.flush();
        }
    }
}

/// The `coverage` sections' rows, every node's in the report's order; `None` in a part that has none.
fn coverage_rows(r: &Report) -> Option<String> {
    let rows: String = r
        .sections
        .iter()
        .filter(|s| s.name == "coverage")
        .flat_map(|s| &s.values)
        .filter_map(|(k, v)| match v {
            ReportValue::Text(t) if k == "rows" => Some(t.as_str()),
            _ => None,
        })
        .collect();
    (!rows.is_empty()).then_some(rows)
}

/// Puts an event out: the file it asks for, the log's record, what the run's links and ports make of it; then its lines
/// (or its JSON), unless only the frontend answers it.
fn event(con: &mut Console, o: &SessionOptions, out: &mut Out, e: &Event) {
    let Out {
        print,
        files,
        links,
        lines,
        ports,
        world,
        ..
    } = out;
    let print = &*print;
    match e {
        Event::Snapshot(s) => files.snapshot(con, print, o, s),
        Event::Replay(r) => files.record(con, print, r),
        Event::LiveInput { sha256, input } => {
            files.live(con, print, sha256, input);
            return;
        }
        Event::Flush => con.flush(),
        Event::Speed { steps, whole } => {
            files.speed(con, print, *steps, *whole);
            return;
        }
        Event::Report(r) => files.coverage(con, print, o, r),
        Event::Screenshot(shot) => files.screenshot(con, print, shot),
        Event::Rewind(r) => {
            files.rewind(con, print, o, r);
            return;
        }
        Event::Host(HostPoint::AudioEnd) => {
            files.audio_end(con, print);
            return;
        }
        Event::Host(HostPoint::LinksEnd) => {
            for l in links.end(print.quiet) {
                print.say(con, Stream::Stdout, &l);
            }
            return;
        }
        // a message the phone sent: saved under --mms-out
        Event::MmsSent { id, parts, .. } => {
            if let Some(l) = world.sent(*id, parts)
                && !print.quiet
            {
                print.say(con, Stream::Stdout, &l);
            }
        }
        // a mail the phone sent: saved under --mail-out
        Event::MailSent { id, parts, .. } => {
            if let Some(l) = world.mail_sent(*id, parts)
                && !print.quiet
            {
                print.say(con, Stream::Stdout, &l);
            }
        }
        // the mailbox changed: kept under --mailbox
        Event::Mailbox(now) => {
            if let Some(l) = world.mailbox_told(now)
                && !print.quiet
            {
                print.say(con, Stream::Stdout, &l);
            }
        }
        // what the Sync service keeps after a synchronisation: saved under --sync-out
        Event::Sync(r) => {
            if let Some(l) = world.sync_told(r)
                && !print.quiet
            {
                print.say(con, Stream::Stdout, &l);
            }
        }
        // a picture the phone uploads: saved under --pictures-out
        Event::Upload(u) => {
            if let Some(l) = world.uploaded(u)
                && !print.quiet
            {
                print.say(con, Stream::Stdout, &l);
            }
        }
        // the push-to-talk link: the service's frames to the far side
        Event::PocFrame(f) => {
            ports.poc_frame(con, print, f);
            return;
        }
        // a built-in sound: read and decoded before the next slice (a replay's come from its log)
        Event::SoundRequest { sha256 } => {
            ports.sounds.want(sha256);
            return;
        }
        // the internet port: fetched (or answered from the canned internet) before the next slice
        Event::InternetRequest(r) => ports.internet_request(con, print, r),
        // the relay: its asks to this computer's sockets, answered before the next slice
        Event::RelayAsk(a) => ports.relay_ask(con, print, a),
        Event::LinkBytes { .. } | Event::Restored { .. } => {
            links.event(e, lines);
            print.say_lines(con, lines.drain(..));
            if matches!(e, Event::LinkBytes { .. }) {
                return;
            }
        }
        _ => {}
    }
    print.event(con, e);
}

/// The session's events so far, its sound and its trace bytes, out (the sound first: the WAV has every sample before
/// an event can close it).
pub(super) fn drain(con: &mut Console, s: &mut Session, out: &mut Out, buf: &mut Vec<Event>) {
    let mut pcm = Vec::new();
    s.drain_audio(&mut pcm);
    if let Some(a) = out.files.audio.as_mut() {
        a.write(&pcm);
    }
    buf.clear();
    s.drain_events(buf);
    for e in buf.iter() {
        event(con, s.options(), out, e);
    }
    out.files.traces(con, &out.print, s);
}
