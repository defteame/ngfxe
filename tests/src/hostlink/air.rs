// SPDX-License-Identifier: MPL-2.0

//! The infrared of a phone that runs in the trial's own process, or its USB cable, for the PC side of `ngfxe_pc_tcp`.

use std::collections::VecDeque;
use std::io;
use std::time::Duration;

use ngfxe_emu_proto::api::{BlobKind, Command, Event};
use ngfxe_emu_proto::common::{LinkId, PlugAction, PlugAt};
use ngfxe_emu_proto::payload::ShotCause;
use ngfxe_emu_session::{GuestDuration, RunStop, Session, SessionInputs};
use ngfxe_hostlink::frontend::{guest_of, inputs};
use ngfxe_hostlink::links::pump_steps;
use ngfxe_pc_tcp::wire::{Recv, Wire};

/// The air of a phone that runs in this process, or the cable in it ([`Air::cable_in`]), as the PC's [`Wire`]: the
/// phone runs while the PC waits, stands still while the PC works, and its time is the PC's clock.
///
/// A phone that sends asks again after about 43 ms without an answer, and one answer 50 ms late ends its transfer
/// \[C:run\]. Over the socket a busy PC is that late now and then. The clock of [`super::phone_time`] doesn't help
/// there: it makes the PC wait longer, and the phone doesn't wait for the PC.
pub struct Air {
    phone: Session,
    /// The link between the two.
    link: LinkId,
    /// The steps it runs at most.
    steps: u64,
    /// What the phone sent and the PC has not read.
    sent: VecDeque<u8>,
    /// The run's lines.
    text: String,
    /// The run has ended.
    over: bool,
}

impl Air {
    /// The phone `build` that `ngfxe run` starts with `args`, on the DSP `args` names or the real one, for `steps` at
    /// most.
    ///
    /// # Errors
    /// The options do not read, or the phone does not open.
    pub fn open(build: &str, args: &[String], steps: u64) -> Result<Air, String> {
        let mut argv = vec![String::from("ngfxe run")];
        argv.extend_from_slice(args);
        // `recorded_dsp` leaves out a build's default, and options parsed here without `--dsp` carry the stand-in
        if !args.iter().any(|a| a == "--dsp") {
            argv.extend([String::from("--dsp"), String::from("lle")]);
        }
        let o = ngfxe_args::native::parse_run(argv).map_err(|e| format!("{build}: its options: {e}"))?;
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
        crate::session::lay_beside(&o, &mut i);
        let phone = Session::open(o, i).map_err(|e| format!("{build}: it does not open: {:?}", e.lines))?;
        let mut air = Air {
            phone,
            link: LinkId::IR,
            steps,
            sent: VecDeque::new(),
            text: String::new(),
            over: false,
        };
        air.take();
        Ok(air)
    }

    /// Runs the phone to step `at` and puts a USB cable into its Pop-Port, the PC at its other end from then on.
    pub fn cable_in(&mut self, at: u64) {
        while !self.over && self.phone.steps() < at {
            self.run((at - self.phone.steps()).min(1 << 22));
        }
        self.link = LinkId::USB;
        self.phone.command(Command::OpenLink { link: self.link });
        self.phone.command(Command::Plug {
            what: PlugAt::new("pop-port", "usb-cable"),
            action: PlugAction::In,
        });
        self.take();
    }

    /// Runs the phone for `steps`.
    fn run(&mut self, steps: u64) {
        let stop = self.phone.run(GuestDuration::Steps(steps));
        self.over = stop != RunStop::Budget || self.phone.steps() >= self.steps;
        self.take();
    }

    /// Takes what the phone's run gave: its bytes on the link, its lines, its checkpoints' screens.
    fn take(&mut self) {
        let mut events = Vec::new();
        self.phone.drain_events(&mut events);
        for e in &events {
            match e {
                Event::LinkBytes {
                    link,
                    to_phone,
                    step,
                    bytes,
                    ..
                } if *link == self.link => {
                    if !to_phone {
                        self.sent.extend(bytes);
                    }
                    let way = if *to_phone { ">>" } else { "<<" };
                    let name = if self.link == LinkId::USB { "USB" } else { "IR" };
                    self.text.push_str(&format!("{name:<4} {way} @{step} {bytes:02X?}\n"));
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

    /// The run's lines so far.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Runs the phone to the end of its script, or of its steps: the run's lines.
    #[must_use]
    pub fn finish(mut self) -> String {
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
            link: self.link,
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
