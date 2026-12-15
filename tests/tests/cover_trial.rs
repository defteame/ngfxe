// SPDX-License-Identifier: MPL-2.0

//! Covers fitted when the phone is made (`ngfxe run --fit cover=…`): the 3220's Fun Shell found, powered, read and
//! linked by 06.22, its push of a Java app (`--cover-suite`), snapshots mid-read and mid-push, the `lcif` policy for a
//! pushed app, and the 5140's GPS shell. 06.22 switches the cover's supply on when the start-up timer expires
//! (11.33 s) and reads the cover 1.95 s later.
//!
//! Firmware trials (`--ignored`, the default tier's `cover` step) on the `rh37-v0622` and `npl5-v0317` dies from
//! `ngfxe factory`, skipped without them; the probe test also needs `cargo xtask midlets`.

use std::path::Path;

use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::say;
use ngfxe_tests::session::{in_process, sections_differing};
use ngfxe_tests::skip::skip;

/// The 3220's 06.22.
const BUILD: &str = "rh37-v0622";
/// 15.4 s of guest time: past the cover's first read (13.30 s).
const STEPS: u64 = 400_000_000;
/// Just past 06.22's link machine (at `0x011C83D4`) storing state 4, linked: the phone's state, not the cover's log of
/// it [C:fw].
const PHONE_LINKED_PC: &str = "0x011C85CA";
/// The Java app the cover holds.
const SUITE: &str = "CoverTrial";
/// Past the cover's push of [`SUITE`]: on 06.22 the link is made at 346 M and the 2,327-byte JAR pushed before 550 M.
const PUSH_STEPS: u64 = 600_000_000;
/// Inside the push: on 06.22, 640 of the JAR's 2,327 bytes written at 420 M.
const MID_PUSH: u64 = 420_000_000;
/// A step inside the first read's 26 bytes (13.2981 s, 12 read). On 06.22 at behaviour 31 the read runs from about
/// 345.73 M (2 read) to 345.79 M (all 26), run ends 10 K steps apart [C:run].
const MID_READ: u64 = 345_750_000;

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

fn line<'a>(text: &'a str, head: &str) -> Option<&'a str> {
    text.lines().find(|l| l.starts_with(head))
}

/// With the Fun Shell fitted: its build line, the supply on, the first read answered in full (10-bit address `0x1FC`,
/// a repeated start, 26 bytes) and the phone's link machine linked. With nothing fitted: no cover line.
#[test]
#[ignore = "a firmware trial: the default tier's cover step (cargo xtask validate --tier default)"]
fn the_fun_shell_is_found_powered_and_read() {
    let test = "cover_trial::the_fun_shell_is_found_powered_and_read";
    let Some(die) = ngfxe_tests::selected_die_or_skip(test, BUILD) else {
        return;
    };
    let steps = STEPS.to_string();
    let (rc, out, err) = run(
        &die,
        &[
            "--steps",
            &steps,
            "--fit",
            "cover=fun-shell",
            "--watch",
            PHONE_LINKED_PC,
            "--watch-max",
            "1",
        ],
    );
    assert_eq!(rc, 0, "{test}: the run: {err}");
    let build = line(&out, "cover     the Fun Shell").unwrap_or_else(|| panic!("{test}: no cover build line:\n{out}"));
    assert!(
        build.contains("SCL = GenIO 2, SDA = GenIO 22, INT = GenIO 25, VOUT = GenIO 18"),
        "{test}: {build}"
    );
    // the supply switched twice by the power-up self-test, then at 11.33 s; the three-frame handshake (the cover's
    // indication read, the phone's offer written, the cover's response read)
    let report = line(&out, "cover     attached=").unwrap_or_else(|| panic!("{test}: no cover report:\n{out}"));
    assert_eq!(
        report, "cover     attached=1 powered=1 power-ups=3 addressed=9 unanswered=0 bytes read=92 written=12",
        "{test}"
    );
    // the phone linked: its link machine stores state 4 once, on the cover's response (byte 6 = 2; any other value
    // sends it back to waiting for an indication)
    let watched = format!("watch     {PHONE_LINKED_PC} hits=1");
    assert!(
        out.lines().any(|l| l.trim_end() == watched),
        "{test}: the phone's link machine never reached its linked state:\n{}",
        out.lines()
            .filter(|l| l.starts_with("watch") || l.starts_with("cover"))
            .collect::<Vec<_>>()
            .join("\n")
    );
    let link = line(&out, "cover     link ").unwrap_or_else(|| panic!("{test}: no cover link line:\n{out}"));
    assert_eq!(
        link, "cover     link linked: frames to the phone 2, from it 1 (0 not whole)",
        "{test}"
    );
    let (rc, out, err) = run(&die, &["--steps", "40M"]);
    assert_eq!(rc, 0, "{test}: the run without the cover: {err}");
    assert!(
        line(&out, "cover ").is_none(),
        "{test}: a cover line with nothing fitted"
    );
    say(&format!("{test}: PASS"));
}

