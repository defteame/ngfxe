// SPDX-License-Identifier: MPL-2.0

//! Identified accessories at the Pop-Port on each tested UPP build, fitted when the phone is made (`--fit
//! pop-port=car-kit`) or plugged in while it runs. The phone switches the accessory's supply on (a GenIO pin on the UEM
//! boards, the UEMEK's output on the 3220 and the 5140), measures the line, reads the car kit's eight identity
//! registers and its inputs through the UPP's accessory-line engine, and writes three registers. And the charger, in a
//! phone that is off.
//!
//! Firmware trials (`--ignored`, the default tier's `accessory` step) on dies from `ngfxe factory`, each build skipped
//! without its die.

use std::fmt::Write as _;
use std::path::Path;

use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::say;
use ngfxe_tests::session::{checkpoint_hash, in_process, sections_differing};

/// 19.2 s of guest time: past the identification on every build (06.34 reads the identity at 0.68 s, the 3220
/// switches the supply on at 1.6 s).
const STEPS: u64 = 500_000_000;
/// The snapshot's build: the 6220's 06.34.
const SNAP_BUILD: &str = "rh20-0634";
/// Steps past the identification on 06.34 (its inputs read at 0.99 s).
const SNAP_STEPS: u64 = 40_000_000;
/// A step inside 06.34's identity reads (0.68 s to 0.87 s; about four of the eight read at 0.77 s).
const MID_READS: u64 = 20_000_000;

/// `run --flash DIE --mute` with `more`.
fn run(die: &Path, more: &[&str]) -> (u8, String, String) {
    let mut a = vec![
        String::from("run"),
        String::from("--flash"),
        die.display().to_string(),
        String::from("--mute"),
    ];
    a.extend(more.iter().map(|s| (*s).to_owned()));
    in_process(&a)
}

/// Where `board`'s Pop-Port switches the accessory supply: its `VOUT` line's point.
fn vout(board: &ngfxe_desc::Board) -> Option<ngfxe_desc::PointAt> {
    let c = ngfxe_desc::connector::find(board.connectors, "pop-port")?;
    c.points.iter().find(|p| p.line == "VOUT").map(|p| p.at)
}

fn line<'a>(text: &'a str, head: &str) -> Option<&'a str> {
    text.lines().find(|l| l.starts_with(head))
}

/// The car kit fitted on each tested UPP build whose accessory table holds it, on its recorded DSP: the build line
/// names where the board switches the supply; the report shows it powered, the identity registers and the inputs
/// read (the first one high, as at rest), and the three writes taken.
#[test]
#[ignore = "a firmware trial: the default tier's accessory step (cargo xtask validate --tier default)"]
fn the_car_kit_is_identified_on_every_build() {
    let test = "accessory_trial::the_car_kit_is_identified_on_every_build";
    let car_kit = ngfxe_desc::AccessoryIdentity {
        class: 2,
        ty: 1,
        version: 1,
    };
    let builds = ngfxe_tests::builds().family("upp").trialled().selected();
    let mut ran = 0;
    for b in builds.iter() {
        let id = b.build.id;
        if !b.build.accessory_ids.is_some_and(|t| t.holds(car_kit)) {
            say(&format!("{test}: {id}: its table holds no car kit, not fitted"));
            continue;
        }
        let Some(die) = ngfxe_tests::die_or_skip(&format!("{test} ({id})"), id) else {
            continue;
        };
        let steps = STEPS.to_string();
        let dsp = ngfxe_tests::recorded_dsp(id);
        let mut args = vec!["--steps", steps.as_str(), "--fit", "pop-port=car-kit"];
        args.extend(dsp.iter().map(String::as_str));
        let (rc, out, err) = run(&die, &args);
        assert_eq!(rc, 0, "{test}: {id}: the run: {err}");
        let built = line(&out, "accessory car-kit (2.1 v1) at the Pop-Port")
            .unwrap_or_else(|| panic!("{test}: {id}: no accessory line:\n{out}"));
        let supply = match vout(b.board().expect("its board")) {
            Some(ngfxe_desc::PointAt::Pin { pin }) => format!("its supply switched by GenIO {pin}"),
            Some(ngfxe_desc::PointAt::Companion { .. }) => {
                String::from("its supply switched by the UEMEK's device 2 register 0x19 bit 7")
            }
            other => panic!("{test}: {id}: the Pop-Port's VOUT at {other:?}"),
        };
        assert!(built.contains(&supply), "{test}: {id}: {built}");
        let report =
            line(&out, "accline   accessory ").unwrap_or_else(|| panic!("{test}: {id}: no accessory report:\n{out}"));
        assert!(
            report.starts_with("accline   accessory 2.1 v1: powered=1 ")
                && report.contains(" registers read=9 written=")
                && report.contains(" inputs=0x01 "),
            "{test}: {id}: {report}"
        );
        let written: u32 = report
            .split("written=")
            .nth(1)
            .and_then(|w| w.split_whitespace().next())
            .and_then(|n| n.parse().ok())
            .unwrap_or_default();
        assert!(written >= 3, "{test}: {id}: the three writes not taken: {report}");
        say(&format!("{test}: {id}: {report}"));
        ran += 1;
    }
    say(&format!("{test}: PASS on {ran} build(s)"));
}

