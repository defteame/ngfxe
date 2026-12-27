// SPDX-License-Identifier: MPL-2.0

//! `ngfxe run --bluetooth STEP:WHAT`: ngfxe's own PC with its Bluetooth on beside the phone, the virtual PC on the link
//! around the phone's controller (`ngfxe_hostlink::virtual_pc`). Each is given at its step exactly (a slice ends there),
//! one after the other where the steps have passed, and each of its steps is a line, printed even with `--quiet`. What
//! the phone sends, and what `read=` brings, is kept in `--bluetooth-out`'s folder.
//!
//! Exit 1 when one of them failed, 4 when the run ended before they were done.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use ngfxe_emu_proto::common::LinkId;
use ngfxe_emu_session::Session;
use ngfxe_host::files::{process_tmp, write_atomic};
use ngfxe_hostlink::virtual_pc::bluetooth::headset::VOLUME_MAX;
use ngfxe_hostlink::virtual_pc::files::{self, FileAnswer, FileStep, Service};
use ngfxe_hostlink::virtual_pc::{self, Arrival, Job, JobId, Outcome, Transport, Update};
use ngfxe_hostlink::{FarEnd, Links, TcpEndpoint};

use crate::exit;

/// How long a job looks for the phone.
const LOOK: Duration = Duration::from_secs(30);
/// The largest file `push=` and `write=` read, and `read=` fetches: a memory card's worth of those years.
const FILE_MAX: u64 = 64 << 20;
/// The largest OBEX packet the PC offers.
const PACKET: usize = 0x2000;

/// What is done at the headset.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Headset {
    /// In the phone's reach, or out of it.
    There(bool),
    /// Its button.
    Press,
    /// Its volume.
    Volume(u8),
}

/// One of the flag's values.
#[derive(Clone, Debug, PartialEq, Eq)]
enum What {
    /// In the phone's reach, no more.
    Near,
    Headset(Headset),
    Job(Job),
}

/// Work on the phone's files by its PC Suite service.
fn with_files(step: FileStep) -> What {
    What::Job(Job::Files {
        on: Transport::Bluetooth,
        service: Service::PcSuite,
        steps: vec![step],
        obex_max: PACKET,
        timeout: LOOK,
    })
}

/// A file's name and bytes.
fn file(path: &str) -> Result<(String, Vec<u8>), String> {
    let bytes = ngfxe_host::files::read(path, Some(FILE_MAX)).map_err(|_| format!("cannot read {path}"))?;
    let name = Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned());
    Ok((name.ok_or_else(|| format!("{path} is no file"))?, bytes))
}

/// One value of the flag: its step and what it asks, or why not.
fn one(v: &str) -> Result<(u64, What), String> {
    let (step, what) = v
        .split_once(':')
        .ok_or_else(|| String::from("want STEP:WHAT (250M:push=game.sis)"))?;
    let at = ngfxe_args::values::step_count(step)
        .ok_or_else(|| format!("{step} is no step count (421080000, 250M, 1.5G)"))?;
    let (word, value) = what.split_once('=').map_or((what, None), |(w, v)| (w, Some(v)));
    let path = || {
        value
            .map(String::from)
            .filter(|p| !p.is_empty())
            .ok_or_else(|| format!("{word}= wants a path"))
    };
    let what = match word {
        "near" => What::Near,
        "headset" => What::Headset(Headset::There(true)),
        "headset-off" => What::Headset(Headset::There(false)),
        "press" => What::Headset(Headset::Press),
        "volume" => {
            let n = value.and_then(|v| v.parse().ok()).filter(|n| *n <= VOLUME_MAX);
            What::Headset(Headset::Volume(n.ok_or("volume= wants 0 to 15")?))
        }
        "find" => What::Job(Job::Find { timeout: LOOK }),
        "services" => What::Job(Job::Services { timeout: LOOK }),
        "pair" => What::Job(Job::Pair { timeout: LOOK }),
        "push" => {
            let (name, data) = file(&path()?)?;
            What::Job(Job::ObexPush {
                on: Transport::Bluetooth,
                name,
                mime: None,
                data,
                obex_max: PACKET,
                timeout: LOOK,
            })
        }
        "drives" => with_files(FileStep::Drives),
        "list" => with_files(FileStep::List { path: path()? }),
        "read" => with_files(FileStep::Read {
            path: path()?,
            limit: FILE_MAX as usize,
        }),
        "delete" => with_files(FileStep::Delete { path: path()? }),
        "open" => with_files(FileStep::Open { path: path()? }),
        "write" => {
            let both = path()?;
            let (from, folder) = both
                .rsplit_once('=')
                .ok_or_else(|| String::from("write= wants FILE=FOLDER"))?;
            let (name, data) = file(from)?;
            with_files(FileStep::Write {
                path: format!("{}\\{name}", folder.trim_end_matches(['/', '\\'])),
                data,
                make: true,
                replace: false,
                modified: None,
            })
        }
        _ => {
            return Err(format!(
                "{word} is none of near, find, services, pair, push, drives, list, read, write, delete, open, headset, \
                 headset-off, press, volume"
            ));
        }
    };
    Ok((at, what))
}

