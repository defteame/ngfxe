// SPDX-License-Identifier: MPL-2.0

//! A phone started again on a memory it was tidying when it was stopped. The start first finishes that work, so the
//! phone's software looks at the power key that much later, and switches the phone off where the key is up by then. It
//! stays on with the key held as long as its board says (`ngfxe_desc::Keypad::start_hold_ms`), which is how every app
//! starts it.
//!
//! The 8310 alone is known to do so. Its 06.20 is started again and again, each time on the memory the start before
//! left, and stopped four seconds in, until a press of one second is too short: the fifth start on the published die.
//! A firmware trial (`--ignored`); an absent die is a loud skip.

use std::path::Path;

use ngfxe_emu_proto::api::Event;
use ngfxe_emu_proto::options::DspChoice;
use ngfxe_emu_proto::payload::PowerKind;
use ngfxe_emu_session::surface::read_whole;
use ngfxe_emu_session::{GuestDuration, RunStop};
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::say;
use ngfxe_tests::session::Frontend;

const BUILD: &str = "nhm7-v0620";
/// A second of the phone's time.
const SECOND: u64 = 26_000_000;
/// Where a start is stopped: past the moment the phone switches itself off (3.5 s).
const STOP: u64 = 4 * SECOND;
/// A start's length to the idle screen.
const TO_IDLE: u64 = 20 * SECOND;
/// The most starts the phone gets to leave a memory it was tidying.
const STARTS: usize = 12;

/// A start on the memory at `die` with the power key held for `hold` (none: as an app starts the phone), run to step
/// `to` or to its switching off: the step it did that at, and the memory it leaves.
fn start(test: &str, die: &Path, hold: Option<u64>, to: u64) -> (Option<u64>, Vec<u8>) {
    let mut f = Frontend::open(test, die, |o, _| {
        o.machine.dsp = DspChoice::Lle;
        o.machine.power_hold = hold;
    });
    let mut off = None;
    while f.s.steps() < to && off.is_none() {
        let n = (to - f.s.steps()).min(1 << 22);
        let stop = f.s.run(GuestDuration::Steps(n));
        f.drain_with(|e| {
            if let Event::Power(p) = e
                && p.kind == PowerKind::Off
            {
                off.get_or_insert(p.step);
            }
        });
        assert!(
            matches!(stop, RunStop::Budget | RunStop::Off),
            "{test}: the session stopped at step {}: {stop:?}",
            f.s.steps()
        );
    }
    let end = f.s.finish();
    let memory = read_whole(&*end.media[0].1).expect("the phone's memory").into_owned();
    (off, memory)
}

#[test]
#[ignore = "a firmware trial: the default tier's start-again step (cargo xtask validate --tier default)"]
fn the_8310_starts_on_a_memory_it_was_tidying() {
    let test = format!("start_again::{BUILD}");
    let Some(die) = ngfxe_tests::selected_die_or_skip(&test, BUILD) else {
        return;
    };
    let scratch = TempDir::new("start-again").unwrap_or_else(|e| panic!("{test}: {e}"));
    let memory = scratch.path().join("start.nor");
    std::fs::copy(&die, &memory).expect("the die copied");
    for n in 1..=STARTS {
        let (short, _) = start(&test, &memory, Some(SECOND), STOP);
        let (off, left) = start(&test, &memory, None, STOP);
        assert_eq!(off, None, "{test}: start {n} switched the phone off");
        if let Some(at) = short {
            let (off, _) = start(&test, &memory, None, TO_IDLE);
            assert_eq!(
                off, None,
                "{test}: start {n} switched the phone off on its way to the idle screen"
            );
            say(&format!(
                "{test}: start {n} goes off at step {at} after a press of one second, and stays on as an app starts \
                 it: PASS"
            ));
            return;
        }
        std::fs::write(&memory, left).expect("the memory written");
    }
    panic!("{test}: a press of one second was enough for {STARTS} starts, so none of them met such a memory");
}