/// A snapshot taken mid-identification and restored reaches the same machine as a straight run. Only a phone made
/// with the car kit has an `accline` section; one made without it refuses the snapshot.
#[test]
#[ignore = "a firmware trial: the default tier's accessory step (cargo xtask validate --tier default)"]
fn a_snapshot_mid_identification_restores_to_the_same_machine() {
    let test = "accessory_trial::a_snapshot_mid_identification_restores_to_the_same_machine";
    let Some(die) = ngfxe_tests::selected_die_or_skip(test, SNAP_BUILD) else {
        return;
    };
    let scratch = TempDir::new("accline").expect("a scratch directory");
    let dir = scratch.path();
    let p = |n: &str| dir.join(n).display().to_string();
    let (a, b1, b2, bare) = (p("a.snap"), p("b1.snap"), p("b2.snap"), p("bare.snap"));
    let (steps, mid, rest) = (
        SNAP_STEPS.to_string(),
        MID_READS.to_string(),
        (SNAP_STEPS - MID_READS).to_string(),
    );
    let dsp = ngfxe_tests::recorded_dsp(SNAP_BUILD);
    let dsp: Vec<&str> = dsp.iter().map(String::as_str).collect();
    let fit = [&["--fit", "pop-port=car-kit"][..], &dsp].concat();
    let ok = |r: &(u8, String, String), what: &str| assert_eq!(r.0, 0, "{test}: {what}: {}", r.2);
    let ra = run(&die, &[&["--steps", &steps, "--snapshot-out", &a][..], &fit].concat());
    ok(&ra, "run A");
    let b = run(&die, &[&["--steps", &mid, "--snapshot-out", &b1][..], &fit].concat());
    ok(&b, "run B to mid-identification");
    // mid-identification: some of the eight identity registers read, not all
    let at = line(&b.1, "accline   accessory ").unwrap_or_default().to_owned();
    let read: u32 = at
        .split("registers read=")
        .nth(1)
        .and_then(|r| r.split_whitespace().next())
        .and_then(|n| n.parse().ok())
        .unwrap_or_else(|| panic!("{test}: no accessory report at {MID_READS}: {at}"));
    assert!(
        (1..8).contains(&read),
        "{test}: not mid-identification at {MID_READS}: {at}"
    );
    let rb = run(
        &die,
        &[
            &["--snapshot-in", &b1, "--steps", &rest, "--snapshot-out", &b2][..],
            &fit,
        ]
        .concat(),
    );
    ok(&rb, "run B restored");
    assert_eq!(
        line(&rb.1, "accline   accessory "),
        line(&ra.1, "accline   accessory "),
        "{test}: the restored run's accessory"
    );
    let (sa, sb) = (std::fs::read(&a).expect("A"), std::fs::read(&b2).expect("B"));
    assert_eq!(sections_differing(&sa, &sb), "", "{test}: A and B differ");
    let has_accline = |bytes: &[u8]| {
        ngfxe_emu_state::d4sn::File::parse(bytes, "snap")
            .expect("a snapshot")
            .section("accline")
            .is_some()
    };
    assert!(has_accline(&sa), "{test}: no accline section");
    let r = run(&die, &[&["--steps", "4M", "--snapshot-out", &bare][..], &dsp].concat());
    ok(&r, "a run with nothing fitted");
    assert!(
        line(&r.1, "accline").is_none() && line(&r.1, "accessory ").is_none(),
        "{test}: an accessory's lines with nothing fitted"
    );
    let sbare = std::fs::read(&bare).expect("bare");
    assert!(!has_accline(&sbare), "{test}: an accline section with nothing fitted");
    // restored into a phone made without the car kit: refused (the options' identity differs)
    let r = run(&die, &[&["--snapshot-in", &b1, "--steps", "1M"][..], &dsp].concat());
    assert_ne!(r.0, 0, "{test}: a car kit's snapshot restored with nothing fitted");
    say(&format!("{test}: PASS"));
}