/// The PC in the phone's reach, and what is still to do.
pub(crate) struct Air {
    /// What is still to give, by step.
    due: Vec<(u64, What)>,
    /// The folder for what comes from the phone.
    out: Option<PathBuf>,
    /// The jobs under way; for one that reads, the file's name.
    jobs: BTreeMap<JobId, Option<String>>,
    failed: usize,
    done: usize,
    ups: Vec<(LinkId, Update)>,
}

/// The flags read, or why not; `None` when none is given.
pub(crate) fn parse(values: &[String], out: Option<&str>) -> Result<Option<Box<Air>>, String> {
    if values.is_empty() {
        return Ok(None);
    }
    let mut due = Vec::new();
    for v in values {
        due.push(one(v).map_err(|why| format!("--bluetooth {v}: {why}"))?);
    }
    // by step; at one step, the order given
    due.sort_by_key(|(at, _)| *at);
    Ok(Some(Box::new(Air {
        due,
        out: out.map(PathBuf::from),
        jobs: BTreeMap::new(),
        failed: 0,
        done: 0,
        ups: Vec::new(),
    })))
}

/// `name` as a file of `dir` that is not there yet: its characters a file system would take for a path left out, a number
/// before its extension where it is taken.
pub(super) fn place(dir: &Path, name: &str) -> PathBuf {
    let name: String = name
        .chars()
        .map(|c| {
            if c.is_control() || "/\\:*?\"<>|".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let name = match name.trim_matches(['.', ' ']) {
        "" => "object.bin",
        n => n,
    };
    let first = dir.join(name);
    let (stem, ext) = name.rsplit_once('.').map_or((name, None), |(s, e)| (s, Some(e)));
    let numbered = |k: u32| match ext {
        Some(e) => dir.join(format!("{stem} ({k}).{e}")),
        None => dir.join(format!("{stem} ({k})")),
    };
    std::iter::once(first)
        .chain((2..).map(numbered))
        .find(|p| p.symlink_metadata().is_err())
        .unwrap_or_else(|| dir.join("object.bin"))
}

/// Writes a file a person keeps, whole or not at all, and its folder with it.
pub(super) fn write(at: &Path, bytes: &[u8]) -> std::io::Result<()> {
    write_atomic(at, &process_tmp(at), bytes).map_err(|e| e.error)
}

/// Does `what` at the headset, or why not.
fn at_headset(links: &mut Links<FarEnd<TcpEndpoint>>, what: Headset) -> Result<(), String> {
    let pc = links.air().ok_or("the Bluetooth link is not open")?;
    if let Headset::There(there) = what {
        pc.set_headset(there);
        return Ok(());
    }
    let h = pc.headset().ok_or("no headset is there (headset comes first)")?;
    let done = match what {
        Headset::Volume(n) => h.turn_speaker(n),
        _ => h.press(),
    };
    if done {
        Ok(())
    } else {
        Err(String::from("the phone is not connected to the headset"))
    }
}

impl Air {
    /// Keeps `bytes` as `name`; the words for it.
    fn keep(&self, name: &str, bytes: &[u8]) -> String {
        let Some(dir) = &self.out else {
            return format!("{name} is not kept (--bluetooth-out DIR keeps it)");
        };
        let at = place(dir, name);
        match write(&at, bytes) {
            Ok(()) => format!("kept as {}", at.display()),
            Err(e) => format!("cannot be kept as {}: {e}", at.display()),
        }
    }

    /// After a slice: what is due given to the PC, and what became of the rest; the lines to print.
    pub(crate) fn after_slice(
        &mut self,
        s: &mut Session,
        links: &mut Links<FarEnd<TcpEndpoint>>,
        out: &mut Vec<String>,
    ) {
        let steps = s.steps();
        while self.due.first().is_some_and(|(at, _)| *at <= steps) {
            let (_, what) = self.due.remove(0);
            let given = match what {
                What::Near => virtual_pc::near(s, links),
                What::Headset(h) => virtual_pc::near(s, links).and_then(|()| at_headset(links, h)),
                What::Job(job) => {
                    let reads = match &job {
                        Job::Files { steps, .. } => match steps.first() {
                            Some(FileStep::Read { path, .. }) => Some(String::from(files::split(path).1)),
                            _ => None,
                        },
                        _ => None,
                    };
                    virtual_pc::queue(s, links, job).map(|(id, _)| {
                        self.jobs.insert(id, reads);
                    })
                }
            };
            if let Err(why) = given {
                self.failed += 1;
                out.push(format!("bluetooth step {steps} {why}"));
            }
        }
        let mut ups = core::mem::take(&mut self.ups);
        links.updates_of(LinkId::BT, &mut ups);
        for (_, u) in &ups {
            out.push(virtual_pc::line(steps, Transport::Bluetooth, u));
            match u {
                Update::Arrival(Arrival::Arrived { name, bytes, .. }) => {
                    out.push(format!("bluetooth step {steps} {}", self.keep(name, bytes)));
                }
                Update::Finished { id, result } => {
                    let reads = self.jobs.remove(id).flatten();
                    let answers = match result {
                        Ok(Outcome::Files(a)) => a.as_slice(),
                        _ => &[],
                    };
                    let refused = |a: &FileAnswer| {
                        !matches!(
                            a,
                            FileAnswer::Drives(_) | FileAnswer::Entries(_) | FileAnswer::Bytes(_) | FileAnswer::Done
                        )
                    };
                    if result.is_err() || answers.iter().any(refused) {
                        self.failed += 1;
                    } else {
                        self.done += 1;
                    }
                    if let (Some(name), [FileAnswer::Bytes(b)]) = (reads, answers) {
                        out.push(format!("bluetooth step {steps} {}", self.keep(&name, b)));
                    }
                }
                _ => {}
            }
        }
        ups.clear();
        self.ups = ups;
    }

    /// The step the next one is given at, after `now`.
    pub(crate) fn due(&self, now: u64) -> Option<u64> {
        self.due.iter().map(|(at, _)| *at).find(|&at| at > now)
    }

    /// The end: a summary line, and the exit it asks (0 all done; 1 one failed; 4 some not done).
    pub(crate) fn summary(&self) -> (String, u8) {
        let open = self.due.len() + self.jobs.len();
        let mut line = format!("bluetooth {} done, {} failed", self.done, self.failed);
        if open > 0 {
            line.push_str(&format!(", {open} not done when the run ended"));
        }
        let code = match (self.failed, open) {
            (0, 0) => exit::OK,
            (0, _) => exit::PARTIAL,
            _ => exit::FAILURE,
        };
        (line, code)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_flag_is_read_in_step_order() {
        let v = ["2G:list=E:\\Images", "1G:near", "2G:drives"].map(String::from);
        let a = parse(&v, None).unwrap().unwrap();
        assert_eq!(
            a.due.iter().map(|(at, _)| at / 1_000_000_000).collect::<Vec<_>>(),
            [1, 2, 2]
        );
        assert_eq!(a.due[0].1, What::Near);
        let list = FileStep::List {
            path: String::from("E:\\Images"),
        };
        assert_eq!(a.due[1].1, with_files(list));
        assert_eq!(
            (a.due(0), a.due(1_000_000_000)),
            (Some(1_000_000_000), Some(2_000_000_000))
        );
        assert_eq!(a.summary().1, exit::PARTIAL);
        for bad in [
            "near",
            "x:near",
            "1G:far",
            "1G:list=",
            "1G:write=a.jpg",
            "1G:push=no/such/file.jar",
            "1G:volume=16",
        ] {
            assert!(parse(&[String::from(bad)], None).is_err(), "{bad}");
        }
        assert!(parse(&[], None).unwrap().is_none());
    }

    #[test]
    fn a_name_from_the_phone_stays_in_the_folder() {
        let d = ngfxe_testkit::scratch::TempDir::new("cli-bluetooth").unwrap();
        assert_eq!(place(d.path(), "..\\..\\a.jpg"), d.path().join("_.._a.jpg"));
        assert_eq!(place(d.path(), ".."), d.path().join("object.bin"));
        write(&d.path().join("a.jpg"), b"1").unwrap();
        assert_eq!(place(d.path(), "a.jpg"), d.path().join("a (2).jpg"));
    }
}
