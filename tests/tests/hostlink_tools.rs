// SPDX-License-Identifier: MPL-2.0

//! The FBUS cable with the real tools, gnokii 0.6.31 and Gammu 1.42, from their Docker kit
//! (`tools/xtask/docker/phonetools/`). They take turns on one phone (`ngfxe run --fbus-tcp`, `src/hostlink.rs`) of a
//! tested build, at rest after the network's message, `ngfxe fbus reset` before each turn:
//!
//! - Gammu's `identify` (through a socat pty) and gnokii's `--identify` name the build's product and MCU version;
//! - gnokii's `--writephonebook` of `Alice;+15550001` into ME 1 reads back with `--getphonebook ME 1 1`;
//! - gnokii's `--getsms IN 1 1` gives the network's text message (`--sms-in`);
//! - Gammu writes a file of 30,000 bytes into the phone and reads it ten times over in one session, each whole: its debug
//!   log names no missed part, so the phone never sent a part twice. Not on a phone without files (the 8310).
//!
//! A phone is judged on what its row in `docs/reference/phones.md` claims ([`UNCLAIMED`]): the 1600, the 2300 and the
//! 1100 give a PC no message folders, gnokii's identify names neither the 2300 nor the 1100, and Gammu's not the 2300.
//!
//! Why the reset. Once Gammu's identify subscribes the PC to indications, the phone sends `0x14` sub-type `0x1B`
//! 12–13 ms of guest time before its answer (`0x14/0x03`) to gnokii's read of the unread message, and gnokii 0.6.31
//! gives up on it (exit 24) on every build; gnokii alone gets no `0x1B` \[C\] (both sessions' link logs on 04.08). And a
//! phone that awaits another sequence number than Gammu's first leaves Gammu unanswered, after gnokii or after Gammu
//! itself.
//! Gammu's exit code is not judged: on 06.34 its identify dies with *stack smashing detected* (a Gammu bug the phone's
//! short UEM answer triggers) after printing what is checked, so transcripts are read as lossy UTF-8.
//!
//! `cargo xtask phonetools` and the long tier run the ignored trials one build at a time with `--include-ignored`,
//! after probing the Docker engine (a loud skip, exit 77; a failure with `NGFXE_REQUIRE_DOCKER` set) and building
//! `ngfxe` in release for `NGFXE_LINK_EXE`. The first trial builds the image. `NGFXE_LINK_BUILDS` narrows the builds;
//! `NGFXE_LINK_KEEP` keeps each tool's files and the image's build log. The docker calls run under the anonymous
//! `DOCKER_CONFIG` xtask sets, so no Docker login of this machine goes out with a pull; without it each build fails.

use ngfxe_tests::hostlink;

use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use hostlink::{Build, Emulator, Exe};
use ngfxe_testkit::trial::{self, Failed, Trial, say};
use ngfxe_tests::session::in_process;

const IMAGE: &str = "ngfxe-phonetools:local";
const SMS_FROM: &str = "+15551234";
/// The turns a build's row in `docs/reference/phones.md` does not claim, so not judged \[C:run\]: the 2300 08.11's and
/// the 1100 08.11's links stall on gnokii's identify, which asks for the IMEI and the version together, and Gammu 1.42,
/// left to find the model itself, does not know RM-4 and stops at its identify (it names the RH-18); none of the 2300,
/// the 1100 and the 1600 07.02 gives a PC its message folders (`hostlink_fbus`: `TWO_AT_ONCE_STALL`, `NO_SMS_FOLDERS`,
/// `SMS_FOLDER_LIST_REFUSED`).
const UNCLAIMED: &[(&str, &[&str])] = &[
    ("rm4-v0811", &["gammu identify", "gnokii identify", "gnokii getsms"]),
    ("rh64-v0702", &["gnokii getsms"]),
    ("rh18-v0811", &["gnokii identify", "gnokii getsms"]),
];
const SMS_TEXT: &str = "Hello from the network";
/// The runner's line: the phone took the network's message in.
const AT_REST: &str = "NET  sms delivered to the phone";
/// The turns on every phone, in order: `run.sh HOST PORT <turn>`. [`WRITE`] and [`READ`] follow on a phone with files.
const TURNS: [&str; 2] = ["gammu", "gnokii"];
/// Gammu writes a file.
const WRITE: &str = "gammu-write";
/// The last turn, given the file's id that Gammu printed when it wrote it.
const READ: &str = "gammu-read";
/// How often [`READ`] reads the file.
const READS: usize = 10;