/// The car kit's, the headset's and the loopset's identities.
const CAR_KIT: ngfxe_desc::AccessoryIdentity = ngfxe_desc::AccessoryIdentity {
    class: 2,
    ty: 1,
    version: 1,
};
const HEADSET: ngfxe_desc::AccessoryIdentity = ngfxe_desc::AccessoryIdentity {
    class: 1,
    ty: 1,
    version: 1,
};
const LOOPSET: ngfxe_desc::AccessoryIdentity = ngfxe_desc::AccessoryIdentity {
    class: 1,
    ty: 2,
    version: 1,
};

/// The arguments for a phone made as the apps make one: the Pop-Port's line from
/// `ngfxe_app_model::options::PhoneOptions::apply` on a board whose Pop-Port takes identified accessories, on LLE.
fn as_the_apps_make_it() -> Vec<String> {
    let mut o = ngfxe_emu_proto::options::SessionOptions::default();
    ngfxe_app_model::options::PhoneOptions::default().apply(
        &mut o,
        ngfxe_app_model::options::BoardTraits {
            pop_port: true,
            ..ngfxe_app_model::options::BoardTraits::default()
        },
    );
    let mut args: Vec<String> = o
        .board
        .fitted
        .iter()
        .flat_map(|f| [String::from("--fit"), f.spelling()])
        .collect();
    args.extend(["--dsp", "lle"].map(String::from));
    args
}

/// At the idle screen: the car kit in (its icon), out (the plain idle screen, no key pressed), the loopset in (another
/// icon).
const LIVE: &str = "\
screen idle settle=100M timeout=1500M
plug car-kit
screen idle-car-kit settle=50M timeout=1500M new
unplug pop-port
screen idle-out settle=50M timeout=1500M new
plug loopset
screen idle-loopset settle=50M timeout=1500M new
end
";

