// SPDX-License-Identifier: MPL-2.0

//! A log played again: where a frontend gives each record back (the inverse of where [`super`] logs it), and what a
//! replaying session's header must share with the log's. Each record's command is given again at the top of the step
//! that lands it in the record's slot:
//!
//! | Record | Logged at | Given again at the top of |
//! |---|---|---|
//! | a key, a hold, a plug, a sensor, a position, a touch | the step whose item 17a applied it | the step before (the command's slot is the next step's item 17) |
//! | an SMS, a call, a hang-up, the operator's settings | when given, keyed by the network pump's point that takes it (a multiple of 4,096) | where the replay stands, or the pump's previous point if that is later |
//! | a screenshot, a save, link bytes, a link opened | the step at whose top it was given | the same step |
//! | a load | the step at whose top it was given; the loaded file's SHA-256 | the same step, the file found by its SHA-256 |
//! | a live input (a camera frame, microphone sound) | the step at whose top it was applied, once the machine took it in (a frame: once the camera read it); its SHA-256 | the same step, found by its SHA-256 |
//!
//! The records are given again in the log's order, each once the run has reached its step. A load starts a new
//! epoch; the records after it carry it. Supplies ([`is_live`]) are given by their keys `(epoch, step)` among the
//! rest: a frame's record can follow later steps'. The frontend finds the files a load or a live input names;
//! everything here is pure.

use alloc::format;
use alloc::string::String;

use ngfxe_emu_proto::api::{BlobKind, Command, ReplayEntry, ReplayHeader, ReplayRecord};
use ngfxe_emu_script::net::{PUMP, next_pump};

/// Whether the record is a supply (a live camera frame or microphone sound the logged session took in, or a built-in
/// sound), given back by its key.
#[must_use]
pub fn is_live(r: &ReplayRecord) -> bool {
    matches!(r.entry, ReplayEntry::Supply { .. })
}

/// Whether the record is the network's (its slot is the pump's next point from the step it is given at).
#[must_use]
pub fn is_network(r: &ReplayRecord) -> bool {
    matches!(
        r.entry,
        ReplayEntry::Command(
            Command::SmsIn { .. }
                | Command::CallIn { .. }
                | Command::Hangup
                | Command::HangupOf { .. }
                | Command::SettingsIn { .. }
                | Command::ServiceIn { .. }
                | Command::BroadcastIn { .. }
                | Command::PortIn { .. }
                | Command::SmartIn { .. }
                | Command::FlashIn { .. }
                | Command::PositionIn { .. }
                | Command::TimeIn { .. }
        )
    )
}

/// The step at whose top the record's command is given again, the replay standing at `now` (the module's table);
/// `None` when no step from `now` on lands it in its slot (the log is out of order).
#[must_use]
pub fn issue_step(r: &ReplayRecord, now: u64) -> Option<u64> {
    let at = match &r.entry {
        ReplayEntry::Command(
            Command::Key { .. }
            | Command::Hold { .. }
            | Command::Plug { .. }
            | Command::Sensor { .. }
            | Command::Pose(_)
            | Command::Pointer { .. },
        ) => r.step.checked_sub(1)?,
        // any step from the pump's previous point to the one before the record's lands it at the record's
        _ if is_network(r) => now.max(r.step.saturating_sub(PUMP)),
        _ => r.step,
    };
    let lands = !is_network(r) || next_pump(at.saturating_add(1)) == r.step;
    (at >= now && lands).then_some(at)
}

/// The command a record gives again; `None` for a load (the frontend finds its bytes by their SHA-256) and for a
/// supplied input (given back by its key: [`is_live`]).
#[must_use]
pub fn command(r: &ReplayRecord) -> Option<Command> {
    match &r.entry {
        ReplayEntry::Command(c) => Some(c.clone()),
        ReplayEntry::Load { .. } | ReplayEntry::Supply { .. } => None,
    }
}

