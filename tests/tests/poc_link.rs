// SPDX-License-Identifier: MPL-2.0

//! Two phones on the push-to-talk link: two `ngfxe` child processes ([`cli_runs`]) on the 5140 (3.17), their services
//! joined by `--poc-link` on a loopback port, the first listening.
//!
//! - The first (`me`, the provisioned user) makes a group (*Add group* › *Guided*, `team`, address `team&me@operator`)
//!   and, once the second has joined, talks for about 3.8 s.
//! - The second types `bob` as its user (*Settings* › *Edit active service settings* › *PTT user name*), joins the
//!   group by its address (*Add group* › *Manual*, `&` from the symbols table, `@` on key 1), hears the burst and
//!   talks back, long.
//! - The first presses its key while that burst plays: its client shows *Queuing* and sends no burst. Whether it asks
//!   the service (answered busy) depends on how the processes' bursts meet; the service's unit tests cover that.
//!
//! Checked: both scripts pass; each side's `NET` lines name what crossed, each once; each log holds the link's frames
//! in replay format 15 and replays alone, with no link, to the session's machine at the script's last step. The
//! screens hold no goldens (a burst's arrival depends on two processes' clocks): the scripts wait by hash for a far
//! burst ([`INCOMING`]) and its end ([`IN_CALL`]). The sides keep step (`ngfxe_hostlink::poc`): neither runs more
//! than 20 ms of guest time ahead.
//!
//! The long tier runs it (`NGFXE_POC_LINK=1`, or `--include-ignored`); without the die it is skipped.
//! `NGFXE_POC_LINK_KEEP` keeps the work (logs, snapshots, screens).

#![allow(clippy::print_stdout)]

use std::path::Path;

use ngfxe_emu_proto::api::{Command, ReplayEntry};
use ngfxe_emu_proto::decode_replay;
use ngfxe_scenarios::defs;
use ngfxe_testkit::corpus::Root;
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::{self, Failed, Trial};
use ngfxe_tests::cli_runs::{self, Ran};
use ngfxe_tests::session::passed_at;
use ngfxe_tests::web::free_port;

/// The long tier's switch.
const SWITCH: &str = "NGFXE_POC_LINK";
/// The 5140's 3.17.
const BUILD: &str = "npl5-v0317";
/// The soft keys of the group's incoming call (*Options*, *Normal*, *Reject*), shown while a far burst plays (3.17;
/// hashed as a scenario golden).
const INCOMING: u64 = 0xC958_8424_79DB_FEF9;
/// The soft keys of the group's call (*Options*, *Normal*, *End call*): the far burst ended.
const IN_CALL: u64 = 0x76AB_D437_1D41_7AD3;
/// Both runs' network: the operator's internet and its push-to-talk service, whose settings go over the air after the
/// first registration.
const NET: &[&str] = &["--net", "gprs=1,internet=operator,poc=on"];

/// Both phones' start, as in `ptt-on`: the settings saved and the push-to-talk menu opened.
const START: &str = "
screen idle region={softkeys} settle=100M timeout=1500M
screen received settle=30M timeout=2500M new
key lsk
screen options new
key down
screen options-save new
key select
screen _saved new
screen idle-saved region={softkeys} settle=100M timeout=1500M
key select
screen menu new
key down*6
screen ptt-item new
key select
screen ptt new
";

const FIRST: &str = "
key select
screen check-sign settle=20M timeout=1500M new
screen ptt-on-menu region={softkeys} settle=50M timeout=1500M
key down*4
screen add-group-item new
key select
screen add-group new
key select
screen group-security new
key select
screen group-name region={prompt} still={prompt} timeout=1500M new
key 8
key 3*2
key 2
key 6
screen group-named region={softkeys} still={softkeys} timeout=1500M new
key select
screen group-status new
key select
screen invite new
key rsk
screen group-added new
key end
screen in-group region={softkeys} settle=100M timeout=1500M new
wait 2000M
key ptt hold=100M
screen talked region={softkeys} settle=50M timeout=1500M
screen heard region={softkeys} expect=INCOMING settle=5M timeout=6000M
wait 20M
press ptt
wait 30M
screen waiting still=0,0,128,12 settle=2M timeout=100M
release ptt
screen heard-end region={softkeys} expect=IN_CALL settle=50M timeout=4000M
wait 200M
end
";

