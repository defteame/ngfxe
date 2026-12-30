// SPDX-License-Identifier: MPL-2.0

//! A phone of two nodes timed (feature `upp-omap1`): its modem image and its engine's DiskOnChip opened as the session
//! opens them, its keys pressed at their times, and the counts of both nodes at each second of the phone's own time.
//! Nothing looks at the phone within a second. Native `phone` and the wasm module's `Phone` share it.

use core::fmt::Write as _;

use ngfxe_assembly::{AnyNode, Assembled, BasicRunner};
use ngfxe_emu_core::NodeId;
use ngfxe_emu_core::build::Spawner;
use ngfxe_emu_core::surface::Input;
use ngfxe_emu_machine::{InputEvent, InputFrom, RunStop};
use ngfxe_emu_proto::api::Event;
use ngfxe_emu_proto::common::{HostPath, MediaSlot};
use ngfxe_emu_proto::options::{DspChoice, ImageSource, SessionOptions};
use ngfxe_emu_session::{Session, SessionInputs};
use ngfxe_emu_state::{SectionSource, Visitor};
use ngfxe_node_omap1::mpu_xlat_setup::{MpuXlatMode, MpuXlatSetup};

/// The step clock's steps in a millisecond.
pub(crate) const MS: u64 = 26_000;

/// The names of [`Timed::counts`]' columns.
pub(crate) const COLUMNS: [&str; 19] = [
    "general",
    "plain batches",
    "plain steps",
    "dsp batches",
    "dsp steps",
    "sleep skips",
    "slept steps",
    "hand-offs",
    "runs beside",
    "link items",
    "insns",
    "eighths",
    "stall eighths",
    "reads",
    "writes",
    "irqs",
    "swis",
    "engine dsp insns",
    "loud samples",
];

/// The phone, its counts at the last second, and the room of its last copy.
pub(crate) struct Timed {
    a: Box<Assembled>,
    r: BasicRunner,
    was: [u64; 19],
    copy: Vec<u8>,
    /// The samples it played that are not near silence.
    loud: u64,
}

/// No sections beside the machine's own.
struct Alone;

impl SectionSource for Alone {
    fn visit_section(&mut self, _: usize, _: &mut dyn Visitor) {}
}