/// On each tested UPP build whose accessory table holds both, made as the apps make it: the car kit plugged in while
/// the phone runs shows its icon, pulled out leaves the plain idle screen, and the loopset shows another icon. A phone
/// started with the car kit in comes up with its icon.
#[test]
#[ignore = "a firmware trial: the default tier's accessory step (cargo xtask validate --tier default)"]
fn the_accessories_plug_in_and_out_while_the_phone_runs_on_every_build() {
    let test = "accessory_trial::the_accessories_plug_in_and_out_while_the_phone_runs_on_every_build";
    let builds = ngfxe_tests::builds().family("upp").trialled().selected();
    let scratch = TempDir::new("accline-live").expect("a scratch directory");
    let dir = scratch.path();
    let scn = dir.join("live.scn");
    std::fs::write(&scn, LIVE).expect("the script written");
    let start = dir.join("start.scn");
    std::fs::write(&start, "screen idle settle=100M timeout=1500M\nend\n").expect("the script written");
    let made = as_the_apps_make_it();
    let mut ran = 0;
    for b in builds.iter() {
        let id = b.build.id;
        if !b
            .build
            .accessory_ids
            .is_some_and(|t| t.holds(CAR_KIT) && t.holds(LOOPSET))
        {
            say(&format!(
                "{test}: {id}: its table holds no car kit and loopset, not plugged"
            ));
            continue;
        }
        let Some(die) = ngfxe_tests::die_or_skip(&format!("{test} ({id})"), id) else {
            continue;
        };
        let mut args: Vec<&str> = made.iter().map(String::as_str).collect();
        let scn_s = scn.display().to_string();
        args.extend(["--steps", "3G", "--scenario", &scn_s]);
        let (rc, out, err) = run(&die, &args);
        let scn_lines = || {
            out.lines()
                .filter(|l| l.starts_with("SCN"))
                .collect::<Vec<_>>()
                .join("\n")
        };
        assert_eq!(rc, 0, "{test}: {id}: the run: {err}\n{}", scn_lines());
        let h = |n: &str| {
            checkpoint_hash(&out, n).unwrap_or_else(|| panic!("{test}: {id}: no {n} checkpoint:\n{}", scn_lines()))
        };
        let (idle, car, gone, loop_) = (h("idle"), h("idle-car-kit"), h("idle-out"), h("idle-loopset"));
        assert_ne!(idle, car, "{test}: {id}: no car kit's icon");
        assert_eq!(
            idle, gone,
            "{test}: {id}: the car kit pulled out, the idle screen not the idle's again"
        );
        assert!(loop_ != idle && loop_ != car, "{test}: {id}: no loopset's icon");
        let plugs: Vec<&str> = out
            .lines()
            .filter(|l| l.starts_with("ACCESSORY "))
            .map(|l| l.rsplit(' ').next().unwrap_or(""))
            .collect();
        assert_eq!(plugs, ["in", "out", "in"], "{test}: {id}: the accessories' edges");
        // started with the car kit on the line at its first step: identified as the phone comes up
        let mut args: Vec<&str> = made.iter().map(String::as_str).collect();
        let start_s = start.display().to_string();
        args.extend(["--steps", "2G", "--plug", "1:pop-port=car-kit", "--scenario", &start_s]);
        let (rc, out, err) = run(&die, &args);
        assert_eq!(rc, 0, "{test}: {id}: the run started with the car kit: {err}");
        assert_eq!(
            checkpoint_hash(&out, "idle"),
            Some(car),
            "{test}: {id}: started with the car kit, its idle screen not the car kit's"
        );
        say(&format!(
            "{test}: {id}: idle {idle}, the car kit {car}, out {gone}, the loopset {loop_}; started with it {car}"
        ));
        ran += 1;
    }
    say(&format!("{test}: PASS on {ran} build(s)"));
}

/// The accessories left in at the idle screen, one after the other: the screen's hash taken [`LEFT_IN`] times, 40M steps
/// apart, over more than twelve seconds; then pulled out, which the phone notices by itself. The same looks at the end,
/// with nothing in the port.
fn left_in() -> String {
    let mut s = String::from("screen idle settle=100M timeout=1500M\n");
    for a in ["identified-headset", "loopset"] {
        let _ = writeln!(s, "plug {a}\nscreen {a} settle=20M timeout=1500M new");
        for n in 0..LEFT_IN {
            let _ = writeln!(s, "wait 40M\nmark {a}-{n}");
        }
        let _ = writeln!(s, "unplug pop-port\nscreen no-{a} settle=50M timeout=1500M new");
    }
    for n in 0..LEFT_IN {
        let _ = writeln!(s, "wait 40M\nmark no-loopset-{n}");
    }
    s.push_str("end\n");
    s
}

