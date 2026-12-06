// SPDX-License-Identifier: MPL-2.0

//! The virtual PC on the tested builds' dies (`docs/architecture/apps.md#content-install`): the PC's engines in
//! process on guest time, as `ngfxe fbus` and `ngfxe irda` over TCP, opening links on demand. Each build checks:
//!
//! - FBUS: from the idle screen with no link open, gnokii's identify opens the FBUS link (`Command::OpenLink`, logged)
//!   and matches `ngfxe fbus identify --json` against `ngfxe run --fbus-tcp` in every field but the seconds;
//! - IrDA: infrared on by keys (`hostlink_irda`'s menu paths), discovery (the phone's nickname and hints) and an OBEX
//!   session (CONNECT answered 0xA0), opening the IrDA link;
//! - the session's log replayed by `ngfxe run --replay` to the same machine in every D4SN section and the same log
//!   record for record;
//! - on RH-20 06.34, the apps' driver (`ngfxe_app_driver::driver::Phone`) natively, lending its cables once a slice to
//!   the PC module (`ngfxe_app_model::content::module::PcModule`) as the desktop's core does: the module's identify
//!   opens the FBUS link and the phone's log shows the reference identity.
//!
//! Firmware trials (`--ignored`, the default tier's `gate` profile); an absent die is a loud skip. `NGFXE_BUILDS`
//! narrows the builds; `NGFXE_VPC_KEEP=DIR` keeps each build's log and snapshots in `DIR/<build>`, emptied first
//! (outside any git tree: they hold the phone's state).

#![allow(clippy::print_stderr)]

use std::ffi::OsString;
use std::path::Path;
use std::time::{Duration, Instant};

use ngfxe_app_model::content::module::PcModule;
use ngfxe_emu_proto::api::{Command, ReplayEntry};
use ngfxe_emu_proto::common::{HostPath, LinkId};
use ngfxe_emu_proto::options::{ImageSource, SessionOptions};
use ngfxe_emu_session::SessionInputs;
use ngfxe_hostlink::TcpEndpoint;
use ngfxe_hostlink::virtual_pc::{Job, JobId, Outcome, Update};
use ngfxe_pc::fbus::Dialect;
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::say;
use ngfxe_tests::hostlink;
use ngfxe_tests::session::infrared_on;
use ngfxe_tests::session::{Linked, Logged, in_process, in_thread, replay_and_hold};

/// The identity's fields both ways must agree on (not `seconds`: the clocks differ).
const FIELDS: [&str; 6] = ["imei", "revision", "date", "product", "model", "ppm"];

// --- the reference: ngfxe fbus over TCP ---------------------------------------------------------------------------

/// The reference identity: `ngfxe fbus identify --json` in process against `ngfxe run --fbus-tcp` in a thread on the
/// recorded DSP, from boot (paced to the wall; gnokii's GetModel asked every 3 s until the phone answers).
fn tcp_identify(test: &str, build: &str, die: &Path) -> serde_json::Value {
    let mut args: Vec<OsString> = ["run", "--no-landmarks", "--flash"]
        .iter()
        .map(OsString::from)
        .collect();
    args.push(die.as_os_str().to_owned());
    args.extend(
        ["--fbus-tcp", "127.0.0.1:0", "--steps", "1G"]
            .iter()
            .map(OsString::from),
    );
    args.extend(ngfxe_tests::recorded_dsp(build).into_iter().map(OsString::from));
    let (phone, out, err) = in_thread(&args);
    let t0 = Instant::now();
    let addr = loop {
        if let Some(a) = hostlink::listening(&out.text(), "fbus-tcp") {
            break a;
        }
        assert!(
            t0.elapsed() < Duration::from_secs(120) && !phone.is_finished(),
            "{test}: no fbus-tcp address: {}",
            err.text()
        );
        std::thread::sleep(Duration::from_millis(20));
    };
    let (code, text, se) = in_process(&["fbus", "identify", "--tcp", &addr, "--json"]);
    let ran = phone.join().expect("the phone's run");
    assert_eq!(code, 0, "{test}: ngfxe fbus identify exited {code}: {se}");
    assert_eq!(ran, 0, "{test}: the phone's run exited {ran}: {}", err.text());
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{test}: ngfxe fbus printed no JSON ({e}): {text}"))
}

