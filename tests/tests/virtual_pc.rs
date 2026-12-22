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
//! And on a build of each shipped model, the same driver and module with what a person asks of the cable:
//!
//! - lists asked for as the phone starts, each alone and all together, wait until it has got to its SIM card, and are
//!   whole; so are messages and a calendar asked for at a moment at which it answers and refuses them; without a card,
//!   and with one whose PIN is not given, they are read without it and say which it is;
//! - cards that wait for the person to turn infrared on hold up neither a list nor an install over the cable;
//! - with infrared on (the four that have it), a picture goes by infrared while an app goes over the cable and the messages
//!   are read;
//! - a phone that goes back to a snapshot has its contacts read again, over the cable, over USB and from its memory;
//! - the 1100, the 2300 and the 1600 give their own contacts, asked for as the phone starts and again later, and say that
//!   the SIM card's are not among them; a call they have is counted as one that could not be read; their messages and their
//!   calendar end without an answer, and hold up nothing after them. The 1600, which a question for its contacts can
//!   restart, is never asked for them: they come from its memory.
//!
//! And on the phones with infrared: what their person sends by it, a picture of the Gallery or a name's business card,
//! comes to the module, of which nothing was asked, whole and under its name; so does a second one. With the module made
//! only once the phone has its infrared on, as a page loads it, each is there at the same time of the phone's. Until then
//! the phone's start, its state and its record alike, is that of a phone with no PC near. On the 6230, over Bluetooth
//! with *Send by* set to it, a picture and a business card go to the phone once its person accepts, are saved there, and
//! come back when sent from the phone; a refused file says so, and a Java app takes the cable. With the USB cable in the
//! connector it shares with the FBUS cable, its lists are read and a picture is installed over USB, as it starts and at
//! rest; with the plug out all goes over the FBUS cable again. A music file whose plug comes out on the way is taken off
//! the phone, so the same file goes when it is sent again.
//!
//! Firmware trials (`--ignored`, the default tier's `gate` profile); an absent die is a loud skip. `NGFXE_BUILDS`
//! narrows the builds; `NGFXE_VPC_KEEP=DIR` keeps each build's log and snapshots in `DIR/<build>`, emptied first
//! (outside any git tree: they hold the phone's state).

#![allow(clippy::print_stderr)]

use std::ffi::OsString;
use std::path::Path;
use std::time::{Duration, Instant};

use ngfxe_app_model::command::PhoneCmd;
use ngfxe_app_model::content::module::PcModule;
use ngfxe_app_model::content::received::Arriving;
use ngfxe_app_model::content::{ContentFile, QueueCmd, Stage, Via};
#[cfg(feature = "tiku")]
use ngfxe_app_model::content::{PhoneAsk, RefusedWhy};
use ngfxe_app_model::personal::{NoSim, PersonalFound, PersonalList, PersonalState, words};
use ngfxe_content::fixture;
use ngfxe_desc::CableLists;
use ngfxe_desc::content::{ContentKind, InstallRecipe, Transport};
use ngfxe_emu_proto::api::{Command, ReplayEntry};
use ngfxe_emu_proto::common::{HostPath, LinkId, MediaSlot};
use ngfxe_emu_proto::options::{DspChoice, ImageSource, SessionOptions};
use ngfxe_emu_session::SessionInputs;
use ngfxe_emu_session::open::media::SIM;
use ngfxe_hostlink::TcpEndpoint;
use ngfxe_hostlink::virtual_pc::{Job, JobId, Outcome, Update};
use ngfxe_media::Kind;
use ngfxe_media::personal::Keeper;
use ngfxe_pc::fbus::{Dialect, Memory};
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::{Checks, say};
use ngfxe_tests::hostlink;
use ngfxe_tests::near;
use ngfxe_tests::session::infrared_on;
use ngfxe_tests::session::{Linked, Logged, in_process, in_thread, lay_beside, replay_and_hold};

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
    if build == ngfxe_tests::tiku::BUILD {
        d.run_to(ngfxe_tests::tiku::AT_REST);
    }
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

/// A native host for the worker's driver: a wall clock the test moves, the phone's log, and the PC module, exchanged
/// with once a slice as on the desktop.
#[derive(Default)]
struct PageHost {
    wall: u64,
    /// The folder's log, which has each line at once (the page has it with the next status).
    log: Vec<String>,
    /// The snapshot saved last.
    snapshot: Option<Vec<u8>>,
    pc: Option<Box<PcModule>>,
    /// The module is not made yet: the phone it is for, and how often the phone asks for it in vain once it needs it.
    loads: Option<(ngfxe_app_model::content::cable::PcIdent, u32)>,
}

impl ngfxe_app_driver::driver::Host for PageHost {
    fn wall_us(&self) -> u64 {
        self.wall
    }
    fn unix(&self) -> i64 {
        1_790_000_000
    }
    fn post(&mut self, _: ngfxe_app_driver::driver::PageEvent) {}
    fn frame(&mut self, _: &ngfxe_app_driver::driver::FrameHeader, _: &[u8]) {}
    fn pcm(&mut self, _: u64, _: &[i16], _: &[i16]) {}
    fn audio_flush(&mut self) {}
    fn persist(
        &mut self,
        _: &ngfxe_app_driver::driver::Persist<'_>,
    ) -> Result<ngfxe_app_driver::driver::Given, String> {
        Ok(ngfxe_app_driver::driver::Given::Kept)
    }
    fn job(&mut self, j: ngfxe_app_driver::driver::Job) {
        match j {
            ngfxe_app_driver::driver::Job::Snapshot { bytes, .. } => self.snapshot = Some(bytes),
            ngfxe_app_driver::driver::Job::Log { lines, .. } => self.log.extend(lines),
            _ => {}
        }
    }
    fn download(&mut self, _: &str, _: Vec<u8>) {}
    fn storage_waits(&self) -> bool {
        false
    }
    fn pc(&mut self, x: &ngfxe_app_driver::driver::PcIn) -> Option<ngfxe_app_driver::driver::PcOut> {
        if let Some((ident, turns)) = &mut self.loads {
            let mut out = ngfxe_app_driver::driver::PcOut::default();
            if !x.opens {
                // nothing yet to answer: the PC is there on infrared, as a page says before it loads the module
                out.exchanged.there[1] = true;
                return Some(out);
            }
            if *turns > 0 {
                *turns -= 1;
                out.late = true;
                return Some(out);
            }
            self.pc = Some(Box::new(PcModule::new(ident)));
            self.loads = None;
        }
        let pc = self.pc.as_mut()?;
        if let Some(s) = &x.service {
            pc.lent(s);
        }
        if let Some(memory) = &x.memory {
            pc.memory(memory);
        }
        let exchanged = pc.exchange(Duration::from_nanos(x.guest_ns), x.steps, &x.links, x.card);
        Some(ngfxe_app_driver::driver::PcOut {
            exchanged,
            busy: pc.busy(),
            late: false,
        })
    }
}

/// From the start to the idle screen, on every phone that sends here.
const IDLE: Duration = Duration::from_secs(50);

/// The board's key that is the USB cable in its connector, where it has one.
const USB_KEY: &str = "usb";

