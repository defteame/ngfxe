// SPDX-License-Identifier: MPL-2.0

//! The operator's multimedia messages from the command line: `--mms-in STEP:FROM:TEXT[:FILE[|FILE]...]` gives the MMSC
//! a message for the phone at STEP (a slice ends there exactly, so a test is deterministic) as `Command::MmsIn`, its
//! files a picture, sounds and videos in the order they are shown, logged whole so a replay needs none of them; `--mms-echo` turns the MMSC's echo on before the first slice
//! (`Command::MmsEcho`); `--mms-out DIR` saves each message the phone sends (`Event::MmsSent`) as
//! `DIR/<number>/<part>`. The files are passed as they are: the MMSC fits a picture to the phone.

use ngfxe_app_model::mms;
use ngfxe_emu_proto::api::Command;
use ngfxe_emu_proto::payload::MmsPart;
use ngfxe_emu_session::Session;

use super::due::Due;
use super::parts;

/// The flags' state through the run.
#[derive(Debug)]
pub(crate) struct Mms {
    /// The messages still to give, by step; at one step, in the order given.
    due: Due,
    /// `--mms-echo`, not yet given.
    echo: bool,
    /// `--mms-out`'s folder.
    out: Option<String>,
}

/// A picture's media type from its file's name (the MMSC reads its octets whatever it is called).
fn picture_type(path: &str) -> &'static str {
    let lower = path.to_ascii_lowercase();
    match lower.rsplit_once('.').map(|(_, e)| e) {
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("png") => "image/png",
        Some("wbmp") => "image/vnd.wap.wbmp",
        Some("ppm") => "image/x-portable-pixmap",
        _ => "image/*",
    }
}

/// One `--mms-in` value: its step and its command, or why not.
fn one(v: &str) -> Result<(u64, Command), String> {
    let mut f = v.splitn(4, ':');
    let (Some(step), Some(from), Some(text)) = (f.next(), f.next(), f.next()) else {
        return Err(format!("--mms-in {v}: want STEP:FROM:TEXT[:FILE[|FILE]...]"));
    };
    let at = ngfxe_args::values::step_count(step)
        .ok_or_else(|| format!("--mms-in {v}: {step} is no step count (421080000, 250M, 1.5G)"))?;
    if from.is_empty() {
        return Err(format!("--mms-in {v}: no sender"));
    }
    let mut files = Vec::new();
    for path in f.next().unwrap_or("").split('|').filter(|p| !p.is_empty()) {
        // a larger file than the MMSC takes is refused by its name before anything runs
        let (name, data) = parts::read("--mms-in", path, mms::PICTURE_MAX)?;
        files.push(mms::clip(&name, data).unwrap_or_else(|data| MmsPart {
            content_type: String::from(picture_type(path)),
            name,
            data,
        }));
    }
    mms::files_fit(&files).map_err(|e| format!("--mms-in {v}: {e}"))?;
    let parts = mms::parts(text, files);
    if parts.is_empty() {
        return Err(format!("--mms-in {v}: neither a text nor a file"));
    }
    Ok((
        at,
        Command::MmsIn {
            from: String::from(from),
            subject: String::new(),
            parts,
        },
    ))
}

/// The flags read (their pictures too), or why not; `None` when none is given.
pub(crate) fn parse(values: &[String], echo: bool, out: Option<&String>) -> Result<Option<Box<Mms>>, String> {
    if values.is_empty() && !echo && out.is_none() {
        return Ok(None);
    }
    let mut due = Vec::new();
    for v in values {
        due.push(one(v)?);
    }
    Ok(Some(Box::new(Mms {
        due: Due::new(due),
        echo,
        out: out.cloned(),
    })))
}

impl Mms {
    /// The step the next message is given at, after `now` (a slice ends there).
    pub(crate) fn next(&self, now: u64) -> Option<u64> {
        self.due.next(now)
    }

    /// The echo and the messages due by now, given to the session.
    pub(crate) fn give(&mut self, s: &mut Session) {
        if self.echo {
            self.echo = false;
            s.command(Command::MmsEcho(true));
        }
        self.due.give(s);
    }

    /// A message the phone sent: saved under `--mms-out`, its line (or why it was not).
    pub(crate) fn sent(&self, id: u32, parts: &[MmsPart]) -> Option<String> {
        Some(parts::save(self.out.as_ref()?, "mms: message", id, parts))
    }
}
