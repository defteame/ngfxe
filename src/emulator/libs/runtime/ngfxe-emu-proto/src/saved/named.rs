// SPDX-License-Identifier: MPL-2.0

//! The options a replay log holds by name, in the last field of format 23: a list of names, each with its value in
//! postcard. An option added after format 21 needs no place in the header and no new format, only a row in [`NAMED`].
//!
//! A log names only what differs from the run every log before the option had, so a session that uses none of them
//! keeps its older format, byte for byte, and a log that does not name an option ran without it. A log with a name this
//! build does not know is refused by that name ([`ProtoError::UnknownOption`]).
//!
//! To add an option:
//! 1. Give it a field in [`SessionOptions`] that the header's formats leave out: beside the cell's `time` for one of the
//!    network's (`CellWire`'s conversion then has to say what an earlier log ran with), `#[serde(skip)]` elsewhere, with
//!    a [`Default`] that is what an earlier log ran with.
//! 2. Add its row to [`NAMED`]. The name is the option's group and its word (`net.time`), and stays once released.
//!
//! A new kind of record ([`crate::api::Command`], [`crate::api::ReplayEntry`]) needs an option of its own here, on in
//! every session that may write one: a build that does not know the record then refuses the log at its start.

use alloc::string::String;
use alloc::vec::Vec;

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::ProtoError;
use crate::options::{PdchSlots, SessionOptions};

/// Format 23's last field: each named option with its value in postcard, in the names' order.
pub(super) type Entries = Vec<(String, Vec<u8>)>;

/// An option a log holds by name.
pub(super) struct Named {
    /// Its name in the log.
    name: &'static str,
    /// Its value in postcard, or `None` where it is what every log before the option ran with.
    get: fn(&SessionOptions) -> Option<Vec<u8>>,
    /// Sets it from those bytes. `None`: they are not a value of it.
    set: fn(&mut SessionOptions, &[u8]) -> Option<()>,
}

/// The options with a name, in any order.
pub(super) const NAMED: &[Named] = &[
    // the subscriber's services: its session may hold `Command::HangupOf`
    Named {
        name: "net.services",
        get: |o| o.net.cell.services.then(|| put(&true)).flatten(),
        set: |o, value| {
            o.net.cell.services = take(value)?;
            Some(())
        },
    },
    // the operator's push server: its session may hold `Command::ServiceIn`, `PortIn`, `SmartIn` and `FlashIn`
    Named {
        name: "net.push",
        get: |o| o.net.cell.push.then(|| put(&true)).flatten(),
        set: |o, b| {
            o.net.cell.push = take(b)?;
            Some(())
        },
    },
    // cell broadcast: its session may hold `Command::BroadcastIn`
    Named {
        name: "net.broadcast",
        get: |o| o.net.cell.broadcast.then(|| put(&true)).flatten(),
        set: |o, b| {
            o.net.cell.broadcast = take(b)?;
            Some(())
        },
    },
    // the operator's mail service: every earlier log ran without it
    Named {
        name: "net.mail",
        get: |o| o.net.cell.mail.then(|| put(&true)).flatten(),
        set: |o, b| {
            o.net.cell.mail = take(b)?;
            Some(())
        },
    },
    // the timeslots of packet data (`--net slots=`); one before
    Named {
        name: "net.slots",
        get: |o| {
            let slots = o.net.cell.air.slots;
            (slots != PdchSlots::One).then(|| put(&slots)).flatten()
        },
        set: |o, b| {
            o.net.cell.air.slots = take(b)?;
            Some(())
        },
    },
    // a board that takes a USB cable: its session may hold the cable's `Command::Plug`
    Named {
        name: "board.usb-cable",
        get: |o| o.board.usb_cable.then(|| put(&true)).flatten(),
        set: |o, b| {
            o.board.usb_cable = take(b)?;
            Some(())
        },
    },
    // a board that takes the stereo headset, likewise
    Named {
        name: "board.stereo-headset",
        get: |o| o.board.stereo_headset.then(|| put(&true)).flatten(),
        set: |o, b| {
            o.board.stereo_headset = take(b)?;
            Some(())
        },
    },
    // the operator's Sync service, likewise
    Named {
        name: "net.sync",
        get: |o| o.net.cell.sync.then(|| put(&true)).flatten(),
        set: |o, b| {
            o.net.cell.sync = take(b)?;
            Some(())
        },
    },
    // the phone's mailbox kept by the host: its session may hold `Command::MailboxBack`
    Named {
        name: "net.mailbox",
        get: |o| o.net.cell.mailbox.then(|| put(&true)).flatten(),
        set: |o, b| {
            o.net.cell.mailbox = take(b)?;
            Some(())
        },
    },
    // a phone whose software stops itself restarts; every earlier log's session ended there
    Named {
        name: "run.restarts",
        get: |o| o.run.restarts.then(|| put(&true)).flatten(),
        set: |o, b| {
            o.run.restarts = take(b)?;
            Some(())
        },
    },
    // the network's clock set anew by the host: its session may hold `Command::TimeIn`
    Named {
        name: "net.clock",
        get: |o| o.net.cell.clock_again.then(|| put(&true)).flatten(),
        set: |o, b| {
            o.net.cell.clock_again = take(b)?;
            Some(())
        },
    },
];

/// `value` in postcard, for [`Named::get`].
fn put<T: Serialize>(value: &T) -> Option<Vec<u8>> {
    postcard::to_allocvec(value).ok()
}

/// All of `bytes` as a value, for [`Named::set`].
fn take<T: DeserializeOwned>(bytes: &[u8]) -> Option<T> {
    crate::whole(bytes).ok()
}

