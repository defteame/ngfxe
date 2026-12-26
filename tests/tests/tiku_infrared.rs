// SPDX-License-Identifier: MPL-2.0

//! The 6230's infrared port as a PC uses it, past the files put on the phone (`content_install.rs`): the die the
//! factory's first boot makes from 05.50's package, in this process, the phone's own time as the PC's clock
//! ([`Air`]). Firmware trials, skipped without `NGFXE_FIRMWARES`; ignored ones (the `long` tier). Needs
//! `--features tiku`.
//!
//! - the modem: the PC finds the phone, opens its serial line over infrared (IrCOMM), sets the access point, dials
//!   `*99***1#` and agrees a PPP link; it gets an address and the operator's name server, fetches a picture of the
//!   operator's site octet for octet and hangs up ([`over_infrared`]).
//!
//! `NGFXE_LINK_KEEP=DIR` keeps the run's lines there.

use std::time::Duration;

use ngfxe_pc_tcp::drive::drive;
use ngfxe_pc_tcp::engine::{Io, Options, Peer};
use ngfxe_pc_tcp::wire::Wire as _;
use ngfxe_testkit::trial::{self, Failed, Trial, say};
use ngfxe_tests::dialup::folder;
use ngfxe_tests::dialup::way::over_infrared;
use ngfxe_tests::fail;
use ngfxe_tests::hostlink::air::Air;
use ngfxe_tests::tiku::{AT_REST, BUILD, INFRARED_ON, die_or_skip};

/// The steps a guest second takes.
const SECOND: u64 = 26_000_000;
/// Where the keys start: the phone has registered and attached to GPRS.
const KEYS_AT: u64 = AT_REST + 10 * SECOND;
/// The steps from a key to the next.
const KEY: u64 = SECOND;
/// The steps a trial runs at most.
const STEPS: u64 = KEYS_AT + 480 * SECOND;

/// The keys that turn infrared on, as `--keys` takes them.
fn keys() -> String {
    INFRARED_ON
        .split(' ')
        .enumerate()
        .map(|(i, k)| format!("{}:{k}", KEYS_AT + i as u64 * KEY))
        .collect::<Vec<_>>()
        .join(",")
}

fn modem() -> Result<(), Failed> {
    let test = "tiku: a PC dials up through the phone's infrared";
    let Some(die) = die_or_skip(test) else {
        return Ok(());
    };
    let args = [
        String::from("--flash"),
        die.display().to_string(),
        String::from("--net"),
        String::from("gprs=1,internet=operator,settings=off,cs=4"),
        // the phone's air plugged in; nothing listens there
        String::from("--ir-tcp"),
        String::from("127.0.0.1:0"),
        String::from("--link-log"),
        String::from("--keys"),
        keys(),
    ];
    let mut air = Air::open(BUILD, &args, STEPS)?;
    let mut wire = &mut air;
    let io = Io::new(wire.now());
    let p = Box::new(Peer::new(
        io.clone(),
        Options {
            seed: 6230,
            log: None,
            raw: false,
        },
    ));
    let mut rx = vec![0; 4096];
    let r = drive(&mut wire, &io, &mut rx, async {
        io.until(Duration::from_secs(KEYS_AT / SECOND)).await;
        over_infrared(p, io.clone()).await
    });
    folder(BUILD)
        .and_then(|d| d.write("infrared.txt", air.text().as_bytes()))
        .map_err(fail)?;
    let c = r
        .map_err(|e| fail(format!("the phone's port: {e}")))?
        .map_err(|e| fail(format!("the PC: {e}")))?;
    let line = c.judge().map_err(fail)?;
    say(&format!("tiku: {line}"));
    Ok(())
}

fn main() {
    trial::run_within_jobs(vec![
        Trial::test("tiku: a PC dials up through the phone's infrared", modem).with_ignored_flag(true),
    ]);
}
