// SPDX-License-Identifier: MPL-2.0

//! The 6230 on a USB cable with ngfxe's own PC at its other end, on 05.50's die, made by the factory. Needs
//! `--features tiku` and `NGFXE_FIRMWARES`; a loud skip without the firmware.
//!
//! The phone stands at its idle screen, a cable is put into the Pop-Port, and the phone says so to the PC by itself:
//! nothing is pressed for it. Then, each held to what the phone answers:
//!
//! - *its Gallery over OBEX* (`ngfxe_pc::files`): its six folders; a music file is written, listed with its length, read
//!   back equal, left alone under its taken name, and deleted; files whose last message fills a USB packet, or nearly does,
//!   go there and back in one session;
//! - *Nokia's own function* (`Job::OnUsb`): the jobs of the FBUS cable, unchanged: the install flow puts the same music
//!   file into the Gallery and a Java app, made here, among the phone's apps;
//! - *the cable pulled out* in the middle of a file: the job ends with an error, and with the cable in again the next one
//!   is served.
//!
//! And in a trial of its own, on a network with GPRS, *the phone's modem* ([`over_usb`]): the PC opens its port on the
//! cable, sets the access point, dials `*99***1#` and agrees a PPP link; it fetches a picture of the operator's site
//! octet for octet and hangs up. `NGFXE_LINK_KEEP=DIR` keeps that run's lines there.
//!
//! The controller has met nothing its model does not answer. The session's log, played on a phone of its own, gives the
//! same records and the same machine; so it does with the A-DSP on a processor core of its own. No firmware byte is kept.

use std::path::Path;
use std::time::Duration;

use ngfxe_app_model::content::flow::{CANCELLED, Flow, PcPort};
use ngfxe_app_model::content::{ContentFile, Stage};
use ngfxe_assembly::any::AnyNode;
use ngfxe_content::fixture;
use ngfxe_emu_core::build::Spawner;
use ngfxe_emu_proto::api::Command;
use ngfxe_emu_proto::common::{LinkId, PlugAction, PlugAt};
use ngfxe_emu_session::{Session, SessionInputs};
use ngfxe_hostlink::frontend::guest_of;
use ngfxe_hostlink::virtual_pc::{Job, JobId, Outcome, Transport, Update};
use ngfxe_pc::files::{Entry, FileAnswer, FileStep, Service};
use ngfxe_pc_tcp::drive::drive;
use ngfxe_pc_tcp::engine::Io;
use ngfxe_pc_tcp::wire::Wire as _;
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_testkit::{Corpus, Root};
use ngfxe_tests::dialup::folder;
use ngfxe_tests::dialup::way::over_usb;
use ngfxe_tests::fail;
use ngfxe_tests::hostlink::air::Air;
use ngfxe_tests::session::{self, HostLinks, Linked, Logged, Pump};
use ngfxe_tests::tiku::{self, AT_REST};

/// A 4 s tone of 660 Hz as MP3.
const MP3: &[u8] = include_bytes!("../media/tone660-info.mp3");
/// The A-DSP on a processor core of its own, and there wherever it can be.
const APART: [&str; 2] = [ngfxe_node_tiku::levers::TWO_CORES, "two-cores.idle"];
/// A second of the phone's time in steps.
const SECOND: u64 = 26_000_000;
/// Where the phone has registered and attached to GPRS.
const ATTACHED: u64 = AT_REST + 10 * SECOND;
/// The longest a job is waited for.
const LONGEST: Duration = Duration::from_secs(120);
/// How long a job looks for the phone on its cable.
const LOOK: Duration = Duration::from_secs(30);
/// Lengths of messages around a full USB packet of 64 bytes: one that fills its last packet needs an empty one behind it.
const EDGES: [usize; 7] = [63, 64, 65, 127, 128, 129, 384];
/// A folder of the Gallery.
const MUSIC: &str = "Music files";