impl Timed {
    /// The phone of the modem image `nor` and the engine's DiskOnChip `nand`, with the memory card `card` in its slot,
    /// `keys` (`MS:NAME[:HOLD]`, by commas; `lid0` and `lid1`) queued. With the modem's clock `rtc` (its seconds and three
    /// alarm registers) `nor` is a kept phone's flash, started a minute after it was kept.
    pub(crate) fn open(
        nor: Vec<u8>,
        nand: Vec<u8>,
        card: Option<Vec<u8>>,
        rtc: &str,
        keys: &str,
        spawn: Option<Spawner>,
    ) -> Result<Timed, String> {
        // a processor core of its own is a thread too
        let core = spawn.clone();
        let mut o = SessionOptions::default();
        let path = HostPath(String::from("modem"));
        o.media.image = Some(if rtc.is_empty() {
            ImageSource::Firmware(path)
        } else {
            ImageSource::Flash(path)
        });
        let clock: Vec<u64> = rtc.split_whitespace().filter_map(|v| v.parse().ok()).collect();
        let clock = match clock[..] {
            [s, m, h, c] => Some(ngfxe_emu_proto::common::RtcState {
                seconds: s + 60,
                mar: m as u8,
                har: h as u8,
                cal: c as u8,
            }),
            [] => None,
            _ => return Err(format!("not a clock: {rtc}")),
        };
        o.run.interactive = true;
        o.machine.dsp = DspChoice::Lle;
        let media = [("ape.nand", Some(nand)), ("ape.mmc", card)];
        let given = |(slot, bytes): (&str, Option<Vec<u8>>)| Some((MediaSlot(String::from(slot)), Ok(bytes?)));
        let inputs = SessionInputs {
            image: Some(Ok(nor)),
            media: media.into_iter().filter_map(given).collect(),
            spawn,
            core,
            rtc: clock.map(|c| Ok(Some(c))),
            ..SessionInputs::default()
        };
        let mut s = Session::open(o, inputs).map_err(|e| format!("{:#?}", e.lines))?;
        let mut ev = Vec::new();
        s.drain_events(&mut ev);
        let mut a = s.into_assembled();
        for e in ev {
            if let Event::Diagnostic(d) = e {
                a.machine.nodes().first().ok_or("no node")?;
                #[cfg(not(target_arch = "wasm32"))]
                println!("          {}", d.line.text);
                #[cfg(target_arch = "wasm32")]
                let _ = d;
            }
        }
        let board = a.resolved.board;
        for one in keys.split([',', ' ']).filter(|k| !k.is_empty()) {
            let w: Vec<&str> = one.split(':').collect();
            let ([at, name], hold) = match w[..] {
                [at, name] => ([at, name], None),
                [at, name, hold] => ([at, name], Some(hold)),
                _ => return Err(format!("{one}: MS:NAME[:HOLD]")),
            };
            let ms = |v: &str| v.parse::<u64>().map(|n| n * MS).map_err(|e| format!("{one}: {e}"));
            let (at, hold) = (ms(at)?, hold.map_or(Ok(120 * MS), ms)?);
            let mut push = |at: u64, input: Input| {
                a.machine.push_input(InputEvent {
                    at,
                    node: NodeId(1),
                    input,
                    from: InputFrom::Script,
                    wake: None,
                });
            };
            if let Some(p) = name.strip_prefix("lid") {
                let position = p.parse().map_err(|e| format!("{one}: {e}"))?;
                push(
                    at,
                    Input::Switch {
                        id: ngfxe_node_omap1::keys::LID,
                        position,
                    },
                );
                continue;
            }
            // `penX.Y`: a touch on the display
            if let Some((x, y)) = name.strip_prefix("pen").and_then(|p| p.split_once('.')) {
                let n = |v: &str| v.parse::<u16>().map_err(|e| format!("{one}: {e}"));
                let (x, y) = (n(x)?, n(y)?);
                for (at, down) in [(at, true), (at + hold, false)] {
                    let surface = ngfxe_node_omap1::keys::GLASS;
                    push(
                        at,
                        Input::Pointer {
                            surface,
                            contact: 0,
                            x,
                            y,
                            down,
                        },
                    );
                }
                continue;
            }
            let id = board
                .keys
                .keys
                .iter()
                .position(|k| k.name == name)
                .ok_or(format!("no key {name}"))? as u16;
            // a key wired to the modem, as the power key is
            let to_modem = board.keys.keys[usize::from(id)].wires.iter().any(|w| w.0 == "cmt");
            for (at, down) in [(at, true), (at + hold, false)] {
                a.machine.push_input(InputEvent {
                    at,
                    node: NodeId(u8::from(!to_modem)),
                    input: Input::Key { id, down },
                    from: InputFrom::Script,
                    wake: None,
                });
            }
        }
        let mut t = Timed {
            a,
            r: BasicRunner {
                keep_pcm: true,
                ..BasicRunner::default()
            },
            was: [0; 19],
            copy: Vec::new(),
            loud: 0,
        };
        t.was = t.now();
        Ok(t)
    }

    /// Every access of the engine's MPU to a model ends its batch, also one that moved nothing: the same run, slower.
    #[cfg(not(target_arch = "wasm32"))]
    fn every_access(&mut self) {
        if let AnyNode::Omap1(e) = self.a.machine.node_mut(1) {
            e.fab_mut().quiet = false;
        }
    }

    /// The engine's MPU runs translated blocks (`on`), or translated and interpreted runs compared (`check`), or the
    /// interpreter alone (`off`). After it, by colons, the meetings before a block is made and the makings away at the
    /// most while one of a profile's is made ahead (`on:1024:0`, the node's own), and `full` for every run's start
    /// checked ([`MpuXlatSetup::quick`]).
    pub(crate) fn mpu_xlat(&mut self, mode: &str) -> Result<(), String> {
        let (mode, setup) =
            mpu_mode(mode).ok_or(format!("--mpu-xlat {mode}: on, off or check, then :HOT:AHEAD:full"))?;
        match self.a.machine.node_mut(1) {
            AnyNode::Omap1(e) => e.set_mpu_xlat(mode, setup),
            _ => Err(String::from("no engine")),
        }
    }

    /// Turns on the modem's speed switches `names`, by commas (`ngfxe_node_upp::surface::speed`), before the first step.
    pub(crate) fn modem(&mut self, names: &str) -> Result<(), String> {
        for name in names.split(',') {
            if !ngfxe_emu_core::PhoneIo::set_speed(self.a.machine.step_node_mut(), name, true) {
                return Err(format!("--modem {name}: no switch of the modem's"));
            }
        }
        Ok(())
    }

