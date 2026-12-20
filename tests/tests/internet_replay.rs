// SPDX-License-Identifier: MPL-2.0

//! A session logs the host's internet answers whole (`--log`), and `ngfxe run --replay` (in process) gives them back
//! at their steps with the network off: it asks no host, meets the same checkpoints and ends in the session's machine
//! byte for byte (every D4SN section, `net.inet` among them).
//!
//! Long-tier trials (`--ignored`); a build without its die is skipped. `NGFXE_BUILDS` narrows the builds;
//! `NGFXE_INTERNET_KEEP` keeps each build's log and snapshots.

#![allow(clippy::print_stderr)]

use std::path::{Path, PathBuf};

use ngfxe_emu_proto::api::{Command, ReplayEntry};
use ngfxe_emu_proto::decode_replay;
use ngfxe_emu_proto::options::Content;
use ngfxe_emu_proto::payload::{NetOutcome, RelayAnswer};
use ngfxe_scenarios::defs;
use ngfxe_scenarios::shards;
use ngfxe_testkit::corpus::repo_root;
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::say;
use ngfxe_tests::session::{in_process, passed_at};
use ngfxe_tests::skip::skip;

fn definitions() -> defs::Defs {
    ngfxe_tests::scn::definitions().unwrap()
}

/// The canned internet's folder (`tests/scenarios/internet/`, a phase's `{defs}/internet`).
fn canned_internet() -> PathBuf {
    repo_root().join("tests").join("scenarios").join("internet")
}

/// The builds the scenario `internet-page` runs on.
fn replay_builds() -> Vec<String> {
    let d = definitions();
    d.scenario("internet-page")
        .expect("the scenario internet-page")
        .builds
        .clone()
}

/// What a trial runs and checks its session against.
struct Trial {
    scenario: &'static str,
    /// The first page its browser asks the host for.
    first: &'static str,
    /// The fewest answers its log holds (one for each request the gateway made).
    answers: usize,
    /// The gateway's content setting the log's header names.
    content: Content,
}

/// `internet-page`, the content adapted.
const PAGE: Trial = Trial {
    scenario: "internet-page",
    first: "GET http://wap.test",
    answers: 2,
    content: Content::Adapted,
};

/// `internet-served`: the deck, its two pictures, the XHTML-MP page and the HTML page (family A's browser asks for the
/// deck and its pictures again when it comes back to the deck; family B's does not).
const SERVED: Trial = Trial {
    scenario: "internet-served",
    first: "GET http://mix.test",
    answers: 5,
    content: Content::Served,
};

/// The scenario's script for `build` with its checkpoints' goldens, and its phase's options and step budget.
fn scenario(name: &str, build: &str) -> (String, Vec<String>, u64) {
    let d = definitions();
    let g = shards::load_repo(&repo_root()).unwrap();
    let s = d.scenario(name).unwrap_or_else(|| panic!("the scenario {name}"));
    let menus = d.build(build).expect("the build").menus.clone();
    let ph = &s.phases[0];
    let lines = defs::expand(defs::script_for(ph, &menus, build).unwrap(), &d.regions, &menus, build).unwrap();
    let (lines, missing) = defs::with_expect(&lines, &g.for_run(s, build));
    assert!(missing.is_empty(), "{build}: checkpoints without a golden: {missing:?}");
    let internet = canned_internet();
    let args = ph
        .args
        .iter()
        .map(|a| a.replace("{defs}/internet", &internet.display().to_string()))
        .collect();
    (format!("{}\n", lines.join("\n")), args, ph.steps)
}