/// A check: its name, whether it held, the detail.
type Check = (String, bool, String);

/// The kit: the image's Dockerfile and `run.sh`.
fn kit() -> PathBuf {
    ngfxe_testkit::corpus::repo_root().join("tools/xtask/docker/phonetools")
}

/// `docker ARGS…` under the anonymous configuration from xtask; refused without one.
fn docker(args: &[String]) -> Result<Command, String> {
    if std::env::var_os("DOCKER_CONFIG").is_none_or(|v| v.is_empty()) {
        return Err(String::from(
            "the tools' docker calls run under the anonymous configuration `cargo xtask phonetools` gives \
             (DOCKER_CONFIG unset)",
        ));
    }
    let mut c = Command::new("docker");
    c.args(args);
    Ok(c)
}

/// Runs docker `args` with its output in `log`, for up to `limit`: its exit code, `None` when killed.
fn run_logged(args: &[String], log: &Path, limit: Duration) -> Result<Option<i32>, String> {
    let mut c = docker(args)?;
    let f = File::create(log).map_err(|e| format!("{}: {e}", log.display()))?;
    let g = f.try_clone().map_err(|e| e.to_string())?;
    let mut child = c
        .stdin(Stdio::null())
        .stdout(f)
        .stderr(g)
        .spawn()
        .map_err(|e| format!("cannot run docker: {e}"))?;
    let t0 = Instant::now();
    loop {
        if let Some(st) = child.try_wait().map_err(|e| e.to_string())? {
            return Ok(Some(st.code().unwrap_or(-1)));
        }
        if t0.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// The tools' image, built from the kit by the first trial that asks; its log kept when the build fails.
fn image(exe: &Exe) -> Result<(), String> {
    static BUILT: OnceLock<Result<(), String>> = OnceLock::new();
    BUILT
        .get_or_init(|| {
            let args = [
                String::from("build"),
                String::from("-t"),
                String::from(IMAGE),
                kit().display().to_string(),
            ];
            // no work directory and no build without the anonymous configuration
            docker(&args)?;
            let dir = hostlink::work_dir(exe, "docker-build")?;
            let log = dir.path().join("docker-build.txt");
            let r = match run_logged(&args, &log, Duration::from_secs(1800)) {
                Ok(Some(0)) => Ok(()),
                other => Err(format!(
                    "`docker build` of {IMAGE} failed ({other:?}): see {}",
                    log.display()
                )),
            };
            dir.finish(r)
        })
        .clone()
}

/// Whether the build's phone has files, which Gammu writes and reads (`Abilities::files`).
fn has_files(b: &Build) -> bool {
    ngfxe_tests::builds().files().get(&b.name).is_some()
}

/// The turns on one phone of `die` at rest, in `work` (the tree's `run.sh` mounted over the image's copy), the ones on
/// its files if it has `files`: their transcript, or what stopped them first.
fn session(exe: &Exe, die: &Path, work: &Path, files: bool) -> Result<String, String> {
    let mut emu = Emulator::start(
        exe,
        work,
        &[
            String::from("--flash"),
            die.display().to_string(),
            String::from("--fbus-tcp"),
            String::from("127.0.0.1:0"),
            String::from("--link-log"),
            String::from("--sms-in"),
            format!("300M:{SMS_FROM}:{SMS_TEXT}"),
        ],
    )?;
    let Some(addr) = emu.wait_for(60.0, Duration::from_millis(500), |t| hostlink::listening(t, "fbus-tcp")) else {
        return Err(String::from("the emulator printed no fbus-tcp address"));
    };
    let at_rest = emu
        .wait_for(900.0, Duration::from_millis(500), |t| t.contains(AT_REST).then_some(()))
        .is_some();
    if !at_rest {
        return Err(String::from("the network's message never arrived"));
    }
    let mut text = String::new();
    for t in TURNS {
        text.push_str(&turn(&addr, &[t], work)?);
    }
    if files {
        text.push_str(&turn(&addr, &[WRITE], work)?);
        match written(&text) {
            Some(id) => text.push_str(&turn(&addr, &[READ, &id], work)?),
            None => text.push_str("=== gammu read\nGammu named no file it wrote\n"),
        }
    }
    Ok(text)
}

/// One turn of a tool on the phone at `addr`, `run.sh HOST PORT ARGS…` in the kit's container, after `ngfxe fbus reset`:
/// its transcript.
fn turn(addr: &str, what: &[&str], work: &Path) -> Result<String, String> {
    let name = what[0];
    let (code, _, err) = in_process(&["fbus", "reset", "--tcp", addr]);
    if code != 0 {
        return Err(format!("`ngfxe fbus reset` before {name}: exit {code}: {}", err.trim()));
    }
    // Docker Desktop reaches the host's loopback as host.docker.internal; a Linux engine shares the host's network
    // instead
    let mut args = vec![
        String::from("run"),
        String::from("--rm"),
        String::from("-v"),
        format!("{}:/phonetools/run.sh:ro", kit().join("run.sh").display()),
    ];
    let host = if cfg!(target_os = "linux") {
        args.push(String::from("--network=host"));
        "127.0.0.1"
    } else {
        "host.docker.internal"
    };
    let port = addr.rsplit(':').next().unwrap_or("0");
    args.extend([IMAGE, "sh", "/phonetools/run.sh", host, port].map(String::from));
    args.extend(what.iter().map(|a| String::from(*a)));
    let transcript = work.join(format!("{name}.txt"));
    match run_logged(&args, &transcript, Duration::from_secs(900))? {
        None => Err(format!("{name} did not end in 15 minutes")),
        // lossy: Gammu prints stack bytes on 06.34
        Some(_) => Ok(std::fs::read(&transcript)
            .map(|t| String::from_utf8_lossy(&t).into_owned())
            .unwrap_or_default()),
    }
}

/// The id of the file Gammu said it wrote (`ID of new file is "c:/108"`).
fn written(text: &str) -> Option<String> {
    let rest = text.split("ID of new file is \"").nth(1)?;
    let id = rest.split('"').next()?;
    (!id.is_empty()).then(|| id.to_owned())
}

/// The tools' sections of a `run.sh` output: (what, its lines, its exit code).
fn sections(text: &str) -> Vec<(String, String, Option<i32>)> {
    let mut out: Vec<(String, String, Option<i32>)> = Vec::new();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("=== ") {
            if let Some(code) = rest.strip_prefix("exit ") {
                if let Some(s) = out.last_mut() {
                    s.2 = code.trim().parse().ok();
                }
            } else {
                out.push((rest.trim().to_owned(), String::new(), None));
            }
        } else if let Some(s) = out.last_mut() {
            s.1.push_str(line);
            s.1.push('\n');
        }
    }
    out
}

/// The turns of `b` its row does not claim ([`UNCLAIMED`]).
fn unclaimed(b: &Build) -> &'static [&'static str] {
    UNCLAIMED.iter().find(|u| u.0 == b.name).map_or(&[], |u| u.1)
}

