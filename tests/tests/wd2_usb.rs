// SPDX-License-Identifier: MPL-2.0

//! The 7610 on a USB cable with ngfxe's own PC at its other end. Needs `--features wd2` and the phone's die in the die
//! cache (`NGFXE_CACHE`; `ngfxe factory build rh51-v4.0421.4` makes it): a loud skip without it.
//!
//! The die its build pins starts for the first time, answers S60's two questions and stands at its idle screen. A cable
//! is put into the Pop-Port, and the phone says so to the PC by itself: nothing is pressed for it. Then over the phone's
//! own PC Suite service (`ngfxe_pc::files`), each held to what the phone answers:
//!
//! - *files*: one of 40,000 bytes is written with its date, listed with its length and the date, read back equal, left
//!   alone under its taken name, and deleted; so are small ones whose last message fills its last packet on the bus;
//! - *what it refuses*: opening a file that is no application, and one that is not there;
//! - *a Java app and a Symbian one*, both made here: written, then opened as PC Suite's installer does it. The phone's
//!   Installer comes up by itself; while it asks, the phone refuses a second one. A "No" leaves the file where it is.
//!   Its questions answered, the phone deletes the file when the installation is complete, and what the Symbian one
//!   brought is read back;
//! - *the cable pulled out* in the middle of a file: the job ends with an error, and with the cable in again the next one
//!   is served.
//!
//! The controller has met nothing its model does not answer. The session's log is then played on two phones with no PC,
//! one of them with the DSP on a processor core of its own: each ends in the same machine by the same records. No
//! firmware byte is kept.

use std::path::Path;
use std::time::Duration;

use ngfxe_assembly::any::AnyNode;
use ngfxe_content::fixture;
use ngfxe_digest::sha256_hex;
use ngfxe_emu_core::build::Spawner;
use ngfxe_emu_factory::procedure::dct4_wd2;
use ngfxe_emu_proto::api::Command;
use ngfxe_emu_proto::common::{PlugAction, PlugAt};
use ngfxe_emu_proto::options::SessionOptions;
use ngfxe_emu_session::SessionInputs;
use ngfxe_hostlink::frontend::guest_of;
use ngfxe_hostlink::virtual_pc::{Job, Outcome};
use ngfxe_pc::Transport;
use ngfxe_pc::files::{Entry, FileAnswer, FileStep, Service};
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::fail;
use ngfxe_tests::session::{self, Linked, Logged};
use ngfxe_tests::soak::{SECOND, secs};
use ngfxe_tests::wd2::{ASKED_SHA256, BUILD};

/// The DSP on a processor core of its own, and there wherever it can be.
const APART: [&str; 2] = [ngfxe_node_wd2::levers::TWO_CORES, "two-cores.idle"];
/// The steps between two looks at the display.
const LOOK: u64 = SECOND / 20;
/// The longest the phone is waited for.
const LONGEST: u64 = 60 * SECOND;
/// The rows of the display between S60's status pane and its soft keys.
const PANE: core::ops::Range<usize> = 60..188;
/// Where the applications are handed over: the phone deletes one here once it is installed.
const INSTALLS: &str = "C:\\Nokia";
/// A folder for any file.
const OTHERS: &str = "C:\\Nokia\\Others";
/// The date of a file, as the phone writes one.
const DATE: &str = "20040921T103000Z";
/// OBEX's answers: not found, a conflict, a type not supported.
const NOT_FOUND: u32 = 0xC4;
const CONFLICT: u32 = 0xC9;
const NOT_SUPPORTED: u32 = 0xCF;

/// How the phone is opened: its key held as it starts, its SIM card in, the apps' switches on and those of `more`, and a
/// processor core for each part that asks for one.
fn configured(o: &mut SessionOptions, i: &mut SessionInputs, more: &[&str]) {
    o.machine.power_hold = Some(dct4_wd2::POWER_PRESS);
    o.sim.spec = String::from(dct4_wd2::SIM);
    for s in ngfxe_node_wd2::levers::ALL.iter().chain(more) {
        i.speed.push(((*s).to_owned(), true));
    }
    i.core = Some(Spawner::new(|job| {
        std::thread::spawn(job);
    }));
}

/// The phone and the PC.
struct Walk {
    l: Linked,
}