    /// What the modem's DSP on a core of its own did, as lines.
    pub(crate) fn modem_report(&self) -> Vec<String> {
        match self.a.machine.nodes().first() {
            Some(AnyNode::Upp(n)) => n.two_cores_lines(),
            _ => Vec::new(),
        }
    }

    /// Turns on the engine's speed switches `names`, by commas (`ngfxe-node-omap1`'s `levers.rs`), before the first step.
    pub(crate) fn engine_on(&mut self, names: &str) -> Result<(), String> {
        for name in names.split(',') {
            if !ngfxe_emu_core::PhoneIo::set_speed(self.a.machine.node_mut(1), name, true) {
                return Err(format!("--engine {name}: no switch of the engine's"));
            }
        }
        Ok(())
    }

    /// What the engine's DSP on a core of its own did, as lines.
    pub(crate) fn engine_report(&self) -> Vec<String> {
        self.engine()
            .map(ngfxe_node_omap1::Omap1Node::two_cores_lines)
            .unwrap_or_default()
    }

    /// The translators warmed from an earlier session's profile, before the first step.
    ///
    /// # Errors
    ///
    /// One that is not of this phone's firmware.
    pub(crate) fn warm(&mut self, profile: &[u8]) -> Result<(), String> {
        if ngfxe_assembly::warm_xlat(self.a.machine.nodes_mut(), profile) {
            Ok(())
        } else {
            Err(String::from("--warm: no profile of this phone's firmware"))
        }
    }

    /// What the translators translated, for a later session.
    pub(crate) fn profile(&self) -> Option<Vec<u8>> {
        ngfxe_assembly::xlat_profile(self.a.machine.nodes())
    }

    /// The engine's DSP runs translated blocks (`on`) or its interpreter alone (`off`).
    pub(crate) fn dsp_xlat(&mut self, mode: &str) -> Result<(), String> {
        let on = match mode {
            "off" => false,
            "on" => true,
            other => return Err(format!("--dsp-xlat {other}: on or off")),
        };
        match self.a.machine.node_mut(1) {
            AnyNode::Omap1(e) => e.set_dsp_xlat(on),
            _ => Err(String::from("no engine")),
        }
    }

    /// What the DSP's translator did, as lines.
    pub(crate) fn dsp_xlat_report(&self) -> Option<String> {
        self.engine()?.dsp_xlat_report()
    }

    /// What the engine's translator did, as lines, and the runs it compared and found different.
    pub(crate) fn mpu_xlat_report(&self) -> Option<(String, Option<(u64, u64)>)> {
        let e = self.engine()?;
        Some((e.mpu_xlat_report()?, e.mpu_xlat_checks()))
    }

    /// The engine.
    fn engine(&self) -> Option<&ngfxe_node_omap1::Omap1Node> {
        match self.a.machine.nodes().get(1) {
            Some(AnyNode::Omap1(e)) => Some(e),
            _ => None,
        }
    }

    /// The second that ends at step `to`, looked at every quarter of a millisecond, then the engine's map at its end.
    #[cfg(not(target_arch = "wasm32"))]
    fn paged(&mut self, to: u64) -> Result<(), String> {
        let mut seen = crate::pages::Seen::default();
        while self.steps() < to {
            if let Some(e) = self.engine() {
                seen.look(e);
            }
            // a little more than the quarter: in step with none of the phone's own ticks
            self.run((self.steps() + MS / 4 + 107).min(to))?;
        }
        if let Some(e) = self.engine() {
            seen.tell(e, to / (1000 * MS));
            crate::pages::map(e);
        }
        Ok(())
    }

    /// The machine's step count.
    pub(crate) fn steps(&self) -> u64 {
        self.a.machine.steps()
    }

    /// Runs to the phone's step `to`.
    pub(crate) fn run(&mut self, to: u64) -> Result<(), String> {
        let stop = self.a.machine.run(&mut self.r, to);
        self.loud += self.r.pcm.drain(..).filter(|v| v.unsigned_abs() > 64).count() as u64;
        match stop {
            RunStop::Reached => Ok(()),
            other => Err(format!("stopped at step {}: {other:?}", self.steps())),
        }
    }

    /// Copies the whole machine as the rewind ring does, into the room of the last copy; its bytes.
    pub(crate) fn copy(&mut self) -> Result<usize, String> {
        let m = &mut self.a.machine;
        let len = m.measure(&mut Alone).map_err(|e| e.why)?;
        let mut buf = core::mem::take(&mut self.copy);
        if buf.capacity() < len {
            buf = Vec::with_capacity(len);
        }
        self.copy = m.save_into(&mut Alone, buf).map_err(|e| e.why)?;
        Ok(self.copy.len())
    }