/// The checks over one build's transcript, the one on its files if it has `files`, but for the turns its row does not
/// claim ([`unclaimed`]).
fn judge(b: &Build, files: bool, text: &str) -> Vec<Check> {
    let version = hostlink::shown(b.mcu);
    let secs = sections(text);
    let body = |what: &str| secs.iter().find(|s| s.0 == what).map_or("", |s| s.1.as_str());
    let excerpt = |s: &str| s.lines().take(12).collect::<Vec<_>>().join(" | ");
    let skip = unclaimed(b);
    let mut out = Vec::new();
    for (what, name) in [
        ("gammu identify", "Gammu's identify: the product and the MCU version"),
        ("gnokii identify", "gnokii --identify: the product and the MCU version"),
    ] {
        if skip.contains(&what) {
            continue;
        }
        let s = body(what);
        out.push((
            String::from(name),
            s.contains(&b.product) && s.contains(&version),
            format!("want {} {version}: {}", b.product, excerpt(s)),
        ));
    }
    let s = body("gnokii getphonebook");
    out.push((
        String::from("gnokii --writephonebook, --getphonebook: Alice +15550001 back"),
        s.contains("Alice") && s.contains("+15550001"),
        excerpt(&format!("{}{s}", body("gnokii writephonebook"))),
    ));
    if !skip.contains(&"gnokii getsms") {
        let s = body("gnokii getsms");
        out.push((
            String::from("gnokii --getsms IN: the network's message"),
            s.contains(SMS_TEXT) && s.contains(SMS_FROM),
            excerpt(s),
        ));
    }
    if files {
        let s = body("gammu read");
        out.push((
            format!("Gammu's {READS} reads of a file of 30,000 bytes: each whole, no part sent twice"),
            s.lines().filter(|l| l.contains("Saving to")).count() == READS
                && s.lines().any(|l| l == "missed parts: 0")
                && s.lines().any(|l| l == "the file: the same"),
            excerpt(&format!("{}{s}", body("gammu write"))),
        ));
    }
    out
}