/// A snapshot taken mid-read and restored reaches the same machine as a straight run. Only a phone made with the
/// cover has a `cover` section.
#[test]
#[ignore = "a firmware trial: the default tier's cover step (cargo xtask validate --tier default)"]
fn a_snapshot_mid_read_restores_to_the_same_machine() {
    let test = "cover_trial::a_snapshot_mid_read_restores_to_the_same_machine";
    let Some(die) = ngfxe_tests::selected_die_or_skip(test, BUILD) else {
        return;
    };
    let scratch = TempDir::new("cover").expect("a scratch directory");
    let dir = scratch.path();
    let p = |n: &str| dir.join(n).display().to_string();
    let (a, b1, b2, bare) = (p("a.snap"), p("b1.snap"), p("b2.snap"), p("bare.snap"));
    let (steps, mid, rest) = (STEPS.to_string(), MID_READ.to_string(), (STEPS - MID_READ).to_string());
    let fit = ["--fit", "cover=fun-shell"];
    let ok = |r: (u8, String, String), what: &str| assert_eq!(r.0, 0, "{test}: {what}: {}", r.2);
    ok(
        run(&die, &[&["--steps", &steps, "--snapshot-out", &a][..], &fit].concat()),
        "run A",
    );
    let b = run(&die, &[&["--steps", &mid, "--snapshot-out", &b1][..], &fit].concat());
    let at = line(&b.1, "cover     attached=").unwrap_or_default().to_owned();
    ok(b, "run B to mid-read");
    // mid-read: some of the 26 bytes read, not all
    let read: u32 = at
        .split("bytes read=")
        .nth(1)
        .and_then(|r| r.split_whitespace().next())
        .and_then(|n| n.parse().ok())
        .unwrap_or_else(|| panic!("{test}: no cover report at {MID_READ}: {at}"));
    assert!((1..26).contains(&read), "{test}: not mid-read at {MID_READ}: {at}");
    ok(
        run(
            &die,
            &[
                &["--snapshot-in", &b1, "--steps", &rest, "--snapshot-out", &b2][..],
                &fit,
            ]
            .concat(),
        ),
        "run B restored",
    );
    let (sa, sb) = (std::fs::read(&a).expect("A"), std::fs::read(&b2).expect("B"));
    assert_eq!(sections_differing(&sa, &sb), "", "{test}: A and B differ");
    let has_cover = |bytes: &[u8]| {
        ngfxe_emu_state::d4sn::File::parse(bytes, "snap")
            .expect("a snapshot")
            .section("cover")
            .is_some()
    };
    assert!(has_cover(&sa), "{test}: no cover section");
    ok(
        run(&die, &["--steps", "40M", "--snapshot-out", &bare]),
        "a run with nothing fitted",
    );
    let sbare = std::fs::read(&bare).expect("bare");
    assert!(!has_cover(&sbare), "{test}: a cover section with nothing fitted");
    say(&format!("{test}: PASS"));
}