/// The relay trial's build: the 6220's 04.08 (its Java's `socket://` measured opening a direct TCP connection).
const RELAY_BUILD: &str = "rh20-0408";
const RELAY_SUITE: &str = "NgEcho";
/// What its MIDlet opens; the canned internet resolves the name to one address.
const RELAY_URL: &str = "socket://echo.relay.test:7000";
/// What its MIDlet writes (13 octets); the echo's first, `n`, is 110.
const RELAY_LINE: &str = "ngfxe relay\r\n";
/// The form's title bar once the MIDlet has its octet back (`110`), hashed as a scenario golden.
const ANSWERED: u64 = 0xB0D1_03AA_01B6_37FD;
/// The access-point trial's build: the 3220's 06.22.
const OWN_AP_BUILD: &str = "rh37-v0622";
/// The 3220's form titled `110` (its title bar's hash).
const ANSWERED_RH37: u64 = 0x71B8_8BCA_F768_C257;
/// The 3220's form titled `200`: the `http://` MIDlet's response code.
const WEB_200_RH37: u64 = 0x3BF1_2088_C82F_81F0;
const WEB_SUITE: &str = "NgWeb";
/// What the `http://` MIDlet opens: the operator's host, so no internet is asked.
const WEB_URL: &str = "http://home.operator/";
/// The 3220's script: the operator's settings saved, the clock set, the Java app opened (*Applications › Games ›
/// Select game*) and allowed the network, then the form's title.
const OWN_AP_SCRIPT: &str = "
screen idle region={softkeys} settle=100M timeout=1500M
screen received settle=30M timeout=2500M new
key select
screen details new timeout=600M
key select
screen saved new
screen idle-saved region={softkeys} settle=100M timeout=1500M
use set-clock
key select
screen menu new timeout=600M
key down*7
screen applications-item new timeout=600M
key select
screen applications new timeout=1500M
key select
screen games new timeout=1500M
key select
screen suites new timeout=1500M
key select
screen allow settle=30M timeout=1500M new
key lsk
wait 1200M
screen answered region=0,0,128,12 expect=ANSWERED settle=30M timeout=1500M
end
";
/// The relay trial's script: the operator's settings saved, the Java app opened from *Games* and allowed the network,
/// then the form's title.
const RELAY_SCRIPT: &str = "
screen idle region={softkeys} settle=100M timeout=1500M
screen received region=16,48,90,24 settle=30M timeout=2500M new
key lsk
screen options new timeout=600M
key down
screen save new timeout=600M
key lsk
screen saved region=0,16,128,96 new
screen idle-saved region={softkeys} settle=100M timeout=1500M
key lsk
screen menu new timeout=600M
key down*7
screen games-item new timeout=600M
key lsk
screen games new timeout=600M
key lsk
screen suites new timeout=1500M
key lsk
screen suite-options new timeout=900M
key lsk
screen allow settle=30M timeout=1500M new
key lsk
wait 1200M
screen answered region=0,0,128,12 expect=ANSWERED settle=30M timeout=1500M
end
";