/// The phone's switches `more`, and a processor core for each part that asks for one.
fn configured(i: &mut SessionInputs, more: &[&str]) {
    i.speed.extend(more.iter().map(|s| ((*s).to_owned(), true)));
    i.core = Some(Spawner::new(|job| {
        std::thread::spawn(job);
    }));
}

/// The flow's way to the virtual PC, its FBUS jobs over USB.
struct Port<'a> {
    s: &'a mut Session,
    links: &'a mut HostLinks,
}

fn on_usb(job: Job) -> Job {
    Job::OnUsb {
        job: Box::new(job),
        timeout: LOOK,
    }
}

impl PcPort for Port<'_> {
    fn run(&mut self, job: Job) -> Result<JobId, String> {
        let (id, open) = self
            .links
            .job(on_usb(job), guest_of(self.s))
            .map_err(|j| format!("no link for {}", j.what()))?;
        if let Some(c) = open {
            self.s.command(c);
        }
        Ok(id)
    }

    fn stop(&mut self, _: Transport, id: JobId) {
        self.links.stop_job(Transport::Usb, id, CANCELLED);
    }
}

/// The install flow, pumped as a frontend pumps it.
struct Cable {
    flow: Flow,
}

impl Pump for Cable {
    fn after(&mut self, s: &mut Session, links: &mut HostLinks, ups: &[(LinkId, Update)]) {
        for (_, u) in ups.iter().filter(|(l, _)| *l == LinkId::USB) {
            self.flow.update(Transport::Fbus, u);
        }
        let now = guest_of(s);
        self.flow.pump(&mut Port { s, links }, now);
        for l in self.flow.take_lines() {
            say(&format!("tiku_usb: {l}"));
        }
    }

    fn busy(&self, links: &HostLinks) -> bool {
        links.pc_busy() || self.flow.busy()
    }
}

/// The phone and the PC.
struct Walk {
    l: Linked<Cable>,
}

impl Walk {
    /// The phone at its idle screen.
    fn start(die: &Path) -> Walk {
        let mut l = Linked::open_with(
            "tiku_usb",
            die,
            |_, i| configured(i, &[]),
            |s| Cable {
                flow: Flow::new(
                    s.image_identity()
                        .and_then(|id| ngfxe_catalogue::content_caps(&id.product, &id.version)),
                ),
            },
        );
        l.run_to(AT_REST + 15 * SECOND);
        Walk { l }
    }

    fn on(&mut self, steps: u64) {
        let to = self.l.s.steps() + steps;
        self.l.run_to(to);
    }

    fn cable(&mut self, action: PlugAction) {
        self.l.command(Command::Plug {
            what: PlugAt::new("pop-port", "usb-cable"),
            action,
        });
    }

    /// The display as a picture file, where a person looks at the trial's run (`TIKU_USB_SHOTS`: a folder).
    fn shot(&self, name: &str) {
        let Some(to) = std::env::var_os("TIKU_USB_SHOTS") else {
            return;
        };
        if let Some(f) = self.l.s.frames().first() {
            let h = usize::from(f.height);
            let mut b = format!("P6 {} {h} 255\n", f.rgb.len() / 3 / h).into_bytes();
            b.extend_from_slice(f.rgb);
            let _ = std::fs::write(Path::new(&to).join(format!("{name}.ppm")), b);
        }
    }

    /// `step` as a job of its own; the phone's answer.
    fn step(&mut self, step: FileStep) -> Result<FileAnswer, Failed> {
        match self.l.job(files_job(vec![step]), LONGEST).1 {
            Ok(Outcome::Files(mut a)) if a.len() == 1 => Ok(a.remove(0)),
            other => Err(fail(format!("the job ended with {other:?}"))),
        }
    }

    fn write(&mut self, path: &str, data: &[u8]) -> Result<FileAnswer, Failed> {
        self.step(FileStep::Write {
            path: path.to_owned(),
            data: data.to_vec(),
            make: false,
            replace: false,
            modified: None,
        })
    }

