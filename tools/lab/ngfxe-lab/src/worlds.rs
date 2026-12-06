// SPDX-License-Identifier: MPL-2.0

//! **The recorded worlds the translator's gates replay**: LLE mode's machine run to a stretch of each class the gates
//! name — a call at each codec of each DSP program family, the search or band scan after the boot, the idle screen, the
//! start-up tune — then agent 1 recorded there step by step in LSD1 (`dsp_trace`'s `MachineTracer`) and rebuilt as a
//! world over memory (`ngfxe_xlat_testkit::replay::World::from_lsd1`, `XLW1`) with the core's `lead3` section at the
//! stretch's start.
//!
//! `cargo xtask xlat-web worlds` runs it as `ngfxe-lab worlds --out DIR [--only NAME,…] [--records N]`: one world a
//! class and build, `DIR/<class>-<build>.xlw` (default `NGFXE_CACHE/xlat-worlds/`, the folder the translator's two
//! checks read: `xlat_lockstep` and `cargo xtask xlat-web gate`). It writes those files and nothing else there, so
//! worlds made another way keep their names. The builds are the table's (`ngfxe_tests::builds()`): every LLE build
//! whose row names the stretches its translator is held over (`upp::Facts::schedules`, `xlat_schedules`' rows), each
//! with that row's classes ([`classes`]); `--only` narrows them by a world's name (`call-fr-rh20-0408`) or a class's
//! (`idle`).
//!
//! **The worlds hold the DSP's code and data**: they live outside the tree. What it prints are counts, steps and
//! sizes. The machine is deterministic: a world made again is byte-identical.

use std::path::{Path, PathBuf};
use std::time::Instant;

use ngfxe_assembly::Assembled;
use ngfxe_bts::AirConfig;
use ngfxe_bts::speech::Codec;
use ngfxe_cpu_c55x::LEAD3_SECTION;
use ngfxe_emu_core::surface::{HostEvent, HostKind};
use ngfxe_emu_machine::RunStop;
use ngfxe_host::files;
use ngfxe_node_upp::config::DspSetup;
use ngfxe_tests::builds::upp::Stretches;
use ngfxe_vnet::VnetCell;
use ngfxe_xlat_testkit::replay::World;

use ngfxe_tests::dsp_trace::{self, MachineTracer, Until};
use ngfxe_tests::rig::{Rig, press, runner, upp};

/// The steps a world records: 6 M steps, 6.2–7.4 M instructions.
pub(crate) const RECORDS: u64 = 6_000_000;

/// The network's call for the phone and its answer with Send (`xlat_schedules`' and `lle_codecs`' steps): the call in
/// the idle screen, the network's call active by [`ACTIVE_BY`].
const CALL_AT: u64 = 250_000_000;
const ANSWER_AT: u64 = 400_000_000;
const ACTIVE_BY: u64 = 700_000_000;
/// A call's stretch starts a guest second after the network has it active: the speech frames flowing both ways.
const CALL_SETTLED: u64 = 26_000_000;
/// The runs' chunk: the tracer's end looked at between chunks (a fifth of a guest second).
const CHUNK: u64 = 5_200_000;

/// The network a world's machine runs with.
#[derive(Clone, Copy, Debug)]
enum Net {
    /// `--net off` (the tune's).
    Off,
    /// The default cell, the network assigning a call `Codec`'s speech channel (`--net codec=`).
    Cell(Codec),
}

/// Where a class's stretch starts.
#[derive(Clone, Copy, Debug)]
enum Start {
    /// At this step from power-on.
    At(u64),
    /// [`CALL_SETTLED`] after the network has its call for the phone active.
    Call,
}

/// A class of world.
#[derive(Clone, Copy, Debug)]
struct Class {
    /// Its name, the world's file name's first part.
    name: &'static str,
    net: Net,
    start: Start,
}

/// The adaptive multi-rate at 12.2 kbit/s (`--net codec=amr12.2`).
fn amr122() -> Codec {
    Codec::from(ngfxe_emu_core::net_options::SpeechCodec::Amr12_2)
}