/// Runs `t` on one build: the session with its log, then the replay with no network, which must pass at the same step,
/// print the same content-setting lines, ask no host and end in the same machine.
fn trial(t: &Trial, build: &str, die: &Path, dir: &Path) {
    let test = format!("internet_replay::{}::{build}", t.scenario);
    let (script, args, steps) = scenario(t.scenario, build);
    let scn = dir.join("script.scn");
    std::fs::write(&scn, script).expect("the script written");
    let (log, end, again) = (dir.join("session.ngrl"), dir.join("end.snap"), dir.join("replay.snap"));
    let s = |p: &PathBuf| p.display().to_string();
    let mut run: Vec<String> = vec![
        "run".into(),
        "--flash".into(),
        s(&die.to_path_buf()),
        "--steps".into(),
        steps.to_string(),
        "--scenario".into(),
        s(&scn),
        "--log".into(),
        s(&log),
        "--snapshot-out".into(),
        s(&end),
    ];
    run.extend(args);
    // the recorded DSP, as the scenario runner gives its phases
    run.extend(ngfxe_tests::recorded_dsp(build));
    let (code, so, se) = in_process(&run);
    let at = passed_at(&so).unwrap_or_else(|| panic!("{test}: the session did not pass (exit {code}):\n{so}\n{se}"));
    assert!(
        se.contains(&format!("ngfxe run: internet: request 1: {}", t.first)),
        "{test}: the session asked its host:\n{se}"
    );
    // the log's header names the content setting; the log holds the host's answers whole
    let (header, records) = decode_replay(&std::fs::read(&log).expect("the log")).expect("a replay log");
    assert_eq!(header.options.net.cell.content, t.content, "{test}: the log's header");
    let said = |out: &str| out.lines().filter(|l| l.contains("(the internet: as served")).count();
    assert_eq!(
        said(&so) > 0,
        t.content == Content::Served,
        "{test}: the gateway's lines say which setting the pages came through:\n{so}"
    );
    let answers: Vec<_> = records
        .iter()
        .filter_map(|r| match &r.entry {
            ReplayEntry::Command(Command::InternetAnswer(a)) => Some(a),
            _ => None,
        })
        .collect();
    let asked = se
        .lines()
        .filter(|l| l.starts_with("ngfxe run: internet: request ") && l.contains(": GET "))
        .count();
    assert_eq!(answers.len(), asked, "{test}: an answer for each request");
    assert!(asked >= t.answers, "{test}: {asked} request(s), at least {}", t.answers);
    for a in &answers {
        assert!(
            matches!(&a.outcome, NetOutcome::Page { status: 200, body, .. } if !body.is_empty()),
            "{test}: {a:?}"
        );
    }
    let session_said = said(&so);
    let (code, so, se) = in_process(&[
        "run".into(),
        "--flash".into(),
        s(&die.to_path_buf()),
        "--replay".into(),
        s(&log),
        "--steps".into(),
        at.to_string(),
        "--snapshot-out".into(),
        s(&again),
    ]);
    assert_eq!(
        passed_at(&so),
        Some(at),
        "{test}: the replay (exit {code}) did not pass where the session did:\n{so}\n{se}"
    );
    assert_eq!(
        said(&so),
        session_said,
        "{test}: the replay runs in the session's content setting (its options name none: the log's do):\n{so}"
    );
    assert!(
        !se.contains("ngfxe run: internet:"),
        "{test}: the replay asked a host:\n{se}"
    );
    let (a, b) = (
        std::fs::read(&end).expect("the end"),
        std::fs::read(&again).expect("the replay's end"),
    );
    assert!(a == b, "{test}: the replay's machine at step {at} is not the session's");
    say(&format!(
        "{test}: {} answers logged ({} octets of pages); the log replays with no network to the same machine at step \
         {at}, its checkpoints met",
        answers.len(),
        answers
            .iter()
            .map(|a| match &a.outcome {
                NetOutcome::Page { body, .. } => body.len(),
                _ => 0,
            })
            .sum::<usize>()
    ));
}