/// What a page knows of its phone: the keys' names, and that [`USB_KEY`] is a plug.
fn face(keys: &[String]) -> ngfxe_app_proto::face::Face {
    use ngfxe_app_model::input::KeyKind;
    use ngfxe_app_proto::face::{Face, FaceAccessory, FaceConnector};
    let mut kinds = vec![KeyKind::Press; keys.len()];
    let mut connectors = Vec::new();
    if let Some(usb) = keys.iter().position(|k| k == USB_KEY) {
        kinds[usb] = KeyKind::Plug;
        connectors.push(FaceConnector {
            id: String::from("pop-port"),
            options: vec![FaceAccessory {
                id: String::from("usb-cable"),
                key: u16::try_from(usb).ok(),
                ..FaceAccessory::default()
            }],
            ..FaceConnector::default()
        });
    }
    Face {
        names: keys.to_vec(),
        kinds,
        connectors,
        ..Face::default()
    }
}

/// The apps' driver on a phone.
struct Page {
    p: Box<ngfxe_app_driver::driver::Phone<TcpEndpoint>>,
    h: PageHost,
    test: String,
}

impl Page {
    #[allow(
        clippy::large_stack_frames,
        reason = "a test thread's frame: the launch (the options and the inputs by value) beside the phone the open \
                  returns, some 16 KiB; the test harness's threads have 2 MiB"
    )]
    /// The phone on `die`; `keys`: its keys' names in the board's order, for [`Page::press`].
    fn open(
        test: &str,
        die: &Path,
        keys: &[String],
        configure: impl FnOnce(&mut SessionOptions, &mut SessionInputs),
    ) -> Page {
        use ngfxe_app_driver::driver::{Launch, Phone};
        let mut options = SessionOptions::default();
        options.media.image = Some(ImageSource::Flash(HostPath(die.display().to_string())));
        let mut inputs = SessionInputs {
            image: Some(Ok(std::fs::read(die).expect("the die"))),
            ..SessionInputs::default()
        };
        configure(&mut options, &mut inputs);
        lay_beside(&options, &mut inputs);
        let launch = Launch {
            options,
            inputs,
            face: face(keys),
            map: ngfxe_app_model::keymap::KeyMap::builtin(),
            dir: String::from("phone"),
            keep: None,
            as_kept: true,
            replay: None,
            snapshots: Vec::new(),
            sound: false,
            keep_live: false,
            xlat_profiles: Vec::new(),
            xlat_store: None,
            moment: None,
            plugs: Vec::new(),
            sensors: Vec::new(),
            left: None,
            takes: Vec::new(),
            sounds_kept: 20,
            buzzer: ngfxe_app_model::options::BuzzerChoice::default(),
            ota: Vec::new(),
            mailbox: None,
            fast_start: None,
            ports: ngfxe_app_driver::driver::Ports::default(),
        };
        let mut h = PageHost::default();
        let mut p: Phone<TcpEndpoint> = Phone::open(launch, &mut h).unwrap_or_else(|e| panic!("{test}: {e:?}"));
        p.command(PhoneCmd::FullSpeed(true), &mut h);
        Page {
            p: Box::new(p),
            h,
            test: test.to_owned(),
        }
    }

    fn step(&mut self) {
        use ngfxe_app_driver::driver::Next;
        match self.p.step(&mut self.h) {
            Next::Sleep(us) => self.h.wall += us,
            Next::Yield => self.h.wall += 1_000,
            Next::Wait => panic!("{}: the phone stopped", self.test),
        }
    }

    fn run_to(&mut self, steps: u64) {
        while self.p.session().steps() < steps {
            self.step();
        }
    }

    /// The phone's own time.
    fn now(&self) -> Duration {
        ngfxe_hostlink::frontend::guest_of(self.p.session())
    }

    fn rest(&mut self, d: Duration) {
        let end = self.now() + d;
        while self.now() < end {
            self.step();
        }
    }

    /// Presses the keys `names`, one after another.
    fn press(&mut self, names: &[String]) {
        for n in names {
            let key = self.p.face().names.iter().position(|k| k == n);
            let key = key.unwrap_or_else(|| panic!("{}: no key {n}", self.test));
            self.p.command(PhoneCmd::Hold { key, ms: 120 }, &mut self.h);
            self.rest(Duration::from_millis(1_700));
        }
    }

    /// The queue's item `k` (the items by their age), once its stage is as `there` has it; at most `within` from now.
    #[cfg(feature = "tiku")]
    fn stage_of(&mut self, k: usize, within: Duration, there: impl Fn(&Stage) -> bool) -> Stage {
        let end = self.now() + within;
        loop {
            self.step();
            let v = self.pc().view();
            let s = v.items.into_iter().nth(k).expect("the item").stage;
            if there(&s) {
                return s;
            }
            assert!(self.now() < end, "{}: item {k}: {s:?}: {:?}", self.test, self.h.log);
        }
    }

    fn pc(&mut self) -> &mut PcModule {
        let ident = self.p.pc_ident();
        self.p.pc_wake();
        self.h.pc.get_or_insert_with(|| Box::new(PcModule::new(&ident)))
    }
}