    /// The last copy's sum: equal in two runs whose whole state is the same.
    pub(crate) fn sum(&self) -> String {
        format!("{:016X}", ngfxe_digest::fnv::fnv1a64_of(&self.copy))
    }

    fn now(&self) -> [u64; 19] {
        let s = self.a.machine.stats();
        let mut n = [
            s.general_steps,
            s.plain_batches,
            s.plain_steps,
            s.dsp_batches,
            s.dsp_batch_steps,
            s.sleep_skips,
            s.sleep_skipped,
            s.handoffs,
            s.beside_runs,
            s.link_sends,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            self.loud,
        ];
        if let Some(AnyNode::Omap1(e)) = self.a.machine.nodes().get(1) {
            let (c, k, v) = (e.core().census(), e.core().counts(), e.fab().view.counters());
            let dsp = e.fab().dsp.as_ref().map_or(0, |d| d.instret());
            n[10..18].copy_from_slice(&[
                c.insns,
                c.units,
                c.fold,
                v.n_reads,
                v.n_writes,
                k.irq + k.fiq,
                k.swi,
                dsp,
            ]);
        }
        n
    }

    /// What each count of [`COLUMNS`] grew by since the last call, by tabs.
    pub(crate) fn counts(&mut self) -> String {
        let now = self.now();
        let mut s = String::new();
        for (n, w) in now.iter().zip(&self.was) {
            let _ = write!(s, "\t{}", n.wrapping_sub(*w));
        }
        self.was = now;
        s
    }

    /// Each display's picture as a PPM file, with its number and its size.
    #[cfg(not(target_arch = "wasm32"))]
    fn pictures(&self) -> Vec<(usize, Vec<u8>)> {
        let m = &self.a.machine;
        let one = |i: usize| {
            let (_, d) = m.display(i)?;
            let (w, h) = d.size();
            let mut rgb = vec![0; usize::from(w) * usize::from(h) * 3];
            d.rgb888(&mut rgb)
                .then(|| (i, [format!("P6 {w} {h} 255\n").into_bytes(), rgb].concat()))
        };
        (0..m.displays()).filter_map(one).collect()
    }

    /// Where both nodes stand: equal in two runs of the same phone, whatever ran them and in whatever pieces (the
    /// batches and the hand-offs are left out, a piece's end cuts them).
    pub(crate) fn stands(&self) -> String {
        let at = match self.a.machine.nodes().get(1) {
            Some(AnyNode::Omap1(e)) => {
                format!("engine at {:?}, registers {:08X?}", e.core().local(), e.core().regs().r)
            }
            _ => String::from("no engine"),
        };
        let n = self.now();
        format!("step {}, {} link items, {:?}; {at}", self.steps(), n[9], &n[10..])
    }
}

/// How the engine's MPU runs, by the words of [`Timed::mpu_xlat`].
fn mpu_mode(words: &str) -> Option<(MpuXlatMode, MpuXlatSetup)> {
    let mut w = words.split(':');
    let mode = match w.next()? {
        "off" => MpuXlatMode::Off,
        "on" => MpuXlatMode::On,
        "check" => MpuXlatMode::Check,
        _ => return None,
    };
    let mut setup = MpuXlatSetup::default();
    if let Some(n) = w.next() {
        setup.hot = n.parse().ok()?;
    }
    if let Some(n) = w.next() {
        setup.ahead = n.parse().ok()?;
    }
    match w.next() {
        None => {}
        Some("full") => setup.quick = false,
        Some(_) => return None,
    }
    w.next().is_none().then_some((mode, setup))
}

/// The host's steady clock in seconds, as a profiler's samples have it: what `Instant` shows of itself, or nothing.
#[cfg(not(target_arch = "wasm32"))]
fn clock() -> String {
    let shown = format!("{:?}", std::time::Instant::now());
    let mut n = shown
        .split(|c: char| !c.is_ascii_digit())
        .filter_map(|p| p.parse::<u64>().ok());
    match (n.next(), n.next()) {
        (Some(s), Some(ns)) => format!("{s}.{ns:09}"),
        _ => String::from("-"),
    }
}