/// The classes a build's translator stretches name (`xlat_schedules`' module docs): family A's 04.08 — its search
/// after the boot (the bench's `lle-search` held state's step), its idle screen, the call at the full rate, the enhanced
/// full rate and AMR 12.2; family B's 03.10 — its first band scan, its idle screen, the call at the full rate (family
/// B's bearer offers no AMR on the TCH/F); 04.40 — the start-up tune the DSP synthesises, the network off (the bench's
/// `lle-tune`).
fn classes(s: Stretches) -> Result<Vec<Class>, String> {
    let cell = Net::Cell(Codec::default());
    Ok(match s {
        Stretches::FamilyA => vec![
            Class {
                name: "search",
                net: cell,
                start: Start::At(14_000_000),
            },
            Class {
                name: "idle",
                net: cell,
                start: Start::At(400_000_000),
            },
            Class {
                name: "call-fr",
                net: Net::Cell(Codec::Fr),
                start: Start::Call,
            },
            Class {
                name: "call-efr",
                net: Net::Cell(Codec::Efr),
                start: Start::Call,
            },
            Class {
                name: "call-amr",
                net: Net::Cell(amr122()),
                start: Start::Call,
            },
        ],
        Stretches::FamilyB => vec![
            Class {
                name: "scan",
                net: cell,
                start: Start::At(15_000_000),
            },
            Class {
                name: "idle",
                net: cell,
                start: Start::At(400_000_000),
            },
            Class {
                name: "call-fr",
                net: Net::Cell(Codec::Fr),
                start: Start::Call,
            },
        ],
        Stretches::Tune => vec![Class {
            name: "tune",
            net: Net::Off,
            start: Start::At(73_000_000),
        }],
    })
}

/// `ngfxe run --dsp lle` on the die as the bench's classes run it (the one fabric, the session's options, no landmark
/// set), with `net`.
fn machine(image: &[u8], net: Net) -> Result<Box<Assembled>, String> {
    let (net, air) = match net {
        Net::Off => (None, AirConfig::default()),
        Net::Cell(codec) => (
            Some(VnetCell::default()),
            AirConfig {
                codec,
                ..AirConfig::default()
            },
        ),
    };
    Rig {
        dsp: DspSetup::Lle,
        net,
        air,
        quiet: true,
        ..Rig::plain()
    }
    .machine(image)
    .map_err(|e| e.to_string())
}

/// Runs `a` to `to` in chunks, the runner's lines dropped; an error unless it gets there.
fn run_to(a: &mut Assembled, to: u64) -> Result<(), String> {
    let mut r = runner();
    while a.machine.steps() < to {
        let at = (a.machine.steps() + CHUNK).min(to);
        let s = a.machine.run(&mut r, at);
        r.lines.clear();
        if !matches!(s, RunStop::Reached) {
            return Err(format!("the run to step {to} stopped at {}: {s:?}", a.machine.steps()));
        }
    }
    Ok(())
}

/// The network's call for the phone at [`CALL_AT`], answered with Send at [`ANSWER_AT`], run until the network has it
/// active: that step.
fn call(a: &mut Assembled) -> Result<u64, String> {
    let e = HostEvent {
        at: CALL_AT,
        kind: HostKind::Call,
        from: "+15551234",
        text: "",
    };
    if !a.machine.step_node_mut().world().host_event(&e) {
        return Err(String::from("the network's script is full"));
    }
    press(a, "send", ANSWER_AT, 3_000_000)?;
    run_to(a, ANSWER_AT)?;
    loop {
        run_to(a, a.machine.steps() + CHUNK)?;
        let active = upp(a).network().call_active_at();
        if active != 0 {
            return Ok(a.machine.steps());
        }
        if a.machine.steps() >= ACTIVE_BY {
            return Err(format!("no active call by step {ACTIVE_BY}"));
        }
    }
}

/// What a world came to.
struct Made {
    world: World,
    /// The step its stretch starts at.
    from: u64,
    /// The machine's steps the recording took.
    steps: u64,
}

/// Records class `c` on `build`'s die `image`: the machine to the stretch, the `lead3` section there, `records` steps of
/// agent 1 in LSD1, the world rebuilt from them (an error on any anomaly: a world fit to replay has none).
fn make(build: &str, image: &[u8], c: Class, records: u64) -> Result<Made, String> {
    let mut a = machine(image, c.net)?;
    let from = match c.start {
        Start::At(to) => {
            run_to(&mut a, to)?;
            to
        }
        Start::Call => {
            let active = call(&mut a)?;
            run_to(&mut a, active + CALL_SETTLED)?;
            a.machine.steps()
        }
    };
    let label = format!("{} {build} from step {from}", c.name);
    let section = {
        let l = upp(&mut a).lle_mut().ok_or("no agent 1")?;
        ngfxe_emu_state::save(LEAD3_SECTION.name, l.agent.core_mut()).map_err(|e| format!("{e:?}"))?
    };
    let (tracer, out) = {
        let core = upp(&mut a).lle().ok_or("no agent 1")?.agent.core();
        MachineTracer::new(&label, core, Until::Records(records))
    };
    let _ = upp(&mut a).observe_dsp(Some(Box::new(tracer)));
    let mut r = runner();
    loop {
        let at = a.machine.steps() + CHUNK;
        let s = a.machine.run(&mut r, at);
        r.lines.clear();
        let done = out.lock().map_or(true, |t| t.done);
        if done {
            break;
        }
        if !matches!(s, RunStop::Reached) {
            return Err(format!("the recording stopped at step {}: {s:?}", a.machine.steps()));
        }
    }
    let _ = upp(&mut a).observe_dsp(None);
    let trace = dsp_trace::finish(&out);
    let (world, anomalies) = World::from_lsd1(&trace, &section).map_err(|e| e.0.to_owned())?;
    if anomalies != 0 {
        return Err(format!("{anomalies} anomalies in the recording: not a world to replay"));
    }
    Ok(Made {
        world,
        from,
        steps: a.machine.steps() - from,
    })
}

