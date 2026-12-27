// SPDX-License-Identifier: MPL-2.0

//! The internet row: every phone's internet shown working, on each DSP its build offers, with the operator's gateway
//! adapting the pages and handing them over as served, and a Java app over the air where the phone runs Java.
//!
//! The cells come from the catalogue (`ngfxe_tests::builds()`: each family's product list, the `upp` family's
//! `ngfxe_products_upp::PRODUCTS`), never from a list here: every build the trials run on ([`row_builds`]), each DSP
//! the catalogue offers on it (`ngfxe_catalogue::support::dsp_offer`: the stand-in, `hle`, where the build was recorded
//! on it; the DSP's own code, `lle`, on every one), and on each the scenarios of [`CELLS`]: `internet-deck` (the
//! content adapted) and `internet-deck-served` (as served), mix.test's deck from the canned internet
//! (`tests/scenarios/internet/`) typed into Go to address; and where the firmware runs Java, Hello
//! (`tests/midlets/hello`, built by `cargo xtask midlets`) offered over the air, fetched, saved and opened: from the
//! operator's server (`internet-ota`), and from the canned internet's site ota.test through the gateway, the content
//! adapted (`internet-app`) and as served (`internet-app-served`), the row putting the suite on a copy of the folder;
//! and Net test (`tests/midlets/jnet`) from the site jnet.test, which makes each kind of connection a Java app opens
//! (http:// GET and POST, socket://, datagram://) to the canned echo with the relay on (`internet-jnet`). Without the
//! built suites the Java cells skip, saying so. A cell whose scenario is pending on the build (`pending` in
//! `scenarios.toml`) is listed with why and not run.
//!
//! The phones run on the packet data the apps give them ([`air`]): CS-4, the downloads on as many timeslots as the
//! phone's product names. The stand-in carries CS-1 on one timeslot whatever the network has.
//!
//! A cell passes when its run passes as the scenario runner judges one (every checkpoint on its golden hash, no reset,
//! no starvation; `ngfxe_scenarios::report::run_problems`), its log patterns are met (the gateway's 200 OK lines, with
//! the content setting's own words for a page), and it ends within its step budget and its cap. The budget is the
//! cell's own end, measured on the build's die (`ngfxe_trial_builds::upp::Internet`), and [`margin`]: less than one TCP
//! retransmission stall, so a fetch that stalls fails its cell however the screens come out; more for the app's own
//! connections, whose start the phone may put off ([`APP_START`]). The scripts end when the page or the app is in, with
//! no fixed wait after it. The cap ([`cap`]) bounds the processor time the emulator takes for those steps; how long the
//! computer keeps the cell waiting, busy with other work, fails nothing.
//!
//! The cells are `--ignored` trials named `internet_row <dsp> <build> <cell>`, which `cargo xtask validate`'s row
//! `internet` runs in the default tier, built in the `gate` profile: a cell takes 15 to 55 s on either DSP. They run
//! only in an optimised build ([`PROFILES`]); in another one they are listed and skipped, with the way to run them.
//! `NGFXE_BUILDS` narrows the builds; `NGFXE_INTERNET_ROW_KEEP` keeps each cell's script, shots and output.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ngfxe_app_model::options::{BoardTraits, PhoneOptions};
use ngfxe_app_shell::image::slots_of_board;
use ngfxe_catalogue::CATALOGUE;
use ngfxe_desc::FamilyStatus;
use ngfxe_emu_proto::options::SessionOptions;
use ngfxe_scenarios::defs::Status;
use ngfxe_scenarios::job::decode;
use ngfxe_scenarios::{defs, midlets, report, shards};
use ngfxe_testkit::corpus::repo_root;
use ngfxe_testkit::cpu::thread_cpu_ns;
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::{self, Checks, Failed, Trial, say};
use ngfxe_tests::builds::upp::{Internet, InternetEnds};
use ngfxe_tests::session::{in_process, passed_at};
use ngfxe_tests::{TestBuild, fail};

