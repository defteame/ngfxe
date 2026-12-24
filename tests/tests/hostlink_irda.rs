// SPDX-License-Identifier: MPL-2.0

//! The infrared port as a PC uses it, on every target build: the phone's IrDA transceiver on a TCP port (`--ir-tcp`),
//! the Rust peer (`ngfxe_pc_tcp::irda`) as the PC, a scripted user (`--scenario`) on the phone:
//!
//! - send (RH-20, NPL-5, RM-30): Gallery › a picture › Options › Send › Via infrared; the object arrives whole (its
//!   OBEX Length) under the picture's name. RM-37's Send makes a multimedia message instead, so it is not run. The
//!   phone runs in this process and the same peer answers it by the phone's own time ([`Air`]): a sending phone gives
//!   an answer less time than a busy PC may take.
//! - receive: Infrared on, the peer pushes a vCard, the phone accepts it (OBEX success) and announces it, and the
//!   scenario opens it. On the 8310 this is the one flow: it keeps a card in its phone book and has no place for
//!   pictures.
//! - picture: the same with a 147-byte GIF. RM-37 takes pictures only through its PC Suite file-transfer service,
//!   whose root the file manager refuses (OBEX Bad Request), so the push names a Gallery folder as PC Suite does
//!   (`predefgallery/predefgraphics/NAME`); RH-20, NPL-5 and RM-30 take a bare name into Received files.
//!
//! Each flow is an ignored trial (the `long` tier); the phone of the other two is `ngfxe run` (`src/hostlink.rs`).
//! `NGFXE_LINK_EXE` drives another `ngfxe` binary, every flow over its port; `NGFXE_LINK_BUILDS` narrows the builds;
//! `NGFXE_LINK_KEEP` keeps each flow's files (the emulator's log, the scenario and its shots, the peer's log, what
//! arrived).

#![allow(clippy::print_stdout, clippy::print_stderr)]

use ngfxe_tests::hostlink;

use std::collections::VecDeque;
use std::io::{self, Write as _};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use hostlink::{Build, Emulator, Exe, repr};
use ngfxe_emu_proto::api::{BlobKind, Command, Event};
use ngfxe_emu_proto::common::LinkId;
use ngfxe_emu_proto::payload::ShotCause;
use ngfxe_emu_session::{GuestDuration, RunStop, Session, SessionInputs};
use ngfxe_hostlink::frontend::{guest_of, inputs};
use ngfxe_hostlink::links::pump_steps;
use ngfxe_pc_tcp::irda::{self, Options, obex};
use ngfxe_pc_tcp::wire::{Recv, Wire};
use ngfxe_testkit::trial::{self, Failed, Trial, say};

const VCARD: &[u8] = b"BEGIN:VCARD\r\nVERSION:2.1\r\nN:Tester;Iris\r\nTEL;CELL:+15550099\r\nEND:VCARD\r\n";

/// 40 x 30, a yellow disc on blue: drawn for these tests, nobody's content.
const GIF_HEX: &str = concat!(
    "47494638376128001e008100001e5ac8fad2280000000000002c0000000028001e0040086c00",
    "01081c48b0a0c1830813220cc0b0a1c3870a23027848b1624389122d5ec4c8b1a3c7821a4332",
    "fc3850a445922853aa5c0932244b81262ba68c7992244d992a6fbedcc9b3a74f94387dc6dc79",
    "7364cea2466d22ddf87129538f4e93365dba122951933f2752cccab5ebc080003b"
);

fn gif() -> Vec<u8> {
    (0..GIF_HEX.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&GIF_HEX[i..i + 2], 16).expect("hex"))
        .collect()
}

const IDLE: &str = "screen idle settle=100M timeout=1500M\n";
/// The screen below its top row, where the IR indicator blinks: on a 128 x 128 screen, and on the 8310's 84 x 48.
fn still(menus: &str) -> &'static str {
    if menus == "nhm7" {
        "still=0,8,84,40"
    } else {
        "still=0,16,128,112"
    }
}

