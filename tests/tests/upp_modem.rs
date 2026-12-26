// SPDX-License-Identifier: MPL-2.0

//! The `upp` phones as a PC's modem, on every tested build whose own software is one: over infrared, and over the cable
//! once the PC asks for its serial port (`cable_serial.rs`), where it has one. The PC sets the access point, dials
//! `*99***1#`, agrees a PPP link, fetches a picture of the operator's site octet for octet and hangs up ([`call`]). The
//! 3100's modem refuses that on its cable, and the trial holds it to it. The phone runs in this process, the DSP's own
//! code running (LLE mode), its own time the PC's clock, packet data at CS-4.
//!
//! Firmware trials, ignored ones (the `long` tier); one without its die is skipped. `NGFXE_BUILDS` narrows the builds;
//! `NGFXE_LINK_KEEP=DIR` keeps each run's lines, script and pictures there.

use std::time::Duration;

use ngfxe_emu_proto::api::{Command, Event};
use ngfxe_emu_proto::common::LinkId;
use ngfxe_emu_proto::options::{DspChoice, Internet, PdchCoding};
use ngfxe_emu_script::fbus::pc::ScriptedPc;
use ngfxe_emu_session::{GuestDuration, RunStop};
use ngfxe_pc::io::{Io, Task};
use ngfxe_pc_tcp::drive::drive;
use ngfxe_pc_tcp::engine::{Options, Peer};
use ngfxe_pc_tcp::wire::Wire as _;
use ngfxe_phonet::fbus::{DEV_PC_PHONET, Dialect};
use ngfxe_testkit::trial::{self, Checks, Failed};
use ngfxe_tests::dialup::call::{Call, call};
use ngfxe_tests::dialup::way::over_infrared;
use ngfxe_tests::dialup::{Stage, folder};
use ngfxe_tests::hostlink::air::Air;
use ngfxe_tests::hostlink::{FBUS_ALONE, NO_SERIAL_PORT};
use ngfxe_tests::session::Frontend;
use ngfxe_tests::{die, fail};

/// The steps a guest second takes.
const SECOND: u64 = 26_000_000;
/// When the PC begins to look for the phone in the air.
const LOOKS_AT: Duration = Duration::from_secs(40);
/// The steps a call takes at most, the phone's start included.
const STEPS: u64 = 480 * SECOND;
/// PC Suite's request for the serial port, FBUS type 0xD7 (`cable_serial.rs`).
const TO_SERIAL: (u8, &[u8]) = (0xD7, &[0x00, 0x00, 0x05, 0x12, 0x04, 0x00]);
/// The builds whose modem on the cable makes no call: the 3100's software has the commands of packet data, and keeps
/// them from a line of the cable's kind, which gets `AT`, `ATI`, `AT&F` and `AT*NOKIAFBUS` alone (03.10: the test of a
/// command's mask against its line's at 0x01069564, the cable's set at 0x0134A290 \[C:code\]). Every other command is
/// answered ERROR, `ATD` among them \[C:run\].
const NO_CALL_ON_CABLE: &[&str] = &["rh19-v0310", "rh19-v0631"];

/// What the call came to, said and judged.
fn judged(c: &mut Checks, what: &str, call: &Call) -> Result<(), Failed> {
    let (line, good) = match call.judge() {
        Ok(l) => (l, true),
        Err(l) => (l, false),
    };
    c.ok(&format!("{what}: {line}"), good)
}

/// Infrared on by the phone's menu, then the call through the air.
fn infrared(c: &mut Checks, build: &'static str) -> Result<(), Failed> {
    let what = format!("{build} over infrared");
    let die = die(build).ok_or_else(|| fail("the die vanished"))?;
    // the 6020's 03.52 rests long enough here for its theme's moving screen saver, which the first key only wakes [C:run]
    let wake = if build == "rm30-v0352" {
        "key end\nwait 30M\n"
    } else {
        ""
    };
    let script = format!(
        "screen idle settle=100M timeout=1500M\nwait 400M\n{wake}use infrared-on\nwait 12000M\nmark after\nend\n"
    );
    let lines = ngfxe_tests::scn::expanded(&script, build).map_err(fail)?;
    let dir = folder(&format!("{build}/infrared")).map_err(fail)?;
    let scn = dir
        .write("user.scn", (lines.join("\n") + "\n").as_bytes())
        .map_err(fail)?;
    let args = [
        String::from("--flash"),
        die.display().to_string(),
        String::from("--dsp"),
        String::from("lle"),
        String::from("--net"),
        String::from("gprs=1,internet=operator,settings=off,cs=4"),
        // the phone's air plugged in; nothing listens there
        String::from("--ir-tcp"),
        String::from("127.0.0.1:0"),
        String::from("--link-log"),
        String::from("--scenario"),
        scn.display().to_string(),
        String::from("--scenario-shots"),
        dir.path().display().to_string(),
    ];
    let mut air = Air::open(build, &args, STEPS)?;
    let mut wire = &mut air;
    let io = Io::new(wire.now());
    let p = Box::new(Peer::new(
        io.clone(),
        Options {
            seed: ngfxe_digest::fnv::fnv1a64_of(build.as_bytes()),
            log: None,
            raw: false,
        },
    ));
    let mut rx = vec![0; 4096];
    let r = drive(&mut wire, &io, &mut rx, async {
        io.until(LOOKS_AT).await;
        over_infrared(p, io.clone()).await
    });
    dir.write("run.txt", air.text().as_bytes()).map_err(fail)?;
    let call = r
        .map_err(|e| fail(format!("{what}: the phone's port: {e}")))?
        .map_err(|e| fail(format!("{what}: the PC: {e}")))?;
    judged(c, &what, &call)
}