/// The cells on each DSP: the scenario, the cell's name and whether it needs Java.
const CELLS: [(&str, &str, bool); 6] = [
    ("internet-deck", "page adapted", false),
    ("internet-deck-served", "page served", false),
    ("internet-ota", "app from the operator", true),
    ("internet-app", "app adapted", true),
    ("internet-app-served", "app served", true),
    ("internet-jnet", "app connections", true),
];

/// The Java cell from the operator's server: the suite offered with `--ota-offer`.
const OTA: &str = "internet-ota";

/// The canned internet's site of Java apps, where the row puts the suite for the cells on the content path.
const APPS: &str = "ota.test";

/// The suite the Java cells offer: `cargo xtask midlets` builds it into `<target>/midlets/hello/`.
const SUITE: &str = "hello";

/// The Java connections cell: its scenario, its suite (`tests/midlets/jnet`) and the canned site the row puts it on.
const JNET: (&str, &str, &str) = ("internet-jnet", "jnet", "jnet.test");

/// The suite a Java cell running `scenario` offers and the canned site it goes on.
fn suite_of(scenario: &str) -> (&'static str, &'static str) {
    if scenario == JNET.0 {
        (JNET.1, JNET.2)
    } else {
        (SUITE, APPS)
    }
}

/// Steps a guest second on these phones: the UPP's 26 MHz system clock (the DSP's sleep-clock calibration reads
/// 26,000,000 steps a 32,768 Hz second).
const STEPS_PER_S: u64 = 26_000_000;

/// A cell's budget over its measured end: two guest seconds. One TCP retransmission stall costs the phone 3 s and more
/// (the 6220 04.08's under the DSP's own code, before its GPRS fix, two of them a fetch: about 9 s).
const MARGIN: u64 = 2 * STEPS_PER_S;

/// How much later the cell of a suite opened from *Saved* may end. The phone ends the browser's connection then, and
/// the suite's first question is recorded without the connection's sign, the G in the corner. By the moment of the key
/// the sign goes 2 to 5 s or 9 to 11 s after it, nothing on the air meanwhile. The question itself doesn't wait: on the
/// 3100 it is up 0.6 to 0.7 s after the key in both cases. Both are seen on the 3100 and the 6610i in CS-4 on three
/// timeslots, on the 7250i in CS-1 on one as well \[C:run: the key pressed 0 to 3 s after the picture\].
const APP_START: u64 = 9 * STEPS_PER_S;

/// A cell's budget over its measured end: [`MARGIN`], and [`APP_START`] for the suite the walk opens from *Saved* and
/// lets on the network.
fn margin(scenario: &str) -> u64 {
    if scenario == JNET.0 { MARGIN + APP_START } else { MARGIN }
}

/// The packet data an app's network gives `b`, as `--net` takes it (`ngfxe_app_model::options`).
fn air(b: &TestBuild) -> String {
    let mut o = SessionOptions::default();
    let packet_slots = b.board().map(|d| slots_of_board(d.id)).unwrap_or_default();
    PhoneOptions::default().apply(
        &mut o,
        BoardTraits {
            packet_slots,
            ..BoardTraits::default()
        },
    );
    let a = &o.net.cell.air;
    format!("cs={},slots={}", a.cs.number(), a.slots.number())
}

/// The cargo profiles the cells run in: the optimised builds, `gate` (as validate builds the trials), `firmware` (the
/// firmware trials' build) and `release`. In another an unoptimised emulator can outlast a cell's cap though the cell
/// passes on its steps (the 3100's page cells: 243 to 282 s of wall time built in `debug`, 36 to 55 s in `gate`,
/// measured on one busy computer).
const PROFILES: [&str; 3] = ["gate", "firmware", "release"];

/// The cargo profile this binary was built in, by its folder (`<target>/<profile>/deps/<binary>`); `None` where the
/// folder names none, and then the cells run.
fn profile() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    let deps = exe.parent()?;
    if deps.file_name()? != "deps" {
        return None;
    }
    deps.parent()?.file_name()?.to_str().map(str::to_owned)
}