/// One build: the turns on its phone, then the checks over their transcript. The work directory (the phone's log,
/// [`hostlink::LOG`], and each turn's transcript) stays when the build fails.
fn run_build(b: &Build, exe: &Exe, die: &Path) -> Result<(), Failed> {
    image(exe).map_err(Failed::from)?;
    let t0 = Instant::now();
    let dir = hostlink::work_dir(exe, &b.name).map_err(Failed::from)?;
    let files = has_files(b);
    let verdict = match session(exe, die, dir.path(), files) {
        Err(e) => Err(Failed::from(format!("{}: {e}", b.name))),
        Ok(text) => {
            let checks = judge(b, files, &text);
            let bad = checks.iter().filter(|c| !c.1).count();
            let mut out = vec![format!(
                "{}: {} ({}/{})  ({:.0} s)",
                b.name,
                if bad == 0 { "PASS" } else { "FAIL" },
                checks.len() - bad,
                checks.len(),
                t0.elapsed().as_secs_f64()
            )];
            for (n, ok, detail) in &checks {
                out.push(if *ok {
                    format!("    ok   {n}")
                } else {
                    format!("    FAIL {n}: {detail}")
                });
            }
            say(&out.join("\n"));
            if bad == 0 {
                Ok(())
            } else {
                Err(Failed::from(format!(
                    "{}: {bad} of {} check(s) failed",
                    b.name,
                    checks.len()
                )))
            }
        }
    };
    dir.finish(verdict)
}

fn trial(b: Build, exe: Exe) -> Trial {
    let name = format!(
        "hostlink_tools: {} on {} (gnokii and Gammu, {} checks)",
        b.name,
        exe.label(),
        4 + usize::from(has_files(&b)) - unclaimed(&b).len()
    );
    let Some(die) = ngfxe_tests::die(&b.name) else {
        return trial::absent(
            &name,
            &format!(
                "no die for {} in the ngfxe factory's cache (ngfxe factory build)",
                b.name
            ),
        );
    };
    Trial::test(name, move || run_build(&b, &exe, &die)).with_ignored_flag(true)
}