/// `bytes` written as `path` by the host's one atomic write, through a temporary beside it renamed into place (a gate
/// never reads half a world).
fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    files::write_atomic(path, &files::sibling(path, ".tmp"), bytes).map_err(|e| e.to_string())
}

/// `xlat-worlds` in the cache (the cache root, `ngfxe_testkit::corpus::cache_root`: `NGFXE_CACHE`, else the user's
/// cache directory): where the gates read the worlds.
fn default_out() -> Option<PathBuf> {
    Some(ngfxe_testkit::corpus::cache_root().ok()?.join("xlat-worlds"))
}

const USAGE: &str = "usage: ngfxe-lab worlds [--out DIR] [--only NAME,...] [--records N]";

/// `ngfxe-lab worlds …`: the exit code.
pub(crate) fn main(args: &[String]) -> std::process::ExitCode {
    match worlds(args) {
        Ok(true) => std::process::ExitCode::SUCCESS,
        Ok(false) => std::process::ExitCode::FAILURE,
        Err(e) => {
            println!("worlds: {e}");
            std::process::ExitCode::from(2)
        }
    }
}

fn worlds(args: &[String]) -> Result<bool, String> {
    let (mut out, mut only, mut records) = (None, None::<Vec<String>>, RECORDS);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut value = || it.next().ok_or_else(|| format!("{a} wants a value; {USAGE}"));
        match a.as_str() {
            "--out" => out = Some(PathBuf::from(value()?)),
            "--only" => only = Some(value()?.split(',').map(|s| s.trim().to_owned()).collect()),
            "--records" => {
                let n = value()?;
                records = n
                    .replace('_', "")
                    .parse()
                    .map_err(|_| format!("--records {n}: a count"))?;
            }
            _ => return Err(format!("{a}: not an argument; {USAGE}")),
        }
    }
    let out = match out {
        Some(d) => d,
        None => default_out().ok_or("no cache to write the worlds to (NGFXE_CACHE): say --out DIR")?,
    };
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let builds = ngfxe_tests::builds()
        .trialled()
        .family("upp")
        .lle()
        .having(|f| f.schedules.as_ref());
    let mut ok = true;
    let mut made = 0usize;
    for b in builds {
        let name_of = |c: &Class| format!("{}-{}", c.name, b.name);
        let wanted: Vec<Class> = classes(b.pins.1)?
            .into_iter()
            .filter(|c| {
                only.as_ref()
                    .is_none_or(|o| o.iter().any(|x| *x == name_of(c) || x == c.name))
            })
            .collect();
        if wanted.is_empty() {
            continue;
        }
        let Some(die) = ngfxe_tests::die(b.name) else {
            println!(
                "worlds: SKIP {}: no die in the cache (`ngfxe factory build` makes it)",
                b.name
            );
            ok = false;
            continue;
        };
        let image = std::fs::read(&die).map_err(|e| format!("{}: {e}", die.display()))?;
        for c in wanted {
            let name = name_of(&c);
            let t0 = Instant::now();
            match make(b.name, &image, c, records) {
                Ok(m) => {
                    let bytes = m.world.to_bytes();
                    let path = out.join(format!("{name}.xlw"));
                    write(&path, &bytes)?;
                    made += 1;
                    println!(
                        "worlds: {name}.xlw: from step {} ({} machine steps), {} DSP steps, {} events, {} port reads, \
                         {} input changes, {} bytes, in {:.0} s",
                        m.from,
                        m.steps,
                        m.world.steps.len(),
                        m.world.events.len(),
                        m.world.io.len(),
                        m.world.lines.len(),
                        bytes.len(),
                        t0.elapsed().as_secs_f64()
                    );
                }
                Err(e) => {
                    println!("worlds: {name}: FAILED -- {e}");
                    ok = false;
                }
            }
        }
    }
    println!("worlds: {made} world(s) into {}", out.display());
    Ok(ok && made != 0)
}