/// A cell's cap on `dsp`, in processor time of the thread the machine runs on ([`thread_cpu_ns`]): four times the wall
/// time of the slowest cell measured on it, on a computer running four at once. Not wall time: on a computer with more
/// work than processors two cells within their budgets took 240 and 282 s of it.
fn cap(dsp: &str) -> Duration {
    match dsp {
        "hle" => Duration::from_secs(120),
        _ => Duration::from_secs(240),
    }
}

/// The builds the row runs on: every build the trials run on that has a menu set, in the catalogue's order.
fn row_builds() -> Vec<TestBuild> {
    ngfxe_tests::builds()
        .trialled()
        .into_iter()
        .filter(|b| !b.menus.is_empty())
        .collect()
}

/// The DSP implementations the catalogue offers on `b`'s die, by name (`hle`, `lle`), as a launcher offers them.
fn offered(b: &TestBuild) -> Vec<String> {
    let Some(board) = b.board() else {
        return Vec::new();
    };
    ngfxe_catalogue::support::dsp_offer(&CATALOGUE, Some(b.build), b.product.pairing_of(b.build), board)
        .into_iter()
        .filter(|d| d == "hle" || d == "lle")
        .collect()
}

/// Whether `b`'s firmware runs Java: its content caps name a MIDP profile.
fn runs_java(b: &TestBuild) -> bool {
    b.build
        .content
        .is_some_and(|c| c.java.profile.value().is_some_and(|p| p.starts_with("MIDP")))
}

/// The cells of `b`: on each DSP it offers, each scenario of [`CELLS`] it runs, with the cell's name. A scenario whose
/// builds leave `b` out (`without`: a phone with no browser) has no cell on it.
fn cells(b: &TestBuild, d: Option<&defs::Defs>) -> Vec<(String, &'static str, &'static str)> {
    let java = runs_java(b);
    let runs = |name: &str| {
        d.and_then(|d| d.scenario(name))
            .is_none_or(|s| s.builds.iter().any(|x| x == b.id))
    };
    let mut out = Vec::new();
    for dsp in offered(b) {
        for (scenario, what, needs_java) in CELLS {
            if (java || !needs_java) && runs(scenario) {
                out.push((dsp.clone(), scenario, what));
            }
        }
    }
    out
}

/// The measured end of `b`'s cell running `scenario` on `dsp`, from its row of pins.
fn end_of(b: &TestBuild, dsp: &str, scenario: &str) -> Option<u64> {
    let i: Internet = b.upp()?.internet?;
    let e: InternetEnds = if dsp == "hle" { i.hle? } else { i.lle };
    match scenario {
        "internet-deck" => Some(e.deck),
        "internet-deck-served" => Some(e.served),
        "internet-ota" => e.java.map(|j| j[0]),
        "internet-app" => e.java.map(|j| j[1]),
        "internet-jnet" => e.jnet,
        _ => e.java.map(|j| j[2]),
    }
}