/// A phone with a PC's end of its cable in the trial's hands.
struct Cable {
    f: Frontend,
    heard: Vec<u8>,
    /// The run's lines.
    text: String,
}

impl Cable {
    fn run(&mut self, steps: u64) -> Result<(), Failed> {
        let stop = self.f.s.run(GuestDuration::Steps(steps));
        let (heard, text) = (&mut self.heard, &mut self.text);
        self.f.drain_with(|e| match e {
            Event::LinkBytes {
                link: LinkId::FBUS,
                to_phone,
                step,
                bytes,
                ..
            } => {
                let way = if *to_phone { ">>" } else { "<<" };
                text.push_str(&format!("CABLE {way} @{step} {bytes:02X?}\n"));
                if !to_phone {
                    heard.extend_from_slice(bytes);
                }
            }
            _ => {
                for l in e.lines() {
                    text.push_str(&l.text);
                    text.push('\n');
                }
            }
        });
        match stop {
            RunStop::Budget => Ok(()),
            other => Err(fail(format!("the session stopped: {other:?}"))),
        }
    }

    /// The phone's own time.
    fn now(&self) -> Duration {
        Duration::from_secs_f64(self.f.s.steps() as f64 / SECOND as f64)
    }

    fn send(&mut self, bytes: &[u8]) {
        self.f.s.command(Command::LinkBytes {
            link: LinkId::FBUS,
            bytes: bytes.to_vec(),
        });
    }

    /// The cable handed over to the modem: PC Suite's message 0xD7 acknowledged, then `at&f` answered.
    fn becomes_a_modem(&mut self, ms: u64) -> Result<(), Failed> {
        let mut suite = ScriptedPc::new(DEV_PC_PHONET, Dialect::Gnokii);
        if !suite.send(TO_SERIAL.0, TO_SERIAL.1, 4) {
            return Err(fail("0xD7 does not fit"));
        }
        for _ in 0..109 {
            suite.from_phone(&std::mem::take(&mut self.heard), &mut |_| {});
            let mut out = [0u8; 1024];
            let n = suite.to_phone(&mut out) as usize;
            if n != 0 {
                self.send(&out[..n]);
            }
            self.run(ms)?;
        }
        if (suite.n_acks_rx, suite.last_ack_type) != (1, TO_SERIAL.0) {
            return Err(fail("0xD7 is not acknowledged"));
        }
        self.heard.clear();
        self.send(b"at&f\r\n\0");
        for _ in 0..3_000 {
            self.run(ms)?;
            if String::from_utf8_lossy(&self.heard).contains("\r\nOK\r\n") {
                self.heard.clear();
                return Ok(());
            }
        }
        Err(fail(format!("at&f: {:?}", String::from_utf8_lossy(&self.heard))))
    }
}

/// The phone at rest and attached, its cable made a modem, then the call over it.
fn cable(c: &mut Checks, build: &'static str) -> Result<(), Failed> {
    let what = format!("{build} over the cable");
    let die = die(build).ok_or_else(|| fail("the die vanished"))?;
    let f = Frontend::open(&what, &die, |o, _| {
        o.machine.dsp = DspChoice::Lle;
        o.net.cell.gprs = true;
        o.net.cell.internet = Internet::Operator;
        o.net.cell.settings = false;
        o.net.cell.air.cs = PdchCoding::Cs4;
    });
    let ms = ngfxe_hostlink::links::pump_steps(f.s.machine_hz());
    let mut k = Cable {
        f,
        heard: Vec::new(),
        text: String::new(),
    };
    let r = dialled(&mut k, ms);
    folder(&format!("{build}/cable"))
        .and_then(|d| d.write("run.txt", k.text.as_bytes()))
        .map_err(fail)?;
    let call = r?;
    if NO_CALL_ON_CABLE.contains(&build) {
        let refused = Stage::Down(String::from("AT+CGDCONT=1,\"IP\",\"internet\" answered ERROR"));
        return c.ok(
            &format!("{what}: no access point can be set: {:?}", call.reached),
            call.reached == refused,
        );
    }
    judged(c, &what, &call)
}

fn dialled(k: &mut Cable, ms: u64) -> Result<Call, Failed> {
    while k.f.s.steps() < 45 * SECOND {
        k.run(1 << 22)?;
    }
    k.f.s.command(Command::OpenLink { link: LinkId::FBUS });
    k.run(ms)?;
    k.becomes_a_modem(ms)?;
    let io = Io::new(k.now());
    let mut line = io.clone();
    let mut task = Task::new(async move { call(&mut line).await });
    while k.f.s.steps() < STEPS {
        if let Some(over) = task.poll(&io) {
            return over.map_err(|e| fail(format!("the PC: {e}")));
        }
        let out = io.output();
        if !out.is_empty() {
            k.send(&out);
        }
        k.run(ms)?;
        let heard = std::mem::take(&mut k.heard);
        if heard.is_empty() {
            io.tick(k.now());
        } else {
            io.input(k.now(), &heard);
        }
    }
    Err(fail("the call has no end"))
}

fn main() {
    let builds = ngfxe_tests::builds().trialled().family("upp").selected();
    let mut trials = Vec::new();
    for b in builds.ids() {
        if ngfxe_tests::scn::expanded("use infrared-on\n", b).is_ok() {
            trials.push(trial::on_die(
                &format!("upp modem over infrared {b}"),
                b,
                true,
                move |c| infrared(c, b),
            ));
        }
        if !FBUS_ALONE.contains(&b) && !NO_SERIAL_PORT.contains(&b) {
            trials.push(trial::on_die(
                &format!("upp modem over the cable {b}"),
                b,
                true,
                move |c| cable(c, b),
            ));
        }
    }
    trial::run_within_jobs(trials);
}