fn keys(k: &str, n: usize) -> String {
    (0..n).map(|_| format!("key {k}\n")).collect()
}

/// Menu › Gallery (item 5) › View folders › the folder `folder_down` below the first › its first file › Options ›
/// Send (third) › Via infrared.
fn send_script(folder_down: usize) -> String {
    let pick = if folder_down > 0 {
        keys("down", folder_down) + "screen folder-item new\n"
    } else {
        String::new()
    };
    String::from(IDLE)
        + "key lsk\nscreen menu new\n"
        + &keys("down", 4)
        + "screen gallery-item new\nkey lsk\nscreen gallery new\nkey lsk\n"
        + "screen folders new\n"
        + &pick
        + "key lsk\nscreen folder new\nkey lsk\n"
        + "screen options new\n"
        + &keys("down", 2)
        + "screen options-send new\n"
        + "key lsk\nscreen send-menu new timeout=1500M\nkey down\n"
        + "screen send-ir new\nkey lsk\n"
        + "screen sending new settle=13M timeout=1500M\nwait 600M\nmark after\nend\n"
}

/// The send of the phones with a five-way key, whose centre selects: Menu › Gallery (item 5) › Graphics, `graphics` below
/// the first folder › Clip-arts, `clip_arts` below the first › its first file › Options › Send, `send` below the first ›
/// Via infrared (second). Folders are judged by their title bars, past the "opening" note.
fn send_script_centre(graphics: usize, clip_arts: usize, send: usize) -> String {
    const TITLE: &str = "region=0,0,128,12 still=0,0,128,12 new timeout=1500M";
    let pick = if clip_arts > 0 {
        keys("down", clip_arts) + "screen clip-arts-item new\n"
    } else {
        String::new()
    };
    String::from(IDLE)
        + "key select\nscreen menu new\n"
        + &keys("down", 4)
        + "screen gallery-item new\nkey select\nscreen folders new\n"
        + &keys("down", graphics)
        + "screen folder-item new\nkey select\n"
        + &format!("screen graphics {TITLE}\n{pick}key select\nscreen clip-arts {TITLE}\n")
        + "key lsk\nscreen options new\n"
        + &keys("down", send)
        + "screen options-send new\n"
        + "key select\nscreen send-menu new timeout=1500M\nkey down\n"
        + "screen send-ir new\nkey select\n"
        + "screen sending new settle=13M timeout=1500M\nwait 600M\nmark after\nend\n"
}

/// Infrared on (the macro `infrared-on` in `tests/scenarios/menus/<set>.toml`), wait for the push, then Show it
/// (`select` on the 5140 and the 6020, the left soft key elsewhere), expanded as `--scenario` reads it. `None` for a
/// menu set with no such path.
fn receive_script(build: &str) -> Option<String> {
    let menus = ngfxe_tests::builds().get(build)?.menus;
    let show = if matches!(menus, "npl5" | "rm30") {
        "select"
    } else {
        "lsk"
    };
    let still = still(menus);
    let script = String::from(IDLE)
        + "use infrared-on\n"
        + &format!("wait 500M\nmark received\nkey {show}\n")
        + &format!("screen shown new {still} timeout=1500M\nwait 100M\nmark shown-after\nend\n");
    let lines = ngfxe_tests::scn::expanded(&script, build).ok()?;
    Some(lines.join("\n") + "\n")
}

/// One flow of a build; `object` is the bytes pushed and their OBEX name.
#[derive(Clone, Debug)]
struct Flow {
    name: &'static str,
    /// The peer receives (the phone sends), or pushes.
    peer_receives: bool,
    script: String,
    object: Option<(Vec<u8>, String)>,
}