/// What differs between the log's header and the session's (the same inputs make the same header): `None` when the
/// session starts from what the logged one did. A log that names an earlier set of the built-in sounds which this set
/// holds unchanged (`ngfxe_sounds::EXTENDS`: only additions) has the same sounds: each it was given is here by its
/// SHA-256.
#[must_use]
pub fn header_difference(logged: &ReplayHeader, now: &ReplayHeader) -> Option<String> {
    // the machine behaviour first: another machine could not replay it faithfully
    if let (Some(n), Some(m)) = (logged.machine_behaviour, now.machine_behaviour)
        && n != m
    {
        return Some(format!("recorded with machine behaviour {n}, this machine is {m}"));
    }
    if logged.start_media.first() != now.start_media.first() {
        return Some(String::from(
            "the image is not the logged session's (its SHA-256 differs)",
        ));
    }
    // a die's other media, beside the image by their slots
    if logged.start_media != now.start_media {
        for (slot, h) in logged.start_media.iter().skip(1) {
            match now.start_media.iter().find(|(s, _)| s == slot) {
                Some((_, h2)) if h2 == h => {}
                Some(_) => {
                    return Some(format!(
                        "the medium {} beside the image is not the logged session's (its SHA-256 differs)",
                        slot.0
                    ));
                }
                None => {
                    return Some(format!(
                        "the logged session had the medium {} beside its image and this one has none",
                        slot.0
                    ));
                }
            }
        }
        let extra = now
            .start_media
            .iter()
            .skip(1)
            .find(|(s, _)| !logged.start_media.iter().any(|(l, _)| l == s));
        return Some(match extra {
            Some((slot, _)) => format!(
                "this session has the medium {} beside its image and the logged one had none",
                slot.0
            ),
            None => String::from("the start media are not the logged session's"),
        });
    }
    if logged.blobs != now.blobs {
        for (k, h) in &logged.blobs {
            match now.blobs.iter().find(|(k2, _)| k2 == k) {
                Some((_, h2)) if h2 == h || (*k == BlobKind::Sounds && extended(h, h2)) => {}
                Some(_) => {
                    return Some(format!(
                        "the {k:?} input is not the logged session's (its SHA-256 differs)"
                    ));
                }
                None => return Some(format!("the logged session had a {k:?} input and this one has none")),
            }
        }
        if now.blobs.len() != logged.blobs.len()
            || now.blobs.iter().any(|(k, _)| !logged.blobs.iter().any(|(l, _)| l == k))
        {
            return Some(String::from("this session has an input the logged one did not"));
        }
    }
    if logged.rtc != now.rtc {
        return Some(String::from("the RTC state is not the logged session's"));
    }
    None
}

/// Whether a log that names the sound set `logged` replays with this session's set `now`: this build's set, which
/// holds `logged` unchanged ([`ngfxe_sounds::EXTENDS`]).
fn extended(logged: &[u8; 32], now: &[u8; 32]) -> bool {
    *now == ngfxe_sounds::SET_SHA256 && ngfxe_sounds::EXTENDS.contains(logged)
}

