// SPDX-License-Identifier: MPL-2.0

//! The machine's speed natively, three ways over the same steps (to see where the desktop app's speed falls short of
//! `ngfxe run`'s): the session run in whole budgets as `ngfxe run` runs it (not interactive); the same session
//! interactive, as every window's is; and the web core's driver at full speed (the desktop core thread's slices) over a
//! host that keeps nothing. Each is timed from step `--from` to `--to`.
//!
//! ```text
//! cargo run --profile desktop -p ngfxe-app-driver --features native --example native_speed -- DIE [--from N] [--to N]
//! ```

#![allow(
    clippy::print_stdout,
    clippy::disallowed_methods,
    clippy::disallowed_types,
    clippy::large_stack_frames,
    reason = "a measurement on the host's clock, its output the point; its frames an unoptimised build's (a session's \
              options and inputs, a phone), on the main thread's megabyte"
)]

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    speed::main()
}

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
mod speed {
    use std::process::ExitCode;
    use std::time::Instant;

    use ngfxe_app_driver::driver::{FrameHeader, Given, Host, Job, Launch, Next, PageEvent, Persist, Phone};
    use ngfxe_app_model::command::PhoneCmd;
    use ngfxe_app_model::keymap::KeyMap;
    use ngfxe_app_model::options::BuzzerChoice;
    use ngfxe_app_proto::face::Face;
    use ngfxe_emu_proto::common::HostPath;
    use ngfxe_emu_proto::options::{ImageSource, SessionOptions};
    use ngfxe_emu_session::{GuestDuration, Session, SessionInputs};
    use ngfxe_hostlink::TcpEndpoint;

    /// A host that keeps nothing: the driver's own work alone.
    struct Null(Instant);

    impl Host for Null {
        fn wall_us(&self) -> u64 {
            u64::try_from(self.0.elapsed().as_micros()).unwrap_or(u64::MAX)
        }
        fn unix(&self) -> i64 {
            0
        }
        fn post(&mut self, _e: PageEvent) {}
        fn frame(&mut self, _header: &FrameHeader, _rgb: &[u8]) {}
        fn pcm(&mut self, _first: u64, _samples: &[i16], _side: &[i16]) {}
        fn audio_flush(&mut self) {}
        fn persist(&mut self, _p: &Persist<'_>) -> Result<Given, String> {
            Ok(Given::Kept)
        }
        fn job(&mut self, _job: Job) {}
        fn download(&mut self, _name: &str, _bytes: Vec<u8>) {}
        fn storage_waits(&self) -> bool {
            false
        }
    }

    fn options(die: &str, interactive: bool) -> SessionOptions {
        let mut o = SessionOptions::default();
        o.media.image = Some(ImageSource::Flash(HostPath(die.to_owned())));
        o.run.interactive = interactive;
        o
    }

    /// The die's bytes and the files the session reads beside it (the 6230's NAND), as `ngfxe run` reads them.
    fn inputs(die: &str, bytes: &[u8]) -> SessionInputs {
        let mut i = SessionInputs {
            image: Some(Ok(bytes.to_vec())),
            builtin_signatures: true,
            ..SessionInputs::default()
        };
        for (slot, at) in ngfxe_emu_session::open::media::media_beside(&options(die, false), &i) {
            i.media
                .push((slot, ngfxe_hostlink::frontend::inputs::file_beside(&at, None)));
        }
        i
    }

    /// Steps a second from `from` to `to`, running `step` until the machine passes `to`.
    fn timed(from: u64, to: u64, mut step: impl FnMut() -> u64) -> f64 {
        let mut t_from = None;
        loop {
            let n = step();
            if t_from.is_none() && n >= from {
                t_from = Some((n, Instant::now()));
            }
            if n >= to {
                let (n0, t0) = t_from.unwrap_or((n, Instant::now()));
                return (n - n0) as f64 / t0.elapsed().as_secs_f64().max(1e-9);
            }
        }
    }

    pub(super) fn main() -> ExitCode {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let Some(die) = args.first().cloned() else {
            println!("usage: native_speed DIE [--from N] [--to N]");
            return ExitCode::from(2);
        };
        let num = |name: &str, d: u64| {
            args.iter()
                .position(|a| a == name)
                .and_then(|i| args.get(i + 1))
                .and_then(|v| v.parse().ok())
                .unwrap_or(d)
        };
        let (from, to) = (num("--from", 100_000_000), num("--to", 600_000_000));
        let Ok(bytes) = std::fs::read(&die) else {
            println!("native_speed: cannot read {die}");
            return ExitCode::from(1);
        };
        for interactive in [false, true] {
            let Ok(mut s) = Session::open(options(&die, interactive), inputs(&die, &bytes)) else {
                println!("native_speed: the session did not open");
                return ExitCode::from(1);
            };
            let v = timed(from, to, || {
                let _ = s.run(GuestDuration::Steps(50_000_000));
                s.steps()
            });
            println!(
                "session.run, 50 M-step budgets, {}: {:.1} M steps/s",
                if interactive {
                    "interactive"
                } else {
                    "not interactive (ngfxe run)"
                },
                v / 1e6
            );
        }
        match driver(&die, &bytes, from, to) {
            Some(v) => println!(
                "the driver at full speed (the desktop core's slices, interactive): {:.1} M steps/s",
                v / 1e6
            ),
            None => {
                println!("native_speed: the driver's phone did not open");
                return ExitCode::from(1);
            }
        }
        ExitCode::SUCCESS
    }

    /// The web core's driver at full speed from `from` to `to`: steps a second (none when the phone did not open).
    #[inline(never)]
    fn driver(die: &str, bytes: &[u8], from: u64, to: u64) -> Option<f64> {
        let mut h = Null(Instant::now());
        let launch = Box::new(Launch {
            options: options(die, false),
            inputs: inputs(die, bytes),
            face: Face::default(),
            map: KeyMap::builtin(),
            dir: std::env::temp_dir().join("ngfxe_native_speed").display().to_string(),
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
            buzzer: BuzzerChoice::default(),
            ota: Vec::new(),
            mailbox: None,
            fast_start: None,
            ports: ngfxe_app_driver::driver::Ports::default(),
        });
        let mut p = Box::new(Phone::<TcpEndpoint>::open(*launch, &mut h).ok()?);
        p.command(PhoneCmd::FullSpeed(true), &mut h);
        Some(timed(from, to, || {
            let _ = matches!(p.step(&mut h), Next::Wait);
            p.session().steps()
        }))
    }
}