    /// What the phone lists in `folder`.
    fn list(&mut self, folder: &str) -> Result<Vec<Entry>, Failed> {
        match self.step(FileStep::List {
            path: folder.to_owned(),
        })? {
            FileAnswer::Entries(all) => Ok(all),
            other => Err(fail(format!("'{folder}' is not listed: {other:?}"))),
        }
    }

    /// `file` through the install flow; how it ended.
    fn install(&mut self, name: &str, data: Vec<u8>) -> Result<Option<Stage>, Failed> {
        let ids = self.l.pump.flow.add(vec![ContentFile::new(name, data)]);
        let end = guest_of(&self.l.s) + LONGEST;
        while self.l.pump.flow.busy() {
            if guest_of(&self.l.s) >= end {
                return Err(fail(format!("{name} is not in the phone after {LONGEST:?}")));
            }
            let n = self.l.link_step;
            self.l.slice(n);
        }
        let all = self.l.pump.flow.view().items;
        Ok(all.into_iter().find(|i| i.id == ids[0]).map(|i| i.stage))
    }
}

fn files_job(steps: Vec<FileStep>) -> Job {
    Job::Files {
        on: Transport::Usb,
        service: Service::PcSuite,
        steps,
        obex_max: 0x2000,
        timeout: LOOK,
    }
}

fn installed(words: &str) -> Option<Stage> {
    Some(Stage::Installed {
        words: String::from(words),
    })
}

fn gallery(c: &mut Checks, w: &mut Walk) -> Result<(), Failed> {
    let folders: Vec<String> = w.list("")?.into_iter().filter(|e| e.folder).map(|e| e.name).collect();
    c.eq(
        "the Gallery's folders",
        folders,
        ["Images", "Video clips", MUSIC, "Graphics", "Tones", "Recordings"]
            .map(String::from)
            .to_vec(),
    )?;
    let path = format!("{MUSIC}/ngfxe.mp3");
    c.eq("a file written", w.write(&path, MP3)?, FileAnswer::Done)?;
    let size = w
        .list(MUSIC)?
        .into_iter()
        .find(|e| e.name == "ngfxe.mp3")
        .and_then(|e| e.size);
    c.eq("its length in the phone's list", size, Some(MP3.len() as u64))?;
    let read = FileStep::Read {
        path: path.clone(),
        limit: 1 << 20,
    };
    c.ok(
        "its bytes read back equal",
        matches!(w.step(read)?, FileAnswer::Bytes(b) if b == MP3),
    )?;
    c.eq(
        "another under the taken name",
        w.write(&path, b"another")?,
        FileAnswer::Exists,
    )?;
    c.eq("the file deleted", w.step(FileStep::Delete { path })?, FileAnswer::Done)?;
    c.ok(
        "it is gone from the list",
        !w.list(MUSIC)?.iter().any(|e| e.name == "ngfxe.mp3"),
    )
}

/// Files whose last message has the lengths of [`EDGES`], each written, read back and deleted. A PUT's last message and
/// the phone's answer to a GET have six bytes before the file's.
fn edges(c: &mut Checks, w: &mut Walk) -> Result<(), Failed> {
    let files = EDGES.map(|n| (format!("{MUSIC}/edge{n}.mp3"), &MP3[..n - 6]));
    let steps = files.iter().flat_map(|(path, data)| {
        [
            FileStep::Write {
                path: path.clone(),
                data: data.to_vec(),
                make: false,
                replace: true,
                modified: None,
            },
            FileStep::Read {
                path: path.clone(),
                limit: 1 << 20,
            },
            FileStep::Delete { path: path.clone() },
        ]
    });
    let job = files_job(steps.collect());
    let done = match w.l.job(job, 2 * LONGEST).1 {
        Ok(Outcome::Files(a)) => a,
        other => {
            return Err(fail(format!(
                "files at the edge of a packet: the job ended with {other:?}"
            )));
        }
    };
    let whole = files
        .iter()
        .flat_map(|(_, data)| [FileAnswer::Done, FileAnswer::Bytes(data.to_vec()), FileAnswer::Done]);
    c.ok(
        "files whose last message fills a packet, or nearly does, go there and back",
        done.into_iter().eq(whole),
    )
}