/// The flows of a build: none for a menu set with no scripts here.
fn flows(b: &Build) -> Vec<Flow> {
    let Some(receive) = receive_script(&b.name) else {
        return Vec::new();
    };
    let pic = match b.menus.as_str() {
        "rm37" => Some("predefgallery/predefgraphics/ngfxe.gif"),
        "rh20" | "npl5" | "rm30" => Some("ngfxe.gif"),
        "nhm7" => None,
        _ => return Vec::new(),
    };
    let mut out = vec![Flow {
        name: "receive",
        peer_receives: false,
        script: receive.clone(),
        object: Some((VCARD.to_vec(), String::from("iris.vcf"))),
    }];
    out.extend(pic.map(|pic| Flow {
        name: "picture",
        peer_receives: false,
        script: receive,
        object: Some((gif(), String::from(pic))),
    }));
    if b.menus == "rh20" {
        // 06.34 lists Clip-arts first; 04.08 keeps its pictures in Graphics, third
        out.insert(
            0,
            Flow {
                name: "send",
                peer_receives: true,
                script: send_script(if b.name == "rh20-0408" { 2 } else { 0 }),
                object: None,
            },
        );
    }
    // the five-way phones: the 5140's Graphics is the third folder and opens on Clip-arts, the 6020's the fourth and
    // opens on Frames; Send is the second and the third of the picture's options
    let centre = match b.menus.as_str() {
        "npl5" => Some(send_script_centre(2, 0, 1)),
        "rm30" => Some(send_script_centre(3, 1, 2)),
        _ => None,
    };
    if let Some(script) = centre {
        out.insert(
            0,
            Flow {
                name: "send",
                peer_receives: true,
                script,
                object: None,
            },
        );
    }
    out
}

/// A seed for the peer's addresses, from the flow's name (FNV-1a), so reruns are the same on the air.
fn seed(s: &str) -> u64 {
    ngfxe_digest::fnv::fnv1a64_of(s.as_bytes())
}

/// The steps a flow's phone runs at most.
const STEPS: u64 = 20_000_000_000;

/// The air of a phone that runs in this process, as the PC's [`Wire`]: the phone runs while the PC waits, stands still
/// while the PC works, and its time is the PC's clock.
///
/// A phone that sends asks again after about 43 ms without an answer, and one answer 50 ms late ends its transfer
/// \[C:run\]. Over the socket a busy PC is that late now and then. The clock of [`hostlink::phone_time`] doesn't help
/// there: it makes the PC wait longer, and the phone doesn't wait for the PC.
struct Air {
    phone: Session,
    /// What the phone sent and the PC has not read.
    sent: VecDeque<u8>,
    /// The run's lines.
    text: String,
    /// The run has ended.
    over: bool,
}

impl Air {
    /// The phone `ngfxe run` starts with `args`, on the DSP `b` was recorded on.
    fn open(b: &Build, args: &[String]) -> Result<Air, String> {
        let mut argv = vec![String::from("ngfxe run")];
        argv.extend_from_slice(args);
        // `recorded_dsp` leaves out a build's default, and options parsed here without `--dsp` carry the stand-in
        if !args.iter().any(|a| a == "--dsp") {
            argv.extend([String::from("--dsp"), String::from("lle")]);
        }
        let o = ngfxe_args::native::parse_run(argv).map_err(|e| format!("{}: its options: {e}", b.name))?;
        let mut i = SessionInputs {
            image: o
                .media
                .image
                .as_ref()
                .map(|src| inputs::file(BlobKind::Image, src.path().as_str(), None)),
            scenario: o
                .scripts
                .scenario
                .as_ref()
                .map(|p| inputs::text(BlobKind::Scenario, p.as_str())),
            ..SessionInputs::default()
        };
        ngfxe_tests::session::lay_beside(&o, &mut i);
        let phone = Session::open(o, i).map_err(|e| format!("{}: it does not open: {:?}", b.name, e.lines))?;
        let mut air = Air {
            phone,
            sent: VecDeque::new(),
            text: String::new(),
            over: false,
        };
        air.take();
        Ok(air)
    }

    /// Runs the phone for `steps`.
    fn run(&mut self, steps: u64) {
        let stop = self.phone.run(GuestDuration::Steps(steps));
        self.over = stop != RunStop::Budget || self.phone.steps() >= STEPS;
        self.take();
    }