impl Walk {
    /// The phone started for the first time, at its idle screen.
    fn start(die: &Path) -> Result<Walk, Failed> {
        let l = Linked::open("wd2_usb", die, |o, i| configured(o, i, &[]));
        let mut w = Walk { l };
        for asked in ASKED_SHA256[0] {
            w.until("the first start's question", |w| w.rows(0..208) == asked)?;
            w.on(SECOND / 2);
            w.l.press("lsk");
        }
        w.on(12 * SECOND);
        Ok(w)
    }

    fn on(&mut self, steps: u64) {
        let to = self.l.s.steps() + steps;
        self.l.run_to(to);
    }

    /// The SHA-256 of the display's `rows`.
    fn rows(&self, rows: core::ops::Range<usize>) -> String {
        self.l.s.frames().first().map_or_else(String::new, |f| {
            let row = f.rgb.len() / usize::from(f.height);
            sha256_hex(&f.rgb[rows.start * row..rows.end * row]).to_string()
        })
    }

    /// Runs until `is`, a look every 50 ms, [`LONGEST`] at most.
    fn until(&mut self, what: &str, mut is: impl FnMut(&mut Walk) -> bool) -> Result<(), Failed> {
        let by = self.l.s.steps() + LONGEST;
        while !is(self) {
            if self.l.s.steps() >= by {
                return Err(fail(format!(
                    "{what} is not there after {}: the display's middle is {}",
                    secs(LONGEST),
                    self.rows(PANE)
                )));
            }
            self.on(LOOK);
        }
        Ok(())
    }

    fn cable(&mut self, action: PlugAction) {
        self.l.command(Command::Plug {
            what: PlugAt::new("pop-port", "usb-cable"),
            action,
        });
    }

    /// `step` as a job of its own; the phone's answer.
    fn step(&mut self, step: FileStep) -> Result<FileAnswer, Failed> {
        let (_, r) = self.l.job(job(step), Duration::from_secs(300));
        match r {
            Ok(Outcome::Files(mut a)) if a.len() == 1 => Ok(a.remove(0)),
            other => Err(fail(format!("the job ended with {other:?}"))),
        }
    }

    fn write(&mut self, path: &str, data: &[u8]) -> Result<FileAnswer, Failed> {
        self.step(FileStep::Write {
            path: path.to_owned(),
            data: data.to_vec(),
            make: true,
            replace: false,
            modified: Some(DATE.to_owned()),
        })
    }

    fn open(&mut self, path: &str) -> Result<FileAnswer, Failed> {
        self.step(FileStep::Open { path: path.to_owned() })
    }

    fn read(&mut self, path: &str) -> Result<FileAnswer, Failed> {
        self.step(FileStep::Read {
            path: path.to_owned(),
            limit: 1 << 20,
        })
    }

    /// The file `name` in `folder`, as the phone lists it.
    fn listed(&mut self, folder: &str, name: &str) -> Result<Option<Entry>, Failed> {
        match self.step(FileStep::List {
            path: folder.to_owned(),
        })? {
            FileAnswer::Entries(all) => Ok(all.into_iter().find(|e| e.name == name)),
            other => Err(fail(format!("{folder} is not listed: {other:?}"))),
        }
    }

    /// `name` handed over, the phone's Installer asking and every question answered with the left selection key, until
    /// the phone has deleted the file; how many it asked.
    fn installed(&mut self, c: &mut Checks, name: &str, idle: &str) -> Result<(), Failed> {
        let path = format!("{INSTALLS}\\{name}");
        c.eq(&format!("{name} handed over"), self.open(&path)?, FileAnswer::Done)?;
        self.until(&format!("the Installer with {name}"), |w| w.rows(PANE) != idle)?;
        let by = self.l.s.steps() + 2 * LONGEST;
        let mut asked = 0;
        loop {
            // a question stands; a bar moves
            let seen = self.rows(PANE);
            self.on(SECOND);
            if self.listed(INSTALLS, name)?.is_none() {
                break;
            }
            let now = self.rows(PANE);
            if now == seen && now != idle {
                self.l.press("lsk");
                asked += 1;
            }
            if self.l.s.steps() >= by {
                return Err(fail(format!("{name} is not installed after {asked} answers")));
            }
        }
        self.until("the idle screen after the installation", |w| w.rows(PANE) == idle)?;
        say(&format!("wd2_usb: {name} installed after {asked} answers"));
        c.ok(
            &format!("the phone asked before it installed {name}: {asked} questions"),
            asked >= 2,
        )
    }
}