fn services(c: &mut Checks, w: &mut Walk) -> Result<(), Failed> {
    let (_, r) = w.l.job(on_usb(Job::Present), LONGEST);
    c.ok(
        "the phone answers by its own function",
        matches!(r, Ok(Outcome::Present)),
    )?;
    let mp3 = w.install("tone660-info.mp3", MP3.to_vec())?;
    c.eq(
        "a music file",
        mp3,
        installed("tone660-info.mp3: in Gallery › Music files"),
    )?;
    w.on(2 * SECOND);
    w.shot("music");
    let jar = w.install("NgUsb.jar", fixture::jar("NgUsb", 0x0000_FFFF, ""))?;
    say(&format!("tiku_usb: the Java app: {jar:?}"));
    w.shot("app-0");
    w.on(2 * SECOND);
    w.shot("app-1");
    w.on(8 * SECOND);
    w.shot("app-2");
    c.ok("a Java app", matches!(jar, Some(Stage::Installed { .. })))
}

fn pulled_out(c: &mut Checks, w: &mut Walk) -> Result<(), Failed> {
    let write = |name: &str| FileStep::Write {
        path: format!("{MUSIC}/{name}"),
        data: MP3.repeat(12),
        make: false,
        replace: true,
        modified: None,
    };
    // the first over OBEX, the second in the middle of a script, which is over sooner
    for (what, job, after) in [
        (
            "a file whose cable was pulled out",
            files_job(vec![write("half.mp3")]),
            SECOND / 2,
        ),
        (
            "a message whose cable was pulled out",
            on_usb(Job::ReadPersonal {
                list: ngfxe_pc::fbus::personal::List::Contacts,
                wait: true,
            }),
            SECOND / 25,
        ),
    ] {
        let n = w.l.ups.len();
        let now = guest_of(&w.l.s);
        let Ok((id, None)) = w.l.links.job(job, now) else {
            return Err(fail("the job is not taken on the open link"));
        };
        w.on(after);
        w.cable(PlugAction::Out);
        w.on(3 * SECOND);
        let ended = w.l.ups[n..].iter().find_map(|(_, u)| match u {
            Update::Finished { id: i, result } if *i == id => {
                Some(result.as_ref().map(|_| ()).map_err(ToString::to_string))
            }
            _ => None,
        });
        say(&format!("tiku_usb: {what}: {ended:?}"));
        c.ok(what, matches!(ended, Some(Err(_))))?;
        w.cable(PlugAction::In);
        w.on(3 * SECOND);
        c.ok(
            "the phone serves its files on the cable put in again",
            w.list("")?.iter().any(|e| e.name == MUSIC),
        )?;
    }
    Ok(())
}

/// What the FBUS cable's PC hears while the USB cable is in.
fn beside_fbus(w: &mut Walk) {
    let (_, r) = w.l.job(Job::Present, LONGEST);
    say(&format!("tiku_usb: the FBUS cable's PC with the USB cable in: {r:?}"));
}

/// The whole walk: its log's file and its end.
fn whole(c: &mut Checks, die: &Path) -> Result<(Vec<u8>, Logged), Failed> {
    let mut w = Walk::start(die);
    let t0 = std::time::Instant::now();
    w.shot("idle");
    w.cable(PlugAction::In);
    w.on(2 * SECOND);
    w.shot("cable");
    gallery(c, &mut w)?;
    edges(c, &mut w)?;
    services(c, &mut w)?;
    pulled_out(c, &mut w)?;
    beside_fbus(&mut w);
    w.l.command(Command::SaveSnapshot);
    let (end_at, end) = w.l.saves.last().cloned().ok_or_else(|| fail("no snapshot"))?;
    let Some(AnyNode::Tiku(n)) = w.l.s.assembled().machine.nodes().first() else {
        return Err(fail("no TIKU node"));
    };
    let (chip, port) = n.usb().ok_or_else(|| fail("no USB controller"))?;
    say(&format!(
        "tiku_usb: {} transactions, by {:.0} s of the phone's time, {:.0} s of the wall",
        port.n_transactions,
        w.l.s.steps() as f64 / SECOND as f64,
        t0.elapsed().as_secs_f64()
    ));
    c.eq(
        "uses of the controller that its model does not answer, and the PC's frames that made no sense",
        (chip.n_unmodelled, port.n_refused),
        (0, 0),
    )?;
    let log = w.l.log.clone();
    Ok((
        log,
        Logged {
            records: w.l.records.clone(),
            end_at,
            end,
        },
    ))
}