// --- the session, as a frontend drives it -------------------------------------------------------------------------

/// Boots to a screen at rest: unchanged for 100 M steps, from 200 M on (the scenarios' `screen idle settle=100M`),
/// within 3 G steps.
fn boot_to_rest(d: &mut Linked) {
    let (mut last, mut since) = (d.screen(), d.s.steps());
    loop {
        let to = d.s.steps() + (1 << 22);
        d.run_to(to);
        let now = d.screen();
        let steps = d.s.steps();
        if now != last {
            (last, since) = (now, steps);
        } else if steps - since >= 100_000_000 && steps >= 200_000_000 {
            return;
        }
        assert!(steps < 3_000_000_000, "{}: the screen never came to rest", d.test);
    }
}

/// The notes of job `id` on `link` (job numbers are per link engine).
fn notes(d: &Linked, link: LinkId, id: JobId) -> Vec<&str> {
    d.ups
        .iter()
        .filter_map(|(l, u)| match u {
            Update::Note { id: i, text } if *l == link && *i == id => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

/// The FBUS and IrDA checks on a driven session; its replay log to `dir/session.ngrl`.
fn drive(test: &str, build: &str, die: &Path, dir: &Path, reference: &serde_json::Value) -> Logged {
    let mut d = Linked::open(test, die, |_, _| {});
    boot_to_rest(&mut d);
    assert!(
        !d.s.link_open(LinkId::FBUS) && !d.s.link_open(LinkId::IR),
        "{test}: opened with no link"
    );
    // FBUS: gnokii's identify on the virtual PC
    let (id, r) = d.job(
        Job::Identify {
            dialect: Dialect::Gnokii,
            boot_timeout: Duration::from_secs(120),
        },
        Duration::from_secs(150),
    );
    let Ok(Outcome::GnokiiIdentity(g)) = r else {
        panic!("{test}: the identify (job {id}) failed: {r:?}; {:?}", d.ups);
    };
    assert!(d.s.link_open(LinkId::FBUS), "{test}: the job opened the FBUS link");
    let got = serde_json::to_value(&g).expect("the identity");
    for f in FIELDS {
        assert_eq!(
            got[f], reference[f],
            "{test}: the virtual PC's {f} is not ngfxe fbus's over TCP"
        );
    }
    // IrDA: infrared on by keys, then discovery and an OBEX session
    let ir = infrared_on(build);
    for k in &ir {
        d.press(k);
    }
    let (id, r) = d.job(
        Job::Discover {
            timeout: Duration::from_secs(30),
        },
        Duration::from_secs(60),
    );
    let Ok(Outcome::Discovered(found)) = r else {
        panic!(
            "{test}: the discovery (job {id}) failed: {r:?}; notes {:?}",
            notes(&d, LinkId::IR, id)
        );
    };
    assert!(d.s.link_open(LinkId::IR), "{test}: the job opened the IrDA link");
    assert!(
        !found.phone_nickname.is_empty(),
        "{test}: the phone gave no nickname: {found:?}"
    );
    let (id, r) = d.job(
        Job::ObexConnect {
            timeout: Duration::from_secs(30),
        },
        Duration::from_secs(120),
    );
    let Ok(Outcome::ObexConnected(obex)) = r else {
        panic!(
            "{test}: the OBEX session (job {id}) failed: {r:?}; notes {:?}",
            notes(&d, LinkId::IR, id)
        );
    };
    assert_eq!(
        obex.response, 0xA0,
        "{test}: OBEX CONNECT answered {:#x}",
        obex.response
    );
    assert_eq!(obex.phone_nickname, found.phone_nickname);
    // a second of rest, the machine saved, the end of the run
    let to = d.s.steps() + d.link_step * 1_000;
    d.run_to(to);
    d.command(Command::SaveSnapshot);
    let (end_at, end) = d.saves.last().cloned().expect("the end snapshot");
    d.s.end();
    d.drain();
    let opened: Vec<u64> = d
        .records
        .iter()
        .filter(|r| matches!(r.entry, ReplayEntry::Command(Command::OpenLink { .. })))
        .map(|r| r.step)
        .collect();
    assert_eq!(opened.len(), 2, "{test}: each link opened once, logged: {opened:?}");
    std::fs::write(dir.join("session.ngrl"), &d.log).expect("the log written");
    say(&format!(
        "{test}: identify over the virtual PC = ngfxe fbus over TCP ({} {}, {}); infrared on by {} keys; found \
         '{}' (hints {}), OBEX CONNECT 0xA0 (the phone takes {}-byte packets, its OBEX on LSAP {:#x}); links opened \
         at steps {opened:?}",
        g.product,
        g.revision,
        g.model,
        ir.len(),
        found.phone_nickname,
        found.hints,
        obex.max_packet,
        obex.lsap
    ));
    Logged {
        records: std::mem::take(&mut d.records),
        end_at,
        end,
    }
}

// --- the web core's driver ---------------------------------------------------------------------------------------

/// A native host for the worker's driver: a wall clock the test moves, the page's log, and the PC module, exchanged
/// with once a slice as on the desktop.
#[derive(Default)]
struct PageHost {
    wall: u64,
    log: Vec<String>,
    pc: Option<PcModule>,
}

impl ngfxe_app_driver::driver::Host for PageHost {
    fn wall_us(&self) -> u64 {
        self.wall
    }
    fn unix(&self) -> i64 {
        1_790_000_000
    }
    fn post(&mut self, e: ngfxe_app_driver::driver::PageEvent) {
        if let ngfxe_app_driver::driver::PageEvent::Log { lines } = e {
            self.log.extend(lines);
        }
    }
    fn frame(&mut self, _: &ngfxe_app_driver::driver::FrameHeader, _: &[u8]) {}
    fn pcm(&mut self, _: u64, _: &[i16]) {}
    fn audio_flush(&mut self) {}
    fn persist(&mut self, _: &ngfxe_app_driver::driver::Persist<'_>) -> Result<(), String> {
        Ok(())
    }
    fn job(&mut self, _: ngfxe_app_driver::driver::Job) {}
    fn download(&mut self, _: &str, _: Vec<u8>) {}
    fn storage_waits(&self) -> bool {
        false
    }
    fn pc(&mut self, x: &ngfxe_app_driver::driver::PcIn) -> Option<ngfxe_app_driver::driver::PcOut> {
        let pc = self.pc.as_mut()?;
        let exchanged = pc.exchange(Duration::from_nanos(x.guest_ns), x.steps, &x.links);
        Some(ngfxe_app_driver::driver::PcOut {
            exchanged,
            busy: pc.busy(),
        })
    }
}

#[allow(
    clippy::large_stack_frames,
    reason = "a test thread's frame: the launch (the options and the inputs by value) beside the phone the open \
              returns, some 16 KiB; the test harness's threads have 2 MiB"
)]
fn web_core_identify(test: &str, die: &Path, reference: &serde_json::Value) {
    use ngfxe_app_driver::driver::{Launch, Next, Phone};
    let mut options = SessionOptions::default();
    options.media.image = Some(ImageSource::Flash(HostPath(die.display().to_string())));
    let launch = Launch {
        options,
        inputs: SessionInputs {
            image: Some(Ok(std::fs::read(die).expect("the die"))),
            ..SessionInputs::default()
        },
        face: ngfxe_app_proto::face::Face::default(),
        map: ngfxe_app_model::keymap::KeyMap::builtin(),
        dir: String::from("phone"),
        keep: None,
        replay: None,
        snapshots: Vec::new(),
        sound: false,
        keep_live: false,
        xlat_profiles: Vec::new(),
        plugs: Vec::new(),
        sensors: Vec::new(),
        takes: Vec::new(),
        sounds_kept: 20,
        ota: Vec::new(),
    };
    let mut h = PageHost::default();
    let mut p: Phone<TcpEndpoint> =
        Phone::open(launch, [None, None], [None, None], &mut h).unwrap_or_else(|e| panic!("{test}: {e:?}"));
    p.command(ngfxe_app_model::command::PhoneCmd::FullSpeed(true), &mut h);
    let step = |p: &mut Phone<TcpEndpoint>, h: &mut PageHost| match p.step(h) {
        Next::Sleep(us) => h.wall += us,
        Next::Yield => h.wall += 1_000,
        Next::Wait => panic!("{test}: the web core's phone stopped"),
    };
    while p.session().steps() < 300_000_000 {
        step(&mut p, &mut h);
    }
    // the PC module, made once the phone runs (as the desktop's core makes it), given the identify
    let mut pc = PcModule::new(&p.pc_ident());
    let id = pc
        .job(Job::Identify {
            dialect: Dialect::Gnokii,
            boot_timeout: Duration::from_secs(120),
        })
        .unwrap_or_else(|e| panic!("{test}: {e}"));
    h.pc = Some(pc);
    p.pc_wake();
    assert!(
        !p.session().link_open(LinkId::FBUS),
        "{test}: the session was opened with no host link"
    );
    let opening = p.session().steps() + 100_000_000;
    while !p.session().link_open(LinkId::FBUS) {
        assert!(
            p.session().steps() < opening,
            "{test}: the module's job did not open the FBUS link: {:?}",
            h.log
        );
        step(&mut p, &mut h);
    }
    assert!(
        h.log
            .iter()
            .any(|l| l.contains("the FBUS link opened for the virtual PC")),
        "{test}: the opening is not in the log: {:?}",
        h.log
    );
    let end = p.session().steps() + 5_000_000_000;
    let done = loop {
        if let Some(l) = h
            .log
            .iter()
            .find(|l| l.contains(&format!("job {id} done")) || l.contains(&format!("job {id} failed")))
        {
            break l.clone();
        }
        assert!(
            p.session().steps() < end,
            "{test}: the web core's job did not end: {:?}",
            h.log
        );
        step(&mut p, &mut h);
    };
    for f in FIELDS {
        let want = format!("{f}: {}", reference[f]);
        assert!(
            done.contains(&want),
            "{test}: the web core's identify says no {want}: {done}"
        );
    }
    say(&format!(
        "{test}: the web core's virtual PC (the worker's driver, natively, the PC's own module lent its cable): {done}"
    ));
}

/// The trial on one build; the apps' driver on rh20-0634 only.
fn trial(build: &str) {
    let test = format!("virtual_pc::{build}");
    let Some(die) = ngfxe_tests::selected_die_or_skip(&test, build) else {
        return;
    };
    let scratch = TempDir::in_or_fresh("NGFXE_VPC_KEEP", build, &format!("vpc-{build}"))
        .unwrap_or_else(|e| panic!("{test}: a scratch directory: {e}"));
    let dir = scratch.path();
    std::fs::create_dir_all(dir.join("snapshots")).expect("a scratch directory");
    let t0 = Instant::now();
    let reference = tcp_identify(&test, build, &die);
    say(&format!(
        "{test}: ngfxe fbus identify over TCP: {} ({:.0} s)",
        FIELDS.map(|f| format!("{f} {}", reference[f])).join(", "),
        t0.elapsed().as_secs_f64()
    ));
    let logged = drive(&test, build, &die, dir, &reference);
    replay_and_hold(&test, &die, dir, &logged);
    if build == "rh20-0634" {
        web_core_identify(&test, &die, &reference);
    }
    say(&format!("{test}: PASS ({:.0} s)", t0.elapsed().as_secs_f64()));
}

macro_rules! trials {
    ($($t:ident => $build:literal;)*) => {
        $(
            #[doc = concat!("The virtual PC on the ", $build, " die.")]
            #[test]
            #[ignore = "a firmware trial: the default tier's virtual PC step (cargo xtask validate --tier default)"]
            fn $t() {
                trial($build);
            }
        )*
    };
}

trials! {
    the_virtual_pc_on_rh20_0408 => "rh20-0408";
    the_virtual_pc_on_rh20_0634 => "rh20-0634";
    the_virtual_pc_on_rm37_0310 => "rm37-0310";
    the_virtual_pc_on_rm37_0410 => "rm37-0410";
    the_virtual_pc_on_rm37_0420 => "rm37-0420";
    the_virtual_pc_on_rm37_0440 => "rm37-0440";
}