/// The looks at the idle screen with an accessory left in, and with none.
const LEFT_IN: u32 = 8;

/// On each tested UPP build whose accessory table holds the loopset, made as the apps make it: a headset that names
/// itself, then a loopset, left in at the idle screen for more than twelve seconds shows its icon and nothing else. With
/// its button's line low at rest, the phone took the button for held and began voice dialling within two seconds.
///
/// A phone may have a screen saver, as the 6020's 03.52 has ten seconds after the last event: where the idle screen with
/// nothing in the port turns into another by itself, the looks from the one before that on say nothing.
#[test]
#[ignore = "a firmware trial: the default tier's accessory step (cargo xtask validate --tier default)"]
fn an_accessory_left_in_presses_no_button_on_every_build() {
    let test = "accessory_trial::an_accessory_left_in_presses_no_button_on_every_build";
    let builds = ngfxe_tests::builds().family("upp").trialled().selected();
    let scratch = TempDir::new("accline-left-in").expect("a scratch directory");
    let scn = scratch.path().join("left.scn");
    std::fs::write(&scn, left_in()).expect("the script written");
    let scn = scn.display().to_string();
    let made = as_the_apps_make_it();
    let mut ran = 0;
    let mut wrong = Vec::new();
    for b in builds.iter() {
        let id = b.build.id;
        if !b.build.accessory_ids.is_some_and(|t| t.holds(LOOPSET)) {
            say(&format!("{test}: {id}: its table holds no loopset, not plugged"));
            continue;
        }
        let Some(die) = ngfxe_tests::die_or_skip(&format!("{test} ({id})"), id) else {
            continue;
        };
        let mut args: Vec<&str> = made.iter().map(String::as_str).collect();
        args.extend(["--steps", "3G", "--scenario", &scn]);
        let (rc, out, err) = run(&die, &args);
        assert_eq!(rc, 0, "{test}: {id}: the run: {err}");
        // the first look at another screen than the one `at` stopped at
        let other = |at: &str| {
            let shown = checkpoint_hash(&out, at).unwrap_or_else(|| panic!("{test}: {id}: no {at} checkpoint"));
            let look = |n: u32| {
                let l =
                    line(&out, &format!("SCN mark   {at}-{n} ")).unwrap_or_else(|| panic!("{test}: {id}: no look {n}"));
                l.contains(&format!(" hash={shown} "))
            };
            let other = (0..LEFT_IN).find(|&n| !look(n));
            say(&format!("{test}: {id}: {at} {shown}, another screen at look {other:?}"));
            other
        };
        let saver = other("no-loopset");
        for a in ["identified-headset", "loopset"] {
            if let Some(n) = other(a)
                && saver.is_none_or(|s| n + 1 < s)
            {
                wrong.push(format!("{id}: {a}, look {n}"));
            }
        }
        ran += 1;
    }
    assert!(
        wrong.is_empty(),
        "{test}: another screen by itself: {}",
        wrong.join("; ")
    );
    say(&format!("{test}: PASS on {ran} build(s)"));
}

/// The step the network calls the phone at: every build has its idle screen and the headset by then.
const CALL_AT: &str = "1600M:+15550123";
/// The headset that names itself put in at the idle screen; the phone rings, and the headset's button is pressed, and
/// once more eight seconds on. The ringing screen never stands still on some phones, so the script waits a time that is
/// past the call on every build.
const ANSWER: &str = "\
screen idle settle=100M timeout=1500M
plug identified-headset
screen headset settle=20M timeout=1500M new
wait 1700M
mark ringing
key hook hold=5M
wait 200M
mark talking
key hook hold=5M
wait 200M
mark ended
end
";