/// The relay trial on `build`: the gateway's lines, the log (the relay's answers whole) and a replay with no relay and
/// no network to the same lines and machine. `script` ends at the form whose title bar hashes to `answered`.
/// `far_end_closes`: the far end's close comes back while the link is open (the 6220); where the phone closes first
/// (the 3220's MIDlet), it finds no link and is not logged. `time_off`: the script sets the clock by hand, so the
/// network's time is off and the log is format 17; otherwise it is format 21.
fn relay_trial(build: &str, script: &str, answered: u64, far_end_closes: bool, time_off: bool, die: &Path, dir: &Path) {
    let test = format!("internet_replay::java-relay::{build}");
    let jar = ngfxe_content::fixture::net_jar(RELAY_SUITE, RELAY_URL, RELAY_LINE);
    let jad = ngfxe_content::fixture::net_jad(RELAY_SUITE, &jar, &format!("{RELAY_SUITE}.jar"));
    let (jar_at, jad_at) = (
        dir.join(format!("{RELAY_SUITE}.jar")),
        dir.join(format!("{RELAY_SUITE}.jad")),
    );
    std::fs::write(&jar_at, &jar).expect("the JAR written");
    std::fs::write(&jad_at, &jad).expect("the JAD written");
    let d = definitions();
    let menus = d.build(build).expect("the build").menus.clone();
    let text = script.replace("expect=ANSWERED", &format!("expect={answered:016X}"));
    let lines = defs::expand(&text, &d.regions, &menus, build).unwrap();
    let scn = dir.join("relay.scn");
    std::fs::write(&scn, format!("{}\n", lines.join("\n"))).expect("the script written");
    let (log, end, again) = (
        dir.join("relay.ngrl"),
        dir.join("relay.snap"),
        dir.join("relay-replay.snap"),
    );
    let s = |p: &Path| p.display().to_string();
    let internet = canned_internet();
    let mut run: Vec<String> = vec![
        "run".into(),
        "--flash".into(),
        s(die),
        "--steps".into(),
        "12G".into(),
        "--scenario".into(),
        s(&scn),
        "--log".into(),
        s(&log),
        "--snapshot-out".into(),
        s(&end),
        "--net".into(),
        "gprs=1,internet=host,relay=on".into(),
        "--internet-from".into(),
        s(&internet),
        "--install".into(),
        s(&jad_at),
        s(&jar_at),
    ];
    if time_off {
        run.extend(["--net".into(), "time=off".into()]);
    }
    run.extend(ngfxe_tests::recorded_dsp(build));
    let (code, so, se) = in_process(&run);
    let at = passed_at(&so).unwrap_or_else(|| panic!("{test}: the session did not pass (exit {code}):\n{so}\n{se}"));
    let octets = RELAY_LINE.len();
    let relay_lines = |out: &str| -> Vec<String> {
        out.lines()
            .filter(|l| l.starts_with("NET  the relay: "))
            .map(|l| match l.find(" (the phone's port ") {
                Some(i) => l[..i].to_owned(),
                None => l.to_owned(),
            })
            .collect()
    };
    let said = relay_lines(&so);
    assert_eq!(
        said,
        [
            "NET  the relay: TCP link 1 to 1.2.3.4:7000 asked for".to_owned(),
            "NET  the relay: link 1 open".to_owned(),
            format!("NET  the relay: link 1 closed ({octets} octets up, {octets} down)"),
        ],
        "{test}: the gateway's lines:\n{so}"
    );
    for l in [
        "ngfxe run: internet: request 1: the address of echo.relay.test",
        "ngfxe run: relay: link 1: open TCP to 1.2.3.4:7000",
        "ngfxe run: relay: link 1: closed by the far end",
    ] {
        assert!(se.contains(l), "{test}: the host's line {l:?}:\n{se}");
    }
    let bytes = std::fs::read(&log).expect("the log");
    assert_eq!(
        bytes.get(4..6),
        Some(&(if time_off { 17u16 } else { 21 }).to_le_bytes()[..]),
        "{test}: the log's format"
    );
    let (header, records) = decode_replay(&bytes).expect("a replay log");
    assert!(
        header.options.net.cell.relay,
        "{test}: the log's header names the relay"
    );
    let answers: Vec<_> = records
        .iter()
        .filter_map(|r| match &r.entry {
            ReplayEntry::Command(Command::RelayAnswer(a)) => Some(a.as_ref().clone()),
            _ => None,
        })
        .collect();
    let mut want = vec![
        RelayAnswer::Opened { id: 1 },
        RelayAnswer::Data {
            id: 1,
            data: RELAY_LINE.as_bytes().to_vec(),
        },
    ];
    if far_end_closes {
        want.push(RelayAnswer::Closed { id: 1 });
    }
    assert_eq!(answers, want, "{test}: the relay's answers in the log");
    assert!(
        records.iter().any(|r| matches!(
            &r.entry,
            ReplayEntry::Command(Command::InternetAnswer(a))
                if matches!(a.outcome, NetOutcome::Address { addr: [1, 2, 3, 4] })
        )),
        "{test}: the name's address in the log"
    );
    let (code, so, se) = in_process(&[
        "run".into(),
        "--flash".into(),
        s(die),
        "--replay".into(),
        s(&log),
        "--steps".into(),
        at.to_string(),
        "--snapshot-out".into(),
        s(&again),
    ]);
    assert_eq!(
        passed_at(&so),
        Some(at),
        "{test}: the replay (exit {code}) did not pass where the session did:\n{so}\n{se}"
    );
    assert_eq!(relay_lines(&so), said, "{test}: the replay's gateway lines");
    assert!(
        !se.contains("ngfxe run: relay:") && !se.contains("ngfxe run: internet:"),
        "{test}: the replay asked a host:\n{se}"
    );
    let (a, b) = (
        std::fs::read(&end).expect("the end"),
        std::fs::read(&again).expect("the replay's end"),
    );
    assert!(a == b, "{test}: the replay's machine at step {at} is not the session's");
    say(&format!(
        "{test}: the link opened, carried {octets} octets each way and closed; the log (format 17) replays with no \
         relay to the same machine at step {at}"
    ));
}