/// `--fit` is refused for an accessory with no model (the headset), a connector the board lacks, and a connector
/// with no accessory named.
#[test]
#[ignore = "a firmware trial: the default tier's cover step (cargo xtask validate --tier default)"]
fn fit_is_refused_where_it_cannot_fit() {
    let test = "cover_trial::fit_is_refused_where_it_cannot_fit";
    let Some(die) = ngfxe_tests::selected_die_or_skip(test, BUILD) else {
        return;
    };
    let (rc, _, err) = run(&die, &["--steps", "1M", "--fit", "pop-port=headset"]);
    assert_ne!(rc, 0, "{test}: a headset fitted");
    assert!(
        err.contains("--fit pop-port=headset: the headset has no model of its own"),
        "{test}: {err}"
    );
    let (rc, _, err) = run(&die, &["--steps", "1M", "--fit", "lid=fun-shell"]);
    assert_ne!(rc, 0, "{test}: an unknown connector");
    assert!(err.contains("has no connector lid"), "{test}: {err}");
    let (rc, _, err) = run(&die, &["--steps", "1M", "--fit", "cover"]);
    assert_ne!(rc, 0, "{test}: no accessory");
    assert!(err.contains("want CONNECTOR=ACCESSORY"), "{test}: {err}");
    say(&format!("{test}: PASS"));
}

/// Writes the cover's MIDlet (`ngfxe_content::fixture`) as a JAD and JAR into `dir`; returns the JAD's path.
fn suite_in(dir: &Path) -> String {
    let jar = ngfxe_content::fixture::jar(SUITE, 0x00FF00, "");
    let jad = ngfxe_content::fixture::jad(SUITE, &jar, &format!("{SUITE}.jar"));
    std::fs::write(dir.join(format!("{SUITE}.jar")), &jar).expect("the JAR written");
    let path = dir.join(format!("{SUITE}.jad"));
    std::fs::write(&path, &jad).expect("the JAD written");
    path.display().to_string()
}

/// The Fun Shell pushes its Java app once linked: folder, JAD and JAR made in Applications, every write taken, each
/// CRC matching. A snapshot taken mid-push and restored with the same app reaches the same machine as a straight run;
/// restored without the app it is refused, naming the cover.
#[test]
#[ignore = "a firmware trial: the default tier's cover step (cargo xtask validate --tier default)"]
fn the_fun_shell_pushes_its_suite_and_a_snapshot_mid_push_restores() {
    let test = "cover_trial::the_fun_shell_pushes_its_suite_and_a_snapshot_mid_push_restores";
    let Some(die) = ngfxe_tests::selected_die_or_skip(test, BUILD) else {
        return;
    };
    let scratch = TempDir::new("cover-push").expect("a scratch directory");
    let dir = scratch.path();
    let jad = suite_in(dir);
    let p = |n: &str| dir.join(n).display().to_string();
    let (a, b1, b2) = (p("a.snap"), p("b1.snap"), p("b2.snap"));
    let (steps, mid, rest) = (
        PUSH_STEPS.to_string(),
        MID_PUSH.to_string(),
        (PUSH_STEPS - MID_PUSH).to_string(),
    );
    let fit = ["--fit", "cover=fun-shell", "--cover-suite", &jad];
    let push_line = |out: &str| line(out, "cover     push ").unwrap_or_default().to_owned();
    // A: straight through
    let r = run(&die, &[&["--steps", &steps, "--snapshot-out", &a][..], &fit].concat());
    assert_eq!(r.0, 0, "{test}: run A: {}", r.2);
    let done = push_line(&r.1);
    assert!(
        done.starts_with(&format!("cover     push {SUITE}: done: {SUITE}.jad ("))
            && done.contains(&format!("{SUITE}.jar (")),
        "{test}: the push not done by {PUSH_STEPS}: {done}"
    );
    // B: to mid-push, then restored with the same suite
    let r = run(&die, &[&["--steps", &mid, "--snapshot-out", &b1][..], &fit].concat());
    assert_eq!(r.0, 0, "{test}: run B to mid-push: {}", r.2);
    let at = push_line(&r.1);
    assert!(at.contains(": writing "), "{test}: not mid-push at {MID_PUSH}: {at}");
    let r = run(
        &die,
        &[
            &["--snapshot-in", &b1, "--steps", &rest, "--snapshot-out", &b2][..],
            &fit,
        ]
        .concat(),
    );
    assert_eq!(r.0, 0, "{test}: run B restored: {}", r.2);
    assert_eq!(push_line(&r.1), done, "{test}: the restored push's end");
    let (sa, sb) = (std::fs::read(&a).expect("A"), std::fs::read(&b2).expect("B"));
    assert_eq!(sections_differing(&sa, &sb), "", "{test}: A and B differ");
    let r = run(
        &die,
        &["--snapshot-in", &b1, "--steps", "1M", "--fit", "cover=fun-shell"],
    );
    assert_ne!(r.0, 0, "{test}: a mid-push snapshot restored without its suite");
    assert!(r.2.contains("cover"), "{test}: the refusal: {}", r.2);
    say(&format!("{test}: PASS"));
}