/// The row has cells for every product of a supported family the apps offer (`ngfxe_catalogue::support::table`: one
/// that runs and that the apps do not hold back, `ngfxe_catalogue::held`), and each cell its scenario's script for the
/// build's menu set, a golden hash for each checkpoint and a measured end. A phone offered without them fails here,
/// before any run; a phone the apps hold back enters the row when it is offered.
fn every_product_has_its_cells(c: &mut Checks) -> Result<(), Failed> {
    let builds = row_builds();
    let d = ngfxe_tests::scn::definitions().map_err(fail)?;
    let g = shards::load_repo(&repo_root()).map_err(fail)?;
    let apps = ngfxe_catalogue::support::table();
    for f in CATALOGUE
        .families
        .iter()
        .filter(|f| f.status == FamilyStatus::Supported)
    {
        for p in f
            .products
            .iter()
            .filter(|p| apps.models.iter().any(|m| m.product == p.designator))
        {
            c.ok(
                &format!("{}: a build the trials run on, with a menu set", p.designator),
                builds.iter().any(|b| std::ptr::eq(b.product, *p)),
            )?;
        }
    }
    for b in &builds {
        c.ok(&format!("{}: a DSP to run on", b.id), !offered(b).is_empty())?;
        for (dsp, name, cell) in cells(b, Some(&d)) {
            let s = d.scenario(name).ok_or_else(|| fail(format!("no scenario {name}")))?;
            c.eq(&format!("{name}: the row runs it"), s.row.as_deref(), Some("internet"))?;
            // a pending cell is listed with why, and holds no goldens or end yet
            if let (Status::Pending, why) = s.status_for(b.id) {
                c.ok(
                    &format!("{dsp} {} {cell}: pending, and why", b.id),
                    !why.trim().is_empty(),
                )?;
                continue;
            }
            let ph = s.phases.first().ok_or_else(|| fail("no phase"))?;
            let script = defs::script_for(ph, b.menus, b.id).map_err(fail)?;
            let lines = defs::expand(script, &d.regions, b.menus, b.id).map_err(fail)?;
            let (_, missing) = defs::with_expect(&lines, &g.for_run(s, b.id));
            c.eq(
                &format!("{name} on {}: every checkpoint has a golden hash", b.id),
                missing,
                Vec::<String>::new(),
            )?;
            c.ok(
                &format!(
                    "{dsp} {} {cell}: its end measured (ngfxe-trial-builds' src/upp.rs, `internet`)",
                    b.id
                ),
                end_of(b, &dsp, name).is_some(),
            )?;
        }
    }
    Ok(())
}

/// The descriptor of the suite `name` from `cargo xtask midlets` (`<target>/midlets/<name>/<name>.jad`), or why there
/// is none.
fn suite(name: &str) -> Result<PathBuf, String> {
    let target = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .parent()
        .ok_or("no target folder")?
        .to_path_buf();
    let jad = target.join("midlets").join(name).join(format!("{name}.jad"));
    if jad.is_file() {
        Ok(jad)
    } else {
        Err(format!(
            "no {}: build it with `cargo xtask midlets` (a JDK 8 and ProGuard)",
            jad.display()
        ))
    }
}

/// One cell: `scenario` on `build` under `dsp`, its packet data `air`, measured to end at `end`; a Java cell's suite is
/// `suite` (its descriptor).
fn cell(
    name: &str,
    build: &str,
    (dsp, air): (&str, &str),
    scenario: &str,
    end: u64,
    suite: Option<&Path>,
    c: &mut Checks,
) -> Result<(), Failed> {
    let die = ngfxe_tests::die(build).ok_or_else(|| fail("the die vanished"))?;
    let d = ngfxe_tests::scn::definitions().map_err(fail)?;
    let g = shards::load_repo(&repo_root()).map_err(fail)?;
    let s = d
        .scenario(scenario)
        .ok_or_else(|| fail(format!("no scenario {scenario}")))?;
    let menus = d
        .build(build)
        .ok_or_else(|| fail(format!("no build {build}")))?
        .menus
        .clone();
    let ph = s.phases.first().ok_or_else(|| fail("no phase"))?;
    let script = defs::script_for(ph, &menus, build).map_err(fail)?;
    let lines = defs::expand(script, &d.regions, &menus, build).map_err(fail)?;
    let (lines, missing) = defs::with_expect(&lines, &g.for_run(s, build));
    c.eq("every checkpoint has a golden hash", missing, Vec::<String>::new())?;
    let dir = TempDir::new("internet-row")
        .map_err(fail)?
        .keep_if("NGFXE_INTERNET_ROW_KEEP");
    // the suite offered by the operator, or put on the canned internet's site of apps
    let mut extra = Vec::new();
    let mut internet = repo_root().join("tests").join("scenarios").join("internet");
    match suite {
        Some(jad) if scenario == OTA => extra = vec![String::from("--ota-offer"), jad.display().to_string()],
        Some(jad) => {
            internet = dir.path().join("internet");
            let suites = [(jad.to_path_buf(), suite_of(scenario).1)];
            midlets::internet_with(&repo_root().join("tests/scenarios/internet"), &internet, &suites).map_err(fail)?;
        }
        None => {}
    }
    let run = Run {
        name,
        die: &die,
        dir: dir.path(),
        dsp,
        air,
        end,
        budget: end + margin(scenario),
        menus: &menus,
        build,
        internet: &internet,
    };
    let r = run.judge(s, ph, &lines, &extra, c);
    dir.finish(r)
}

