// SPDX-License-Identifier: MPL-2.0

//! A phone's scene timed the way the desktop app runs it, beside the session alone, in one binary: the speed of each
//! guest second, its worst and median, the machine thread's CPU time and the process's (the compiler threads in it),
//! and the app's own work around the machine as the driver counts it (the sound, the frames, the status, the kept
//! state, the events) with the sound's gaps a listener would hear.
//!
//! ```text
//! cargo build --profile desktop -p ngfxe-app-driver --features native,tiku --example scene_speed
//! scene_speed DIE --steps N [--snapshot-in FILE] [--snapshot-out FILE] [--keys SPEC] [--plug STEP:CONNECTOR=ACCESSORY]
//!             [--call-in STEP:FROM] [--camera FILE|pattern] [--speed-on NAME]... [--speed-off NAME]...
//!             [--session | --paced] [--interactive] [--every N] [--no-kept] [--takes N] [--queue MS] [--floor MS]
//!             [--adaptive] [--hash] [--line] [--profile-in FILE] [--profile-out FILE]
//!             [--bare | --operator] [--screenshot FILE.png] [--day FILE.json] [--trace FILE.json] [--shots DIR]
//! ```
//!
//! The phone has the options the apps give a new phone, fitted to its board as the launcher fits them
//! (`PhoneOptions::default`): the operator's network with GPRS and the internet through this computer, pages served,
//! push-to-talk and direct connections. `--operator`: the internet through the operator only, as a page without a
//! gateway runs it. `--bare`: `ngfxe run`'s own options (no GPRS, no internet), the bench's. A held state loads only into
//! a phone of the options it was made with (its network's sections).
//!
//! - The driver at full speed (the default): the desktop core's `Phone` (an interactive session, its slices, the rewind
//!   ring, the kept state's writes every 10 s, the frames and the sound handed to a host that keeps nothing), as a
//!   person's phone runs at *Unlimited*.
//! - `--paced`: the same driver paced at real time, sleeping where it is ahead as the core thread does: the speed is
//!   at most real time, and the sound's gaps are what a listener of that phone would hear. `--queue MS` sets the sound's
//!   queue as the launcher's preference does (off, 400, 800, 1500 or 2000 ms: a sound after a silence plays once that
//!   much of it is queued); `--floor MS` what a key leaves queued of a held cushion (the target, 50 ms, unless set);
//!   `--adaptive` the queue adaptive: in step with the picture until a slowdown arms it, `--queue` long.
//! - `--session`: the session alone, run in 1 M-step budgets as `ngfxe run` runs it (`--interactive`: with the
//!   interactive cadences the apps' sessions have).
//!
//! The die's other media are read from the files beside it (a 6230's NAND), as the apps read them. `--keys` takes
//! `ngfxe run`'s spelling (steps from power-on); `--plug` and `--call-in` happen at their steps (`--plug` in the session
//! alone, for making a held state). `--speed-on` and `--speed-off` set the node's speed switches as the apps' flags do.
//! `--hash` prints the end's step and snapshot digest (the session alone's; the driver's, saved as the apps save one,
//! at the step its last slice ended), so two ways over the same steps can be shown to end the same; the session alone's
//! also one digest of all its sound and of each new screen with its step, and the sound's alone (two ways may end a budget
//! some hundred steps apart, and look at other screens then). `--screenshot`
//! keeps the screen at the end as a PNG (a pixel a pixel), so what a scene drew there (the heavy load's cells among it)
//! can be read.
//!
//! `--line` lends a processor of the phone's a line to a thread that shares nothing else with it, as a page's second
//! worker does, in place of a thread that shares its memory.
//!
//! `--profile-out` keeps the translators' profile at the end, as the apps keep it beside a phone, and `--profile-in` starts
//! from such a file, as the phone's next session does; without it every run starts its translators cold. With either the
//! translators' reports are printed at the end.
//!
//! The phone hears the built-in sounds, as it does in the apps: from `sounds/` beside the program, else the
//! repository's (`ngfxe_host::sounds`). Without them, or with `--silent`, a call's far end says nothing,
//! and the phone has less to decode; the `sounds` line names the folder.
//!
//! `--day FILE` takes the scene from a day's file (`tools/measure/ngfxe-bench/days`): its length, keys, calls and
//! camera. `--trace FILE` keeps what the driver counted, for the day's judge (`tools/measure/ngfxe-bench/js/day.mjs`):
//! the timeline's rows, the sound's gaps, each key's wall time, each frame's and each sound's onset. `--shots DIR`
//! keeps the screen at each step of the day's `shots` as `DIR/STEP.png`.

#![allow(
    clippy::print_stdout,
    clippy::disallowed_methods,
    clippy::disallowed_types,
    clippy::large_stack_frames,
    clippy::too_many_lines,
    reason = "a measurement on the host's clock, its output the point; its frames a session's options and inputs, a \
              phone, on the main thread's megabyte"
)]

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    scene::main()
}

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
mod scene {
    use std::process::ExitCode;
    use std::time::{Duration, Instant};