fn web_core_identify(test: &str, die: &Path, reference: &serde_json::Value) {
    let mut page = Page::open(test, die, &[], |_, _| {});
    page.run_to(300_000_000);
    // the PC module, made once the phone runs (as the desktop's core makes it), given the identify
    let id = page
        .pc()
        .job(Job::Identify {
            dialect: Dialect::Gnokii,
            boot_timeout: Duration::from_secs(120),
        })
        .unwrap_or_else(|e| panic!("{test}: {e}"));
    assert!(
        !page.p.session().link_open(LinkId::FBUS),
        "{test}: the session was opened with no host link"
    );
    let opening = page.p.session().steps() + 100_000_000;
    while !page.p.session().link_open(LinkId::FBUS) {
        assert!(
            page.p.session().steps() < opening,
            "{test}: the module's job did not open the FBUS link: {:?}",
            page.h.log
        );
        page.step();
    }
    let log = &page.h.log;
    assert!(
        log.iter()
            .any(|l| l.contains("the FBUS link opened for the virtual PC")),
        "{test}: the opening is not in the log: {log:?}"
    );
    let end = page.p.session().steps() + 5_000_000_000;
    let ended = [format!("job {id} done"), format!("job {id} failed")];
    let done = loop {
        if let Some(l) = page.h.log.iter().find(|l| ended.iter().any(|e| l.contains(e))) {
            break l.clone();
        }
        assert!(
            page.p.session().steps() < end,
            "{test}: the web core's job did not end: {:?}",
            page.h.log
        );
        page.step();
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

// --- what a person asks of the cable -------------------------------------------------------------------------------

/// A phone as a session left it.
struct Left {
    /// Its media, each by its slot, the die the first.
    media: Vec<(String, Vec<u8>)>,
    /// The SIM card's file.
    sim: Vec<u8>,
    /// Its keys' names.
    keys: Vec<String>,
}

/// The phone's keys' names.
fn keys_of(d: &Linked) -> Vec<String> {
    d.s.keypad()
        .map_or_else(Vec::new, |p| p.keys.iter().map(|k| k.name.to_string()).collect())
}

/// A phone left with three texts on its SIM card and a contact of its own; with two contacts on the card where it takes
/// them (`on_card`), else with a call nobody answered.
fn left(test: &str, build: &str, die: &Path, on_card: bool) -> Left {
    let mut d = Linked::open(test, die, |o, _| own_dsp(build, o));
    d.run_to(600_000_000);
    for text in ["One", "Two", "Three"] {
        d.command(Command::SmsIn {
            from: String::from("+15550100"),
            text: String::from(text),
        });
        let to = d.s.steps() + 150_000_000;
        d.run_to(to);
    }
    let contacts = [(Memory::Sim, 1), (Memory::Sim, 2), (Memory::Phone, 1)];
    for (memory, location) in contacts.into_iter().filter(|(m, _)| on_card || *m == Memory::Phone) {
        let job = Job::WritePhonebook {
            memory,
            location,
            name: format!("Ada {location}"),
            number: format!("+155501{location:02}"),
        };
        let (_, w) = d.job(job, Duration::from_secs(60));
        assert!(matches!(&w, Ok(Outcome::PhonebookWrite(w)) if w.ok), "{test}: {w:?}");
    }
    if !on_card {
        d.command(Command::CallIn {
            from: String::from("+15550111"),
        });
        let to = d.s.steps() + 150_000_000;
        d.run_to(to);
        d.command(Command::Hangup);
    }
    let to = d.s.steps() + 150_000_000;
    d.run_to(to);
    let keys = keys_of(&d);
    let end = d.finish();
    let whole = |m| ngfxe_emu_session::surface::read_whole(m).expect("a medium").to_vec();
    Left {
        media: end.media.iter().map(|(s, m)| (s.0.clone(), whole(&**m))).collect(),
        sim: end.sim.unwrap_or_else(|| panic!("{test}: nothing on the card")),
        keys,
    }
}

impl Left {
    /// Its media written into `dir`, each beside the die: the die's path.
    fn laid(&self, dir: &Path) -> std::path::PathBuf {
        let start = dir.join("start.nor");
        for (i, (slot, bytes)) in self.media.iter().enumerate() {
            let own = slot.rsplit_once('.').map_or(slot.as_str(), |(_, own)| own);
            let at = if i == 0 {
                start.clone()
            } else {
                start.with_extension(own)
            };
            std::fs::write(at, bytes).expect("a medium written");
        }
        start
    }
}

/// The DSP the build's runs are recorded on.
fn own_dsp(build: &str, o: &mut SessionOptions) {
    if ngfxe_tests::builds()
        .get(build)
        .is_some_and(|b| b.recorded_on_own_code())
    {
        o.machine.dsp = DspChoice::Lle;
    }
}

/// The lists asked for, once all are read: each with what it says and when it came, and what was said while they waited.
fn lists(page: &mut Page, ask: &[PersonalList]) -> (Vec<(PersonalFound, Duration)>, Vec<String>) {
    let from = page.now();
    page.pc().read_personal(ask);
    let (mut found, mut said) = (Vec::new(), Vec::new());
    while found.len() < ask.len() {
        page.step();
        let now = page.now();
        assert!(now - from < Duration::from_secs(90), "{}: {said:?}", page.test);
        let pc = page.pc();
        found.extend(pc.personal_found().into_iter().map(|f| (f, now - from)));
        for row in pc.personal_changed().into_iter().flat_map(|v| v.rows) {
            assert!(row.state != PersonalState::Failed, "{row:?}");
            said.extend(row.why.filter(|w| !said.contains(w)));
        }
    }
    (found, said)
}

/// The phone goes back to a snapshot saved after its contacts were read, by a person who has them open: asked for at once
/// and by a PC that was idle, they are read again, and are the same. How long that took.
fn after_a_snapshot(page: &mut Page) -> Duration {
    let contacts = |page: &mut Page| {
        let (found, _) = lists(page, &[PersonalList::Contacts]);
        let (f, took) = found.into_iter().next().expect("the list");
        (f.found.contacts.expect("contacts"), took)
    };
    let (was, _) = contacts(page);
    assert!(!was.is_empty(), "{}: a list to compare", page.test);
    page.rest(Duration::from_secs(2));
    page.p.command(PhoneCmd::SaveSnapshot, &mut page.h);
    let snapshot = page.h.snapshot.take().expect("the snapshot");
    page.rest(Duration::from_secs(5));
    let refused = page.p.load("test.snap", snapshot, &mut page.h);
    assert!(refused.is_none(), "{}", page.test);
    let back = |l: &String| l.contains("restored  test.snap");
    assert!(page.h.log.iter().any(back), "{}: it did not go back", page.test);
    let (is, took) = contacts(page);
    assert_eq!(is, was, "{}", page.test);
    took
}

/// Lists asked for that the phone does not give: each ends without an answer. How long that took.
fn not_given(page: &mut Page, ask: &[PersonalList]) -> Duration {
    let from = page.now();
    page.pc().read_personal(ask);
    let mut ended = Vec::new();
    while ended.len() < ask.len() {
        page.step();
        let now = page.now();
        assert!(now - from < Duration::from_secs(120), "{}: {ended:?}", page.test);
        if let Some(v) = page.pc().personal_changed() {
            ended = v.rows;
            ended.retain(|r| r.state == PersonalState::Failed);
        }
    }
    assert!(
        ended.iter().all(|r| r.why.as_deref() == Some(words::SILENT)),
        "{ended:?}"
    );
    assert!(page.pc().personal_found().is_empty(), "{}", page.test);
    page.now() - from
}

/// How many texts and contacts the SIM card keeps of what was found.
fn of_card(found: &[(PersonalFound, Duration)]) -> (usize, usize) {
    let all = || found.iter().map(|(f, _)| &f.found);
    let texts = all().flat_map(|p| p.messages.iter().flatten());
    let contacts = all().flat_map(|p| p.contacts.iter().flatten());
    (
        texts.filter(|m| m.keeper == Keeper::Sim).count(),
        contacts.filter(|c| c.keeper == Keeper::Sim).count(),
    )
}

/// The lists the phone's description says it gives a computer (`Abilities::lists`), by which the page offers them.
fn stated(build: &str) -> CableLists {
    let (product, _) = ngfxe_catalogue::CATALOGUE.build(build).expect("a registered build");
    product.abilities.lists.value().expect("its lists are stated")
}

/// Each list asked for alone as the phone starts, as a person opens it: it comes without being asked for again, and has
/// all that the same phone gives later, the SIM card's part with it.
fn each_on_its_own(test: &str, phone: impl Fn() -> Page) {
    use PersonalList::{Calls, Contacts, Messages};
    for (list, of) in [(Messages, (3, 0)), (Contacts, (0, 2)), (Calls, (0, 0))] {
        let mut page = phone();
        let (first, _) = lists(&mut page, &[list]);
        assert_eq!(of_card(&first), of, "{test}: {list:?}, the card's");
        page.rest(Duration::from_secs(20));
        let (later, _) = lists(&mut page, &[list]);
        let ((f, at), (l, _)) = (&first[0], &later[0]);
        assert_eq!((f.no_sim, f.lost), (None, 0), "{test}: {list:?}");
        assert_eq!(f.found, l.found, "{test}: {list:?}, read as it starts and later");
        say(&format!(
            "{test}: {list:?} asked for alone at the start, whole after {at:.1?}"
        ));
    }
}

/// Lists asked for as the phone starts (module head).
fn at_start(test: &str, build: &str, die: &Path, left: &Left) -> Page {
    use PersonalList::{Calendar, Calls, Contacts, Messages};
    assert_eq!(stated(build), CableLists::ALL, "{test}");
    let card = |spec: &str, sim: Option<&[u8]>| {
        Page::open(test, die, &left.keys, |o, i| {
            own_dsp(build, o);
            o.sim.spec = String::from(spec);
            i.media
                .extend(sim.map(|b| (MediaSlot(String::from(SIM)), Ok(b.to_vec()))));
        })
    };
    let mut none = card("none", None);
    let (found, _) = lists(&mut none, &[Messages, Contacts]);
    let why: Vec<_> = found.iter().map(|(f, _)| f.no_sim).collect();
    assert_eq!(why, [Some(NoSim::Out); 2], "{test}");
    let mut pin = card("pin:1234", Some(&left.sim));
    let (found, _) = lists(&mut pin, &[Messages, Contacts]);
    let why: Vec<_> = found.iter().map(|(f, _)| f.no_sim).collect();
    assert_eq!(why, [Some(NoSim::Pin); 2], "{test}");
    assert_eq!(of_card(&found), (0, 0), "{test}");

    // a moment at which it answers and refuses both lists, or one: looked for with a phone of its own at each
    let refusing = |ms: u64| {
        let mut page = card("mini", Some(&left.sim));
        page.rest(Duration::from_millis(ms));
        page.pc().read_personal(&[Messages, Calendar]);
        while page.now() < Duration::from_millis(ms + 200) {
            page.step();
            if page.h.log.iter().any(|l| l.contains("the phone gives a PC no ")) {
                return Some((ms, Box::new(page))); // boxed: a phone more would make this frame too large
            }
        }
        None
    };
    let found = (300..=2000).step_by(50).find_map(refusing);
    let (ms, mut page) = found.unwrap_or_else(|| panic!("{test}: it refuses neither at any moment"));
    let rows = page.pc().personal_changed().map_or_else(Vec::new, |v| v.rows);
    assert!(
        rows.iter().all(|r| r.state != PersonalState::Failed),
        "{test}: {rows:?}"
    );
    let (found, _) = lists(&mut page, &[Messages, Calendar]);
    assert_eq!(of_card(&found), (3, 0), "{test}: the card's texts");
    say(&format!("{test}: refused {ms} ms after the start, and read later"));

    each_on_its_own(test, || card("mini", Some(&left.sim)));
    let mut page = card("mini", Some(&left.sim));
    let (found, said) = lists(&mut page, &[Messages, Contacts, Calls]);
    assert_eq!(of_card(&found), (3, 2), "{test}: the card's texts and contacts");
    assert!(found.iter().all(|(f, _)| f.no_sim.is_none() && f.lost == 0), "{test}");
    assert_eq!(said, [words::STARTING], "{test}");
    // whether the card's contacts come before the calls is the phone's own affair
    let came: Vec<_> = found.iter().map(|(f, t)| (f.list, *t)).collect();
    let at = |list| came.iter().position(|(l, _)| *l == list);
    assert!(
        at(Calls) < at(Messages),
        "{test}: what needs no card does not wait for it: {came:?}"
    );
    let last = found.iter().map(|(_, t)| *t).max().unwrap_or_default();
    say(&format!(
        "{test}: the lists asked for at the start were whole after {last:.1?}"
    ));
    page
}

/// What the items of the queue do: each title with its stage.
fn stages(page: &mut Page) -> Vec<(String, Stage)> {
    let v = page.pc().view();
    v.items.into_iter().map(|i| (i.title, i.stage)).collect()
}

/// Installs and a list while infrared is waited for, then while it is used (module head).
fn both_links(page: &mut Page, build: &str) {
    let test = page.test.clone();
    let file = |n: &str, b: Vec<u8>| ContentFile::new(n, b);
    let card = |n: &str| file(&format!("{n}.vcf"), fixture::vcard(n, "Example", "+15550123"));
    let _ = page
        .pc()
        .add(vec![card("Bea"), card("Cy"), file("Now.gif", fixture::gif())]);
    let from = page.now();
    let (found, said) = lists(page, &[PersonalList::Contacts]);
    let read = page.now() - from;
    assert!(found[0].1 < Duration::from_secs(10), "{test}: {:?}", found[0].1);
    assert!(!said.iter().any(|w| w == words::STARTING), "{test}: {said:?}");
    let put = |s: &[(String, Stage)], n: &str| s.iter().any(|(t, s)| t == n && matches!(s, Stage::Installed { .. }));
    let mut s = stages(page);
    while !put(&s, "Now.gif") {
        page.step();
        s = stages(page);
        assert!(page.now() - from < Duration::from_secs(30), "{test}: {s:?}");
    }
    let waits = |s: &Stage| matches!(s, Stage::WaitingLink { .. });
    // the 3220 and the 3100 have no infrared, and their cards go over the cable too
    let infrared = !matches!(build, "rh37-v0622" | "rh19-v0631");
    let behind = waits(&s[0].1) && s[1].1 == Stage::Checked;
    assert_eq!(
        behind, infrared,
        "{test}: a card waits for infrared, the other behind it: {s:?}"
    );
    let both = page.now() - from;

    // the four that have infrared: the cards go, and a picture while an app and the messages go over the cable
    let mut at_once = String::from("no infrared on this phone");
    if infrared {
        page.press(&[String::from("end")]);
        page.press(&infrared_on(build));
        let ended = |s: &[(String, Stage)]| s.iter().all(|(_, s)| s.ended());
        let began = page.now();
        while !ended(&s) {
            page.step();
            s = stages(page);
            assert!(page.now() - began < Duration::from_secs(90), "{test}: {s:?}");
        }
        assert!(
            s.iter()
                .all(|(_, s)| matches!(s, Stage::Installed { .. } | Stage::Sent { .. })),
            "{test}: {s:?}"
        );
        page.pc().command(QueueCmd::Clear);
        page.rest(Duration::from_secs(4));
        page.press(&["end", "end"].map(String::from));
        page.press(&infrared_on(build));
        page.pc().command(QueueCmd::Prefer {
            via: Some(Via::Infrared),
        });
        let mut big = fixture::jpeg();
        // trailing bytes are no part of the picture: it takes some ten seconds to send. By folder browsing it goes in
        // packets of 1 KiB; an inbox takes it in packets of the phone's size (the 6020's 32,767 bytes [C:run]), so
        // there it is three packets' worth, its progress seen before the end
        let to_inbox = ngfxe_catalogue::caps::by_id(build)
            .and_then(|c| c.route(ContentKind::Jpeg, |t| t == Transport::Irda))
            .is_some_and(|r| matches!(r.recipe, InstallRecipe::ObexInbox { .. }));
        big.resize(if to_inbox { 100_000 } else { 30_000 }, 0);
        let _ = page.pc().add(vec![file("Big.jpg", big)]);
        page.pc().command(QueueCmd::Prefer { via: None });
        let began = page.now();
        loop {
            page.step();
            s = stages(page);
            if matches!(&s[0].1, Stage::Sending { done, .. } if *done > 0) {
                break;
            }
            assert!(page.now() - began < Duration::from_secs(60), "{test}: {s:?}");
        }
        let jar = fixture::jar("NgBoth", 1, "Nokia-MIDlet-Category: Game\r\n");
        let _ = page.pc().add(vec![file("NgBoth.jar", jar)]);
        page.pc().read_personal(&[PersonalList::Messages]);
        let (mut overlap, mut whole) = ([false; 2], false);
        while !(ended(&s) && whole) {
            page.step();
            s = stages(page);
            let sending = matches!(s[0].1, Stage::Sending { .. });
            overlap[0] |= sending && matches!(s[1].1, Stage::Sending { .. });
            let pc = page.pc();
            for f in pc.personal_found() {
                overlap[1] |= sending;
                let n = of_card(&[(f, Duration::ZERO)]).0;
                whole = n == 3;
                assert!(whole, "{test}: {n} of the card's texts");
            }
            assert!(page.now() - began < Duration::from_secs(120), "{test}: {s:?}");
        }
        assert!(
            s.iter()
                .all(|(_, s)| matches!(s, Stage::Installed { .. } | Stage::Sent { .. })),
            "{test}: {s:?}"
        );
        assert_eq!(overlap, [true; 2], "{test}: at the same time, the app and the messages");
        at_once = format!(
            "a picture by infrared with an app and the messages over the cable in {:.1?}",
            page.now() - began
        );
    }
    say(&format!(
        "{test}: while two cards waited for infrared the contacts were read in {read:.1?} and a picture installed after {both:.1?}; {at_once}"
    ));
}

fn asked(build: &str) {
    let test = format!("virtual_pc::asked::{build}");
    let Some(die) = ngfxe_tests::selected_die_or_skip(&test, build) else {
        return;
    };
    let scratch = TempDir::new(&format!("vpc-asked-{build}")).unwrap_or_else(|e| panic!("{test}: {e}"));
    let left = left(&test, build, &die, true);
    let start = left.laid(scratch.path());
    let mut page = at_start(&test, build, &start, &left);
    page.run_to(600_000_000);
    both_links(&mut page, build);
    let again = after_a_snapshot(&mut page);
    say(&format!("{test}: PASS (after a snapshot the contacts in {again:.1?})"));
}

/// A phone that takes no installs: its lists as it starts.
fn asked_at_start(build: &str) {
    let test = format!("virtual_pc::asked_at_start::{build}");
    let Some(die) = ngfxe_tests::selected_die_or_skip(&test, build) else {
        return;
    };
    let scratch = TempDir::new(&format!("vpc-start-{build}")).unwrap_or_else(|e| panic!("{test}: {e}"));
    let left = left(&test, build, &die, true);
    let start = left.laid(scratch.path());
    let _ = at_start(&test, build, &start, &left);
    say(&format!("{test}: PASS"));
}

/// A phone that gives a PC its own contacts alone: those, as it starts and later, and what is said of the rest.
fn asked_of_its_own(build: &str) {
    use PersonalList::{Calendar, Calls, Contacts, Messages};
    let test = format!("virtual_pc::asked_of_its_own::{build}");
    assert_eq!(stated(build), CableLists::CONTACTS, "{test}");
    let Some(die) = ngfxe_tests::selected_die_or_skip(&test, build) else {
        return;
    };
    let scratch = TempDir::new(&format!("vpc-own-{build}")).unwrap_or_else(|e| panic!("{test}: {e}"));
    let left = left(&test, build, &die, false);
    let start = left.laid(scratch.path());
    let mut took = Vec::new();
    for (spec, why) in [("none", NoSim::Out), ("mini", NoSim::NotGiven)] {
        let mut page = Page::open(&test, &start, &left.keys, |o, i| {
            own_dsp(build, o);
            o.sim.spec = String::from(spec);
            if spec != "none" {
                i.media.push((MediaSlot(String::from(SIM)), Ok(left.sim.clone())));
            }
        });
        for at in [0, 900_000_000] {
            page.run_to(at);
            let (found, _) = lists(&mut page, &[Contacts, Calls]);
            let of = |l| &found.iter().find(|(f, _)| f.list == l).expect("both lists").0;
            let (contacts, calls) = (of(Contacts), of(Calls));
            let own: Vec<_> = contacts.found.contacts.iter().flatten().collect();
            let own: Vec<_> = own.iter().map(|c| (c.name.as_str(), c.keeper)).collect();
            assert_eq!(own, [("Ada 1", Keeper::Phone)], "{test}: {spec}");
            assert_eq!((contacts.no_sim, contacts.lost), (Some(why), 0), "{test}: {spec}");
            assert_eq!(calls.found.calls.as_deref(), Some(&[][..]), "{test}: {spec}");
            assert_eq!((calls.no_sim, calls.lost), (None, 1), "{test}: {spec}");
            let last = found.iter().map(|(_, t)| *t).max().unwrap_or_default();
            assert!(last < Duration::from_secs(10), "{test}: {spec}: waited {last:.1?}");
            took.push(format!("card {spec}, asked at step {at}: {last:.1?}"));
            let refused = not_given(&mut page, &[Messages, Calendar]);
            took.push(format!("no messages and no calendar after {refused:.1?}"));
        }
        let again = after_a_snapshot(&mut page);
        took.push(format!("after a snapshot: {again:.1?}"));
        let (product, _) = ngfxe_catalogue::CATALOGUE.build(build).expect("a registered build");
        let in_memory = product.abilities.contacts_in.value().flatten().is_some();
        let said = |what: &str| page.h.log.iter().any(|l| l.contains(what));
        assert_eq!(
            said("read the phone's contacts"),
            !in_memory,
            "{test}: {spec}: asked for them"
        );
        assert_eq!(said("contacts read from its memory: 1,"), in_memory, "{test}: {spec}");
    }
    say(&format!("{test}: PASS ({})", took.join("; ")));
}

/// What a person sends from a phone by infrared, and what of it arrives.
struct Sent {
    /// The keys from the idle screen to what is sent.
    to: &'static str,
    /// The keys that send it.
    send: &'static str,
    name: Option<&'static str>,
    kind: Kind,
    size: u64,
    /// The file's first and last bytes.
    ends: [&'static [u8]; 2],
}

/// A GIF of a phone's Gallery.
const fn gif(to: &'static str, send: &'static str, name: &'static str, size: u64) -> Sent {
    Sent {
        to,
        send,
        name: Some(name),
        kind: Kind::Gif,
        size,
        ends: [b"GIF8", b";"],
    }
}

/// The business card of a name just saved (`note`: until the phone's note on it has gone).
const fn card(to: &'static str, send: &'static str, size: u64) -> Sent {
    Sent {
        to,
        send,
        name: Some("Nokia.vcf"),
        kind: Kind::VCard,
        size,
        ends: [b"BEGIN:VCARD\r\n", b"END:VCARD\r\n"],
    }
}

/// Each phone's own: a picture of the Gallery by Options, Send, Via infrared where it has one there; a name's business
/// card on the others.
fn sent_by(build: &str) -> Sent {
    match build {
        "nhl4jx-v0541" | "rm37-0440" => card(
            "lsk down down lsk down lsk 2 lsk 5 5 5 1 2 3 4 lsk note",
            "lsk down down down down down down down down down down lsk lsk",
            66,
        ),
        "nhm7-v0620" => card(
            "rsk down lsk 2 lsk 5 5 5 1 2 3 4 lsk note",
            "lsk down down down down down down down down down lsk lsk",
            70,
        ),
        "npl5-v0317" => gif(
            "select down down down down select down down select select",
            "lsk down select down select",
            "Presence01.gif",
            2_681,
        ),
        "rh12-v0550" => gif(
            "select down down down down select down down down select select",
            "lsk down select down select",
            "Clip-art01.gif",
            1_019,
        ),
        "rh20-0408" => Sent {
            to: "lsk down down down down lsk lsk down down lsk",
            send: "lsk down down lsk down lsk",
            name: Some("Abstract3.jpg"),
            kind: Kind::Jpeg,
            size: 7_934,
            ends: [b"\xFF\xD8\xFF", b"\xFF\xD9"],
        },
        "rh20-0634" => gif(
            "lsk down down down down lsk lsk lsk",
            "lsk down down lsk down lsk",
            "Clip-art04.gif",
            1_062,
        ),
        // its theme's moving screen saver, which the first key only wakes: End first
        "rm30-v0352" => gif(
            "end select down down down down select down down down select down select",
            "lsk down down select down select",
            "Pres_01.gif",
            2_681,
        ),
        "rm30-v0522" => gif(
            "select down down down down select down down down select down select",
            "lsk down down select down select",
            "Clip-art01.gif",
            1_019,
        ),
        _ => panic!("{build}: what it sends is not written down"),
    }
}

/// Files the person sends from the phone (module head), twice the same; `late`: the PC's module is loaded only once the
/// phone has its infrared on. When each was there, after its last key.
fn sends(test: &str, build: &str, die: &Path, keys: &[String], late: bool) -> Vec<Duration> {
    let sent = sent_by(build);
    let mut page = Page::open(test, die, keys, |o, _| own_dsp(build, o));
    let press = |page: &mut Page, keys: &str| {
        for k in keys.split_whitespace() {
            if k == "note" {
                page.rest(Duration::from_secs(10));
            } else {
                page.press(&[String::from(k)]);
            }
        }
    };
    if late {
        page.h.loads = Some((page.p.pc_ident(), 40));
        page.p.pc_wake();
    } else {
        let none = page.pc().received_changed().expect("the PC is there from the start");
        assert_eq!((none.pc.as_str(), none.files.len()), ("ngfxe PC", 0), "{test}");
    }
    // asked nothing from here on: what comes is read where the module keeps it
    let kept = |page: &Page| page.h.pc.as_ref().map(|pc| pc.received().clone());
    page.rest(IDLE);
    press(&mut page, sent.to);
    assert_eq!(
        page.h.pc.is_none(),
        late,
        "{test}: the module waits for the phone's infrared"
    );
    let took = (1..=2_usize)
        .map(|n| {
            press(&mut page, sent.send);
            let began = page.now();
            while kept(&page).is_none_or(|k| k.view().files.len() < n || k.coming_now()) {
                page.step();
                assert!(page.now() - began < Duration::from_secs(40), "{test}: file {n}");
            }
            let took = page.now() - began;
            let received = kept(&page).expect("the module");
            let f = received.view().files.swap_remove(n - 1);
            assert_eq!(
                (f.name.as_deref(), f.kind, f.size, f.stage),
                (sent.name, sent.kind, sent.size, Arriving::Here),
                "{test}"
            );
            let whole = received.file(&f.id).expect("its bytes").bytes;
            assert!(
                u64::try_from(whole.len()) == Ok(sent.size)
                    && whole.starts_with(sent.ends[0])
                    && whole.ends_with(sent.ends[1]),
                "{test}: not the file"
            );
            // the phone says it is sent, and shows the list again
            page.rest(Duration::from_secs(6));
            took
        })
        .collect();
    assert!(page.pc().view().items.is_empty(), "{test}: nothing was asked for");
    took
}

/// What the person sends from the phone comes to the PC, there from its start or made late; until then nothing moves.
fn sent_from_it(build: &str) {
    let test = format!("virtual_pc::sent_from_it::{build}");
    let Some(die) = ngfxe_tests::selected_die_or_skip(&test, build) else {
        return;
    };
    // the 6230's start needs its other memory and has a trial of its own (`tiku_devices`)
    if build != "rh12-v0550" {
        let mut options = SessionOptions::default();
        own_dsp(build, &mut options);
        let media = near::Media {
            dsp: options.machine.dsp,
            ..near::Media::from(std::fs::read(&die).expect("the die"))
        };
        near::nothing_moves(
            &mut Checks::new(&test),
            &media,
            [false, true, false, false],
            300_000_000,
        )
        .unwrap_or_else(|e| panic!("{test}: a PC near it: {e:?}"));
    }
    let keys = keys_of(&Linked::open(&test, &die, |o, _| own_dsp(build, o)));
    let there = sends(&test, build, &die, &keys, false);
    say(&format!("{test}: here {there:.1?} after the last key"));
    // a page loads the module when the phone opens its infrared: the phone notices nothing
    assert_eq!(
        sends(&test, build, &die, &keys, true),
        there,
        "{test}: the PC's module made late"
    );
    say(&format!("{test}: PASS"));
}

/// A file put into the queue as its item `k`, and the phone's question whether it may come answered with `answer`: the
/// stage it ends in.
#[cfg(feature = "tiku")]
fn over_the_air(page: &mut Page, k: usize, file: ContentFile, answer: &str) -> Stage {
    let _ = page.pc().add(vec![file]);
    answered(page, k, answer)
}

/// The phone's question about the queue's item `k` answered with the key `answer`: the stage the item ends in.
#[cfg(feature = "tiku")]
fn answered(page: &mut Page, k: usize, answer: &str) -> Stage {
    let _ = page.stage_of(k, Duration::from_secs(60), |s| {
        matches!(
            s,
            Stage::WaitingPhone {
                ask: Some(PhoneAsk::Accept),
                ..
            }
        )
    });
    page.press(&[answer.to_owned()]);
    page.stage_of(k, Duration::from_secs(900), Stage::ended)
}

/// What the phone sends from here on, the PC's `n`th: its keys pressed, the PC picked once the phone has found it, and
/// the file whole here.
#[cfg(feature = "tiku")]
fn sent_to_the_pc(page: &mut Page, n: usize, keys: &str) -> (String, Kind, Vec<u8>) {
    page.press(&keys.split_whitespace().map(String::from).collect::<Vec<_>>());
    page.rest(Duration::from_secs(16));
    page.press(&[String::from("select")]);
    let kept = |page: &Page| page.h.pc.as_ref().expect("the module").received().clone();
    let began = page.now();
    while kept(page).view().files.len() < n || kept(page).coming_now() {
        page.step();
        assert!(
            page.now() - began < Duration::from_secs(40),
            "{}: file {n} did not come",
            page.test
        );
    }
    let received = kept(page);
    let f = received.view().files.swap_remove(n - 1);
    assert_eq!(f.stage, Arriving::Here, "{}: file {n}", page.test);
    let bytes = received.file(&f.id).expect("its bytes").bytes.to_vec();
    (f.name.unwrap_or_default(), f.kind, bytes)
}

/// Files both ways over Bluetooth (module head).
#[cfg(feature = "tiku")]
fn over_bluetooth(build: &str) {
    let test = format!("virtual_pc::over_bluetooth::{build}");
    let Some(die) = ngfxe_tests::selected_die_or_skip(&test, build) else {
        return;
    };
    let keys = keys_of(&Linked::open(&test, &die, |o, _| own_dsp(build, o)));
    let mut page = Page::open(&test, &die, &keys, |o, _| own_dsp(build, o));
    let press = |page: &mut Page, keys: &str| {
        page.press(&keys.split_whitespace().map(String::from).collect::<Vec<_>>());
    };
    let file = |n: &str, b: Vec<u8>| ContentFile::new(n, b);
    page.pc().command(QueueCmd::Prefer {
        via: Some(Via::Bluetooth),
    });
    page.run_to(625_000_000);

    // Bluetooth is off: the picture waits for the person's step
    let _ = page.pc().add(vec![file("Ball.jpg", fixture::jpeg())]);
    let s = page.stage_of(0, Duration::from_secs(5), |s| matches!(s, Stage::WaitingLink { .. }));
    let Stage::WaitingLink { words, step: true } = &s else {
        panic!("{test}: {s:?}");
    };
    assert!(words.contains("Bluetooth"), "{test}: {words}");
    say(&format!("{test}: Bluetooth off: {words}"));

    // it waits for as long as the person takes, and nothing of it goes another way
    page.rest(Duration::from_secs(70));
    let s = page.stage_of(0, Duration::from_secs(1), |_| true);
    assert!(matches!(s, Stage::WaitingLink { step: true, .. }), "{test}: {s:?}");

    // Menu, Settings, Connectivity, Bluetooth, Bluetooth, On, the phone's name OK
    press(
        &mut page,
        "select down down down select down down down down down select select select up select select",
    );
    let s = answered(&mut page, 0, "select");
    assert!(matches!(s, Stage::Sent { .. }), "{test}: {s:?}");
    // the phone has it off for a moment once the connection has ended: at the pace a person sees, the page goes on having it
    // on
    let on = |page: &Page| page.h.pc.as_ref().expect("the module").view().on == [Via::Bluetooth];
    page.p.command(PhoneCmd::FullSpeed(false), &mut page.h);
    let (end, mut moments) = (page.now() + Duration::from_secs(12), 0);
    while page.now() < end {
        page.step();
        moments += u32::from(!page.p.session().link_live(LinkId::BT));
        assert!(on(&page), "{test}: the page has Bluetooth off, {moments} slices off");
    }
    assert!(moments > 0, "{test}: it was never off");
    page.p.command(PhoneCmd::FullSpeed(true), &mut page.h);
    // out of the menu, where the phone says that a file came: Show, Save, and once it lists the Gallery's folders
    // Images, and the name OK
    press(&mut page, "end select select");
    page.rest(Duration::from_secs(3));
    press(&mut page, "select select");
    page.rest(Duration::from_secs(3));
    press(&mut page, "end end");

    // the next one refused: Reject
    let s = over_the_air(&mut page, 1, file("Now.gif", fixture::gif()), "rsk");
    let declined = matches!(
        s,
        Stage::Refused {
            why: RefusedWhy::Declined,
            left: false,
            ..
        }
    );
    assert!(declined, "{test}: {s:?}");
    say(&format!("{test}: rejected: {}", s.words()));

    // a Java app has no way over Bluetooth: it goes by the cable
    let jar = fixture::jar("NgAir", 1, "Nokia-MIDlet-Category: Game\r\n");
    let _ = page.pc().add(vec![file("NgAir.jar", jar)]);
    let s = page.stage_of(2, Duration::from_secs(60), Stage::ended);
    assert!(matches!(s, Stage::Installed { .. }), "{test}: {s:?}");
    say(&format!("{test}: the Java app: {}", s.words()));

    // a business card: Show, Save; it is among the phone's contacts
    press(&mut page, "end end");
    let card = file("Bea.vcf", fixture::vcard("Bea", "Example", "+15550123"));
    let s = over_the_air(&mut page, 3, card, "select");
    assert!(matches!(s, Stage::Sent { .. }), "{test}: {s:?}");
    page.rest(Duration::from_secs(2));
    press(&mut page, "select select");
    page.rest(Duration::from_secs(3));
    press(&mut page, "end end");
    let (found, _) = lists(&mut page, &[PersonalList::Contacts]);
    let names: Vec<_> = found
        .iter()
        .flat_map(|(f, _)| f.found.contacts.iter().flatten())
        .collect();
    let bea = names.iter().find(|c| c.name.contains("Bea"));
    assert!(bea.is_some_and(|c| c.keeper == Keeper::Phone), "{test}: {names:?}");

    // back to the PC. Menu, Gallery, Images; on the saved picture Options, Send, Via Bluetooth
    let picture = "select down down down down select select lsk down select down down select";
    let (name, kind, bytes) = sent_to_the_pc(&mut page, 1, picture);
    assert_eq!((name.as_str(), kind), ("Ball.jpg", Kind::Jpeg), "{test}");
    assert!(
        bytes == fixture::jpeg(),
        "{test}: not the picture: {} bytes",
        bytes.len()
    );
    // Names, Search; on the number's Options the sixth from the end, Send bus. card, Via Bluetooth
    press(&mut page, "end end");
    let card = "rsk select select lsk up up up up up up select down down down select";
    let (name, kind, bytes) = sent_to_the_pc(&mut page, 2, card);
    let text = String::from_utf8_lossy(&bytes);
    assert_eq!(kind, Kind::VCard, "{test}: {name}: {text}");
    assert!(text.contains("Bea") && text.contains("+15550123"), "{test}: {text}");
    say(&format!("{test}: the saved picture and {name} back at the PC"));

    // more than the phone has room for
    press(&mut page, "end end");
    let began = page.now();
    let mut long = fixture::jpeg();
    long.resize(9_000_000, 0);
    let s = over_the_air(&mut page, 4, file("Long.jpg", long), "select");
    say(&format!("{test}: too long, {:.0?} later: {s:?}", page.now() - began));
    assert!(
        matches!(
            s,
            Stage::Refused {
                why: RefusedWhy::NoRoom,
                ..
            }
        ),
        "{test}: {s:?}"
    );

    // turned off in the same menu, and on again, with nothing queued: the page knows both
    press(&mut page, "end end");
    let menu = "select down down down select down down down down down select select select";
    press(&mut page, &format!("{menu} down select"));
    page.rest(Duration::from_secs(3));
    assert!(!on(&page), "{test}: Bluetooth is off");
    press(&mut page, &format!("end end {menu} up select"));
    page.rest(Duration::from_secs(3));
    assert!(on(&page), "{test}: Bluetooth is on again");
    say(&format!("{test}: PASS"));
}

/// What a person asks of the cable while the phone's USB cable is in, and after it (module head).
#[cfg(feature = "tiku")]
fn asked_over_usb(build: &str) {
    use PersonalList::{Calls, Contacts, Messages};
    let test = format!("virtual_pc::asked_over_usb::{build}");
    let Some(die) = ngfxe_tests::selected_die_or_skip(&test, build) else {
        return;
    };
    let scratch = TempDir::new(&format!("vpc-usb-{build}")).unwrap_or_else(|e| panic!("{test}: {e}"));
    let left = left(&test, build, &die, true);
    let start = left.laid(scratch.path());
    let mut page = Page::open(&test, &start, &left.keys, |o, i| {
        own_dsp(build, o);
        i.media.push((MediaSlot(String::from(SIM)), Ok(left.sim.clone())));
    });
    // the cable goes in, or out again
    let cable = |page: &mut Page, on: bool| {
        page.press(&[String::from(USB_KEY)]);
        assert_eq!(page.p.session().panel().usb, Some(on), "{test}");
    };
    // the links the PC opened since the last call
    let opened = |page: &mut Page| {
        let log = core::mem::take(&mut page.h.log);
        ["FBUS", "USB"].map(|l| {
            let l = format!("the {l} link opened for the virtual PC");
            log.iter().any(|x| x.contains(&l))
        })
    };
    let picture = |page: &mut Page, name: &str| {
        page.pc().command(QueueCmd::Clear);
        let _ = page.pc().add(vec![ContentFile::new(name, fixture::gif())]);
        let began = page.now();
        loop {
            page.step();
            let s = stages(page);
            assert!(page.now() - began < Duration::from_secs(60), "{test}: {s:?}");
            if s[0].1.ended() {
                assert!(matches!(s[0].1, Stage::Installed { .. }), "{test}: {s:?}");
                return page.now() - began;
            }
        }
    };
    cable(&mut page, true);
    let (found, said) = lists(&mut page, &[Messages, Contacts, Calls]);
    assert_eq!(of_card(&found), (3, 2), "{test}: the card's texts and contacts");
    assert!(found.iter().all(|(f, _)| f.no_sim.is_none() && f.lost == 0), "{test}");
    assert_eq!(opened(&mut page), [false, true], "{test}: all over USB");
    let first = found.iter().map(|(_, t)| *t).max().unwrap_or_default();
    page.run_to(625_000_000);
    let put = picture(&mut page, "Over USB.gif");
    let (found, _) = lists(&mut page, &[Contacts]);
    assert!(found[0].1 < Duration::from_secs(10), "{test}: {:?}", found[0].1);
    let again = after_a_snapshot(&mut page);
    assert!(!opened(&mut page)[0], "{test}: nothing over FBUS");

    // the plug goes in the middle of a list, which ends; what is asked then goes over the other cable
    let state = |page: &mut Page| {
        page.pc()
            .personal_changed()
            .map(|v| (v.rows[0].state, v.rows[0].why.clone()))
    };
    page.pc().read_personal(&[Messages]);
    let mut at = None;
    while !matches!(at, Some((PersonalState::Reading, _))) {
        page.step();
        at = state(&mut page).or(at);
        assert!(!matches!(at, Some((PersonalState::Ready, _))), "{test}: {at:?}");
    }
    cable(&mut page, false);
    let from = page.now();
    while !matches!(at, Some((PersonalState::Failed, _))) {
        page.step();
        at = state(&mut page).or(at);
        assert!(page.now() - from < Duration::from_secs(30), "{test}: {at:?}");
    }
    assert_eq!(at.and_then(|(_, w)| w).as_deref(), Some(words::SILENT), "{test}");
    let _ = opened(&mut page);
    let (found, _) = lists(&mut page, &[Messages, Contacts, Calls]);
    assert_eq!(of_card(&found), (3, 2), "{test}: the card's texts and contacts");
    let old = picture(&mut page, "Over FBUS.gif");
    assert_eq!(opened(&mut page), [true, false], "{test}: all over FBUS");

    // the plug goes in the middle of a music file: nothing of it stays, and it goes whole when it is sent again
    cable(&mut page, true);
    page.pc().command(QueueCmd::Clear);
    let music = include_bytes!("../media/tone660-info.mp3").repeat(12);
    let item = page.pc().add(vec![ContentFile::new("Broken.mp3", music)])[0];
    let _ = page.stage_of(
        0,
        Duration::from_secs(60),
        |s| matches!(s, Stage::Sending { done, total } if *done > total / 4),
    );
    cable(&mut page, false);
    let s = page.stage_of(0, Duration::from_secs(60), Stage::ended);
    say(&format!("{test}: the plug out in the middle of a file: {s:?}"));
    let taken_back = matches!(
        s,
        Stage::Refused {
            why: RefusedWhy::Stopped,
            left: false,
            ..
        }
    );
    assert!(taken_back, "{test}: {s:?}: {:?}", page.h.log);
    page.pc().command(QueueCmd::Retry { item });
    let s = page.stage_of(0, Duration::from_secs(120), Stage::ended);
    assert!(matches!(s, Stage::Installed { .. }), "{test}: sent again: {s:?}");
    say(&format!(
        "{test}: PASS (over USB the lists from the start in {first:.1?} ({said:?}) and a picture in {put:.1?}, \
         after a snapshot the contacts in {again:.1?}; over FBUS after it a picture in {old:.1?})"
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

macro_rules! asked {
    ($($t:ident => $asked:ident($build:literal);)*) => {
        $(
            #[doc = concat!("What a person asks of the cable on the ", $build, " die.")]
            #[test]
            #[ignore = "a firmware trial: the default tier's virtual PC step (cargo xtask validate --tier default)"]
            fn $t() {
                $asked($build);
            }
        )*
    };
}

asked! {
    what_is_asked_of_the_cable_on_nhl4jx_v0541 => asked("nhl4jx-v0541");
    what_is_asked_of_the_cable_on_nhm7_v0620 => asked_at_start("nhm7-v0620");
    what_is_asked_of_the_cable_on_npl5_v0317 => asked("npl5-v0317");
    what_is_asked_of_the_cable_on_rh18_v0811 => asked_of_its_own("rh18-v0811");
    what_is_asked_of_the_cable_on_rh19_v0631 => asked("rh19-v0631");
    what_is_asked_of_the_cable_on_rh20_0634 => asked("rh20-0634");
    what_is_asked_of_the_cable_on_rh37_v0622 => asked("rh37-v0622");
    what_is_asked_of_the_cable_on_rh64_v0702 => asked_of_its_own("rh64-v0702");
    what_is_asked_of_the_cable_on_rm30_v0352 => asked("rm30-v0352");
    what_is_asked_of_the_cable_on_rm30_v0522 => asked("rm30-v0522");
    what_is_asked_of_the_cable_on_rm37_0440 => asked("rm37-0440");
    what_is_asked_of_the_cable_on_rm4_v0811 => asked_of_its_own("rm4-v0811");
    what_is_sent_from_nhl4jx_v0541 => sent_from_it("nhl4jx-v0541");
    what_is_sent_from_nhm7_v0620 => sent_from_it("nhm7-v0620");
    what_is_sent_from_npl5_v0317 => sent_from_it("npl5-v0317");
    what_is_sent_from_rh20_0408 => sent_from_it("rh20-0408");
    what_is_sent_from_rh20_0634 => sent_from_it("rh20-0634");
    what_is_sent_from_rm30_v0352 => sent_from_it("rm30-v0352");
    what_is_sent_from_rm30_v0522 => sent_from_it("rm30-v0522");
    what_is_sent_from_rm37_0440 => sent_from_it("rm37-0440");
}

#[cfg(feature = "tiku")]
asked! {
    what_is_asked_of_the_cable_on_rh12_v0550 => asked("rh12-v0550");
    what_is_sent_from_rh12_v0550 => sent_from_it("rh12-v0550");
    files_over_bluetooth_on_rh12_v0550 => over_bluetooth("rh12-v0550");
    what_is_asked_over_usb_on_rh12_v0550 => asked_over_usb("rh12-v0550");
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
    the_virtual_pc_on_nhm7_v0620 => "nhm7-v0620";
    the_virtual_pc_on_rh20_0408 => "rh20-0408";
    the_virtual_pc_on_rh20_0634 => "rh20-0634";
    the_virtual_pc_on_rm37_0310 => "rm37-0310";
    the_virtual_pc_on_rm37_0410 => "rm37-0410";
    the_virtual_pc_on_rm37_0420 => "rm37-0420";
    the_virtual_pc_on_rm37_0440 => "rm37-0440";
}

#[cfg(feature = "tiku")]
trials! {
    the_virtual_pc_on_rh12_v0550 => "rh12-v0550";
}