    /// Takes what the phone's run gave: its bytes in the air, its lines, its checkpoints' screens.
    fn take(&mut self) {
        let mut events = Vec::new();
        self.phone.drain_events(&mut events);
        for e in &events {
            match e {
                Event::LinkBytes {
                    link: LinkId::IR,
                    to_phone,
                    step,
                    bytes,
                    ..
                } => {
                    if !to_phone {
                        self.sent.extend(bytes);
                    }
                    let way = if *to_phone { ">>" } else { "<<" };
                    self.text.push_str(&format!("IR   {way} @{step} {bytes:02X?}\n"));
                }
                Event::Screenshot(s) => {
                    if let ShotCause::Scenario(path) = &s.cause {
                        let (w, h) = (u32::from(s.width), u32::from(s.height));
                        ngfxe_host::outputs::write_shot(&ngfxe_host::files::Native, path, &s.rgb, w, h, 3);
                    }
                }
                _ => {
                    for l in e.lines() {
                        self.text.push_str(&l.text);
                        self.text.push('\n');
                    }
                }
            }
        }
    }

    /// Runs the phone to the end of its script: the run's lines.
    fn finish(mut self) -> String {
        while !self.over {
            self.run(1 << 22);
        }
        self.phone.end();
        self.take();
        self.text
    }
}

impl Wire for &mut Air {
    fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.phone.command(Command::LinkBytes {
            link: LinkId::IR,
            bytes: bytes.to_vec(),
        });
        Ok(())
    }

    fn recv(&mut self, buf: &mut [u8], timeout: Duration) -> io::Result<Recv> {
        let until = self.now() + timeout.max(Duration::from_millis(1));
        let pump = pump_steps(self.phone.machine_hz());
        loop {
            if !self.sent.is_empty() {
                let n = self.sent.len().min(buf.len());
                for (to, b) in buf.iter_mut().zip(self.sent.drain(..n)) {
                    *to = b;
                }
                return Ok(Recv::Data(n));
            }
            if self.over {
                return Ok(Recv::Closed);
            }
            if self.now() >= until {
                return Ok(Recv::Quiet);
            }
            self.run(pump);
        }
    }

    fn now(&self) -> Duration {
        guest_of(&self.phone)
    }
}

/// One flow: whether it passed, and why.
fn run_flow(b: &Build, f: &Flow, exe: &Exe, die: &Path, work: &Path) -> Result<(bool, String), String> {
    let scn = work.join("user.scn");
    std::fs::write(&scn, &f.script).map_err(|e| e.to_string())?;
    let args = [
        String::from("--flash"),
        die.display().to_string(),
        String::from("--ir-tcp"),
        String::from("127.0.0.1:0"),
        String::from("--link-log"),
        String::from("--scenario"),
        scn.display().to_string(),
        String::from("--scenario-shots"),
        work.display().to_string(),
        String::from("--steps"),
        STEPS.to_string(),
    ]
    .into_iter()
    .chain(ngfxe_tests::recorded_dsp(&b.name))
    .collect::<Vec<_>>();
    // the peer: its protocol log to peer.txt
    let lines = Arc::new(Mutex::new(Vec::<String>::new()));
    let sink = Arc::clone(&lines);
    let opts = Options {
        seed: seed(&format!("{}-{}", b.name, f.name)),
        log: Some(Box::new(move |l: &str| {
            if let Ok(mut v) = sink.lock() {
                v.push(String::from(l));
            }
        })),
        raw: false,
    };
    let (peer, text) = if f.peer_receives && matches!(exe, Exe::SelfAsNgfxe(_)) {
        let mut air = Air::open(b, &args)?;
        let r = receive(&mut air, opts, &work.join("got"));
        let text = air.finish();
        std::fs::write(work.join(hostlink::LOG), &text).map_err(|e| e.to_string())?;
        (r, text)
    } else {
        let mut emu = Emulator::start(exe, work, &args)?;
        let Some(port) = emu.wait_for(60.0, Duration::from_millis(200), |t| hostlink::listening(t, "ir-tcp")) else {
            return Ok((false, String::from("ngfxe run printed no ir-tcp address")));
        };
        let wire = irda::connect(&port).map_err(irda::Error::Io);
        let r = match (f.peer_receives, &f.object) {
            (true, _) => wire.and_then(|w| receive(w, opts, &work.join("got"))),
            (false, Some((data, name))) => {
                wire.and_then(|w| irda::send(w, data, name, PATIENCE, 65535, opts))
                    .map(|res| match res.sent {
                        Some(s) => (true, format!("{} accepted", repr(&s.name))),
                        None => (false, format!("the phone did not take {}", repr(name))),
                    })
            }
            (false, None) => return Err(String::from("a push with no object")),
        };
        // the scenario runs to its end
        if !emu.wait_exit(600.0) {
            emu.kill();
        }
        emu.kill();
        (r, emu.text())
    };
    let (ok_peer, why) = peer.unwrap_or_else(|e| {
        push_line(&lines, &format!("peer: {e}"));
        let why = match &f.object {
            Some((_, name)) => format!("the phone did not take {}", repr(name)),
            None => String::from("nothing arrived"),
        };
        (false, why)
    });
    if let Ok(v) = lines.lock()
        && let Ok(mut file) = std::fs::File::create(work.join("peer.txt"))
    {
        for l in v.iter() {
            let _ = writeln!(file, "{l}");
        }
    }
    let scn_line = text
        .lines()
        .find_map(|l| l.find("SCN result ").map(|k| String::from(&l[k..])));
    let passed = scn_line.as_deref().is_some_and(|l| l.starts_with("SCN result PASS"));
    let mut ok = ok_peer;
    let mut why = why;
    if !passed {
        ok = false;
        why.push_str("; the scripted user ");
        why.push_str(scn_line.as_deref().unwrap_or("never finished"));
    }
    Ok((ok, why))
}

