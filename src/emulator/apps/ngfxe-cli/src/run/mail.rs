// SPDX-License-Identifier: MPL-2.0

//! The operator's mail from the command line: `--mail-in STEP:FROM:SUBJECT:TEXT[:FILE]` puts a mail into the phone's
//! mailbox at STEP (a slice ends there exactly, so a test is deterministic) as `Command::MailIn`, logged whole so a
//! replay needs no file; `--mail-out DIR` saves each mail the phone sends (`Event::MailSent`) as `DIR/<number>/<part>`.

use ngfxe_app_model::mail;
use ngfxe_emu_proto::api::Command;
use ngfxe_emu_proto::payload::MmsPart;
use ngfxe_emu_session::Session;

use super::due::Due;
use super::parts;

/// The flags' state through the run.
#[derive(Debug)]
pub(crate) struct Mail {
    /// The mails still to give, by step; at one step, in the order given.
    due: Due,
    /// `--mail-out`'s folder.
    out: Option<String>,
}

/// One `--mail-in` value: its step and its command, or why not.
fn one(v: &str) -> Result<(u64, Command), String> {
    let mut f = v.splitn(5, ':');
    let (Some(step), Some(from), Some(subject), Some(text)) = (f.next(), f.next(), f.next(), f.next()) else {
        return Err(format!("--mail-in {v}: want STEP:FROM:SUBJECT:TEXT[:FILE]"));
    };
    let at = ngfxe_args::values::step_count(step)
        .ok_or_else(|| format!("--mail-in {v}: {step} is no step count (421080000, 250M, 1.5G)"))?;
    if from.is_empty() {
        return Err(format!("--mail-in {v}: no sender"));
    }
    let mut files = Vec::new();
    if let Some(path) = f.next().filter(|p| !p.is_empty()) {
        files.push(parts::read("--mail-in", path, mail::FILES_MAX)?);
    }
    Ok((
        at,
        Command::MailIn {
            from: String::from(from),
            subject: String::from(subject),
            parts: mail::parts(text, files),
        },
    ))
}

/// The flags read (their files too), or why not; `None` when none is given.
pub(crate) fn parse(values: &[String], out: Option<&String>) -> Result<Option<Box<Mail>>, String> {
    if values.is_empty() && out.is_none() {
        return Ok(None);
    }
    let due = values.iter().map(|v| one(v)).collect::<Result<Vec<_>, _>>()?;
    Ok(Some(Box::new(Mail {
        due: Due::new(due),
        out: out.cloned(),
    })))
}

impl Mail {
    /// The step the next mail is given at, after `now` (a slice ends there).
    pub(crate) fn next(&self, now: u64) -> Option<u64> {
        self.due.next(now)
    }

    /// The mails due by now, given to the session.
    pub(crate) fn give(&mut self, s: &mut Session) {
        self.due.give(s);
    }

    /// A mail the phone sent: saved under `--mail-out`, its line (or why it was not).
    pub(crate) fn sent(&self, id: u32, parts: &[MmsPart]) -> Option<String> {
        Some(parts::save(self.out.as_ref()?, "mail:", id, parts))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mail_is_read_with_its_step_and_its_text() {
        let (at, c) = one("250M:Iris <iris@example.com>:Lunch:At noon?").unwrap();
        assert_eq!(at, 250_000_000);
        let Command::MailIn { from, subject, parts } = c else {
            panic!("a mail")
        };
        assert_eq!((from.as_str(), subject.as_str()), ("Iris <iris@example.com>", "Lunch"));
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].data, b"At noon?");
    }

    #[test]
    fn a_mail_without_a_sender_or_with_a_missing_file_is_refused() {
        assert!(one("250M:a@example.com:Lunch").unwrap_err().contains("want STEP:FROM"));
        assert!(one("x:a@example.com:Lunch:hi").unwrap_err().contains("no step count"));
        assert!(one("1M::Lunch:hi").unwrap_err().contains("no sender"));
        assert!(
            one("1M:a@example.com:Lunch:hi:no/such.jpg")
                .unwrap_err()
                .contains("cannot open")
        );
    }
}