/// On each tested UPP build whose accessory table holds the headset that names itself, made as the apps make it: the
/// headset's own button, the hook key, answers a call and ends it.
#[test]
#[ignore = "a firmware trial: the default tier's accessory step (cargo xtask validate --tier default)"]
fn the_button_of_a_headset_that_names_itself_answers_and_ends_a_call_on_every_build() {
    let test = "accessory_trial::the_button_of_a_headset_that_names_itself_answers_and_ends_a_call_on_every_build";
    let builds = ngfxe_tests::builds().family("upp").trialled().selected();
    let scratch = TempDir::new("accline-answer").expect("a scratch directory");
    let scn = scratch.path().join("answer.scn");
    std::fs::write(&scn, ANSWER).expect("the script written");
    let scn = scn.display().to_string();
    let made = as_the_apps_make_it();
    let mut ran = 0;
    let mut wrong = Vec::new();
    for b in builds.iter() {
        let id = b.build.id;
        if !b.build.accessory_ids.is_some_and(|t| t.holds(HEADSET)) {
            say(&format!("{test}: {id}: its table holds no such headset, not plugged"));
            continue;
        }
        let Some(die) = ngfxe_tests::die_or_skip(&format!("{test} ({id})"), id) else {
            continue;
        };
        let mut args: Vec<&str> = made.iter().map(String::as_str).collect();
        args.extend(["--steps", "3G", "--call-in", CALL_AT, "--scenario", &scn]);
        let (rc, out, err) = run(&die, &args);
        assert_eq!(rc, 0, "{test}: {id}: the run: {err}");
        let of_call = |l: &&str| l.starts_with("NET ") && l.contains("call");
        let said: Vec<&str> = out.lines().filter(of_call).collect();
        let answered = said.iter().any(|l| l.contains("the phone answers: call active"));
        let ended = said.iter().any(|l| l.contains("cleared by the phone"));
        say(&format!(
            "{test}: {id}: answered {answered}, ended {ended}: {}",
            said.join(" | ")
        ));
        if !(answered && ended) {
            wrong.push(id);
        }
        ran += 1;
    }
    assert!(
        wrong.is_empty(),
        "{test}: not answered, or not ended: {}",
        wrong.join(", ")
    );
    say(&format!("{test}: PASS on {ran} build(s)"));
}

