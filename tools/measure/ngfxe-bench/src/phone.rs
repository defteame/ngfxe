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
pub(crate) const COLUMNS: [&str; 17] = [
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
];

/// The phone, its counts at the last second, and the room of its last copy.
pub(crate) struct Timed {
    a: Box<Assembled>,
    r: BasicRunner,
    was: [u64; 17],
    copy: Vec<u8>,
}

/// No sections beside the machine's own.
struct Alone;

impl SectionSource for Alone {
    fn visit_section(&mut self, _: usize, _: &mut dyn Visitor) {}
}

impl Timed {
    /// The phone of the modem image `nor` and the engine's DiskOnChip `nand`, `keys` (`MS:NAME[:HOLD]`, by commas;
    /// `lid0` and `lid1`) queued.
    pub(crate) fn open(nor: Vec<u8>, nand: Vec<u8>, keys: &str, spawn: Option<Spawner>) -> Result<Timed, String> {
        let mut o = SessionOptions::default();
        o.media.image = Some(ImageSource::Firmware(HostPath(String::from("modem"))));
        o.run.interactive = true;
        o.machine.dsp = DspChoice::Lle;
        let inputs = SessionInputs {
            image: Some(Ok(nor)),
            media: vec![(MediaSlot(String::from("ape.nand")), Ok(nand))],
            spawn,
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
            let [at, name, hold @ ..] = &w[..] else {
                return Err(format!("{one}: MS:NAME[:HOLD]"));
            };
            let ms = |v: &str| v.parse::<u64>().map(|n| n * MS).map_err(|e| format!("{one}: {e}"));
            let (at, hold) = (ms(at)?, hold.first().map_or(Ok(120 * MS), |h| ms(h))?);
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
            let id = board
                .keys
                .keys
                .iter()
                .position(|k| k.name == *name)
                .ok_or(format!("no key {name}"))? as u16;
            push(at, Input::Key { id, down: true });
            push(at + hold, Input::Key { id, down: false });
        }
        let mut t = Timed {
            a,
            r: BasicRunner::default(),
            was: [0; 17],
            copy: Vec::new(),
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
    /// interpreter alone (`off`).
    pub(crate) fn mpu_xlat(&mut self, mode: &str) -> Result<(), String> {
        let mode = match mode {
            "off" => MpuXlatMode::Off,
            "on" => MpuXlatMode::On,
            "check" => MpuXlatMode::Check,
            other => return Err(format!("--mpu-xlat {other}: on, off or check")),
        };
        match self.a.machine.node_mut(1) {
            AnyNode::Omap1(e) => e.set_mpu_xlat(mode, MpuXlatSetup::default()),
            _ => Err(String::from("no engine")),
        }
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
        match self.a.machine.run(&mut self.r, to) {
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

    fn now(&self) -> [u64; 17] {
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
        ];
        if let Some(AnyNode::Omap1(e)) = self.a.machine.nodes().get(1) {
            let (c, k, v) = (e.core().census(), e.core().counts(), e.fab().view.counters());
            n[10..].copy_from_slice(&[c.insns, c.units, c.fold, v.n_reads, v.n_writes, k.irq + k.fiq, k.swi]);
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

/// `phone NOR NAND --to SECONDS [--keys LIST] [--shots FOLDER] [--copies SECONDS,...] [--every-access]
/// [--pages SECONDS,...] [--mpu-xlat on|off|check]`: each second of the phone's time with the host's clock at its end,
/// the machine's thread's and the whole process's processor time, and the counts. The pictures are kept and the copies
/// of the machine timed between the seconds, three at each of `--copies`, with the sum of its whole state.
/// `--every-access` lets no access go on without a device phase. `--pages` shows how the engine's software maps its
/// memory and where its MPU runs ([`crate::pages`]). `--mpu-xlat` says how the engine's MPU runs ([`Timed::mpu_xlat`]);
/// a run found different fails the command.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn main(args: &[String]) -> Result<(), String> {
    let value = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned();
    let [nor, nand, ..] = args else {
        return Err(String::from("phone NOR NAND --to SECONDS [--keys LIST]"));
    };
    let read = |p: &String| std::fs::read(p).map_err(|e| format!("{p}: {e}"));
    let to: u64 = value("--to")
        .and_then(|v| v.parse().ok())
        .ok_or("phone needs --to SECONDS")?;
    let spawn = Spawner::new(|job| {
        std::thread::spawn(job);
    });
    let mut t = Timed::open(
        read(nor)?,
        read(nand)?,
        &value("--keys").unwrap_or_default(),
        Some(spawn),
    )?;
    if args.iter().any(|a| a == "--every-access") {
        t.every_access();
    }
    if let Some(mode) = value("--mpu-xlat") {
        t.mpu_xlat(&mode)?;
    }
    let cpu = || {
        let ns = |n: Option<u64>| n.unwrap_or(0) as f64 / 1e6;
        (
            ns(ngfxe_testkit::cpu::thread_cpu_ns()),
            ns(ngfxe_testkit::cpu::process_cpu_ns()),
        )
    };
    let shots = value("--shots");
    let copies = value("--copies").unwrap_or_default();
    let copies: Vec<u64> = copies.split(',').filter_map(|s| s.parse().ok()).collect();
    let pages = value("--pages").unwrap_or_default();
    let pages: Vec<u64> = pages.split(',').filter_map(|s| s.parse().ok()).collect();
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
    if let Some((lines, checks)) = t.mpu_xlat_report() {
        println!("{lines}");
        if let Some((ran, differ @ 1..)) = checks {
            return Err(format!("{differ} of {ran} runs differ"));
        }
    }
    Ok(())
}