/// How long the peer waits for the phone, by its wire's clock.
const PATIENCE: Duration = Duration::from_secs(900);

/// The peer receives over `wire` and keeps what arrives in `dir`: whether an object arrived whole, and which.
fn receive<W: Wire>(wire: W, opts: Options, dir: &Path) -> Result<(bool, String), irda::Error> {
    let mut keep = |name: &str, body: &[u8]| -> io::Result<String> {
        std::fs::create_dir_all(dir)?;
        let p = dir.join(obex::base_name(name));
        std::fs::write(&p, body)?;
        Ok(p.display().to_string())
    };
    let res = irda::receive(wire, PATIENCE, opts, &mut keep)?;
    Ok(match res.received.first() {
        Some(o) => (
            o.bytes != 0 && Some(o.bytes as u64) == o.length.map(u64::from),
            format!(
                "{}: {} of {} byte(s)",
                repr(&o.name),
                o.bytes,
                o.length.map_or_else(|| String::from("None"), |n| n.to_string())
            ),
        ),
        None => (false, String::from("nothing arrived")),
    })
}

fn push_line(lines: &Arc<Mutex<Vec<String>>>, l: &str) {
    if let Ok(mut v) = lines.lock() {
        v.push(String::from(l));
    }
}

fn trial(b: Build, f: Flow, exe: Exe) -> Trial {
    let name = format!("hostlink_irda: {} {} on {}", b.name, f.name, exe.label());
    let Some(die) = ngfxe_tests::die(&b.name) else {
        return trial::absent(
            &name,
            &format!(
                "no die for {} in the ngfxe factory's cache (ngfxe factory build)",
                b.name
            ),
        );
    };
    Trial::test(name, move || {
        let dir = hostlink::work_dir(&exe, &format!("{}/{}", b.name, f.name)).map_err(Failed::from)?;
        let work = dir.path();
        let t0 = Instant::now();
        let (ok, why) = run_flow(&b, &f, &exe, &die, work)
            .map_err(|e| Failed::from(format!("{} {}: ERROR {e}", b.name, f.name)))?;
        say(&format!(
            "{:10} {:8} {}  {why}  ({})  ({:.0} s)",
            b.name,
            f.name,
            if ok { "PASS" } else { "FAIL" },
            work.display(),
            t0.elapsed().as_secs_f64()
        ));
        if ok {
            Ok(())
        } else {
            Err(Failed::from(format!("{} {}: {why}", b.name, f.name)))
        }
    })
    .with_ignored_flag(true)
}