/// A cell's run: where it runs and what bounds it.
struct Run<'a> {
    name: &'a str,
    die: &'a Path,
    dir: &'a Path,
    dsp: &'a str,
    /// The network's packet data, as `--net` takes it.
    air: &'a str,
    /// Where it was measured to end.
    end: u64,
    budget: u64,
    menus: &'a str,
    build: &'a str,
    /// The canned internet's folder its `{defs}/internet` names.
    internet: &'a Path,
}

impl Run<'_> {
    /// Runs the cell's phase in this process, `--steps` its budget, and judges it.
    fn judge(
        &self,
        s: &defs::Scenario,
        ph: &defs::Phase,
        lines: &[String],
        extra: &[String],
        c: &mut Checks,
    ) -> Result<(), Failed> {
        let (name, build, budget, cap) = (self.name, self.build, self.budget, cap(self.dsp));
        let scn = self.dir.join("script.scn");
        std::fs::write(&scn, format!("{}\n", lines.join("\n"))).map_err(fail)?;
        let shots = self.dir.join("shots");
        std::fs::create_dir_all(&shots).map_err(fail)?;
        let defs_dir = repo_root().join("tests").join("scenarios");
        let own = [build, self.menus]
            .into_iter()
            .find_map(|k| ph.args_by.get(k))
            .unwrap_or(&ph.args);
        let path = |p: &Path| p.display().to_string();
        let mut argv: Vec<String> = vec![
            "run".into(),
            "--flash".into(),
            path(self.die),
            "--steps".into(),
            budget.to_string(),
            "--scenario".into(),
            path(&scn),
            "--scenario-shots".into(),
            path(&shots),
        ];
        argv.extend(own.iter().map(|a| {
            a.replace("{defs}/internet", &path(self.internet))
                .replace("{defs}", &path(&defs_dir))
        }));
        argv.extend(["--net", self.air, "--dsp", self.dsp].map(String::from));
        argv.extend(extra.iter().cloned());
        let (t0, c0) = (Instant::now(), thread_cpu_ns());
        let (code, out, err) = in_process(&argv);
        let wall = t0.elapsed();
        // none where the host has no such clock: there the budget alone bounds the cell
        let took = c0
            .zip(thread_cpu_ns())
            .map(|(a, b)| Duration::from_nanos(b.saturating_sub(a)));
        let cpu = took.map_or_else(|| String::from("-"), |t| format!("{:.1}", t.as_secs_f64()));
        // the streams as the scenario runner reads a run's (`job::decode`): every line ending in a line feed alone, as
        // the log patterns' `$` wants
        let (out, err) = (decode(out.as_bytes()), decode(err.as_bytes()));
        let _ = std::fs::write(self.dir.join("run.txt"), format!("{}\n{out}{err}", argv.join(" ")));
        // the run as the scenario runner judges one, with the phase's log patterns
        let rules = report::Rules::new();
        let mut pr = report::parse_run(&rules, &out);
        pr.rc = i32::from(code);
        let patterns = [build, self.menus]
            .into_iter()
            .find_map(|k| ph.log_by.get(k))
            .unwrap_or(&ph.log);
        let logs: Vec<_> = patterns.iter().filter_map(|p| defs::log_regex(p).ok()).collect();
        c.eq("every log pattern reads", logs.len(), patterns.len())?;
        let label = format!("{}/{build}", s.name);
        let why = report::run_problems(&rules, &label, &out, &err, &mut pr, &logs, &shots, false);
        let at = passed_at(&out);
        let tcp = out
            .lines()
            .find(|l| l.starts_with("ipnet: "))
            .and_then(|l| l.split("  tcp ").nth(1))
            .unwrap_or("-");
        for l in out.lines().filter(|l| l.starts_with("NET  the operator")) {
            say(&format!("{name}: {l}"));
        }
        say(&format!(
            "{name}: {} at step {}, the budget {budget} ({:.1} guest s over its measured end); {cpu} s of processor \
             time, the cap {} s; {:.1} s of wall time; tcp {tcp}",
            if why.is_empty() { "passed" } else { "failed" },
            at.map_or_else(|| String::from("-"), |n| n.to_string()),
            (budget - self.end) as f64 / STEPS_PER_S as f64,
            cap.as_secs(),
            wall.as_secs_f64()
        ));
        c.eq(
            &format!("the run within its budget of {budget} steps, as the scenario runner judges it"),
            why,
            Vec::<String>::new(),
        )?;
        c.ok(
            &format!("it ends within {budget} steps"),
            at.is_some_and(|n| n <= budget),
        )?;
        c.ok(
            &format!("it ends within {} s of processor time (took {cpu} s)", cap.as_secs()),
            took.is_none_or(|t| t <= cap),
        )
    }
}

