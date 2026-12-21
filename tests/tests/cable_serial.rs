// SPDX-License-Identifier: MPL-2.0

//! The cable as a serial port on the tested `upp` builds' dies: Nokia PC Suite 5.62's opening, byte for byte and at its
//! pace, as it was heard on the cable in a Windows XP virtual machine. From the idle screen each build checks:
//!
//! - the phone takes no notice of `at&f` while the cable speaks FBUS, and acknowledges the message 0xD7 from PC device
//!   0x10 that asks for the serial port;
//! - 0.1 s later it answers as a modem: `at&f` with OK, `ati3` with its name, and `ati3` again from a snapshot taken
//!   between the two;
//! - `at*nokiafbus` brings FBUS back with no restart: version requests from 0x10 and 0x0C are answered, and 4,000 bytes
//!   of a file come whole, as they came before the change (on a phone with a file system: one without has no file to
//!   read, and its product says so);
//! - all of it a second time.
//!
//! A phone with no serial port on its cable checks what it does instead. The 2300 and the 1100 acknowledge 0xD7, as
//! their routers acknowledge a message for a resource nobody serves, then take no notice of `at&f` and answer FBUS as
//! before. The 8310 leaves 0xD7 unacknowledged and is not tried.
//!
//! The first `at&f`'s OK comes by the firmware's own timers, 1.97 s later on some builds and 2.14 s on others. PC Suite
//! waits 2 s for it and looks again only when it is told to, so its first look finds a phone that speaks FBUS on the
//! former only, and its second on all. Firmware trials (`--ignored`, the default tier's `gate` profile); a trial without
//! its die is skipped. `NGFXE_BUILDS` narrows the builds.

use std::path::Path;

use ngfxe_emu_proto::api::{Command, Event};
use ngfxe_emu_proto::common::LinkId;
use ngfxe_emu_proto::options::DspChoice;
use ngfxe_emu_script::fbus::pc::ScriptedPc;
use ngfxe_emu_session::{GuestDuration, RunStop};
use ngfxe_phonet::fbus::{DEV_PC, DEV_PC_PHONET, Dialect};
use ngfxe_phonet::fs;
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::session::Frontend;
use ngfxe_tests::{die, fail};

/// The version service, and a request for the MCU software's.
const VERSION: (u8, &[u8]) = (0x1B, &[0x00, 0x01, 0x00, 0x07, 0x01, 0x00]);
/// PC Suite's request for the serial port, FBUS type 0xD7.
const TO_SERIAL: (u8, &[u8]) = (0xD7, &[0x00, 0x00, 0x05, 0x12, 0x04, 0x00]);
/// The bytes of a file a read asks for.
const PIECE: usize = 4_000;
/// The builds whose phone has no serial port on its cable: the 8310, which speaks FBUS alone there and leaves the
/// request for one without even an acknowledgement \[C:run\].
const FBUS_ALONE: &[&str] = &["nhm7-v0620"];
/// The builds whose router acknowledges the request for a serial port that nothing serves, so their cable stays FBUS:
/// the 2300 08.11, the 1600 07.02 and the 1100 08.11. Their images hold no modem command (none of `CGMM`, `+CSQ` or
/// `NOKIAFBUS` among their strings), and after the acknowledgement they never route the ring buffer to the cable, where
/// the 6610i does 0.1 s after its own; the 1600 answers FBUS again after it \[C:run\].
const NO_SERIAL_PORT: &[&str] = &["rm4-v0811", "rh64-v0702", "rh18-v0811"];

/// A phone with a PC's end of its cable in the trial's hands.
struct Cable {
    f: Frontend,
    /// A millisecond of guest time, the link pump's slice.
    ms: u64,
    /// What the phone has sent since the trial last took it.
    heard: Vec<u8>,
}

impl Cable {
    /// Boots the die to a screen at rest (unchanged for 100 M steps, from 200 M on), then plugs the cable in.
    fn open(test: &str, die: &Path, dsp: DspChoice) -> Result<Cable, Failed> {
        let f = Frontend::open(test, die, |o, _| o.machine.dsp = dsp);
        let ms = ngfxe_hostlink::links::pump_steps(f.s.machine_hz());
        let mut c = Cable {
            f,
            ms,
            heard: Vec::new(),
        };
        let (mut last, mut since) = (c.f.screen(), 0);
        while c.f.s.steps() < 200_000_000 || c.f.s.steps() - since < 100_000_000 {
            c.run(1 << 22)?;
            let now = c.f.screen();
            if now != last {
                (last, since) = (now, c.f.s.steps());
            }
            if c.f.s.steps() > 3_000_000_000 {
                return Err(fail("the screen never came to rest"));
            }
        }
        c.f.s.command(Command::OpenLink { link: LinkId::FBUS });
        c.run(c.ms)?;
        Ok(c)
    }

