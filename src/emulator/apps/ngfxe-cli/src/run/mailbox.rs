// SPDX-License-Identifier: MPL-2.0

//! `--mailbox DIR`: the phone's mailbox at the operator's mail service kept from one run to the next, as the apps keep it
//! in a phone's folder (`ngfxe_app_model::mailbox`): put back before the first slice as `Command::MailboxBack`, logged
//! whole so a replay needs no folder, and written as the session tells it (`Event::Mailbox`).

use std::path::PathBuf;

use ngfxe_app_model::mailbox::{self, Change, Folder};
use ngfxe_emu_proto::api::Command;
use ngfxe_emu_proto::options::SessionOptions;
use ngfxe_emu_proto::payload::Mailbox;
use ngfxe_emu_session::Session;
use ngfxe_host::files;

/// The flag's state through the run.
#[derive(Debug)]
pub(crate) struct Kept {
    /// `--mailbox`'s folder.
    dir: PathBuf,
    /// What it had at the start, not yet given.
    due: Option<Mailbox>,
    /// What it has now.
    folder: Folder,
}

/// The flag read, with the folder's mailbox, or why not; `None` when it isn't given.
pub(crate) fn parse(o: &SessionOptions, dir: Option<&String>) -> Result<Option<Box<Kept>>, String> {
    let Some(dir) = dir else { return Ok(None) };
    if !o.net.cell.mail_on() {
        return Err(String::from(
            "--mailbox: this network has no mail service (--net gprs=1,internet=operator,mail=on)",
        ));
    }
    let dir = PathBuf::from(dir);
    let kept = mailbox::read(|name| std::fs::read(dir.join(name)).ok());
    Ok(Some(Box::new(Kept {
        folder: Folder::of(kept.as_ref()),
        // a snapshot has its own
        due: kept.filter(|_| o.snapshots.restore.is_none()),
        dir,
    })))
}

impl Kept {
    /// What the folder had, given to the session before anything else of the mail service's.
    pub(crate) fn give(&mut self, s: &mut Session) {
        if let Some(m) = self.due.take() {
            s.command(Command::MailboxBack(m));
        }
    }

    /// The mailbox changed: the folder follows; its line (or why it could not).
    pub(crate) fn told(&mut self, now: &Mailbox) -> Option<String> {
        let changes = self.folder.takes(now);
        if changes.is_empty() {
            return None;
        }
        if std::fs::create_dir_all(&self.dir).is_err() {
            return Some(format!("ngfxe run: mailbox: cannot create {}", self.dir.display()));
        }
        for c in changes {
            let (name, done) = match c {
                Change::Write { name, bytes } => {
                    let done = files::write(&self.dir.join(&name).to_string_lossy(), &bytes).is_ok();
                    (name, done)
                }
                Change::Remove { name } => {
                    let done = std::fs::remove_file(self.dir.join(&name)).is_ok();
                    (name, done)
                }
            };
            if !done {
                return Some(format!(
                    "ngfxe run: mailbox: cannot write {}",
                    self.dir.join(name).display()
                ));
            }
        }
        Some(format!(
            "ngfxe run: mailbox: {} mail(s) kept in {}",
            now.mails.len(),
            self.dir.display()
        ))
    }
}

#[cfg(test)]
mod tests {
    use ngfxe_emu_proto::options::Internet;
    use ngfxe_emu_proto::payload::KeptMail;
    use ngfxe_testkit::scratch::TempDir;

    use super::*;

    #[test]
    fn a_mailbox_is_kept_between_two_runs_and_not_put_over_a_snapshot() {
        let scratch = TempDir::new("cli-mailbox").expect("a scratch directory");
        let dir = scratch.path().join("box").display().to_string();
        let mut o = SessionOptions::default();
        assert!(parse(&o, None).unwrap().is_none());
        assert!(parse(&o, Some(&dir)).unwrap_err().contains("mail=on"));
        let cell = &mut o.net.cell;
        (cell.on, cell.gprs, cell.internet, cell.mail) = (true, true, Internet::Operator, true);
        let mut k = parse(&o, Some(&dir)).unwrap().unwrap();
        assert_eq!(k.due, None, "no folder yet");
        assert_eq!(
            k.told(&Mailbox {
                next: 7,
                mails: Vec::new()
            }),
            None
        );
        let now = Mailbox {
            next: 8,
            mails: vec![KeptMail {
                number: 7,
                flags: 32,
                date: 1,
                message: Some(b"Subject: Lunch".to_vec()),
            }],
        };
        assert!(k.told(&now).unwrap().contains("1 mail(s) kept in"));
        assert_eq!(parse(&o, Some(&dir)).unwrap().unwrap().due, Some(now));
        o.snapshots.restore = Some(ngfxe_emu_proto::common::HostPath(String::from("a.snap")));
        let mut k = parse(&o, Some(&dir)).unwrap().unwrap();
        assert_eq!(k.due, None, "the snapshot's own");
        // the snapshot's is empty: the mail's file goes
        k.told(&Mailbox {
            next: 8,
            mails: Vec::new(),
        });
        assert!(!scratch.path().join("box/7.eml").exists());
    }
}