/// The options of `phone` that a value follows.
#[cfg(not(target_arch = "wasm32"))]
const VALUED: [&str; 13] = [
    "--to",
    "--card",
    "--rtc",
    "--keys",
    "--shots",
    "--copies",
    "--pages",
    "--mpu-xlat",
    "--dsp-xlat",
    "--modem",
    "--engine",
    "--warm",
    "--keep",
];

/// Whether `phone` knows each option of `args`, once each, and each one's value is there.
#[cfg(not(target_arch = "wasm32"))]
fn known(args: &[String]) -> Result<(), String> {
    let mut seen: Vec<&str> = Vec::new();
    let mut it = args.iter().map(String::as_str);
    while let Some(a) = it.next() {
        if seen.contains(&a) {
            return Err(format!("phone has {a} twice"));
        }
        if VALUED.contains(&a) {
            it.next()
                .filter(|v| !v.starts_with("--"))
                .ok_or(format!("{a} needs a value"))?;
        } else if a != "--every-access" {
            return Err(format!("phone doesn't know {a}"));
        }
        seen.push(a);
    }
    Ok(())
}

/// A list of seconds, each of them within the run of `to`.
#[cfg(not(target_arch = "wasm32"))]
fn seconds(name: &str, list: Option<String>, to: u64) -> Result<Vec<u64>, String> {
    let list = list.unwrap_or_default();
    let of = |s: &str| match s.parse() {
        Ok(n) if (1..=to).contains(&n) => Ok(n),
        _ => Err(format!("{name}: {s} is no second of a run of {to}")),
    };
    list.split(',').filter(|s| !s.is_empty()).map(of).collect()
}