const SECOND: &str = "
key down*5
screen settings-item new
key select
screen settings new
key down*2
screen edit-item new
key select
screen edit new
key select
screen user still=0,0,128,12 settle=20M timeout=600M new
key rsk
key rsk
wait 10M
screen user-clear still=0,0,128,12 settle=10M timeout=600M
key 2*2
wait 40M
key 6*3
key 2*2
wait 40M
screen user-bob still=0,0,128,12 settle=10M timeout=600M
key select
screen user-saved settle=30M timeout=900M new
key rsk
screen settings-again settle=30M timeout=900M new
key rsk
screen ptt-again settle=30M timeout=900M new
key up*5
screen switch-item settle=20M timeout=900M new
key select
screen check-sign settle=20M timeout=1500M new
screen ptt-on-menu region={softkeys} settle=50M timeout=1500M
key down*4
screen add-group-item new
key select
screen add-group new
key down
screen manual-item new
key select
screen address-editor still=0,0,128,12 settle=20M timeout=600M new
key 8
key 3*2
key 2
key 6
key star
screen symbols still=0,0,128,12 settle=10M timeout=600M new
key down
key right*6
screen ampersand still=0,0,128,12 settle=5M timeout=300M new
key select
key 6
key 3*2
key 1*11
key 6*3
key 7
key 3*2
key 7*3
key 2
key 8
key 6*3
key 7*3
wait 40M
screen address still=0,0,128,12 settle=10M timeout=600M
key select
screen group-status settle=30M timeout=900M new
key select
screen joined settle=30M timeout=900M new
key end
screen idle-joined region={softkeys} settle=100M timeout=1500M new
screen heard region={softkeys} expect=INCOMING settle=5M timeout=6000M
wait 40M
screen hearing still=0,0,128,12 settle=2M timeout=100M
screen heard-end region={softkeys} expect=IN_CALL settle=50M timeout=4000M
wait 100M
key ptt hold=300M
screen talked region={softkeys} settle=50M timeout=1500M
wait 600M
end
";

/// Expands a script in the definitions' language (its regions and repeated keys).
fn script(text: &str) -> String {
    let d = ngfxe_tests::scn::definitions().unwrap();
    let menus = d.build(BUILD).expect("the build").menus.clone();
    let text = text
        .replace("expect=INCOMING", &format!("expect={INCOMING:016X}"))
        .replace("expect=IN_CALL", &format!("expect={IN_CALL:016X}"));
    let lines = defs::expand(&text, &d.regions, &menus, BUILD).unwrap();
    format!("{}\n", lines.join("\n"))
}

/// Checks one side's run: its lines, each once; its log; its replay alone.
fn side(name: &str, ran: &Ran, lines: &[&str], die: &Path, work: &Path, fails: &mut Vec<String>) {
    let Some(at) = passed_at(&ran.out) else {
        fails.push(format!(
            "{name}: the script did not pass (exit {}): {}",
            ran.code,
            ran.out
                .lines()
                .filter(|l| l.starts_with("SCN result"))
                .collect::<Vec<_>>()
                .join(" ")
        ));
        return;
    };
    // each once: one burst from each phone, none from the first's key while the second's plays
    for l in lines {
        let n = ran.out.lines().filter(|o| o == l).count();
        if n != 1 {
            fails.push(format!("{name}: the line {l:?} {n} time(s), not once"));
        }
    }
    let log = work.join(format!("{name}.ngrl"));
    let bytes = std::fs::read(&log).unwrap();
    if bytes.get(4..6) != Some(&15u16.to_le_bytes()[..]) {
        fails.push(format!("{name}: the log is not format 15"));
    }
    let (_, records) = decode_replay(&bytes).unwrap();
    let frames = records
        .iter()
        .filter(|r| matches!(r.entry, ReplayEntry::Command(Command::PocFrame(_))))
        .count();
    if frames == 0 {
        fails.push(format!("{name}: its log holds no frame of the link"));
    }
    // alone: no link, the frames from the log
    let again = work.join(format!("{name}-replay.snap"));
    let s = |p: &Path| p.display().to_string();
    let r = cli_runs::ngfxe(
        &[
            "run".into(),
            "--flash".into(),
            s(die),
            "--replay".into(),
            s(&log),
            "--steps".into(),
            at.to_string(),
            "--snapshot-out".into(),
            s(&again),
        ],
        Some(work),
    )
    .unwrap();
    if passed_at(&r.out) != Some(at) {
        fails.push(format!(
            "{name}: the replay (exit {}) did not pass at step {at}",
            r.code
        ));
        return;
    }
    if r.out.contains("PTT  link") {
        fails.push(format!("{name}: the replay opened a link"));
    }
    let end = std::fs::read(work.join(format!("{name}.snap"))).unwrap();
    if std::fs::read(&again).unwrap() != end {
        fails.push(format!(
            "{name}: the replay's machine at step {at} is not the session's"
        ));
    }
    println!(
        "    {name}: passed at step {at}; {frames} frame(s) of the link in its log; replayed alone to the same machine"
    );
}