/// The synthetic trial: a build's transcripts judged by their sections.
fn judged() -> Result<(), Failed> {
    let b = Build {
        name: String::from("x"),
        product: String::from("XX-9"),
        mcu: ngfxe_desc::SwVersion::MajorMinor { major: 6, minor: 34 },
        menus: String::new(),
    };
    // Gammu on 06.34 prints stack bytes as the UEM version before it dies: read lossily, the rest still judged
    let gammu: &[u8] = b"=== gammu identify\nModel : XX-9\nFirmware : 6.34 (31-01-05)\nUEM : \xAD\x59\x34\x71\xE8\n\
                         *** stack smashing detected ***\n=== exit 134\n";
    let text = String::from_utf8_lossy(gammu).into_owned()
        + "=== gnokii identify\nProduct name : XX-9\nRevision : V 6.34\n=== exit 0\n\
           === gnokii writephonebook\n=== exit 0\n=== gnokii getphonebook\nAlice;+15550001;ME;1;5\n=== exit 0\n\
           === gnokii getsms\nText:\nHello from the network\nSender: +15551234\n=== exit 0\n\
           === gammu write\nID of new file is \"c:/108\"\n=== exit 0\n\
           === gammu read\n"
        + &"Getting \"read.txt\"\n  Saving to read.txt\n".repeat(READS)
        + "missed parts: 0\nthe file: the same\n=== exit 0\n";
    if written(&text).as_deref() != Some("c:/108") || written("ID of new file is \"\"").is_some() {
        return Err(Failed::from("the id of the file Gammu wrote"));
    }
    let j = judge(&b, true, &text);
    if j.len() != 5 || !j.iter().all(|c| c.1) {
        return Err(Failed::from(format!("a passing session: {j:?}")));
    }
    let j = judge(&b, false, &text);
    if j.len() != 4 || !j.iter().all(|c| c.1) {
        return Err(Failed::from(format!("a phone without files: {j:?}")));
    }
    let quiet = Build {
        name: String::from("rm4-v0811"),
        product: String::from("RM-4"),
        mcu: ngfxe_desc::SwVersion::MajorMinor { major: 8, minor: 11 },
        menus: String::new(),
    };
    let j = judge(&quiet, false, &text);
    if j.len() != 1 || !j[0].1 {
        return Err(Failed::from(format!("a phone judged on its row's claims: {j:?}")));
    }
    let j = judge(&b, true, &text.replace("missed parts: 0", "missed parts: 2"));
    if j.iter().filter(|c| !c.1).count() != 1 {
        return Err(Failed::from(format!("a part sent twice: {j:?}")));
    }
    let j = judge(
        &b,
        true,
        "=== gammu identify\nModel : XX-9\nFirmware : 3.10\n=== exit 0\n",
    );
    if j.iter().any(|c| c.1) {
        return Err(Failed::from(format!("a failing session: {j:?}")));
    }
    if sections("=== a\n1\n=== exit 3\n")[0].2 != Some(3) {
        return Err(Failed::from("a section's exit code"));
    }
    Ok(())
}

fn main() {
    ngfxe_tests::cli_runs::serve();
    let mut trials = vec![Trial::test(
        "hostlink_tools: the tools' transcripts are judged by their sections",
        judged,
    )];
    // a build NGFXE_LINK_BUILDS names that no trial runs on gets a failing trial
    let table = ngfxe_tests::builds().trialled();
    let named = std::env::var("NGFXE_LINK_BUILDS").unwrap_or_default();
    for unknown in named
        .split(',')
        .map(str::trim)
        .filter(|n| !n.is_empty() && table.get(n).is_none())
    {
        let why = format!("NGFXE_LINK_BUILDS names `{unknown}`, which the trials do not run on");
        trials.push(
            Trial::test(format!("hostlink_tools: {unknown}"), move || Err(Failed::from(why))).with_ignored_flag(true),
        );
    }
    match Exe::choose() {
        Ok(exe) => trials.extend(hostlink::builds().into_iter().map(|b| trial(b, exe.clone()))),
        Err(e) => trials.push(Trial::test("hostlink_tools: the emulator", move || {
            Err(Failed::from(e.clone()))
        })),
    }
    trial::run_within_jobs(trials);
}