    use ngfxe_app_driver::driver::{FrameHeader, Given, Host, Job, Launch, Next, PageEvent, Persist, Phone};
    use ngfxe_app_model::command::{PhoneCmd, PhoneState};
    use ngfxe_app_model::keymap::KeyMap;
    use ngfxe_app_model::options::BuzzerChoice;
    use ngfxe_app_proto::face::Face;
    use ngfxe_app_proto::protocol::{AudioGap, CoreStats, TraceRow};
    use ngfxe_app_proto::status::{CallView, NetView};
    use ngfxe_digest::hash::{HexDigits, Sha256};
    use ngfxe_emu_proto::api::{Command, Event};
    use ngfxe_emu_proto::common::{HostPath, PlugAction, PlugAt};
    use ngfxe_emu_proto::options::{DspChoice, ImageSource, NetHost, NetHostEvent, SessionOptions};
    use ngfxe_emu_proto::payload::SoundAnswer;
    use ngfxe_emu_session::surface::{Inspection, names};
    use ngfxe_emu_session::{GuestDuration, RunStop, Session, SessionInputs};
    use ngfxe_host::sounds::Sounds;
    use ngfxe_hostlink::TcpEndpoint;
    use ngfxe_testkit::cpu;

    /// A guest second, steps.
    const SECOND: u64 = 26_000_000;

    /// How the scene runs.
    #[derive(Copy, Clone, PartialEq, Eq)]
    enum Way {
        /// The driver at full speed.
        Full,
        /// The driver paced at real time.
        Paced,
        /// The session alone.
        Alone,
    }

    /// The command line.
    struct Args {
        die: String,
        steps: u64,
        snap_in: Option<String>,
        snap_out: Option<String>,
        keys: Option<String>,
        plugs: Vec<(u64, String, String)>,
        calls: Vec<(u64, String)>,
        camera: Option<String>,
        speed: Vec<(String, bool)>,
        way: Way,
        interactive: bool,
        every: u64,
        kept: bool,
        takes: usize,
        queue: u32,
        /// What a key leaves queued of a held cushion, milliseconds (`--floor`; the target by default).
        floor: u32,
        /// The queue adaptive (`--adaptive`): in step until a slowdown arms it.
        adaptive: bool,
        hash: bool,
        line: bool,
        /// The translators' profile to start from (`--profile-in`), and where the end's is kept (`--profile-out`).
        profile_in: Option<String>,
        profile_out: Option<String>,
        /// Where the end's screen is kept.
        shot: Option<String>,
        /// Where the driver's counts are kept (`--trace`).
        trace: Option<String>,
        /// The folder of the day's screens (`--shots`) and the steps they are kept at, ascending.
        shots: Option<String>,
        shot_at: Vec<u64>,
        /// The scene is a day's: it ends with the phone running.
        day: bool,
        /// The options a phone opens with.
        options: Opened,
        /// No built-in sounds (`--silent`).
        silent: bool,
    }

    /// The options a phone opens with.
    #[derive(Copy, Clone, PartialEq, Eq)]
    enum Opened {
        /// A new phone's in the apps.
        App,
        /// A new phone's in a page without a gateway: the internet through the operator only.
        Operator,
        /// `ngfxe run`'s own.
        Bare,
    }