/// A snapshot of a phone made without the Pop-Port's line (by older apps) restores onto a phone made as the apps make
/// it: the line is added with nothing on it, the `restored` line reports it, and a car kit plugged in shows its icon.
#[test]
#[ignore = "a firmware trial: the default tier's accessory step (cargo xtask validate --tier default)"]
fn a_snapshot_of_a_phone_made_without_the_line_runs_on_with_it() {
    let test = "accessory_trial::a_snapshot_of_a_phone_made_without_the_line_runs_on_with_it";
    let Some(die) = ngfxe_tests::selected_die_or_skip(test, SNAP_BUILD) else {
        return;
    };
    let scratch = TempDir::new("accline-before").expect("a scratch directory");
    let dir = scratch.path();
    let before = dir.join("before.snap").display().to_string();
    let scn = dir.join("plug.scn");
    std::fs::write(
        &scn,
        "screen idle settle=50M timeout=1500M\nplug car-kit\nscreen idle-car-kit settle=50M timeout=1500M new\nend\n",
    )
    .expect("the script written");
    let made = as_the_apps_make_it();
    let dsp: Vec<&str> = made.iter().skip_while(|a| *a != "--dsp").map(String::as_str).collect();
    // made without the line: no --fit
    let r = run(
        &die,
        &[&["--steps", "600M", "--snapshot-out", &before][..], &dsp].concat(),
    );
    assert_eq!(r.0, 0, "{test}: the phone without the line: {}", r.2);
    let scn_s = scn.display().to_string();
    let mut args: Vec<&str> = made.iter().map(String::as_str).collect();
    args.extend(["--snapshot-in", &before, "--steps", "1500M", "--scenario", &scn_s]);
    let (rc, out, err) = run(&die, &args);
    let scn_lines = || {
        out.lines()
            .filter(|l| l.starts_with("SCN"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert_eq!(rc, 0, "{test}: restored with the line: {err}\n{}", scn_lines());
    assert!(
        out.lines().any(|l| l.starts_with("restored  ")
            && l.ends_with("made without its Pop-Port's accessory line: restored with the line, nothing on it")),
        "{test}: the restored line:\n{}",
        out.lines()
            .filter(|l| l.starts_with("restored"))
            .collect::<Vec<_>>()
            .join("\n")
    );
    let (idle, car) = (checkpoint_hash(&out, "idle"), checkpoint_hash(&out, "idle-car-kit"));
    assert!(
        idle.is_some() && car.is_some() && idle != car,
        "{test}: no car kit's icon:\n{}",
        scn_lines()
    );
    say(&format!("{test}: PASS (idle {idle:?}, the car kit {car:?})"));
}

/// A phone switched off by its key and charging, one build of each way its mode manager restarts it: the reason kept in
/// memory (the 1100, the 1600, the 2300), the constant 0x0C (the 6220).
const CHARGED_OFF: [&str; 4] = ["rh18-v0811", "rh64-v0702", "rm4-v0811", "rh20-0634"];

/// How often the network took the phone in, in `ngfxe run`'s report.
fn taken_in(out: &str) -> Option<u32> {
    let cell = out.lines().find(|l| l.starts_with("vnet: cell "))?;
    let n = cell.split("lu-accept=").nth(1)?;
    n.split_whitespace().next()?.parse().ok()
}

/// Switched off, the charger put in, then its power key pressed at the charging picture: the phone restarts into its
/// normal mode by a reset, which the machine performs as one the firmware planned; it comes up, the network takes it in
/// again and it runs on. (Up first: it ends the 1600's screen saver.)
#[test]
#[ignore = "a firmware trial: the default tier's accessory step (cargo xtask validate --tier default)"]
fn a_phone_that_charges_while_off_switches_on_at_its_key() {
    let test = "accessory_trial::a_phone_that_charges_while_off_switches_on_at_its_key";
    let scratch = TempDir::new("charged-off").expect("a scratch directory");
    let builds = ngfxe_tests::builds().family("upp").trialled().selected();
    let mut ran = 0;
    for b in builds.iter().filter(|b| CHARGED_OFF.contains(&b.build.id)) {
        let id = b.build.id;
        let Some(die) = ngfxe_tests::die_or_skip(&format!("{test} ({id})"), id) else {
            continue;
        };
        let keys = b.board().expect("its board").keys;
        let (_, power) = keys.with(ngfxe_desc::KeyFunction::Power).expect("its power key");
        let power = power.name;
        let scn = scratch.path().join(format!("{id}.scn"));
        std::fs::write(
            &scn,
            format!(
                "wait 900M\nkey up\nwait 100M\nkey {power} hold=80M\noff timeout=2000M\nwait 100M\n\
                 plug charger into charger-jack\nwait 1000M\nmark charging\nkey {power} hold=80M\nwait 1000M\n\
                 mark on\nend\n"
            ),
        )
        .expect("the script written");
        let scn = scn.display().to_string();
        let (rc, out, err) = run(&die, &["--steps", "8G", "--scenario", &scn]);
        let told = || {
            out.lines()
                .filter(|l| ["SCN", "power", "RESET"].iter().any(|h| l.starts_with(h)))
                .collect::<Vec<_>>()
                .join("\n")
        };
        assert_eq!(rc, 0, "{test}: {id}: the run: {err}\n{}", told());
        let resets = out.lines().filter(|l| l.starts_with("RESET ")).count();
        let planned = out.lines().filter(|l| l.contains("a planned reset")).count();
        assert_eq!(
            (resets, planned),
            (1, 1),
            "{test}: {id}: one planned reset:\n{}",
            told()
        );
        assert_eq!(
            taken_in(&out),
            Some(2),
            "{test}: {id}: the network took it in before and after:\n{}",
            told()
        );
        say(&format!("{test}: {id}: on again at {power}"));
        ran += 1;
    }
    say(&format!("{test}: PASS on {ran} build(s)"));
}