fn main() {
    let mut trials: Vec<Trial> = vec![Trial::test("internet_row: every product has its cells", || {
        let mut c = Checks::new("internet_row: every product has its cells");
        every_product_has_its_cells(&mut c)?;
        c.finish()
    })];
    let chosen = ngfxe_tests::builds().selected();
    let d = ngfxe_tests::scn::definitions();
    // built in a profile the cells do not run in: each listed, with the way to run them
    let unoptimised = profile().filter(|p| !PROFILES.contains(&p.as_str()));
    for b in row_builds().into_iter().filter(|b| chosen.has(b.id)) {
        let build = b.id;
        for (dsp, scenario, what) in cells(&b, d.as_ref().ok()) {
            let name = format!("internet_row {dsp} {build} {what}");
            // pending on this build: listed with why, not run
            let pending = d
                .as_ref()
                .ok()
                .and_then(|d| d.scenario(scenario))
                .and_then(|s| match s.status_for(build) {
                    (Status::Pending, why) => Some(why.to_owned()),
                    _ => None,
                });
            if let Some(why) = pending {
                let n = name.clone();
                trials.push(
                    Trial::test(name, move || {
                        say(&format!("{n}: pending: {why}"));
                        Ok(())
                    })
                    .with_ignored_flag(true),
                );
                continue;
            }
            if let Some(p) = &unoptimised {
                let n = name.clone();
                let why = format!(
                    "built in `{p}`, where a cell can outlast its cap; the cells run in an optimised build: \
                     `cargo test --profile gate -p ngfxe-tests --test internet_row -- --ignored`, as validate's row \
                     `internet` runs them"
                );
                trials.push(
                    Trial::test(name, move || {
                        say(&format!("SKIP {n}: {why}"));
                        Ok(())
                    })
                    .with_ignored_flag(true),
                );
                continue;
            }
            let java = CELLS.iter().any(|(s, _, j)| *s == scenario && *j);
            let suite = match (suite(suite_of(scenario).0), java) {
                (_, false) => None,
                (Ok(j), true) => Some(j),
                (Err(why), true) => {
                    let n = name.clone();
                    trials.push(
                        Trial::test(name, move || {
                            ngfxe_tests::skip::skip(&n, &why);
                            Ok(())
                        })
                        .with_ignored_flag(true),
                    );
                    continue;
                }
            };
            let end = end_of(&b, &dsp, scenario);
            let (n, air) = (name.clone(), air(&b));
            trials.push(trial::on_die(&name, build, true, move |c| {
                let end = end.ok_or_else(|| {
                    fail(format!(
                        "{n}: no measured end (ngfxe-trial-builds' src/upp.rs, `internet`): run the cell's scenario \
                         with `--net {air}` and pin the step it passes at"
                    ))
                })?;
                cell(&n, build, (&dsp, &air), scenario, end, suite.as_deref(), c)
            }));
        }
    }
    trial::run(trials)
}