fn job(step: FileStep) -> Job {
    Job::Files {
        on: Transport::Usb,
        service: Service::PcSuite,
        steps: vec![step],
        obex_max: 0x2000,
        timeout: Duration::from_secs(30),
    }
}

fn refused(a: &FileAnswer) -> Option<u32> {
    match a {
        FileAnswer::Refused { code, .. } => Some(*code),
        _ => None,
    }
}

/// `n` bytes with no run in them.
fn noise(n: usize) -> Vec<u8> {
    let mut x = 0x1234_5678_u32;
    core::iter::repeat_with(|| {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        x as u8
    })
    .take(n)
    .collect()
}

fn files(c: &mut Checks, w: &mut Walk) -> Result<(), Failed> {
    let (path, data) = (format!("{OTHERS}\\ngfxe.bin"), noise(40_000));
    c.eq("a file written", w.write(&path, &data)?, FileAnswer::Done)?;
    c.eq(
        "its length and its date in the phone's list",
        w.listed(OTHERS, "ngfxe.bin")?.map(|e| (e.size, e.modified)),
        Some((Some(40_000), Some(DATE.to_owned()))),
    )?;
    c.ok(
        "its bytes read back equal",
        matches!(w.read(&path)?, FileAnswer::Bytes(b) if b == data),
    )?;
    c.eq(
        "another file under the taken name",
        w.write(&path, b"another")?,
        FileAnswer::Exists,
    )?;
    let a = w.open(&path)?;
    c.eq("a file that is no application opened", refused(&a), Some(NOT_SUPPORTED))?;
    c.eq(
        "the file deleted",
        w.step(FileStep::Delete { path: path.clone() })?,
        FileAnswer::Done,
    )?;
    c.ok("it is gone from the list", w.listed(OTHERS, "ngfxe.bin")?.is_none())?;
    // with the six bytes before a file's in a PUT's last message: one, two and six packets of 64
    for n in [58, 122, 378] {
        let data = noise(n);
        c.eq(
            &format!("a file of {n} bytes written"),
            w.write(&path, &data)?,
            FileAnswer::Done,
        )?;
        c.ok(
            "read back equal",
            matches!(w.read(&path)?, FileAnswer::Bytes(b) if b == data),
        )?;
        let a = w.step(FileStep::Delete { path: path.clone() })?;
        c.eq("deleted", a, FileAnswer::Done)?;
    }
    let a = w.open(&format!("{INSTALLS}\\nothing.sis"))?;
    c.eq("a file that is not there opened", refused(&a), Some(NOT_FOUND))
}

fn applications(c: &mut Checks, w: &mut Walk) -> Result<(), Failed> {
    let idle = w.rows(PANE);
    let jar = format!("{INSTALLS}\\NgUsb.jar");
    c.eq(
        "the Java app written",
        w.write(&jar, &fixture::packed_jar("NgUsb", 0x0000_FFFF, ""))?,
        FileAnswer::Done,
    )?;
    // a "No"
    c.eq("the Java app handed over", w.open(&jar)?, FileAnswer::Done)?;
    w.until("the Installer", |w| w.rows(PANE) != idle)?;
    w.on(2 * SECOND);
    let a = w.open(&jar)?;
    c.eq("another one while the Installer asks", refused(&a), Some(CONFLICT))?;
    w.l.press("rsk");
    w.until("the idle screen after a No", |w| w.rows(PANE) == idle)?;
    c.ok(
        "the Java app's file is still there after a No",
        w.listed(INSTALLS, "NgUsb.jar")?.is_some(),
    )?;
    // a "Yes" to each question
    w.installed(c, "NgUsb.jar", &idle)?;
    let text = b"Installed over a USB cable.\r\n";
    let sis = fixture::sis_with("NgUsb", &format!("{OTHERS}\\ngfxe.txt"), text);
    c.eq(
        "the Symbian one written",
        w.write(&format!("{INSTALLS}\\NgUsb.sis"), &sis)?,
        FileAnswer::Done,
    )?;
    w.installed(c, "NgUsb.sis", &idle)?;
    c.ok(
        "the file the Symbian one brought, read back",
        matches!(w.read(&format!("{OTHERS}\\ngfxe.txt"))?, FileAnswer::Bytes(b) if b == text),
    )
}