/// A Java app's connection through the canned relay (`--net relay=on`) on RH-20 04.08 ([`relay_trial`]). The MIDlet
/// (`ngfxe_content::fixture::net_jar`) opens `socket://echo.relay.test:7000`, writes a line, reads an octet back and
/// closes; the canned internet answers `*.relay.test` and the relay echoes. Only the last screen has a golden
/// ([`ANSWERED`]).
#[test]
#[ignore = "the relay's replay on a die: cargo xtask validate --tier long (gate profile)"]
fn a_java_applications_connection_through_the_relay_replays_with_the_network_off() {
    if !ngfxe_tests::builds()
        .trialled()
        .selected()
        .ids()
        .into_iter()
        .any(|b| b == RELAY_BUILD)
    {
        skip(
            &format!("internet_replay::java-relay::{RELAY_BUILD}"),
            "not among the builds selected",
        );
        return;
    }
    let Some(die) = ngfxe_tests::die_or_skip(&format!("internet_replay::java-relay::{RELAY_BUILD}"), RELAY_BUILD)
    else {
        return;
    };
    let dir = TempDir::new("java-relay")
        .expect("a scratch directory")
        .keep_if("NGFXE_INTERNET_KEEP");
    relay_trial(RELAY_BUILD, RELAY_SCRIPT, ANSWERED, true, false, &die, dir.path());
}

/// The 3220's `http://` trial: a MIDlet's `http://home.operator/` (`ngfxe_content::fixture::http_jar`) opens the
/// access point's context and asks the host itself (no proxy, answered 200); the form's title is the response code.
fn web_trial(die: &Path, dir: &Path) {
    let build = OWN_AP_BUILD;
    let test = format!("internet_replay::java-own-access-point::{build}");
    let jar = ngfxe_content::fixture::http_jar(WEB_SUITE, WEB_URL);
    let jad = ngfxe_content::fixture::net_jad(WEB_SUITE, &jar, &format!("{WEB_SUITE}.jar"));
    let (jar_at, jad_at) = (
        dir.join(format!("{WEB_SUITE}.jar")),
        dir.join(format!("{WEB_SUITE}.jad")),
    );
    std::fs::write(&jar_at, &jar).expect("the JAR written");
    std::fs::write(&jad_at, &jad).expect("the JAD written");
    let d = definitions();
    let menus = d.build(build).expect("the build").menus.clone();
    let text = OWN_AP_SCRIPT.replace("expect=ANSWERED", &format!("expect={WEB_200_RH37:016X}"));
    let lines = defs::expand(&text, &d.regions, &menus, build).unwrap();
    let scn = dir.join("web.scn");
    std::fs::write(&scn, format!("{}\n", lines.join("\n"))).expect("the script written");
    let s = |p: &Path| p.display().to_string();
    let mut run: Vec<String> = vec![
        "run".into(),
        "--flash".into(),
        s(die),
        "--steps".into(),
        "12G".into(),
        "--scenario".into(),
        s(&scn),
        "--net".into(),
        "gprs=1,internet=operator".into(),
        "--net".into(),
        "time=off".into(),
        "--install".into(),
        s(&jad_at),
        s(&jar_at),
    ];
    run.extend(ngfxe_tests::recorded_dsp(build));
    let (code, so, se) = in_process(&run);
    let at = passed_at(&so).unwrap_or_else(|| panic!("{test}: the session did not pass (exit {code}):\n{so}\n{se}"));
    let net: Vec<&str> = so
        .lines()
        .filter(|l| l.starts_with("NET  ") && !l.contains(" settings "))
        .collect();
    assert_eq!(
        net,
        [
            "NET  PDP context 5 active: 10.64.1.5, APN \"internet\"",
            "NET  the operator's gateway: HTTP GET http://home.operator/ -> 200 OK",
        ],
        "{test}: the context and the GET to the host itself, not through the proxy:\n{so}"
    );
    say(&format!(
        "{test}: the MIDlet's http:// through the access point the settings mark for the internet: a GET to the host \
         itself, 200, the form's title 200 at step {at}"
    ));
}