/// `--cover-suite` is refused without a cover fitted, and for a JAD whose JAR is not beside it.
#[test]
#[ignore = "a firmware trial: the default tier's cover step (cargo xtask validate --tier default)"]
fn cover_suite_is_refused_in_words() {
    let test = "cover_trial::cover_suite_is_refused_in_words";
    let Some(die) = ngfxe_tests::selected_die_or_skip(test, BUILD) else {
        return;
    };
    let scratch = TempDir::new("cover-suite").expect("a scratch directory");
    let dir = scratch.path();
    let jad = suite_in(dir);
    let (rc, _, err) = run(&die, &["--steps", "1M", "--cover-suite", &jad]);
    assert_ne!(rc, 0, "{test}: a suite with no cover");
    assert!(
        err.contains("--cover-suite: no cover is fitted to hold it"),
        "{test}: {err}"
    );
    std::fs::remove_file(dir.join(format!("{SUITE}.jar"))).expect("the JAR removed");
    let (rc, _, err) = run(
        &die,
        &["--steps", "1M", "--fit", "cover=fun-shell", "--cover-suite", &jad],
    );
    assert_ne!(rc, 0, "{test}: a JAD without its JAR");
    assert!(err.contains(&format!("{SUITE}.jar: cannot open")), "{test}: {err}");
    say(&format!("{test}: PASS"));
}

/// The lcif probe's JAD from `cargo xtask midlets` (`<target>/midlets/lcif-probe/`), or `None` after a skip.
fn lcif_probe(test: &str) -> Option<String> {
    let target = Path::new(env!("CARGO_TARGET_TMPDIR")).parent()?.to_path_buf();
    let jad = target.join("midlets").join("lcif-probe").join("lcif-probe.jad");
    if jad.is_file() {
        Some(jad.display().to_string())
    } else {
        skip(
            test,
            &format!(
                "no {}: build it with `cargo xtask midlets` (a JDK 8 and ProGuard)",
                jad.display()
            ),
        );
        None
    }
}

/// Opens the pushed probe from the idle screen: Menu › Applications › Collection › Select application (the unset clock
/// asks for the time, zone and date first), the probe listed first ([`PROBE_LISTED`]), Open, its form
/// ([`PROBE_REFUSED`]). The push ends long before the menu opens.
const OPEN_PROBE: &str = "\
screen idle region=0,112,128,16 settle=100M timeout=1500M
wait 350M
key select
key down
key down
key down
key down
key down
key down
key down
wait 60M
key select
wait 60M
key down
key select
wait 100M
key select
wait 400M
key select
wait 100M
key select
wait 100M
key select
wait 400M
screen listed region=0,0,128,128 expect=5273A37C3CF6C22C timeout=600M
key select
screen refused region=0,0,128,128 expect=17401D5FB70D051E timeout=1500M
end
";
/// The screen hash of Applications › Collection with the lcif probe listed first, the same as with the probe
/// installed over the cable [C:run]. The two are hashes of the firmware's frame (`region=0,0,128,128`), the glass's
/// border round it left out.
const PROBE_LISTED: u64 = 0x5273_A37C_3CF6_C22C;
/// The probe's form, refused: "permission 0 / open failed / java.lang.SecurityException: Access denied" [C:run].
const PROBE_REFUSED: u64 = 0x1740_1D5F_B70D_051E;

