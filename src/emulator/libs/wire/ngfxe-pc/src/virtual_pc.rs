// SPDX-License-Identifier: MPL-2.0

//! What both hosts of the virtual PC share, native and in the browser, so a job's bytes and its lines in the phone's
//! log are the same in both (`docs/architecture/apps.md#content-install`).

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::job::{Ask, Outcome, Transport, Update};

/// The seed of the virtual PC's infrared station addresses ([`crate::Pc::new`] derives each job's): fixed, so a run's
/// bytes are the same every time, natively and in the browser.
pub const SEED: u64 = 0x0007_C10A;

/// Why a job talking to the phone stops when the phone goes back to a snapshot: what it sent is lost.
pub const RESTORED: &str = "the phone went back to a snapshot";

/// The tenths of a job's content the phone has taken, 0 to 10: `done` octets of `total`.
#[must_use]
pub fn tenth(done: u64, total: u64) -> u64 {
    done.saturating_mul(10) / total.max(1)
}

/// The phone's log line for `u`, an update of a job on the `on` link, with the machine at `steps`
/// (`PC        step N FBUS job #1: …`).
#[must_use]
pub fn line(steps: u64, on: Transport, u: &Update) -> String {
    let on = on.name();
    match u {
        Update::Queued { id, what } => format!("PC        step {steps} {on} job {id} queued: {what}"),
        Update::Started { id, what } => format!("PC        step {steps} {on} job {id}: {what}"),
        Update::Note { id, text } => format!("PC        step {steps} {on} job {id}: {text}"),
        Update::Progress { id, done, total } => format!(
            "PC        step {steps} {on} job {id}: {} % ({done} of {total} bytes taken)",
            tenth(*done, *total) * 10
        ),
        Update::Counted { id, done, total } => format!("PC        step {steps} {on} job {id}: {done} of {total}"),
        Update::Asks { id, what } => match what {
            Some(Ask::Accept) => {
                format!("PC        step {steps} {on} job {id}: the phone may ask to let the PC connect")
            }
            Some(Ask::Code(code)) => {
                format!("PC        step {steps} {on} job {id}: the phone may ask for the code {code}")
            }
            None => format!("PC        step {steps} {on} job {id}: the phone goes on"),
        },
        Update::Service { id, service } => format!("PC        step {steps} {on} job {id}: {service:?}"),
        Update::Bluetooth(e) => format!("PC        step {steps} {on}: {e}"),
        Update::Arrival(a) => format!("PC        step {steps} {on}: {a}"),
        Update::Headset(e) => format!("PC        step {steps} {on}, headset: {e}"),
        // a file's bytes are not for the log
        Update::Finished {
            id,
            result: Ok(Outcome::Files(answers)),
        } => {
            let each: Vec<String> = answers.iter().map(ToString::to_string).collect();
            format!("PC        step {steps} {on} job {id} done: {}", each.join("; "))
        }
        Update::Finished { id, result: Ok(o) } => format!("PC        step {steps} {on} job {id} done: {o:?}"),
        Update::Finished { id, result: Err(e) } => format!("PC        step {steps} {on} job {id} failed: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;
    use crate::job::{Arrival, JobError, JobId};

    #[test]
    fn a_jobs_updates_in_the_logs_words() {
        let id = JobId(3);
        let say = |u: Update| line(7, Transport::Fbus, &u);
        assert_eq!(
            say(Update::Queued {
                id,
                what: String::from("read the Inbox")
            }),
            "PC        step 7 FBUS job #3 queued: read the Inbox"
        );
        assert_eq!(
            line(
                9,
                Transport::Irda,
                &Update::Started {
                    id,
                    what: String::from("find the phone over infrared")
                }
            ),
            "PC        step 9 IrDA job #3: find the phone over infrared"
        );
        assert_eq!(
            say(Update::Note {
                id,
                text: String::from("connected")
            }),
            "PC        step 7 FBUS job #3: connected"
        );
        assert_eq!(
            say(Update::Progress {
                id,
                done: 149,
                total: 1_000
            }),
            "PC        step 7 FBUS job #3: 10 % (149 of 1000 bytes taken)"
        );
        assert_eq!(
            say(Update::Finished {
                id,
                result: Err(JobError::Stopped(String::from(RESTORED)))
            }),
            "PC        step 7 FBUS job #3 failed: the phone went back to a snapshot"
        );
    }

    #[test]
    fn a_file_from_the_phone_in_the_logs_words() {
        let say = |a: Arrival| line(7, Transport::Irda, &Update::Arrival(a));
        let name = String::from("Image001.jpg");
        let coming = |total| Arrival::Coming {
            name: String::from("Image001.jpg"),
            done: 8_000,
            total,
        };
        assert_eq!(
            say(coming(Some(20_000))),
            "PC        step 7 IrDA: receiving 'Image001.jpg': 8000 of 20000 bytes"
        );
        assert_eq!(
            say(coming(None)),
            "PC        step 7 IrDA: receiving 'Image001.jpg': 8000 bytes"
        );
        assert_eq!(
            say(Arrival::Arrived {
                name: name.clone(),
                mime: None,
                bytes: vec![0; 20_000]
            }),
            "PC        step 7 IrDA: received 'Image001.jpg' (20000 bytes)"
        );
        assert_eq!(
            say(Arrival::Broken {
                name,
                why: String::from(RESTORED)
            }),
            "PC        step 7 IrDA: 'Image001.jpg' did not come whole: the phone went back to a snapshot"
        );
    }

    #[test]
    fn a_tenth_is_counted_whole() {
        assert_eq!(tenth(0, 0), 0);
        assert_eq!(tenth(99, 1_000), 0);
        assert_eq!(tenth(100, 1_000), 1);
        assert_eq!(tenth(1_000, 1_000), 10);
    }
}