/// The session `one`'s log played on a phone of its own with the switches `more`, no PC beside it: held to the records and
/// the machine of `one`. How often the A-DSP was on a core of its own there.
fn replayed(c: &mut Checks, die: &Path, (log, one): (&[u8], &Logged), more: &[&str]) -> Result<u64, Failed> {
    let d = session::replay_exactly("tiku_usb's replay", die, log, |_, i| configured(i, more))?;
    let outs = match d.s.assembled().machine.nodes().first() {
        Some(AnyNode::Tiku(n)) => n.two_cores_stats().outs,
        _ => return Err(fail("no TIKU node")),
    };
    c.ok("the replay's records are the session's", d.records == one.records)?;
    let (end_at, end) = d.saves.last().ok_or_else(|| fail("no snapshot"))?;
    c.eq("the replay's last step", *end_at, one.end_at)?;
    session::same_machine(&one.end, end).map_err(|why| fail(format!("the replay's machine is another: {why}")))?;
    Ok(outs)
}

fn walk(_: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let Some(die) = tiku::die_or_skip("tiku_usb") else {
        return Ok(());
    };
    let (log, one) = whole(c, &die)?;
    let outs = replayed(c, &die, (log.as_slice(), &one), &[])?;
    c.eq("times the A-DSP was on its own core unasked", outs, 0)?;
    let outs = replayed(c, &die, (log.as_slice(), &one), &APART)?;
    say(&format!("tiku_usb: the A-DSP {outs} time(s) on its own core"));
    c.ok("the A-DSP was on its own core", outs > 0)
}

fn modem(_: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let Some(die) = tiku::die_or_skip("tiku_usb") else {
        return Ok(());
    };
    let args = [
        String::from("--flash"),
        die.display().to_string(),
        String::from("--net"),
        String::from("gprs=1,internet=operator,settings=off,cs=4"),
        String::from("--link-log"),
    ];
    let mut cable = Air::open(tiku::BUILD, &args, ATTACHED + 480 * SECOND)?;
    cable.cable_in(ATTACHED);
    let mut wire = &mut cable;
    let io = Io::new(wire.now());
    let mut rx = vec![0; 4096];
    let r = drive(&mut wire, &io, &mut rx, over_usb(io.clone()));
    folder(tiku::BUILD)
        .and_then(|d| d.write("usb.txt", cable.text().as_bytes()))
        .map_err(fail)?;
    let call = r
        .map_err(|e| fail(format!("the phone's cable: {e}")))?
        .map_err(|e| fail(format!("the PC: {e}")))?;
    let (line, good) = match call.judge() {
        Ok(l) => (l, true),
        Err(l) => (l, false),
    };
    say(&format!("tiku_usb: {line}"));
    c.ok(&line, good)
}

fn main() {
    trial::run(vec![
        trial::root_trial(
            "tiku: the 6230 on a USB cable gives and takes files, and does the FBUS cable's work there",
            Root::Firmwares,
            &[tiku::ZIP],
            walk,
        ),
        trial::root_trial(
            "tiku: a PC dials up through the 6230's USB cable",
            Root::Firmwares,
            &[tiku::ZIP],
            modem,
        ),
    ]);
}
