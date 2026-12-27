// SPDX-License-Identifier: MPL-2.0

//! A kept 6230's clock goes on from one session to the next. Needs `--features tiku` and the firmware
//! (`NGFXE_FIRMWARES`; the die is made once, `ngfxe factory build rh12-v0550`): a loud skip without it.
//!
//! A PC on the cable sets the phone's clock and asks for it, by the phone's own messages, on a network that sends no
//! time. The session ends, and the next one starts from what an app keeps of the phone, its two flash memories and the
//! power chip's clock, the clock a day and some hours on as the app puts it. The PC asks again: the phone's time is the
//! one it was set to and the time that passed since. The second session's log, whose header holds the clock it started
//! with, replays to the same machine.

use std::path::Path;

use ngfxe_emu_proto::api::Command;
use ngfxe_emu_proto::common::{HostPath, RtcState};
use ngfxe_emu_proto::options::{FbusScript, FbusSend};
use ngfxe_emu_script::fbus::FbusReceived;
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::say;
use ngfxe_tests::session::{Driven, Logged, replay_and_hold};
use ngfxe_tests::soak::SECOND;
use ngfxe_tests::tiku::{AT_REST, die_or_skip};

/// The clock's messages \[W\]: their type; the clock set to 09:00 on 24 December 2026, and the question.
const CLOCK: u8 = 0x19;
const SET: [u8; 18] = [
    0x00, 0x01, 0x00, 0x01, 0x00, 0x01, 0x01, 0x0C, 0x01, 0x03, 0x07, 0xEA, 12, 24, 9, 0, 0, 0,
];
const ASK: [u8; 6] = [0x00, 0x01, 0x00, 0x0A, 0x02, 0x00];
/// When the PC sets the clock, asks for it, and the session ends.
const SET_AT: u64 = AT_REST;
const ASK_AT: u64 = SET_AT + 2 * SECOND;
const END: u64 = ASK_AT + 2 * SECOND;
/// How long the phone is away between the two sessions, in seconds: a day, three hours and twenty-one minutes.
const AWAY: u64 = (27 * 60 + 21) * 60;

/// The time in the phone's answers to [`ASK`], in seconds from the start of the month, each: day, hours, minutes and
/// seconds.
fn times(rx: &[FbusReceived]) -> Vec<u64> {
    rx.iter()
        .filter(|r| r.ty == CLOCK && r.bytes.get(3) == Some(&0x0B))
        .filter_map(|r| r.bytes.get(10..17))
        .map(|t| {
            assert_eq!(t[..3], SET[10..13], "the year and the month");
            let [day, h, m, s] = [t[3], t[4], t[5], t[6]].map(u64::from);
            ((day * 24 + h) * 60 + m) * 60 + s
        })
        .collect()
}

/// A session of the phone on the memories at `die` and beside it, from `clock`, the PC setting the phone's own first
/// where `set`: the session at [`END`], and the one time the phone answered.
fn session(test: &str, die: &Path, clock: Option<RtcState>, set: bool) -> (Driven, u64) {
    let send = |at, payload: &[u8]| FbusSend {
        at,
        msg_type: CLOCK,
        payload: payload.to_vec(),
    };
    let mut sends = vec![send(ASK_AT, &ASK)];
    if set {
        sends.insert(0, send(SET_AT, &SET));
    }
    let mut d = Driven::open(test, die, |o, i| {
        o.net.cell.time.on = false;
        o.links.fbus_script = Some(FbusScript {
            sends,
            until: None,
            walk: None,
        });
        o.rtc.file = clock.is_some().then(|| HostPath(String::from("rtc.txt")));
        i.rtc = clock.map(|c| Ok(Some(c)));
        ngfxe_tests::session::lay_beside(o, i);
    });
    d.s.keep_fbus_received(true);
    d.run_to(END);
    let mut rx = Vec::new();
    d.s.drain_fbus_received(&mut rx);
    let [time] = times(&rx)[..] else {
        panic!("{test}: no one answer: {rx:?}")
    };
    (d, time)
}

#[test]
fn a_kept_phone_s_clock_goes_on() {
    let test = "tiku_clock";
    let Some(die) = die_or_skip(test) else { return };
    let (d, set) = session(test, &die, None, true);
    let left = d.s.rtc();
    // the phone puts the time it is given into the power chip's clock
    let nine = u64::from(SET[14]) * 3_600;
    assert!(
        left.seconds.abs_diff(nine + (END - SET_AT) / SECOND) <= 2,
        "{test}: the clock the session leaves: {left:?}"
    );

    let scratch = TempDir::new("tiku-clock").expect("a scratch directory");
    let dir = scratch.path();
    for (slot, medium) in d.finish().media {
        let ext = slot.0.rsplit('.').next().expect("a slot's kind").to_owned();
        let bytes = ngfxe_emu_session::surface::read_whole(&*medium).expect("the phone's memory");
        std::fs::write(dir.join(format!("kept.{ext}")), &*bytes).expect("its file");
    }
    let given = RtcState {
        seconds: left.seconds + AWAY,
        ..left
    };
    let kept = dir.join("kept.nor");
    let (mut d, now) = session(test, &kept, Some(given), false);
    // the first session's rest behind its answer, the time away, and the second up to its own
    let want = set + (END - ASK_AT) / SECOND + AWAY + ASK_AT / SECOND;
    assert!(now.abs_diff(want) <= 2, "{test}: the phone's time is {now}, not {want}");
    say(&format!(
        "{test}: {} s after it was set to 9:00, the phone's time is {now} s into the month",
        want - set
    ));

    d.command(Command::SaveSnapshot);
    let (_, end) = d.saves.pop().expect("a snapshot");
    let l = Logged {
        records: d.records.clone(),
        end_at: d.s.steps(),
        end,
    };
    d.s.end();
    d.drain();
    std::fs::write(dir.join("session.ngrl"), &d.log).expect("the log");
    replay_and_hold(test, &kept, dir, &l);
}