    /// Runs `steps` and keeps what the phone sent.
    fn run(&mut self, steps: u64) -> Result<(), Failed> {
        let stop = self.f.s.run(GuestDuration::Steps(steps));
        let heard = &mut self.heard;
        self.f.drain_with(|e| {
            if let Event::LinkBytes {
                link: LinkId::FBUS,
                to_phone: false,
                bytes,
                ..
            } = e
            {
                heard.extend_from_slice(bytes);
            }
        });
        match stop {
            RunStop::Budget => Ok(()),
            other => Err(fail(format!("the session stopped: {other:?}"))),
        }
    }

    /// Puts `bytes` on the cable.
    fn send(&mut self, bytes: &[u8]) {
        self.f.s.command(Command::LinkBytes {
            link: LinkId::FBUS,
            bytes: bytes.to_vec(),
        });
    }

    /// Sends a modem command and waits up to `ms` for `end` in the answer: the answer and the milliseconds it took.
    fn modem(&mut self, command: &str, end: &str, ms: u32) -> Result<(String, u32), Failed> {
        self.heard.clear();
        self.send(format!("{command}\r\n\0").as_bytes());
        for at in 1..=ms {
            self.run(self.ms)?;
            let text = String::from_utf8_lossy(&self.heard);
            if text.contains(end) {
                return Ok((text.into_owned(), at));
            }
        }
        Err(fail(format!(
            "{command}: no {end:?} in {ms} ms: {:?}",
            String::from_utf8_lossy(&self.heard)
        )))
    }

    /// Hands `pc` what the phone sent and the phone what `pc` has to send: the messages of type `ty` to it.
    fn exchange(&mut self, pc: &mut ScriptedPc, ty: u8) -> Option<Vec<u8>> {
        let mut got = None;
        pc.from_phone(&std::mem::take(&mut self.heard), &mut |m| {
            if m.ty == ty && !m.broadcast {
                got = Some(m.data.to_vec());
            }
        });
        let mut out = [0u8; 1024];
        let n = pc.to_phone(&mut out) as usize;
        if n != 0 {
            self.send(&out[..n]);
        }
        got
    }

    /// Sends a message as `pc` and waits up to 5 s for the answer on its service.
    fn ask(&mut self, pc: &mut ScriptedPc, (ty, message): (u8, &[u8])) -> Result<Vec<u8>, Failed> {
        if !pc.send(ty, message, 8) {
            return Err(fail("the message does not fit"));
        }
        for _ in 0..5_000 {
            if let Some(m) = self.exchange(pc, ty) {
                // the acknowledgement goes out before the next message
                self.run(self.ms * 20)?;
                return Ok(m);
            }
            self.run(self.ms)?;
        }
        Err(fail(format!("no answer to {ty:#04x} {message:02x?}")))
    }

    /// The first file under the root that holds [`PIECE`] bytes: its id.
    fn file(&mut self, pc: &mut ScriptedPc) -> Result<u32, Failed> {
        let mut ids = vec![fs::ROOT];
        for _ in 0..300 {
            let Some(id) = ids.pop() else { break };
            if let Some(fs::Answer::Details {
                fs_type,
                size,
                children,
                ..
            }) = fs::answer(&self.ask(pc, (fs::PN_FILE, &fs::details(id)))?)
            {
                if fs_type == fs::FOLDER {
                    ids.extend(children);
                } else if size as usize >= PIECE {
                    return Ok(id);
                }
            }
        }
        Err(fail("no file of 4,000 bytes"))
    }

    /// The first [`PIECE`] bytes of file `id`.
    fn read(&mut self, pc: &mut ScriptedPc, id: u32) -> Result<Vec<u8>, Failed> {
        let mut m = vec![0x00, 0x01, 0x00, 0x0E, 0x00, 0x00];
        m.extend_from_slice(&id.to_be_bytes());
        m.extend_from_slice(&[0; 6]);
        m.extend_from_slice(&(PIECE as u16).to_be_bytes());
        let a = self.ask(pc, (fs::PN_FILE, &m))?;
        if a.get(3) != Some(&0x0F) || a.len() < 10 + PIECE {
            return Err(fail(format!(
                "the read's answer: {} bytes, {:02x?}",
                a.len(),
                &a[..a.len().min(10)]
            )));
        }
        Ok(a[10..10 + PIECE].to_vec())
    }
}