/// The 3220 (RH-37 06.22) reaches the network from Java only through an access point the operator's settings mark for
/// the internet, never through the browser's proxy: [`web_trial`], then [`relay_trial`] from the same context.
#[test]
#[ignore = "the 3220's Java on its die: cargo xtask validate --tier long (gate profile)"]
fn the_3220s_java_reaches_the_network_through_its_own_access_point() {
    let build = OWN_AP_BUILD;
    if !ngfxe_tests::builds()
        .trialled()
        .selected()
        .ids()
        .into_iter()
        .any(|b| b == build)
    {
        skip(
            &format!("internet_replay::java-own-access-point::{build}"),
            "not among the builds selected",
        );
        return;
    }
    let Some(die) = ngfxe_tests::die_or_skip(&format!("internet_replay::java-own-access-point::{build}"), build) else {
        return;
    };
    let dir = TempDir::new("java-own-ap")
        .expect("a scratch directory")
        .keep_if("NGFXE_INTERNET_KEEP");
    web_trial(&die, dir.path());
    relay_trial(build, OWN_AP_SCRIPT, ANSWERED_RH37, false, true, &die, dir.path());
}

/// The scenario `internet-served` (`--net content=served`: each page handed to the phone as the canned site serves
/// it) replays exactly in that setting: the log's header names it, and the replay's gateway prints "as served" for
/// every page without asking a host.
#[test]
#[ignore = "an as-served session's replay on two dies: cargo xtask validate --tier long (gate profile)"]
fn an_as_served_session_replays_with_the_network_off() {
    let mut ran = 0;
    let d = definitions();
    let builds = d.scenario("internet-served").expect("the scenario").builds.clone();
    for build in ngfxe_tests::builds()
        .trialled()
        .selected()
        .ids()
        .into_iter()
        .filter(|b| builds.iter().any(|g| g == b))
    {
        let Some(die) = ngfxe_tests::die_or_skip(&format!("internet_replay::internet-served::{build}"), build) else {
            continue;
        };
        let dir = TempDir::new(&format!("internet-served-{build}"))
            .expect("a scratch directory")
            .keep_if("NGFXE_INTERNET_KEEP");
        trial(&SERVED, build, &die, dir.path());
        ran += 1;
    }
    eprintln!("internet_replay (as served): {ran} build(s)");
}

/// The scenario `internet-page` (a canned page through the host's port, then a link on it) logs one answer per request
/// and replays with the network off, on a family A build (RH-20 04.08: HTTP through the proxy, the WML deck passed
/// through) and a family B build (RM-37 04.40: WSP after the settings over the air, the deck compiled to WBXML).
#[test]
#[ignore = "the internet replay on two dies: cargo xtask validate --tier long (gate profile)"]
fn a_canned_internets_pages_replay_with_the_network_off() {
    let mut ran = 0;
    let replayed = replay_builds();
    for build in ngfxe_tests::builds()
        .trialled()
        .selected()
        .ids()
        .into_iter()
        .filter(|b| replayed.iter().any(|g| g == b))
    {
        let Some(die) = ngfxe_tests::die_or_skip(&format!("internet_replay::{build}"), build) else {
            continue;
        };
        let dir = TempDir::new(&format!("internet-replay-{build}"))
            .expect("a scratch directory")
            .keep_if("NGFXE_INTERNET_KEEP");
        trial(&PAGE, build, &die, dir.path());
        ran += 1;
    }
    eprintln!("internet_replay: {ran} build(s)");
}