/// The synthetic trial: the flows, scripts and objects are the recorded ones.
fn flows_are_the_recorded_ones() -> Result<(), Failed> {
    let builds = hostlink::builds();
    let n: usize = builds.iter().map(|b| flows(b).len()).sum();
    let want = builds
        .iter()
        .map(|b| match b.menus.as_str() {
            "rh20" | "npl5" | "rm30" => 3,
            "rm37" => 2,
            "nhm7" => 1,
            _ => 0,
        })
        .sum::<usize>();
    if n != want {
        return Err(Failed::from(format!("{n} flows, want {want}")));
    }
    // the objects: the GIF (its SHA-256) and the vCard
    let g = gif();
    let sha: String = ngfxe_digest::sha256(&g).iter().map(|b| format!("{b:02x}")).collect();
    if g.len() != 147 || sha != "76f02aa16ddd558e4cd7c025d06658cdc82bd9c2819304e317b647bd988d9db3" {
        return Err(Failed::from(format!("the GIF: {} bytes, SHA-256 {sha}", g.len())));
    }
    if VCARD.len() != 72 {
        return Err(Failed::from("the vCard"));
    }
    // the scripts as recorded (`send_script(2)` and RM-37's `receive_script`, and the line counts of the others)
    let send2 = "screen idle settle=100M timeout=1500M\nkey lsk\nscreen menu new\nkey down\nkey down\nkey down\n\
                 key down\nscreen gallery-item new\nkey lsk\nscreen gallery new\nkey lsk\nscreen folders new\nkey down\n\
                 key down\nscreen folder-item new\nkey lsk\nscreen folder new\nkey lsk\nscreen options new\nkey down\n\
                 key down\nscreen options-send new\nkey lsk\nscreen send-menu new timeout=1500M\nkey down\n\
                 screen send-ir new\nkey lsk\nscreen sending new settle=13M timeout=1500M\nwait 600M\nmark after\nend\n";
    let receive_rm37 = "screen idle settle=100M timeout=1500M\nkey lsk\nscreen menu new\nkey up\nkey up\nkey up\n\
                        key up\nscreen connectivity-item new\nkey lsk\nscreen connectivity new\nkey lsk\nwait 500M\n\
                        mark received\nkey lsk\nscreen shown new still=0,16,128,112 timeout=1500M\nwait 100M\n\
                        mark shown-after\nend\n";
    if send_script(2) != send2 || receive_script("rm37-0310").as_deref() != Some(receive_rm37) {
        return Err(Failed::from("a script differs from the recorded one"));
    }
    let counts = [
        receive_script("rh20-0408").map_or(0, |s| s.lines().count()),
        receive_script("npl5-v0317").map_or(0, |s| s.lines().count()),
        send_script(0).lines().count(),
    ];
    // a menu set with no infrared path gives none, never another set's (the 3220's)
    if receive_script("rh37-v0622").is_some() {
        return Err(Failed::from("a third menu set took another's script"));
    }
    if counts != [25, 25, 28] {
        return Err(Failed::from(format!("the scripts' line counts: {counts:?}")));
    }
    Ok(())
}

fn main() {
    ngfxe_tests::cli_runs::serve();
    let mut trials = vec![Trial::test(
        "hostlink_irda: the flows, scripts and objects are the recorded ones",
        flows_are_the_recorded_ones,
    )];
    match Exe::choose() {
        Ok(exe) => {
            for b in hostlink::builds() {
                for f in flows(&b) {
                    trials.push(trial(b.clone(), f, exe.clone()));
                }
            }
        }
        Err(e) => trials.push(Trial::test("hostlink_irda: the emulator", move || {
            Err(Failed::from(e.clone()))
        })),
    }
    trial::run_within_jobs(trials);
}