fn pulled_out(c: &mut Checks, w: &mut Walk) -> Result<(), Failed> {
    let n = w.l.ups.len();
    let now = guest_of(&w.l.s);
    let big = FileStep::Write {
        path: format!("{OTHERS}\\half.bin"),
        data: noise(300_000),
        make: true,
        replace: true,
        modified: None,
    };
    let Ok((id, None)) = w.l.links.job(job(big), now) else {
        return Err(fail("the job is not taken on the open link"));
    };
    w.on(SECOND / 2);
    w.cable(PlugAction::Out);
    let over = |w: &Walk| {
        w.l.ups[n..].iter().find_map(|(_, u)| match u {
            ngfxe_pc::Update::Finished { id: i, result } if *i == id => Some(result.is_ok()),
            _ => None,
        })
    };
    w.until("the job's end without its cable", |w| over(w).is_some())?;
    c.eq("a file whose cable was pulled out arrived", over(w), Some(false))?;
    w.on(2 * SECOND);
    w.cable(PlugAction::In);
    w.on(3 * SECOND);
    c.ok(
        "the phone serves its files on the cable put in again",
        w.listed("C:\\", "Nokia")?.is_some(),
    )?;
    c.ok("it kept nothing of that file", w.listed(OTHERS, "half.bin")?.is_none())
}

/// The whole walk: its log's file and its end.
fn whole(c: &mut Checks, die: &Path) -> Result<(Vec<u8>, Logged), Failed> {
    let mut w = Walk::start(die)?;
    let t0 = std::time::Instant::now();
    w.cable(PlugAction::In);
    c.eq(
        "the phone's drives with no card in its slot",
        match w.step(FileStep::Drives)? {
            FileAnswer::Drives(d) => d.into_iter().map(|d| d.path).collect(),
            other => vec![format!("{other:?}")],
        },
        vec![String::from("C:")],
    )?;
    files(c, &mut w)?;
    applications(c, &mut w)?;
    pulled_out(c, &mut w)?;
    w.l.command(Command::SaveSnapshot);
    let (end_at, end) = w.l.saves.last().cloned().ok_or_else(|| fail("no snapshot"))?;
    let Some(AnyNode::Wd2(n)) = w.l.s.assembled().machine.nodes().first() else {
        return Err(fail("no WD2 node"));
    };
    let (chip, port) = n.usb().ok_or_else(|| fail("no USB controller"))?;
    say(&format!(
        "wd2_usb: {} transactions, by {} of the phone's time, {:.0} s of the wall",
        port.n_transactions,
        secs(w.l.s.steps()),
        t0.elapsed().as_secs_f64()
    ));
    c.eq(
        "commands the controller's model does not answer, and the PC's frames that made no sense",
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
/// the machine of `one`. How often the DSP was on a core of its own there, and had an access come out otherwise late.
fn replayed(c: &mut Checks, die: &Path, (log, one): (&[u8], &Logged), more: &[&str]) -> Result<[u64; 2], Failed> {
    let d = session::replay_exactly("wd2_usb's replay", die, log, |o, i| configured(o, i, more))?;
    let two = match d.s.assembled().machine.nodes().first() {
        Some(AnyNode::Wd2(n)) => n.two_cores_stats(),
        _ => return Err(fail("no WD2 node")),
    };
    c.ok("the replay's records are the session's", d.records == one.records)?;
    let (end_at, end) = d.saves.last().ok_or_else(|| fail("no snapshot"))?;
    c.eq("the replay's last step", *end_at, one.end_at)?;
    session::same_machine(&one.end, end).map_err(|why| fail(format!("the replay's machine is another: {why}")))?;
    Ok([two.outs, two.late])
}

fn walk(c: &mut Checks) -> Result<(), Failed> {
    let die = ngfxe_testkit::corpus::die_or_why(BUILD).map_err(|e| fail(format!("{e:?}")))?;
    let (log, one) = whole(c, &die)?;
    let [outs, _] = replayed(c, &die, (log.as_slice(), &one), &[])?;
    c.eq("times the DSP was on its own core unasked", outs, 0)?;
    let [outs, late] = replayed(c, &die, (log.as_slice(), &one), &APART)?;
    say(&format!("wd2_usb: the DSP {outs} time(s) on its own core"));
    c.eq(
        "the DSP was on its own core, and none of its accesses came out otherwise late",
        (outs > 0, late),
        (true, 0),
    )
}

fn main() {
    trial::run(vec![trial::on_die(
        "wd2: the 7610 on a USB cable gives and takes files, and installs what the PC hands it",
        BUILD,
        false,
        walk,
    )]);
}