/// The unsigned lcif probe pushed by the Fun Shell is listed in Applications › Collection, runs and is refused `lcif`
/// (`Connector.open("lcif://GAME/joystick/1.0")` throws `SecurityException`), as KIJ000297 says of an unsigned cover
/// application and as over the cable [C:run].
#[test]
#[ignore = "a firmware trial: the default tier's cover step (cargo xtask validate --tier default)"]
fn the_pushed_unsigned_probe_is_refused_lcif() {
    let test = "cover_trial::the_pushed_unsigned_probe_is_refused_lcif";
    let Some(die) = ngfxe_tests::selected_die_or_skip(test, BUILD) else {
        return;
    };
    let Some(jad) = lcif_probe(test) else { return };
    let scratch = TempDir::new("cover-probe").expect("a scratch directory");
    let dir = scratch.path();
    let scn = dir.join("open-probe.scn");
    std::fs::write(&scn, OPEN_PROBE).expect("the scenario written");
    let scn = scn.display().to_string();
    let (rc, out, err) = run(
        &die,
        &[
            "--steps",
            "4000M",
            "--fit",
            "cover=fun-shell",
            "--cover-suite",
            &jad,
            "--scenario",
            &scn,
        ],
    );
    assert_eq!(rc, 0, "{test}: the run (the scenario's checkpoints): {err}\n{out}");
    let push = line(&out, "cover     push ").unwrap_or_default();
    assert!(push.starts_with("cover     push lcif probe: done: "), "{test}: {push}");
    for (name, hash) in [("listed", PROBE_LISTED), ("refused", PROBE_REFUSED)] {
        assert!(
            out.lines()
                .any(|l| l.starts_with(&format!("SCN ok     {name} ")) && l.contains(&format!("hash={hash:016X}"))),
            "{test}: the {name} screen:\n{}",
            out.lines()
                .filter(|l| l.starts_with("SCN"))
                .collect::<Vec<_>>()
                .join("\n")
        );
    }
    say(&format!("{test}: PASS"));
}

/// The 5140's build; its functional cover takes the GPS shell.
const BUILD_5140: &str = "npl5-v0317";
/// Just past 3.17's link machine storing state 4, linked: the 3220's machine, found by its code (3.17's bytes at
/// `0x0111EE0E` are 06.22's at `0x011C85C6`) [C:fw].
const PHONE_LINKED_PC_5140: &str = "0x0111EE12";

/// The 5140 with the GPS shell links as the 3220 does, on the same four lines: the cover's indication, the phone's
/// offer (count 20, where 06.22's is 10) and the cover's response with the offer's settings; 3.17's link machine
/// reaches its linked state. With nothing fitted: no cover line.
#[test]
#[ignore = "a firmware trial: the default tier's cover step (cargo xtask validate --tier default)"]
fn the_gps_shell_links_with_the_5140() {
    let test = "cover_trial::the_gps_shell_links_with_the_5140";
    let Some(die) = ngfxe_tests::selected_die_or_skip(test, BUILD_5140) else {
        return;
    };
    let (rc, out, err) = run(
        &die,
        &[
            "--dsp",
            "lle",
            "--steps",
            "400M",
            "--fit",
            "cover=gps-shell",
            "--watch",
            PHONE_LINKED_PC_5140,
            "--watch-max",
            "1",
        ],
    );
    assert_eq!(rc, 0, "{test}: the run: {err}");
    let build = line(&out, "cover     the GPS shell").unwrap_or_else(|| {
        panic!(
            "{test}: no cover build line:
{out}"
        )
    });
    assert!(
        build.contains("SCL = GenIO 2, SDA = GenIO 22, INT = GenIO 25, VOUT = GenIO 18"),
        "{test}: {build}"
    );
    let watched = format!("watch     {PHONE_LINKED_PC_5140} hits=1");
    assert!(
        out.lines().any(|l| l.trim_end() == watched),
        "{test}: 3.17's link machine never reached its linked state:
{}",
        out.lines()
            .filter(|l| l.starts_with("watch") || l.starts_with("cover"))
            .collect::<Vec<_>>()
            .join(
                "
"
            )
    );
    let frames: Vec<&str> = out.lines().filter(|l| l.starts_with("cover     frame")).collect();
    assert!(
        frames.len() >= 3
            && frames[0].ends_with("4110000EFC060501001A01010AB1")
            && frames[1].ends_with("4110000C80060101001A14D5")
            && frames[2].ends_with("4110000EFC060201001A010114A8"),
        "{test}: the handshake:
{}",
        frames.join(
            "
"
        )
    );
    let (rc, out, err) = run(&die, &["--dsp", "lle", "--steps", "40M"]);
    assert_eq!(rc, 0, "{test}: the run without the cover: {err}");
    assert!(
        line(&out, "cover ").is_none(),
        "{test}: a cover line with nothing fitted"
    );
    say(&format!("{test}: PASS"));
}