/// Runs the two phones and checks both sides.
fn two_phones(die: &Path, work: &Path) -> Result<(), Failed> {
    let port = free_port();
    let run = |name: &str, text: &str, link: String| -> Vec<String> {
        let scn = work.join(format!("{name}.scn"));
        std::fs::write(&scn, script(&format!("{START}{text}"))).unwrap();
        let s = |p: &Path| p.display().to_string();
        let mut v: Vec<String> = vec![
            "run".into(),
            "--flash".into(),
            s(die),
            "--steps".into(),
            "12G".into(),
            "--scenario".into(),
            s(&scn),
            "--poc-link".into(),
            link,
            "--log".into(),
            s(&work.join(format!("{name}.ngrl"))),
            "--snapshot-out".into(),
            s(&work.join(format!("{name}.snap"))),
        ];
        v.extend(NET.iter().map(|a| String::from(*a)));
        v
    };
    let first = run("first", FIRST, port.to_string());
    let second = run("second", SECOND, format!("localhost:{port}"));
    let w = work.to_path_buf();
    let a = std::thread::spawn({
        let w = w.clone();
        move || cli_runs::ngfxe(&first, Some(&w))
    });
    std::thread::sleep(std::time::Duration::from_millis(500));
    let b = std::thread::spawn(move || cli_runs::ngfxe(&second, Some(&w)));
    let (a, b) = (a.join().unwrap()?, b.join().unwrap()?);
    // each side's streams kept beside its log (the work is kept when the trial fails)
    for (name, r) in [("first", &a), ("second", &b)] {
        std::fs::write(work.join(format!("{name}.out")), &r.out).unwrap();
        std::fs::write(work.join(format!("{name}.err")), &r.err).unwrap();
    }
    let mut fails = Vec::new();
    side(
        "first",
        &a,
        &[
            &format!("PTT  link: listening on 127.0.0.1:{port}"),
            "NET  PoC: me@operator registered from 10.64.1.5",
            "NET  PoC: bob joined team&me@operator over the link",
            "NET  PoC: a burst from the phone in sip:team&me@operator: 24 packets",
            "NET  PoC: bob talks in team&me@operator over the link",
            "NET  PoC: the far burst plays in sip:team&me@operator",
        ],
        die,
        work,
        &mut fails,
    );
    side(
        "second",
        &b,
        &[
            "NET  PoC: bob@operator registered from 10.64.1.5",
            "NET  PoC: me joined team&me@operator over the link",
            "NET  PoC: joined the group sip:team&me@operator",
            "NET  PoC: me talks in team&me@operator over the link",
            "NET  PoC: the far burst plays in sip:team&me@operator",
        ],
        die,
        work,
        &mut fails,
    );
    if fails.is_empty() {
        Ok(())
    } else {
        Err(Failed::from(format!(
            "{} (work kept in {})",
            fails.join(" | "),
            work.display()
        )))
    }
}

fn main() {
    cli_runs::serve();
    let on = trial::archive_tier(SWITCH);
    let mut name = format!("push-to-talk link {BUILD}: two phones, two processes, each replayed alone");
    if !on {
        name.push_str(&format!(" [long tier: {SWITCH}=1 or --include-ignored]"));
    }
    let t = match ngfxe_testkit::corpus::die_or_why(BUILD) {
        Err(e) => trial::no_die(&name, &e),
        Ok(die) => Trial::test(name, move || {
            let work = TempDir::new("trial-poc-link")
                .map_err(Failed::from)?
                .keep_if("NGFXE_POC_LINK_KEEP");
            let r = two_phones(&die, work.path());
            work.finish(r)
        })
        .with_ignored_flag(!on),
    };
    trial::run_within_jobs(vec![t.with_kind(Root::Cache.canonical())]);
}
