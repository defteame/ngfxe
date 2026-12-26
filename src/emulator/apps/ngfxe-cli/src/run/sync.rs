// SPDX-License-Identifier: MPL-2.0

//! The operator's Sync service from the command line: `--sync-in STEP:FILE` puts a file's contacts and calendar entries,
//! or a text as a note, into it at STEP (a slice ends there exactly, so a test is deterministic) as `Command::SyncIn`,
//! logged whole so a replay needs no file; `--sync-out DIR` saves what the service keeps after each synchronisation, as
//! the phone wrote it, in `DIR/contacts.vcf`, `DIR/calendar.vcs` and `DIR/notes.txt`.

use std::path::Path;

use ngfxe_app_model::sync;
use ngfxe_emu_proto::api::Command;
use ngfxe_emu_proto::payload::{SyncCounts, SyncEntry, SyncReport, SyncStage, SyncStore};
use ngfxe_emu_session::Session;
use ngfxe_host::files;

use super::due::Due;
use super::parts;

/// The flags' state through the run.
#[derive(Debug)]
pub(crate) struct Sync {
    /// The entries still to give, by step; at one step, in the order given.
    due: Due,
    /// `--sync-out`'s folder.
    out: Option<String>,
}

/// One `--sync-in` value: its step and its command, or why not.
fn one(v: &str) -> Result<(u64, Command), String> {
    let (step, path) = v
        .split_once(':')
        .ok_or_else(|| format!("--sync-in {v}: want STEP:FILE"))?;
    let at = ngfxe_args::values::step_count(step)
        .ok_or_else(|| format!("--sync-in {v}: {step} is no step count (421080000, 250M, 1.5G)"))?;
    let file = parts::read("--sync-in", path, sync::FILES_MAX)?;
    let entries = sync::entries(&[file], true).map_err(|why| format!("--sync-in {v}: {why}"))?;
    Ok((at, Command::SyncIn { entries, again: false }))
}

/// The flags read (their files too), or why not; `None` when none is given.
pub(crate) fn parse(values: &[String], out: Option<&String>) -> Result<Option<Box<Sync>>, String> {
    if values.is_empty() && out.is_none() {
        return Ok(None);
    }
    let due = values.iter().map(|v| one(v)).collect::<Result<Vec<_>, _>>()?;
    Ok(Some(Box::new(Sync {
        due: Due::new(due),
        out: out.cloned(),
    })))
}

impl Sync {
    /// The step the next entries are given at, after `now` (a slice ends there).
    pub(crate) fn next(&self, now: u64) -> Option<u64> {
        self.due.next(now)
    }

    /// The entries due by now, given to the session.
    pub(crate) fn give(&mut self, s: &mut Session) {
        self.due.give(s);
    }

    /// What the service tells: once a synchronisation has ended, the entries saved under `--sync-out`; its line (or why
    /// they were not).
    pub(crate) fn told(&self, r: &SyncReport) -> Option<String> {
        let ended = !matches!(r.stage, SyncStage::None | SyncStage::Running);
        let (dir, entries) = (self.out.as_ref()?, r.entries.as_ref().filter(|_| ended)?);
        if std::fs::create_dir_all(dir).is_err() {
            return Some(format!("ngfxe run: sync: cannot create {dir}"));
        }
        for (name, kind, end) in [
            ("contacts.vcf", "text/x-vcard", ""),
            ("calendar.vcs", "text/x-vcalendar", ""),
            ("notes.txt", "text/plain", "\r\n\r\n"),
        ] {
            let path = Path::new(dir).join(name);
            if files::write(&path.to_string_lossy(), &of(entries, kind, end)).is_err() {
                return Some(format!("ngfxe run: sync: cannot write {}", path.display()));
            }
        }
        let each: Vec<String> = r.counts.iter().map(count).collect();
        Some(format!(
            "ngfxe run: sync: {} entries saved in {dir} ({})",
            entries.len(),
            each.join("; ")
        ))
    }
}

/// The octets of the entries of media type `kind`, one after the other, each with `end` after it.
fn of(entries: &[SyncEntry], kind: &str, end: &str) -> Vec<u8> {
    let of = entries.iter().filter(|e| e.content_type.eq_ignore_ascii_case(kind));
    of.flat_map(|e| e.data.iter().copied().chain(end.bytes())).collect()
}

fn count(c: &SyncCounts) -> String {
    let store = match c.store {
        SyncStore::Contacts => "contacts",
        SyncStore::Calendar => "calendar",
        SyncStore::Notes => "notes",
    };
    format!(
        "{store}: from the phone {} new, {} changed, {} deleted, to it {}",
        c.added, c.changed, c.deleted, c.sent
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_that_is_missing_or_a_value_without_a_step_is_refused() {
        assert!(one("Ann.vcf").unwrap_err().contains("want STEP:FILE"));
        assert!(one("x:Ann.vcf").unwrap_err().contains("no step count"));
        assert!(one("1M:no/such.vcf").unwrap_err().contains("cannot open"));
    }

    #[test]
    fn nothing_is_saved_before_a_synchronisation_has_ended() {
        let s = Sync {
            due: Due::new(Vec::new()),
            out: Some(String::from("no/such/folder")),
        };
        let report = |stage, entries| SyncReport {
            stage,
            counts: Vec::new(),
            entries,
            unsure: Vec::new(),
            refused: Vec::new(),
            short: false,
        };
        assert_eq!(s.told(&report(SyncStage::None, Some(Vec::new()))), None);
        assert_eq!(s.told(&report(SyncStage::Running, None)), None);
        assert_eq!(
            count(&SyncCounts {
                store: SyncStore::Contacts,
                added: 2,
                changed: 1,
                deleted: 0,
                sent: 3,
                refused: 0
            }),
            "contacts: from the phone 2 new, 1 changed, 0 deleted, to it 3"
        );
    }
}