/// The warning a replay of a log that records no machine behaviour gives: it replays, unchecked.
#[must_use]
pub fn behaviour_unchecked(logged: &ReplayHeader, now: &ReplayHeader) -> Option<String> {
    match (logged.machine_behaviour, now.machine_behaviour) {
        (None, Some(m)) => Some(format!(
            "the log records no machine behaviour: it cannot be checked against this machine's \
             ({m})"
        )),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use ngfxe_emu_proto::common::KeyId;
    use ngfxe_emu_proto::options::SessionOptions;

    use super::*;

    fn header(machine_behaviour: Option<u32>) -> ReplayHeader {
        ReplayHeader {
            headset_jack: false,
            options: SessionOptions::default(),
            start_media: Vec::new(),
            rtc: None,
            blobs: Vec::new(),
            machine_behaviour,
        }
    }

    fn record(step: u64, entry: ReplayEntry) -> ReplayRecord {
        ReplayRecord { epoch: 0, step, entry }
    }

    /// A log of another machine behaviour is refused by name; one that records none replays with a warning; the same
    /// behaviour says nothing.
    #[test]
    fn the_machine_behaviour_is_checked_when_the_log_records_it() {
        let now = header(Some(2));
        assert_eq!(
            header_difference(&header(Some(1)), &now).as_deref(),
            Some("recorded with machine behaviour 1, this machine is 2")
        );
        assert_eq!(header_difference(&header(Some(2)), &now), None);
        assert_eq!(behaviour_unchecked(&header(Some(2)), &now), None);
        assert_eq!(header_difference(&header(None), &now), None, "not refused");
        assert_eq!(
            behaviour_unchecked(&header(None), &now).as_deref(),
            Some(
                "the log records no machine behaviour: it cannot be checked against this \
                 machine's (2)"
            )
        );
    }

    /// A log that names an earlier set of the built-in sounds this one holds unchanged (`ngfxe_sounds::EXTENDS`)
    /// replays; a log of another set is refused by name, and so is a log of this set in a session of an earlier one (an
    /// older build's) and a session with an input the log had not.
    #[test]
    fn a_log_of_an_earlier_sound_set_this_one_extends_replays() {
        let with = |set: [u8; 32]| ReplayHeader {
            blobs: alloc::vec![(BlobKind::Sounds, set)],
            ..header(None)
        };
        let now = with(ngfxe_sounds::SET_SHA256);
        assert_eq!(header_difference(&with(ngfxe_sounds::SET_SHA256), &now), None);
        for earlier in ngfxe_sounds::EXTENDS {
            assert_eq!(
                header_difference(&with(*earlier), &now),
                None,
                "an earlier set this one extends"
            );
            assert_eq!(
                header_difference(&now, &with(*earlier)).as_deref(),
                Some("the Sounds input is not the logged session's (its SHA-256 differs)"),
                "a log of this set where the session has an earlier one"
            );
        }
        assert_eq!(
            header_difference(&with([0x5A; 32]), &now).as_deref(),
            Some("the Sounds input is not the logged session's (its SHA-256 differs)")
        );
        let mut more = with(ngfxe_sounds::SET_SHA256);
        more.blobs.push((BlobKind::Image, [1; 32]));
        assert_eq!(
            header_difference(&now, &more).as_deref(),
            Some("this session has an input the logged one did not")
        );
    }

    /// A key goes back a step before its slot; the network's command anywhere from the pump's previous point that
    /// still lands it on its point; the rest at their own step; none behind where the replay stands.
    #[test]
    fn each_record_lands_in_its_slot() {
        let key = record(
            100,
            ReplayEntry::Command(Command::Key {
                key: KeyId(1),
                down: true,
            }),
        );
        assert_eq!(issue_step(&key, 0), Some(99));
        assert_eq!(issue_step(&key, 100), None, "the replay stands past its slot");
        let hangup = record(2 * PUMP, ReplayEntry::Command(Command::Hangup));
        assert!(is_network(&hangup));
        assert_eq!(issue_step(&hangup, 0), Some(PUMP), "the pump's previous point");
        assert_eq!(issue_step(&hangup, PUMP + 7), Some(PUMP + 7), "where the replay stands");
        assert_eq!(
            issue_step(&hangup, 2 * PUMP),
            None,
            "the pump's next point is the one after"
        );
        let shot = record(50, ReplayEntry::Command(Command::Screenshot));
        assert_eq!(issue_step(&shot, 50), Some(50));
        assert_eq!(issue_step(&shot, 51), None);
        let load = record(50, ReplayEntry::Load { sha256: [0; 32] });
        assert_eq!(command(&load), None);
        assert!(!is_live(&load));
        assert_eq!(command(&shot), Some(Command::Screenshot));
    }
}