/// `phone NOR NAND --to SECONDS [--card FILE] [--rtc "SECONDS MAR HAR CAL"] [--keys LIST] [--shots FOLDER] [--copies SECONDS,...] [--every-access]
/// [--pages SECONDS,...] [--mpu-xlat on|off|check[:HOT[:AHEAD[:full]]]] [--dsp-xlat on|off] [--modem SWITCH,...]
/// [--engine SWITCH,...] [--warm FILE] [--keep FILE]`:
/// each second of the phone's time with the host's clock at its end, the machine's thread's and the whole process's
/// processor time, and the counts. The pictures are kept and the copies of the machine timed between the seconds, three
/// at each of `--copies`, with the sum of its whole state.
/// `--every-access` lets no access go on without a device phase. `--pages` shows how the engine's software maps its
/// memory and where its MPU runs ([`crate::pages`]). `--mpu-xlat` says how the engine's MPU runs ([`Timed::mpu_xlat`]);
/// a run found different fails the command. `--dsp-xlat` says how its DSP runs ([`Timed::dsp_xlat`]).
/// `--modem` turns on speed switches of the modem's ([`Timed::modem`]), `--engine` the engine's
/// ([`Timed::engine_on`]). `--warm` gives the translators an earlier run's profile, `--keep` writes this run's at its end. What it doesn't know, or can't use,
/// ends the command before the phone starts.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn main(args: &[String]) -> Result<(), String> {
    let value = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned();
    let [nor, nand, options @ ..] = args else {
        return Err(String::from("phone NOR NAND --to SECONDS [--keys LIST]"));
    };
    known(options)?;
    let read = |p: &String| std::fs::read(p).map_err(|e| format!("{p}: {e}"));
    let to: u64 = value("--to")
        .and_then(|v| v.parse().ok())
        .ok_or("phone needs --to SECONDS")?;
    let copies = seconds("--copies", value("--copies"), to)?;
    let pages = seconds("--pages", value("--pages"), to)?;
    let spawn = Spawner::new(|job| {
        std::thread::spawn(job);
    });
    let mut t = Timed::open(
        read(nor)?,
        read(nand)?,
        value("--card").map(|c| read(&c)).transpose()?,
        &value("--rtc").unwrap_or_default(),
        &value("--keys").unwrap_or_default(),
        Some(spawn),
    )?;
    if args.iter().any(|a| a == "--every-access") {
        t.every_access();
    }
    if let Some(profile) = value("--warm") {
        t.warm(&read(&profile)?)?;
    }
    if let Some(mode) = value("--mpu-xlat") {
        t.mpu_xlat(&mode)?;
    }
    if let Some(mode) = value("--dsp-xlat") {
        t.dsp_xlat(&mode)?;
    }
    if let Some(names) = value("--modem") {
        t.modem(&names)?;
    }
    if let Some(names) = value("--engine") {
        t.engine_on(&names)?;
    }
    let cpu = || {
        let ns = |n: Option<u64>| n.unwrap_or(0) as f64 / 1e6;
        (
            ns(ngfxe_testkit::cpu::thread_cpu_ns()),
            ns(ngfxe_testkit::cpu::process_cpu_ns()),
        )
    };
    let shots = value("--shots");
    println!("SECOND\tclock\twall ms\tthread ms\tprocess ms\t{}", COLUMNS.join("\t"));
    for s in 1..=to {
        let (wall, c) = (std::time::Instant::now(), cpu());
        let to = s * 1000 * MS;
        let ran = if pages.contains(&s) { t.paged(to) } else { t.run(to) };
        let (w, d) = (wall.elapsed().as_secs_f64() * 1e3, cpu());
        println!(
            "SECOND {s}\t{}\t{w:.1}\t{:.1}\t{:.1}{}",
            clock(),
            d.0 - c.0,
            d.1 - c.1,
            t.counts()
        );
        if let Some(to) = &shots {
            for (i, ppm) in t.pictures() {
                std::fs::write(format!("{to}/{s:04}-{i}.ppm"), ppm).map_err(|e| format!("{to}: {e}"))?;
            }
        }
        ran?;
        if copies.contains(&s) {
            let (mut bytes, mut took) = (0, String::new());
            for _ in 0..3 {
                let from = std::time::Instant::now();
                bytes = t.copy()?;
                let _ = write!(took, "\t{:.1}", from.elapsed().as_secs_f64() * 1e3);
            }
            println!("COPY {s}\t{bytes} bytes, ms:{took}");
            println!("STATE {s}\t{}", t.sum());
        }
    }
    println!("STANDS {}", t.stands());
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    println!(
        "MEMORY {}",
        status.lines().find(|l| l.starts_with("VmHWM")).unwrap_or("not known")
    );
    if let Some(to) = value("--keep") {
        let kept = t.profile().ok_or("--keep: no translator here keeps a profile")?;
        std::fs::write(&to, &kept).map_err(|e| format!("{to}: {e}"))?;
        println!("PROFILE {} bytes", kept.len());
    }
    for l in t.modem_report().iter().chain(&t.engine_report()) {
        println!("{l}");
    }
    if let Some(lines) = t.dsp_xlat_report() {
        println!("the DSP's:\n{lines}");
    }
    if let Some((lines, checks)) = t.mpu_xlat_report() {
        println!("{lines}");
        if let Some((ran, differ @ 1..)) = checks {
            return Err(format!("{differ} of {ran} runs differ"));
        }
    }
    Ok(())
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::{MpuXlatMode, known, mpu_mode, seconds};

    #[test]
    fn what_the_command_does_not_know_ends_it() {
        let ask = |l: &str| known(&l.split_whitespace().map(String::from).collect::<Vec<_>>());
        assert_eq!(ask("--to 5 --every-access --copies 1,5"), Ok(()));
        assert_eq!(ask("--to 5 --hangup 3"), Err("phone doesn't know --hangup".into()));
        assert_eq!(ask("--to 5 call:3"), Err("phone doesn't know call:3".into()));
        assert_eq!(ask("--to --every-access"), Err("--to needs a value".into()));
        assert_eq!(ask("--keys"), Err("--keys needs a value".into()));
        assert_eq!(ask("--to 5 --to 6"), Err("phone has --to twice".into()));
    }

    #[test]
    fn the_engine_s_words_say_mode_and_setup() {
        let ask = |w: &str| mpu_mode(w).map(|(m, s)| (m, s.hot, s.ahead));
        assert_eq!(ask("on"), Some((MpuXlatMode::On, 1024, 0)));
        assert_eq!(ask("check:64"), Some((MpuXlatMode::Check, 64, 0)));
        assert_eq!(ask("on:64:2"), Some((MpuXlatMode::On, 64, 2)));
        for w in ["", "fast", "on:", "on:64:2:1", "on:64:300"] {
            assert_eq!(ask(w), None, "{w}");
        }
    }

    #[test]
    fn a_second_outside_the_run_ends_it() {
        let ask = |l: &str| seconds("--copies", Some(l.into()), 5);
        assert_eq!(ask("1,5"), Ok(vec![1, 5]));
        assert_eq!(seconds("--copies", None, 5), Ok(vec![]));
        for l in ["6", "0", "1,x", "1.5"] {
            assert!(ask(l).is_err(), "{l}");
        }
    }
}