/// The entries `rows` have for `o`: empty for a session an earlier format holds.
pub(super) fn entries(rows: &[Named], o: &SessionOptions) -> Entries {
    let mut out: Entries = rows
        .iter()
        .filter_map(|r| Some((String::from(r.name), (r.get)(o)?)))
        .collect();
    out.sort_unstable();
    out
}

/// Sets the options `read` names in `o`, which holds what an earlier log ran with.
///
/// # Errors
/// [`ProtoError::UnknownOption`] for a name `rows` do not have, [`ProtoError::Decode`] for a value that is not one of
/// its option's or a list no writer makes (a name twice or out of order, a value that needs no name): written again, it
/// would not be the same.
pub(super) fn apply(rows: &[Named], o: &mut SessionOptions, read: &Entries) -> Result<(), ProtoError> {
    for (name, value) in read {
        let row = rows
            .iter()
            .find(|r| r.name == name)
            .ok_or_else(|| ProtoError::UnknownOption(name.clone()))?;
        (row.set)(o, value).ok_or(ProtoError::Decode)?;
    }
    if entries(rows, o) == *read {
        Ok(())
    } else {
        Err(ProtoError::Decode)
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;

    /// Two options that have a field, as rows: the names are not in order.
    const ROWS: &[Named] = &[
        Named {
            name: "test.lcd",
            get: |o| o.board.lcd.as_ref().and_then(put),
            set: |o, b| {
                o.board.lcd = Some(take(b)?);
                Some(())
            },
        },
        Named {
            name: "test.gprs",
            get: |o| o.net.cell.gprs.then(|| put(&true)).flatten(),
            set: |o, b| {
                o.net.cell.gprs = take(b)?;
                Some(())
            },
        },
    ];

    fn entry(name: &str, value: &[u8]) -> (String, Vec<u8>) {
        (String::from(name), value.to_vec())
    }

    #[test]
    fn a_name_is_held_only_once() {
        for (k, r) in NAMED.iter().enumerate() {
            assert!(NAMED[..k].iter().all(|q| q.name != r.name), "{}", r.name);
        }
    }

    #[test]
    fn options_are_written_by_name_and_read_back() {
        let before = SessionOptions::default();
        assert_eq!(entries(ROWS, &before), vec![]);
        let mut o = before.clone();
        apply(ROWS, &mut o, &vec![]).expect("no names");
        assert_eq!(o, before);

        o.net.cell.gprs = true;
        o.board.lcd = Some(String::from("ab"));
        let list = entries(ROWS, &o);
        assert_eq!(list, vec![entry("test.gprs", &[1]), entry("test.lcd", b"\x02ab")]);
        let mut back = before;
        apply(ROWS, &mut back, &list).expect("both names");
        assert_eq!(back, o);
    }

    #[test]
    fn a_name_this_build_does_not_know_is_refused_by_name() {
        let list = vec![entry("test.gprs", &[1]), entry("test.newer", &[1])];
        assert_eq!(
            apply(ROWS, &mut SessionOptions::default(), &list),
            Err(ProtoError::UnknownOption(String::from("test.newer")))
        );
    }

    /// The options of a build from before the option `name`.
    fn before(name: &str) -> Vec<Named> {
        let rows: Vec<Named> = NAMED
            .iter()
            .filter(|r| r.name != name)
            .map(|r| Named { ..*r })
            .collect();
        assert_eq!(rows.len() + 1, NAMED.len());
        rows
    }

    /// A build from before the kept mailbox knows the mail service and not the record that puts a mailbox back: it
    /// refuses such a log at its header, by the option's name.
    #[test]
    fn a_build_before_the_kept_mailbox_refuses_its_log_by_name() {
        let name = "net.mailbox";
        let before = before(name);
        let mut o = SessionOptions::default();
        o.net.cell.mail = true;
        let with_mail = entries(NAMED, &o);
        assert_eq!(apply(&before, &mut SessionOptions::default(), &with_mail), Ok(()));
        o.net.cell.mailbox = true;
        let kept = entries(NAMED, &o);
        assert_eq!(kept, vec![entry("net.mail", &[1]), entry(name, &[1])]);
        assert_eq!(
            apply(&before, &mut SessionOptions::default(), &kept),
            Err(ProtoError::UnknownOption(String::from(name)))
        );
    }

    /// A build from before the stereo headset's record knows the USB cable's: it refuses the log of a board that takes
    /// both by the headset's name, and reads on where a board takes the cable alone.
    #[test]
    fn a_build_before_the_stereo_headset_refuses_its_log_by_name() {
        let name = "board.stereo-headset";
        let before = before(name);
        let mut o = SessionOptions::default();
        o.board.usb_cable = true;
        let cable = entries(NAMED, &o);
        assert_eq!(apply(&before, &mut SessionOptions::default(), &cable), Ok(()));
        o.board.stereo_headset = true;
        let both = entries(NAMED, &o);
        assert_eq!(both, vec![entry(name, &[1]), entry("board.usb-cable", &[1])]);
        assert_eq!(
            apply(&before, &mut SessionOptions::default(), &both),
            Err(ProtoError::UnknownOption(String::from(name)))
        );
    }

    #[test]
    fn a_list_no_writer_makes_is_refused() {
        for (list, what) in [
            (vec![entry("test.gprs", &[0])], "a value that needs no name"),
            (vec![entry("test.gprs", &[2])], "not a value"),
            (vec![entry("test.gprs", &[1, 1])], "bytes left over"),
            (vec![entry("test.gprs", &[1]), entry("test.gprs", &[1])], "a name twice"),
            (
                vec![entry("test.lcd", b"\x01a"), entry("test.gprs", &[1])],
                "out of order",
            ),
        ] {
            assert_eq!(
                apply(ROWS, &mut SessionOptions::default(), &list),
                Err(ProtoError::Decode),
                "{what}"
            );
        }
    }
}