    impl Opened {
        /// The options in the way line's words.
        fn said(self) -> &'static str {
            match self {
                Opened::App => "a new phone's options (GPRS, the internet through this computer)",
                Opened::Operator => "a new phone's options, the internet through the operator only",
                Opened::Bare => "ngfxe run's options (no GPRS, no internet)",
            }
        }
    }

    fn count(s: &str) -> Option<u64> {
        let (n, m) = match s.as_bytes().last()? {
            b'M' => (&s[..s.len() - 1], 1_000_000.0),
            b'G' => (&s[..s.len() - 1], 1_000_000_000.0),
            b'k' => (&s[..s.len() - 1], 1_000.0),
            _ => (s, 1.0),
        };
        let v: f64 = n.parse().ok()?;
        Some((v * m) as u64)
    }

    fn args() -> Result<Args, String> {
        let v: Vec<String> = std::env::args().skip(1).collect();
        let mut a = Args {
            die: String::new(),
            steps: 0,
            snap_in: None,
            snap_out: None,
            keys: None,
            plugs: Vec::new(),
            calls: Vec::new(),
            camera: None,
            speed: Vec::new(),
            way: Way::Full,
            interactive: false,
            every: SECOND,
            kept: true,
            takes: 0,
            queue: 0,
            floor: ngfxe_app_proto::protocol::sound_ring::KEY_FLOOR_MS,
            adaptive: false,
            hash: false,
            line: false,
            profile_in: None,
            profile_out: None,
            shot: None,
            trace: None,
            shots: None,
            shot_at: Vec::new(),
            day: false,
            options: Opened::App,
            silent: false,
        };
        let mut i = 0;
        while i < v.len() {
            let k = v[i].as_str();
            let mut val = || {
                i += 1;
                v.get(i).cloned().ok_or_else(|| format!("{k} wants a value"))
            };
            match k {
                "--steps" => a.steps = count(&val()?).ok_or("--steps: a count")?,
                "--every" => a.every = count(&val()?).ok_or("--every: a count")?,
                "--snapshot-in" => a.snap_in = Some(val()?),
                "--snapshot-out" => a.snap_out = Some(val()?),
                "--keys" => a.keys = Some(val()?),
                "--camera" => a.camera = Some(val()?),
                "--takes" => a.takes = val()?.parse().map_err(|_| "--takes: a number")?,
                "--queue" => a.queue = val()?.parse().map_err(|_| "--queue: milliseconds")?,
                "--floor" => a.floor = val()?.parse().map_err(|_| "--floor: milliseconds")?,
                "--adaptive" => a.adaptive = true,
                "--silent" => a.silent = true,
                "--plug" => {
                    let s = val()?;
                    let (at, what) = s.split_once(':').ok_or("--plug STEP:CONNECTOR=ACCESSORY")?;
                    let (c, acc) = what.split_once('=').ok_or("--plug STEP:CONNECTOR=ACCESSORY")?;
                    a.plugs
                        .push((count(at).ok_or("--plug: a step")?, c.to_owned(), acc.to_owned()));
                }
                "--call-in" => {
                    let s = val()?;
                    let (at, from) = s.split_once(':').ok_or("--call-in STEP:FROM")?;
                    a.calls.push((count(at).ok_or("--call-in: a step")?, from.to_owned()));
                }
                "--speed-on" => a.speed.push((val()?, true)),
                "--speed-off" => a.speed.push((val()?, false)),
                "--session" => a.way = Way::Alone,
                "--paced" => a.way = Way::Paced,
                "--interactive" => a.interactive = true,
                "--no-kept" => a.kept = false,
                "--hash" => a.hash = true,
                "--line" => a.line = true,
                "--profile-in" => a.profile_in = Some(val()?),
                "--profile-out" => a.profile_out = Some(val()?),
                "--screenshot" => a.shot = Some(val()?),
                "--day" => day(&val()?, &mut a)?,
                "--trace" => a.trace = Some(val()?),
                "--shots" => a.shots = Some(val()?),
                "--bare" => a.options = Opened::Bare,
                "--operator" => a.options = Opened::Operator,
                _ if a.die.is_empty() && !k.starts_with("--") => a.die = k.to_owned(),
                _ => return Err(format!("unknown argument {k}")),
            }
            i += 1;
        }
        if a.die.is_empty() || a.steps == 0 {
            return Err(String::from(
                "usage: scene_speed DIE --steps N [options] (see the source's head)",
            ));
        }
        if a.way != Way::Alone && !a.plugs.is_empty() {
            return Err(String::from("--plug: with --session only (a held state's making)"));
        }
        Ok(a)
    }

    /// A day's file into the arguments: its steps, keys, calls, camera and the steps its screens are kept at.
    fn day(path: &str, a: &mut Args) -> Result<(), String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
        let v: serde_json::Value = serde_json::from_str(&text).map_err(|e| format!("{path}: {e}"))?;
        let at = |x: &serde_json::Value| x.as_u64().or_else(|| x.as_str().and_then(count));
        a.steps = at(&v["steps"]).ok_or_else(|| format!("{path}: no steps"))?;
        a.keys = v["keys"].as_str().map(str::to_owned);
        a.camera = v["camera"].as_str().map(str::to_owned);
        for c in v["calls"].as_array().into_iter().flatten() {
            let (Some(step), Some(from)) = (at(&c["at"]), c["from"].as_str()) else {
                return Err(format!("{path}: a call wants `at` and `from`"));
            };
            a.calls.push((step, from.to_owned()));
        }
        a.shot_at = v["shots"].as_array().into_iter().flatten().filter_map(at).collect();
        a.shot_at.sort_unstable();
        a.day = true;
        Ok(())
    }

    /// The built-in sounds of this computer's files, and the answers made for the next slice.
    struct SoundsHere {
        folder: Option<Sounds>,
        ready: Vec<SoundAnswer>,
    }

    impl SoundsHere {
        /// The folder, unless the scene is silent, and the line that says so.
        fn find(silent: bool) -> SoundsHere {
            let folder = if silent { None } else { Sounds::find(None) };
            match &folder {
                Some(f) => println!("sounds    from {}", f.dir().display()),
                None => println!("sounds    none: a call's far end is silent"),
            }
            SoundsHere {
                folder,
                ready: Vec::new(),
            }
        }

        /// The machine's want `sha256`, its answer made ready.
        fn ask(&mut self, sha256: [u8; 32]) -> Result<(), String> {
            let folder = self.folder.as_mut().ok_or_else(|| String::from("no built-in sounds"))?;
            let data = folder.answer(&sha256)?;
            self.ready
                .push(ngfxe_hostlink::frontend::inputs::sound_answer(sha256, data));
            Ok(())
        }
    }

    /// A host that keeps nothing, counting what the driver hands it and keeping its counters' reports.
    struct Counting {
        t0: Instant,
        frames: u64,
        /// Each frame handed, by the wall's microseconds; each loud sound after a quiet stretch, likewise.
        frame_at: Vec<u64>,
        loud_at: Vec<u64>,
        quiet: u64,
        pcm: u64,
        posts: u64,
        stats: Option<Box<CoreStats>>,
        state: PhoneState,
        /// What the phone showed last: on, its place on the network, its call.
        seen: Option<(bool, NetView, CallView)>,
        /// The timeline's rows, each once by its end.
        rows: Vec<TraceRow>,
        gaps: Vec<AudioGap>,
        persists: u64,
        /// The snapshots the driver handed (`--hash`).
        snaps: Vec<Vec<u8>>,
        sounds: SoundsHere,
    }

    impl Host for Counting {
        fn wall_us(&self) -> u64 {
            u64::try_from(self.t0.elapsed().as_micros()).unwrap_or(u64::MAX)
        }
        fn unix(&self) -> i64 {
            0
        }
        fn post(&mut self, e: PageEvent) {
            self.posts += 1;
            // a phone that reset itself, stopped or went off stands still in what follows: a time of it says nothing
            match &e {
                PageEvent::Status(s) => {
                    let now = (s.powered, s.net, s.call);
                    if self.seen != Some(now) {
                        println!(
                            "phone     at {}: powered {}, {:?}, {:?}",
                            s.steps, s.powered, s.net, s.call
                        );
                        self.seen = Some(now);
                    }
                }
                PageEvent::State { state } if *state != self.state => {
                    println!("state     {state:?}");
                    self.state = state.clone();
                }
                PageEvent::Log { lines } => {
                    for l in lines {
                        println!("phone     {l}");
                    }
                }
                _ => {}
            }
            if let PageEvent::Stats(s) = e {
                // each gap once, by its start
                let last = self.gaps.last().map_or(0, |g| g.t);
                for g in &s.gaps {
                    if g.t > last || self.gaps.is_empty() {
                        self.gaps.push(*g);
                    }
                }
                let last = self.rows.last().map_or(0, |r| r.t);
                self.rows.extend(s.rows.iter().filter(|r| r.t > last));
                self.stats = Some(s);
            }
        }
        fn frame(&mut self, _header: &FrameHeader, _rgb: &[u8]) {
            self.frames += 1;
            let t = self.wall_us();
            self.frame_at.push(t);
        }
        fn pcm(&mut self, _first: u64, samples: &[i16], _side: &[i16]) {
            self.pcm += samples.len() as u64;
            // a sound's onset: a loud sample after at least 100 ms of quiet ones
            for &x in samples {
                if x.unsigned_abs() >= ngfxe_app_proto::protocol::sound_ring::QUIET {
                    if self.quiet >= 1_600 {
                        let t = self.wall_us();
                        self.loud_at.push(t);
                    }
                    self.quiet = 0;
                } else {
                    self.quiet = self.quiet.saturating_add(1);
                }
            }
        }
        fn audio_flush(&mut self) {}
        fn persist(&mut self, _p: &Persist<'_>) -> Result<Given, String> {
            self.persists += 1;
            Ok(Given::Kept)
        }
        fn job(&mut self, _job: Job) {}
        fn download(&mut self, name: &str, bytes: Vec<u8>) {
            if name.starts_with("snap") {
                self.snaps.push(bytes);
            }
        }
        fn storage_waits(&self) -> bool {
            false
        }
        fn sounds_given(&self) -> bool {
            self.sounds.folder.is_some()
        }
        fn sound(&mut self, sha256: [u8; 32]) -> Result<(), String> {
            self.sounds.ask(sha256)
        }
        fn sound_answers(&mut self, out: &mut Vec<SoundAnswer>) {
            out.append(&mut self.sounds.ready);
        }
    }

    /// The options and inputs of a phone opened as the apps open one: a new phone's options fitted to its board (or
    /// `ngfxe run`'s with `--bare`), the die and what lies beside it, LLE mode, the compiler threads placed as the
    /// frontends place them, the built-in landmarks, the scene's keys, calls and camera, a held state, the speed switches.
    fn opened(a: &Args, die: &[u8]) -> Result<(SessionOptions, SessionInputs), String> {
        let mut o = SessionOptions::default();
        if a.options != Opened::Bare {
            // the launcher's way (`ngfxe_app_shell::launch::plan`): the image's board, the options fitted to it, applied
            let mut img = ngfxe_app_shell::image::PhoneImage::at(std::path::Path::new(&a.die));
            ngfxe_app_shell::image::identify_file(&mut img, die);
            let traits = img.machine.as_ref().map(|m| m.traits).unwrap_or_default();
            let mut new = ngfxe_app_model::options::PhoneOptions::default();
            if a.options == Opened::Operator {
                new.internet_host = false;
            }
            let (fitted, _left_out) = new.fitted(traits);
            fitted.apply(&mut o, traits);
        }
        o.media.image = Some(ImageSource::Flash(HostPath(a.die.clone())));
        o.machine.dsp = DspChoice::Lle;
        o.run.interactive = a.interactive;
        o.scripts.keys.clone_from(&a.keys);
        o.camera.scene.clone_from(&a.camera);
        for (at, from) in &a.calls {
            o.net.host.push(NetHostEvent {
                at: *at,
                what: NetHost::Call { from: from.clone() },
            });
        }
        if let Some(s) = &a.snap_in {
            o.snapshots.restore = Some(HostPath(s.clone()));
        }
        let placement = ngfxe_host::placement::Policy::from_env()
            .ok()
            .flatten()
            .unwrap_or_default();
        let mut i = ngfxe_hostlink::frontend::inputs::host_side(&o, 0, placement);
        i.image = Some(Ok(die.to_vec()));
        for (slot, path) in ngfxe_emu_session::open::media::media_beside(&o, &i) {
            let most = ngfxe_emu_session::open::media::longest(&slot.0, ngfxe_app_shell::image::STAGE_MAX);
            i.media
                .push((slot, ngfxe_hostlink::frontend::inputs::file_beside(&path, Some(most))));
        }
        i.builtin_signatures = true;
        if let Some(s) = &a.snap_in {
            i.restore = Some(Ok(std::fs::read(s).map_err(|e| format!("{s}: {e}"))?));
        }
        if let Some(p) = &a.profile_in {
            let b = std::fs::read(p).map_err(|e| format!("{p}: {e}"))?;
            println!("profile   {} from {p}", counted(&b));
            i.dsp_xlat_profile = Some(b);
        }
        #[cfg(feature = "wd2")]
        if let Some(core) = i.core.clone().filter(|_| a.line) {
            i.line = Some(ngfxe_emu_session::line::Lines::new(move || {
                Some(ngfxe_emu_session::second::line(&core))
            }));
        }
        ngfxe_app_driver::switches::apply(&mut i, true, &a.speed);
        Ok((o, i))
    }

    /// A profile in words: its entries and bytes.
    fn counted(b: &[u8]) -> String {
        match ngfxe_app_shell::dsp::profile_entries(b) {
            Some(n) => format!("{n} entries, {} bytes", b.len()),
            None => format!("no profile, {} bytes", b.len()),
        }
    }

    /// The translators' profile of `s` kept (`--profile-out`), and what they report of their work.
    fn keep_profile(s: &Session, a: &Args) -> Result<(), String> {
        if a.profile_in.is_none() && a.profile_out.is_none() {
            return Ok(());
        }
        for name in [names::XLAT_REPORT, names::MCU_XLAT_REPORT] {
            for (at, i) in s.inspect_all(name) {
                if let Inspection::Text(t) = i {
                    println!("{at}: {}", t.trim_end());
                }
            }
        }
        let Some(p) = &a.profile_out else { return Ok(()) };
        let b = s
            .inspect_first(names::XLAT_PROFILE, |i| match i {
                Inspection::Bytes(b) => Some(b),
                _ => None,
            })
            .ok_or("--profile-out: no translator here keeps a profile")?;
        std::fs::write(p, &b).map_err(|e| format!("{p}: {e}"))?;
        println!("profile   {} to {p}", counted(&b));
        Ok(())
    }

    /// The speed meter: a line each `every` steps and the windows kept for the summary.
    struct Meter {
        every: u64,
        next: u64,
        s0: u64,
        t0: Instant,
        th0: u64,
        p0: u64,
        sl: u64,
        tl: Instant,
        thl: u64,
        pl: u64,
        /// Each window's guest seconds a wall second.
        rates: Vec<f64>,
    }

    impl Meter {
        fn new(every: u64, steps: u64) -> Meter {
            let (t, th, p) = (
                Instant::now(),
                cpu::thread_cpu_ns().unwrap_or(0),
                cpu::process_cpu_ns().unwrap_or(0),
            );
            Meter {
                every,
                next: steps + every,
                s0: steps,
                t0: t,
                th0: th,
                p0: p,
                sl: steps,
                tl: t,
                thl: th,
                pl: p,
                rates: Vec::new(),
            }
        }

        /// A window's line when the machine passed the next mark.
        fn look(&mut self, steps: u64) {
            if steps < self.next {
                return;
            }
            let (t, th, p) = (
                Instant::now(),
                cpu::thread_cpu_ns().unwrap_or(0),
                cpu::process_cpu_ns().unwrap_or(0),
            );
            let ds = (steps - self.sl) as f64;
            let w = t.duration_since(self.tl).as_secs_f64().max(1e-9);
            let gs = ds / SECOND as f64;
            let rate = gs / w;
            self.rates.push(rate);
            println!(
                "window    {:>11}..{:<11} {:.3} gs in {:.3} s: {:.3}x real time, the machine's thread {:.3} s, the process {:.3} s of CPU",
                self.sl,
                steps,
                gs,
                w,
                rate,
                th.saturating_sub(self.thl) as f64 / 1e9,
                p.saturating_sub(self.pl) as f64 / 1e9
            );
            self.sl = steps;
            self.tl = t;
            self.thl = th;
            self.pl = p;
            while self.next <= steps {
                self.next += self.every;
            }
        }

        fn end(&self, steps: u64) {
            let (t, th, p) = (
                Instant::now(),
                cpu::thread_cpu_ns().unwrap_or(0),
                cpu::process_cpu_ns().unwrap_or(0),
            );
            let gs = (steps - self.s0) as f64 / SECOND as f64;
            let w = t.duration_since(self.t0).as_secs_f64().max(1e-9);
            let mut r = self.rates.clone();
            r.sort_by(f64::total_cmp);
            let median = if r.is_empty() { 0.0 } else { r[r.len() / 2] };
            let worst = r.first().copied().unwrap_or(0.0);
            println!(
                "speed     the run, {} steps ({gs:.3} gs) in {w:.3} s: {:.3}x real time ({:.2} M/s of wall time); windows {}: median {median:.3}x, worst {worst:.3}x",
                steps - self.s0,
                gs / w,
                (steps - self.s0) as f64 / w / 1e6,
                r.len()
            );
            println!(
                "cpu       the machine's thread {:.3} s, the process {:.3} s ({:.3}x real time by the thread's CPU)",
                th.saturating_sub(self.th0) as f64 / 1e9,
                p.saturating_sub(self.p0) as f64 / 1e9,
                gs / (th.saturating_sub(self.th0) as f64 / 1e9).max(1e-9)
            );
        }
    }

    pub(super) fn main() -> ExitCode {
        let a = match args() {
            Ok(a) => a,
            Err(e) => {
                println!("scene_speed: {e}");
                return ExitCode::from(2);
            }
        };
        let die = match std::fs::read(&a.die) {
            Ok(b) => b,
            Err(e) => {
                println!("scene_speed: {}: {e}", a.die);
                return ExitCode::from(1);
            }
        };
        let r = match a.way {
            Way::Alone => alone(&a, &die),
            Way::Full | Way::Paced => driven(&a, &die),
        };
        match r {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                println!("scene_speed: {e}");
                ExitCode::from(1)
            }
        }
    }

    /// The session alone, in 1 M-step budgets, its plugs at their steps.
    fn alone(a: &Args, die: &[u8]) -> Result<(), String> {
        let (o, mut i) = opened(a, die)?;
        let mut sounds = SoundsHere::find(a.silent);
        i.sounds = sounds.folder.is_some();
        let mut s = Session::open(o, i).map_err(|e| {
            let mut l: Vec<String> = e.printed.iter().map(|l| l.text.clone()).collect();
            l.extend(e.lines.iter().cloned());
            l.join("\n")
        })?;
        let start = s.steps();
        let until = start + a.steps;
        let mut plugs: Vec<(u64, String, String)> = a.plugs.clone();
        plugs.sort_by_key(|p| p.0);
        let mut plugs = plugs.into_iter().peekable();
        let mut m = Meter::new(a.every, start);
        let (mut out, mut heard) = (Sha256::new(), Sha256::new());
        let (mut samples, mut screens, mut shown) = (0u64, 0u64, None);
        let mut events = Vec::new();
        println!(
            "way       the session alone{}, from step {start}; {}",
            if a.interactive { ", interactive" } else { "" },
            a.options.said()
        );
        while s.steps() < until {
            while let Some(p) = plugs.peek()
                && p.0 <= s.steps()
            {
                let (_, c, acc) = plugs.next().unwrap_or_default();
                s.command(Command::Plug {
                    what: PlugAt::new(&c, &acc),
                    action: PlugAction::In,
                });
            }
            let to = plugs.peek().map_or(until, |p| p.0.min(until)).max(s.steps() + 1);
            let n = (to - s.steps()).min(1_000_000);
            let stop = s.run(GuestDuration::Steps(n));
            events.clear();
            s.drain_events(&mut events);
            let mut pcm = Vec::new();
            s.drain_audio(&mut pcm);
            if a.hash {
                samples += pcm.len() as u64;
                for x in pcm.iter().map(|x| x.to_le_bytes()) {
                    out.update(&x);
                    heard.update(&x);
                }
                if let Some(f) = s.frames().first().filter(|f| shown != Some(f.generation)) {
                    shown = Some(f.generation);
                    screens += 1;
                    out.update(&s.steps().to_le_bytes());
                    out.update(f.rgb);
                }
            }
            // the sounds the machine asked for, heard from the next budget on
            for e in &events {
                if let Event::SoundRequest { sha256 } = e
                    && sounds.folder.is_some()
                {
                    sounds.ask(*sha256)?;
                }
            }
            for x in sounds.ready.drain(..) {
                s.command(Command::SoundAnswer(Box::new(x)));
            }
            m.look(s.steps());
            match stop {
                RunStop::Budget | RunStop::Paused | RunStop::Need(_) => {}
                RunStop::Off => {
                    println!("stop      the phone is off at {}", s.steps());
                    break;
                }
                RunStop::Ended(why) => {
                    println!("stop      ended at {}: {why:?}", s.steps());
                    break;
                }
                RunStop::Broken(why) => return Err(format!("broken at {}: {why}", s.steps())),
            }
        }
        m.end(s.steps());
        shoot(&s, a.shot.as_deref())?;
        if a.hash || a.snap_out.is_some() {
            s.command(Command::SaveSnapshot);
            events.clear();
            s.drain_events(&mut events);
            let taken = events.iter().find_map(|e| match e {
                Event::Snapshot(t) => Some(t.bytes.clone()),
                _ => None,
            });
            let Some(bytes) = taken else {
                return Err(String::from("no snapshot taken"));
            };
            if a.hash {
                println!(
                    "end       step {}, snapshot {}",
                    s.steps(),
                    ngfxe_digest::hash::sha256_hex(&bytes)
                );
                println!(
                    "output    {samples} sound sample(s) and {screens} screen(s) as they came, {}",
                    HexDigits::<64>::of(&out.finalize())
                );
                println!("heard     {}", HexDigits::<64>::of(&heard.finalize()));
            }
            if let Some(p) = &a.snap_out {
                std::fs::write(p, &bytes).map_err(|e| format!("{p}: {e}"))?;
                println!("snapshot  {} bytes to {p}", bytes.len());
            }
        }
        keep_profile(&s, a)?;
        Ok(())
    }

    /// The desktop core's driver over the scene, at full speed or paced.
    fn driven(a: &Args, die: &[u8]) -> Result<(), String> {
        let (o, i) = opened(a, die)?;
        let dir = std::env::temp_dir().join(format!("ngfxe_scene_speed_{}", std::process::id()));
        let _ = std::fs::create_dir_all(dir.join("snapshots"));
        let d = dir.display().to_string().replace('\\', "/");
        let mut h = Counting {
            t0: Instant::now(),
            frames: 0,
            frame_at: Vec::new(),
            loud_at: Vec::new(),
            quiet: u64::MAX / 2,
            pcm: 0,
            posts: 0,
            state: PhoneState::default(),
            seen: None,
            stats: None,
            rows: Vec::new(),
            gaps: Vec::new(),
            persists: 0,
            snaps: Vec::new(),
            sounds: SoundsHere::find(a.silent),
        };
        let launch = Box::new(Launch {
            options: o,
            inputs: i,
            face: Face::default(),
            map: KeyMap::builtin(),
            dir: d.clone(),
            keep: a.kept.then(|| (format!("{d}/die.nor"), format!("{d}/rtc.txt"))),
            as_kept: true,
            replay: None,
            snapshots: Vec::new(),
            sound: true,
            keep_live: false,
            xlat_profiles: Vec::new(),
            // no translators' store: every run starts its translators cold, as a new phone's first session
            xlat_store: None,
            moment: None,
            plugs: Vec::new(),
            sensors: Vec::new(),
            left: None,
            takes: Vec::new(),
            sounds_kept: a.takes,
            buzzer: BuzzerChoice::default(),
            ota: Vec::new(),
            mailbox: None,
            fast_start: None,
            ports: ngfxe_app_driver::driver::Ports::default(),
        });
        let mut p = Box::new(Phone::<TcpEndpoint>::open(*launch, &mut h).map_err(|e| e.lines.join("\n"))?);
        if a.way == Way::Full {
            p.command(PhoneCmd::FullSpeed(true), &mut h);
        }
        if a.queue != 0 {
            p.audio_queue(a.queue);
        }
        p.audio_floor(a.floor);
        p.audio_adaptive(a.adaptive);
        let start = p.session().steps();
        let until = start + a.steps;
        println!(
            "way       the driver {}, from step {start}; {}",
            if a.way == Way::Full {
                "at full speed"
            } else {
                "paced at real time"
            },
            a.options.said()
        );
        let mut m = Meter::new(a.every, start);
        let mut slept = Duration::ZERO;
        // the scene's keys by their steps, and the wall's time at the end of the slice that reached each
        let mut keys: Vec<u64> = a
            .keys
            .iter()
            .flat_map(|k| k.split(','))
            .filter_map(|k| k.split(':').next().and_then(count))
            .filter(|&k| k > start)
            .collect();
        keys.sort_unstable();
        let mut key_at: Vec<u64> = Vec::new();
        if let Some(dir) = &a.shots {
            std::fs::create_dir_all(dir).map_err(|e| format!("{dir}: {e}"))?;
        }
        let mut shots = a.shot_at.iter().copied().filter(|&s| s > start).peekable();
        // the sound behind the picture while sound plays: its wall-weighted sum, the most, and the sound's wall time
        let (mut lag_sum, mut lag_most, mut sounding, mut looked) = (0.0f64, 0u64, 0u64, h.wall_us());
        loop {
            let next = p.step(&mut h);
            let n = p.session().steps();
            m.look(n);
            let w = h.wall_us();
            if let Some(lag) = p.sound_lag_us(&h) {
                let dt = w.saturating_sub(looked);
                lag_sum += lag as f64 * dt as f64;
                lag_most = lag_most.max(lag);
                sounding += dt;
            }
            looked = w;
            while key_at.len() < keys.len() && keys[key_at.len()] <= n {
                key_at.push(h.wall_us());
                // the machine pressed it from the script: the sound hears it as the apps' rings hear a person's key
                p.scripted_key(&mut h);
            }
            if let Some(dir) = &a.shots {
                while shots.next_if(|&s| s <= n).is_some() {
                    shoot(p.session(), Some(&format!("{dir}/{n:011}.png")))?;
                }
            }
            if n >= until {
                break;
            }
            match next {
                Next::Yield => {}
                Next::Sleep(us) => {
                    let d = Duration::from_micros(us);
                    std::thread::sleep(d);
                    slept += d;
                }
                Next::Wait => {
                    println!("stop      the driver waits at {n}");
                    break;
                }
            }
        }
        let end = p.session().steps();
        m.end(end);
        keep_profile(p.session(), a)?;
        let on = h.state == PhoneState::Running && h.seen.is_none_or(|(on, ..)| on);
        if a.hash {
            p.command(PhoneCmd::SaveSnapshot, &mut h);
        }
        p.command(PhoneCmd::Persist, &mut h);
        let _ = p.step(&mut h);
        if a.hash {
            // the save was taken where the last slice ended; the step after it only handed it over
            let bytes = h.snaps.last().ok_or("no snapshot handed")?;
            println!(
                "end       step {end}, snapshot {}",
                ngfxe_digest::hash::sha256_hex(bytes)
            );
        }
        println!(
            "offset    the sound behind the picture while it plays: mean {:.0} ms, at most {:.0} ms, over {:.1} s of sound",
            if sounding > 0 {
                lag_sum / sounding as f64 / 1_000.0
            } else {
                0.0
            },
            lag_most as f64 / 1_000.0,
            sounding as f64 / 1e6
        );
        let k = p.key_stats();
        println!(
            "keyq      {} keys, {} with a cushion held; within 2 s after a key: {} runs dry, {} trims",
            k.keys, k.held, k.dry_after, k.trims_after
        );
        println!(
            "app       frames handed {}, sound samples {} ({:.2} s at 16 kHz), posts {}, kept-state writes {}, slept {:.3} s",
            h.frames,
            h.pcm,
            h.pcm as f64 / 16_000.0,
            h.posts,
            h.persists,
            slept.as_secs_f64()
        );
        if let Some(s) = &h.stats {
            let q = &s.parts;
            println!(
                "parts     run {:.3} s; around it: sound {:.3} s ({} hand-ons), events {:.3} s, frame {:.3} s (drawing {:.3} s), status {:.3} s ({} posts), kept state {:.3} s; the steps whole {:.3} s",
                s.run_us as f64 / 1e6,
                q.audio_us as f64 / 1e6,
                q.audio_posts,
                q.events_us as f64 / 1e6,
                q.frame_us as f64 / 1e6,
                q.draw_us as f64 / 1e6,
                q.status_us as f64 / 1e6,
                q.status_posts,
                q.persist_us as f64 / 1e6,
                q.step_us as f64 / 1e6
            );
            println!(
                "driver    slices {}, frames made {}, sent {}, re-anchors {}, persists {} ({} blocks, longest {:.1} ms)",
                s.driver.slices,
                s.driver.frames_made,
                s.driver.frames_sent,
                s.driver.reanchors,
                s.persists,
                s.blocks,
                s.persist_max_us as f64 / 1e3
            );
        }
        if let Some(path) = &a.trace {
            let v = serde_json::json!({
                "start": start,
                "end": end,
                "rows": h.rows,
                "gaps": h.gaps,
                "keys": keys.iter().zip(&key_at).map(|(s, t)| [*s, *t]).collect::<Vec<_>>(),
                "frames": h.frame_at,
                "onsets": h.loud_at,
            });
            std::fs::write(path, v.to_string()).map_err(|e| format!("{path}: {e}"))?;
            println!("trace     {path}: {} rows", h.rows.len());
        }
        let gap = |k: u8| {
            let g: Vec<&AudioGap> = h.gaps.iter().filter(|g| g.kind == k).collect();
            (g.len(), g.iter().map(|g| u64::from(g.len)).sum::<u64>() as f64 / 1e3)
        };
        let (dry, dry_ms) = gap(AudioGap::MODEL_RAN_DRY);
        let (trim, trim_ms) = gap(AudioGap::MODEL_TRIM);
        let (wait, wait_ms) = gap(AudioGap::MODEL_QUEUE_WAIT);
        println!(
            "gaps      the sound ran dry {dry} times ({dry_ms:.0} ms), trimmed {trim} times ({trim_ms:.0} ms); queued sounds waited {wait} times ({wait_ms:.0} ms)"
        );
        // each key to the next frame handed and the next sound's onset handed, wall milliseconds
        let after = |at: &[u64], k: u64| at.iter().find(|&&t| t >= k).map(|&t| (t - k) as f64 / 1e3);
        let spread = |mut v: Vec<f64>| {
            v.sort_by(f64::total_cmp);
            match v.len() {
                0 => String::from("none"),
                n => format!("median {:.1} ms, worst {:.1} ms ({n})", v[n / 2], v[n - 1]),
            }
        };
        let to_frame: Vec<f64> = key_at.iter().filter_map(|&k| after(&h.frame_at, k)).collect();
        let to_sound: Vec<f64> = key_at.iter().filter_map(|&k| after(&h.loud_at, k)).collect();
        println!(
            "keys      {} keys reached: to the next frame handed {}; to the next sound's onset handed {}",
            key_at.len(),
            spread(to_frame),
            spread(to_sound)
        );
        shoot(p.session(), a.shot.as_deref())?;
        let _ = std::fs::remove_dir_all(&dir);
        if a.day && !on {
            return Err(format!(
                "the phone is not running at the day's end: {:?}, {:?}",
                h.state, h.seen
            ));
        }
        Ok(())
    }

    /// The screen now as a PNG at `path`, a pixel a pixel.
    fn shoot(s: &Session, path: Option<&str>) -> Result<(), String> {
        let Some(path) = path else {
            return Ok(());
        };
        let f = s.frames().into_iter().next().ok_or("no screen to keep")?;
        let png = ngfxe_host::png::encode_rgb(f.rgb, u32::from(f.width), u32::from(f.height), 1)
            .ok_or("the screen could not be made a PNG")?;
        std::fs::write(path, png).map_err(|e| format!("{path}: {e}"))?;
        println!("screen    {path}");
        Ok(())
    }
}