/// PC Suite's opening and the way back, once: the milliseconds the first `at&f` waited for its OK.
fn there_and_back(k: &mut Cable, c: &mut Checks, name: &str) -> Result<u32, Failed> {
    k.heard.clear();
    k.send(b"at&f\r\n\0");
    k.run(k.ms * 3_000)?;
    c.eq("what at&f gets from FBUS", k.heard.len(), 0)?;

    let mut suite = ScriptedPc::new(DEV_PC_PHONET, Dialect::Gnokii);
    c.ok("0xD7 fits", suite.send(TO_SERIAL.0, TO_SERIAL.1, 4))?;
    for _ in 0..109 {
        let _ = k.exchange(&mut suite, TO_SERIAL.0);
        k.run(k.ms)?;
    }
    c.eq(
        "0xD7's acknowledgement",
        (suite.n_acks_rx, suite.last_ack_type),
        (1, TO_SERIAL.0),
    )?;

    let (_, waited) = k.modem("at&f", "\r\nOK\r\n", 3_000)?;
    k.run(k.ms * 300)?;
    k.f.s.command(Command::SaveSnapshot);
    let me = format!("\r\n{name}\r\n\r\nOK\r\n");
    k.modem("ati3", &me, 1_000)?;
    let (_, snap) = k.f.saves.last().cloned().ok_or_else(|| fail("no snapshot"))?;
    k.f.s.command(Command::LoadSnapshot(snap));
    k.run(k.ms * 10)?;
    k.modem("ati3", &me, 1_000)?;

    // the phone's own FBUS start: the sync and a broadcast on 0xD0
    k.modem("at*nokiafbus", "UUUUUUUU\u{1e}", 1_000)?;
    k.run(k.ms * 500)?;
    k.heard.clear();
    Ok(waited)
}

/// PC Suite's opening on a phone whose cable has no serial port: 0xD7 acknowledged, `at&f` unheard before and after
/// it, and the version answered over FBUS after it to both PC devices.
fn stays_fbus(k: &mut Cable, c: &mut Checks, designator: &str) -> Result<(), Failed> {
    k.heard.clear();
    k.send(b"at&f\r\n\0");
    k.run(k.ms * 3_000)?;
    c.eq("what at&f gets from FBUS", k.heard.len(), 0)?;

    let mut suite = ScriptedPc::new(DEV_PC_PHONET, Dialect::Gnokii);
    c.ok("0xD7 fits", suite.send(TO_SERIAL.0, TO_SERIAL.1, 4))?;
    for _ in 0..109 {
        let _ = k.exchange(&mut suite, TO_SERIAL.0);
        k.run(k.ms)?;
    }
    c.eq(
        "0xD7's acknowledgement",
        (suite.n_acks_rx, suite.last_ack_type),
        (1, TO_SERIAL.0),
    )?;

    k.heard.clear();
    k.send(b"at&f\r\n\0");
    k.run(k.ms * 3_000)?;
    c.eq("what at&f gets after 0xD7", k.heard.len(), 0)?;
    for dev in [DEV_PC_PHONET, DEV_PC] {
        let mut pc = ScriptedPc::new(dev, Dialect::Gnokii);
        let answer = k.ask(&mut pc, VERSION)?;
        c.ok(
            &format!("the version for {dev:#04x} after 0xD7"),
            String::from_utf8_lossy(&answer).contains(designator),
        )?;
    }
    Ok(())
}

/// The trial on one build.
fn cable_serial(build: &'static str, c: &mut Checks) -> Result<(), Failed> {
    let die = die(build).ok_or_else(|| fail("the die vanished"))?;
    let b = ngfxe_tests::builds().get(build).ok_or_else(|| fail("no such build"))?;
    let name = b.product.names.first().ok_or_else(|| fail("no name"))?;
    let dsp = if b.recorded_on_own_code() {
        DspChoice::Lle
    } else {
        DspChoice::default()
    };
    let mut k = Cable::open(build, &die, dsp)?;
    if NO_SERIAL_PORT.contains(&build) {
        stays_fbus(&mut k, c, b.product.designator)?;
        say(&format!(
            "{build}: no serial port on the cable: 0xD7 acknowledged, at&f unheard, FBUS answered after it"
        ));
        return Ok(());
    }
    let mut pc = ScriptedPc::new(DEV_PC, Dialect::Gnokii);
    let file = if b.product.abilities.files.value() == Some(false) {
        None
    } else {
        let id = k.file(&mut pc)?;
        Some((id, k.read(&mut pc, id)?))
    };
    let mut waits = Vec::new();
    for time in ["first", "second"] {
        waits.push(there_and_back(&mut k, c, name)?);
        for dev in [DEV_PC_PHONET, DEV_PC] {
            let mut pc = ScriptedPc::new(dev, Dialect::Gnokii);
            let answer = k.ask(&mut pc, VERSION)?;
            c.ok(
                &format!("the version for {dev:#04x} after the {time} time"),
                String::from_utf8_lossy(&answer).contains(b.product.designator),
            )?;
        }
        if let Some((id, before)) = &file {
            let mut pc = ScriptedPc::new(DEV_PC, Dialect::Gnokii);
            c.ok(
                &format!("4,000 bytes of a file after the {time} time"),
                k.read(&mut pc, *id)? == *before,
            )?;
        }
    }
    say(&format!(
        "{build}: PC Suite's opening answered twice ({name}; at&f's OK after {waits:?} ms), FBUS back each time"
    ));
    Ok(())
}

fn main() {
    let builds = ngfxe_tests::builds().trialled().family("upp").selected();
    let trials = builds
        .ids()
        .into_iter()
        .filter(|b| !FBUS_ALONE.contains(b))
        .map(|b| {
            trial::on_die(&format!("the cable as a serial port {b}"), b, true, move |c| {
                cable_serial(b, c)
            })
        })
        .collect();
    trial::run_within_jobs(trials);
}
